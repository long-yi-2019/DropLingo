#[derive(Clone, Copy)]
pub(super) struct Token<'a> {
    pub code: &'a str,
    pub line: usize,
}

impl<'a> Token<'a> {
    pub fn literal(self) -> Option<&'a str> {
        let (prefix, delimiter) = opening(self.code)?;
        Some(&self.code[prefix.len() + delimiter.len()..self.code.len() - delimiter.len()])
    }

    pub fn raw(self) -> bool {
        self.code.starts_with(['r', 'R'])
    }

    pub fn triple(self) -> bool {
        opening(self.code).is_some_and(|(_, delimiter)| delimiter.len() == 3)
    }

    pub fn word(self) -> bool {
        self.code
            .starts_with(|c: char| c == '_' || c.is_alphabetic())
    }
}

fn opening(code: &str) -> Option<(&str, &str)> {
    let n = usize::from(code.starts_with(['r', 'R', 'u', 'U']));
    let quoted = &code[n..];
    if !quoted.starts_with(['\'', '"', '`']) {
        return None;
    }
    let triple = quoted
        .as_bytes()
        .get(..3)
        .is_some_and(|s| s[0] == s[1] && s[1] == s[2]);
    Some((&code[..n], &quoted[..if triple { 3 } else { 1 }]))
}

/// Say/menu strings use Ren'Py's lexer. Character and screen expressions,
/// including _(), use Python string rules. Both are decoded statically.
pub(super) fn decode(body: &str, say: bool) -> Option<String> {
    let mut chars = body.chars().peekable();
    let mut out = String::with_capacity(body.len());
    while let Some(c) = chars.next() {
        let escaped = c == '\\';
        let c = if escaped { chars.next()? } else { c };
        if say && matches!(c, ' ' | '\n') {
            while chars.next_if(|ch| matches!(ch, ' ' | '\n')).is_some() {}
            out.push(' ');
            continue;
        }
        if !escaped {
            out.push(c);
            continue;
        }
        match c {
            'n' => out.push('\n'),
            '[' | '{' | '%' if say => {
                out.push(c);
                out.push(c);
            }
            'u' | 'x' | 'U' if !say || c == 'u' => {
                let count = match c {
                    'x' => 2,
                    'U' => 8,
                    _ => 4,
                };
                let mut num = 0;
                for i in 0..count {
                    match chars.next_if(char::is_ascii_hexdigit) {
                        Some(digit) => num = 16 * num + digit.to_digit(16)?,
                        None if say && i > 0 => break,
                        None => return None,
                    }
                }
                out.push(char::from_u32(num)?);
            }
            _ if say => out.push(c),
            '"' | '\'' | '\\' => out.push(c),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            '\n' => (),
            _ => {
                out.push('\\');
                out.push(c);
            }
        }
    }
    Some(out)
}

/// Group continued script lines without interpreting Python expressions.
pub(super) fn statements(
    script: &str,
    cancelled: &dyn Fn() -> bool,
    checked: bool,
    mut visit: impl FnMut(usize, &[Token<'_>]) -> super::ParseResult,
) -> super::ParseResult {
    let normalized;
    let script = if script.contains('\r') {
        normalized = script.replace("\r\n", "\n").replace('\r', "\n");
        normalized.as_str()
    } else {
        script
    };
    let mut rest = script.trim_start_matches('\u{feff}');
    let mut line = 1;
    let mut depth = 0usize;
    let mut indent = 0;
    let mut tokens = Vec::new();
    let mut checkpoint = rest.len();
    let mut check = |len: usize| {
        if len <= checkpoint {
            if cancelled() {
                return Err(crate::SCAN_CANCELLED);
            }
            checkpoint = len.saturating_sub(16 << 10);
        }
        Ok(())
    };
    while let Some(c) = rest.chars().next() {
        check(rest.len())?;
        let start = rest;
        let token_line = line;
        rest = &rest[c.len_utf8()..];
        match c {
            ' ' | '\t' | '\r' => {
                if tokens.is_empty() {
                    indent += 1;
                }
                continue;
            }
            '#' => {
                rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
                continue;
            }
            '\\' if rest.starts_with('\n') => {
                line += 1;
                rest = &rest[1..];
                continue;
            }
            '\n' => {
                line += 1;
                if depth == 0 {
                    if !tokens.is_empty() {
                        visit(indent, &tokens)?;
                        tokens.clear();
                    }
                    indent = 0;
                }
                continue;
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ => {
                if let Some((prefix, delimiter)) = opening(start) {
                    rest = &start[prefix.len() + delimiter.len()..];
                    loop {
                        check(rest.len())?;
                        if let Some(after) = rest.strip_prefix(delimiter) {
                            rest = after;
                            break;
                        }
                        rest = rest.strip_prefix('\\').unwrap_or(rest);
                        let Some(ch) = rest.chars().next() else {
                            return Err("脚本中存在未闭合的字符串。");
                        };
                        rest = &rest[ch.len_utf8()..];
                        line += usize::from(ch == '\n');
                    }
                } else if c.is_alphanumeric() || c == '_' {
                    rest = rest.trim_start_matches(|ch: char| ch.is_alphanumeric() || ch == '_');
                }
            }
        }
        if checked && tokens.len() >= 262_144 {
            return Err("脚本中单条语句过长，已停止扫描。");
        }
        tokens.push(Token {
            code: &start[..start.len() - rest.len()],
            line: token_line,
        });
    }
    if depth > 0 {
        return Err("脚本中存在未闭合的括号。");
    }
    if !tokens.is_empty() {
        visit(indent, &tokens)?;
    }
    Ok(())
}
