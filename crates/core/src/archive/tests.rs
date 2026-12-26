use super::Archive;
use flate2::{write::ZlibEncoder, Compression};
use std::{
    fs,
    io::{Seek, SeekFrom, Write},
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Fixture {
    fn archive(data: &[u8], index: &[u8], key: u32) -> Self {
        static ID: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "DropLingo 归档 {}-{}.rpa",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        let mut f = fs::File::create_new(&path).unwrap();
        writeln!(f, "RPA-3.0 {:016x} {key:08x}", 34 + data.len()).unwrap();
        f.write_all(data).unwrap();
        let mut encoder = ZlibEncoder::new(f, Compression::default());
        encoder.write_all(index).unwrap();
        encoder.finish().unwrap();
        Self(path)
    }
}

// Index bytes from the standard Python 3 pickle writer (same shapes as the SDK).
#[test]
fn lists_assets_but_extracts_only_the_selected_script_in_memory() {
    let index = b"\x80\x05\x95K\0\0\0\0\0\0\0}\x94(\x8c\x16chapter/\xe6\x97\xa5\xe6\x9c\xac\xe8\xaa\x9e.rpyc\x94]\x94JqBBBJABBBC\0\x94\x87\x94a\x8c\x07pic.png\x94]\x94JtBBBJCBBBh\x03\x87\x94au.";
    let file = Fixture::archive(b"Made with Ren'Py.abc!", index, 0x42424242);
    let before = fs::read(&file.0).unwrap();
    let mut archive = Archive::open(&file.0).unwrap();
    assert_eq!(
        archive.names().collect::<Vec<_>>(),
        ["chapter/日本語.rpyc", "pic.png"]
    );
    assert_eq!(archive.read("chapter/日本語.rpyc").unwrap(), b"abc");
    assert!(archive.read("pic.png").is_err());
    assert!(archive.read("other.rpyc").is_err());
    assert_eq!(fs::read(&file.0).unwrap(), before);
}

#[test]
fn reconstructs_split_members_with_inline_prefixes_and_simple_pairs() {
    let index = b"\x80\x04}\x94(\x8c\ttest.rpyc\x94]\x94(K'K\x02C\x03PRE\x94\x87\x94K\"K\x02C\0\x94\x87\x94e\x8c\nother.rpyc\x94]\x94K$K\x03\x86\x94au.";
    let file = Fixture::archive(b"abcdefg", index, 0);
    let mut archive = Archive::open(&file.0).unwrap();
    assert_eq!(archive.read("test.rpyc").unwrap(), b"PREfgab");
    assert_eq!(archive.read("other.rpyc").unwrap(), b"cde");
}

#[test]
fn data_only_index_needs_no_replay_of_python_instructions() {
    let index = b"\x80\x05}\x94\x8c\ttest.rpyc\x94]\x94K\"K\x03\x86\x94as.";
    let file = Fixture::archive(b"abc", index, 0);
    assert_eq!(
        Archive::open(&file.0).unwrap().read("test.rpyc").unwrap(),
        b"abc"
    );
    for invalid in [
        &b"\x80\x05ccopy_reg\n_reconstructor\n."[..],
        b"\x80\x05}\x94\x8c\ttest.rpyc\x94]\x94K\"K\x03h\x01\x87\x94as.",
        b"\x80\x05}\x94\x8c\ttest.rpyc\x94]\x94K\"K\x03R\x94as.",
        b"\x80\x05}\x94\x8c\ttest.rpyc\x94]\x94K\"K\x03\x86\x94as.c",
        b"\x80\x05}\x94\x8c\ttest.rpyc\x94]\x94K\"K\x03\x86\x94as",
    ] {
        let f = Fixture::archive(b"abc", invalid, 0);
        assert!(Archive::open(&f.0).is_err(), "{invalid:?}");
    }
}

fn pair_index(name: &str, offset: u8, size: u8) -> Vec<u8> {
    let mut index = b"\x80\x05}\x94\x8c".to_vec();
    index.push(name.len() as u8);
    index.extend_from_slice(name.as_bytes());
    index.extend_from_slice(&[
        0x94, b']', 0x94, b'K', offset, b'K', size, 0x86, 0x94, b'a', b's', b'.',
    ]);
    index
}

#[test]
fn rejects_ambiguous_paths_and_invalid_member_ranges() {
    for name in [
        "",
        "../other",
        "/absolute",
        "a/./b",
        "a//b",
        "a\\b",
        "C:/evil",
        "a\0b",
        "foo./bar",
    ] {
        let f = Fixture::archive(b"abc", &pair_index(name, 34, 3), 0);
        assert!(Archive::open(&f.0).is_err(), "{name:?}");
    }
    for (offset, len) in [(33, 1), (34, 4), (38, 0)] {
        let f = Fixture::archive(b"abc", &pair_index("a.rpyc", offset, len), 0);
        assert!(Archive::open(&f.0).is_err(), "{offset},{len}");
    }
    let mut index = pair_index("a.rpyc", 34, 3);
    index.pop();
    index.extend_from_slice(&pair_index("a.rpyc", 34, 3)[4..]);
    let f = Fixture::archive(b"abc", &index, 0);
    assert!(Archive::open(&f.0).is_err());
}

#[test]
fn rejects_truncated_bad_or_unsupported_headers_and_incomplete_streams() {
    let f = Fixture::archive(b"abc", &pair_index("a.rpyc", 34, 3), 0);
    let original = fs::read(&f.0).unwrap();
    assert!(Archive::open(&f.0).is_ok());
    for n in [0, 34, original.len() - 1] {
        fs::write(&f.0, &original[..n]).unwrap();
        assert!(Archive::open(&f.0).is_err(), "cut to {n}");
    }
    for (at, value) in [
        (4, b'2'),
        (8, b'0' + 1),
        (25, b'*'),
        (33, b'?'),
        (38, b'\0'),
    ] {
        let mut data = original.clone();
        data[at] = value;
        fs::write(&f.0, data).unwrap();
        assert!(Archive::open(&f.0).is_err(), "at {at}");
    }
}

#[test]
fn discards_media_fragments_after_validating_ranges() {
    let f = Fixture::archive(b"abc", &pair_index("cutscene.mp4", 34, 3), 0);
    let archive = Archive::open(&f.0).unwrap();
    assert!(archive.members["cutscene.mp4"].is_empty());
    let bad = Fixture::archive(b"abc", &pair_index("cutscene.mp4", 34, 4), 0);
    assert!(Archive::open(&bad.0).is_err());
}

#[test]
fn rejects_a_member_mixing_pair_and_triplet_layouts() {
    let index = b"\x80\x05}\x94\x8c\ttest.rpyc\x94]\x94(K\"K\x02C\0\x94\x87\x94K$K\x01\x86\x94es.";
    let f = Fixture::archive(b"abc", index, 0);
    assert!(Archive::open(&f.0).is_err());
}

#[test]
fn accepts_a_member_crossing_frames_and_positive_long_indices() {
    let index = b"\x80\x05\x95\x0f\0\0\0\0\0\0\0}\x94\x8c\ttest.rpyc\x94]\x95\x14\0\0\0\0\0\0\0\x94\x8a\x05\xdd\xff\xff\xff\0\x8a\x05\xfc\xff\xff\xff\0\x86\x94as.";
    let f = Fixture::archive(b"abc", index, u32::MAX);
    assert_eq!(
        Archive::open(&f.0).unwrap().read("test.rpyc").unwrap(),
        b"abc"
    );
}

#[test]
fn rejects_a_frame_ending_in_the_middle_of_an_instruction() {
    // The frame includes the SHORT_BINUNICODE opcode but not its length or data.
    let mut index = b"\x80\x05\x95\x03\0\0\0\0\0\0\0".to_vec();
    index.extend_from_slice(&pair_index("test.rpyc", 34, 3)[2..]);
    let f = Fixture::archive(b"abc", &index, 0);
    assert!(Archive::open(&f.0).is_err());
}

#[test]
fn rejects_excessive_fragmentation_even_for_tiny_members() {
    let mut index = b"\x80\x05}\x94\x8c\ttest.rpyc\x94]\x94(".to_vec();
    for _ in 0..4097 {
        index.extend_from_slice(b"K\"K\x01\x86\x94");
    }
    index.extend_from_slice(b"es.");
    let f = Fixture::archive(b"a", &index, 0);
    assert!(Archive::open(&f.0).is_err());
}

#[test]
fn checks_assembled_size_before_reading_any_member_data() {
    let mut index = b"\x80\x05}\x94\x8c\ttest.rpyc\x94]\x94(".to_vec();
    for _ in 0..65 {
        index.extend_from_slice(b"K\"J\0\0\x10\0\x86\x94");
    }
    index.extend_from_slice(b"es.");
    let f = Fixture::archive(&vec![0; 1024 * 1024], &index, 0);
    let mut archive = Archive::open(&f.0).unwrap();
    // If extraction tries to read the first fragment, it would now report EOF.
    fs::write(&f.0, []).unwrap();
    assert!(archive.read("test.rpyc").unwrap_err().contains("64 MiB"));
}

#[test]
fn rejects_oversized_or_trailing_index_data() {
    let f = Fixture::archive(b"abc", &pair_index("test.rpyc", 34, 3), 0);
    let mut file = fs::OpenOptions::new().write(true).open(&f.0).unwrap();
    file.seek(SeekFrom::End(0)).unwrap();
    file.write_all(b"extra").unwrap();
    assert!(Archive::open(&f.0).is_err());
    file.set_len((16 << 20) + 38).unwrap();
    assert!(Archive::open(&f.0).err().unwrap().contains("16 MiB"));
}

#[test]
fn accepts_index_larger_than_the_decompression_buffer() {
    let mut index = b"\x80\x05}\x94".to_vec();
    for i in 0..1025 {
        let item = pair_index(&format!("chapter/{i}.rpyc"), 34, 3);
        index.extend_from_slice(&item[4..item.len() - 1]);
    }
    index.push(b'.');
    let f = Fixture::archive(b"abc", &index, 0);
    let mut archive = Archive::open(&f.0).unwrap();
    assert_eq!(archive.names().count(), 1025);
    assert_eq!(archive.read("chapter/1024.rpyc").unwrap(), b"abc");
}
