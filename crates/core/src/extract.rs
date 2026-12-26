//! Static extraction only. Never run expressions or load the Ren'Py runtime.
pub mod flow;
mod lexer;
pub(crate) mod native;
mod scene;
mod tables;
mod visibility;

use self::lexer::Token;
use crate::{Entry, Kind};

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Script,
    Menu,
    Screen,
    MarkedOnly,
    Skip,
}

type ParseResult<T = ()> = Result<T, &'static str>;

/// A decompiler may emit `init -501 screen ...` instead of `screen ...`.
/// Peel the optional priority once so extraction, tables and flow all see
/// the same declaration. Keep block-only `init N:` and `init offset` intact.
fn statement_body<'a, 's>(tokens: &'a [Token<'s>]) -> &'a [Token<'s>] {
    if tokens.first().is_none_or(|t| t.code != "init") {
        return tokens;
    }
    let mut body = &tokens[1..];
    let sign = usize::from(body.first().is_some_and(|t| matches!(t.code, "-" | "+")));
    if body
        .get(sign)
        .is_some_and(|t| t.code.bytes().all(|c| c.is_ascii_digit()))
    {
        body = &body[sign + 1..];
    }
    match body.first().map(|t| t.code) {
        Some(
            "screen" | "style" | "transform" | "image" | "layeredimage" | "python" | "define"
            | "default" | "translate",
        ) => body,
        _ => tokens,
    }
}

/// One budget for all scripts. Every occurrence stores its own location and
/// speaker, which can be far longer than a short line of dialogue.
pub(crate) struct Collector<'a> {
    pub entries: Vec<Entry>,
    pub tables: tables::Tables,
    pub native: native::Survey,
    pub supplements: Vec<usize>,
    pub uncertain: usize,
    pub data: flow::Program,
    routes: scene::Routes,
    remaining: usize,
    cancelled: &'a dyn Fn() -> bool,
}

impl<'a> Collector<'a> {
    pub(crate) fn new(cancelled: &'a dyn Fn() -> bool) -> Self {
        Self {
            entries: Vec::new(),
            tables: tables::Tables::default(),
            native: native::Survey::default(),
            supplements: Vec::new(),
            uncertain: 0,
            data: flow::Program::default(),
            routes: scene::Routes::default(),
            remaining: 256 << 20,
            cancelled,
        }
    }

    pub(crate) fn finish(self) -> Result<(Vec<Entry>, Vec<crate::Scene>), String> {
        Ok((self.entries, self.routes.resolve(self.cancelled)?))
    }

    pub(crate) fn scan(&mut self, path: &str, script: &str, in_tl: bool) -> Result<(), String> {
        self.parse(path, script, true, in_tl).map_err(|error| {
            if error == crate::SCAN_CANCELLED {
                error.to_owned()
            } else {
                format!("{path}  {error}")
            }
        })
    }

    fn parse(&mut self, path: &str, script: &str, checked: bool, in_tl: bool) -> ParseResult {
        let mut out = Output {
            path,
            checked,
            entries: &mut self.entries,
            supplements: &mut self.supplements,
            uncertain: &mut self.uncertain,
            remaining: &mut self.remaining,
            cancelled: self.cancelled,
        };
        let mut blocks: Vec<(usize, Scope)> = Vec::new();
        let mut flow = scene::Flow::default();
        let mut table = tables::Block::default();
        let mut native = self.native.file(path);
        let mut unit = flow::Unit::new(path);
        let mut observer = flow::state::Observer::default();
        lexer::statements(script, self.cancelled, checked, |indent, tokens| {
            let tokens = statement_body(tokens);
            // Files in tl/ and .rpym modules can also register keys.
            if checked {
                table.statement(indent, tokens, path, &mut self.tables, out.remaining)?;
                self.native.statement(&mut native, indent, tokens);
            }
            if in_tl {
                return Ok(());
            }
            while blocks.last().is_some_and(|(i, _)| indent <= *i) {
                blocks.pop();
            }
            let parent = blocks.last().map_or(Scope::Script, |&(_, s)| s);
            let before = *out.uncertain;
            let entry_start = out.entries.len();
            let child = out.statement(parent, tokens)?;
            if checked && parent != Scope::Skip && tokens[0].code != "translate" {
                self.native.original(tokens, out.entries, entry_start);
                let start = self.data.site_count();
                unit.statement(
                    &mut self.data,
                    indent,
                    tokens,
                    parent,
                    *out.uncertain - before,
                );
                observer.statement(&unit, &mut self.data, indent, tokens, parent, start);
            }
            flow.statement(
                indent,
                tokens,
                parent,
                &mut self.routes,
                out.entries.len(),
                out.remaining,
            )?;
            if tokens.last().is_some_and(|t| t.code == ":") && child != parent {
                blocks.push((indent, child));
            }
            Ok(())
        })?;
        table.finish()
    }
}

/// Return occurrences in script order, keeping each speaker and source location.
/// For snippets, preserve the completed statements before an unfinished literal.
pub fn extract(path: &str, script: &str) -> Vec<Entry> {
    let mut output = Collector::new(&|| false);
    output.remaining = usize::MAX;
    let _ = output.parse(path, script, false, false);
    output.entries
}

struct Output<'a> {
    path: &'a str,
    checked: bool,
    entries: &'a mut Vec<Entry>,
    supplements: &'a mut Vec<usize>,
    uncertain: &'a mut usize,
    remaining: &'a mut usize,
    cancelled: &'a dyn Fn() -> bool,
}

impl Output<'_> {
    fn decode(&self, text: &str, say: bool) -> ParseResult<Option<String>> {
        match lexer::decode(text, say) {
            None if self.checked => Err("脚本中存在无法解析的字符串转义。"),
            source => Ok(source),
        }
    }

    fn add(&mut self, token: Token<'_>, kind: Kind, speaker: Option<&str>) -> ParseResult {
        let Some(body) = token.literal() else {
            return Ok(());
        };
        let say = matches!(kind, Kind::Dialogue | Kind::Narration | Kind::Choice);
        if token.raw() {
            self.push(body.to_owned(), token.line, kind, speaker)?;
        } else if say && token.triple() {
            // In monologue mode each paragraph becomes its own say statement.
            let mut paragraph = String::new();
            let mut start = token.line;
            for (offset, line) in body.lines().chain([""]).enumerate() {
                if (self.cancelled)() {
                    return Err(crate::SCAN_CANCELLED);
                }
                let line = line.trim();
                if line.is_empty() {
                    if !paragraph.is_empty() && paragraph != "{clear}" {
                        if let Some(source) = self.decode(&paragraph, true)? {
                            self.push(source, start, kind, speaker)?;
                        }
                    }
                    paragraph.clear();
                } else {
                    if paragraph.is_empty() {
                        start = token.line + offset;
                    } else {
                        paragraph.push(' ');
                    }
                    paragraph.push_str(line);
                }
            }
        } else if let Some(source) = self.decode(body, say)? {
            self.push(source, token.line, kind, speaker)?;
        }
        Ok(())
    }

    fn push(
        &mut self,
        source: String,
        line: usize,
        kind: Kind,
        speaker: Option<&str>,
    ) -> ParseResult {
        if source.trim().is_empty() {
            return Ok(());
        }
        let cost = std::mem::size_of::<Entry>()
            + std::mem::size_of::<crate::Scene>()
            + source.capacity()
            + self.path.len()
            + speaker.map_or(0, str::len);
        *self.remaining = self
            .remaining
            .checked_sub(cost)
            .ok_or("提取的文本与上下文超过 256 MiB 上限。")?;
        self.entries.push(Entry {
            source,
            file: self.path.into(),
            line,
            kind,
            speaker: speaker.map(str::to_owned),
        });
        Ok(())
    }

    fn supplement(&mut self, token: Token<'_>, kind: Kind) -> ParseResult {
        // Even a caption classified as narration is an expression evaluated
        // by ParameterizedText. Python preserves runs of spaces and newlines.
        let body = token.literal().expect("audited string token");
        let value = if token.raw() {
            body.to_owned()
        } else if let Some(value) = self.decode(body, false)? {
            value
        } else {
            return Ok(());
        };
        if !value.trim().is_empty() {
            *self.remaining = self
                .remaining
                .checked_sub(std::mem::size_of::<usize>())
                .ok_or("提取的文本与上下文超过 256 MiB 上限。")?;
            self.supplements.push(self.entries.len());
            self.push(value, token.line, kind, None)?;
        }
        Ok(())
    }

    fn statement(&mut self, parent: Scope, t: &[Token<'_>]) -> ParseResult<Scope> {
        use Scope::*;
        let head = t[0].code;
        if parent == Skip || head == "translate" {
            return Ok(Skip);
        }
        let audit = visibility::inspect(parent, t, self.cancelled)?;
        *self.uncertain += audit.uncertain;
        let mut character = None;
        let mut label = false;
        let child = match head {
            _ if parent == MarkedOnly => MarkedOnly,
            "python" | "image" | "transform" | "style" | "layeredimage" | "show" | "scene" => {
                MarkedOnly
            }
            "text" | "textbutton" => {
                label = t.get(1).and_then(|v| v.literal()).is_some()
                    && t.get(2).is_none_or(|x| x.word() || x.code == ":");
                Screen
            }
            "screen" => Screen,
            _ if parent == Screen => Screen,
            "define" | "default" => {
                character = character_name(t);
                Script
            }
            "menu" => Menu,
            _ => {
                self.say(t, parent == Menu)?;
                Script
            }
        };
        for (i, token) in t.iter().enumerate() {
            if label && i == 1 {
                self.add(*token, Kind::Interface, None)?;
            } else if let Some((_, symbol)) = character.filter(|&(index, _)| index == i) {
                let name = marked(&t[i..]).unwrap_or(*token);
                self.add(name, Kind::Character, Some(symbol))?;
            } else if let Some(value) = marked(&t[i..]) {
                self.add(value, Kind::Interface, None)?;
            } else if let Some(&(index, kind)) = audit.sites.get(&i) {
                self.supplement(t[index], kind)?;
            }
        }
        Ok(child)
    }

    fn say(&mut self, t: &[Token<'_>], in_menu: bool) -> ParseResult {
        let first = t[0];
        if in_menu && first.literal().is_some() && t.last().unwrap().code == ":" {
            return self.add(first, Kind::Choice, None);
        }
        let Some(i) = say_index(t) else {
            return Ok(());
        };
        if i == 0 {
            return self.add(first, Kind::Narration, None);
        }
        if let Some(name) = first.literal() {
            let name = if first.raw() {
                name.to_owned()
            } else {
                let Some(decoded) = self.decode(name, false)? else {
                    return Ok(());
                };
                decoded
            };
            self.push(name.clone(), first.line, Kind::Character, Some(&name))?;
            self.add(t[i], Kind::Dialogue, Some(&name))
        } else {
            self.add(t[i], Kind::Dialogue, Some(first.code))
        }
    }
}

// The main script and native translation blocks must agree on what is speech.
fn say_index(t: &[Token<'_>]) -> Option<usize> {
    let first = *t.first()?;
    if first.literal().is_some() {
        if say_end(&t[1..]) {
            return Some(0);
        }
    } else if !first.word()
        || matches!(
            first.code,
            "call"
                | "jump"
                | "play"
                | "queue"
                | "stop"
                | "voice"
                | "return"
                | "pause"
                | "if"
                | "elif"
                | "while"
                | "hide"
                | "with"
                | "label"
                | "window"
                | "camera"
                | "old"
                | "new"
                | "init"
                | "set"
                | "audio"
                | "music"
                | "sound"
        )
    {
        return None;
    }

    // A named say statement may include image attributes and @ temporary ones.
    let i = t[1..].iter().position(|x| x.literal().is_some())? + 1;
    if !t[1..i].iter().all(|x| {
        x.word() || x.code.starts_with(|c: char| c.is_ascii_digit()) || matches!(x.code, "-" | "@")
    }) || !say_end(&t[i + 1..])
    {
        return None;
    }
    Some(i)
}

fn say_end(t: &[Token<'_>]) -> bool {
    t.first()
        .is_none_or(|x| matches!(x.code, "with" | "id" | "nointeract" | "("))
}

fn marked<'a>(t: &[Token<'a>]) -> Option<Token<'a>> {
    match t {
        [name, open, s, close, ..] if name.code == "_" && open.code == "(" && close.code == ")" => {
            Some(*s)
        }
        _ => None,
    }
}

/// Locate the first positional argument or the explicit name= argument.
/// With dynamic=True the string is an expression to evaluate, not a name.
fn character_name<'a>(t: &[Token<'a>]) -> Option<(usize, &'a str)> {
    let eq = t.iter().position(|x| x.code == "=")?;
    if t.get(eq + 1)?.code != "Character" || t.get(eq + 2)?.code != "(" {
        return None;
    }
    let mut name = eq + 3;
    let mut depth = 0;
    for (i, token) in t.iter().enumerate().skip(name) {
        match token.code {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" if depth == 0 => break,
            ")" | "]" | "}" => depth -= 1,
            "name" if depth == 0 && t.get(i + 1)?.code == "=" => name = i + 2,
            "dynamic"
                if depth == 0 && t.get(i + 1)?.code == "=" && t.get(i + 2)?.code != "False" =>
            {
                return None
            }
            _ => {}
        }
    }
    let end = name
        + if marked(t.get(name..)?).is_some() {
            4
        } else {
            1
        };
    matches!(t.get(end)?.code, "," | ")").then_some((name, t[eq - 1].code))
}

#[cfg(test)]
mod tests;
