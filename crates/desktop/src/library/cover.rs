//! Optional Windows library thumbnails. Read only named menu assets and icons.
//! Read one literal in gui.rpy, skipping archives, saves and scene scans.
use super::{game_id, Game, LibraryCover};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    fs,
    io::Read,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Component, Path, Prefix},
};
use windows::Win32::{
    Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICBitmapSource,
        IWICImagingFactory, WICBitmapInterpolationModeFant, WICConvertBitmapSource,
        WICDecodeMetadataCacheOnDemand,
    },
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    },
    UI::WindowsAndMessaging::{DestroyIcon, PrivateExtractIconsW, HICON},
};

const MAX_BYTES: u64 = 8 << 20;
const REPARSE_POINT: u32 = 0x400;

fn plain(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.file_attributes() & REPARSE_POINT == 0)
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: one guard per successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() }
    }
}

pub(super) fn find(value: &str, id: &str) -> Option<LibraryCover> {
    let path = Path::new(value);
    if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        || !path.is_absolute()
        || path.components().any(|c| matches!(c, Component::ParentDir))
        || !path
            .ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .all(plain)
        || game_id(value).ok()? != id
    {
        return None;
    }
    let game = Game::open(path).ok()?;
    let dir = game.directory();
    let root = dir.parent()?;
    // SAFETY: all WIC objects below are dropped before the apartment guard.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .ok()?;
    let _apartment = Apartment;
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let gui = dir.join("gui");
    let images = dir.join("images");
    let mut candidates = Vec::new();
    for (base, stems, icon) in [
        (root, &["cover"][..], false),
        (dir, &["cover"][..], false),
        (
            &gui,
            &["main_menu", "mainmenu", "title", "cover"][..],
            false,
        ),
        (
            &images,
            &["main_menu", "mainmenu", "title", "cover"][..],
            false,
        ),
        (
            dir,
            &["main_menu", "title", "presplash_background", "presplash"][..],
            false,
        ),
        (&gui, &["window_icon", "icon"][..], true),
        (dir, &["window_icon", "icon"][..], true),
        (root, &["icon"][..], true),
    ] {
        if !plain(base) || !base.is_dir() {
            continue;
        }
        for stem in stems {
            for ext in ["png", "jpg", "jpeg", "webp"] {
                candidates.push((base.join(stem).with_extension(ext), icon));
            }
            if icon {
                candidates.push((base.join(stem).with_extension("ico"), true));
            }
        }
    }
    // A fixed literal may reorder the existing allowlist, never create a path.
    let preferred = menu_setting(dir).and_then(|setting| {
        candidates.iter().position(|(p, icon)| {
            !icon
                && p.strip_prefix(dir).ok().is_some_and(|relative| {
                    relative
                        .to_string_lossy()
                        .replace('\\', "/")
                        .eq_ignore_ascii_case(&setting)
                })
        })
    });
    let mut browser_image = None;
    let mut budget = 2 * MAX_BYTES;
    if let Some(index) = preferred {
        let (candidate, _) = candidates.remove(index);
        if let Some(bytes) = read_art(&candidate, &mut budget) {
            if let Some(image) = decode(&factory, &bytes, false) {
                return Some(image);
            }
            // Windows WebP Extensions are optional. Only a declared, bounded,
            // single-frame WebP may go to WebView2; retain a local PNG fallback.
            if candidate.extension().is_some_and(|s| s == "webp") && simple_webp(&bytes) {
                browser_image = Some(format!("data:image/webp;base64,{}", STANDARD.encode(bytes)));
            }
        }
    }
    let fallback = candidates
        .into_iter()
        .take_while(|(_, icon)| !*icon || browser_image.is_none())
        .find_map(|(candidate, icon)| {
            if candidate.extension().is_some_and(|s| s == "ico") {
                resource(&factory, &candidate, MAX_BYTES)
            } else {
                decode(&factory, &read_art(&candidate, &mut budget)?, icon)
            }
        });
    if let Some(src) = browser_image {
        return Some(LibraryCover {
            kind: "cover",
            src,
            fallback_src: fallback.map(|art| art.src),
        });
    }
    // Only the specific launcher chosen by the user. No directory-wide EXE search.
    fallback.or_else(|| {
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        {
            return resource(&factory, path, 128 << 20);
        }
        None
    })
}

fn menu_setting(dir: &Path) -> Option<String> {
    let path = dir.join("gui.rpy");
    let len = checked_size(&path, 128 << 10)?;
    let mut data = vec![0; len as usize];
    fs::File::open(&path).ok()?.read_exact(&mut data).ok()?;
    let source = std::str::from_utf8(&data)
        .ok()?
        .trim_start_matches('\u{feff}');
    let mut lines = source.lines().filter_map(|line| {
        let (key, value) = line.split_once('=')?;
        key.split_whitespace()
            .eq(["define", "gui.main_menu_background"])
            .then_some(value)
    });
    let value = lines.next()?.split('#').next()?.trim();
    if lines.next().is_some() {
        return None;
    }
    let quote = value.chars().next().filter(|q| matches!(q, '\'' | '"'))?;
    Some(value.strip_prefix(quote)?.strip_suffix(quote)?.to_owned())
}

fn dimensions_ok(width: u32, height: u32) -> bool {
    (16..=8192).contains(&width) && (16..=8192).contains(&height) && width * height <= 16_777_216
}

// Admit only a single VP8 or VP8L chunk. Reject animation, metadata,
// inconsistent sizes and large dimensions before invoking the browser decoder.
fn simple_webp(bytes: &[u8]) -> bool {
    if bytes.len() < 32 || !bytes.starts_with(b"RIFF") || &bytes[8..12] != b"WEBP" {
        return false;
    }
    let size = |at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let len = size(16);
    if size(4) != bytes.len() - 8
        || len < 12
        || len > bytes.len() - 20
        || len + len % 2 != bytes.len() - 20
    {
        return false;
    }
    match &bytes[12..16] {
        b"VP8L" if bytes[20] == 0x2f => {
            let header = size(21);
            header >> 29 == 0
                && dimensions_ok(
                    ((header & 0x3fff) + 1) as u32,
                    (((header >> 14) & 0x3fff) + 1) as u32,
                )
        }
        b"VP8 " if &bytes[23..26] == b"\x9d\x01\x2a" => {
            let tag = size(20) & 0xffffff;
            let dims = size(26);
            tag & 0x19 == 0x10
                && (1..len - 10).contains(&(tag >> 5))
                && dimensions_ok((dims & 0x3fff) as u32, ((dims >> 16) & 0x3fff) as u32)
        }
        _ => false,
    }
}

fn checked_size(path: &Path, max: u64) -> Option<u64> {
    let m = path.symlink_metadata().ok()?;
    (m.file_attributes() & REPARSE_POINT == 0 && m.is_file() && (16..=max).contains(&m.len()))
        .then_some(m.len())
}

fn read_art(path: &Path, budget: &mut u64) -> Option<Vec<u8>> {
    let len = checked_size(path, MAX_BYTES.min(*budget))?;
    *budget -= len;
    let mut bytes = vec![0; len as usize];
    fs::File::open(path).ok()?.read_exact(&mut bytes).ok()?;
    if !(bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0xff, 0xd8, 0xff])
        || (bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP"))
    {
        return None;
    }
    Some(bytes)
}

fn decode(factory: &IWICImagingFactory, bytes: &[u8], icon: bool) -> Option<LibraryCover> {
    // SAFETY: the bounded backing buffer outlives stream, decoder and frame.
    // The resulting PNG contains pixels only, never untrusted source metadata.
    unsafe {
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        thumbnail(factory, &frame, icon)
    }
}

fn resource(factory: &IWICImagingFactory, path: &Path, max: u64) -> Option<LibraryCover> {
    checked_size(path, max)?;
    let mut wide = [0; 260];
    let name: Vec<_> = path.as_os_str().encode_wide().collect();
    wide.get_mut(..name.len() + 1)?[..name.len()].copy_from_slice(&name);
    let mut icons = [HICON::default()];
    // SAFETY: the absolute path has a terminating NUL. Read just the first
    // icon resource, never start the executable. Release the owned icon
    // even when converting it to a WIC bitmap fails.
    unsafe {
        if PrivateExtractIconsW(&wide, 0, 128, 128, Some(&mut icons), None, 0) != 1
            || icons[0].is_invalid()
        {
            return None;
        }
        let bitmap = factory.CreateBitmapFromHICON(icons[0]);
        let _ = DestroyIcon(icons[0]);
        let bitmap = bitmap.ok()?;
        thumbnail(factory, &bitmap, true)
    }
}

fn thumbnail(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    icon: bool,
) -> Option<LibraryCover> {
    let (mut width, mut height) = (0, 0);
    // SAFETY: all sources are live WIC objects on this thread. The copied
    // format is 4 bytes per pixel, bounded by the checked dimensions.
    let pixels = unsafe {
        source.GetSize(&mut width, &mut height).ok()?;
        if !dimensions_ok(width, height) {
            return None;
        }
        let (max_w, max_h) = if icon { (128.0, 128.0) } else { (960.0, 540.0) };
        let factor = (max_w / f64::from(width))
            .min(max_h / f64::from(height))
            .min(1.0);
        width = (f64::from(width) * factor).round() as u32;
        height = (f64::from(height) * factor).round() as u32;
        if width == 0 || height == 0 {
            return None;
        }
        let scaled = factory.CreateBitmapScaler().ok()?;
        scaled
            .Initialize(source, width, height, WICBitmapInterpolationModeFant)
            .ok()?;
        let rgba = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &scaled).ok()?;
        let mut pixels = vec![0; (width * height * 4) as usize];
        rgba.CopyPixels(std::ptr::null(), width * 4, &mut pixels)
            .ok()?;
        pixels
    };
    if !pixels.as_chunks::<4>().0.iter().any(|px| px[3] > 0) {
        return None;
    }
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        encoder
            .write_header()
            .ok()?
            .write_image_data(&pixels)
            .ok()?;
    }
    Some(LibraryCover {
        kind: if icon { "icon" } else { "cover" },
        src: format!("data:image/png;base64,{}", STANDARD.encode(png)),
        fallback_src: None,
    })
}
