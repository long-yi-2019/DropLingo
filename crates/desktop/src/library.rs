//! Local shelf of scan summaries. This index never opens a translation
//! database and cannot move, merge or remove any game or workspace files.
use droplingo_core::Game;
use rusqlite::{params, Connection, ErrorCode};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

#[derive(Debug, Serialize)]
pub struct LibraryCover {
    kind: &'static str,
    src: String,
    #[serde(rename = "fallbackSrc", skip_serializing_if = "Option::is_none")]
    fallback_src: Option<String>,
}

#[cfg(windows)]
mod cover;

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    entries: Vec<LibraryEntry>,
    last_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LibraryEntry {
    path: String,
    pinned: bool,
    missing: bool,
    #[serde(flatten)]
    summary: Summary,
}

// Only persist these fields from the UI. A pin belongs to the library and
// availability must be checked afresh, not copied from an old scan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Summary {
    name: String,
    version: String,
    status: Status,
    done: usize,
    total: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Scanned,
    Paused,
    Completed,
    Installed,
    Failed,
    Translating,
}

pub struct LibraryStore {
    dir: PathBuf,
}

const STALE: &str = "游戏库已更改，请刷新后重试。";
const INVALID: &str = "游戏信息无效，请重新扫描。";
const UNREADABLE: &str = "游戏库索引损坏，请保留原文件。游戏和译稿仍在原处。";

fn db_error(error: rusqlite::Error) -> String {
    match error.sqlite_error_code() {
        Some(ErrorCode::ConstraintViolation) => "目标游戏已在库中，原记录已保留。",
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => UNREADABLE,
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => "游戏库忙，请稍后重试。",
        _ => "无法读写游戏库索引，请检查目录权限和磁盘空间。",
    }
    .into()
}

// Keep the user's exact path for reopening (in particular the selected EXE),
// but use the same canonical game/ directory as V1.0 to identify aliases.
fn game_id(input: &str) -> Result<String, String> {
    let path = Path::new(input);
    if !path.is_absolute() || input.chars().any(char::is_control) {
        return Err(INVALID.into());
    }
    let game = Game::open(path)?;
    crate::store::memory::workspace(game.directory()).map(|(key, _)| key)
}

impl LibraryStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn open(&self) -> Result<Connection, String> {
        fs::create_dir_all(&self.dir).map_err(|_| "无法创建游戏库目录，请检查权限。")?;
        let db = Connection::open(self.dir.join("library.sqlite3")).map_err(db_error)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS games(
                game_id TEXT PRIMARY KEY NOT NULL,
                path TEXT UNIQUE NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0,
                opened INTEGER NOT NULL,
                summary TEXT NOT NULL
            );",
        )
        .map_err(db_error)?;
        Ok(db)
    }

    fn read(db: &Connection) -> Result<Library, String> {
        let mut entries = Vec::new();
        {
            let mut statement = db
                .prepare("SELECT game_id, path, pinned, summary FROM games ORDER BY opened DESC")
                .map_err(db_error)?;
            let mut rows = statement.query([]).map_err(db_error)?;
            while let Some(row) = rows.next().map_err(db_error)? {
                let id: String = row.get(0).map_err(db_error)?;
                let path: String = row.get(1).map_err(db_error)?;
                let json: String = row.get(3).map_err(db_error)?;
                entries.push((
                    id,
                    LibraryEntry {
                        path,
                        pinned: row.get(2).map_err(db_error)?,
                        missing: false,
                        summary: serde_json::from_str(&json).map_err(|_| UNREADABLE)?,
                    },
                ));
            }
        }
        // Don't hold a read lock while probing removable drives.
        let mut entries: Vec<_> = entries
            .into_iter()
            .map(|(id, mut entry)| {
                entry.missing = !game_id(&entry.path).is_ok_and(|key| key == id);
                entry
            })
            .collect();
        let last_path = entries.first().map(|entry| entry.path.clone());
        entries.sort_by_key(|entry| !entry.pinned);
        Ok(Library { entries, last_path })
    }

    pub fn list(&self) -> Result<Library, String> {
        if !self
            .dir
            .join("library.sqlite3")
            .try_exists()
            .map_err(|_| "无法访问游戏库索引。")?
        {
            return Ok(Library::default());
        }
        Self::read(&self.open()?)
    }

    /// Only a currently registered, still matching local game can supply art.
    /// Never hold a SQLite connection while decoding or returning an image.
    pub fn cover(&self, path: &str) -> Result<Option<LibraryCover>, String> {
        #[cfg(windows)]
        {
            use rusqlite::OptionalExtension;
            if !self.dir.join("library.sqlite3").is_file() {
                return Ok(None);
            }
            let id: Option<String> = self
                .open()?
                .query_row("SELECT game_id FROM games WHERE path=?1", [path], |row| {
                    row.get(0)
                })
                .optional()
                .map_err(db_error)?;
            Ok(id.and_then(|key| cover::find(path, &key)))
        }
        #[cfg(not(windows))]
        {
            let _ = path;
            Ok(None)
        }
    }

    pub fn remember(
        &self,
        entry: &LibraryEntry,
        previous_path: Option<&str>,
    ) -> Result<Library, String> {
        let Summary {
            name,
            version,
            done,
            total,
            ..
        } = &entry.summary;
        if name.trim().is_empty()
            || name.len() > 1024
            || version.len() > 1024
            || name.chars().chain(version.chars()).any(char::is_control)
            || done > total
        {
            return Err(INVALID.into());
        }
        let id = game_id(&entry.path)?;
        let summary = serde_json::to_string(&entry.summary).map_err(|_| INVALID)?;
        let db = self.open()?;
        // A single SQL statement also serializes recency updates between
        // windows. Never delete the old index row before a successful relink.
        if let Some(old) = previous_path {
            let updated = db
                .execute(
                    "UPDATE games SET game_id=?1,path=?2,summary=?3,
                    opened=(SELECT max(opened)+1 FROM games) WHERE path=?4",
                    params![id, entry.path, summary, old],
                )
                .map_err(db_error)?;
            if updated == 0 {
                return Err(STALE.into());
            }
        } else {
            db.execute(
                "INSERT INTO games(game_id,path,summary,opened)
                 VALUES (?1,?2,?3,(SELECT coalesce(max(opened),0)+1 FROM games))
                 ON CONFLICT(game_id) DO UPDATE SET
                    path=excluded.path,summary=excluded.summary,opened=excluded.opened",
                params![id, entry.path, summary],
            )
            .map_err(db_error)?;
        }
        Self::read(&db)
    }

    pub fn pin(&self, path: &str, pinned: bool) -> Result<Library, String> {
        let db = self.open()?;
        if db
            .execute(
                "UPDATE games SET pinned=?1 WHERE path=?2",
                params![pinned, path],
            )
            .map_err(db_error)?
            == 0
        {
            return Err(STALE.into());
        }
        Self::read(&db)
    }

    pub fn remove(&self, path: &str) -> Result<Library, String> {
        let db = self.open()?;
        if db
            .execute("DELETE FROM games WHERE path=?1", [path])
            .map_err(db_error)?
            == 0
        {
            return Err(STALE.into());
        }
        Self::read(&db)
    }
}
