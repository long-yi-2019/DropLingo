//! Optional, local-only rendering probe for installed translations.
//! The child is untrusted even after a successful engine run. Never execute
//! the game's interpreter or use a candidate as an API request on its own.
use droplingo_core::Game;
use serde::Serialize;
#[cfg(windows)]
mod process;
#[cfg(windows)]
mod runtime;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub menu: bool,
    pub opening: bool,
    pub input: bool,
    pub dialogue: bool,
    pub layouts: usize,
    pub missing: usize,
    pub italic: usize,
    pub missing_chars: String,
    /// Untrusted, bounded suggestions only. Match exact approved source keys
    /// in the same game before considering a retry; never upload the trace.
    pub candidates: Vec<String>,
    /// The expected path was sampled. This is not a judgment of quality.
    pub complete: bool,
}

/// Cheap presence check only; the isolated runtime verifies every SDK byte.
pub fn available() -> bool {
    #[cfg(windows)]
    return windows::sdk().is_some();
    #[cfg(not(windows))]
    false
}

pub fn run(game: &Game, cancelled: &dyn Fn() -> bool) -> Result<Report, String> {
    #[cfg(windows)]
    return windows::probe(game, cancelled);
    #[cfg(not(windows))]
    {
        let _ = (game, cancelled);
        Err("隔离回放仅支持 Windows，当前未验证。".into())
    }
}

#[cfg(windows)]
fn check(ok: i32) -> std::io::Result<()> {
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(any(test, windows))]
fn summarize(output: &str, success: bool) -> Result<Report, String> {
    use serde::Deserialize;
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Observed {
        #[serde(rename = "where")]
        phase: String,
        cjk: bool,
        italic: bool,
        missing: String,
        candidate: Option<String>,
    }
    let mut report = Report::default();
    let invalid = "回放结果无法核验，未完成检查。";
    let (mut guard, mut done, mut seen) = (false, false, 0usize);
    for line in output
        .lines()
        .filter_map(|s| s.trim().strip_prefix("DLP1 "))
    {
        if line == "guard" && !guard {
            guard = true;
            continue;
        }
        if !guard || done {
            return Err(invalid.into());
        }
        if line == "end" {
            done = true;
            continue;
        }
        seen += 1;
        if seen > 2048 || line.len() > 32768 {
            return Err(invalid.into());
        }
        let item: Observed = serde_json::from_str(line).map_err(|_| invalid)?;
        match item.phase.as_str() {
            "menu" => report.menu = true,
            "input" => report.input = true,
            "say" => {
                report.dialogue = true;
                report.opening = true;
            }
            "caption" | "choice" => report.opening = true,
            "other" => {}
            _ => return Err(invalid.into()),
        }
        report.layouts += usize::from(item.cjk);
        report.italic += usize::from(item.italic && item.cjk);
        for c in item.missing.chars() {
            if !matches!(c,'\u{3400}'..='\u{9fff}'|'\u{20000}'..='\u{323af}') {
                return Err(invalid.into());
            }
            report.missing += 1;
            if report.missing_chars.len() < 192 && !report.missing_chars.contains(c) {
                report.missing_chars.push(c);
            }
        }
        if let Some(candidate) = item.candidate {
            if report.candidates.len() < 64
                && candidate.len() <= 4096
                && !candidate.trim().is_empty()
                && !candidate
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
                && !report.candidates.contains(&candidate)
            {
                report.candidates.push(candidate);
            }
        }
    }
    if !guard || seen == 0 {
        return Err(invalid.into());
    }
    report.complete = success
        && done
        && report.menu
        && report.opening
        && output.contains("[rpytest] Status: PASSED");
    Ok(report)
}
