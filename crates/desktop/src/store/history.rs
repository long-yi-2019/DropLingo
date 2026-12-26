//! Snapshots share a transaction with their signed options. Accounting is
//! per game (all modes) and intentionally outlives replacing a draft.
use super::*;
use droplingo_model::{
    usage::{Meter, Policy, Usage},
    MemoryNote,
};
use std::sync::Mutex;

#[derive(Debug, Serialize)]
pub struct NotePage {
    pub total: usize,
    pub rows: Vec<NoteRow>,
}
#[derive(Debug, Serialize)]
pub struct NoteRow {
    pub id: usize,
    pub text: String,
    pub source: String,
    pub scene: String,
    pub speaker: String,
}

pub(super) fn replace(db: &Connection, mode: &str, notes: &[MemoryNote]) -> Result<(), String> {
    db.execute("DELETE FROM story_memory WHERE mode=?", [mode])
        .map_err(database_error)?;
    if notes.is_empty() {
        return Ok(());
    }
    let mut insert=db.prepare("INSERT INTO story_memory(mode,id,text) SELECT ?1,?2,?3 FROM entries WHERE mode=?1 AND id=?2").map_err(database_error)?;
    for note in notes {
        if insert
            .execute(params![mode, note.id, note.text])
            .map_err(database_error)?
            != 1
        {
            return Err("记忆原文已不存在，请重新扫描。".into());
        }
    }
    Ok(())
}

pub(super) fn usage(db: &Connection) -> rusqlite::Result<Usage> {
    let json: Option<String> = db
        .query_row("SELECT details FROM game_usage WHERE id=1", [], |r| {
            r.get(0)
        })
        .optional()?;
    match json {
        None => Ok(Usage::default()),
        Some(s) => serde_json::from_str(&s).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        }),
    }
}

impl Store {
    pub fn memories(&self, offset: usize, limit: usize) -> Result<NotePage, String> {
        if !(1..=100).contains(&limit) {
            return Err("记忆列表每页最多 100 条。".into());
        }
        self.read(|db,mode|{
            let total=db.query_row("SELECT count(*) FROM story_memory WHERE mode=?",[mode],|r|r.get(0))?;
            let mut stmt=db.prepare("SELECT id,text,source,scene,speaker FROM story_memory JOIN entries USING(mode,id) WHERE mode=? ORDER BY id LIMIT ? OFFSET ?")?;
            let rows=stmt.query_map(params![mode,limit,offset],|r|Ok(NoteRow{id:r.get(0)?,text:r.get(1)?,source:r.get(2)?,scene:r.get(3)?,speaker:r.get(4)?}))?.collect::<Result<Vec<_>,_>>()?;
            Ok(NotePage{total,rows})
        })
    }

    // A single slot shared by quality/expert. Publish only a complete analysis,
    // so a cancelled refresh never discards a working recommendation.
    pub(crate) fn recommendations(&self, scope: &str) -> Result<Option<String>, String> {
        self.read(|db,_| db.query_row("SELECT payload FROM analysis_cache WHERE id=1 AND scope=? AND length(payload)<=4194304",[scope],|row|row.get(0)).optional())
    }

    pub(crate) fn save_recommendations(
        &mut self,
        scope: &str,
        payload: &str,
    ) -> Result<(), String> {
        self.change(|db, _| {
            db.execute(
                "INSERT OR REPLACE INTO analysis_cache(id,scope,payload) VALUES(1,?,?)",
                [scope, payload],
            )
            .map_err(database_error)?;
            Ok(())
        })
    }

    pub(crate) fn usage(&self) -> Result<Usage, String> {
        usage(&self.db).map_err(database_error)
    }

    // An OS lock prevents two application windows from authorizing against
    // the same remaining allowance. A crash releases it but retains pending.
    pub(super) fn exclusive_ledger(&self) -> Result<fs::File, String> {
        let path =
            Path::new(self.db.path().ok_or("无法定位用量账本。")?).with_extension("usage.lock");
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|_| "无法打开用量账本。")?;
        file.try_lock()
            .map_err(|_| "此游戏正在另一个窗口使用模型，请稍后重试。")?;
        Ok(file)
    }
    pub(crate) fn clear_analysis(&self) -> Result<bool, String> {
        let _lease = self.exclusive_ledger()?;
        self.db
            .execute("DELETE FROM analysis_cache", [])
            .map(|count| count > 0)
            .map_err(database_error)
    }

    pub(crate) fn reset_usage(&self, expected: &Usage) -> Result<(), String> {
        let _lease = self.exclusive_ledger()?;
        if &self.usage()? != expected {
            return Err("用量已发生变化，请重新打开用量面板核对后再清零。".into());
        }
        self.db
            .execute("DELETE FROM game_usage", [])
            .map_err(database_error)?;
        Ok(())
    }

    pub(crate) fn meter(self, policy: Policy) -> Result<Meter, String> {
        let lease = self.exclusive_ledger()?;
        let initial = self.usage()?;
        let db = Mutex::new(self.db);
        Meter::new(policy, initial, move |snapshot| {
            let _hold = &lease;
            let json = serde_json::to_string(snapshot).map_err(|_| "无法写入用量明细。")?;
            db.lock()
                .map_err(|_| "用量账本忙。")?
                .execute(
                    "INSERT OR REPLACE INTO game_usage(id,details) VALUES(1,?)",
                    [json],
                )
                .map_err(database_error)?;
            Ok(())
        })
    }
}
