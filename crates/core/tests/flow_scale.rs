//! Run separately with cargo test --release -p droplingo-core --test flow_scale
//! -- --ignored --nocapture --test-threads=1. The timed region covers scan only.
use droplingo_core::{Game, Kind};
use std::{fs, io::Write, time::Instant};

fn check_scan(lines: usize) {
    const LINES_PER_SECTION: usize = 500;
    let sections = lines / LINES_PER_SECTION;
    let root = std::env::temp_dir().join(format!("droplingo-flow-{}-{lines}", std::process::id()));
    let dir = root.join("game");
    let script = dir.join("script.rpy");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&dir).unwrap();
    {
        let mut out = std::io::BufWriter::new(fs::File::create(&script).unwrap());
        for section in 0..sections {
            writeln!(out, "screen journal_{section}():").unwrap();
            writeln!(out, "    $ hint = \"Find the key to door {section}.\"").unwrap();
            writeln!(out, "    text hint").unwrap();
            writeln!(out, "label chapter_{section}:").unwrap();
            for line in 4..LINES_PER_SECTION {
                writeln!(out, "    \"A line of dialogue {section} / {line}.\"").unwrap();
            }
        }
        out.flush().unwrap();
    }
    let game = Game::open(&root).unwrap();
    let start = Instant::now();
    let result = game.scan();
    let elapsed = start.elapsed();
    fs::remove_file(script).unwrap();
    fs::remove_dir(dir).unwrap();
    fs::remove_dir(root).unwrap();
    let scan = result.unwrap();
    eprintln!(
        "{lines} lines, {} keys, {} added by flow analysis, {} uncertain, {elapsed:.3?}",
        scan.entries.len(),
        scan.flow.added,
        scan.uncertain,
    );
    assert_eq!(scan.entries.len(), lines - 3 * sections);
    assert_eq!(scan.entries.len(), scan.scenes.len());
    assert_eq!(scan.original_unique, scan.entries.len());
    assert_eq!(scan.uncertain, 0);
    assert_eq!(scan.flow.sites, sections);
    assert_eq!(scan.flow.resolved, sections);
    assert_eq!(scan.flow.added, sections);
    assert!(!scan.flow.truncated);
    assert_eq!(
        scan.entries
            .iter()
            .filter(|e| e.kind == Kind::Interface && e.source.starts_with("Find the key to door "))
            .count(),
        sections
    );
}

#[test]
#[ignore = "offline scale test"]
fn flow_scan_100k_lines() {
    check_scan(100_000)
}

#[test]
#[ignore = "offline scale test"]
fn flow_scan_300k_lines() {
    check_scan(300_000)
}
