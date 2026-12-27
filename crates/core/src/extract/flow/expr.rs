use super::*;

fn path_name(t: &[Token<'_>]) -> Option<String> {
    if t.is_empty() || t.len() > 15 || t.len().is_multiple_of(2) {
        return None;
    }
    if t.iter().enumerate().all(|(i, v)| {
        if i % 2 == 0 {
            identifier(v.code)
        } else {
            v.code == "."
        }
    }) {
        Some(t.iter().map(|v| v.code).collect())
    } else {
        None
    }
}

impl Unit {
    fn formatted(
        &self,
        p: &mut Program,
        s: String,
        token: Token<'_>,
        result: Option<String>,
    ) -> Id {
        if let Some(v) = result.filter(|s| s.len() <= MAX_TEXT) {
            p.node(Value::Text(v, self.loc(token)))
        } else {
            p.node(Value::Pattern(s, self.loc(token)))
        }
    }
    fn loc(&self, t: Token<'_>) -> Loc {
        Loc {
            file: self.file.clone(),
            line: t.line,
        }
    }
    pub(super) fn args(
        &self,
        p: &mut Program,
        t: &[Token<'_>],
        depth: usize,
    ) -> Vec<(Option<String>, Id)> {
        split(t, ",")
            .into_iter()
            .map(|a| {
                let named = identifier(code(a, 0)) && code(a, 1) == "=" && code(a, 2) != "=";
                let key = named.then(|| a[0].code.to_owned());
                let value = self.expr(p, if named { &a[2..] } else { a }, depth + 1);
                (key, value)
            })
            .collect()
    }

    /// Only a complete expression may become a source. In particular, never
    /// infer the arguments of an opaque function to be its return value.
    pub(super) fn expr(&self, p: &mut Program, t: &[Token<'_>], depth: usize) -> Id {
        if t.is_empty() {
            return UNKNOWN;
        }
        if depth >= MAX_DEPTH || t.len() > MAX_STATEMENT {
            p.truncated = true;
            return UNKNOWN;
        }
        let next = depth + 1;
        let head = t[0];
        let first = head.code;
        if t.len() == 1 {
            if let Some(s) = string(head) {
                return p.node(Value::Text(s, self.loc(head)));
            }
            if matches!(first, "True" | "False") {
                return p.boolean(first == "True");
            }
            if first.bytes().all(|b| b.is_ascii_digit()) {
                return p.node(Value::Typed(types::Op::Int));
            }
            if first == "None" {
                return p.node(Value::Typed(types::Op::None));
            }
            if !identifier(first) {
                return UNKNOWN;
            }
            return self.lookup(p, first);
        }
        if let Some(op) = self.numeric_expr(p, t, next) {
            return p.node(Value::Typed(op));
        }
        if matches!(first, "f" | "F") && t.len() == 2 {
            return string(t[1]).map_or(UNKNOWN, |s| {
                let value = render(&s, |var| self.local(var).and_then(|id| constant(p, id)));
                self.formatted(p, s, head, value)
            });
        }
        if matches!(first, "(" | "[" | "{") && close(t, 0) == Some(t.len()) {
            let inside = &t[1..t.len() - 1];
            if first == "{" {
                let mut fields = Vec::new();
                let entries = split(inside, ",");
                let expected = entries.len();
                for a in entries {
                    if code(a, 1) != ":" {
                        continue;
                    }
                    if let Some(k) = string(a[0]) {
                        let key = p.node(Value::Text(k.clone(), self.loc(a[0])));
                        fields.push((k, self.expr(p, &a[2..], next), key));
                    }
                }
                let open = fields.len() != expected;
                let id = p.node(Value::Fields(fields));
                if open {
                    p.audit.open_fields.insert(id);
                }
                return id;
            }
            let parts = split(inside, ",");
            if first == "("
                && parts.len() == 1
                && code(inside, inside.len().saturating_sub(1)) != ","
            {
                return self.expr(p, inside, next);
            }
            let ids = parts.iter().map(|part| self.expr(p, part, next)).collect();
            return p.node(Value::Items(ids));
        }
        // Python conditional expressions. The test itself is not display text.
        let mut i = 0;
        let mut cond = None;
        while i < t.len() {
            match t[i].code {
                "(" | "[" | "{" => {
                    i = close(t, i).unwrap_or(t.len());
                    continue;
                }
                "if" if cond.is_none() => cond = Some(i),
                "else" if cond.is_some() => {
                    let a = self.expr(p, &t[..cond.unwrap()], next);
                    let b = self.expr(p, &t[i + 1..], next);
                    let test = self.predicate(p, &t[cond.unwrap() + 1..i]);
                    return p.choice(vec![a, b], Arc::from([test]));
                }
                _ => (),
            }
            i += 1;
        }
        let parts = split(t, "+");
        if parts.len() > 1 {
            let elements = parts.iter().map(|part| self.expr(p, part, next)).collect();
            return p.node(Value::Concat(elements));
        }
        if let [base @ .., dot, method, open, close] = t {
            if dot.code == "." && open.code == "(" && close.code == ")" && !base.is_empty() {
                if let Some(op) = Transform::method(method.code) {
                    let id = self.expr(p, base, next);
                    return p.node(Value::Transform(op, id));
                }
            }
        }
        if let Some(s) = string(head) {
            if code(t, 1) == "%" || (code(t, 1) == "." && code(t, 2) == "format") {
                let result = if t[1].code == "%" {
                    let id = self.expr(p, &t[2..], next);
                    s.split_once("%s").and_then(|(left, right)| {
                        if left.contains('%') || right.contains('%') {
                            return None;
                        }
                        Some(format!("{left}{}{right}", constant(p, id)?))
                    })
                } else if code(t, 3) == "(" && close(t, 3) == Some(t.len()) {
                    let args = self.args(p, &t[4..t.len() - 1], next);
                    let mut pos = 0;
                    render(&s, |slot| {
                        let id = if slot.is_empty() {
                            let a = args.get(pos)?;
                            pos += 1;
                            if a.0.is_some() {
                                return None;
                            }
                            a.1
                        } else {
                            args.iter().find(|(key, _)| key.as_deref() == Some(slot))?.1
                        };
                        constant(p, id)
                    })
                } else {
                    None
                };
                return self.formatted(p, s, head, result);
            }
        }
        // Translation of a literal precedes .format() in many price widgets.
        if first == "_"
            && code(t, 1) == "("
            && code(t, 3) == ")"
            && code(t, 4) == "."
            && code(t, 5) == "format"
            && code(t, 6) == "("
            && close(t, 6) == Some(t.len())
        {
            if let Some(s) = string(t[2]) {
                let args = self.args(p, &t[7..t.len() - 1], next);
                return p.node(Value::Typed(types::Op::Format(
                    s,
                    args.into_iter().map(|(_, v)| v).collect(),
                )));
            }
        }
        if first == "globals"
            && code(t, 1) == "("
            && code(t, 2) == ")"
            && code(t, 3) == "."
            && code(t, 4) == "get"
            && code(t, 5) == "("
            && close(t, 5) == Some(t.len())
            && self.local("globals").is_none()
        {
            let parts = split(&t[6..t.len() - 1], ",");
            if parts.len() == 2 && parts[1].len() == 1 && parts[1][0].code == "0" {
                return p.node(Value::Typed(types::Op::DynamicCount));
            }
        }
        if code(t, t.len() - 1) == ")" {
            if let Some(start) = t.iter().position(|x| x.code == "(") {
                if close(t, start) != Some(t.len()) {
                    return UNKNOWN;
                }
                let Some(name) = path_name(&t[..start]) else {
                    return UNKNOWN;
                };
                let args = self.args(p, &t[start + 1..t.len() - 1], next);
                let arg = |idx: usize| args.get(idx).map_or(UNKNOWN, |x| x.1);
                if self.local(&name).is_some()
                    && matches!(
                        name.as_str(),
                        "int"
                            | "bool"
                            | "str"
                            | "len"
                            | "float"
                            | "max"
                            | "min"
                            | "range"
                            | "dict"
                            | "Character"
                    )
                {
                    return UNKNOWN;
                }
                match name.as_str() {
                    "_p" if args.len() == 1 && self.local("_p").is_none() => {
                        return p.node(Value::Transform(Transform::Paragraph, arg(0)));
                    }
                    "GetTooltip" if args.is_empty() && self.local("GetTooltip").is_none() => {
                        if let Some(name) = self.screen_name() {
                            return p.node(Value::Tooltip(name.into()));
                        }
                    }
                    "_" | "__" | "renpy.translate_string" => {
                        let wrapped = p.node(Value::Name(name.clone(), arg(0)));
                        if wrapped != UNKNOWN {
                            p.audit.wrapped.insert(wrapped);
                        }
                        return wrapped;
                    }
                    "renpy.input" => return p.node(Value::Typed(types::Op::Input)),
                    "renpy.call_screen" if matches!(p.direct(arg(0)),Some(Value::Text(n,_)) if n=="input") => {
                        return p.node(Value::Typed(types::Op::Input))
                    }
                    "dict" if args.iter().any(|(k, _)| k.is_none()) => return UNKNOWN,
                    "dict" => {
                        return p.node(Value::Fields(
                            args.into_iter()
                                .filter_map(|(k, id)| Some((k?, id, UNKNOWN)))
                                .collect(),
                        ))
                    }
                    "renpy.call_screen" | "renpy.notify" | "renpy.show_screen" => return UNKNOWN,
                    _ => (),
                }
                if let Some((obj, method)) = name.rsplit_once('.') {
                    if method == "strip" && args.is_empty() && identifier(obj) {
                        let id = self.lookup(p, obj);
                        return p.node(Value::Typed(types::Op::Strip(id)));
                    }
                    if method == "get" && identifier(obj) {
                        if !matches!(code(t, start + 2), "," | ")") {
                            return UNKNOWN;
                        }
                        let Some(key) = t.get(start + 1).copied().and_then(string) else {
                            let obj = self.lookup(p, obj);
                            return p.node(Value::Typed(types::Op::MapGet(obj, arg(1))));
                        };
                        let base = self.lookup(p, obj);
                        if let Some(Value::Fields(fields)) = p.direct(base) {
                            if !fields.iter().any(|(k, _, _)| k == &key) {
                                return p.node(Value::Typed(types::Op::DefaultValue(base, arg(1))));
                            }
                            return p.node(Value::Read(base, Key::Field(key)));
                        }
                        let value = p.node(Value::Read(base, Key::Field(key)));
                        return if args.len() > 1 {
                            p.join(vec![value, arg(1)])
                        } else {
                            value
                        };
                    }
                    if method == "values" && identifier(obj) {
                        let base = self.lookup(p, obj);
                        return p.node(Value::Read(base, Key::Values));
                    }
                }
                return p.call(name, args);
            }
        }
        // Field-sensitive indexing. A computed index can only select elements,
        // never dictionary keys or a sibling metadata field.
        if identifier(first) {
            let mut node = self.lookup(p, first);
            let mut pos = 1;
            while pos < t.len() {
                let mut selected = None;
                let key = match t[pos].code {
                    "[" => {
                        let Some(end) = close(t, pos) else {
                            return UNKNOWN;
                        };
                        let key = if end == pos + 3 {
                            let a = t[pos + 1];
                            if let Some(k) = string(a) {
                                Key::Field(k)
                            } else if let Ok(n) = a.code.parse() {
                                Key::At(n)
                            } else {
                                selected = self.local(a.code);
                                Key::Each
                            }
                        } else if end == pos + 4 && code(t, pos + 1) == "-" {
                            match code(t, pos + 2).parse() {
                                Ok(0) => Key::At(0),
                                Ok(i) => Key::FromEnd(i),
                                Err(_) => return UNKNOWN,
                            }
                        } else {
                            return UNKNOWN;
                        };
                        pos = end;
                        key
                    }
                    "." if identifier(code(t, pos + 1)) => {
                        pos += 2;
                        Key::Field(t[pos - 1].code.to_owned())
                    }
                    _ => return UNKNOWN,
                };
                node = p.node(Value::Read(node, key));
                if let Some(id) = selected {
                    if node != UNKNOWN {
                        p.audit.indices.insert(node, id);
                    }
                }
            }
            return node;
        }
        UNKNOWN
    }
}

fn constant(p: &Program, id: Id) -> Option<&str> {
    match p.direct(id)? {
        Value::Text(text, _) => Some(text),
        _ => None,
    }
}
// Format only simple replacement fields whose value is a known string.
// Conversions, expression evaluation and format specifiers stay opaque.
fn render<'a>(mut s: &str, mut lookup: impl FnMut(&str) -> Option<&'a str>) -> Option<String> {
    let mut result = String::new();
    while let Some((literal, tail)) = s.split_once('{') {
        if literal.contains('}') {
            return None;
        }
        let (key, rest) = tail.split_once('}')?;
        if !key.is_empty() && !identifier(key) {
            return None;
        }
        result.push_str(literal);
        result.push_str(lookup(key)?);
        if result.len() > MAX_TEXT {
            return None;
        }
        s = rest;
    }
    if s.contains('}') {
        return None;
    }
    result.push_str(s);
    Some(result)
}
