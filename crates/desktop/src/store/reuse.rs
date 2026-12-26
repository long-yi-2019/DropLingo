//! Exact model responses. Keep one version per mode, operation and batch
//! start. A change in order, normalized text, context or draft is a miss.
use super::*;
use droplingo_core::Entry;
use serde_json::Value;
use std::sync::Mutex;

pub(crate) struct Replay {
    reader: Option<Mutex<Connection>>,
    mode: String,
    scope: String,
}

pub(crate) enum Answer {
    Hit(usize),
    Fresh(&'static str, usize, [u8; 32], String),
}

pub(super) fn hits(db: &Connection, mode: &str) -> rusqlite::Result<usize> {
    db.query_row(
        "SELECT coalesce((SELECT n FROM local_hits WHERE mode=?),0)",
        [mode],
        |r| r.get(0),
    )
}

impl Store {
    pub(crate) fn reused(&self) -> Result<usize, String> {
        self.read(hits)
    }

    pub(crate) fn replay(&self, scope: String, enabled: bool) -> Result<Replay, String> {
        let available = enabled
            && self.read(|db, mode| {
                db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM local_answers WHERE mode=?)",
                    [mode],
                    |r| r.get::<_, bool>(0),
                )
            })?;
        let reader = if available {
            let path = self.db.path().ok_or("无法定位本地缓存。")?;
            Some(Mutex::new(
                Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .map_err(database_error)?,
            ))
        } else {
            None
        };
        Ok(Replay {
            reader,
            scope,
            mode: self.mode.clone(),
        })
    }
}

impl Replay {
    pub(crate) fn request(
        &self,
        answers: &mut Vec<Answer>,
        slot: usize,
        items: &[Entry],
        context: &Value,
        draft: Option<&[String]>,
        send: impl FnOnce() -> Result<Vec<Option<String>>, String>,
    ) -> Result<Vec<Option<String>>, String> {
        let stage = match draft {
            None => "translate",
            Some(_) if context["polish"] == true => "polish",
            _ => "review",
        };
        let mut hash = Sha256::new();
        hash.update(self.scope.as_bytes());
        // The request shape is fixed by the template version in the scope.
        let visible = items
            .iter()
            .map(|e| (&e.source, &e.speaker, format!("{:?}", e.kind)))
            .collect::<Vec<_>>();
        hash.update(
            serde_json::to_vec(&(visible, context, draft)).map_err(|_| "无法核对原文语境。")?,
        );
        let digest: [u8; 32] = hash.finalize().into();
        if let Some(reader) = &self.reader {
            let db = reader.lock().map_err(|_| "缓存不可用，请重新启动。")?;
            let found:Option<String>=db.query_row(
                "SELECT content FROM local_answers WHERE mode=? AND stage=? AND slot=? AND digest=?",
                params![self.mode,stage,slot,digest],|r|r.get(0)).optional().map_err(database_error)?;
            if let Some(rows) = found.and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok()) {
                if rows.len() == items.len()
                    && items
                        .iter()
                        .zip(&rows)
                        .all(|(e, t)| droplingo_core::validate(&e.source, t).is_ok())
                {
                    if draft.is_none() {
                        answers.push(Answer::Hit(items.len()));
                    }
                    return Ok(rows.into_iter().map(Some).collect());
                }
            }
        }
        let rows = send()?;
        // A declined request is never replayable as a successful translation.
        if rows.len() != items.len()
            || rows.iter().zip(items).any(|(text, e)| {
                text.as_deref()
                    .is_none_or(|t| droplingo_core::validate(&e.source, t).is_err())
            })
        {
            return Ok(rows);
        }
        let json = serde_json::to_string(&rows).map_err(|_| "无法保存本地译文。")?;
        answers.push(Answer::Fresh(stage, slot, digest, json));
        Ok(rows)
    }
}

pub(super) fn save(db: &Connection, mode: &str, answers: &[Answer]) -> Result<(), String> {
    for answer in answers {
        match answer{
            Answer::Fresh(stage,id,digest,content)=>db.execute(
                "INSERT OR REPLACE INTO local_answers(mode,stage,slot,digest,content) VALUES(?,?,?,?,?)",
                params![mode,stage,id,digest,content]),
            Answer::Hit(n)=>db.execute(
                "INSERT INTO local_hits(mode,n) VALUES(?,?) ON CONFLICT(mode) DO UPDATE SET n=n+excluded.n",
                params![mode,n]),
        }.map_err(database_error)?;
    }
    Ok(())
}
