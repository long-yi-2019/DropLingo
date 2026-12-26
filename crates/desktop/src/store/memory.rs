//! One replaceable translation snapshot per mode. A workspace id never contains
//! the source path. Listing and reading another project do not open its game.
use super::*;
use rusqlite::{OpenFlags, TransactionBehavior};

#[derive(Clone, Debug, Serialize)]
pub struct MemorySource {
    pub id: String,
    pub name: String,
    pub history: bool,
    pub done: usize,
    pub total: usize,
    pub current: bool,
}

#[derive(Debug)]
pub struct Snapshot {
    pub options: String,
    pub source: String,
    pub finished: bool,
    pub rows: Vec<PastRow>,
}

#[derive(Debug)]
pub struct PastRow {
    pub id: usize,
    pub source: String,
    pub target: Option<String>,
    pub locked: bool,
    pub manual: bool,
    pub speaker: String,
    pub scene: String,
    pub ambiguous: bool,
    pub stamp: String,
    pub issue: String,
}

#[derive(Clone, Debug)]
pub struct Inherited {
    pub target: String,
    pub locked: bool,
    pub manual: bool,
    pub issue: String,
}

pub(crate) fn workspace(game: &Path) -> Result<(String, String), String> {
    // Preserve the canonical path hash used by V0.4 and later.
    let game = fs::canonicalize(game).map_err(|_| "无法定位游戏目录，请重新选择游戏。")?;
    let key = Sha256::digest(game.as_os_str().as_encoded_bytes());
    let name = game.parent().and_then(Path::file_name).unwrap_or_default();
    Ok((format!("{key:x}"), name.to_string_lossy().into_owned()))
}

pub(super) fn init(db: &mut Connection, name: &str) -> rusqlite::Result<()> {
    // Concurrent first opens must not attempt the same ALTER TABLE twice.
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !tx.table_exists(None, "past_tasks")? {
        tx.execute_batch(
            "ALTER TABLE entries ADD COLUMN manual INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE entries ADD COLUMN stamp TEXT NOT NULL DEFAULT '';
             ALTER TABLE entries ADD COLUMN inherited INTEGER NOT NULL DEFAULT 0;
             CREATE TABLE project(id INTEGER PRIMARY KEY CHECK(id=1), name TEXT NOT NULL);
             CREATE TABLE past_tasks (
                 mode TEXT PRIMARY KEY, revision INTEGER NOT NULL, source TEXT NOT NULL,
                 options TEXT NOT NULL, total INTEGER NOT NULL, done INTEGER NOT NULL,
                 finished INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE past_entries (
                 mode TEXT NOT NULL, id INTEGER NOT NULL, source TEXT NOT NULL, target TEXT,
                 locked INTEGER NOT NULL, manual INTEGER NOT NULL, speaker TEXT NOT NULL,
                 scene TEXT NOT NULL, ambiguous INTEGER NOT NULL, stamp TEXT NOT NULL,
                 issue TEXT NOT NULL DEFAULT '',
                 PRIMARY KEY(mode,id)
             ) WITHOUT ROWID;
             CREATE TABLE entry_refs (
                 mode TEXT NOT NULL, id INTEGER NOT NULL, source TEXT NOT NULL, target TEXT NOT NULL,
                 PRIMARY KEY(mode,id)
             ) WITHOUT ROWID;",
        )?;
    } else if !tx.column_exists(None, "past_tasks", "finished")? {
        tx.execute_batch("ALTER TABLE past_tasks ADD COLUMN finished INTEGER NOT NULL DEFAULT 0;")?;
    }
    if !tx.column_exists(None, "past_entries", "issue")? {
        tx.execute_batch("ALTER TABLE past_entries ADD COLUMN issue TEXT NOT NULL DEFAULT '';")?;
    }
    tx.execute_batch("CREATE INDEX IF NOT EXISTS unstamped ON entries(mode,id) WHERE stamp='';")?;
    tx.execute("INSERT OR IGNORE INTO project(id,name) VALUES(1,?)", [name])?;
    tx.commit()
}

pub(super) fn archive(db: &Connection, mode: &str) -> rusqlite::Result<()> {
    db.execute("DELETE FROM entry_refs WHERE mode=?", [mode])?;
    // An abandoned empty restart must not evict the last usable translation.
    // Store::change has already advanced the current revision in this transaction.
    if db.execute(
        "INSERT OR REPLACE INTO past_tasks(mode,revision,source,options,total,done,finished)
         SELECT mode,revision-1,source,options,total,done,
             EXISTS(SELECT 1 FROM pipeline WHERE mode=?1 AND stage='complete')
         FROM tasks WHERE mode=?1 AND done>0",
        [mode],
    )? > 0
    {
        db.execute("DELETE FROM past_entries WHERE mode=?", [mode])?;
        db.execute(
            "INSERT INTO past_entries(mode,id,source,target,locked,manual,speaker,scene,ambiguous,stamp,issue)
             SELECT mode,id,source,CASE WHEN NOT (manual OR locked) AND (issue GLOB '模型拒译（*' OR issue GLOB '格式*')
                                        THEN NULL ELSE target END,
                    locked,manual,speaker,scene,ambiguous,stamp,
                    CASE WHEN manual OR locked THEN issue ELSE '' END
             FROM entries WHERE mode=?",
            [mode],
        )?;
    }
    Ok(())
}

pub(super) fn clear(db: &Connection, mode: &str) -> rusqlite::Result<()> {
    db.execute("DELETE FROM entry_refs WHERE mode=?", [mode])?;
    db.execute("DELETE FROM past_tasks WHERE mode=?", [mode])?;
    db.execute("DELETE FROM past_entries WHERE mode=?", [mode])?;
    Ok(())
}

pub(super) fn save_references(
    db: &Connection,
    mode: &str,
    references: &HashMap<usize, (String, String)>,
) -> Result<(), String> {
    let mut insert = db
        .prepare(
            "INSERT INTO entry_refs(mode,id,source,target)
         SELECT mode,id,?3,?4 FROM entries WHERE mode=?1 AND id=?2",
        )
        .map_err(database_error)?;
    for (id, (source, target)) in references {
        if insert
            .execute(params![mode, id, source, target])
            .map_err(database_error)?
            != 1
        {
            return Err("参考译文与新原文不匹配，请重新预览。".into());
        }
    }
    Ok(())
}

impl Store {
    pub fn missing_stamps(&self) -> Result<bool, String> {
        self.read(|db, mode| {
            db.query_row(
                "SELECT EXISTS(SELECT 1 FROM entries WHERE mode=? AND stamp='')",
                [mode],
                |row| row.get(0),
            )
        })
    }

    /// Only a matching rescan of the original game can provide missing
    /// context for a legacy task. Never infer it from a newer version.
    pub fn bind_stamps(&mut self, fingerprint: &str, stamps: &[String]) -> Result<(), String> {
        if stamps.is_empty() || stamps.iter().any(String::is_empty) {
            return Err("扫描上下文不完整，请重新扫描。".into());
        }
        self.change(|db, mode| {
            let matches: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM tasks WHERE mode=?1 AND source=?2 AND total=?3
                    AND (SELECT count(*)=?3 AND min(id)=0 AND max(id)=?3-1
                         FROM entries WHERE mode=?1))",
                    params![mode, fingerprint, stamps.len()],
                    |row| row.get(0),
                )
                .map_err(database_error)?;
            if !matches {
                return Err("原文已变化，无法补录旧任务上下文。".into());
            }
            let mut stmt = db
                .prepare("UPDATE entries SET stamp=? WHERE mode=? AND id=? AND stamp=''")
                .map_err(database_error)?;
            for (id, stamp) in stamps.iter().enumerate() {
                stmt.execute(params![stamp, mode, id])
                    .map_err(database_error)?;
            }
            Ok(())
        })
    }

    pub fn inherited_ids(&self) -> Result<HashSet<usize>, String> {
        self.read(|db, mode| {
            let mut stmt = db.prepare("SELECT id FROM entries WHERE mode=? AND inherited")?;
            let rows = stmt.query_map([mode], |row| row.get(0))?;
            rows.collect()
        })
    }

    pub fn references(&self) -> Result<HashMap<usize, (String, String)>, String> {
        self.read(|db, mode| {
            let mut stmt = db.prepare("SELECT id,source,target FROM entry_refs WHERE mode=?")?;
            let rows = stmt.query_map([mode], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
            rows.collect()
        })
    }

    pub fn snapshot(&self) -> Result<Option<Snapshot>, String> {
        self.read(|db, mode| snapshot(db, mode, false, self.revision))
    }
}

fn finished(db: &Connection, mode: &str, history: bool) -> rusqlite::Result<bool> {
    // A full translation count says nothing about interrupted quality checks.
    // Older snapshots without this metadata cannot prove completion.
    let sql = if history && db.column_exists(None, "past_tasks", "finished")? {
        "SELECT finished FROM past_tasks WHERE mode=?"
    } else if !history && db.table_exists(None, "pipeline")? {
        "SELECT EXISTS(SELECT 1 FROM pipeline WHERE mode=? AND stage='complete')"
    } else {
        return Ok(false);
    };
    db.query_row(sql, [mode], |row| row.get(0))
}

fn snapshot(
    db: &Connection,
    mode: &str,
    history: bool,
    revision: i64,
) -> rusqlite::Result<Option<Snapshot>> {
    let task = if history { "past_tasks" } else { "tasks" };
    let meta = db.query_row(
        &format!("SELECT options,source FROM {task} WHERE mode=? AND revision=? AND source IS NOT NULL"),
        params![mode, revision],
        |r| Ok((r.get(0)?,r.get(1)?)),
    ).optional()?;
    let Some((options, source)) = meta else {
        return Ok(None);
    };
    let table = if history { "past_entries" } else { "entries" };
    let attributes = if db.table_exists(None, "past_tasks")? {
        "manual,stamp"
    } else {
        "0,''"
    };
    // A linked, older workspace can be read before its owner migrates it.
    let issue = if db.column_exists(None, table, "issue")? {
        "issue"
    } else {
        "''"
    };
    let mut query = db.prepare(&format!(
        "SELECT id,source,target,
                locked,speaker,scene,ambiguous,{attributes},{issue}
         FROM {table} WHERE mode=? ORDER BY id"
    ))?;
    let rows = query
        .query_map([mode], |r| {
            let mut row = PastRow {
                id: r.get(0)?,
                source: r.get(1)?,
                target: r.get(2)?,
                locked: r.get(3)?,
                speaker: r.get(4)?,
                scene: r.get(5)?,
                ambiguous: r.get(6)?,
                manual: r.get(7)?,
                stamp: r.get(8)?,
                issue: r.get(9)?,
            };
            // A refused retry can still hold a human edit. Keep that edit for
            // exact protected matches while excluding all fallback originals.
            if is_refused(&row.issue) && !row.manual && !row.locked {
                row.target = None;
            }
            Ok(row)
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(Snapshot {
        options,
        source,
        finished: finished(db, mode, history)?,
        rows,
    }))
}

fn valid_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn decode<'a>(id: &'a str, mode: &str) -> Result<(&'a str, bool, i64), String> {
    let mut parts = id.split(':');
    let key = parts.next().unwrap_or_default();
    if !valid_key(key) || parts.next() != Some(mode) {
        return Err(STALE.into());
    }
    let history = match parts.next() {
        Some("history") => true,
        Some("current") => false,
        _ => return Err(STALE.into()),
    };
    let token = parts.next().ok_or(STALE)?;
    let revision = token.parse::<i64>().map_err(|_| STALE)?;
    if revision < 0 || revision.to_string() != token || parts.next().is_some() {
        return Err(STALE.into());
    }
    Ok((key, history, revision))
}

fn open(root: &Path, key: &str, flags: OpenFlags) -> Result<Connection, String> {
    Connection::open_with_flags(
        root.join("workspaces").join(format!("{key}.sqlite3")),
        flags | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(database_error)
}

// Discovery is best effort. A damaged, unrelated project must not block
// opening the healthy ones. An explicit selection below does propagate errors.
fn discover<T>(
    root: &Path,
    read: impl Fn(&Connection, &str) -> rusqlite::Result<Vec<T>>,
) -> Result<Vec<T>, String> {
    let files = match fs::read_dir(root.join("workspaces")) {
        Ok(files) => files,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("无法读取翻译工作区目录。".into()),
    };
    let mut result = Vec::new();
    for file in files.flatten() {
        let name = file.file_name();
        let Some(key) = name
            .to_str()
            .and_then(|s| s.strip_suffix(".sqlite3"))
            .filter(|k| valid_key(k))
        else {
            continue;
        };
        if !file.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let Ok(db) = open(root, key, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
            continue;
        };
        if let Ok(rows) = db.unchecked_transaction().and_then(|tx| read(&tx, key)) {
            result.extend(rows);
        }
    }
    Ok(result)
}

pub fn list(root: &Path, game: &Path, mode: &str) -> Result<Vec<MemorySource>, String> {
    let (current, _) = workspace(game)?;
    let mut sources = discover(root, |db, key| {
        let modern = db.table_exists(None, "past_tasks")?;
        let name = if modern {
            db.query_row("SELECT name FROM project WHERE id=1", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
        } else {
            None
        };
        let name = name
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("项目 {}", &key[..8]));
        let mut rows = Vec::new();
        for (table, version) in [("tasks", "current"), ("past_tasks", "history")] {
            if !modern && version == "history" {
                continue;
            }
            let found = db.query_row(
                &format!("SELECT revision,done,total FROM {table} WHERE mode=? AND source IS NOT NULL AND done>0"),
                [mode],
                |row| {
                    let revision: i64 = row.get(0)?;
                    Ok(MemorySource {
                        id: format!("{key}:{mode}:{version}:{revision}"),
                        name: name.clone(),
                        history: version == "history",
                        done: row.get(1)?,
                        total: row.get(2)?,
                        current: key == current,
                    })
                }
            ).optional()?;
            rows.extend(found);
        }
        Ok(rows)
    })?;
    sources.sort_by(|a, b| (!a.current, &a.name, &a.id).cmp(&(!b.current, &b.name, &b.id)));
    Ok(sources)
}

pub fn load(root: &Path, id: &str, mode: &str) -> Result<Snapshot, String> {
    let (key, history, revision) = decode(id, mode)?;
    let db = open(root, key, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let tx = db.unchecked_transaction().map_err(database_error)?;
    snapshot(&tx, mode, history, revision)
        .map_err(database_error)?
        .ok_or_else(|| STALE.into())
}

pub fn forget(root: &Path, id: &str, mode: &str) -> Result<(), String> {
    let (key, history, revision) = decode(id, mode)?;
    if !history {
        return Err("仅可删除历史译文。".into());
    }
    let mut db = open(root, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let tx = db.transaction().map_err(database_error)?;
    if tx
        .execute(
            "DELETE FROM past_tasks WHERE mode=? AND revision=?",
            params![mode, revision],
        )
        .map_err(database_error)?
        != 1
    {
        return Err(STALE.into());
    }
    tx.execute("DELETE FROM past_entries WHERE mode=?", [mode])
        .map_err(database_error)?;
    tx.commit().map_err(database_error)
}

pub fn interfaces(
    root: &Path,
    mode: &str,
    sources: &[String],
) -> Result<HashMap<String, String>, String> {
    if sources.is_empty() {
        return Ok(HashMap::new());
    }
    // Point queries use the unique (mode, source) index. No dialogue or
    // unlisted text is materialized, even for a novel-sized database.
    let rows = discover(root, |db, _| {
        if !db.table_exists(None, "past_tasks")? {
            return Ok(Vec::new());
        }
        // Apply the source project's preferences too. A common button may
        // have a game-specific translation that must not become a default.
        let options: Option<String> = db
            .query_row(
                "SELECT options FROM tasks WHERE mode=? AND done>0",
                [mode],
                |r| r.get(0),
            )
            .optional()?;
        let Some(opt) =
            options.and_then(|text| serde_json::from_str::<droplingo_model::Options>(&text).ok())
        else {
            return Ok(Vec::new());
        };
        if !opt.shared_ui
            || !opt.prompt.is_empty()
            || !opt.rules.is_empty()
            || (opt.polish && !finished(db, mode, false)?)
        {
            return Ok(Vec::new());
        }
        let mut stmt = db.prepare(
            "SELECT target FROM entries WHERE mode=? AND source=? AND NOT ambiguous
             AND NOT manual AND NOT locked AND substr(stamp,1,3)='ui:' AND target IS NOT NULL
             AND issue NOT GLOB '模型拒译（*' AND issue NOT GLOB '格式*'",
        )?;
        let mut found = Vec::new();
        for source in sources {
            if opt.terms.iter().any(|term| source.contains(&term.source)) {
                continue;
            }
            if let Some(target) = stmt
                .query_row([mode, source], |r| r.get::<_, String>(0))
                .optional()?
            {
                if !target.trim().is_empty() {
                    found.push((source.clone(), target));
                }
            }
        }
        Ok(found)
    })?;
    let mut targets = HashMap::<String, Option<String>>::new();
    for (source, target) in rows {
        targets
            .entry(source)
            .and_modify(|old| {
                if old.as_ref() != Some(&target) {
                    *old = None;
                }
            })
            .or_insert(Some(target));
    }
    Ok(targets
        .into_iter()
        .filter_map(|(s, t)| t.map(|t| (s, t)))
        .collect())
}
