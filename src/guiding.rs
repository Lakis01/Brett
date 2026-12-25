//! Native ChessBase guiding-text documents.
//!
//! Both classic CBH (`.cbg` text records) and 2CBH (`.2cbg` text records)
//! carry the same HTML dialect: prose (`<p>`, `<h1..h4>`), embedded
//! crosstable `<table>`s, `<img src>` photos/crosstable GIFs stored beside
//! the database in a `<stem>.html/` directory, and `CBLink(...)` game links.

use std::path::{Path, PathBuf};

/// One structured content block of a guiding-text document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuidingBlock {
    Heading(String),
    Paragraph(Vec<GuidingSpan>),
    Table(Vec<Vec<GuidingTableCell>>),
    Image {
        src: String,
        alt_fen: Option<String>,
    },
}

/// One table cell inside a guiding-text `<table>` block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuidingTableCell {
    pub spans: Vec<GuidingSpan>,
    pub is_header: bool,
    pub colspan: u16,
    pub rowspan: u16,
}

impl GuidingTableCell {
    /// Concatenate all text and link labels inside this cell into plain text.
    #[must_use]
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for span in &self.spans {
            let part = span_text(span).trim();
            if part.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(part);
        }
        out
    }
}

/// One inline span inside a paragraph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuidingSpan {
    Text(String),
    Link { label: String, target: CbLinkTarget },
}

/// Destination of a `CBLink(...)` call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CbLinkTarget {
    GameSet(Vec<u32>),
    Table {
        event: String,
        site: String,
        year: Option<u32>,
    },
    Text {
        title: String,
        event: String,
        site: String,
        year: Option<u32>,
    },
    Game {
        white_last: String,
        black_last: String,
        event: String,
        round: Option<u32>,
    },
}

/// A parsed guiding-text document with its titles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuidingTextDocument {
    pub titles: Vec<String>,
    pub blocks: Vec<GuidingBlock>,
}

impl GuidingTextDocument {
    pub fn is_empty(&self) -> bool {
        self.titles.is_empty() && self.blocks.is_empty()
    }
}

/// Extract the main report article when a document wraps a large Bootstrap
/// navigation sidebar (`id="content1"`) alongside `id="ContentArea"` or `id="content2"`.
fn extract_main_content(html: &str) -> &str {
    let lower = html.to_ascii_lowercase();
    for id_needle in [
        "id=\"contentarea\"",
        "id='contentarea'",
        "id=\"content2\"",
        "id='content2'",
    ] {
        if let Some(pos) = lower.find(id_needle)
            && let Some(tag_open) = lower[..pos].rfind("<div")
            && let Some(gt_rel) = lower[pos..].find('>')
        {
            let content_start = pos + gt_rel + 1;
            if let Some(close) = find_matching_tag_close(&lower, "<div", "</div>", content_start)
                && close > content_start
            {
                let _ = tag_open;
                return &html[content_start..close];
            }
        }
    }
    html
}

/// Remove `<head>`, `<style>`, `<script>`, `<nav>`, HTML comments, and any
/// standalone `id="content1"` sidebar div before block parsing.
fn strip_ignored_sections(html: &str) -> String {
    let mut cleaned = extract_main_content(html).to_string();
    loop {
        let Some(start) = cleaned.find("<!--") else {
            break;
        };
        let end = cleaned[start + 4..]
            .find("-->")
            .map(|rel| start + 4 + rel + 3)
            .unwrap_or(cleaned.len());
        cleaned.replace_range(start..end, "");
    }
    for tag in ["head", "style", "script", "nav"] {
        let mut search_from = 0usize;
        loop {
            let lower = cleaned.to_ascii_lowercase();
            let open_pat = format!("<{tag}");
            let close_pat = format!("</{tag}>");
            let Some(rel) = lower[search_from..].find(&open_pat) else {
                break;
            };
            let start = search_from + rel;
            let after_tag = lower.as_bytes().get(start + open_pat.len()).copied();
            if !matches!(
                after_tag,
                Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/') | None
            ) {
                search_from = start + open_pat.len();
                continue;
            }
            let end = lower[start..]
                .find(&close_pat)
                .map(|rel| start + rel + close_pat.len())
                .unwrap_or(cleaned.len());
            cleaned.replace_range(start..end, "");
        }
    }
    cleaned
}

fn find_matching_tag_close(
    lower: &str,
    open_tag: &str,
    close_tag: &str,
    content_start: usize,
) -> Option<usize> {
    let mut depth = 1usize;
    let mut cursor = content_start;
    while cursor < lower.len() {
        let mut search = cursor;
        let next_open = loop {
            let Some(rel) = lower[search..].find(open_tag) else {
                break None;
            };
            let abs = search + rel;
            let after = lower.as_bytes().get(abs + open_tag.len()).copied();
            if after.is_none_or(|b| b == b'>' || b.is_ascii_whitespace() || b == b'/') {
                break Some(abs);
            }
            search = abs + open_tag.len();
        };
        let next_close = lower[cursor..].find(close_tag).map(|rel| cursor + rel);
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                depth += 1;
                cursor = o + open_tag.len();
            }
            (_, Some(c)) => {
                depth -= 1;
                if depth == 0 {
                    return Some(c);
                }
                cursor = c + close_tag.len();
            }
            (_, None) => return None,
        }
    }
    None
}

fn find_matching_table_close(lower: &str, content_start: usize) -> usize {
    find_matching_tag_close(lower, "<table", "</table>", content_start).unwrap_or(lower.len())
}

/// Parse guiding-text HTML into structured blocks.
///
/// Handles `<table>`, `<p>`, `<h1..h4>`, `<img src alt>` and
fn find_open_tag_at(lower: &str, open_pat: &str) -> Option<usize> {
    let mut from = 0usize;
    while let Some(rel) = lower[from..].find(open_pat) {
        let start = from + rel;
        let after = lower.as_bytes().get(start + open_pat.len()).copied();
        if matches!(
            after,
            Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/') | None
        ) {
            return Some(start);
        }
        from = start + open_pat.len();
    }
    None
}

/// `CBLink(tag_game_set/tag_table/tag_text/tag_game)`. Unknown markup is
/// degraded to plain text; this never panics.
pub fn parse_guiding_html(raw_html: &str) -> GuidingTextDocument {
    let mut doc = GuidingTextDocument::default();
    let cleaned = strip_ignored_sections(raw_html);
    let html = cleaned.as_str();
    let mut from = 0usize;
    let lower = html.to_ascii_lowercase();
    while from < html.len() {
        let rest = &lower[from..];
        let table_at = find_open_tag_at(rest, "<table");
        let p_at = find_open_tag_at(rest, "<p");
        let li_at = find_li_at(rest);
        let img_at = find_open_tag_at(rest, "<img");
        let head_at = find_heading_at(rest);
        let mut best: Option<(&str, usize)> = None;
        for (kind, at) in [
            ("table", table_at),
            ("p", p_at),
            ("li", li_at),
            ("img", img_at),
            ("head", head_at),
        ]
        .into_iter()
        {
            if let Some(at) = at {
                let abs = from + at;
                if best.is_none_or(|(_, b)| abs < b) {
                    best = Some((kind, abs));
                }
            }
        }
        let Some((kind, abs)) = best else {
            let tail = html[from..].trim();
            if !tail.is_empty() {
                let spans = parse_spans(tail);
                if spans.iter().any(|span| !span_text(span).trim().is_empty()) {
                    doc.blocks.push(merge_text_block(spans));
                }
            }
            break;
        };
        // Any prose before the next block becomes a paragraph.
        if abs > from {
            let gap = html[from..abs].trim();
            if !gap.is_empty() && !is_tag_only(gap) {
                let text = strip_tags(gap);
                if !text.is_empty() {
                    doc.blocks.push(merge_text_block(parse_spans(gap)));
                }
            }
        }
        match kind {
            "table" => {
                let Some(tag_end) = html[abs..].find('>') else {
                    break;
                };
                let content = abs + tag_end + 1;
                let close = find_matching_table_close(&lower, content);
                doc.blocks
                    .push(GuidingBlock::Table(parse_table(&html[content..close])));
                from = close + "</table>".len().min(html.len().saturating_sub(close));
            }
            "p" => {
                let Some(tag_end) = html[abs..].find('>') else {
                    break;
                };
                let content = abs + tag_end + 1;
                let close = lower[content..]
                    .find("</p>")
                    .map(|i| content + i)
                    .unwrap_or(html.len());
                let inner = &html[content..close];
                for (src, alt) in extract_images(inner) {
                    if is_valid_image_src(&src) || alt.is_some() {
                        doc.blocks.push(GuidingBlock::Image { src, alt_fen: alt });
                    }
                }
                let spans = parse_spans(inner);
                if spans.iter().any(|span| !span_text(span).trim().is_empty()) {
                    doc.blocks.push(merge_text_block(spans));
                }
                from = close + "</p>".len().min(html.len().saturating_sub(close));
            }
            "li" => {
                let Some(tag_end) = html[abs..].find('>') else {
                    break;
                };
                let content = abs + tag_end + 1;
                let close = lower[content..]
                    .find("</li>")
                    .map(|i| content + i)
                    .unwrap_or(html.len());
                let inner = &html[content..close];
                let mut spans = parse_spans(inner);
                if spans.iter().any(|span| !span_text(span).trim().is_empty()) {
                    spans.insert(0, GuidingSpan::Text("• ".to_string()));
                    doc.blocks.push(merge_text_block(spans));
                }
                from = close + "</li>".len().min(html.len().saturating_sub(close));
            }
            "head" => {
                let Some(tag_end) = html[abs..].find('>') else {
                    break;
                };
                let content = abs + tag_end + 1;
                // Find which level opened so the matching close tag is used.
                let level = heading_level(&lower[abs..]);
                let close_tag = format!("</h{level}>");
                let close = lower[content..]
                    .find(&close_tag)
                    .map(|i| content + i)
                    .unwrap_or(html.len());
                let title = strip_tags(&html[content..close]);
                if !title.is_empty() {
                    doc.blocks.push(GuidingBlock::Heading(title));
                }
                from = close + close_tag.len().min(html.len().saturating_sub(close));
            }
            _ => {
                let Some(tag_end) = html[abs..].find('>') else {
                    break;
                };
                let tag = &html[abs..abs + tag_end + 1];
                let src = attr_value(tag, "src").unwrap_or_default();
                let alt = attr_value(tag, "alt").filter(|alt| !alt.trim().is_empty());
                if is_valid_image_src(&src) || alt.is_some() {
                    doc.blocks.push(GuidingBlock::Image { src, alt_fen: alt });
                }
                from = abs + tag_end + 1;
            }
        }
    }
    doc
}

fn merge_text_block(spans: Vec<GuidingSpan>) -> GuidingBlock {
    GuidingBlock::Paragraph(spans)
}

fn span_text(span: &GuidingSpan) -> &str {
    match span {
        GuidingSpan::Text(text) => text,
        GuidingSpan::Link { label, .. } => label,
    }
}

fn is_tag_only(gap: &str) -> bool {
    let stripped = strip_tags(gap);
    stripped.trim().is_empty()
}

fn find_heading_at(lower_rest: &str) -> Option<usize> {
    let mut best: Option<usize> = None;
    for level in 1..=4 {
        let needle = format!("<h{level}");
        let mut from = 0usize;
        while let Some(rel) = lower_rest[from..].find(&needle) {
            let abs = from + rel;
            let after = lower_rest.as_bytes().get(abs + 3).copied().unwrap_or(b' ');
            // Accept `<h1>`, `<h1 class=...>`; reject `<hr>`, `<html`.
            if after == b'>'
                || after == b' '
                || after == b'\t'
                || after == b'\n'
                || after == b'\r'
                || after == b'/'
            {
                if best.is_none_or(|b| abs < b) {
                    best = Some(abs);
                }
                break;
            }
            from = abs + 1;
            if from >= lower_rest.len() {
                break;
            }
        }
    }
    best
}

fn heading_level(lower_tag: &str) -> u8 {
    lower_tag
        .as_bytes()
        .get(2)
        .copied()
        .filter(|b| (b'1'..=b'4').contains(b))
        .map(|b| b - b'0')
        .unwrap_or(1)
}

fn parse_table(inner: &str) -> Vec<Vec<GuidingTableCell>> {
    let mut rows = Vec::new();
    let lower = inner.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(tr_rel) = lower[from..].find("<tr") {
        let tr_abs = from + tr_rel;
        let Some(tag_end) = inner[tr_abs..].find('>') else {
            break;
        };
        let content = tr_abs + tag_end + 1;
        let Some(close) = find_matching_tag_close(&lower, "<tr", "</tr>", content) else {
            break;
        };
        let parsed = parse_row(&inner[content..close]);
        if !parsed.is_empty() {
            rows.push(parsed);
        }
        from = close + "</tr>".len();
    }
    rows
}

fn parse_row(inner: &str) -> Vec<GuidingTableCell> {
    let mut cells = Vec::new();
    let lower = inner.to_ascii_lowercase();
    let mut from = 0usize;
    while from < inner.len() {
        let td = lower[from..].find("<td");
        let th = lower[from..].find("<th");
        let (at, tag, is_header) = match (td, th) {
            (Some(a), Some(b)) if a <= b => (from + a, "td", false),
            (Some(_), Some(b)) => (from + b, "th", true),
            (Some(a), None) => (from + a, "td", false),
            (None, Some(b)) => (from + b, "th", true),
            (None, None) => break,
        };
        let Some(tag_end) = inner[at..].find('>') else {
            break;
        };
        let open_tag = &inner[at..=at + tag_end];
        let colspan = attr_value(open_tag, "colspan")
            .and_then(|v| v.trim().parse::<u16>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(1);
        let rowspan = attr_value(open_tag, "rowspan")
            .and_then(|v| v.trim().parse::<u16>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(1);
        let content = at + tag_end + 1;
        let open_pat = format!("<{tag}");
        let close_tag = format!("</{tag}>");
        let Some(close) = find_matching_tag_close(&lower, &open_pat, &close_tag, content) else {
            break;
        };
        let spans = parse_spans(&inner[content..close]);
        cells.push(GuidingTableCell {
            spans,
            is_header,
            colspan,
            rowspan,
        });
        from = close + close_tag.len();
    }
    cells
}

/// Split a prose fragment into text/link spans via `CBLink(...)` calls.
fn parse_spans(fragment: &str) -> Vec<GuidingSpan> {
    let mut spans = Vec::new();
    let mut from = 0usize;
    while let Some(call_at) = fragment[from..].find("CBLink") {
        let base = from + call_at;
        let Some(open) = fragment[base..].find('(') else {
            break;
        };
        let args_at = base + open + 1;
        // The label comes from the enclosing `<a ...>Label</a>` when present.
        let enclosing_anchor = enclosing_anchor_for(fragment, from, base);
        let (tag, mut pos) = match parse_cblink_arg(fragment, args_at) {
            Some(pair) => pair,
            None => {
                from = args_at;
                continue;
            }
        };
        let target = match tag.as_str() {
            "tag_game_set" => {
                let mut slots = Vec::new();
                loop {
                    pos = skip_ws_comma(fragment, pos);
                    if fragment[pos..].starts_with(')') {
                        break;
                    }
                    let (num, quoted) = parse_number_text(fragment, pos);
                    if num.is_empty() {
                        break;
                    }
                    if let Ok(slot) = num.parse::<u32>()
                        && !slots.contains(&slot)
                    {
                        slots.push(slot);
                    }
                    pos += if quoted { num.len() + 2 } else { num.len() };
                    if fragment[pos..].starts_with(')') {
                        break;
                    }
                    if fragment[pos..].starts_with(',') {
                        pos += 1;
                    } else {
                        pos = skip_ws_comma(fragment, pos);
                        if !fragment[pos..].starts_with(')') && !fragment[pos..].starts_with(',') {
                            break;
                        }
                    }
                }
                (!slots.is_empty()).then_some(CbLinkTarget::GameSet(slots))
            }
            "tag_table" => {
                pos = skip_ws_comma(fragment, pos);
                let (event, n1) = parse_cblink_arg(fragment, pos).unwrap_or((String::new(), pos));
                pos = skip_ws_comma(fragment, n1);
                let (site, n2) = parse_cblink_arg(fragment, pos).unwrap_or((String::new(), pos));
                pos = skip_ws_comma(fragment, n2);
                let (year_text, _) = parse_number_text(fragment, pos);
                (!event.is_empty()).then_some(CbLinkTarget::Table {
                    event,
                    site,
                    year: year_text.parse::<u32>().ok(),
                })
            }
            "tag_text" => {
                pos = skip_ws_comma(fragment, pos);
                let (title, n1) = parse_cblink_arg(fragment, pos).unwrap_or((String::new(), pos));
                pos = skip_ws_comma(fragment, n1);
                let (event, n2) = parse_cblink_arg(fragment, pos).unwrap_or((String::new(), pos));
                pos = skip_ws_comma(fragment, n2);
                let (site, n3) = parse_cblink_arg(fragment, pos).unwrap_or((String::new(), pos));
                pos = skip_ws_comma(fragment, n3);
                let (year_text, _) = parse_number_text(fragment, pos);
                (!title.is_empty()).then_some(CbLinkTarget::Text {
                    title,
                    event,
                    site,
                    year: year_text.parse::<u32>().ok(),
                })
            }
            "tag_game" => {
                pos = skip_ws_comma(fragment, pos);
                let (white_last, n1) =
                    parse_cblink_arg(fragment, pos).unwrap_or((String::new(), pos));
                pos = skip_ws_comma(fragment, n1);
                let (black_last, n2) =
                    parse_cblink_arg(fragment, pos).unwrap_or((String::new(), pos));
                pos = skip_ws_comma(fragment, n2);
                let (event, n3) = parse_cblink_arg(fragment, pos).unwrap_or((String::new(), pos));
                pos = skip_ws_comma(fragment, n3);
                let (round_text, _) = parse_number_text(fragment, pos);
                (!white_last.is_empty()).then_some(CbLinkTarget::Game {
                    white_last,
                    black_last,
                    event,
                    round: round_text.parse::<u32>().ok(),
                })
            }
            _ => None,
        };
        let anchor_start = enclosing_anchor
            .as_ref()
            .map(|(_, open_at, _)| *open_at)
            .unwrap_or(base);
        if anchor_start > from {
            let text = strip_tags(&fragment[from..anchor_start]);
            if !text.is_empty() {
                spans.push(GuidingSpan::Text(text));
            }
        }
        if let Some(target) = target {
            let label = enclosing_anchor
                .as_ref()
                .map(|(label, _, _)| label.clone())
                .filter(|label| !label.trim().is_empty())
                .unwrap_or_else(|| target.fallback_label());
            spans.push(GuidingSpan::Link { label, target });
        }
        if let Some((_, _, after_anchor)) = enclosing_anchor {
            from = after_anchor;
        } else {
            // Bare call outside `<a ...>Label</a>`: skip past closing `)` (and stray `</a>`).
            let close = fragment[args_at..]
                .find(')')
                .map(|i| args_at + i + 1)
                .unwrap_or_else(|| fragment.ceil_char_boundary((args_at + 1).min(fragment.len())));
            let after = if fragment[close..].to_ascii_lowercase().starts_with("</a") {
                fragment[close..]
                    .find('>')
                    .map(|i| close + i + 1)
                    .unwrap_or(close)
            } else {
                close
            };
            from = after.max(close);
        }
    }
    if from < fragment.len() {
        let text = strip_tags(&fragment[from..]);
        if !text.is_empty() {
            spans.push(GuidingSpan::Text(text));
        }
    }
    spans
}

impl CbLinkTarget {
    fn fallback_label(&self) -> String {
        match self {
            Self::GameSet(slots) => format!("{} game(s)", slots.len()),
            Self::Table { event, .. } => event.clone(),
            Self::Text { title, .. } => title.clone(),
            Self::Game {
                white_last,
                black_last,
                ..
            } => format!("{white_last} - {black_last}"),
        }
    }
}

/// Find the enclosing `<a ...>Label</a>` around a `CBLink(...)` call inside
/// the `<a ...>` opening tag (`href`/`onclick`). Returns `(label, open_a, after_close_a)`.
fn enclosing_anchor_for(
    fragment: &str,
    from: usize,
    call_at: usize,
) -> Option<(String, usize, usize)> {
    let lower = fragment.to_ascii_lowercase();
    let search_slice = &lower[from..call_at];
    let mut rel = search_slice.rfind("<a")?;
    loop {
        let open_at = from + rel;
        let after_a = lower.as_bytes().get(open_at + 2).copied();
        if matches!(after_a, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r')) {
            let tag_end_rel = fragment[open_at..].find('>')?;
            let content_start = open_at + tag_end_rel + 1;
            if call_at < content_start {
                let close_rel = lower[content_start..].find("</a>")?;
                let close_at = content_start + close_rel;
                let label = strip_tags(&fragment[content_start..close_at]);
                return Some((label, open_at, close_at + "</a>".len()));
            }
            return None;
        }
        if rel == 0 {
            return None;
        }
        rel = lower[from..open_at].rfind("<a")?;
    }
}

fn find_li_at(lower_rest: &str) -> Option<usize> {
    let mut from = 0usize;
    while let Some(rel) = lower_rest[from..].find("<li") {
        let abs = from + rel;
        let after = lower_rest.as_bytes().get(abs + 3).copied();
        if matches!(
            after,
            Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/') | None
        ) {
            return Some(abs);
        }
        from = abs + 3;
    }
    None
}

fn is_valid_image_src(src: &str) -> bool {
    let trimmed = src.trim();
    if trimmed.is_empty() || trimmed.ends_with('\\') || trimmed.ends_with('/') {
        return false;
    }
    let base = image_basename(trimmed).to_ascii_lowercase();
    if base.is_empty() || base.ends_with(".html") || base.ends_with(".ico") {
        return false;
    }
    true
}

fn parse_cblink_arg(text: &str, mut pos: usize) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    let ch = *bytes.get(pos)?;
    if ch == b'\'' || ch == b'"' {
        return parse_quoted(text, pos);
    }
    if ch == b')' {
        return None;
    }
    let start = pos;
    while pos < bytes.len() && bytes[pos] != b',' && bytes[pos] != b')' {
        pos += 1;
    }
    Some((text[start..pos].trim().to_string(), pos))
}

fn parse_quoted(text: &str, mut pos: usize) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    let quote = *bytes.get(pos)?;
    if quote != b'\'' && quote != b'"' {
        return None;
    }
    pos += 1;
    let start = pos;
    while pos < bytes.len() && bytes[pos] != quote {
        pos += 1;
    }
    if pos >= bytes.len() {
        return None;
    }
    Some((text[start..pos].to_string(), pos + 1))
}

fn parse_number_text(text: &str, mut pos: usize) -> (String, bool) {
    let bytes = text.as_bytes();
    while pos < bytes.len() && (bytes[pos].is_ascii_whitespace() || bytes[pos] == b',') {
        if bytes[pos] == b',' {
            pos += 1;
            break;
        }
        pos += 1;
    }
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    if pos < bytes.len()
        && (bytes[pos] == b'\'' || bytes[pos] == b'"')
        && let Some((value, _)) = parse_quoted(text, pos)
    {
        return (value, true);
    }
    let start = pos;
    while pos < bytes.len() && bytes[pos].is_ascii_digit() {
        pos += 1;
    }
    (text[start..pos].to_string(), false)
}

fn skip_ws_comma(text: &str, mut pos: usize) -> usize {
    let bytes = text.as_bytes();
    loop {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos < bytes.len() && bytes[pos] == b',' {
            pos += 1;
            continue;
        }
        break;
    }
    pos
}

/// All `<img src alt>` tags inside a fragment, in order.
fn extract_images(fragment: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    let lower = fragment.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(rel) = lower[from..].find("<img") {
        let base = from + rel;
        let Some(end) = fragment[base..].find('>') else {
            break;
        };
        let tag = &fragment[base..base + end + 1];
        if let Some(src) = attr_value(tag, "src").filter(|src| !src.is_empty()) {
            let alt = attr_value(tag, "alt").filter(|alt| !alt.trim().is_empty());
            if is_valid_image_src(&src) || alt.is_some() {
                out.push((src, alt));
            }
        }
        from = base + end + 1;
    }
    out
}

fn attr_value(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let needle = format!("{name}=");
    let rel = lower.find(&needle)?;
    let mut pos = rel + needle.len();
    let bytes = tag.as_bytes();
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    let quote = *bytes.get(pos)?;
    if quote == b'\'' || quote == b'"' {
        let start = pos + 1;
        let end = tag[start..].find(quote as char)? + start;
        Some(tag[start..end].to_string())
    } else {
        let start = pos;
        while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() && bytes[pos] != b'>' {
            pos += 1;
        }
        Some(tag[start..pos].to_string())
    }
}

pub(crate) fn decode_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';')
            && semi <= 12
        {
            let entity = &after[..semi];
            let decoded_ch = if let Some(hex) = entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
            {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
            } else if let Some(dec) = entity.strip_prefix('#') {
                dec.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    "frac12" => Some('½'),
                    "frac14" => Some('¼'),
                    "frac34" => Some('¾'),
                    "ndash" => Some('–'),
                    "mdash" => Some('—'),
                    "lsquo" => Some('‘'),
                    "rsquo" => Some('’'),
                    "ldquo" => Some('“'),
                    "rdquo" => Some('”'),
                    "auml" => Some('ä'),
                    "ouml" => Some('ö'),
                    "uuml" => Some('ü'),
                    "Auml" => Some('Ä'),
                    "Ouml" => Some('Ö'),
                    "Uuml" => Some('Ü'),
                    "szlig" => Some('ß'),
                    "eacute" => Some('é'),
                    "egrave" => Some('è'),
                    "aacute" => Some('á'),
                    "iacute" => Some('í'),
                    "oacute" => Some('ó'),
                    "uacute" => Some('ú'),
                    "ntilde" => Some('ñ'),
                    "ccedil" => Some('ç'),
                    "oslash" => Some('ø'),
                    "aring" => Some('å'),
                    "copy" => Some('©'),
                    "bull" => Some('•'),
                    "hellip" => Some('…'),
                    _ => None,
                }
            };
            if let Some(ch) = decoded_ch {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

pub(crate) fn strip_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let decoded = decode_entities(&out);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// File name of an `<img src>` after the last `\` or `/`.
pub fn image_basename(src: &str) -> String {
    src.rsplit(['\\', '/']).next().unwrap_or(src).to_string()
}

/// `<stem>.html/` directory holding a database's guiding-text pictures.
pub fn image_dir_for_db(db_path: &Path) -> PathBuf {
    let stem = db_path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    // `Mega Database 2026.2cbh` -> `Mega Database 2026.html`; when the file
    // name itself ends in `.html` (a saved document), use it directly.
    if db_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("html"))
    {
        return db_path.to_path_buf();
    }
    let file_name = if stem.is_empty() {
        "database.html".to_string()
    } else {
        format!("{stem}.html")
    };
    match db_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(file_name),
        _ => PathBuf::from(file_name),
    }
}

/// Load an `<img src>` from the database's `.html/` directory as an egui image.
pub fn load_guiding_image(db_path: &Path, src: &str) -> anyhow::Result<egui::ColorImage> {
    let name = image_basename(src);
    if name.is_empty() || name.contains("..") {
        anyhow::bail!("guiding image {src:?} is not a plain file name");
    }
    let path = image_dir_for_db(db_path).join(&name);
    let image = image::open(&path)
        .map_err(|err| anyhow::anyhow!("opening guiding image {}: {err:#}", path.display()))?;
    let rgba = image.to_rgba8();
    let (width, height) = (rgba.width() as usize, rgba.height() as usize);
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        anyhow::bail!("guiding image {} has size {width}x{height}", path.display());
    }
    let pixels = rgba.into_raw();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [width, height],
        &pixels,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_clean_anchor_labels_without_quote_gt_leak_and_strips_head_style() {
        let html = r#"
<html>
<head><title>Meta Title</title><style>body { font-family: sans-serif; }</style><script>var x=1;</script></head>
<body>
<p>See <a href="javascript:CBLink('tag_game_set',10,20,30)">All tournament games</a> for details.</p>
</body>
</html>
"#;
        let doc = parse_guiding_html(html);
        assert!(
            doc.blocks.iter().all(|b| match b {
                GuidingBlock::Paragraph(spans) =>
                    spans.iter().all(|s| !span_text(s).contains("font-family")
                        && !span_text(s).contains("Meta Title")),
                GuidingBlock::Heading(h) => !h.contains("font-family"),
                _ => true,
            }),
            "head/style/script leaked into blocks: {:?}",
            doc.blocks
        );
        let link_label = doc
            .blocks
            .iter()
            .find_map(|b| match b {
                GuidingBlock::Paragraph(spans) => spans.iter().find_map(|s| match s {
                    GuidingSpan::Link { label, target } => Some((label.clone(), target.clone())),
                    _ => None,
                }),
                _ => None,
            })
            .expect("expected CBLink anchor");
        assert_eq!(link_label.0, "All tournament games");
        assert_eq!(link_label.1, CbLinkTarget::GameSet(vec![10, 20, 30]));
    }

    #[test]
    fn parses_table_cells_headers_links_nested_tables_and_unicode_entities_safely() {
        let html = r#"
<p>İstanbul &amp; Österreich &frac12; &#353; &#x2654;</p>
<table>
  <tr><th colspan="2">Standings</th><th>Pts</th></tr>
  <tr><td><table><tr><td>Inner</td></tr></table></td><td><a href="javascript:CBLink('tag_game','Carlsen','Nakamura','Wijk',5)">R5</a></td><td>1&frac12;</td></tr>
</table>
"#;
        let doc = parse_guiding_html(html);
        let p_text: String = doc
            .blocks
            .iter()
            .find_map(|b| match b {
                GuidingBlock::Paragraph(spans) => {
                    Some(spans.iter().map(span_text).collect::<Vec<_>>().join(" "))
                }
                _ => None,
            })
            .expect("paragraph present");
        assert!(
            p_text.contains("İstanbul & Österreich ½ š ♔"),
            "got {p_text}"
        );

        let table = doc
            .blocks
            .iter()
            .find_map(|b| match b {
                GuidingBlock::Table(rows) => Some(rows),
                _ => None,
            })
            .expect("table present");
        assert_eq!(table.len(), 2);
        assert!(table[0][0].is_header);
        assert_eq!(table[0][0].colspan, 2);
        assert_eq!(table[0][0].plain_text(), "Standings");
        assert_eq!(table[1].len(), 3);
        assert_eq!(table[1][0].plain_text(), "Inner");
        assert_eq!(table[1][2].plain_text(), "1½");
        let saw_cell_link = table.iter().flatten().any(|cell| {
            cell.spans.iter().any(|s| {
                matches!(
                    s,
                    GuidingSpan::Link {
                        label,
                        target: CbLinkTarget::Game { white_last, .. }
                    } if label == "R5" && white_last == "Carlsen"
                )
            })
        });
        assert!(saw_cell_link, "table cell CBLink must parse");
    }

    #[test]
    fn strips_mega_sidebar_handles_unquoted_cblink_and_suppresses_broken_images() {
        let html = r#"
<div class="row">
  <div class="col-4" id="content1">
    <ul class="nav"><li>Sidebar Tournament 1</li><li>Sidebar Tournament 2</li></ul>
  </div>
  <div class="col-8" id="content2">
    <div class="col-12 content" id="ContentArea">
      <h1><h1>Wijk aan Zee 2025</h1></h1>
      <p><img src="Mega Database 2026.html\"></p>
      <p>Winner report with <a href="javascript:CBLink(tag_game,Carlsen,Abdusattorov,Tata Steel,7)">Carlsen - Abdusattorov</a>.</p>
      <ul>
        <li>Round 7 decided first place.</li>
        <li>Crosstable: <a href="javascript:CBLink(tag_table,Tata Steel,Wijk aan Zee,2025)">Full Table</a></li>
      </ul>
    </div>
  </div>
</div>
"#;
        let doc = parse_guiding_html(html);
        let debug = format!("{:?}", doc.blocks);
        assert!(
            !debug.contains("Sidebar Tournament"),
            "sidebar leaked: {debug}"
        );
        assert!(
            !doc.blocks
                .iter()
                .any(|b| matches!(b, GuidingBlock::Image { .. })),
            "broken .html\\ image should be suppressed"
        );
        assert!(
            doc.blocks
                .iter()
                .any(|b| matches!(b, GuidingBlock::Heading(h) if h == "Wijk aan Zee 2025")),
            "expected main heading, got {debug}"
        );
        assert!(
            doc.blocks.iter().any(|b| match b {
                GuidingBlock::Paragraph(spans) => spans.iter().any(|s| matches!(
                    s,
                    GuidingSpan::Link {
                        target: CbLinkTarget::Game { white_last, round, .. },
                        ..
                    } if white_last == "Carlsen" && *round == Some(7)
                )),
                _ => false,
            }),
            "unquoted CBLink(tag_game,...) should parse: {debug}"
        );
        assert!(
            doc.blocks.iter().any(|b| match b {
                GuidingBlock::Paragraph(spans) => spans
                    .first()
                    .is_some_and(|s| matches!(s, GuidingSpan::Text(t) if t.starts_with("• "))),
                _ => false,
            }),
            "expected bullet list block: {debug}"
        );
    }
}
