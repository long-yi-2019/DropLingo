//! Run each ignored test separately to measure the test process's peak working set.
use super::*;
use std::time::Instant;

#[cfg(windows)]
fn peak_mib() -> f64 {
    use windows_sys::Win32::System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let len = std::mem::size_of_val(&counters) as u32;
    // SAFETY: The current process handle is valid and the output buffer
    // matches the size and layout expected by the Windows API.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, len) };
    assert_ne!(ok, 0);
    counters.PeakWorkingSetSize as f64 / 1_048_576.0
}

fn target(id: usize) -> String {
    format!("第 {id:06} 条，请跟我来，[name]。")
}

fn translate(db: &mut Store, start: usize, end: usize) {
    for first in (start..end).step_by(24) {
        let batch: Vec<_> = (first..(first + 24).min(end))
            .map(|id| update(id, &target(id)))
            .collect();
        db.save(&batch).unwrap();
    }
}

fn exercise(total: usize) {
    let project = Project::new();
    let start = Instant::now();
    let mut db = project.open("星夜", "expert");
    let rows = (0..total).map(|id| Seed {
        id,
        source: format!("Line {id:06}. Please follow me, [name]."),
        scene: format!("Chapter {}", id / 100),
        speaker: "n".into(),
        ambiguous: id % 1_000 == 0,
    });
    db.start("script", "signature", "{}", rows, false).unwrap();
    let seeded = start.elapsed();
    let cutoff = total / 48 * 24;
    translate(&mut db, 0, cutoff);
    drop(db);

    let resuming = Instant::now();
    let mut db = project.open("星夜", "expert");
    let saved = db.status().unwrap().unwrap();
    assert_eq!((saved.done, saved.total), (cutoff, total));
    let restored = db.translated().unwrap();
    assert_eq!(restored.len(), cutoff);
    for id in 0..cutoff {
        assert_eq!(restored[&id], target(id));
    }
    drop(restored);
    let pending = db.page("", "pending", "", 0, 24).unwrap();
    assert_eq!(
        (pending.total, pending.rows[0].id),
        (total - cutoff, cutoff)
    );
    let resumed = resuming.elapsed();

    translate(&mut db, cutoff, total);
    let paging = Instant::now();
    for offset in (0..240).step_by(24) {
        let status = db.status().unwrap().unwrap();
        assert_eq!((status.done, status.flagged), (total, total / 1000));
        let page = db.page("", "all", "", offset, 24).unwrap();
        assert_eq!((page.total, page.rows[0].id), (total, offset));
    }
    let per_page = paging.elapsed() / 10;
    let all = db.translated().unwrap();
    assert_eq!(all.len(), total);
    for id in 0..total {
        assert_eq!(all[&id], target(id));
    }
    let searching = Instant::now();
    let last = db.page(&target(total - 1), "done", "", 0, 24).unwrap();
    assert_eq!((last.total, last.rows[0].id), (1, total - 1));
    let searched = searching.elapsed();
    drop(db);
    let elapsed = start.elapsed();
    let bytes = fs::read_dir(project.0.join("data/workspaces"))
        .unwrap()
        .map(|f| f.unwrap().metadata().unwrap().len())
        .sum::<u64>();
    eprintln!("{total} rows, 24 per commit, closed after {cutoff}, seed={seeded:.3?} resume+verify={resumed:.3?} status+page={per_page:.3?} search={searched:.3?} total={elapsed:.3?} db={bytes} B");
    #[cfg(windows)]
    eprintln!("peak working set = {:.1} MiB", peak_mib());
}

#[test]
#[ignore = "SQLite stress test, run in a dedicated process"]
fn workspace_100k() {
    exercise(100_000);
}

#[test]
#[ignore = "SQLite stress test, run in a dedicated process"]
fn workspace_300k() {
    exercise(300_000);
}
