//! Markdown 解析和预览中的公式、文本树识别。
//!
//! 偏移始终以原始文档的 UTF-8 字节计算，范围采用左闭右开。

use std::{collections::BTreeSet, ops::Range};

use linkify::{LinkFinder, LinkKind};
use pulldown_cmark::{CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, html};
use serde::Serialize;

/// 待由浏览器中的 KaTeX 渲染的公式及其原文位置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MathFragment {
    /// 包括分隔符的原文起始字节。
    pub start: usize,
    /// 包括分隔符的原文结束字节。
    pub end: usize,
    /// 公式正文起始字节。
    pub content_start: usize,
    /// 公式正文结束字节。
    pub content_end: usize,
    /// 供排版使用的公式正文，已去除 Markdown 引用容器前缀。
    pub text: String,
    /// 是否以独立公式展示。
    pub display_mode: bool,
}

/// 可以准确映射到原文的 JSON 代码块正文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CodeFragment {
    /// 正文起始字节。
    pub start: usize,
    /// 正文结束字节。
    pub end: usize,
}

/// 供浏览器渲染和检查共用的 Markdown 分析结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MarkdownRender {
    /// Markdown 转换后的 HTML，必须在插入文档前净化。
    pub html: String,
    /// 位于原文中的公式。
    pub math: Vec<MathFragment>,
    /// 可以准确定位的 JSON 代码块。
    pub json_blocks: Vec<CodeFragment>,
    /// 无法准确定位正文的 JSON 代码块数量。
    pub unlocated_json: usize,
    /// HTML 注释占位符的唯一前缀，此前缀不会出现在原始文档中。
    pub marker_prefix: String,
}

struct Edit {
    range: Range<usize>,
    replacement: String,
}

struct CodeState {
    body: Option<Range<usize>>,
    rendered: String,
    empty_at: usize,
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

/// 解析 Markdown，并返回待净化的 HTML、公式和 JSON 代码块位置。
#[must_use]
pub fn render_markdown(source: &str) -> MarkdownRender {
    let mut eligible = vec![false; source.len()];
    let mut blocked: Vec<Range<usize>> = Vec::new();
    let mut hard_blocked: Vec<Range<usize>> = Vec::new();
    let mut tree_blocked: Vec<Range<usize>> = Vec::new();
    let mut math = Vec::new();
    let mut json_blocks = Vec::new();
    let mut unlocated_json = 0;
    let mut code_state: Option<CodeState> = None;
    let mut in_code = false;
    let mut in_image = false;
    let mut in_autolink = false;

    for (event, range) in Parser::new_ext(source, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Link {
                link_type: LinkType::Autolink | LinkType::Email,
                ..
            }) => {
                in_autolink = true;
                blocked.push(range.clone());
                hard_blocked.push(range);
            }
            Event::End(TagEnd::Link) if in_autolink => in_autolink = false,
            Event::Start(Tag::Image { .. }) => {
                in_image = true;
                blocked.push(range.clone());
                hard_blocked.push(range);
            }
            Event::End(TagEnd::Image) => in_image = false,
            Event::Start(Tag::CodeBlock(kind)) => {
                in_code = true;
                blocked.push(range.clone());
                if matches!(kind, CodeBlockKind::Fenced(_)) {
                    tree_blocked.push(range.clone());
                    hard_blocked.push(range.clone());
                }
                if matches!(&kind, CodeBlockKind::Fenced(lang) if lang.split_whitespace().next().is_some_and(|word| word.eq_ignore_ascii_case("json")))
                {
                    let empty_at = source[range.clone()]
                        .find('\n')
                        .map_or(range.start, |pos| range.start + pos + 1);
                    code_state = Some(CodeState {
                        body: None,
                        rendered: String::new(),
                        empty_at,
                    });
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code = false;
                if let Some(state) = code_state.take() {
                    let body = state.body.unwrap_or(state.empty_at..state.empty_at);
                    let original = &source[body.clone()];
                    if original.replace("\r\n", "\n").replace('\r', "\n") == state.rendered {
                        json_blocks.push(CodeFragment {
                            start: body.start,
                            end: body.end,
                        });
                    } else {
                        unlocated_json += 1;
                    }
                }
            }
            Event::Text(value) if in_code => {
                if let Some(state) = &mut code_state {
                    state.rendered.push_str(&value);
                    if let Some(body) = &mut state.body {
                        body.end = range.end;
                    } else {
                        state.body = Some(range);
                    }
                }
            }
            Event::Text(_) if !in_code && !in_image && !in_autolink => {
                if range.start > 0 && source.as_bytes()[range.start - 1] == b'\\' {
                    eligible[range.start - 1] = true;
                }
                eligible[range].fill(true);
            }
            Event::Code(_) | Event::InlineHtml(_) => blocked.push(range),
            Event::Html(_) => {
                tree_blocked.push(range.clone());
                blocked.push(range.clone());
                hard_blocked.push(range);
            }
            _ => {}
        }
    }

    let mut blocked_delta = vec![0_i32; source.len() + 1];
    for range in &blocked {
        blocked_delta[range.start] += 1;
        blocked_delta[range.end] -= 1;
    }
    let mut blocked_prefix = vec![0_usize; source.len() + 1];
    let mut depth = 0_i32;
    for index in 0..source.len() {
        depth += blocked_delta[index];
        blocked_prefix[index + 1] = blocked_prefix[index] + usize::from(depth > 0);
    }
    let mut hard_delta = vec![0_i32; source.len() + 1];
    for range in &hard_blocked {
        hard_delta[range.start] += 1;
        hard_delta[range.end] -= 1;
    }
    let mut hard_prefix = vec![0_usize; source.len() + 1];
    depth = 0;
    for index in 0..source.len() {
        depth += hard_delta[index];
        hard_prefix[index + 1] = hard_prefix[index] + usize::from(depth > 0);
    }
    let mut tree_protected = vec![false; source.len() + 1];
    for range in tree_blocked {
        tree_protected[range].fill(true);
    }
    let mut edits = tree_edits(source, &tree_protected);
    let mut tree_mask = vec![false; source.len() + 1];
    for edit in &edits {
        eligible[edit.range.clone()].fill(false);
        tree_mask[edit.range.clone()].fill(true);
    }
    let mut math_index = MathIndex::new(source);
    math_index.dollars.retain(|&position| {
        eligible[position] && blocked_prefix[position + 1] == blocked_prefix[position]
    });
    math_index.double_dollars.retain(|&position| {
        eligible[position] && blocked_prefix[position + 1] == blocked_prefix[position]
    });
    let mut autolink_ends = vec![0_usize; source.len()];
    if source.contains('$') {
        let mut finder = LinkFinder::new();
        finder.url_must_have_scheme(false);
        for link in finder.links(source) {
            let text = link.as_str();
            let supported = match link.kind() {
                LinkKind::Email => true,
                LinkKind::Url => {
                    text.get(..7)
                        .is_some_and(|head| head.eq_ignore_ascii_case("http://"))
                        || text
                            .get(..8)
                            .is_some_and(|head| head.eq_ignore_ascii_case("https://"))
                        || text
                            .get(..4)
                            .is_some_and(|head| head.eq_ignore_ascii_case("www."))
                }
                _ => false,
            };
            if supported && text.contains('$') && eligible[link.start()] {
                autolink_ends[link.start()] = link.end();
            }
        }
    }
    let mut index = 0;
    while index < source.len() {
        if autolink_ends[index] > index {
            index = autolink_ends[index];
            continue;
        }
        let ch = source[index..]
            .chars()
            .next()
            .expect("index is a character boundary");
        if ch == '$' && eligible[index] && !math_index.escaped[index] {
            let double = source.as_bytes().get(index + 1) == Some(&b'$');
            let width = if double { 2 } else { 1 };
            let single_block = !double && {
                let rest = source[index + 1..].trim_start_matches([' ', '\t']);
                rest.starts_with(['\r', '\n']) && is_standalone_dollar(source, index)
            };
            let display_mode = double || single_block;
            let candidates = if double {
                &math_index.double_dollars
            } else {
                &math_index.dollars
            };
            if let Some(end) = next_at_or_after(candidates, index + width)
                && end > index + width
                && end - index < 16_384
                && hard_prefix[end + width] == hard_prefix[index]
                && (!single_block || is_standalone_dollar(source, end))
                && (display_mode
                    || !next_at_or_after(&math_index.newlines, index)
                        .is_some_and(|newline| newline < end))
            {
                math.push(MathFragment {
                    start: index,
                    end: end + width,
                    content_start: index + width,
                    content_end: end,
                    text: strip_math_quote_prefixes(source, index, &source[index + width..end]),
                    display_mode,
                });
                index = end + width;
                continue;
            }
            if double {
                index += width;
                continue;
            }
        }
        if ch != '\\'
            || !eligible[index]
            || math_index.escaped[index]
            || blocked_prefix[index + 1] != blocked_prefix[index]
        {
            index += ch.len_utf8();
            continue;
        }
        if let Some(fragment) = extra_math(source, index, &hard_prefix, &math_index) {
            index = fragment.end;
            math.push(fragment);
        } else {
            index += 1;
        }
    }
    math.sort_by_key(|fragment| fragment.start);
    math.retain(|fragment| {
        !tree_mask[fragment.start..fragment.end]
            .iter()
            .any(|marked| *marked)
    });

    let marker_stem = "mce-math-";
    let mut occupied_markers = BTreeSet::new();
    for (index, _) in source.match_indices(marker_stem) {
        let tail = &source[index + marker_stem.len()..];
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0
            && tail.as_bytes().get(digits) == Some(&b'-')
            && let Ok(number) = tail[..digits].parse::<usize>()
        {
            occupied_markers.insert(number);
        }
    }
    let mut marker_number = 0;
    while occupied_markers.contains(&marker_number) {
        marker_number += 1;
    }
    let marker_prefix = format!("{marker_stem}{marker_number}-");
    for (number, fragment) in math.iter().enumerate() {
        let marker = format!("<!--{marker_prefix}{number}-->");
        let replacement = format!("<span>{marker}</span>");
        edits.push(Edit {
            range: fragment.start..fragment.end,
            replacement,
        });
    }
    edits.sort_by_key(|edit| (edit.range.start, edit.range.end));
    let mut prepared = String::with_capacity(source.len());
    let mut cursor = 0;
    for edit in edits {
        if edit.range.start < cursor {
            continue;
        }
        prepared.push_str(&source[cursor..edit.range.start]);
        prepared.push_str(&edit.replacement);
        cursor = edit.range.end;
    }
    prepared.push_str(&source[cursor..]);
    let mut result = String::new();
    html::push_html(
        &mut result,
        linkify_events(Parser::new_ext(&prepared, options())).into_iter(),
    );
    MarkdownRender {
        html: result,
        math,
        json_blocks,
        unlocated_json,
        marker_prefix,
    }
}

fn linkify_events<'a>(events: impl Iterator<Item = Event<'a>>) -> Vec<Event<'a>> {
    let mut finder = LinkFinder::new();
    finder.url_must_have_scheme(false);
    let mut output = Vec::new();
    let mut link_depth = 0_usize;
    let mut image_depth = 0_usize;
    let mut in_code = false;
    let mut in_html_link = false;
    let mut events = events.peekable();
    while let Some(event) = events.next() {
        match &event {
            Event::Start(Tag::Link { .. }) => link_depth += 1,
            Event::End(TagEnd::Link) => link_depth = link_depth.saturating_sub(1),
            Event::Start(Tag::Image { .. }) => image_depth += 1,
            Event::End(TagEnd::Image) => image_depth = image_depth.saturating_sub(1),
            Event::Start(Tag::CodeBlock(_)) => in_code = true,
            Event::End(TagEnd::CodeBlock) => in_code = false,
            Event::InlineHtml(value) => {
                let tag = value.trim_start().to_ascii_lowercase();
                if tag.starts_with("<a ") || tag.starts_with("<a>") {
                    in_html_link = true;
                } else if tag.starts_with("</a") {
                    in_html_link = false;
                }
            }
            _ => {}
        }
        if let Event::Text(value) = &event
            && link_depth == 0
            && image_depth == 0
            && !in_code
            && !in_html_link
        {
            let mut value = value.to_string();
            while matches!(events.peek(), Some(Event::Text(_))) {
                if let Some(Event::Text(next)) = events.next() {
                    value.push_str(&next);
                }
            }
            let mut cursor = 0;
            for link in finder.links(&value) {
                let text = link.as_str();
                let destination = match link.kind() {
                    LinkKind::Email => format!("mailto:{text}"),
                    LinkKind::Url
                        if text
                            .get(..7)
                            .is_some_and(|head| head.eq_ignore_ascii_case("http://"))
                            || text
                                .get(..8)
                                .is_some_and(|head| head.eq_ignore_ascii_case("https://")) =>
                    {
                        text.to_owned()
                    }
                    LinkKind::Url
                        if text
                            .get(..4)
                            .is_some_and(|head| head.eq_ignore_ascii_case("www.")) =>
                    {
                        format!("http://{text}")
                    }
                    _ => continue,
                };
                if cursor < link.start() {
                    output.push(Event::Text(CowStr::from(
                        value[cursor..link.start()].to_owned(),
                    )));
                }
                output.push(Event::Start(Tag::Link {
                    link_type: LinkType::Autolink,
                    dest_url: destination.into(),
                    title: CowStr::from(""),
                    id: CowStr::from(""),
                }));
                output.push(Event::Text(CowStr::from(text.to_owned())));
                output.push(Event::End(TagEnd::Link));
                cursor = link.end();
            }
            if cursor < value.len() {
                output.push(Event::Text(CowStr::from(value[cursor..].to_owned())));
            }
            continue;
        }
        output.push(event);
    }
    output
}

const ENVIRONMENTS: &[&str] = &[
    "equation",
    "equation*",
    "align",
    "align*",
    "aligned",
    "gather",
    "gather*",
    "gathered",
    "cases",
    "matrix",
    "pmatrix",
    "bmatrix",
];

struct MathIndex {
    escaped: Vec<bool>,
    dollars: Vec<usize>,
    double_dollars: Vec<usize>,
    parens: Vec<usize>,
    brackets: Vec<usize>,
    square_ends: Vec<usize>,
    newlines: Vec<usize>,
    groups: Vec<Option<usize>>,
    environments: Vec<Vec<usize>>,
}

impl MathIndex {
    fn new(source: &str) -> Self {
        let bytes = source.as_bytes();
        let mut escaped = vec![false; bytes.len() + 1];
        let mut backslashes = 0_usize;
        for (index, byte) in bytes.iter().enumerate() {
            escaped[index] = backslashes % 2 == 1;
            if *byte == b'\\' {
                backslashes += 1;
            } else {
                backslashes = 0;
            }
        }
        let mut dollars = Vec::new();
        let mut double_dollars = Vec::new();
        let mut parens = Vec::new();
        let mut brackets = Vec::new();
        let mut square_ends = Vec::new();
        let mut newlines = Vec::new();
        let mut groups = vec![None; bytes.len() + 1];
        let mut stack = Vec::new();
        for (index, &byte) in bytes.iter().enumerate() {
            match byte {
                b'$' if !escaped[index] => {
                    if bytes.get(index + 1) == Some(&b'$') {
                        double_dollars.push(index);
                    } else if index == 0 || bytes[index - 1] != b'$' {
                        dollars.push(index);
                    }
                }
                b'\\' if !escaped[index] => match bytes.get(index + 1) {
                    Some(b')') => parens.push(index),
                    Some(b']') => brackets.push(index),
                    _ => {}
                },
                b']' => square_ends.push(index),
                b'\n' | b'\r' => {
                    newlines.push(index);
                    stack.clear();
                }
                b'{' if !escaped[index] => stack.push(index),
                b'}' if !escaped[index] => {
                    if let Some(open) = stack.pop()
                        && index - open < 2048
                    {
                        groups[open] = Some(index + 1);
                    }
                }
                _ => {}
            }
        }
        let environments = ENVIRONMENTS
            .iter()
            .map(|name| {
                source
                    .match_indices(&format!("\\end{{{name}}}"))
                    .map(|(index, _)| index)
                    .filter(|&index| !escaped[index])
                    .collect()
            })
            .collect();
        Self {
            escaped,
            dollars,
            double_dollars,
            parens,
            brackets,
            square_ends,
            newlines,
            groups,
            environments,
        }
    }
}

fn next_at_or_after(values: &[usize], start: usize) -> Option<usize> {
    values
        .get(values.partition_point(|&value| value < start))
        .copied()
}

fn is_standalone_dollar(source: &str, position: usize) -> bool {
    let start = source[..position]
        .rfind(['\n', '\r'])
        .map_or(0, |at| at + 1);
    let end = source[position + 1..]
        .find(['\n', '\r'])
        .map_or(source.len(), |at| position + 1 + at);
    source[start..position]
        .bytes()
        .all(|byte| matches!(byte, b' ' | b'\t' | b'>'))
        && source[position + 1..end].trim().is_empty()
}

fn strip_math_quote_prefixes(source: &str, start: usize, text: &str) -> String {
    if !text.contains('\n') {
        return text.to_owned();
    }
    let line_start = source[..start].rfind(['\n', '\r']).map_or(0, |at| at + 1);
    let prefix = &source[line_start..start];
    if !prefix
        .bytes()
        .all(|byte| matches!(byte, b' ' | b'\t' | b'>'))
    {
        return text.to_owned();
    }
    let depth = prefix.bytes().filter(|byte| *byte == b'>').count();
    if depth == 0 {
        return text.to_owned();
    }
    let mut output = String::with_capacity(text.len());
    for (line_number, line) in text.split_inclusive('\n').enumerate() {
        if line_number == 0 {
            output.push_str(line);
            continue;
        }
        let mut rest = line;
        for _ in 0..depth {
            let candidate = rest.trim_start_matches([' ', '\t']);
            let Some(after_marker) = candidate.strip_prefix('>') else {
                rest = line;
                break;
            };
            rest = after_marker.strip_prefix(' ').unwrap_or(after_marker);
        }
        output.push_str(rest);
    }
    output
}

fn extra_math(
    source: &str,
    start: usize,
    hard_blocked: &[usize],
    index: &MathIndex,
) -> Option<MathFragment> {
    let rest = &source[start..];
    if rest.starts_with("\\(") || rest.starts_with("\\[") {
        let display_mode = rest.starts_with("\\[");
        let endings = if display_mode {
            &index.brackets
        } else {
            &index.parens
        };
        let end = next_at_or_after(endings, start + 2)?;
        if end >= start.saturating_add(16_384).min(source.len()) {
            return None;
        }
        let finish = end + 2;
        if hard_blocked[finish] != hard_blocked[start] {
            return None;
        }
        return Some(MathFragment {
            start,
            end: finish,
            content_start: start + 2,
            content_end: end,
            text: strip_math_quote_prefixes(source, start, &source[start + 2..end]),
            display_mode,
        });
    }
    if let Some(after_begin) = rest.strip_prefix("\\begin{") {
        // Environment names have a small fixed maximum length.
        let name_end = after_begin.bytes().take(16).position(|byte| byte == b'}')?;
        let name = &after_begin[..name_end];
        if let Some(environment) = ENVIRONMENTS.iter().position(|candidate| *candidate == name) {
            let closing_start =
                next_at_or_after(&index.environments[environment], start + 8 + name.len())?;
            let end = closing_start + 6 + name.len();
            if hard_blocked[end] != hard_blocked[start] {
                return None;
            }
            return Some(MathFragment {
                start,
                end,
                content_start: start,
                content_end: end,
                text: strip_math_quote_prefixes(source, start, &source[start..end]),
                display_mode: true,
            });
        }
    }
    const COMMANDS: &[(&str, usize)] = &[
        ("operatorname", 1),
        ("rightarrow", 0),
        ("leftarrow", 0),
        ("mathrm", 1),
        ("mathbf", 1),
        ("mathit", 1),
        ("dfrac", 2),
        ("tfrac", 2),
        ("lvert", 0),
        ("rvert", 0),
        ("alpha", 0),
        ("gamma", 0),
        ("delta", 0),
        ("Delta", 0),
        ("theta", 0),
        ("lambda", 0),
        ("sigma", 0),
        ("infty", 0),
        ("times", 0),
        ("approx", 0),
        ("notin", 0),
        ("nabla", 0),
        ("partial", 0),
        ("text", 1),
        ("frac", 2),
        ("sqrt", 1),
        ("vert", 0),
        ("Vert", 0),
        ("beta", 0),
        ("cdot", 0),
        ("leq", 0),
        ("geq", 0),
        ("neq", 0),
        ("sum", 0),
        ("prod", 0),
        ("int", 0),
        ("mu", 0),
        ("pi", 0),
        ("pm", 0),
        ("mp", 0),
        ("le", 0),
        ("ge", 0),
        ("ne", 0),
        ("in", 0),
    ];
    for &(command, groups) in COMMANDS {
        let Some(after) = rest
            .strip_prefix('\\')
            .and_then(|value| value.strip_prefix(command))
        else {
            continue;
        };
        if after
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        {
            continue;
        }
        let mut end = start + 1 + command.len();
        if command == "sqrt" && source[end..].starts_with('[') {
            let closing = next_at_or_after(&index.square_ends, end + 1)?;
            if next_at_or_after(&index.newlines, end).is_some_and(|newline| newline < closing) {
                return None;
            }
            end = closing + 1;
        }
        for _ in 0..groups {
            while matches!(source.as_bytes().get(end), Some(b' ' | b'\t')) {
                end += 1;
            }
            end = index.groups.get(end).copied().flatten()?;
        }
        if groups == 0 && source[end..].starts_with("{}") {
            end += 2;
        }
        return Some(MathFragment {
            start,
            end,
            content_start: start,
            content_end: end,
            text: source[start..end].to_owned(),
            display_mode: false,
        });
    }
    None
}

#[derive(Clone, Copy)]
struct Line<'a> {
    start: usize,
    end: usize,
    text: &'a str,
}

fn lines(source: &str) -> Vec<Line<'_>> {
    let bytes = source.as_bytes();
    let mut result = Vec::new();
    let mut start = 0;
    while start < source.len() {
        let mut end = start;
        while end < source.len() && bytes[end] != b'\n' && bytes[end] != b'\r' {
            end += 1;
        }
        result.push(Line {
            start,
            end,
            text: &source[start..end],
        });
        start = end;
        if bytes.get(start) == Some(&b'\r') {
            start += 1;
        }
        if bytes.get(start) == Some(&b'\n') {
            start += 1;
        }
    }
    result
}

enum DiagramLine {
    Node,
    Branch,
    BranchNode,
}

fn diagram_line(line: &str, root: bool) -> Option<DiagramLine> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let branch_chars = "/\\|│├└┌┐┘┤┬┴┼─";
    if trimmed
        .chars()
        .all(|ch| branch_chars.contains(ch) || "+-".contains(ch) || ch.is_whitespace())
        && trimmed.chars().any(|ch| branch_chars.contains(ch))
    {
        return Some(DiagramLine::Branch);
    }
    let prefix = line.trim_start_matches([' ', '\t', '│', '|']);
    if prefix.starts_with(['├', '└', '┌', '┐']) {
        let rest = &prefix[prefix.chars().next()?.len_utf8()..];
        let edge = rest.trim_start_matches(['─', '-']);
        if edge.len() < rest.len() && !edge.trim().is_empty() {
            return Some(DiagramLine::BranchNode);
        }
    }
    let content = line.trim_start_matches([' ', '\t']);
    let first = content.chars().next()?;
    if !(first.is_alphanumeric() || first == '_')
        || !content
            .chars()
            .all(|ch| ch.is_alphanumeric() || "_ .,:=+-()[]".contains(ch))
    {
        return None;
    }
    let indent = line.len() - content.len();
    if indent >= 2
        || first.is_ascii_digit()
        || (root
            && (first.is_ascii_alphabetic() || first == '_')
            && content
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "_.-".contains(ch)))
    {
        Some(DiagramLine::Node)
    } else {
        None
    }
}

fn tree_edits(source: &str, blocked: &[bool]) -> Vec<Edit> {
    let rows = lines(source);
    let mut edits = Vec::new();
    let mut index = 0;
    let mut fence: Option<(char, usize)> = None;
    let mut html_block: Option<String> = None;
    while index < rows.len() {
        let line = rows[index].text;
        if blocked[rows[index].start] {
            index += 1;
            continue;
        }
        let trimmed = line.trim_start_matches([' ', '\t']);
        let marker = trimmed
            .chars()
            .next()
            .filter(|ch| *ch == '`' || *ch == '~')
            .map(|ch| (ch, trimmed.chars().take_while(|item| *item == ch).count()));
        if let Some((character, count)) = fence {
            if marker.is_some_and(|(ch, size)| {
                ch == character
                    && size >= count
                    && trimmed.trim() == character.to_string().repeat(size)
            }) {
                fence = None;
            }
            index += 1;
            continue;
        }
        if let Some(tag) = &html_block {
            if trimmed.to_ascii_lowercase().contains(&format!("</{tag}")) {
                html_block = None;
            }
            index += 1;
            continue;
        }
        if let Some((ch, count)) = marker.filter(|(_, count)| *count >= 3) {
            fence = Some((ch, count));
            index += 1;
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if let Some(tag) = ["pre", "script", "style"].into_iter().find(|tag| {
            lower.starts_with(&format!("<{tag}>")) || lower.starts_with(&format!("<{tag} "))
        }) {
            if !lower.contains(&format!("</{tag}")) {
                html_block = Some(tag.to_owned());
            }
            index += 1;
            continue;
        }
        if diagram_line(line, true).is_none() {
            index += 1;
            continue;
        }
        let begin = index;
        let mut end = index;
        let mut last = index;
        let mut nodes = 0;
        let mut branches = 0;
        while end < rows.len() {
            if blocked[rows[end].start] {
                break;
            }
            let kind = diagram_line(rows[end].text, end == begin);
            if kind.is_none() && !rows[end].text.trim().is_empty() {
                break;
            }
            if let Some(kind) = kind {
                match kind {
                    DiagramLine::Node => nodes += 1,
                    DiagramLine::Branch => branches += 1,
                    DiagramLine::BranchNode => {
                        nodes += 1;
                        branches += 1;
                    }
                }
                last = end + 1;
            }
            end += 1;
        }
        if nodes >= 2 && branches >= 1 {
            if begin >= 2 && !rows[begin - 2].text.trim().is_empty() {
                let heading = rows[begin - 1].text;
                let text = heading.trim_end_matches(['：', ':']);
                if heading.chars().count() <= 41
                    && !heading.starts_with([' ', '\t', '#', '*', '+', '`', '>'])
                    && ["树", "结构", "结果", "示意图", "图示", "目录"]
                        .iter()
                        .any(|suffix| text.ends_with(suffix))
                {
                    edits.push(Edit {
                        range: rows[begin - 1].start..rows[begin - 1].start,
                        replacement: "\n".to_owned(),
                    });
                }
            }
            let range = rows[begin].start..rows[last - 1].end;
            edits.push(Edit {
                replacement: format!("\n\n```text\n{}\n```\n\n", &source[range.clone()]),
                range,
            });
        }
        index = last.max(index + 1);
    }
    edits
}

#[cfg(test)]
mod tests {
    use super::render_markdown;

    #[test]
    fn automatic_links_preserve_markdown_context() {
        let source = "Visit https://example.com, www.example.com and mail@example.com.\n\n\
                      `[https://code.example]` [https://linked.example](https://target.example)\n\n\
                      <a href=\"https://target.example\">https://inside.example</a>";
        let result = render_markdown(source);
        assert!(
            result.html.contains("href=\"https://example.com\""),
            "{}",
            result.html
        );
        assert!(
            result.html.contains("href=\"http://www.example.com\""),
            "{}",
            result.html
        );
        assert!(
            result.html.contains("href=\"mailto:mail@example.com\""),
            "{}",
            result.html
        );
        assert!(
            result.html.contains("<code>[https://code.example]</code>"),
            "{}",
            result.html
        );
        assert_eq!(
            result
                .html
                .matches("href=\"https://target.example\"")
                .count(),
            2,
            "{}",
            result.html
        );
        assert!(
            !result.html.contains("href=\"https://inside.example\""),
            "{}",
            result.html
        );
    }

    #[test]
    fn autolink_destinations_are_not_parsed_as_math() {
        let source = "<https://example.com/search?q=$x$> and <user+math@example.com> and $x$";
        let result = render_markdown(source);
        assert_eq!(result.math.len(), 1, "{:?}", result.math);
        assert_eq!(result.math[0].text, "x");
        assert!(
            result
                .html
                .contains("href=\"https://example.com/search?q=$x$\""),
            "{}",
            result.html
        );
        assert!(
            result
                .html
                .contains("href=\"mailto:user+math@example.com\""),
            "{}",
            result.html
        );
        let bare = render_markdown("https://example.com/search?q=$x$ and $y$");
        assert_eq!(bare.math.len(), 1, "{:?}", bare.math);
        assert_eq!(bare.math[0].text, "y");
        assert!(
            bare.html
                .contains("href=\"https://example.com/search?q=$x$\""),
            "{}",
            bare.html
        );
    }

    #[test]
    fn ascii_tree_is_a_code_block_with_source_unchanged() {
        let source = "* 插入 7\n  * 无需旋转。\n最终 AVL 树结果\n        4 (BF = -1)\n       / \\\n      2   6\n     /   / \\\n    1   5   9\n后续文字";
        let result = render_markdown(source);
        assert!(result.html.contains("<pre><code class=\"language-text\">"));
        assert!(result.html.contains("        4 (BF = -1)\n       / \\\n"));
        assert!(result.html.contains("<p>最终 AVL 树结果</p>"));
    }

    #[test]
    fn labeled_directory_branches_count_as_nodes_and_connectors() {
        let source = "src\n├── api\n└── web";
        let result = render_markdown(source);
        assert!(result.html.contains("<pre><code"), "{}", result.html);
        assert!(result.html.contains("├── api\n└── web"), "{}", result.html);
        assert!(
            !render_markdown("a normal sentence\nnext sentence")
                .html
                .contains("<pre>")
        );
    }

    #[test]
    fn math_and_json_offsets_refer_to_original_source() {
        let source = "中文😀 $x^2$ 和 \\text{BF}\r\n\r\n```json\r\n{\"x\":1,}\r\n```";
        let result = render_markdown(source);
        assert_eq!(result.math.len(), 2);
        assert_eq!(&source[result.math[0].start..result.math[0].end], "$x^2$");
        assert_eq!(
            &source[result.math[1].start..result.math[1].end],
            "\\text{BF}"
        );
        assert_eq!(result.json_blocks.len(), 1);
        let block = &result.json_blocks[0];
        assert_eq!(&source[block.start..block.end], "{\"x\":1,}\r\n");
    }

    #[test]
    fn code_fences_and_inline_code_keep_math_literal() {
        let source = "`\\text{BF}`\n\n```text\n$x$ \\text{BF}\n```\n\n$x$";
        let result = render_markdown(source);
        assert_eq!(result.math.len(), 1);
        assert!(result.html.contains("\\text{BF}"));
    }

    #[test]
    fn additional_math_forms_keep_their_source_positions() {
        let source = "\\(x+1\\) and \\[\\frac{1}{2}\\]\n\n\\[\n\\frac{1}{2}\n\n+ x\n\\]\n\n\\begin{align}\na &= b \\\\\nd &= e\n\\end{align}";
        let result = render_markdown(source);
        assert_eq!(result.math.len(), 4, "{:?}", result.math);
        assert_eq!(result.math[0].text, "x+1");
        assert_eq!(result.math[1].text, "\\frac{1}{2}");
        assert!(result.math[2].display_mode);
        assert!(result.math[2].text.contains("+ x"));
        assert!(result.math[3].text.starts_with("\\begin{align}"));
        for fragment in &result.math {
            assert_eq!(
                &source[fragment.content_start..fragment.content_end],
                fragment.text
            );
        }
    }

    #[test]
    fn placeholders_preserve_following_markdown_and_avoid_source_collisions() {
        let source = "mce-math-0-\n\n$1$ and **bold**\n\n| $x$ | \\text{BF} |\n| --- | --- |";
        let result = render_markdown(source);
        assert_eq!(result.marker_prefix, "mce-math-1-");
        assert_eq!(result.math.len(), 3);
        assert!(
            result.html.contains("<strong>bold</strong>"),
            "{}",
            result.html
        );
        assert!(result.html.contains("<table>"));
        assert!(result.html.contains("<!--mce-math-1-0-->"));
    }

    #[test]
    fn nested_fenced_tree_is_not_rewritten() {
        let source = "- example\n  ```text\n  src\n  ├── api\n  └── web\n  ```";
        let result = render_markdown(source);
        assert_eq!(result.html.matches("<pre>").count(), 1);
        assert!(!result.html.contains("```text"));
    }

    #[test]
    fn unsafe_json_source_mapping_is_reported() {
        let source = "  ```json\n  {\n  \"x\":1\n  }\n  ```";
        let result = render_markdown(source);
        assert!(result.json_blocks.is_empty());
        assert_eq!(result.unlocated_json, 1);
    }

    #[test]
    fn many_math_fragments_complete_and_keep_order() {
        let source = "\\text{BF} ".repeat(10_000);
        let result = render_markdown(&source);
        assert_eq!(result.math.len(), 10_000);
        assert!(
            result
                .math
                .windows(2)
                .all(|pair| pair[0].end <= pair[1].start)
        );
        let padded = "$ x $ ".repeat(10_000);
        assert_eq!(render_markdown(&padded).math.len(), 10_000);
    }

    #[test]
    fn legacy_formula_example_remains_detectable() {
        let source = r"设节点的平衡因子为 \text{BF} = h(\text{左子树}) - h(\text{右子树})，当 \vert{}\text{BF}\vert{} > 1。

* 插入 2（\text{BF} = 0）。

\(\frac{1}{2}\) 和 \[x^2\]，还有 $x+1$。

`\text{BF}` 和 \\text{BF}

```text
\text{BF}
```";
        let result = render_markdown(source);
        assert_eq!(result.math.len(), 10, "{:?}", result.math);
        assert!(result.html.contains("<li>"));
        assert!(result.html.contains("<pre>"));
    }

    #[test]
    fn padded_inline_dollars_are_recognized_outside_code() {
        let source = "中文 $ x^2 $ 和 $ \\frac{1}{2} $。 `$ z $` 以及 \\$escaped\\$.";
        let result = render_markdown(source);
        assert_eq!(result.math.len(), 2, "{:?}", result.math);
        assert_eq!(result.math[0].text.trim(), "x^2");
        assert_eq!(result.math[1].text.trim(), "\\frac{1}{2}");
        assert!(
            result.html.contains("<code>$ z $</code>"),
            "{}",
            result.html
        );
    }

    #[test]
    fn display_formulas_accept_indented_continuations_and_single_dollar_blocks() {
        for source in [
            "\\[\n\\frac{1}{2}\n\n    + x\n\\]",
            "$$\n\\frac{1}{2}\n\n    + x\n$$",
            "$\nx^2\n$",
            "> $\n> x^2\n> $",
        ] {
            let result = render_markdown(source);
            assert_eq!(result.math.len(), 1, "{source:?}: {:?}", result.math);
            assert!(result.math[0].display_mode, "{source:?}: {:?}", result.math);
            assert!(
                !result.html.contains("<pre>"),
                "{source:?}: {}",
                result.html
            );
        }
        let source = "`$x$`\n\n```text\n$\nx\n$\n```";
        assert!(render_markdown(source).math.is_empty());
    }

    #[test]
    fn backticks_inside_formulas_do_not_become_markdown_code() {
        for source in ["$\\text{use `x`}$", "\\[\\text{use `x`}\\]"] {
            let result = render_markdown(source);
            assert_eq!(result.math.len(), 1, "{source:?}: {:?}", result.math);
            assert_eq!(result.math[0].text, "\\text{use `x`}");
            assert!(!result.html.contains("<code>"), "{}", result.html);
        }
        let result = render_markdown("`$x$` and `\\[x\\]`");
        assert!(result.math.is_empty());
        assert_eq!(result.html.matches("<code>").count(), 2);
    }

    #[test]
    fn inline_html_inside_formulas_does_not_block_math() {
        for source in ["$x<y>z$", "\\[x<y>z\\]"] {
            let result = render_markdown(source);
            assert_eq!(result.math.len(), 1, "{source:?}: {:?}", result.math);
            assert_eq!(result.math[0].text, "x<y>z");
        }
        let result = render_markdown("<span title=\"$x$\">outside</span> and $y$");
        assert_eq!(result.math.len(), 1);
        assert_eq!(result.math[0].text, "y");
    }

    #[test]
    fn display_dollars_are_recognized_with_original_offsets() {
        let source = "前文\n\n$$\nx^2+1\n$$\n\n后文";
        let result = render_markdown(source);
        assert_eq!(result.math.len(), 1, "{:?}", result.math);
        assert!(result.math[0].display_mode);
        assert_eq!(
            &source[result.math[0].content_start..result.math[0].content_end],
            "\nx^2+1\n"
        );
    }

    #[test]
    fn malformed_long_input_is_processed_without_quadratic_scans() {
        for source in [
            "\\".repeat(100_000),
            "\\[".repeat(50_000),
            "\\begin{align}".repeat(10_000),
            "\\text{".repeat(30_000),
            "\\sqrt[".repeat(30_000),
        ] {
            let result = render_markdown(&source);
            assert!(result.math.is_empty());
        }
    }

    #[test]
    fn display_math_preserves_list_and_blockquote_structure() {
        for source in [
            "- item\n  $$\n  x\n  $$\n\n  after",
            "- item\n  \\[\n  x\n  \\]\n\n  after",
            "> before\n> $$\n> x\n> $$\n>\n> after",
            "- item\n  - nested\n    $$x$$\n\n    after",
        ] {
            let result = render_markdown(source);
            assert_eq!(result.math.len(), 1, "{source:?}: {}", result.html);
            assert!(result.math[0].display_mode);
            let end = if source.starts_with('>') {
                "</blockquote>"
            } else {
                "</li>"
            };
            let close = result.html.find(end).unwrap();
            let marker = result.html.find("<!--mce-math-").unwrap();
            let after = result.html.find("after").unwrap();
            assert!(
                marker < close && after < close,
                "{source:?}: {}",
                result.html
            );
        }
    }

    #[test]
    fn blockquote_formula_text_excludes_container_markers() {
        for source in [
            "> $$\n> x^2\n> $$",
            "> \\[\n> x^2\n> \\]",
            "> > $$\n> > x^2\n> > $$",
            "> \\begin{align}\n> x^2\n> \\end{align}",
        ] {
            let result = render_markdown(source);
            assert_eq!(result.math.len(), 1, "{source:?}: {:?}", result.math);
            assert!(
                !result.math[0].text.contains('>'),
                "{source:?}: {:?}",
                result.math[0]
            );
            assert!(
                result.math[0].text.contains("x^2"),
                "{source:?}: {:?}",
                result.math[0]
            );
        }
    }

    #[test]
    fn image_alt_does_not_contain_formula_placeholders() {
        let source = r"![test $x$ and \text{BF}](https://x) and $y$";
        let result = render_markdown(source);
        assert_eq!(result.math.len(), 1);
        assert_eq!(result.math[0].text, "y");
        let image = result
            .html
            .split("<img")
            .nth(1)
            .unwrap()
            .split('>')
            .next()
            .unwrap();
        assert!(image.contains("alt=\"test"), "{}", result.html);
        assert!(!image.contains("mce-math"), "{}", result.html);
        assert!(result.html.contains("<!--mce-math-0-0-->"));
    }
}
