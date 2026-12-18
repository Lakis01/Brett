//! Mega Database tournament index decoder (Backlog Task 4b).
//!
//! Slot 1 of the Mega Database is a text record whose `.2cbg` payload is an
//! HTML tournament index. Each entry is a `<li class="forclick">` title
//! followed by a `<ul>` block with `CBLink(tag_game_set,<slot>)` game links
//! (one per game; the singular `tag_game` is ignored) and a
//! `CBLink(tag_table,Event,Site,Year)` table link. Both single and double
//! quotes are accepted.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MegaTournamentEntry {
    pub title: String,
    pub event: Option<String>,
    pub site: Option<String>,
    pub year: Option<u32>,
    pub game_slots: Vec<u32>,
    pub text_slot: Option<u32>,
    pub text_title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MegaTournamentCategory {
    pub name: String,
    pub entries: Vec<MegaTournamentEntry>,
}

/// Parse the Mega tournament index HTML into categories of entries.
pub fn parse_mega_tournament_index(html: &str) -> Vec<MegaTournamentCategory> {
    let headings = collect_headings(html);
    let mut nested_ranges: Vec<(usize, usize, String)> = Vec::new();
    let mut categories: Vec<MegaTournamentCategory> = Vec::new();

    let mut search_from = 0usize;
    while let Some(entry_at) = find_forclick_li(html, search_from) {
        let (raw_title, li_end) = read_li_title(html, entry_at);
        let title = strip_tags(&raw_title);
        if let Some((ul_start, ul_end, ul_block)) = read_following_ul_range(html, li_end) {
            if find_forclick_li(ul_block, 0).is_some() {
                if !title.is_empty() {
                    nested_ranges.push((ul_start, ul_end, title));
                }
                search_from = li_end.max(entry_at + 1);
                continue;
            }
            let (game_slots, event, site, year, text_slot, text_title) = parse_ul_block(ul_block);
            if !title.is_empty()
                && (!game_slots.is_empty()
                    || event.is_some()
                    || text_slot.is_some()
                    || text_title.is_some())
            {
                let nested_cat: Vec<&str> = nested_ranges
                    .iter()
                    .filter(|(s, e, _)| entry_at >= *s && entry_at < *e)
                    .map(|(_, _, name)| name.as_str())
                    .collect();
                let category_name = if !nested_cat.is_empty() {
                    if nested_cat.len() >= 2 {
                        format!(
                            "{} · {}",
                            nested_cat[nested_cat.len() - 2],
                            nested_cat[nested_cat.len() - 1]
                        )
                    } else {
                        nested_cat[0].to_string()
                    }
                } else {
                    category_for(&headings, entry_at)
                        .unwrap_or("Tournaments")
                        .to_string()
                };
                let entry = MegaTournamentEntry {
                    title,
                    event,
                    site,
                    year,
                    game_slots,
                    text_slot,
                    text_title,
                };
                match categories.last_mut() {
                    Some(last) if last.name == category_name => last.entries.push(entry),
                    _ => categories.push(MegaTournamentCategory {
                        name: category_name,
                        entries: vec![entry],
                    }),
                }
            }
            search_from = ul_end.max(li_end).max(entry_at + 1);
        } else {
            search_from = li_end.max(entry_at + 1);
        }
    }

    categories
}

fn parse_ul_block(
    block: &str,
) -> (
    Vec<u32>,
    Option<String>,
    Option<String>,
    Option<u32>,
    Option<u32>,
    Option<String>,
) {
    let mut slots: Vec<u32> = Vec::new();
    let mut event: Option<String> = None;
    let mut site: Option<String> = None;
    let mut year: Option<u32> = None;
    let mut text_slot: Option<u32> = None;
    let mut text_title: Option<String> = None;

    let mut from = 0usize;
    while let Some(call) = block[from..].find("CBLink") {
        let base = from + call;
        let Some(open) = block[base..].find('(') else {
            break;
        };
        let mut pos = base + open + 1;
        let Some((tag, next)) = parse_cblink_arg(block, pos) else {
            from = pos;
            continue;
        };
        pos = next;
        match tag.as_str() {
            "tag_game_set" => {
                loop {
                    pos = skip_ws_comma(block, pos);
                    if block.get(pos..).is_none_or(|s| s.starts_with(')')) {
                        break;
                    }
                    let (num_text, consumed_until) = parse_number_or_arg(block, pos);
                    if num_text.is_empty() {
                        break;
                    }
                    if let Ok(slot) = num_text.parse::<u32>()
                        && !slots.contains(&slot)
                    {
                        slots.push(slot);
                    }
                    pos = consumed_until;
                    let rest = &block[pos..];
                    if rest.starts_with(')') {
                        break;
                    }
                    if rest.starts_with(',') {
                        pos += 1;
                    } else {
                        pos = skip_ws_comma(block, pos);
                        if block
                            .get(pos..)
                            .is_none_or(|s| !s.starts_with(')') && !s.starts_with(','))
                        {
                            break;
                        }
                    }
                }
                from = pos.min(block.len());
            }
            "tag_table" => {
                pos = skip_ws_comma(block, pos);
                if let Some((ev, n1)) = parse_cblink_arg(block, pos) {
                    pos = skip_ws_comma(block, n1);
                    let (si, n2) = parse_cblink_arg(block, pos).unwrap_or((String::new(), pos));
                    pos = skip_ws_comma(block, n2);
                    let (year_text, n3) = parse_number_or_arg(block, pos);
                    if let Some(ev_non) = non_empty(ev) {
                        event = Some(ev_non);
                    }
                    if let Some(si_non) = non_empty(si) {
                        site = Some(si_non);
                    }
                    if let Ok(y) = year_text.parse::<u32>() {
                        year = Some(y);
                    }
                    from = n3;
                    continue;
                }
                from = pos;
            }
            "tag_text" => {
                pos = skip_ws_comma(block, pos);
                if let Some((arg1, n1)) = parse_cblink_arg(block, pos) {
                    if let Ok(slot) = arg1.trim().parse::<u32>()
                        && slot > 0
                    {
                        text_slot = Some(slot);
                        from = n1;
                        continue;
                    }
                    if let Some(title_non) = non_empty(arg1) {
                        text_title = Some(title_non);
                    }
                    pos = skip_ws_comma(block, n1);
                    let (ev, n2) = parse_cblink_arg(block, pos).unwrap_or((String::new(), pos));
                    pos = skip_ws_comma(block, n2);
                    let (si, n3) = parse_cblink_arg(block, pos).unwrap_or((String::new(), pos));
                    pos = skip_ws_comma(block, n3);
                    let (yr, n4) = parse_number_or_arg(block, pos);
                    if event.is_none() {
                        event = non_empty(ev);
                    }
                    if site.is_none() {
                        site = non_empty(si);
                    }
                    if year.is_none() {
                        year = yr.parse::<u32>().ok();
                    }
                    from = n4;
                    continue;
                }
                from = pos;
            }
            _ => {
                // `tag_game` (singular) and anything else is ignored.
                from = pos;
            }
        }
    }

    (slots, event, site, year, text_slot, text_title)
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
    let value = text[start..pos].trim().to_string();
    Some((value, pos))
}

fn parse_number_or_arg(text: &str, mut pos: usize) -> (String, usize) {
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
        && let Some((value, next)) = parse_quoted(text, pos)
    {
        return (value, next);
    }
    let start = pos;
    while pos < bytes.len() && bytes[pos].is_ascii_digit() {
        pos += 1;
    }
    (text[start..pos].to_string(), pos)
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
    let value = text[start..pos].to_string();
    Some((value, pos + 1))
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

fn non_empty(value: String) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn collect_headings(html: &str) -> Vec<(usize, String)> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    for tag in ["h1", "h2", "h3", "h4"] {
        let open_pat = format!("<{tag}");
        let close = format!("</{tag}>");
        let mut from = 0usize;
        while let Some(start) = lower[from..].find(&open_pat) {
            let base = from + start;
            let after = lower.as_bytes().get(base + open_pat.len()).copied();
            if !matches!(
                after,
                Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/') | None
            ) {
                from = base + open_pat.len();
                continue;
            }
            let Some(title_start) = html[base..].find('>') else {
                break;
            };
            let content = base + title_start + 1;
            let Some(end_rel) = lower[content..].find(&close) else {
                break;
            };
            let name = strip_tags(&html[content..content + end_rel]);
            if !name.is_empty() {
                out.push((base, name));
            }
            from = content + end_rel + close.len();
        }
    }
    out.sort_by_key(|(pos, _)| *pos);
    out
}

fn category_for(headings: &[(usize, String)], entry_at: usize) -> Option<&str> {
    headings
        .iter()
        .rev()
        .find(|(pos, _)| *pos < entry_at)
        .map(|(_, name)| name.as_str())
}

fn find_forclick_li(html: &str, from: usize) -> Option<usize> {
    let lower = html.to_ascii_lowercase();
    let mut cursor = from;
    while let Some(rel) = lower[cursor..].find("<li") {
        let base = cursor + rel;
        let tag_end_rel = lower[base..].find('>')?;
        let tag = &lower[base..base + tag_end_rel];
        if tag.contains("forclick") {
            return Some(base);
        }
        cursor = base + tag_end_rel + 1;
    }
    None
}

fn read_li_title(html: &str, li_at: usize) -> (String, usize) {
    let lower = html.to_ascii_lowercase();
    let tag_end = html[li_at..]
        .find('>')
        .map(|i| li_at + i + 1)
        .unwrap_or(li_at);
    let close = lower[tag_end..].find("</li>").map(|i| tag_end + i);
    match close {
        Some(end) => (html[tag_end..end].to_string(), end + "</li>".len()),
        None => (html[tag_end..].to_string(), html.len()),
    }
}

fn read_following_ul_range(html: &str, from: usize) -> Option<(usize, usize, &str)> {
    let tail = html.get(from..)?;
    let lower = tail.to_ascii_lowercase();
    let mut scan = 0usize;
    while scan < lower.len() {
        let rest = &lower[scan..];
        let b = rest.as_bytes()[0];
        if b.is_ascii_whitespace() {
            scan += 1;
            continue;
        }
        if rest.starts_with("<ul") {
            let ul_base = from + scan;
            let tag_end = html[ul_base..].find('>')? + ul_base + 1;
            let close = find_matching_ul_close(html, tag_end);
            let slice = html.get(tag_end..close)?;
            let end = (close + "</ul>".len()).min(html.len());
            return Some((tag_end, end, slice));
        }
        break;
    }
    None
}

fn find_matching_ul_close(html: &str, content_start: usize) -> usize {
    let lower = html.to_ascii_lowercase();
    let mut depth = 1usize;
    let mut cursor = content_start;
    while cursor < lower.len() {
        let mut search = cursor;
        let next_open = loop {
            let Some(rel) = lower[search..].find("<ul") else {
                break None;
            };
            let abs = search + rel;
            let after = lower.as_bytes().get(abs + 3).copied();
            if after.is_none_or(|b| b == b'>' || b.is_ascii_whitespace() || b == b'/') {
                break Some(abs);
            }
            search = abs + 3;
        };
        let next_close = lower[cursor..].find("</ul>").map(|rel| cursor + rel);
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                depth += 1;
                cursor = o + 3;
            }
            (_, Some(c)) => {
                depth -= 1;
                if depth == 0 {
                    return c;
                }
                cursor = c + 5;
            }
            (_, None) => return html.len(),
        }
    }
    html.len()
}

fn strip_tags(raw: &str) -> String {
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
    let decoded = out
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cblink_game_sets_and_table_links_from_mega_html() {
        let html = r#"
<h2>World Championships</h2>
<li class="forclick">2024: Ding Liren - Gukesh (Singapore)</li>
<ul>
<li><a href="javascript:CBLink('tag_game_set',11300750)">Game 1</a></li>
<li><a href='javascript:CBLink("tag_game_set",11300751)'>Game 2</a></li>
<li><a href="javascript:CBLink('tag_game_set',11300752)">Game 3</a></li>
<li><a href='javascript:CBLink("tag_game",999)'>Single (ignored)</a></li>
<li><a href="javascript:CBLink('tag_table','World-ch Ding-Gukesh','Singapore',2024)">Table</a></li>
</ul>
"#;
        let cats = parse_mega_tournament_index(html);
        assert_eq!(cats.len(), 1, "expected one category, got {cats:?}");
        assert_eq!(cats[0].name, "World Championships");
        assert_eq!(cats[0].entries.len(), 1);
        let entry = &cats[0].entries[0];
        assert_eq!(entry.title, "2024: Ding Liren - Gukesh (Singapore)");
        assert_eq!(entry.event.as_deref(), Some("World-ch Ding-Gukesh"));
        assert_eq!(entry.site.as_deref(), Some("Singapore"));
        assert_eq!(entry.year, Some(2024));
        assert_eq!(entry.game_slots, vec![11300750, 11300751, 11300752]);
    }

    #[test]
    fn parses_double_quoted_table_links_and_ignores_singular_game_links() {
        let html = r#"
<li class='forclick'>Candidates 2024 (Toronto)</li>
<ul>
<li><a href='javascript:CBLink("tag_game_set",9001)'>G1</a></li>
<li><a href="javascript:CBLink('tag_game',9002)">Solo</a></li>
<li><a href='javascript:CBLink("tag_table","Candidates","Toronto","2024")'>Table</a></li>
</ul>
"#;
        let cats = parse_mega_tournament_index(html);
        assert_eq!(cats.len(), 1);
        assert_eq!(cats[0].name, "Tournaments");
        let entry = &cats[0].entries[0];
        assert_eq!(entry.game_slots, vec![9001]);
        assert_eq!(entry.event.as_deref(), Some("Candidates"));
        assert_eq!(entry.site.as_deref(), Some("Toronto"));
        assert_eq!(entry.year, Some(2024));
    }

    #[test]
    fn guiding_document_keeps_embedded_table_prose_and_images() {
        let html = r#"
<h2>Ostend 1907</h2>
<p>Final report with <a href="javascript:CBLink('tag_game_set',42)">Goetz - Janowski</a>.</p>
<table>
<tr><th></th><th>GOETZ</th><th>JANOWSKI</th></tr>
<tr><td>1</td><td>1</td><td>0</td></tr>
<tr><td>2</td><td>0</td><td>1</td></tr>
</table>
<p><img src="Mega Database 2026.html\8255890.jpg" alt="rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"></p>
<p><a href="javascript:CBLink('tag_table','Ostend','Ostend',1907)">Table</a>
<a href="javascript:CBLink('tag_text','Report','Ostend','Ostend',1907)">Report</a>
<a href="javascript:CBLink('tag_game','Goetz','Janowski','Ostend',3)">G3</a></p>
"#;
        let doc = crate::guiding::parse_guiding_html(html);
        assert!(
            doc.blocks.iter().any(|block| matches!(
                block,
                crate::guiding::GuidingBlock::Heading(heading) if heading.contains("Ostend")
            )),
            "expected a heading, got {:?}",
            doc.blocks
        );
        let rows: Vec<Vec<String>> = doc
            .blocks
            .iter()
            .find_map(|block| match block {
                crate::guiding::GuidingBlock::Table(rows) => Some(
                    rows.iter()
                        .map(|r| r.iter().map(|c| c.plain_text()).collect())
                        .collect(),
                ),
                _ => None,
            })
            .expect("expected an embedded table");
        let flat = rows.concat().join(" ");
        assert!(flat.contains("GOETZ"), "table must keep GOETZ row: {flat}");
        assert!(
            flat.contains("JANOWSKI"),
            "table must keep JANOWSKI row: {flat}"
        );
        let image = doc
            .blocks
            .iter()
            .find_map(|block| match block {
                crate::guiding::GuidingBlock::Image { src, alt_fen } => {
                    Some((src.clone(), alt_fen.clone()))
                }
                _ => None,
            })
            .expect("expected an inline image");
        assert_eq!(crate::guiding::image_basename(&image.0), "8255890.jpg");
        assert_eq!(
            image.1.as_deref(),
            Some("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
        );
        let mut saw_set = false;
        let mut saw_table = false;
        let mut saw_text = false;
        let mut saw_game = false;
        for block in &doc.blocks {
            let crate::guiding::GuidingBlock::Paragraph(spans) = block else {
                continue;
            };
            for span in spans {
                match span {
                    crate::guiding::GuidingSpan::Link { target, .. } => match target {
                        crate::guiding::CbLinkTarget::GameSet(slots) => {
                            assert_eq!(*slots, vec![42]);
                            saw_set = true;
                        }
                        crate::guiding::CbLinkTarget::Table { event, site, year } => {
                            assert_eq!(event, "Ostend");
                            assert_eq!(site, "Ostend");
                            assert_eq!(*year, Some(1907));
                            saw_table = true;
                        }
                        crate::guiding::CbLinkTarget::Text { title, .. } => {
                            assert_eq!(title, "Report");
                            saw_text = true;
                        }
                        crate::guiding::CbLinkTarget::Game {
                            white_last, round, ..
                        } => {
                            assert_eq!(white_last, "Goetz");
                            assert_eq!(*round, Some(3));
                            saw_game = true;
                        }
                    },
                    crate::guiding::GuidingSpan::Text(_) => {}
                }
            }
        }
        assert!(
            saw_set && saw_table && saw_text && saw_game,
            "all CBLink kinds must parse"
        );
    }

    #[test]
    fn two_lid_text_title_decodes_single_string_block() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!(
            "brett-2cbh-title-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("titles.2lid");
        let mut bytes = vec![0u8; 0xB8 + 7 * 0x108A + 0xE82 + 64];
        // Minimal name header so NameBase uses default offsets.
        bytes[0..4].copy_from_slice(&0u32.to_be_bytes());
        bytes[4..8].copy_from_slice(&0u32.to_be_bytes());
        let id = 7u32;
        let base = 0xB8 + id as usize * 0x108A + 0xE82;
        let title = "Ostend 1907 Report";
        bytes[base..base + 4].copy_from_slice(&(title.len() as u32).to_le_bytes());
        bytes[base + 4..base + 4 + title.len()].copy_from_slice(title.as_bytes());
        {
            let mut file = std::fs::File::create(&path).unwrap();
            file.write_all(&bytes).unwrap();
        }
        let lid = crate::twocbh::NameBase::open(&path).unwrap();
        assert_eq!(lid.text_title(id), title);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_uppercase_headings_multi_slot_game_set_and_text_slot() {
        let html = r#"
<H2 CLASS="cat">Super Tournaments</H2>
<LI class="forclick">Wijk aan Zee 2025</LI>
<UL>
  <li><a href="javascript:CBLink('tag_game_set',101,102,103)">Games</a></li>
  <li><a href="javascript:CBLink('tag_text',55)">Report</a></li>
</UL>
"#;
        let cats = parse_mega_tournament_index(html);
        assert_eq!(cats.len(), 1);
        assert_eq!(cats[0].name, "Super Tournaments");
        assert_eq!(cats[0].entries.len(), 1);
        assert_eq!(cats[0].entries[0].game_slots, vec![101, 102, 103]);
        assert_eq!(cats[0].entries[0].text_slot, Some(55));
    }

    #[test]
    fn parses_mega_2026_nested_forclick_and_unquoted_cblink() {
        let html = r#"
<ul>
  <li class="forclick">World Championships</li>
  <ul class="sub">
    <li class="forclick">2024: Ding Liren - Gukesh</li>
    <ul class="sub2">
      <li><a href="javascript:CBLink(tag_game_set,11300750,11300751)">Games</a></li>
      <li><a href="javascript:CBLink(tag_table,World-ch Ding-Gukesh,Singapore,2024)">Crosstable</a></li>
      <li><a href="javascript:CBLink(tag_text,World Chess Championship 2024,World-ch Ding-Gukesh,Singapore,2024)">Report</a></li>
    </ul>
  </ul>
</ul>
"#;
        let cats = parse_mega_tournament_index(html);
        assert_eq!(cats.len(), 1);
        assert_eq!(cats[0].name, "World Championships");
        assert_eq!(cats[0].entries.len(), 1);
        let e = &cats[0].entries[0];
        assert_eq!(e.title, "2024: Ding Liren - Gukesh");
        assert_eq!(e.game_slots, vec![11300750, 11300751]);
        assert_eq!(e.event.as_deref(), Some("World-ch Ding-Gukesh"));
        assert_eq!(e.site.as_deref(), Some("Singapore"));
        assert_eq!(e.year, Some(2024));
        assert_eq!(
            e.text_title.as_deref(),
            Some("World Chess Championship 2024")
        );
    }
}
