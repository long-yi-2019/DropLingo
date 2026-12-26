//! Keep recoverable diagnostics separate from scan blockers. Never expose
//! partial extraction results to translation, publication or patch matching.
use super::{check_cancelled, linked, Scan, SCAN_CANCELLED};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::Path,
};

#[derive(Default)]
pub(super) struct Failures {
    messages: Vec<String>,
    count: usize,
}
impl Failures {
    pub fn add(&mut self, message: String) -> Result<(), String> {
        if message == SCAN_CANCELLED {
            return Err(message);
        }
        self.count += 1;
        if self.messages.len() < 20 {
            self.messages.push(message);
        }
        Ok(())
    }

    pub fn finish(self) -> Result<(), String> {
        if self.count == 0 {
            return Ok(());
        }
        let more = if self.count > self.messages.len() {
            format!("，仅列出前 {} 个", self.messages.len())
        } else {
            String::new()
        };
        Err(format!(
            "{} 个脚本检查失败{more}，未提交部分结果。\n{}",
            self.count,
            self.messages.join("\n")
        ))
    }
}

// Require positive evidence from both bundled files. Do not import or execute
// the engine. Unknown, stripped or customized policy stays a blocking error.
fn policy_file(dir: &Path, name: &str) -> Option<String> {
    let path = dir.join(name);
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || linked(&meta) || meta.len() > 1 << 20 {
        return None;
    }
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take((1 << 20) + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() as u64 == meta.len()).then_some(text)
}

pub(super) fn permissive_engine(game: &Path) -> bool {
    let Some(root) = game.parent() else {
        return false;
    };
    let dir = root.join("renpy");
    if !dir
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && !linked(&m))
    {
        return false;
    }
    let (Some(config), Some(parser)) = (
        policy_file(&dir, "config.py"),
        policy_file(&dir, "parser.py"),
    ) else {
        return false;
    };
    let mut declarations = config
        .lines()
        .filter(|l| !l.trim_start().starts_with('#') && l.contains("check_conflicting_properties"));
    let Some(decl) = declarations.next() else {
        return false;
    };
    if declarations.next().is_some()
        || decl.split('#').next().unwrap_or("").trim_end() != "check_conflicting_properties = False"
    {
        return false;
    }
    let mut lines = parser
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    let found = lines.any(|l| l == "if renpy.config.check_conflicting_properties:");
    found
        && lines.next() == Some("release(\"check_conflicting_properties\")")
        && lines.next() == Some("else:")
        && lines.next() == Some("pop(\"check_conflicting_properties\")")
}

pub(super) fn preserve(
    scan: &mut Scan,
    existing: &HashSet<String>,
    supplements: Vec<usize>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    scan.occurrences = scan.entries.len();
    let mut unique = HashMap::new();
    let mut extras = supplements.into_iter().peekable();
    for (i, e) in scan.entries.iter().enumerate() {
        if i % 1024 == 0 {
            check_cancelled(cancelled)?;
        }
        let added = extras.next_if_eq(&i).is_some();
        let (protected, only_supplemental) = unique.entry(&e.source).or_insert_with(|| {
            let protected = existing.contains(&e.source);
            if protected {
                scan.excluded.push(e.source.clone());
            }
            (protected, true)
        });
        *only_supplemental &= added;
        scan.supplemental_occurrences += usize::from(added && !*protected);
    }
    scan.supplemental = unique
        .values()
        .filter(|&&(protected, extra)| !protected && extra)
        .count();
    scan.original_unique = unique.len();
    if scan.excluded.is_empty() {
        return Ok(());
    }
    scan.excluded.sort_unstable();
    scan.warnings.push(format!(
        "已有原语言翻译表占用 {} 个原文键，已保留已有译文并排除相应条目。",
        scan.excluded.len()
    ));

    // Renumber predecessor indices, bypassing only removed nodes. A chain
    // can go backwards, forwards across files or through a cycle of jumps.
    let mut keep = Vec::with_capacity(scan.entries.len());
    let mut next = 0;
    scan.entries.retain(|e| {
        let kept = !existing.contains(&e.source);
        keep.push(kept.then_some(next));
        next += usize::from(kept);
        kept
    });
    let mut parents: Vec<_> = scan.scenes.iter().map(|s| s.previous).collect();
    let mut path = Vec::new();
    let mut scenes = Vec::with_capacity(next);
    let mut replacement_heads = HashMap::new();
    for (i, mut scene) in scan.scenes.drain(..).enumerate() {
        if i % 1024 == 0 {
            check_cancelled(cancelled)?;
        }
        let Some(id) = keep[i] else { continue };
        // A nonzero branch is the one-based index of the first entry in
        // the arm. Stamps use it to identify the menu choice. If that entry
        // was protected, use the first remaining entry of this arm only.
        if let Some(head) = scene.branch.checked_sub(1) {
            scene.branch =
                1 + keep[head].unwrap_or_else(|| *replacement_heads.entry(head).or_insert(id));
        }
        let mut p = scene.previous;
        while let Some(j) = p {
            if keep[j].is_some() {
                break;
            }
            path.push(j);
            p = parents[j].take();
        }
        for j in path.drain(..) {
            parents[j] = p;
        }
        scene.previous = p.and_then(|j| keep[j]).filter(|other| *other != id);
        scenes.push(scene);
    }
    scan.scenes = scenes;
    Ok(())
}
