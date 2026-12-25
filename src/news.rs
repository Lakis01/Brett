//! Public chess news RSS 2.0 / Atom roundup fetcher and parser.
//!
//! Fetches public chess journalism and official announcements using `ureq`
//! with short timeouts and per-feed error isolation so one slow feed never
//! blocks the others.

use std::io::Read as _;
use std::time::Duration;

const USER_AGENT: &str = "Brett/0.3 (https://github.com/Lakis01/Brett)";
const FEED_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_FEED_BYTES: u64 = 512 * 1024;
const MAX_ITEMS_PER_FEED: usize = 8;

/// Built-in public chess news feeds.
pub const DEFAULT_FEEDS: &[(&str, &str)] = &[
    ("Lichess Blog", "https://lichess.org/blog.atom"),
    ("FIDE News", "https://www.fide.com/feed/"),
    ("ChessBase", "https://en.chessbase.com/feed"),
    ("TWIC", "https://theweekinchess.com/twic-rss-feeds"),
];

/// A single headline parsed from an RSS 2.0 or Atom feed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewsItem {
    pub source: String,
    pub title: String,
    pub url: String,
    pub published: Option<String>,
    pub summary: Option<String>,
    /// Monotonic sort key (approximate Unix timestamp seconds; higher = newer).
    pub sort_key: i64,
}

/// Fetch news items from all [`DEFAULT_FEEDS`], isolating individual feed errors.
/// Returns `(sorted_items, errors)`.
pub fn fetch_all_news() -> (Vec<NewsItem>, Vec<String>) {
    let handles: Vec<_> = DEFAULT_FEEDS
        .iter()
        .map(|&(source, url)| {
            let src = source.to_string();
            let u = url.to_string();
            std::thread::spawn(move || fetch_feed(&src, &u).map_err(|e| format!("{src}: {e}")))
        })
        .collect();

    let mut items = Vec::new();
    let mut errors = Vec::new();
    for handle in handles {
        match handle.join() {
            Ok(Ok(mut feed_items)) => items.append(&mut feed_items),
            Ok(Err(err)) => errors.push(err),
            Err(_) => errors.push("feed worker panicked".to_string()),
        }
    }
    items.sort_by(|a, b| {
        b.sort_key
            .cmp(&a.sort_key)
            .then_with(|| a.title.cmp(&b.title))
    });
    (items, errors)
}

fn fetch_feed(source: &str, url: &str) -> Result<Vec<NewsItem>, String> {
    let agent = ureq::AgentBuilder::new()
        .user_agent(USER_AGENT)
        .timeout_connect(FEED_TIMEOUT)
        .timeout_read(FEED_TIMEOUT)
        .build();
    let resp = agent
        .get(url)
        .set(
            "Accept",
            "application/atom+xml, application/rss+xml, application/xml, text/xml;q=0.9, */*;q=0.5",
        )
        .call()
        .map_err(|e| e.to_string())?;
    let mut body = String::new();
    resp.into_reader()
        .take(MAX_FEED_BYTES)
        .read_to_string(&mut body)
        .map_err(|e| e.to_string())?;
    Ok(parse_feed(source, &body))
}

/// Parse either an RSS 2.0 (`<item>`) or Atom (`<entry>`) XML document.
#[must_use]
pub fn parse_feed(source: &str, xml: &str) -> Vec<NewsItem> {
    let mut items = parse_rss_items(source, xml);
    if items.is_empty() {
        items = parse_atom_entries(source, xml);
    }
    items.truncate(MAX_ITEMS_PER_FEED);
    items
}

fn parse_rss_items(source: &str, xml: &str) -> Vec<NewsItem> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(block) = next_tag_block(&mut rest, "item") {
        let title = extract_tag_text(block, "title")
            .map(|s| clean_plain_text(&s))
            .unwrap_or_default();
        let url = extract_tag_text(block, "link")
            .or_else(|| extract_tag_attr(block, "link", "href"))
            .map(|s| decode_entities(s.trim()))
            .unwrap_or_default();
        if title.is_empty() || !is_safe_http_url(&url) {
            continue;
        }
        let published_raw =
            extract_tag_text(block, "pubDate").or_else(|| extract_tag_text(block, "dc:date"));
        let (published, sort_key) = parse_date_and_key(published_raw.as_deref());
        let summary = extract_tag_text(block, "description")
            .map(|s| clean_snippet(&s, 200))
            .filter(|s| !s.is_empty());
        out.push(NewsItem {
            source: source.to_string(),
            title,
            url,
            published,
            summary,
            sort_key,
        });
    }
    out
}

fn parse_atom_entries(source: &str, xml: &str) -> Vec<NewsItem> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(block) = next_tag_block(&mut rest, "entry") {
        let title = extract_tag_text(block, "title")
            .map(|s| clean_plain_text(&s))
            .unwrap_or_default();
        let url = extract_atom_link(block)
            .map(|s| decode_entities(s.trim()))
            .unwrap_or_default();
        if title.is_empty() || !is_safe_http_url(&url) {
            continue;
        }
        let published_raw =
            extract_tag_text(block, "published").or_else(|| extract_tag_text(block, "updated"));
        let (published, sort_key) = parse_date_and_key(published_raw.as_deref());
        let summary = extract_tag_text(block, "summary")
            .or_else(|| extract_tag_text(block, "content"))
            .map(|s| clean_snippet(&s, 200))
            .filter(|s| !s.is_empty());
        out.push(NewsItem {
            source: source.to_string(),
            title,
            url,
            published,
            summary,
            sort_key,
        });
    }
    out
}

fn is_safe_http_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

fn next_tag_block<'a>(rest: &mut &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    loop {
        let idx = rest.find(&open)?;
        let after = &rest[idx + open.len()..];
        let next_ch = after.chars().next()?;
        if !matches!(next_ch, '>' | ' ' | '\t' | '\n' | '\r') {
            *rest = after;
            continue;
        }
        let gt = after.find('>')?;
        let inner_start = &after[gt + 1..];
        let end = inner_start.find(&close)?;
        let block = &inner_start[..end];
        *rest = &inner_start[end + close.len()..];
        return Some(block);
    }
}

fn extract_tag_text(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut cursor = block;
    while let Some(idx) = cursor.find(&open) {
        let after = &cursor[idx + open.len()..];
        let next_ch = after.chars().next()?;
        if next_ch == '/' {
            cursor = after;
            continue;
        }
        if !matches!(next_ch, '>' | ' ' | '\t' | '\n' | '\r') {
            cursor = after;
            continue;
        }
        let gt = after.find('>')?;
        if after[..gt].trim_end().ends_with('/') {
            cursor = &after[gt + 1..];
            continue;
        }
        let inner = &after[gt + 1..];
        let end = inner.find(&close)?;
        let raw = inner[..end].trim();
        return Some(strip_cdata(raw).to_string());
    }
    None
}

fn extract_atom_link(block: &str) -> Option<String> {
    let mut cursor = block;
    let mut fallback: Option<String> = None;
    while let Some(idx) = cursor.find("<link") {
        let after = &cursor[idx + 5..];
        let next_ch = after.chars().next()?;
        if !matches!(next_ch, '>' | ' ' | '\t' | '\n' | '\r' | '/') {
            cursor = after;
            continue;
        }
        let gt = after.find('>')?;
        let attrs = &after[..gt];
        if let Some(href) = find_attr_value(attrs, "href") {
            let rel = find_attr_value(attrs, "rel").unwrap_or_else(|| "alternate".to_string());
            if rel.eq_ignore_ascii_case("alternate") {
                return Some(href);
            }
            if fallback.is_none() {
                fallback = Some(href);
            }
        }
        cursor = &after[gt + 1..];
    }
    fallback.or_else(|| extract_tag_text(block, "link"))
}

fn extract_tag_attr(block: &str, tag: &str, attr: &str) -> Option<String> {
    let open = format!("<{tag}");
    let mut cursor = block;
    while let Some(idx) = cursor.find(&open) {
        let after = &cursor[idx + open.len()..];
        let gt = after.find('>')?;
        if let Some(val) = find_attr_value(&after[..gt], attr) {
            return Some(val);
        }
        cursor = &after[gt + 1..];
    }
    None
}

fn find_attr_value(attrs: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=");
    let lower = attrs.to_ascii_lowercase();
    let idx = lower.find(&needle)?;
    let val_start = attrs[idx + needle.len()..].trim_start();
    let quote = val_start.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let inner = &val_start[1..];
    let end = inner.find(quote)?;
    Some(inner[..end].to_string())
}

fn strip_cdata(s: &str) -> &str {
    let trimmed = s.trim();
    if let Some(rest) = trimmed.strip_prefix("<![CDATA[")
        && let Some(inner) = rest.strip_suffix("]]>")
    {
        return inner.trim();
    }
    trimmed
}

fn strip_html_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn decode_entities(s: &str) -> String {
    let mut out = s
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&ndash;", "–")
        .replace("&mdash;", "—")
        .replace("&rsquo;", "’")
        .replace("&lsquo;", "‘")
        .replace("&rdquo;", "”")
        .replace("&ldquo;", "“");
    // Decode simple numeric entities like `&#8217;` or `&#x2019;`.
    let mut result = String::with_capacity(out.len());
    let mut cursor = out.as_str();
    while let Some(amp) = cursor.find("&#") {
        result.push_str(&cursor[..amp]);
        let after = &cursor[amp + 2..];
        if let Some(semi) = after.find(';')
            && semi <= 8
        {
            let code_str = &after[..semi];
            let parsed = if let Some(hex) = code_str.strip_prefix(['x', 'X']) {
                u32::from_str_radix(hex, 16).ok()
            } else {
                code_str.parse::<u32>().ok()
            };
            if let Some(ch) = parsed.and_then(char::from_u32) {
                result.push(ch);
                cursor = &after[semi + 1..];
                continue;
            }
        }
        result.push_str("&#");
        cursor = after;
    }
    result.push_str(cursor);
    out = result;
    out
}

fn clean_plain_text(raw: &str) -> String {
    let stripped = strip_cdata(raw);
    let unescaped = decode_entities(stripped);
    let no_tags = strip_html_tags(&unescaped);
    decode_entities(&no_tags)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn clean_snippet(raw: &str, max_chars: usize) -> String {
    let plain = clean_plain_text(raw);
    if plain.chars().count() <= max_chars {
        return plain;
    }
    let clipped: String = plain.chars().take(max_chars).collect();
    format!("{}…", clipped.trim_end())
}

fn month_num(tok: &str) -> Option<u32> {
    match tok.to_ascii_lowercase().get(..3)? {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parse ISO-8601 (`2026-12-24T12:34:56Z`) or RFC-2822 (`Thu, 24 Dec 2026 12:34:56 GMT`)
/// into a display date (`YYYY-MM-DD`) and approximate epoch seconds sort key.
fn parse_date_and_key(raw: Option<&str>) -> (Option<String>, i64) {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return (None, 0);
    };
    // ISO-8601
    if s.len() >= 10
        && s.as_bytes().get(4) == Some(&b'-')
        && s.as_bytes().get(7) == Some(&b'-')
        && let (Ok(y), Ok(m), Ok(d)) = (
            s[0..4].parse::<i64>(),
            s[5..7].parse::<u32>(),
            s[8..10].parse::<u32>(),
        )
        && (1..=12).contains(&m)
        && (1..=31).contains(&d)
    {
        let (hh, mm) = if s.len() >= 16 && s.as_bytes().get(13) == Some(&b':') {
            (
                s[11..13].parse::<i64>().unwrap_or(0),
                s[14..16].parse::<i64>().unwrap_or(0),
            )
        } else {
            (0, 0)
        };
        let key = days_from_civil(y, m, d) * 86_400 + hh * 3600 + mm * 60;
        return (Some(format!("{y:04}-{m:02}-{d:02}")), key);
    }
    // RFC-2822: optional "Day, " then "DD Mon YYYY HH:MM:SS ..."
    let body = s.split_once(',').map_or(s, |(_, r)| r).trim();
    let mut parts = body.split_whitespace();
    if let (Some(d_s), Some(m_s), Some(y_s)) = (parts.next(), parts.next(), parts.next())
        && let (Ok(d), Some(m), Ok(y)) = (d_s.parse::<u32>(), month_num(m_s), y_s.parse::<i64>())
        && (1..=12).contains(&m)
        && (1..=31).contains(&d)
    {
        let (hh, mm) = parts
            .next()
            .and_then(|t| t.split_once(':'))
            .map_or((0, 0), |(h, rest)| {
                let min_s = rest.split(':').next().unwrap_or("0");
                (
                    h.parse::<i64>().unwrap_or(0),
                    min_s.parse::<i64>().unwrap_or(0),
                )
            });
        let key = days_from_civil(y, m, d) * 86_400 + hh * 3600 + mm * 60;
        return (Some(format!("{y:04}-{m:02}-{d:02}")), key);
    }
    (Some(s.to_string()), 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rss2_with_cdata_and_entities() {
        let xml = r#"<?xml version="1.0"?>
        <rss version="2.0"><channel><title>Test</title>
        <item>
          <title><![CDATA[Carlsen &amp; Gukesh Lead &#8212; Round 5]]></title>
          <link>https://en.chessbase.com/post/carlsen-gukesh</link>
          <pubDate>Thu, 24 Dec 2026 14:30:00 +0000</pubDate>
          <description><![CDATA[<p>A dramatic round with <b>sharp</b> tactics.</p>]]></description>
        </item>
        </channel></rss>"#;
        let items = parse_feed("ChessBase", xml);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].source, "ChessBase");
        assert_eq!(items[0].title, "Carlsen & Gukesh Lead — Round 5");
        assert_eq!(items[0].url, "https://en.chessbase.com/post/carlsen-gukesh");
        assert_eq!(items[0].published.as_deref(), Some("2026-12-24"));
        assert_eq!(
            items[0].summary.as_deref(),
            Some("A dramatic round with sharp tactics.")
        );
        assert!(items[0].sort_key > 0);
    }

    #[test]
    fn parses_atom_entries_with_alternate_link_and_ignores_unsafe_urls() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <entry>
            <title>Lichess &lt;Spring&gt; Update</title>
            <link rel="enclosure" href="https://lichess.org/file.bin" />
            <link rel="alternate" href="https://lichess.org/blog/spring" />
            <published>2026-12-20T09:15:00Z</published>
            <summary>New puzzle features released.</summary>
          </entry>
          <entry>
            <title>Bad Entry</title>
            <link rel="alternate" href="javascript:alert(1)" />
          </entry>
        </feed>"#;
        let items = parse_feed("Lichess Blog", xml);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Lichess Update");
        assert_eq!(items[0].url, "https://lichess.org/blog/spring");
        assert_eq!(items[0].published.as_deref(), Some("2026-12-20"));
    }

    #[test]
    fn handles_malformed_xml_gracefully() {
        assert!(parse_feed("Broken", "<rss><item><title>unterminated").is_empty());
        assert!(parse_feed("Empty", "").is_empty());
    }
}
