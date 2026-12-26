//! Per-game patch history is separate from AI tasks and their per-mode snapshots.
use super::*;
use rusqlite::TransactionBehavior;

#[derive(Debug, Serialize)]
pub struct Backup {
    pub id: String,
    pub created: i64,
    pub count: usize,
    pub compatible: bool,
}

pub(crate) struct Previous {
    pub revision: String,
    pub scan: String,
    pub count: usize,
    pub payload: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct Profile {
    pub revision: String,
    pub scan: String,
    pub fonts: String,
    pub terms: String,
}

impl Store {
    pub(crate) fn patch_profile(&self) -> Result<Profile, String> {
        self.db
            .query_row(
                "SELECT revision,scan,fonts,terms FROM patch_profile WHERE id=1",
                [],
                |r| {
                    Ok(Profile {
                        revision: r.get(0)?,
                        scan: r.get(1)?,
                        fonts: r.get(2)?,
                        terms: r.get(3)?,
                    })
                },
            )
            .optional()
            .map(|v| v.unwrap_or_default())
            .map_err(database_error)
    }

    pub(crate) fn patch_history(&self, scan: &str) -> Result<Vec<Backup>, String> {
        let mut stmt = self
            .db
            .prepare("SELECT id,created,n,scan FROM patch_backups ORDER BY id DESC")
            .map_err(database_error)?;
        let iter = stmt
            .query_map([], |row| {
                Ok(Backup {
                    id: row.get::<_, i64>(0)?.to_string(),
                    created: row.get(1)?,
                    count: row.get(2)?,
                    compatible: scan == row.get::<_, String>(3)?,
                })
            })
            .map_err(database_error)?;
        iter.collect::<Result<_, _>>().map_err(database_error)
    }

    pub(crate) fn saved_patch(&self, id: &str, scan: &str) -> Result<Vec<u8>, String> {
        self.db
            .query_row(
                "SELECT payload FROM patch_backups WHERE id=? AND scan=?",
                params![id, scan],
                |r| r.get(0),
            )
            .optional()
            .map_err(database_error)?
            .ok_or_else(|| "备份不存在或游戏文本已变更，请选择匹配的游戏版本。".to_owned())
    }

    pub(crate) fn delete_backup(&self, id: &str) -> Result<(), String> {
        let changed = self
            .db
            .execute("DELETE FROM patch_backups WHERE id=?", [id])
            .map_err(database_error)?;
        if changed == 0 {
            return Err("备份已移除，请重新打开补丁管理。".into());
        }
        Ok(())
    }

    // Stage the backup before touching the game. An installation error rolls
    // back both history pruning and all UI metadata changes.
    pub(crate) fn patch_change<T>(
        &mut self,
        profile: &Profile,
        old: Option<Previous>,
        detach_tasks: bool,
        install: impl FnOnce() -> Result<(T, String), String>,
    ) -> Result<T, String> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database_error)?;
        if let Some(old) = old {
            tx.execute(
                "DELETE FROM patch_backups WHERE revision=?",
                [&old.revision],
            )
            .map_err(database_error)?;
            tx.execute("INSERT INTO patch_backups(created,revision,scan,n,payload) VALUES(unixepoch(),?,?,?,?)",params![old.revision,old.scan,old.count,old.payload]).map_err(database_error)?;
            tx.execute("DELETE FROM patch_backups WHERE id NOT IN (SELECT id FROM patch_backups ORDER BY id DESC LIMIT 3)",[]).map_err(database_error)?;
        }
        if detach_tasks {
            tx.execute(
                "UPDATE tasks SET installed=0,revision=revision+1 WHERE installed",
                [],
            )
            .map_err(database_error)?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO patch_profile(id,revision,scan,fonts,terms) VALUES(1,?,?,?,?)",
            params![profile.revision, profile.scan, profile.fonts, profile.terms],
        )
        .map_err(database_error)?;
        let (output, revision) = install()?;
        let save = tx
            .execute("UPDATE patch_profile SET revision=? WHERE id=1", [revision])
            .and_then(|_| tx.commit());
        save.map_err(|_| "补丁操作已完成，但记录保存失败。请重新扫描游戏再继续。".to_owned())?;
        Ok(output)
    }
}
