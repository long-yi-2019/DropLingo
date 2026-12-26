//! Only read the three data members into memory. Never extract an archive.
use super::digest;
use std::{
    fs::{self, File},
    io::{Cursor, Read, Write},
    path::Path,
};
use zip::{
    read::{ArchiveOffset, Config},
    unstable::read::ZipIterable,
    write::SimpleFileOptions,
    CompressionMethod, ZipArchive, ZipWriter,
};

const MAX_PACKAGE: usize = 128 << 20;
const MANIFEST: &str = "manifest.json";
const ROWS: &str = "translations.jsonl";
const TERMS: &str = "terms.json";
const LIMITS: [(&str, usize); 3] = [(MANIFEST, 8192), (ROWS, 120 << 20), (TERMS, 4 << 20)];
const INVALID: &str = "标准补丁包损坏或格式不受支持，请选择完整的 .dlpatch 文件。";
const TOO_LARGE: &str = "补丁包或其中的文件超过大小限制。";

pub(super) struct Data {
    pub manifest: Vec<u8>,
    pub rows: Vec<u8>,
    pub terms: Option<Vec<u8>>,
    pub digest: String,
}

fn extension(path: &Path, ext: &str) -> Result<(), String> {
    if path
        .extension()
        .is_none_or(|s| !s.eq_ignore_ascii_case(ext))
    {
        return Err(format!("请选择 .{ext} 文件。"));
    }
    Ok(())
}

fn input(path: &Path) -> Result<Vec<u8>, String> {
    extension(path, "dlpatch")?;
    let meta = path
        .symlink_metadata()
        .map_err(|e| format!("无法读取补丁包。{e}"))?;
    #[cfg(windows)]
    let linked = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    if !meta.is_file() || linked {
        return Err("请选择普通补丁包文件，请勿使用链接。".into());
    }
    if meta.len() > MAX_PACKAGE as u64 {
        return Err(TOO_LARGE.into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path)
        .and_then(|file| file.take(meta.len() + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("读取补丁包失败。{e}"))?;
    if bytes.len() as u64 != meta.len() {
        return Err("补丁包已变更，请重新选择文件。".into());
    }
    Ok(bytes)
}

pub(super) fn read(path: &Path) -> Result<Data, String> {
    let bytes = input(path)?;
    // Our ZIP32 writer never emits a preamble, archive comment or trailer.
    // General-purpose ZIP readers accept appended bytes after the end record.
    if !bytes.starts_with(b"PK\x03\x04")
        || bytes.len() < 22
        || !bytes[bytes.len() - 22..].starts_with(b"PK\x05\x06")
    {
        return Err(INVALID.into());
    }
    let config = Config {
        archive_offset: ArchiveOffset::Known(0),
    };
    // Reject excessive entry counts before building the random access index.
    let count = ZipIterable::try_new(Cursor::new(&bytes), config)
        .map_err(|_| INVALID)?
        .len();
    if !(2..=3).contains(&count) {
        return Err(INVALID.into());
    }
    let mut zip = ZipArchive::with_config(config, Cursor::new(&bytes)).map_err(|_| INVALID)?;
    // Includes duplicate names, local/central mismatches, hidden and overlapping entries.
    zip.validate_header_consistency().map_err(|_| INVALID)?;
    if zip.len() != count || !zip.comment().is_empty() {
        return Err(INVALID.into());
    }
    let mut members = [None, None, None];
    let mut next_header = 0;
    for i in 0..count {
        let file = zip.by_index(i).map_err(|_| INVALID)?;
        let Some(index) = LIMITS
            .iter()
            .position(|(name, _)| file.name_raw() == name.as_bytes())
        else {
            return Err("标准补丁包包含非预期文件。仅允许译文、清单和可选术语表。".into());
        };
        if !file.is_file()
            || file.encrypted()
            || file
                .unix_mode()
                .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
            || file.external_attributes() & 0x410 != 0
            || !file.comment_raw().is_empty()
            || file.header_start() != next_header
            || members[index].is_some()
        {
            return Err(INVALID.into());
        }
        next_header = file
            .data_start()
            .and_then(|pos| pos.checked_add(file.compressed_size()))
            .ok_or(INVALID)?;
        let size = file.size();
        if size > LIMITS[index].1 as u64 {
            return Err(TOO_LARGE.into());
        }
        let mut body = Vec::with_capacity(size as usize);
        file.take(size + 1)
            .read_to_end(&mut body)
            .map_err(|_| INVALID)?;
        if body.len() as u64 != size {
            return Err(INVALID.into());
        }
        members[index] = Some(body);
    }
    if next_header != zip.central_directory_start() {
        return Err(INVALID.into());
    }
    let [manifest, rows, terms] = members;
    Ok(Data {
        manifest: manifest.ok_or(INVALID)?,
        rows: rows.ok_or(INVALID)?,
        terms,
        digest: digest(&bytes),
    })
}

pub(super) fn write(path: &Path, manifest: &[u8], rows: &[u8], terms: &[u8]) -> Result<(), String> {
    let mut members = vec![(MANIFEST, manifest), (ROWS, rows)];
    if !terms.is_empty() {
        members.push((TERMS, terms));
    }
    if members
        .iter()
        .zip(LIMITS)
        .any(|((_, bytes), (_, limit))| bytes.len() > limit)
    {
        return Err(TOO_LARGE.into());
    }
    export(path, "dlpatch", &members)
}

pub(super) fn export(path: &Path, ext: &str, files: &[(&str, &[u8])]) -> Result<(), String> {
    extension(path, ext)?;
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(1));
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for &(name, data) in files {
        zip.start_file(name, options)
            .map_err(|e| format!("无法创建压缩条目。{e}"))?;
        zip.write_all(data)
            .map_err(|e| format!("无法写入压缩条目。{e}"))?;
    }
    let bytes = zip
        .finish()
        .map_err(|e| format!("压缩补丁失败。{e}"))?
        .into_inner();
    if ext == "dlpatch" && bytes.len() > MAX_PACKAGE {
        return Err(TOO_LARGE.into());
    }
    let mut file = File::create_new(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => "导出目标已存在，请换一个文件名。".to_string(),
        _ => format!("无法创建补丁包，请检查目录写权限。{e}"),
    })?;
    if let Err(e) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(format!("保存补丁包失败，请检查磁盘空间。{e}"));
    }
    Ok(())
}
