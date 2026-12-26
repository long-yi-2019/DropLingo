/// Compare the controls the engine will interpret, after Ren'Py string decoding.
pub fn validate(source: &str, target: &str) -> Result<(), String> {
    if !validate_partial(source, target)? {
        return Err("译文改变了阿拉伯数字，请保留原数值".into());
    }
    Ok(())
}

/// Only a number mismatch can be submitted for one targeted retry. Invalid
/// controls are fatal even if the same row also contains incorrect numbers.
pub fn validate_partial(source: &str, target: &str) -> Result<bool, String> {
    if target.trim().is_empty()
        || target
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err("译文为空或含非法控制字符".into());
    }
    if controls(source)?.ne(controls(target)?) {
        return Err("译文改变了变量、标签、格式符或换行".into());
    }
    Ok(numbers(source) == numbers(target))
}

// Chinese can put the price before the quantity. Preserve repeated values
// without assuming the same word order.
fn numbers(s: &str) -> Vec<&str> {
    let mut values: Vec<_> = s
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .collect();
    values.sort_unstable();
    values
}

fn controls(s: &str) -> Result<impl Iterator<Item = &str>, String> {
    Ok(control_ranges(s)?.into_iter().map(|range| &s[range]))
}

/// Byte ranges interpreted by Ren'Py. Glossary matching should not translate
/// a variable or tag name merely because it is also an ordinary word.
pub fn control_ranges(s: &str) -> Result<Vec<std::ops::Range<usize>>, String> {
    let mut result = Vec::new();
    let mut chars = s.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        match c {
            '[' | '{' | '%' if chars.next_if(|&(_, next)| next == c).is_some() => {}
            '[' => {
                // An index may itself contain another index or a quoted key.
                let (mut depth, mut quote) = (1, None);
                while let Some((_, ch)) = chars.next() {
                    if let Some(q) = quote {
                        if ch == '\\' {
                            chars.next();
                        } else if ch == q {
                            quote = None;
                        }
                    } else {
                        match ch {
                            '\'' | '"' => quote = Some(ch),
                            '[' => depth += 1,
                            ']' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                if depth != 0 {
                    return Err("变量缺少右方括号".into());
                }
            }
            '{' => {
                if !chars.any(|(_, ch)| ch == '}') {
                    return Err("文本标签缺少右花括号".into());
                }
            }
            '%' => {
                if chars.next_if(|&(_, ch)| ch == '(').is_some() && !chars.any(|(_, ch)| ch == ')')
                {
                    return Err("百分号占位符不完整".into());
                }
                while chars
                    .next_if(|&(_, ch)| "0123456789.+-#*".contains(ch))
                    .is_some()
                {}
                chars.next_if(|&(_, ch)| "diouxXeEfFgGcrsa".contains(ch));
            }
            '\\' | '\n' | '\t' => {}
            _ => continue,
        }
        let end = chars.peek().map_or(s.len(), |(i, _)| *i);
        result.push(start..end);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_nested_indices_and_renpy_literal_escapes() {
        validate(
            "{color=#ff0}[bag[0].name!q]{/color} [[ {{ %%\nEnd",
            "{color=#ff0}[bag[0].name!q]{/color} [[ {{ %%\n结束",
        )
        .unwrap();
        validate("Hey, [d[\"thing]\"]!t].", "喂，[d[\"thing]\"]!t]。").unwrap();
        validate("Save{#file}", "存档{#file}").unwrap();
        validate("He said \"hi\".", "他说“你好”。").unwrap();
    }

    #[test]
    fn refuses_lost_added_and_reordered_controls() {
        for (src, dst) in [
            ("Hello, [name!q]", "你好，[name]"),
            ("{b}Go{/b}", "{i}走{/i}"),
            ("{b}Go{/b}", "{/b}走{b}"),
            ("Press {w=1}", "按下{w=2}"),
            ("Save{#file}", "存档"),
            ("Hello", "你好 [expression]"),
            ("Menu", "按钮{a=jump:danger}"),
            ("[[name]", "[name]"),
            ("{{b}", "{b}"),
            ("A\nB", "甲乙"),
            ("x", "坏的["),
            ("x", "坏的{"),
            ("x", "坏的\u{0}"),
            ("x", " \t "),
            ("[n] [n]", "[n]"),
            (r"Path C:\Games", "路径 C:Games"),
            ("100%%", "100%"),
            ("%(player)s", "%(hero)s"),
            ("You have %d", "你有%s"),
        ] {
            assert!(validate(src, dst).is_err(), "accepted {src:?} -> {dst:?}");
        }
    }
}
