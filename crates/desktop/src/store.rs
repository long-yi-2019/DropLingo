//! One local database per game, with a current task and one previous translation per mode.
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
mod history;
pub(crate) mod recovery;
type Checkpoint<'a> = (&'a [(usize, String)], &'a [(usize, usize)]);
pub mod memory;
pub mod patches;
pub(crate) mod reuse;
pub use history::{NotePage, NoteRow};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

// These are durable diagnostic codes in entries.issue. Only the runner
// writes them. Neither a source nor a target string is a refusal signal.
pub(crate) const REFUSED_INITIAL: &str = "模型拒译（初译），已保留原文";
pub(crate) const REFUSED_REVIEW: &str = "模型拒译（校对），已保留草稿";
pub(crate) const REFUSED_POLISH: &str = "模型拒译（精校），已保留草稿";
pub(crate) const INVALID_RETRY: &str = "格式未修复（重译），已保留已有译文";
pub(crate) const REFUSED_RETRY: &str = "模型拒译（重译），已保留已有译文";
pub(crate) fn is_refused(issue: &str) -> bool {
    issue.starts_with("模型拒译（")
        || matches!(issue, recovery::FAILED | recovery::QUEUED | INVALID_RETRY)
}

#[derive(Debug)]
pub struct Status {
    pub usage: droplingo_model::usage::Usage,
    pub reused: usize,
    pub source: String,
    pub signature: String,
    pub options: String,
    pub done: usize,
    pub total: usize,
    pub installed: bool,
    pub flagged: usize,
    pub refused: usize,
    pub recovery: recovery::Recovery,
    pub corrected: usize,
    pub stage: String,
    pub stage_done: usize,
    pub stage_total: usize,
}

#[derive(Default)]
pub(crate) struct StartPolicy {
    pub keep_locked: bool,
    pub refresh: bool,
    pub stamps: Vec<String>,
    pub inherited: HashMap<usize, memory::Inherited>,
    pub references: HashMap<usize, (String, String)>,
}

pub struct Seed {
    pub id: usize,
    pub source: String,
    pub speaker: String,
    pub scene: String,
    pub ambiguous: bool,
}

#[derive(Clone)]
pub struct Update {
    pub id: usize,
    pub target: String,
    pub locked: bool,
    pub issue: String,
}

#[derive(Debug, Serialize)]
pub struct Page {
    pub total: usize,
    pub rows: Vec<Row>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub original_target: String,
    pub id: usize,
    pub source: String,
    pub target: String,
    pub speaker: String,
    pub scene: String,
    pub ambiguous: bool,
    pub locked: bool,
    pub issue: String,
}

pub struct Store {
    db: Connection,
    mode: String,
    revision: i64,
}

const STALE: &str = "翻译工作区已在其他窗口变更，请重新选择游戏。";

// Ambiguous strings already count as flagged, even after their issue clears.
fn flag_delta(ambiguous: bool, had_issue: bool, issue: &str) -> i64 {
    i64::from(ambiguous || !issue.is_empty()) - i64::from(ambiguous || had_issue)
}

fn database_error(err: rusqlite::Error) -> String {
    use rusqlite::ErrorCode::*;
    match err.sqlite_error_code() {
        Some(DatabaseBusy | DatabaseLocked) => "工作区忙，请稍后重试。",
        Some(DatabaseCorrupt | NotADatabase) => "工作区数据库损坏，请保留原文件。",
        _ => "无法读写翻译工作区，请检查目录权限和磁盘空间。",
    }
    .into()
}

impl Store {
    pub fn open(root: &Path, game: &Path, mode: &str) -> Result<Self, String> {
        let folder = root.join("workspaces");
        fs::create_dir_all(&folder).map_err(|_| "无法创建翻译工作区，请检查目录权限。")?;
        let (game_id, name) = memory::workspace(game)?;
        let mut db =
            Connection::open(folder.join(format!("{game_id}.sqlite3"))).map_err(database_error)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=FULL;
             CREATE TABLE IF NOT EXISTS patch_profile (
                 id INTEGER PRIMARY KEY CHECK(id=1),revision TEXT NOT NULL,scan TEXT NOT NULL,
                 fonts TEXT NOT NULL,terms TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS patch_backups (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,created INTEGER NOT NULL,
                 revision TEXT NOT NULL UNIQUE,scan TEXT NOT NULL,n INTEGER NOT NULL,payload BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS tasks (
                 mode TEXT PRIMARY KEY,
                 revision INTEGER NOT NULL DEFAULT 0,
                 source TEXT,
                 signature TEXT,
                 options TEXT,
                 total INTEGER NOT NULL DEFAULT 0,
                 done INTEGER NOT NULL DEFAULT 0,
                 flagged INTEGER NOT NULL DEFAULT 0,
                 installed INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS entries (
                 mode TEXT NOT NULL,
                 id INTEGER NOT NULL,
                 source TEXT NOT NULL,
                 speaker TEXT NOT NULL,
                 scene TEXT NOT NULL,
                 ambiguous INTEGER NOT NULL,
                 target TEXT,
                 locked INTEGER NOT NULL DEFAULT 0,
                 issue TEXT NOT NULL DEFAULT '',
                 PRIMARY KEY(mode, id),
                 UNIQUE(mode, source)
             ) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS chapters ON entries(mode, scene, id);
             CREATE INDEX IF NOT EXISTS refused_entries ON entries(mode,id)
                 WHERE issue GLOB '模型拒译（*';
             CREATE TABLE IF NOT EXISTS analysis_cache(
                 id INTEGER PRIMARY KEY CHECK(id=1), scope TEXT NOT NULL, payload TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS game_usage(id INTEGER PRIMARY KEY CHECK(id=1),details TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS story_memory(
                 mode TEXT NOT NULL,id INTEGER NOT NULL,text TEXT NOT NULL,PRIMARY KEY(mode,id)
             ) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS local_answers(
                 mode TEXT NOT NULL, stage TEXT NOT NULL, slot INTEGER NOT NULL,
                 digest BLOB NOT NULL, content TEXT NOT NULL,
                 PRIMARY KEY(mode,stage,slot)
             ) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS local_hits(mode TEXT PRIMARY KEY,n INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS pipeline(
                 mode TEXT PRIMARY KEY, stage TEXT NOT NULL, position INTEGER NOT NULL, total INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS originals(
                 mode TEXT NOT NULL, id INTEGER NOT NULL, target TEXT NOT NULL, PRIMARY KEY(mode,id)
             ) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS revision_counts(mode TEXT PRIMARY KEY,n INTEGER NOT NULL);
             CREATE TRIGGER IF NOT EXISTS remember_original AFTER INSERT ON originals BEGIN
                 INSERT INTO revision_counts(mode,n) VALUES(new.mode,1) ON CONFLICT(mode) DO UPDATE SET n=n+1;
             END;
             CREATE TRIGGER IF NOT EXISTS forget_original AFTER DELETE ON originals BEGIN
                 UPDATE revision_counts SET n=n-1 WHERE mode=old.mode;
             END;
             CREATE TABLE IF NOT EXISTS repair_attempts(
                 mode TEXT NOT NULL,id INTEGER NOT NULL,attempts INTEGER NOT NULL,PRIMARY KEY(mode,id)
             ) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS format_entries ON entries(mode,issue,id) WHERE issue GLOB '格式*';
             CREATE TABLE IF NOT EXISTS review_queue(
                 mode TEXT NOT NULL, id INTEGER NOT NULL, target TEXT NOT NULL, PRIMARY KEY(mode,id)
             ) WITHOUT ROWID;",
        )
        .map_err(database_error)?;
        memory::init(&mut db, &name).map_err(database_error)?;
        db.execute("INSERT OR IGNORE INTO tasks(mode) VALUES (?)", [mode])
            .map_err(database_error)?;
        if !db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM revision_counts WHERE mode=?)",
                [mode],
                |r| r.get::<_, bool>(0),
            )
            .map_err(database_error)?
        {
            db.execute("INSERT OR IGNORE INTO revision_counts(mode,n) SELECT ?1,count(*) FROM originals WHERE mode=?1",[mode]).map_err(database_error)?;
        }
        let revision = db
            .query_row("SELECT revision FROM tasks WHERE mode=?", [mode], |row| {
                row.get(0)
            })
            .map_err(database_error)?;
        Ok(Self {
            db,
            mode: mode.into(),
            revision,
        })
    }

    // Every method reads a consistent snapshot. In particular the revision
    // check and pagination queries must see the same set of translations.
    fn read<T>(
        &self,
        f: impl FnOnce(&Connection, &str) -> rusqlite::Result<T>,
    ) -> Result<T, String> {
        let tx = self.db.unchecked_transaction().map_err(database_error)?;
        let current: i64 = tx
            .query_row(
                "SELECT revision FROM tasks WHERE mode=?",
                [&self.mode],
                |row| row.get(0),
            )
            .map_err(database_error)?;
        if current != self.revision {
            return Err(STALE.into());
        }
        f(&tx, &self.mode).map_err(database_error)
    }

    // A writer must still own the revision it opened before a slow request.
    // Keep this token even after clear(), so old handles cannot start over.
    fn change(
        &mut self,
        f: impl FnOnce(&Connection, &str) -> Result<(), String>,
    ) -> Result<(), String> {
        let tx = self.db.transaction().map_err(database_error)?;
        let changed = tx
            .execute(
                "UPDATE tasks SET revision=revision+1 WHERE mode=? AND revision=?",
                params![self.mode, self.revision],
            )
            .map_err(database_error)?;
        if changed == 0 {
            return Err(STALE.into());
        }
        f(&tx, &self.mode)?;
        tx.commit().map_err(database_error)?;
        self.revision += 1;
        Ok(())
    }

    pub fn status(&self) -> Result<Option<Status>, String> {
        self.read(|db, mode| {
            db.query_row(
                "SELECT source,signature,options,installed,tasks.total,done,flagged,
                    coalesce(stage,'translating'),coalesce(position,0),coalesce(pipeline.total,tasks.total),
                    coalesce((SELECT n FROM revision_counts WHERE mode=?1),0),
                    (SELECT count(*) FROM entries WHERE mode=?1 AND (issue GLOB '模型拒译（*' OR issue GLOB '格式*'))
                 FROM tasks LEFT JOIN pipeline USING(mode) WHERE mode=?1 AND source IS NOT NULL",
                [mode],
                |row| {
                    Ok(Status {
                    usage:history::usage(db)?,
                        reused: reuse::hits(db, mode)?,
                        source: row.get(0)?,
                        signature: row.get(1)?,
                        options: row.get(2)?,
                        installed: row.get(3)?,
                        refused: row.get(11)?,
                        recovery:recovery::summary(db,mode)?,
                        total: row.get(4)?,
                        done: row.get(5)?,
                        flagged: row.get(6)?, stage:row.get(7)?,stage_done:row.get(8)?,stage_total:row.get(9)?,corrected:row.get(10)?,
                    })
                },
            )
            .optional()
        })
    }

    /// The caller supplies the scan fingerprint and a non-secret options JSON.
    /// Provider credentials are not part of the task data.
    pub fn start(
        &mut self,
        source: &str,
        signature: &str,
        options: &str,
        rows: impl Iterator<Item = Seed>,
        keep_locked: bool,
    ) -> Result<(), String> {
        self.start_with_memory(
            source,
            signature,
            options,
            rows,
            StartPolicy {
                keep_locked,
                ..StartPolicy::default()
            },
            &[],
        )
    }

    pub(crate) fn start_with_memory(
        &mut self,
        source: &str,
        signature: &str,
        options: &str,
        rows: impl Iterator<Item = Seed>,
        mut policy: StartPolicy,
        notes: &[droplingo_model::MemoryNote],
    ) -> Result<(), String> {
        self.change(|db, mode| {
            memory::archive(db, mode).map_err(database_error)?;
            reset_pipeline(db, mode, true)?;
            db.execute("DELETE FROM local_hits WHERE mode=?", [mode])
                .map_err(database_error)?;
            // An interrupted forced retranslation must not pick up stale
            // answers when resumed, including rows beyond the last commit.
            if policy.refresh {
                db.execute("DELETE FROM local_answers WHERE mode=?", [mode])
                    .map_err(database_error)?;
            }
            let retain = policy.keep_locked
                && db
                    .query_row(
                        "SELECT source IS ? FROM tasks WHERE mode=?",
                        [source, mode],
                        |r| r.get(0),
                    )
                    .map_err(database_error)?;
            db.execute(
                "DELETE FROM entries WHERE mode=? AND NOT (? AND locked)",
                params![mode, retain],
            )
            .map_err(database_error)?;
            let mut insert = db.prepare(
                "INSERT INTO entries(mode,id,source,speaker,scene,ambiguous,stamp) VALUES(?,?,?,?,?,?,?)
                 ON CONFLICT(mode,id) DO UPDATE SET
                     speaker=excluded.speaker, scene=excluded.scene, ambiguous=excluded.ambiguous,
                     stamp=excluded.stamp, inherited=0
                 WHERE entries.source=excluded.source"
            ).map_err(database_error)?;
            let mut inherit = db.prepare(
                "UPDATE entries SET target=?,locked=?,manual=?,issue=?,inherited=1 WHERE mode=? AND id=?"
            ).map_err(database_error)?;
            let reused = policy.inherited.len();
            let mut count = 0;
            for row in rows {
                if row.id != count {
                    return Err("原文序号不连续，请重新扫描。".into());
                }
                let changed = insert
                    .execute(params![
                        mode,
                        row.id,
                        row.source,
                        row.speaker,
                        row.scene,
                        row.ambiguous,
                        policy.stamps.get(row.id).map_or("", String::as_str)
                    ])
                    .map_err(database_error)?;
                if changed == 0 {
                    return Err("锁定译文的原文已变更，请重新扫描。".into());
                }
                if let Some(old) = policy.inherited.remove(&row.id) {
                    droplingo_core::validate(&row.source, &old.target)?;
                    inherit.execute(params![
                        old.target, old.locked, old.manual, old.issue, mode, row.id
                    ]).map_err(database_error)?;
                }
                count += 1;
            }
            if count == 0 {
                return Err("没有可翻译的条目。".into());
            }
            if !policy.inherited.is_empty() || (!policy.stamps.is_empty() && policy.stamps.len() != count) {
                return Err("复用条目与新原文不匹配，请重新预览。".into());
            }
            if retain {
                db.execute(
                    "DELETE FROM entries WHERE mode=? AND id>=?",
                    params![mode, count],
                )
                .map_err(database_error)?;
            }
            if reused > 0 {
                reuse::save(db, mode, &[reuse::Answer::Hit(reused)])?;
            }
            memory::save_references(db, mode, &policy.references)?;
            history::replace(db, mode, notes)?;
            // Count once on creation, including retained locks. Subsequent
            // edits update these counters inside their own batch transaction.
            db.execute(
                "UPDATE tasks SET source=?1,signature=?2,options=?3,installed=0,
                    (total,done,flagged)=(SELECT count(*),count(target),
                    count(*) FILTER(WHERE ambiguous OR issue<>'') FROM entries WHERE mode=?4)
                 WHERE mode=?4",
                [source, signature, options, mode],
            )
            .map_err(database_error)?;
            Ok(())
        })
    }

    pub fn clear(&mut self) -> Result<(), String> {
        let _lease = self.exclusive_ledger()?;
        self.change(|db, mode| {
            reset_pipeline(db, mode, true)?;
            memory::clear(db, mode).map_err(database_error)?;
            history::replace(db, mode, &[])?;
            if mode == "quality" || mode == "expert" {
                db.execute("DELETE FROM analysis_cache", [])
                    .map_err(database_error)?;
            }
            db.execute("DELETE FROM local_answers WHERE mode=?", [mode])
                .map_err(database_error)?;
            db.execute("DELETE FROM local_hits WHERE mode=?", [mode])
                .map_err(database_error)?;
            db.execute("DELETE FROM entries WHERE mode=?", [mode])
                .map_err(database_error)?;
            db.execute(
                "UPDATE tasks SET source=NULL,signature=NULL,options=NULL,
                        installed=0,total=0,done=0,flagged=0 WHERE mode=?",
                [mode],
            )
            .map_err(database_error)?;
            Ok(())
        })
    }

    pub(crate) fn translated_ids(&self) -> Result<HashSet<usize>, String> {
        self.read(|db, mode| {
            let mut query =
                db.prepare("SELECT id FROM entries WHERE mode=? AND target IS NOT NULL")?;
            let ids = query.query_map([mode], |r| r.get(0))?;
            ids.collect()
        })
    }

    pub fn translated(&self) -> Result<HashMap<usize, String>, String> {
        self.read(|db, mode| {
            let mut stmt =
                db.prepare("SELECT id,target FROM entries WHERE mode=? AND target IS NOT NULL")?;
            let rows = stmt.query_map([mode], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect()
        })
    }

    pub(crate) fn manual_ids(&self) -> Result<HashSet<usize>, String> {
        self.read(|db, mode| {
            let mut stmt = db.prepare("SELECT id FROM entries WHERE mode=? AND manual")?;
            let rows = stmt.query_map([mode], |r| r.get(0))?;
            rows.collect()
        })
    }

    pub fn locked(&self) -> Result<HashSet<usize>, String> {
        self.read(|db, mode| {
            let mut stmt = db.prepare("SELECT id FROM entries WHERE mode=? AND locked")?;
            let rows = stmt.query_map([mode], |r| r.get(0))?;
            rows.collect()
        })
    }

    pub(crate) fn refused_ids(&self) -> Result<HashSet<usize>, String> {
        self.read(|db, mode| {
            let mut query =
                db.prepare("SELECT id FROM entries WHERE mode=? AND (issue GLOB '模型拒译（*' OR issue GLOB '格式*')")?;
            let ids = query.query_map([mode], |row| row.get(0))?;
            ids.collect()
        })
    }

    pub(crate) fn refused_at(&self, id: usize) -> Result<bool, String> {
        self.read(|db,mode|db.query_row(
            "SELECT EXISTS(SELECT 1 FROM entries WHERE mode=? AND id=? AND (issue GLOB '模型拒译（*' OR issue GLOB '格式*'))",
            params![mode,id],|row|row.get(0)))
    }

    pub(crate) fn all_refused(&self) -> Result<bool, String> {
        self.read(|db, mode| {
            db.query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM entries WHERE mode=? AND issue NOT IN (?,?,?))",
                params![mode, REFUSED_INITIAL, recovery::FAILED, recovery::QUEUED],
                |r| r.get(0),
            )
        })
    }

    pub fn save(&mut self, updates: &[Update]) -> Result<(), String> {
        self.write_batch(updates, &[], None, &[], self.mode == "expert", (&[], &[]))
    }

    pub(crate) fn save_auto(
        &mut self,
        updates: &[Update],
        originals: &[(usize, String)],
        stage: Option<(&str, usize, usize)>,
    ) -> Result<(), String> {
        self.commit_batch(updates, originals, stage, &[])
    }

    pub(crate) fn commit_batch(
        &mut self,
        updates: &[Update],
        originals: &[(usize, String)],
        stage: Option<(&str, usize, usize)>,
        answers: &[reuse::Answer],
    ) -> Result<(), String> {
        self.write_batch(updates, originals, stage, answers, false, (&[], &[]))
    }

    fn write_batch(
        &mut self,
        updates: &[Update],
        originals: &[(usize, String)],
        stage: Option<(&str, usize, usize)>,
        answers: &[reuse::Answer],
        manual: bool,
        (drafts, attempts): Checkpoint<'_>,
    ) -> Result<(), String> {
        self.change(|db, mode| {
            if !attempts.is_empty() {
                let mut q = db
                    .prepare_cached(
                        "INSERT OR REPLACE INTO repair_attempts(mode,id,attempts) VALUES(?,?,?)",
                    )
                    .map_err(database_error)?;
                for (id, n) in attempts {
                    q.execute(params![mode, id, n]).map_err(database_error)?;
                }
            }
            if !drafts.is_empty() {
                let mut q = db
                    .prepare_cached(
                        "INSERT OR REPLACE INTO review_queue(mode,id,target)
                     SELECT mode,id,?3 FROM entries
                     WHERE mode=?1 AND id=?2 AND target IS NULL AND NOT locked",
                    )
                    .map_err(database_error)?;
                for (id, target) in drafts {
                    if q.execute(params![mode, id, target])
                        .map_err(database_error)?
                        != 1
                    {
                        return Err(STALE.into());
                    }
                }
                if updates.is_empty() {
                    return Ok(());
                }
            }
            reuse::save(db, mode, answers)?;
            let mut seen = HashSet::with_capacity(updates.len());
            let (mut completed, mut flagged) = (0_i64, 0_i64);
            let mut lookup = db
                .prepare_cached(
                    "SELECT source, target IS NULL, ambiguous, issue<>''
                     FROM entries WHERE mode=? AND id=?",
                )
                .map_err(database_error)?;
            for item in updates {
                if !seen.insert(item.id) {
                    return Err("译文批次含重复条目。".into());
                }
                let (source, pending, ambiguous, issue): (String, bool, bool, bool) = lookup
                    .query_row(params![mode, item.id], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                    })
                    .optional()
                    .map_err(database_error)?
                    .ok_or("找不到对应原文，请重新扫描。")?;
                droplingo_core::validate(&source, &item.target)?;
                // An expert's selected retranslation commits all chosen rows
                // together, without the main pipeline's draft checkpoints.
                if item.issue == recovery::FAILED {
                    db.execute(
                        "INSERT OR IGNORE INTO repair_attempts(mode,id,attempts) VALUES(?,?,0)",
                        params![mode, item.id],
                    )
                    .map_err(database_error)?;
                }
                completed += i64::from(pending);
                flagged += flag_delta(ambiguous, issue, &item.issue);
            }
            let mut save = db
                .prepare_cached(
                    "UPDATE entries SET target=?1,locked=?2,issue=?3,
                       manual=CASE WHEN target IS ?1 THEN manual ELSE ?4 END,
                       inherited=inherited AND target IS ?1
                     WHERE mode=?5 AND id=?6",
                )
                .map_err(database_error)?;
            for item in updates {
                save.execute(params![
                    item.target,
                    item.locked,
                    item.issue,
                    manual,
                    mode,
                    item.id
                ])
                .map_err(database_error)?;
            }
            let mut remember = db
                .prepare_cached("INSERT OR IGNORE INTO originals(mode,id,target) VALUES(?,?,?)")
                .map_err(database_error)?;
            for (id, text) in originals {
                if !seen.contains(id) {
                    return Err("自动修订记录与译文不匹配。".into());
                }
                remember
                    .execute(params![mode, id, text])
                    .map_err(database_error)?;
            }
            let mut discard = db
                .prepare_cached("DELETE FROM review_queue WHERE mode=? AND id=?")
                .map_err(database_error)?;
            let mut restored = db
                .prepare_cached("DELETE FROM originals WHERE mode=? AND id=? AND target=?")
                .map_err(database_error)?;
            for u in updates {
                discard
                    .execute(params![mode, u.id])
                    .map_err(database_error)?;
                restored
                    .execute(params![mode, u.id, u.target])
                    .map_err(database_error)?;
            }
            if let Some((name, position, total)) = stage {
                if position > total {
                    return Err("阶段进度超出范围。".into());
                }
                db.execute(
                    "INSERT OR REPLACE INTO pipeline(mode,stage,position,total) VALUES(?,?,?,?)",
                    params![mode, name, position, total],
                )
                .map_err(database_error)?;
            }
            if updates.is_empty() {
                return Ok(());
            }
            db.execute(
                "UPDATE tasks SET installed=0, done=done+?, flagged=flagged+? WHERE mode=?",
                params![completed, flagged, mode],
            )
            .map_err(database_error)?;
            Ok(())
        })
    }

    pub fn installed(&mut self, value: bool) -> Result<(), String> {
        self.change(|db, mode| {
            if value {
                // Ren'Py can only use one DropLingo patch at a time.
                db.execute(
                    "UPDATE tasks SET installed=0, revision=revision+1 WHERE mode<>? AND installed",
                    [mode],
                )
                .map_err(database_error)?;
            }
            db.execute(
                "UPDATE tasks SET installed=? WHERE mode=?",
                params![value, mode],
            )
            .map_err(database_error)?;
            Ok(())
        })
    }

    pub fn update_options(&mut self, signature: &str, options: &str) -> Result<(), String> {
        self.update_options_and_issues(signature, options, &[])
    }

    pub(crate) fn counters(&self) -> Result<(usize, usize, usize), String> {
        self.read(|db,mode|db.query_row("SELECT done,flagged,coalesce((SELECT n FROM revision_counts WHERE mode=?1),0) FROM tasks WHERE mode=?1",[mode],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))))
    }
    pub(crate) fn range(
        &self,
        start: usize,
        end: usize,
    ) -> Result<Vec<(usize, String, String)>, String> {
        self.read(|db, mode| {
            let mut q = db.prepare(
                "SELECT id,target,issue FROM entries WHERE mode=? AND id>=? AND id<? ORDER BY id",
            )?;
            let rows = q.query_map(params![mode, start, end], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
            rows.collect()
        })
    }
    pub fn translated_issues(&self) -> Result<Vec<(usize, String, String)>, String> {
        self.read(|db, mode| {
            let mut stmt = db.prepare(
                "SELECT id,target,issue FROM entries WHERE mode=? AND target IS NOT NULL ORDER BY id",
            )?;
            let rows = stmt.query_map([mode], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
            rows.collect()
        })
    }

    pub fn update_options_and_issues(
        &mut self,
        signature: &str,
        options: &str,
        issues: &[(usize, &str)],
    ) -> Result<(), String> {
        self.configure(signature, options, issues, &[])
    }

    pub(crate) fn configure(
        &mut self,
        signature: &str,
        options: &str,
        issues: &[(usize, &str)],
        notes: &[droplingo_model::MemoryNote],
    ) -> Result<(), String> {
        self.change(|db, mode| {
            history::replace(db,mode,notes)?;
            reset_pipeline(db,mode,false)?;
            let mut lookup = db.prepare(
                "SELECT ambiguous,issue<>'' FROM entries WHERE mode=? AND id=? AND target IS NOT NULL",
            ).map_err(database_error)?;
            let mut update = db.prepare("UPDATE entries SET issue=? WHERE mode=? AND id=?")
                .map_err(database_error)?;
            let mut flagged = 0_i64;
            for &(id, issue) in issues {
                let (ambiguous, had_issue): (bool, bool) = lookup
                    .query_row(params![mode, id], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()
                    .map_err(database_error)?
                    .ok_or("找不到对应译文，请重新打开工作区。")?;
                flagged += flag_delta(ambiguous, had_issue, issue);
                update.execute(params![issue, mode, id]).map_err(database_error)?;
            }
            db.execute(
                "UPDATE tasks SET signature=?, options=?, flagged=flagged+? WHERE mode=?",
                params![signature, options, flagged, mode],
            )
            .map_err(database_error)?;
            Ok(())
        })
    }

    pub fn page(
        &self,
        query: &str,
        filter: &str,
        scene: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Page, String> {
        if !(1..=200).contains(&limit) {
            return Err("每页应显示 1 到 200 条译文。".into());
        }
        let (condition, counter) = match filter {
            "all" => ("1", Some("total")),
            "pending" => ("target IS NULL", Some("total-done")),
            "done" => ("target IS NOT NULL", Some("done")),
            "locked" => ("locked", None),
            "flagged" => ("(ambiguous OR issue <> '')", Some("flagged")),
            "refused" => ("(issue GLOB '模型拒译（*' OR issue GLOB '格式*')", None),
            "corrected" => (
                "EXISTS (SELECT 1 FROM originals o WHERE o.mode=entries.mode AND o.id=entries.id)",
                None,
            ),
            _ => return Err("未知的译文筛选条件。".into()),
        };
        // Only fixed SQL fragments are interpolated. The query is a literal
        // substring, so Ren'Py placeholders, '_' and '%' need no escaping.
        let clause = format!(
            "FROM entries WHERE mode=?1 AND {condition}
            AND (?2='' OR scene=?2)
            AND (?3='' OR instr(lower(source),lower(?3)) OR instr(lower(target),lower(?3)) OR instr(lower(issue),lower(?3)))"
        );
        self.read(|db, mode| {
            let total =
                if let Some(count) = counter.filter(|_| scene.is_empty() && query.is_empty()) {
                    db.query_row(
                        &format!("SELECT {count} FROM tasks WHERE mode=?"),
                        [mode],
                        |r| r.get(0),
                    )?
                } else {
                    db.query_row(
                        &format!("SELECT count(*) {clause}"),
                        [mode, scene, query],
                        |row| row.get(0),
                    )?
                };
            let mut stmt = db.prepare(&format!(
                "SELECT id,source,coalesce(target,''),speaker,scene,ambiguous,locked,issue,
                coalesce((SELECT o.target FROM originals o WHERE o.mode=entries.mode AND o.id=entries.id),'')
                 {clause} ORDER BY id LIMIT ?4 OFFSET ?5"
            ))?;
            let rows = stmt
                .query_map(params![mode, scene, query, limit, offset], |r| {
                    Ok(Row {
                        id: r.get(0)?,
                        source: r.get(1)?,
                        target: r.get(2)?,
                        speaker: r.get(3)?,
                        scene: r.get(4)?,
                        ambiguous: r.get(5)?,
                        locked: r.get(6)?,
                        issue: r.get(7)?,original_target:r.get(8)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            Ok(Page { total, rows })
        })
    }

    pub fn scenes(&self) -> Result<Vec<String>, String> {
        self.read(|db, mode| {
            let mut stmt = db.prepare(
                "SELECT scene FROM entries WHERE mode=? GROUP BY scene ORDER BY min(id)",
            )?;
            let names = stmt.query_map([mode], |r| r.get(0))?;
            names.collect()
        })
    }
}

fn reset_pipeline(db: &Connection, mode: &str, clear_history: bool) -> Result<(), String> {
    db.execute("DELETE FROM pipeline WHERE mode=?", [mode])
        .map_err(database_error)?;
    db.execute("DELETE FROM review_queue WHERE mode=?", [mode])
        .map_err(database_error)?;
    if clear_history {
        db.execute("DELETE FROM repair_attempts WHERE mode=?", [mode])
            .map_err(database_error)?;
        db.execute("DELETE FROM originals WHERE mode=?", [mode])
            .map_err(database_error)?;
    }
    Ok(())
}

impl Store {
    // Pending drafts save a paid translation across a failed or interrupted
    // review. They never count as completed entries and cannot be published.
    pub(crate) fn checkpoint_draft(
        &mut self,
        rows: &[(usize, String)],
        declined: &[Update],
    ) -> Result<(), String> {
        // A refusal is final for this pass, but it must commit atomically with
        // the paid drafts that still need review.
        self.checkpoint_repair(rows, declined, &[])
    }
    pub(crate) fn drafts(&self) -> Result<HashMap<usize, String>, String> {
        self.read(|db, mode| {
            let mut q = db.prepare("SELECT id, target FROM review_queue WHERE mode=?")?;
            let rows = q.query_map([mode], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect()
        })
    }
}

#[cfg(test)]
mod tests;
