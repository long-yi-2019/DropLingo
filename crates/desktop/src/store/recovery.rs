use super::*;

pub(crate) const QUEUED: &str = "格式待补译，暂时保留原文";
pub(crate) const FAILED: &str = "格式未修复，保留原文";

#[derive(Debug, Default, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recovery {
    pub repaired: usize,
    pub queued: usize,
    pub unresolved: usize,
    pub wait_seconds: u64,
}

// This runs at every progress checkpoint. SQLite may otherwise choose entries
// as the outer loop, scanning the entire game for each batch. CROSS JOIN
// keeps the sparse repair set first, with one primary-key lookup per repair.
const SUMMARY: &str = "SELECT count(*) FILTER (WHERE target IS NOT NULL AND NOT locked
            AND issue NOT GLOB '模型拒译（*' AND issue NOT GLOB '格式*'),
            count(*) FILTER (WHERE issue=?2), count(*) FILTER (WHERE issue=?3)
     FROM repair_attempts r CROSS JOIN entries e ON e.mode=r.mode AND e.id=r.id
     WHERE r.mode=?1";

pub(super) fn summary(db: &Connection, mode: &str) -> rusqlite::Result<Recovery> {
    db.query_row(SUMMARY, params![mode, QUEUED, FAILED], |r| {
        Ok(Recovery {
            repaired: r.get(0)?,
            queued: r.get(1)?,
            unresolved: r.get(2)?,
            wait_seconds: 0,
        })
    })
}
impl Store {
    pub(crate) fn recovery(&self) -> Result<Recovery, String> {
        self.read(summary)
    }
    pub(crate) fn attempts(&self) -> Result<HashMap<usize, usize>, String> {
        self.read(|db, mode| {
            let mut q = db.prepare("SELECT id,attempts FROM repair_attempts WHERE mode=?")?;
            let rows = q.query_map([mode], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect()
        })
    }
    pub(crate) fn repair_queue(&self) -> Result<Vec<usize>, String> {
        self.read(|db, mode| {
            let mut q = db.prepare(
                "SELECT id FROM entries WHERE mode=? AND issue=? AND NOT locked ORDER BY id",
            )?;
            let rows = q.query_map(params![mode, QUEUED], |r| r.get(0))?;
            rows.collect()
        })
    }
    pub(crate) fn checkpoint_repair(
        &mut self,
        drafts: &[(usize, String)],
        declined: &[Update],
        attempts: &[(usize, usize)],
    ) -> Result<(), String> {
        self.write_batch(declined, &[], None, &[], false, (drafts, attempts))
    }
}

#[test]
fn progress_summary_scales_with_repairs_not_game_length() -> rusqlite::Result<()> {
    // Compare VM instructions instead of relying on machine-specific timings.
    let db = Connection::open_in_memory()?;
    db.execute_batch(
        "CREATE TABLE entries(mode TEXT, id INTEGER, target TEXT, locked INTEGER,
             issue TEXT, PRIMARY KEY(mode,id)) WITHOUT ROWID;
         CREATE TABLE repair_attempts(mode TEXT, id INTEGER, attempts INTEGER,
             PRIMARY KEY(mode,id)) WITHOUT ROWID;
         INSERT INTO entries VALUES ('quality',0,'ok',0,'');
         INSERT INTO repair_attempts VALUES ('quality',0,1);",
    )?;
    let steps = || -> rusqlite::Result<i32> {
        let mut stmt = db.prepare(SUMMARY)?;
        let repaired: i64 = stmt.query_row(params!["quality", QUEUED, FAILED], |r| r.get(0))?;
        assert_eq!(repaired, 1);
        Ok(stmt.get_status(rusqlite::StatementStatus::VmStep))
    };
    let short = steps()?;
    db.execute_batch(
        "WITH RECURSIVE ids(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM ids WHERE n<10000)
         INSERT INTO entries SELECT 'quality',n,'ok',0,'' FROM ids;",
    )?;
    let long = steps()?;
    assert!(
        long <= short * 2,
        "VM steps with one repair increased from {short} to {long}"
    );
    Ok(())
}
