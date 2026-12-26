//! Find the default-language registrations before choosing patch keys.
//! Only recognize static literals, never evaluate Python or a translation.
use super::{
    lexer::{self, Token},
    ParseResult,
};
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct Tables {
    pub keys: HashSet<String>,
    pub first: Option<String>,
    pub property_override: bool,
}

#[derive(Default)]
pub(super) struct Block {
    header: Option<usize>,
    body: Option<usize>,
    pending: Option<String>,
}

const UNKNOWN: &str = "无法确认 translate None strings 的完整键值，请检查原语言翻译表。";

impl Block {
    pub(super) fn finish(&self) -> ParseResult {
        if self.header.is_some() && (self.body.is_none() || self.pending.is_some()) {
            return Err(UNKNOWN);
        }
        Ok(())
    }

    pub(super) fn statement(
        &mut self,
        indent: usize,
        tokens: &[Token<'_>],
        path: &str,
        tables: &mut Tables,
        remaining: &mut usize,
    ) -> ParseResult {
        if let Some(parent) = self.header {
            if indent > parent {
                if *self.body.get_or_insert(indent) != indent || tokens.len() != 2 {
                    return Err(UNKNOWN);
                }
                match tokens[0].code {
                    "old" if self.pending.is_none() => self.pending = Some(value(tokens[1])?),
                    "new" if self.pending.is_some() => {
                        value(tokens[1])?;
                        let key = self.pending.take().unwrap();
                        *remaining = remaining
                            .checked_sub(key.capacity() + 64)
                            .ok_or("提取的文本与上下文超过 256 MiB 上限。")?;
                        if !tables.keys.insert(key) {
                            return Err("原语言翻译表重复注册了同一原文，请先消除冲突。");
                        }
                        tables.first.get_or_insert_with(|| path.to_owned());
                    }
                    _ => return Err(UNKNOWN),
                }
                return Ok(());
            }
            self.finish()?;
            *self = Self::default();
        }
        if tokens
            .iter()
            .take(3)
            .map(|t| t.code)
            .eq(["translate", "None", "strings"])
        {
            if tokens.len() != 4 || tokens[3].code != ":" {
                return Err(UNKNOWN);
            }
            self.header = Some(indent);
            return Ok(());
        }
        let indirect = tokens
            .iter()
            .any(|s| matches!(s.code, "setattr" | "config" | "__dict__"));
        for (i, t) in tokens.iter().enumerate() {
            if t.code == "add_string_translation"
                && tokens.get(i + 1).is_some_and(|s| s.code == "(")
            {
                return Err("检测到动态注册翻译表，无法确认原语言翻译键。");
            }
            if t.code == "check_conflicting_properties" {
                let tail = &tokens[i + 1..];
                if !tail.iter().map(|t| t.code).eq(["=", "False"]) {
                    tables.property_override = true;
                }
            } else if indirect && t.literal() == Some("check_conflicting_properties") {
                tables.property_override = true;
            }
        }
        Ok(())
    }
}

fn value(token: Token<'_>) -> ParseResult<String> {
    // Translation table strings use Python's literal rules, not say strings.
    let body = token.literal().ok_or(UNKNOWN)?;
    if token.code.starts_with('\x60') {
        return Err(UNKNOWN);
    }
    if token.raw() {
        return Ok(body.to_owned());
    }
    // Unknown Unicode names and octal escape spellings are not equivalent
    // to verbatim backslashes. Reject rather than miss a duplicate.
    let mut chars = body.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' && matches!(chars.next(), Some('N' | '0'..='7' | 'a' | 'b' | 'f' | 'v')) {
            return Err(UNKNOWN);
        }
    }
    lexer::decode(body, false).ok_or(UNKNOWN)
}
