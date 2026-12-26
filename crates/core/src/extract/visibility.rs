//! Independently enumerate display sites, not dialogue or translation markers.
//! Match by token position so that repeated literals in different locations
//! retain their own scene context. Nothing here evaluates script expressions.
use super::{lexer::Token, Kind, ParseResult, Scope};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Audit {
    // Emission slot -> actual literal and its display role. For _("...") the
    // ordinary parser emits at "_", not at the string token.
    pub sites: BTreeMap<usize, (usize, Kind)>,
    pub uncertain: usize,
}

fn begins(tokens: &[Token<'_>], pattern: &[&str]) -> bool {
    tokens
        .iter()
        .take(pattern.len())
        .map(|t| t.code)
        .eq(pattern.iter().copied())
}

/// A Python string, optionally grouped or enclosed in the translation marker.
/// Returns the marker/literal slot, string token and first unconsumed token.
fn literal(tokens: &[Token<'_>], start: usize) -> Option<(usize, usize, usize)> {
    let mut i = start;
    while tokens.get(i)?.code == "(" {
        i += 1;
    }
    let marked = begins(&tokens[i..], &["_", "("]);
    let value = i + if marked { 2 } else { 0 };
    tokens.get(value)?.literal()?;
    let mut end = value + 1;
    for _ in 0..(i - start + usize::from(marked)) {
        if tokens.get(end)?.code != ")" {
            return None;
        }
        end += 1;
    }
    Some((i, value, end))
}

impl Audit {
    fn site(&mut self, t: &[Token<'_>], start: usize, kind: Kind, ok: impl Fn(&str) -> bool) {
        if let Some((slot, value, end)) = literal(t, start) {
            if t.get(end).is_none_or(|next| ok(next.code)) {
                self.sites.insert(slot, (value, kind));
                return;
            }
        }
        self.uncertain += 1;
    }

    /// Inspect only top-level arguments. Limit the lookahead so malicious
    /// chains of nested calls cannot trigger quadratic work.
    fn argument(&mut self, tokens: &[Token<'_>], start: usize, key: &str, kind: Kind) {
        let t = &tokens[..tokens.len().min(start + 512)];
        let mut depth = 0usize;
        let mut first = true;
        let mut at_start = true;
        for i in start..t.len() {
            if at_start && t[i].code != ")" {
                let named = t.get(i + 1).is_some_and(|v| v.code == "=");
                if first && !named || named && t[i].code == key {
                    let value = if named { i + 2 } else { i };
                    if let Some((slot, token, end)) = literal(t, value) {
                        if t.get(end).is_some_and(|v| matches!(v.code, ")" | ",")) {
                            self.sites.insert(slot, (token, kind));
                            return;
                        }
                    }
                    break;
                }
                at_start = false;
                first = false;
            }
            match t[i].code {
                "(" | "{" | "[" => depth += 1,
                ")" | "}" | "]" if depth == 0 => break,
                ")" | "}" | "]" => depth -= 1,
                "," if depth == 0 => at_start = true,
                _ => {}
            }
        }
        self.uncertain += 1;
    }
}

pub(super) fn inspect(
    scope: Scope,
    t: &[Token<'_>],
    cancelled: &dyn Fn() -> bool,
) -> ParseResult<Audit> {
    use Kind::{Interface, Narration};
    let mut audit = Audit::default();
    if matches!(scope, Scope::Script | Scope::Menu) {
        if matches!(t[0].code, "show" | "scene") {
            if begins(&t[1..], &["text"]) {
                audit.site(t, 2, Narration, |s| {
                    matches!(
                        s,
                        "as" | "at" | "behind" | "onlayer" | "zorder" | "with" | ":"
                    )
                });
            } else if begins(&t[1..], &["expression", "Text", "("]) {
                audit.argument(t, 4, "text", Narration);
            }
        } else if begins(t, &["call", "screen", "input", "("]) {
            audit.argument(t, 4, "prompt", Interface);
        }
    }
    if scope != Scope::MarkedOnly && matches!(t[0].code, "text" | "textbutton") {
        audit.site(t, 1, Interface, |next| {
            next == ":" || next.starts_with(|c: char| c == '_' || c.is_alphabetic())
        });
    }
    for (i, token) in t.iter().enumerate() {
        if i > 0 && i % 1024 == 0 && cancelled() {
            return Err(crate::SCAN_CANCELLED);
        }
        if token.code != "renpy" || (i > 0 && t[i - 1].code == ".") {
            continue;
        }
        let rest = &t[i + 1..];
        if begins(rest, &[".", "input", "("]) {
            audit.argument(t, i + 4, "prompt", Interface);
        } else if begins(rest, &[".", "call_screen", "("])
            && rest.get(3).and_then(|v| v.literal()) == Some("input")
            && rest.get(4).is_some_and(|v| v.code == ",")
        {
            audit.argument(t, i + 6, "prompt", Interface);
        }
    }
    Ok(audit)
}
