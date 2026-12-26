use super::*;
use flate2::{write::ZlibEncoder, Compression};
use std::io::Write;

fn rpc2(slot: u32) -> Vec<u8> {
    let mut stream = ZlibEncoder::new(Vec::new(), Compression::fast());
    stream.write_all(b"statements").unwrap();
    let packed = stream.finish().unwrap();
    let mut bytes = b"RENPY RPC2".to_vec();
    for field in [slot, 46, packed.len() as u32, 0, 0, 0, 0, 0, 0] {
        bytes.extend(field.to_le_bytes());
    }
    bytes.extend(packed);
    bytes.extend([0; 16]);
    bytes
}

#[test]
fn truncated_out_of_bounds_or_incomplete_streams_fail_before_worker_start() {
    for data in [rpc2(0), rpc2(3), vec![0; 50], b"RENPY RPC2".to_vec()] {
        assert!(Decompiler::default()
            .decode(&data, &|| false)
            .unwrap_err()
            .contains("RPC2"));
    }
    for (index, value) in [(14, u32::MAX), (14, 1), (18, u32::MAX), (18, 3)] {
        let mut data = rpc2(2);
        data[index..index + 4].copy_from_slice(&value.to_le_bytes());
        assert!(Decompiler::default()
            .decode(&data, &|| false)
            .unwrap_err()
            .contains("RPC2"));
    }
}

#[test]
fn accepts_slot_one_alone_prefers_two_and_rejects_overlaps() {
    let mut data = rpc2(1);
    assert_eq!(
        unpack(slot(&data).unwrap(), &|| false).unwrap(),
        b"statements"
    );
    let offset = data.len() - 16;
    data.insert(offset, 7);
    data[22..26].copy_from_slice(&2u32.to_le_bytes());
    data[26..30].copy_from_slice(&(offset as u32).to_le_bytes());
    data[30..34].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(slot(&data).unwrap(), &[7]);
    data[26..30].copy_from_slice(&46u32.to_le_bytes());
    assert!(slot(&data).is_err());
}

#[test]
fn cancellation_does_not_require_the_runtime() {
    assert_eq!(
        Decompiler::default()
            .decode(&rpc2(2), &|| true)
            .unwrap_err(),
        "已取消扫描。"
    );
}

#[cfg(windows)]
#[test]
#[ignore = "Requires prepared worker and SDK fixture directory"]
fn appcontainer_decodes_two_real_games_using_one_worker() {
    let mut worker = Decompiler::default();
    for (game, phrase) in [
        ("hello", "Good morning, [guest]!"),
        ("japanese", "列車に乗る"),
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/v03-fixtures")
            .join(game)
            .join("compiled/game/script.rpyc");
        let bytes = std::fs::read(path).unwrap();
        let source = worker.decode(&bytes, &|| false).unwrap().source;
        assert!(source.contains(phrase), "{game}");
        assert_eq!(crate::extract::extract("script.rpyc", &source).len(), 10);
    }
}
