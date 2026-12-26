//! Safe, deterministic transfer functions for displayed strings. Only known
//! built-ins with the required arity are represented. No Python evaluation.
#[derive(Clone, Copy)]
pub(super) enum Transform {
    Upper,
    Lower,
    Title,
    Paragraph,
}

impl Transform {
    pub(super) fn method(name: &str) -> Option<Self> {
        match name {
            "upper" => Some(Self::Upper),
            "lower" => Some(Self::Lower),
            "title" => Some(Self::Title),
            _ => None,
        }
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Upper => ".upper()",
            Self::Lower => ".lower()",
            Self::Title => ".title()",
            Self::Paragraph => "_p()",
        }
    }
    pub(super) fn apply(self, s: &str) -> Option<String> {
        let value = match self {
            Self::Upper => s.to_uppercase(),
            Self::Lower => s.to_lowercase(),
            // Python titlecase need not be uppercase for non-ASCII letters.
            // Keep scripts without case as-is and defer ambiguous titlecases.
            Self::Title => {
                let mut previous_cased = false;
                let mut text = String::with_capacity(s.len());
                for c in s.chars() {
                    if !c.is_ascii()
                        && (c.is_uppercase()
                            || c.is_lowercase()
                            || c.is_alphabetic() && c.to_lowercase().ne(c.to_uppercase()))
                    {
                        return None;
                    }
                    text.push(if previous_cased {
                        c.to_ascii_lowercase()
                    } else {
                        c.to_ascii_uppercase()
                    });
                    previous_cased = c.is_ascii_alphabetic();
                }
                text
            }
            Self::Paragraph => paragraph(s),
        };
        // A case operation that changes a Ren'Py interpolation or tag can
        // change the referenced variable. Never use that as a repair key.
        if value.len() > super::MAX_TEXT
            || (s.contains(['[', '{', '%']) && crate::validate(s, &value).is_err())
        {
            return None;
        }
        Some(value)
    }
}

// _p strips individual lines, joins soft breaks and preserves paragraph breaks.
fn paragraph(s: &str) -> String {
    let mut lines = s.split('\n').map(str::trim).collect::<Vec<_>>();
    if lines.first() == Some(&"") {
        lines.remove(0);
    }
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let mut output = String::with_capacity(s.len());
    let mut space = false;
    for line in lines {
        if line.is_empty() {
            output.push_str("\n\n");
            space = false;
        } else {
            if space {
                output.push(' ');
            }
            output.push_str(line);
            space = !line
                .strip_suffix('}')
                .and_then(|v| v.rsplit_once('{'))
                .is_some_and(|(_, tag)| tag.starts_with('p') && !tag.contains('}'));
        }
    }
    output
}
