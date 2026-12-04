use std::ops::Range;

use crate::{Diagnostic, SourceMap};

const MAX_DIAGNOSTICS: usize = 100;

fn diagnostic(
    map: &SourceMap<'_>,
    range: Range<usize>,
    rule: &str,
    message: String,
) -> Result<Diagnostic, &'static str> {
    Ok(Diagnostic {
        rule: rule.into(),
        severity: "error".into(),
        message,
        start: map
            .utf16_offset(range.start)
            .ok_or("invalid source range")?,
        end: map.utf16_offset(range.end).ok_or("invalid source range")?,
        line: map.line_number(range.start).ok_or("invalid source range")?,
        fix: None,
    })
}

/// Checks the structure of an already identified formula in the original source.
///
/// The supplied UTF-8 byte range covers only the formula content. Rendering and
/// support for particular LaTeX commands are handled by the caller's renderer.
///
/// # Errors
///
/// The range must lie on UTF-8 character boundaries within the source.
pub fn diagnose_math(source: &str, range: Range<usize>) -> Result<Vec<Diagnostic>, &'static str> {
    let fragment = source.get(range.clone()).ok_or("invalid source range")?;
    let map = SourceMap::new(source);
    let mut braces = Vec::new();
    let mut environments: Vec<(&str, Range<usize>)> = Vec::new();
    let mut results = Vec::new();
    let mut characters = fragment.char_indices().peekable();

    while let Some((index, character)) = characters.next() {
        if results.len() >= MAX_DIAGNOSTICS {
            break;
        }
        match character {
            '%' => {
                while characters
                    .peek()
                    .is_some_and(|(_, next)| *next != '\n' && *next != '\r')
                {
                    characters.next();
                }
            }
            '{' => braces.push(index),
            '}' => {
                if braces.pop().is_none() {
                    results.push(diagnostic(
                        &map,
                        range.start + index..range.start + index + 1,
                        "math.brace.unmatched_close",
                        "公式中存在未匹配的右花括号。".into(),
                    )?);
                }
            }
            '\\' => {
                let Some(&(command_start, next)) = characters.peek() else {
                    results.push(diagnostic(
                        &map,
                        range.start + index..range.start + index + 1,
                        "math.escape.incomplete",
                        "公式末尾存在未完成的反斜杠。".into(),
                    )?);
                    continue;
                };
                if !next.is_ascii_alphabetic() {
                    characters.next();
                    continue;
                }
                while characters
                    .peek()
                    .is_some_and(|(_, next)| next.is_ascii_alphabetic())
                {
                    characters.next();
                }
                let command_end = characters
                    .peek()
                    .map_or(fragment.len(), |(offset, _)| *offset);
                let command = &fragment[command_start..command_end];
                if command != "begin" && command != "end" {
                    continue;
                }

                let mut tail = characters.clone();
                while tail.peek().is_some_and(|(_, next)| next.is_whitespace()) {
                    tail.next();
                }
                let Some((open, '{')) = tail.next() else {
                    results.push(diagnostic(
                        &map,
                        range.start + index..range.start + command_end,
                        "math.environment.missing_name",
                        format!("\\{command} 后缺少环境名称。"),
                    )?);
                    continue;
                };
                let name_start = open + 1;
                let mut close = None;
                for (offset, next) in tail.by_ref() {
                    if next == '}' {
                        close = Some(offset);
                        break;
                    }
                    if next == '{' || next == '\n' || next == '\r' {
                        break;
                    }
                }
                let Some(close) = close else {
                    results.push(diagnostic(
                        &map,
                        range.start + index..range.start + open + 1,
                        "math.environment.missing_name",
                        format!("\\{command} 的环境名称缺少右花括号。"),
                    )?);
                    continue;
                };
                let name = &fragment[name_start..close];
                characters = tail;
                let command_range = range.start + index..range.start + close + 1;
                if name.trim().is_empty() {
                    results.push(diagnostic(
                        &map,
                        command_range,
                        "math.environment.missing_name",
                        format!("\\{command} 的环境名称不能为空。"),
                    )?);
                } else if command == "begin" {
                    environments.push((name, command_range));
                } else if environments
                    .last()
                    .is_some_and(|(open_name, _)| *open_name == name)
                {
                    environments.pop();
                } else {
                    results.push(diagnostic(
                        &map,
                        command_range,
                        "math.environment.unmatched_end",
                        format!("公式环境 {name} 的结束标记没有对应的开始标记。"),
                    )?);
                }
            }
            _ => {}
        }
    }

    for open in braces.into_iter().rev() {
        if results.len() >= MAX_DIAGNOSTICS {
            break;
        }
        results.push(diagnostic(
            &map,
            range.start + open..range.start + open + 1,
            "math.brace.unmatched_open",
            "公式中存在未匹配的左花括号。".into(),
        )?);
    }
    for (name, open) in environments.into_iter().rev() {
        if results.len() >= MAX_DIAGNOSTICS {
            break;
        }
        results.push(diagnostic(
            &map,
            open,
            "math.environment.unmatched_begin",
            format!("公式环境 {name} 缺少结束标记。"),
        )?);
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::diagnose_math;

    #[test]
    fn accepts_nested_environments_escaped_braces_and_comments() {
        let formula = "\\begin{aligned} x &= \\frac{1}{2} \\\\ \\{y\\} % }\n\\end{aligned}";
        assert!(diagnose_math(formula, 0..formula.len()).unwrap().is_empty());
    }

    #[test]
    fn reports_positions_in_original_utf16_and_checks_environments() {
        let prefix = "中😀\r\n";
        let formula = "\\begin{a}x}\\end{b}";
        let source = format!("{prefix}{formula}");
        let results = diagnose_math(&source, prefix.len()..source.len()).unwrap();
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].rule, "math.brace.unmatched_close");
        assert_eq!(results[0].line, 2);
        assert_eq!(
            results[0].start,
            prefix.encode_utf16().count() + "\\begin{a}x".len()
        );
        assert_eq!(results[1].rule, "math.environment.unmatched_end");
        assert_eq!(results[2].rule, "math.environment.unmatched_begin");
        assert!(diagnose_math(&source, 1..2).is_err());
    }

    #[test]
    fn detects_unclosed_braces_and_incomplete_escapes() {
        assert_eq!(
            diagnose_math("a{b", 0..3).unwrap()[0].rule,
            "math.brace.unmatched_open"
        );
        assert_eq!(
            diagnose_math("a\\", 0..2).unwrap()[0].rule,
            "math.escape.incomplete"
        );
    }
}
