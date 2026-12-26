//! Conservative predecessor links. Never parse conditions or run expressions.
use super::{lexer::Token, ParseResult, Scope};
use crate::Scene;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Routes {
    pub scenes: Vec<Scene>,
    incoming: HashMap<String, Option<usize>>,
}

impl Routes {
    pub fn resolve(mut self, cancelled: &dyn Fn() -> bool) -> Result<Vec<Scene>, String> {
        // Labels can follow their caller, precede it, or live in another script.
        for (i, scene) in self.scenes.iter_mut().enumerate() {
            if self.incoming.is_empty() {
                break;
            }
            if i % 1024 == 0 && cancelled() {
                return Err(crate::SCAN_CANCELLED.into());
            }
            if let Some(from) = self.incoming.remove(&scene.name) {
                if scene.previous.is_none() && from != Some(i) {
                    scene.previous = from;
                }
            }
        }
        Ok(self.scenes)
    }
}

#[derive(Default)]
pub(super) struct Flow {
    global: String,
    current: Scene,
    parents: Vec<(usize, Scene)>,
}

impl Flow {
    pub fn statement(
        &mut self,
        indent: usize,
        tokens: &[Token<'_>],
        scope: Scope,
        routes: &mut Routes,
        count: usize,
        remaining: &mut usize,
    ) -> ParseResult {
        while self.parents.last().is_some_and(|(at, _)| indent <= *at) {
            self.current = self.parents.pop().unwrap().1;
        }
        let head = tokens[0].code;
        let script = matches!(scope, Scope::Script | Scope::Menu);
        let block = tokens.last().unwrap().code == ":";
        if script && block {
            if head == "label" {
                let name = label(&tokens[1..], &self.global).unwrap_or_default();
                if tokens[1].code != "." {
                    self.global = name.split('.').next().unwrap_or_default().to_owned();
                }
                self.parents.push((indent, Scene::default()));
                self.current = Scene {
                    name,
                    ..Scene::default()
                };
            } else if matches!(head, "menu" | "if" | "elif" | "else" | "while")
                || (scope == Scope::Menu && tokens[0].literal().is_some())
            {
                // Both the sibling branch and the code after the merge resume
                // from the common parent, never the last arm visited in the file.
                self.current.branch = 0;
                self.parents.push((indent, self.current.clone()));
            }
        }
        for index in routes.scenes.len()..count {
            *remaining = remaining
                .checked_sub(self.current.name.len())
                .ok_or("提取的文本与上下文超过 256 MiB 上限。")?;
            if self.current.branch == 0 {
                self.current.branch = index + 1;
            }
            routes.scenes.push(self.current.clone());
            self.current.previous = Some(index);
        }
        if script && matches!(head, "jump" | "call") {
            if let Some(target) = label(&tokens[1..], &self.global) {
                // Shared destinations have no single reliable predecessor.
                if !routes.incoming.contains_key(&target) {
                    *remaining = remaining
                        .checked_sub(target.len() + 64)
                        .ok_or("提取的文本与上下文超过 256 MiB 上限。")?;
                }
                routes
                    .incoming
                    .entry(target)
                    .and_modify(|p| *p = None)
                    .or_insert(self.current.previous);
            }
        }
        if script && matches!(head, "jump" | "return") {
            self.current.previous = None;
            self.current.branch = 0;
        }
        Ok(())
    }
}

fn label(tokens: &[Token<'_>], global: &str) -> Option<String> {
    let head = *tokens.first()?;
    if matches!(head.code, "expression" | "screen") || head.code.len() > 128 {
        return None;
    }
    let (base, rest) = if head.code == "." && !global.is_empty() {
        (global, tokens)
    } else if head.word() {
        (head.code, &tokens[1..])
    } else {
        return None;
    };
    if rest.first().is_some_and(|t| t.code == ".") {
        let local = rest.get(1)?;
        return (local.word() && local.code.len() <= 128).then(|| format!("{base}.{}", local.code));
    }
    Some(base.to_owned())
}
