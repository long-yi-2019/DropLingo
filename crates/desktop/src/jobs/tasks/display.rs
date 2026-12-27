//! Audit actual interface keys. Case folding is only a way to find possible
//! matches, never a change to the game's global, case-sensitive string table.
use super::*;
use droplingo_core::ParsedPatch;

const PAGE: usize = 256;

#[derive(Debug, Default, Serialize)]
pub struct DisplayCoverage {
    pub page: usize,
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
    page_audit(s, patch, 0)
}

fn page_audit(s: &Selection, patch: &ParsedPatch, page: usize) -> DisplayCoverage {
    let old = &patch.translations;
    let mut report = DisplayCoverage {
        page,
        ..Default::default()
    };
    let dynamic: HashSet<_> = s.compatibility.flow.display_keys().collect();
    let mut known = HashSet::new();
    let mut ui = BTreeMap::new();
    let mut contexts: HashMap<String, Context> = HashMap::new();
    let mut sizes: HashMap<&str, [Vec<usize>; 4]> = HashMap::new();
    let mut duplicates = HashSet::new();
    for e in s.entries.iter() {
        let src = e.source.as_str();
        let first = known.insert(src);
        if e.kind == Kind::Interface || dynamic.contains(src) {
            ui.entry(src).or_insert(e);
            if !first {
                duplicates.insert(src);
            }
            if let Some(i) = ["TEXT SIZE", "SMALL", "NORMAL", "LARGE"]
                .iter()
                .position(|k| src.eq_ignore_ascii_case(k))
            {
                sizes.entry(&e.file).or_default()[i].push(e.line);
            }
            if !old.contains_key(src) {
                contexts.entry(src.to_ascii_uppercase()).or_default();
            }
        }
    }
    // Only missing UI keys need a case-insensitive index. Don't retain
    // an uppercase copy of the entire game to look up short labels.
    let max = contexts.keys().map(String::len).max().unwrap_or_default();
    for e in s.entries.iter().filter(|e| e.source.len() <= max) {
        if let Some(ctx) = contexts.get_mut(&e.source.to_ascii_uppercase()) {
            ctx.mixed |= e.kind != Kind::Interface;
            if let Some(value) = old.get(&e.source) {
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
    for group in sizes.values_mut() {
        for lines in group {
            lines.sort_unstable();
        }
    }
    let mut missing = Vec::new();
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
        // No size inference from a single nearby heading or a reused key.
        let size = !duplicates.contains(src)
            && sizes.get(e.file.as_str()).is_some_and(|group| {
                let end = group[0].partition_point(|line| *line <= e.line);
                if end == 0 {
                    return false;
                }
                let title = group[0][end - 1];
                e.line - title <= 32
                    && group[1..].iter().all(|lines| {
                        lines
                            .get(lines.partition_point(|line| *line < title))
                            .is_some_and(|line| *line - title <= 32)
                    })
            });
        let (kind, target) = suggest(&contexts[&key], &key, size);
        match kind {
            "reuse" => report.reused += 1,
            "dictionary" => report.dictionary += 1,
            "conflict" => report.conflicts += 1,
            _ => report.pending += 1,
        }
        missing.push((
            target.is_empty(),
            e.file.as_str(),
            e.line,
            src,
            kind,
            target,
        ));
    }
    missing.sort_unstable();
    report.rows = missing
        .into_iter()
        .skip(page.saturating_mul(PAGE))
        .take(PAGE)
        .map(|(_, file, line, source, kind, target)| DisplayRow {
            source: source.into(),
            file: file.into(),
            line,
            kind,
            target: target.into(),
        })
        .collect();
    report
}

impl Jobs {
    pub fn display_page(&self, ticket: &str, page: usize) -> Result<DisplayCoverage, String> {
        let selected = self.exclusive()?;
        let s = selected.as_ref().ok_or(NO_GAME)?;
        let (nonce, revision) = s.display_ticket.as_ref().ok_or(CHANGED)?;
        if nonce != ticket || Some(*revision) != s.revision {
            return Err(CHANGED.into());
        }
        let patch = s.game()?.read_patch()?;
        if patch.revision != *revision {
            return Err(CHANGED.into());
        }
        let mut result = page_audit(s, &patch, page);
        if result.rows.is_empty() {
            return Err("该页已不存在，请重新检查。".into());
        }
        result.ticket = nonce.clone();
        Ok(result)
    }

    pub fn repair_displays(
        &self,
        w: &Workspace,
        mode: Option<&str>,
        ticket: &str,
        edits: BTreeMap<String, String>,
    ) -> Result<integrity::Integrity, String> {
        self.repair_display_page(w, mode, ticket, edits, 0)
    }

    pub fn repair_display_page(
        &self,
        w: &Workspace,
        mode: Option<&str>,
        ticket: &str,
        edits: BTreeMap<String, String>,
        page: usize,
    ) -> Result<integrity::Integrity, String> {
        self.repair_displays_with(w, mode, ticket, edits, page, crate::replay::run)
    }

    pub(crate) fn repair_displays_with(
        &self,
        w: &Workspace,
        mode: Option<&str>,
        ticket: &str,
        mut edits: BTreeMap<String, String>,
        page: usize,
        run: impl FnOnce(&Game, &dyn Fn() -> bool) -> Result<crate::replay::Report, String>,
    ) -> Result<integrity::Integrity, String> {
        {
            let mut selected = self.exclusive()?;
            let s = selected.as_mut().ok_or(NO_GAME)?;
            let (nonce, revision) = s.display_ticket.clone().ok_or(CHANGED)?;
            if nonce != ticket || Some(revision) != s.revision || edits.len() > PAGE {
                return Err(CHANGED.into());
            }
            self.cancellable(CANCELLED, |stop| {
                let (game, _) = s.checked(stop)?;
                let patch = game.read_patch()?;
                if patch.revision != revision {
                    return Err(CHANGED.into());
                }
                let plan = page_audit(s, &patch, page);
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
