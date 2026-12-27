//! Synchronous desktop operations. Run expensive calls off the UI thread.
pub mod compatibility;
pub mod tasks;
use droplingo_core::{
    chinese_font, translate_with_progress, Entry, Game, PatchRevision, Scan, Translator, CANCELLED,
    SCAN_CANCELLED,
};
use serde::Serialize;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU8, Ordering::SeqCst},
    sync::{Mutex, MutexGuard},
};

const NO_GAME: &str = "请先选择游戏。";
const CHANGED: &str = "游戏文件或补丁状态有变化，请重新选择游戏进行扫描。";
const IDLE: u8 = 0;
const RUNNING: u8 = 1;
const STOPPED: u8 = 2;
const PUBLISHING: u8 = 3;
const PAUSED: u8 = 4;
const SAVING_ANALYSIS: u8 = 5;

#[derive(Clone, Debug, Serialize)]
pub struct GameInfo {
    pub compatibility: compatibility::Report,
    pub name: String,
    pub path: String,
    pub count: usize,
    pub archives: usize,
    pub compiled: usize,
    pub installed: bool,
    pub warnings: Vec<String>,
    pub tokens: usize,
    #[serde(rename = "candidateCount")]
    pub candidate_count: usize,
    #[serde(rename = "analysisCalls")]
    pub analysis_calls: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ScanProgress {
    pub stage: &'static str,
    pub done: usize,
    pub total: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub checking: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Translation {
    pub count: usize,
    pub warnings: Vec<String>,
    pub patch: String,
}

#[derive(Clone)]
struct Selection {
    language: &'static str,
    analysis_calls: usize,
    compatibility: compatibility::Report,
    input: PathBuf,
    directory: PathBuf,
    entries: std::sync::Arc<Vec<Entry>>,
    scenes: std::sync::Arc<Vec<droplingo_core::Scene>>,
    unique: Vec<usize>,
    fingerprint: String,
    count: usize,
    revision: Option<PatchRevision>,
    visible: Option<tasks::integrity::Ticket>,
    lookup_revision: Option<PatchRevision>,
    display_ticket: Option<(String, PatchRevision)>,
}

impl Selection {
    fn game(&self) -> Result<Game, String> {
        let game = Game::open(&self.input)?;
        if game.directory() != self.directory {
            return Err(CHANGED.into());
        }
        Ok(game)
    }

    /// A title and line count alone do not identify the data the player
    /// approved for sending. Check again before publishing a slow translation.
    fn checked(&self, cancelled: &dyn Fn() -> bool) -> Result<(Game, Vec<String>), String> {
        let game = self.game()?;
        let scan = game.scan_with_progress(|_| {}, cancelled)?;
        if scan.entries != *self.entries
            || scan.scenes != *self.scenes
            || scan.excluded != self.compatibility.excluded
            || scan.occurrences != self.compatibility.occurrences
            || compatibility::engine(root(&game)?).unwrap_or_default() != self.compatibility.engine
            || scan.details.font_fallbacks != self.compatibility.font_fallbacks
            || scan.details.unchecked_fonts != self.compatibility.unchecked_fonts
            || scan.uncertain != self.compatibility.uncertain
            || scan.flow != self.compatibility.flow
            || scan.details.version != self.compatibility.version
            || scan.details.title != self.compatibility.title
        {
            return Err(CHANGED.into());
        }
        Ok((game, scan.warnings))
    }

    fn before_request(&self, stop: &dyn Fn() -> bool) -> Result<Game, String> {
        let (game, _) = self.checked(stop)?;
        // Only an identical scan may reuse the in-memory round-trip check.
        let bytes = self.compatibility.preview.as_ref().map_err(Clone::clone)?;
        game.preflight(self.revision)?;
        game.check_patch_space(*bytes)?;
        Ok(game)
    }
}

fn root(game: &Game) -> Result<&Path, String> {
    game.directory()
        .parent()
        .ok_or_else(|| "无法定位游戏目录。".into())
}

#[derive(Default)]
pub struct Jobs {
    // Hold the selection exclusively through the entire job. A second command
    // must fail promptly rather than queue against a changing game path.
    selection: Mutex<Option<Selection>>,
    // Cancellation cannot wait for the selection lock held by a model request.
    phase: AtomicU8,
    live: tasks::live::Stream,
}

impl Jobs {
    fn exclusive(&self) -> Result<MutexGuard<'_, Option<Selection>>, String> {
        self.selection
            .try_lock()
            .map_err(|_| "游戏正在处理中，请等待任务结束。".into())
    }

    fn cancellable<T>(
        &self,
        message: &str,
        job: impl FnOnce(&(dyn Fn() -> bool + Sync)) -> Result<T, String>,
    ) -> Result<T, String> {
        self.phase.store(RUNNING, SeqCst);
        let result = job(&|| matches!(self.phase.load(SeqCst), STOPPED | PAUSED));
        match self.phase.swap(IDLE, SeqCst) {
            STOPPED => Err(message.into()),
            PAUSED => Err("已暂停汉化。".into()),
            _ => result,
        }
    }

    pub fn scan(&self, path: &Path) -> Result<GameInfo, String> {
        self.scan_with_progress(path, |_| {})
    }

    pub fn scan_with_progress(
        &self,
        path: &Path,
        mut progress: impl FnMut(ScanProgress),
    ) -> Result<GameInfo, String> {
        let mut selected = self.exclusive()?;
        *selected = None;
        let (selection, info) = self.cancellable(SCAN_CANCELLED, |cancelled| {
            let input = std::path::absolute(path).map_err(|e| e.to_string())?;
            let game = Game::open(&input)?;
            let revision = game.patch_revision()?;
            let installed = revision.is_some();
            let report = |p: droplingo_core::ScanProgress| {
                progress(ScanProgress {
                    stage: p.stage,
                    done: p.done,
                    total: p.total,
                })
            };
            let scan = match game.scan_with_progress(report, cancelled) {
                Ok(scan) => scan,
                // Keep recovery available even if the player updated the game.
                Err(e) if installed && !cancelled() => Scan {
                    warnings: vec![format!("仅可卸载已有补丁，无法重新汉化。{e}")],
                    ..Scan::default()
                },
                Err(e) => return Err(e),
            };
            let candidate_count = droplingo_model::candidates(&scan.entries, cancelled)?.len();
            let analysis_calls = droplingo_model::analysis_calls(candidate_count);
            let compatibility = compatibility::report(
                &game,
                &scan,
                revision,
                input.is_file(),
                analysis_calls,
                cancelled,
            )?;
            let Scan {
                entries,
                scenes,
                warnings,
                archives,
                compiled,
                ..
            } = scan;
            let name = if input.is_file() {
                input.file_stem()
            } else {
                root(&game)?.file_name()
            };
            let mut seen = HashSet::new();
            let unique: Vec<_> = entries
                .iter()
                .enumerate()
                .filter_map(|(i, e)| seen.insert(e.source.as_str()).then_some(i))
                .collect();
            let tokens = unique
                .iter()
                .map(|&i| {
                    let s = &entries[i].source;
                    14 + s.len().div_ceil(3)
                })
                .sum();
            let fingerprint = fingerprint(&entries, &scenes);
            let info = GameInfo {
                compatibility: compatibility.clone(),
                candidate_count,
                analysis_calls,
                name: name.unwrap_or_default().to_string_lossy().into_owned(),
                path: input.to_string_lossy().into_owned(),
                archives,
                compiled,
                count: unique.len(),
                tokens,
                installed,
                warnings,
            };
            let japanese = entries
                .iter()
                .filter(|e| {
                    e.source
                        .contains(|c| ('\u{3040}'..='\u{30ff}').contains(&c))
                })
                .count();
            let selection = Selection {
                language: if japanese * 4 > entries.len() {
                    "ja"
                } else {
                    "en"
                },
                analysis_calls,
                compatibility,
                input,
                directory: game.directory().to_owned(),
                entries: std::sync::Arc::new(entries),
                scenes: std::sync::Arc::new(scenes),
                unique,
                fingerprint,
                count: info.count,
                visible: None,
                lookup_revision: None,
                display_ticket: None,
                revision,
            };
            Ok((selection, info))
        })?;
        *selected = Some(selection);
        Ok(info)
    }

    pub fn translate(
        &self,
        translator: &mut dyn Translator,
        mut progress: impl FnMut(Progress),
    ) -> Result<Translation, String> {
        let mut selected = self.exclusive()?;
        let selection = selected.as_mut().ok_or(NO_GAME)?;
        if selection.count == 0 {
            return Err("无法重新汉化，仅可卸载已有补丁。".into());
        }
        self.cancellable(CANCELLED, |cancelled| {
            // An archive rescan can take much longer than writing a patch.
            // Keep cancellation available until we actually start publishing.
            progress(Progress {
                done: 0,
                total: selection.count,
                checking: true,
            });
            selection.before_request(cancelled)?;
            let map = translate_with_progress(
                &selection.entries,
                translator,
                24,
                |done, total| {
                    progress(Progress {
                        done,
                        total,
                        checking: done == total,
                    })
                },
                cancelled,
            )?;
            let (game, mut warnings) = selection.checked(cancelled)?;
            let font = chinese_font();
            if font.is_none() {
                warnings.push("未检测到 Windows 中文字体，将使用游戏原字体。".into());
            }
            // Exactly one of cancel and publish can win. Never acknowledge
            // cancellation once we start modifying the game directory.
            self.phase
                .compare_exchange(RUNNING, PUBLISHING, SeqCst, SeqCst)
                .map_err(|_| CANCELLED)?;
            progress(Progress {
                done: map.len(),
                total: map.len(),
                checking: false,
            });
            let (patch, revision) = game.install_with_fonts(
                &map,
                font.as_deref(),
                &selection.compatibility.font_fallbacks,
                selection.revision,
            )?;
            selection.revision = Some(revision);
            Ok(Translation {
                count: map.len(),
                warnings,
                patch: patch.to_string_lossy().into_owned(),
            })
        })
    }

    fn begin_analysis_commit(&self) -> Result<(), String> {
        self.phase
            .compare_exchange(RUNNING, SAVING_ANALYSIS, SeqCst, SeqCst)
            .map(|_| ())
            .map_err(|_| CANCELLED.to_owned())
    }

    pub fn cancel(&self) -> Result<(), String> {
        match self
            .phase
            .compare_exchange(RUNNING, STOPPED, SeqCst, SeqCst)
        {
            Ok(_) | Err(STOPPED) => Ok(()),
            Err(SAVING_ANALYSIS) => Err("正在保存分析结果，暂时无法取消。".into()),
            Err(PUBLISHING) => Err("正在安装补丁，暂时无法取消。".into()),
            Err(_) => Err("没有正在进行的扫描或汉化任务。".into()),
        }
    }

    pub fn pause(&self) -> Result<(), String> {
        self.phase
            .compare_exchange(RUNNING, PAUSED, SeqCst, SeqCst)
            .map(|_| ())
            .map_err(|_| "任务已结束或正在安装，无法暂停。".to_owned())
    }

    pub fn uninstall(&self) -> Result<(), String> {
        let mut selected = self.exclusive()?;
        let selection = selected.as_mut().ok_or(NO_GAME)?;
        let revision = selection.revision.ok_or("没有已安装的汉化补丁。")?;
        selection.game()?.uninstall_checked(revision)?;
        selection.revision = None;
        Ok(())
    }

    pub fn folder(&self) -> Result<PathBuf, String> {
        let selected = self.exclusive()?;
        let game = selected.as_ref().ok_or(NO_GAME)?.game()?;
        Ok(root(&game)?.to_owned())
    }
}

fn fingerprint(entries: &[Entry], scenes: &[droplingo_core::Scene]) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"DropLingo/scan/4");
    for (entry, scene) in entries.iter().zip(scenes) {
        for field in [
            &entry.file,
            &entry.source,
            entry.speaker.as_deref().unwrap_or(""),
            &scene.name,
        ] {
            hash.update(field.len().to_le_bytes());
            hash.update(field.as_bytes());
        }
        hash.update([entry.kind as u8]);
        hash.update(entry.line.to_le_bytes());
        hash.update(scene.branch.to_le_bytes());
        hash.update(scene.previous.unwrap_or(usize::MAX).to_le_bytes());
    }
    format!("{:x}", hash.finalize())
}

#[cfg(test)]
mod tests;
