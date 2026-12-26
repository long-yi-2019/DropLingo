//! Audit actual interface keys. Case folding is only a way to find possible
//! matches, never a change to the game's global, case-sensitive string table.
use super::*;
use droplingo_core::ParsedPatch;

const PAGE: usize = 256;

#[derive(Debug, Default, Serialize)]
pub struct DisplayCoverage {
    pub covered: usize,
    pub unchanged: usize,
    pub missing: usize,
    pub reused: usize,
    pub dictionary: usize,
    pub conflicts: usize,
    pub pending: usize,
    pub blocked: &'static str,
    pub ticket: String,
    pub rows: Vec<DisplayRow>,
}

#[derive(Debug, Serialize)]
pub struct DisplayRow {
    pub source: String,
    pub target: String,
    pub file: String,
    pub line: usize,
    pub kind: &'static str,
}

// Only known control labels can inherit different-case translations. A word
// that is also used as a name, narration or choice needs human review.
fn label(key: &str) -> Option<&'static str> {
    Some(match key {
        "START" => "开始游戏",
        "LOAD" => "读档",
        "SAVE" => "存档",
        "QUIT" => "退出",
        "GALLERY" => "画廊",
        "BIOS" => "角色档案",
        "OPTIONS" | "SETTINGS" | "PREFERENCES" => "设置",
        "SCENES" => "剧情回放",
        "PHOTOS" => "相册",
        "YES" => "是",
        "NO" => "否",
        "HISTORY" => "对话记录",
        "MAIN MENU" => "主菜单",
        "END REPLAY" => "结束回放",
        "SELECT A SCENE" => "选择场景",
        "CHARACTERS" => "角色",
        "SOCIALS" => "社交平台",
        "MUTE ALL" => "全部静音",
        "ROLLBACK SIDE" => "回退区域",
        "SKIP" => "快进",
        "DATE & TIME" => "日期和时间",
        "DISPLAY" => "显示模式",
        "CHANGE NICKNAME" => "修改昵称",
        "DIALOGUE BOX OPACITY" => "对话框不透明度",
        "DEFAULT" => "默认",
        "BORDER COLOUR" | "BORDER COLOR" => "描边颜色",
        "SET" => "设置",
        "UI SPEED MULTIPLIER" => "界面动画速度",
        "CONFIRM" => "确认",
        "TEXT SIZE" => "字号",
        "BORDER THICKNESS" => "描边粗细",
        "HAIRLINE" => "极细",
        "REGULAR" => "标准",
        "THICK" => "粗",
        "DISABLE" => "禁用",
        "LEFT" => "左侧",
        "RIGHT" => "右侧",
        "UNSEEN TEXT" => "未读文本",
        "AFTER CHOICES" => "选择后继续",
        "TRANSITIONS" => "转场动画",
        "HIDE" => "隐藏",
        "SHOW" => "显示",
        "FULLSCREEN" => "全屏",
        "WINDOWED" => "窗口",
        "TEXT SPEED" => "文字速度",
        "AUTO-FORWARD SPEED" => "自动播放速度",
        "MUSIC VOLUME" => "音乐音量",
        "SOUND VOLUME" => "音效音量",
        "AMBIANCE VOLUME" | "AMBIENCE VOLUME" => "环境音量",
        "VOICE VOLUME" => "语音音量",
        _ => return None,
    })
}

#[derive(Default)]
struct Context<'a> {
    mixed: bool,
    target: Option<&'a str>,
    different: bool,
}

fn suggest<'a>(ctx: &Context<'a>, key: &str, size: bool) -> (&'static str, &'a str) {
    if ctx.mixed || ctx.different {
        return ("conflict", "");
    }
    if size {
        match key {
            "SMALL" => return ("dictionary", "小"),
            "NORMAL" => return ("dictionary", "中"),
            "LARGE" => return ("dictionary", "大"),
            _ => {}
        }
    }
    match (label(key), ctx.target) {
        (Some(_), Some(t))
            if t.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
                && validate(key, t).is_ok() =>
        {
            ("reuse", t)
        }
        (Some(t), None) => ("dictionary", t),
        _ if matches!(key, "LARGE" | "SMALL" | "NORMAL") => ("conflict", ""),
        (_, Some(_)) => ("conflict", ""),
        _ => ("pending", ""),
    }
}

pub(super) fn audit(s: &Selection, patch: &ParsedPatch) -> DisplayCoverage {
    let old = &patch.translations;
    let mut report = DisplayCoverage::default();
    let dynamic: HashSet<_> = s.compatibility.flow.display_keys().collect();
    let mut known = HashSet::new();
    let mut ui = BTreeMap::new();
    let mut contexts: HashMap<String, Context> = HashMap::new();
    let mut size_lines: HashMap<&str, Vec<usize>> = HashMap::new();
    for e in s.entries.iter() {
        let src = e.source.as_str();
        let first = known.insert(src);
        if e.kind == Kind::Interface || dynamic.contains(src) {
            ui.entry(src).or_insert(e);
            if src.eq_ignore_ascii_case("text size") {
                size_lines.entry(&e.file).or_default().push(e.line);
            }
        }
        let ctx = contexts.entry(src.to_ascii_uppercase()).or_default();
        ctx.mixed |= e.kind != Kind::Interface;
        if first {
            if let Some(value) = old.get(src) {
                ctx.different |= ctx.target.is_some_and(|t| t != value);
                ctx.target = Some(value);
            }
        }
    }
    // A former patch may be a strict subset. Refuse to detach unrelated
    // translations or create a backup that this scan couldn't restore.
    if old.keys().any(|k| !known.contains(k.as_str())) {
        report.blocked = "现有补丁含本次扫描以外的原文，请先核对游戏版本，未修改补丁。";
    }
    for lines in size_lines.values_mut() {
        lines.sort_unstable();
    }
    for (src, e) in ui {
        if let Some(t) = old.get(src) {
            if t == src {
                report.unchanged += 1;
            } else {
                report.covered += 1;
            }
            continue;
        }
        report.missing += 1;
        let key = src.to_ascii_uppercase();
        let size = size_lines.get(e.file.as_str()).is_some_and(|lines| {
            let end = lines.partition_point(|line| *line <= e.line);
            end > 0 && e.line - lines[end - 1] <= 32
        });
        let (kind, target) = suggest(&contexts[&key], &key, size);
        match kind {
            "reuse" => report.reused += 1,
            "dictionary" => report.dictionary += 1,
            "conflict" => report.conflicts += 1,
            _ => report.pending += 1,
        }
        report.rows.push(DisplayRow {
            source: src.into(),
            target: target.into(),
            kind,
            file: e.file.clone(),
            line: e.line,
        });
    }
    report.rows.sort_by(|a, b| {
        (a.target.is_empty(), &a.file, a.line, &a.source).cmp(&(
            b.target.is_empty(),
            &b.file,
            b.line,
            &b.source,
        ))
    });
    report.rows.truncate(PAGE);
    report
}

impl Jobs {
    pub fn repair_displays(
        &self,
        w: &Workspace,
        mode: Option<&str>,
        ticket: &str,
        edits: BTreeMap<String, String>,
    ) -> Result<integrity::Integrity, String> {
        self.repair_displays_with(w, mode, ticket, edits, crate::replay::run)
    }

    pub(crate) fn repair_displays_with(
        &self,
        w: &Workspace,
        mode: Option<&str>,
        ticket: &str,
        mut edits: BTreeMap<String, String>,
        run: impl FnOnce(&Game, &dyn Fn() -> bool) -> Result<crate::replay::Report, String>,
    ) -> Result<integrity::Integrity, String> {
        {
            let mut selected = self.exclusive()?;
            let s = selected.as_mut().ok_or(NO_GAME)?;
            let (nonce, revision) = s.display_ticket.take().ok_or(CHANGED)?;
            if nonce != ticket || Some(revision) != s.revision || edits.len() > PAGE {
                return Err(CHANGED.into());
            }
            self.cancellable(CANCELLED, |stop| {
                let (game, _) = s.checked(stop)?;
                let patch = game.read_patch()?;
                if patch.revision != revision {
                    return Err(CHANGED.into());
                }
                let plan = audit(s, &patch);
                if !plan.blocked.is_empty() {
                    return Err(plan.blocked.into());
                }
                let mut rows = patch.translations;
                let before = rows.len();
                for item in plan.rows {
                    let value = edits.remove(&item.source).unwrap_or(item.target);
                    if value.trim().is_empty() {
                        continue;
                    }
                    if value.len() > 32_768 || value == item.source {
                        return Err("请修改无效译文，或清空该项以跳过。".into());
                    }
                    validate(&item.source, &value)
                        .map_err(|msg| format!("{} 第 {} 行：{msg}", item.file, item.line))?;
                    if rows.insert(item.source, value).is_some() {
                        return Err(CHANGED.into());
                    }
                }
                if !edits.is_empty() {
                    return Err(CHANGED.into());
                }
                if rows.len() == before {
                    return Err("没有可补全的界面文字。".into());
                }
                let mut store = w.open(s, "fast")?;
                self.phase
                    .compare_exchange(RUNNING, PUBLISHING, SeqCst, SeqCst)
                    .map_err(|_| CANCELLED)?;
                patches::supplement(s, &game, &mut store, &rows)
            })?;
        }
        self.inspect_with(Some(w), mode, run)
    }
}
