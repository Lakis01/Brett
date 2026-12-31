//! Live Lichess broadcasts & server games + Chess.com live streamers,
//! leaderboards, player metadata, avatars, titles, and clock extraction.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead as _, BufReader, Read as _};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::chess::{CastlingMode, Chess, Color, Fen, Position, SanPlus, UciMove};
use crate::country;
use crate::domain::{Clock, Game, Node, Ply, parse_pgn};
use crate::league_import::LichessBroadcastRound;
use crate::titles::{self, PlayerTitle};

const USER_AGENT: &str = "Brett/0.3 (https://github.com/brett-chess/brett)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveSource {
    LichessBroadcast,
    LichessServer,
    ChessComLive,
    ChessComEvent,
}

impl LiveSource {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::LichessBroadcast => "Lichess Broadcast",
            Self::LichessServer => "Lichess Live",
            Self::ChessComLive => "Chess.com Live",
            Self::ChessComEvent => "Chess.com Event",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LivePlayerInfo {
    pub name: String,
    pub real_name: Option<String>,
    pub title: Option<PlayerTitle>,
    pub rating: Option<u32>,
    pub fide_id: Option<u64>,
    pub country_code: Option<String>,
    pub flair: Option<String>,
    pub avatar_url: Option<String>,
    pub twitch_url: Option<String>,
    pub clock: Option<Clock>,
}

#[derive(Clone, Debug)]
pub struct LiveBroadcastSummary {
    pub tour_id: String,
    pub tour_name: String,
    pub round_id: String,
    pub round_name: String,
    pub ongoing: bool,
    pub finished: bool,
    pub is_past: bool,
    pub starts_at_ms: Option<i64>,
    pub starts_after_previous: bool,
    pub is_upcoming: bool,
    pub url: String,
    pub rounds: Vec<LichessBroadcastRound>,
    pub format: Option<String>,
    pub time_control: Option<String>,
    pub fide_tc: Option<String>,
    pub location: Option<String>,
    pub players: Option<String>,
    pub tier: Option<u8>,
    pub description: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Clone, Debug)]
pub enum LiveStreamUpdate {
    Snapshot {
        entry: LiveGameEntry,
        initial_centis: Option<u64>,
        increment_centis: u64,
        white_centis: Option<u64>,
        black_centis: Option<u64>,
        ongoing: bool,
    },
    Rematch(String),
    Error(String),
}

/// Return `true` when `raw` represents standard chess or Chess960 supported by Brett.
#[must_use]
pub fn is_supported_standard_variant(raw: &str) -> bool {
    let v = raw.trim().to_ascii_lowercase();
    v.is_empty()
        || matches!(
            v.as_str(),
            "standard"
                | "chess"
                | "normal"
                | "classical"
                | "classic"
                | "fromposition"
                | "from position"
                | "chess960"
                | "fischerandom"
        )
}

#[derive(Clone, Debug)]
pub struct LiveGameEntry {
    pub id: String,
    pub source: LiveSource,
    pub event: String,
    pub url: String,
    pub tour_id: Option<String>,
    pub white: LivePlayerInfo,
    pub black: LivePlayerInfo,
    pub time_control: String,
    pub board_number: Option<u32>,
    pub ongoing: bool,
    pub status_text: String,
    pub pgn_round_id: Option<String>,
    pub refresh_target: Option<LiveRefreshTarget>,
    pub think_time_secs: Option<u64>,
    pub initial_centis: Option<u64>,
    pub increment_centis: Option<u64>,
    pub game: Option<Game>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BroadcastGameOverlay {
    pub id: String,
    pub white_name: String,
    pub black_name: String,
    pub white_clock_centis: Option<u64>,
    pub black_clock_centis: Option<u64>,
    pub white_fed: Option<String>,
    pub black_fed: Option<String>,
    pub white_title: Option<PlayerTitle>,
    pub black_title: Option<PlayerTitle>,
    pub white_rating: Option<u32>,
    pub black_rating: Option<u32>,
    pub white_fide_id: Option<u64>,
    pub black_fide_id: Option<u64>,
    pub white_avatar_url: Option<String>,
    pub black_avatar_url: Option<String>,
    pub think_time_secs: Option<u64>,
    pub status: Option<String>,
    pub ongoing: bool,
    pub finished: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveRefreshTarget {
    LichessGameId(String),
    LichessBroadcastRound { round_id: String, game_key: String },
    ChessComPlayer(String),
}

fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(12))
        .build()
}

fn get_json(url: &str, token: Option<&str>) -> Result<Value> {
    let agent = http_agent();
    let call_with = |tok: Option<&str>| {
        let mut req = agent
            .get(url)
            .set("User-Agent", USER_AGENT)
            .set("Accept", "application/json")
            .set("Accept-Language", "en-US,en;q=0.9");
        if let Some(t) = tok.map(str::trim).filter(|s| !s.is_empty()) {
            req = req.set("Authorization", &format!("Bearer {t}"));
        }
        req.call()
    };
    let resp = match call_with(token) {
        Ok(r) => r,
        Err(ureq::Error::Status(401 | 403, _)) if token.is_some_and(|s| !s.trim().is_empty()) => {
            call_with(None).with_context(|| format!("GET {url}"))?
        }
        Err(err) => return Err(err).with_context(|| format!("GET {url}")),
    };
    let text = resp
        .into_string()
        .with_context(|| format!("reading {url}"))?;
    serde_json::from_str(&text).with_context(|| format!("parsing JSON from {url}"))
}

fn get_text(url: &str, accept: &str, token: Option<&str>) -> Result<String> {
    let agent = http_agent();
    let call_with = |tok: Option<&str>| {
        let mut req = agent
            .get(url)
            .set("User-Agent", USER_AGENT)
            .set("Accept", accept)
            .set("Accept-Language", "en-US,en;q=0.9");
        if let Some(t) = tok.map(str::trim).filter(|s| !s.is_empty()) {
            req = req.set("Authorization", &format!("Bearer {t}"));
        }
        req.call()
    };
    let resp = match call_with(token) {
        Ok(r) => r,
        Err(ureq::Error::Status(401 | 403, _)) if token.is_some_and(|s| !s.trim().is_empty()) => {
            call_with(None).with_context(|| format!("GET {url}"))?
        }
        Err(err) => return Err(err).with_context(|| format!("GET {url}")),
    };
    resp.into_string().with_context(|| format!("reading {url}"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TimeUnit {
    Minutes,
    Seconds,
    Unspecified,
}

fn time_control_number_and_unit(component: &str) -> Option<(u64, TimeUnit)> {
    let component = component.trim();
    let tail = component
        .split_once('/')
        .filter(|(before, _)| {
            before.contains('\'')
                || before.to_ascii_lowercase().contains("min")
                || before.to_ascii_lowercase().contains('m')
        })
        .map_or_else(
            || component.rsplit('/').next().unwrap_or(component).trim(),
            |(before, _)| before.trim(),
        );
    let start = tail.find(|c: char| c.is_ascii_digit())?;
    let digits: String = tail[start..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let value = digits.parse::<u64>().ok()?;
    let suffix = tail[start + digits.len()..].to_ascii_lowercase();
    let unit = if suffix.contains("sec")
        || suffix.contains("''")
        || suffix.contains('"')
        || suffix.contains('″')
        || suffix.contains('s')
    {
        TimeUnit::Seconds
    } else if has_hour_suffix(&tail[start..]) {
        // Handled explicitly in parse_time_control / parse_initial_time_centis
        TimeUnit::Unspecified
    } else if suffix.contains("min")
        || suffix.contains('\'')
        || suffix.contains('′')
        || suffix.contains('m')
    {
        TimeUnit::Minutes
    } else {
        TimeUnit::Unspecified
    };
    Some((value, unit))
}

fn first_time_control_stage(tc: &str) -> &str {
    tc.split([':', ',']).next().unwrap_or(tc).trim()
}

fn time_control_base_component(tc: &str) -> &str {
    first_time_control_stage(tc)
        .split('+')
        .next()
        .unwrap_or(tc)
        .trim()
}

/// One stage in a classical or multi-stage time control (e.g. `40/90'` or `30'`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeControlStage {
    /// Number of moves required in this stage (`None` for sudden-death / final stage).
    pub moves: Option<u32>,
    /// Time allocated for this stage in seconds.
    pub time_secs: u64,
}

/// Structured time control supporting single-stage and multi-stage (move 40/60) formats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedTimeControl {
    pub stages: Vec<TimeControlStage>,
    /// Increment per move in seconds, when specified and non-zero (or `Some(0)` if explicit).
    pub increment_secs: Option<u64>,
}

fn format_duration_compact(secs: u64) -> String {
    if secs >= 60 && secs.is_multiple_of(60) {
        format!("{}'", secs / 60)
    } else if secs >= 60 {
        format!("{}'{:02}\"", secs / 60, secs % 60)
    } else {
        format!("{secs}\"")
    }
}

impl ParsedTimeControl {
    #[must_use]
    pub fn initial_centis(&self) -> Option<u64> {
        self.stages
            .first()
            .map(|s| s.time_secs.saturating_mul(100))
            .filter(|&c| c > 0)
    }

    #[must_use]
    pub fn increment_centis(&self) -> Option<u64> {
        self.increment_secs.map(|s| s.saturating_mul(100))
    }

    /// Format compactly using minute/second quote notation, e.g. `45' + 30"`,
    /// `90' + 30"`, `40/90' + 30' + 30"`, `5'`, `3' + 2"`.
    #[must_use]
    pub fn format_compact(&self) -> String {
        let mut parts: Vec<String> = self
            .stages
            .iter()
            .map(|st| {
                let dur = format_duration_compact(st.time_secs);
                match st.moves {
                    Some(m) => format!("{m}/{dur}"),
                    None => dur,
                }
            })
            .collect();
        if let Some(inc) = self.increment_secs
            && inc > 0
        {
            parts.push(format!("{inc}\""));
        }
        parts.join(" + ")
    }

    /// Return `(target_move_boundary, bonus_secs)` for the next upcoming stage bonus
    /// after `current_full_move` (e.g. move 40 or move 60).
    #[must_use]
    pub fn next_bonus_after_move(&self, current_full_move: u32) -> Option<(u32, u64)> {
        if self.stages.len() < 2 {
            return None;
        }
        let mut boundary = 0u32;
        for pair in self.stages.windows(2) {
            let moves = pair[0].moves?;
            boundary = boundary.saturating_add(moves);
            if current_full_move <= boundary {
                return Some((boundary, pair[1].time_secs));
            }
        }
        None
    }
}

fn leading_u64(s: &str) -> Option<(u64, &str)> {
    let s = s.trim_start();
    let len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if len == 0 {
        return None;
    }
    let val = s[..len].parse::<u64>().ok()?;
    Some((val, &s[len..]))
}

fn parse_unit_prefix(rest: &str) -> (TimeUnit, &str) {
    let trimmed = rest.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    for (pat, unit) in [
        ("minutes", TimeUnit::Minutes),
        ("minute", TimeUnit::Minutes),
        ("mins", TimeUnit::Minutes),
        ("min", TimeUnit::Minutes),
        ("seconds", TimeUnit::Seconds),
        ("second", TimeUnit::Seconds),
        ("secs", TimeUnit::Seconds),
        ("sec", TimeUnit::Seconds),
        ("''", TimeUnit::Seconds),
        ("″", TimeUnit::Seconds),
        ("'", TimeUnit::Minutes),
        ("′", TimeUnit::Minutes),
        ("\"", TimeUnit::Seconds),
    ] {
        if lower.starts_with(pat) {
            return (unit, &trimmed[pat.len()..]);
        }
    }
    // Single-letter 'm' / 's' only when not starting a longer word like "moves"
    if let Some(first) = lower.as_bytes().first().copied() {
        let next = lower.as_bytes().get(1).copied();
        let word_end = next.is_none_or(|b| !b.is_ascii_alphabetic());
        if word_end {
            if first == b'm' {
                return (TimeUnit::Minutes, &trimmed[1..]);
            }
            if first == b's' {
                return (TimeUnit::Seconds, &trimmed[1..]);
            }
        }
    }
    (TimeUnit::Unspecified, trimmed)
}

fn parse_hm_or_unit_secs(text: &str, default_unit: TimeUnit) -> Option<(u64, TimeUnit)> {
    let t = text.trim();
    let (v1, rest) = leading_u64(t)?;
    let rest_trim = rest.trim_start();
    let lower = rest_trim.to_ascii_lowercase();
    // Handle `1h30` / `1h 30m` / `1 hr 30 min`
    for h_pat in ["hours", "hour", "hrs", "hr", "h"] {
        if let Some(after_h) = lower.strip_prefix(h_pat)
            && after_h
                .as_bytes()
                .first()
                .is_none_or(|b| !b.is_ascii_alphabetic())
        {
            let mins = leading_u64(after_h).map_or(0, |(m, _)| m);
            return Some((
                v1.saturating_mul(3600)
                    .saturating_add(mins.saturating_mul(60)),
                TimeUnit::Minutes,
            ));
        }
    }
    let (unit, _) = parse_unit_prefix(rest_trim);
    let effective = if unit == TimeUnit::Unspecified {
        default_unit
    } else {
        unit
    };
    let secs = match effective {
        TimeUnit::Minutes => v1.saturating_mul(60),
        TimeUnit::Seconds | TimeUnit::Unspecified => v1,
    };
    Some((secs, unit))
}

fn has_hour_suffix(text: &str) -> bool {
    let Some((_, after)) = leading_u64(text) else {
        return false;
    };
    let lower = after.trim_start().to_ascii_lowercase();
    for pat in ["hours", "hour", "hrs", "hr", "h"] {
        if let Some(rest) = lower.strip_prefix(pat) {
            let next = rest.as_bytes().first().copied();
            if next.is_none_or(|b| !b.is_ascii_alphabetic()) {
                return true;
            }
        }
    }
    false
}

fn parse_moves_in_clause(s: &str) -> Option<(u32, u64, &str)> {
    // e.g. "40 moves in 90 min ..." or "40 moves in 2 hours ..."
    let (moves, rest) = leading_u64(s)?;
    let rest = rest.trim_start();
    let lower = rest.to_ascii_lowercase();
    let after_moves = lower
        .strip_prefix("moves")
        .or_else(|| lower.strip_prefix("move"))
        .map(|a| &rest[rest.len() - a.len()..])?
        .trim_start();
    let lower2 = after_moves.to_ascii_lowercase();
    let after_in = lower2
        .strip_prefix("in")
        .map(|a| &after_moves[after_moves.len() - a.len()..])?
        .trim_start();
    let (time_val, after_num) = leading_u64(after_in)?;
    if has_hour_suffix(after_in)
        && let Some((secs, _)) = parse_hm_or_unit_secs(after_in, TimeUnit::Minutes)
    {
        let mut rem = after_num.trim_start();
        let rl = rem.to_ascii_lowercase();
        for pat in ["hours", "hour", "hrs", "hr", "h"] {
            if let Some(r) = rl.strip_prefix(pat) {
                rem = &rem[rem.len() - r.len()..];
                break;
            }
        }
        return Some((moves as u32, secs, rem));
    }
    let (unit, rem) = parse_unit_prefix(after_num);
    let secs = match unit {
        TimeUnit::Seconds => time_val,
        TimeUnit::Minutes | TimeUnit::Unspecified => time_val.saturating_mul(60),
    };
    Some((moves as u32, secs, rem))
}

fn parse_pgn_colon_tc(raw: &str) -> Option<ParsedTimeControl> {
    if !raw.contains(':') {
        return None;
    }
    let mut stages = Vec::new();
    let mut increment_secs: Option<u64> = None;
    for part in raw.split(':').map(str::trim).filter(|s| !s.is_empty()) {
        if part == "-" || part == "?" {
            continue;
        }
        let (moves, body) = if let Some((left, right)) = part.split_once('/') {
            let m = left.trim().parse::<u32>().ok()?;
            (Some(m), right.trim())
        } else {
            (None, part)
        };
        let (base_str, inc_str) = body
            .split_once('+')
            .map_or((body, None), |(b, i)| (b.trim(), Some(i.trim())));
        let base_val = base_str.parse::<u64>().ok()?;
        if base_val == 0 {
            return None;
        }
        stages.push(TimeControlStage {
            moves,
            time_secs: base_val,
        });
        if let Some(inc_s) = inc_str
            && let Ok(inc) = inc_s.parse::<u64>()
        {
            increment_secs = Some(inc);
        }
    }
    (!stages.is_empty()).then_some(ParsedTimeControl {
        stages,
        increment_secs,
    })
}

fn parse_prose_fb_tc(raw: &str) -> Option<ParsedTimeControl> {
    // e.g. "40 moves in 90 min f.b. 30 minutes with 30 seconds added per move"
    let lower = raw.to_ascii_lowercase();
    if !lower.contains("moves in") && !lower.contains("move in") {
        return None;
    }
    let mut rest = raw.trim();
    let mut stages = Vec::new();
    let mut increment_secs = None;
    while let Some((m, secs, after)) = parse_moves_in_clause(rest) {
        stages.push(TimeControlStage {
            moves: Some(m),
            time_secs: secs,
        });
        rest = after.trim_start();
        let rl = rest.to_ascii_lowercase();
        for sep in ["f.b.", "followed by", "then", "+"] {
            if let Some(a) = rl.strip_prefix(sep) {
                rest = rest[rest.len() - a.len()..].trim_start();
                break;
            }
        }
    }
    if stages.is_empty() {
        return None;
    }
    // Remaining sudden-death stage + optional increment
    if let Some((val, after_num)) = leading_u64(rest) {
        let (unit, rem) = parse_unit_prefix(after_num);
        if unit != TimeUnit::Seconds && val > 0 {
            stages.push(TimeControlStage {
                moves: None,
                time_secs: val.saturating_mul(60),
            });
            rest = rem.trim_start();
        }
    }
    let rl = rest.to_ascii_lowercase();
    for marker in ["with", "+", ","] {
        if let Some(idx) = rl.find(marker) {
            let tail = &rest[idx + marker.len()..];
            if let Some((val, after_num)) = leading_u64(tail) {
                let (unit, _) = parse_unit_prefix(after_num);
                if unit == TimeUnit::Seconds || marker == "+" {
                    increment_secs = Some(val);
                    break;
                }
            }
        }
    }
    Some(ParsedTimeControl {
        stages,
        increment_secs,
    })
}

fn parse_uscf_g_tc(raw: &str) -> Option<ParsedTimeControl> {
    // e.g. "G/90;+30", "G/90;30", "G/90+30", "G/90"
    let t = raw.trim();
    let after = t
        .strip_prefix("G/")
        .or_else(|| t.strip_prefix("g/"))?
        .trim_start();
    let (base_mins, rem) = leading_u64(after)?;
    if base_mins == 0 {
        return None;
    }
    let (_, rem) = parse_unit_prefix(rem);
    let rem = rem.trim_start();
    let inc = if let Some(after_sep) = rem
        .strip_prefix(";+")
        .or_else(|| rem.strip_prefix(';'))
        .or_else(|| rem.strip_prefix('+'))
    {
        leading_u64(after_sep).map(|(v, _)| v)
    } else {
        None
    };
    Some(ParsedTimeControl {
        stages: vec![TimeControlStage {
            moves: None,
            time_secs: base_mins.saturating_mul(60),
        }],
        increment_secs: inc,
    })
}

/// Parse a time control string from Lichess broadcasts or PGN headers into a
/// structured [`ParsedTimeControl`].
///
/// When `prefer_minutes_for_bare` is `true` (broadcast metadata / human UI),
/// bare numeric bases below 300 (like `"90+30"` or `"15+10"`) are interpreted as
/// minutes. When `false` (raw PGN `[TimeControl]`), standard PGN seconds are
/// assumed unless clearly shorthand classical (e.g. `90+30`, `60+30`, `45+30`).
#[must_use]
pub fn parse_time_control(raw: &str, prefer_minutes_for_bare: bool) -> Option<ParsedTimeControl> {
    let tc = raw.trim();
    if tc.is_empty() || tc == "-" || tc == "?" || tc == "*" {
        return None;
    }
    if let Some(parsed) = parse_pgn_colon_tc(tc) {
        return Some(parsed);
    }
    if let Some(parsed) = parse_uscf_g_tc(tc) {
        return Some(parsed);
    }
    if let Some(parsed) = parse_prose_fb_tc(tc) {
        return Some(parsed);
    }

    // Plus-separated stages/increment, e.g.:
    // - "90 min / 40 moves + 30 min + 30 sec / move"
    // - "90'/40 + 30' + 30\""
    // - "40/90' + 30' + 30\""
    // - "90min/40moves+30min/end+30sec increment per move starting from move 1"
    // - "45 min + 30 sec / move"
    // - "2700+30"
    // - "90 + 30"
    let parts: Vec<&str> = tc
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return None;
    }

    let mut stages = Vec::new();
    let mut increment_secs: Option<u64> = None;

    for (idx, part) in parts.iter().enumerate() {
        let lower = part.to_ascii_lowercase();
        let is_bare_single = idx == 0 && parts.len() <= 2 && !part.contains('/');
        let has_hour = has_hour_suffix(part);
        let has_unit_word = lower.contains("min")
            || lower.contains("sec")
            || lower.contains('\'')
            || lower.contains('′')
            || lower.contains('"')
            || lower.contains('″')
            || lower.contains("hour")
            || lower.contains("hr")
            || has_hour;
        let has_short_m = lower.bytes().any(|b| b == b'm')
            && !lower.contains("move")
            && leading_u64(part).is_some_and(|(_, r)| parse_unit_prefix(r).0 == TimeUnit::Minutes);
        let has_short_s =
            leading_u64(part).is_some_and(|(_, r)| parse_unit_prefix(r).0 == TimeUnit::Seconds);

        if let Some((left, right)) = part.split_once('/') {
            let left_t = left.trim();
            let right_t = right.trim();
            let left_l = left_t.to_ascii_lowercase();
            let right_l = right_t.to_ascii_lowercase();
            if left_l.contains("sec")
                || left_t.contains('"')
                || left_t.contains("''")
                || left_t.contains('″')
                || right_l.starts_with("move")
                    && !left_l.contains("min")
                    && !(left_t.contains('\'') && !left_t.contains("''"))
                    && !left_t.contains('′')
                    && !has_short_m
            {
                // e.g. "30 sec / move"
                if let Some((val, _)) = leading_u64(left_t) {
                    increment_secs = Some(val);
                    continue;
                }
            }
            if right_l == "end" || right_l.starts_with("end ") || right_l.starts_with("game") {
                // e.g. "30min/end"
                if let Some((secs, _)) = parse_hm_or_unit_secs(left_t, TimeUnit::Minutes)
                    && secs > 0
                {
                    stages.push(TimeControlStage {
                        moves: None,
                        time_secs: secs,
                    });
                    continue;
                }
            }
            if left_l.contains("min")
                || has_hour_suffix(left_t)
                || (left_t.contains('\'') && !left_t.contains("''"))
                || left_t.contains('′')
                || {
                    leading_u64(left_t)
                        .is_some_and(|(_, r)| parse_unit_prefix(r).0 == TimeUnit::Minutes)
                }
            {
                // e.g. "90 min / 40 moves", "2h/40", or "90'/40"
                let (time_secs, _) = parse_hm_or_unit_secs(left_t, TimeUnit::Minutes)?;
                let moves = leading_u64(right_t).map(|(m, _)| m as u32);
                if time_secs > 0 {
                    stages.push(TimeControlStage { moves, time_secs });
                    continue;
                }
            } else if right_l.starts_with("move") || right_t.eq_ignore_ascii_case("move") {
                // e.g. "30s/move"
                if let Some((val, _)) = leading_u64(left_t) {
                    increment_secs = Some(val);
                    continue;
                }
            } else {
                // e.g. "40/90'", "40/2h", "40/1h30", "40/90", or "40/5400"
                let moves = leading_u64(left_t).map(|(m, _)| m as u32)?;
                let (raw_val, after_num) = leading_u64(right_t)?;
                let time_secs = if has_hour_suffix(right_t) {
                    parse_hm_or_unit_secs(right_t, TimeUnit::Minutes)?.0
                } else {
                    let (unit, _) = parse_unit_prefix(after_num);
                    match unit {
                        TimeUnit::Minutes => raw_val.saturating_mul(60),
                        TimeUnit::Seconds => raw_val,
                        TimeUnit::Unspecified if raw_val >= 300 => raw_val,
                        TimeUnit::Unspecified => raw_val.saturating_mul(60),
                    }
                };
                if time_secs > 0 {
                    stages.push(TimeControlStage {
                        moves: Some(moves),
                        time_secs,
                    });
                    continue;
                }
            }
        }

        if idx == 0 {
            let (base_val, after_num) = leading_u64(part)?;
            if base_val == 0 {
                return None;
            }
            let (unit, _) = parse_unit_prefix(after_num);
            if unit == TimeUnit::Seconds {
                stages.push(TimeControlStage {
                    moves: None,
                    time_secs: base_val,
                });
            } else if unit == TimeUnit::Minutes || has_unit_word || has_short_m {
                let secs = parse_hm_or_unit_secs(part, TimeUnit::Minutes)?.0;
                stages.push(TimeControlStage {
                    moves: None,
                    time_secs: secs,
                });
            } else if base_val >= 300 {
                stages.push(TimeControlStage {
                    moves: None,
                    time_secs: base_val,
                });
            } else if prefer_minutes_for_bare {
                stages.push(TimeControlStage {
                    moves: None,
                    time_secs: base_val.saturating_mul(60),
                });
            } else if is_bare_single {
                let inc_val = parts
                    .get(1)
                    .and_then(|inc_s| leading_u64(inc_s))
                    .map_or(0, |(v, _)| v);
                if (45..180).contains(&base_val) && inc_val >= 15 {
                    stages.push(TimeControlStage {
                        moves: None,
                        time_secs: base_val.saturating_mul(60),
                    });
                } else {
                    stages.push(TimeControlStage {
                        moves: None,
                        time_secs: base_val,
                    });
                }
            } else {
                stages.push(TimeControlStage {
                    moves: None,
                    time_secs: base_val.saturating_mul(60),
                });
            }
        } else {
            let (val, after_num) = leading_u64(part)?;
            let (unit, _) = parse_unit_prefix(after_num);
            if unit == TimeUnit::Seconds
                || has_short_s
                || lower.contains("sec")
                || part.contains('"')
                || part.contains("''")
                || part.contains('″')
            {
                increment_secs = Some(val);
            } else if unit == TimeUnit::Minutes || has_unit_word || has_short_m {
                if val > 0 {
                    let secs = parse_hm_or_unit_secs(part, TimeUnit::Minutes)?.0;
                    stages.push(TimeControlStage {
                        moves: None,
                        time_secs: secs,
                    });
                }
            } else if idx == parts.len() - 1 {
                increment_secs = Some(val);
            }
        }
    }

    (!stages.is_empty()).then_some(ParsedTimeControl {
        stages,
        increment_secs,
    })
}

/// Format a raw time control string cleanly for display (`45' + 30"`, `90' + 30"`,
/// `40/90' + 30' + 30"`, etc.).
#[must_use]
pub fn format_time_control_display(raw: &str, prefer_minutes_for_bare: bool) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "?" || trimmed == "-" {
        return String::new();
    }
    if let Some(parsed) = parse_time_control(trimmed, prefer_minutes_for_bare) {
        return parsed.format_compact();
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "standard" => "Classical".to_string(),
        "rapid" => "Rapid".to_string(),
        "blitz" => "Blitz".to_string(),
        "bullet" => "Bullet".to_string(),
        "ultrabullet" => "UltraBullet".to_string(),
        _ => trimmed.to_string(),
    }
}

/// Parse Lichess broadcast human-readable time control into initial and increment
/// centiseconds. Bare base values under 300 are shorthand minutes; larger values
/// are treated as PGN seconds.
#[must_use]
pub fn parse_broadcast_tc_centis(tc: &str) -> Option<(u64, Option<u64>)> {
    let parsed = parse_time_control(tc, true)?;
    let init = parsed.initial_centis()?;
    Some((init, parsed.increment_centis()))
}

fn max_mainline_clock(game: &Game, max_plies: Option<usize>) -> Option<u64> {
    let mut max_clock = None;
    let mut node_idx = 0usize;
    let mut ply = 0usize;
    while let Some(&next_idx) = game.nodes.get(node_idx).and_then(|n| n.children.first()) {
        ply += 1;
        if max_plies.is_none_or(|limit| ply <= limit)
            && let Some(clock) = game.nodes.get(next_idx).and_then(|n| n.clock)
        {
            max_clock =
                Some(max_clock.map_or(clock.centis, |current: u64| current.max(clock.centis)));
        }
        node_idx = next_idx;
    }
    max_clock
}

/// Parse starting clock in centiseconds from a game's `[TimeControl ...]` header
/// or fallback to recorded mainline clocks.
#[must_use]
pub fn parse_initial_time_centis(game: &Game) -> Option<u64> {
    if let Some(tc) = game.header("TimeControl").map(str::trim)
        && !tc.is_empty()
        && tc != "-"
        && tc != "?"
    {
        let base_comp = time_control_base_component(tc);
        if has_hour_suffix(base_comp)
            && let Some((secs, _)) = parse_hm_or_unit_secs(base_comp, TimeUnit::Minutes)
            && secs > 0
        {
            return Some(secs.saturating_mul(100));
        }
        if let Some((base, unit)) = time_control_number_and_unit(base_comp)
            && base > 0
        {
            let inc_secs = first_time_control_stage(tc)
                .split_once('+')
                .and_then(|(_, inc)| time_control_number_and_unit(inc))
                .map_or(0, |(v, _)| v);
            let observed =
                max_mainline_clock(game, Some(4)).or_else(|| max_mainline_clock(game, None));
            let base_centis = match unit {
                TimeUnit::Minutes => base.saturating_mul(6000),
                TimeUnit::Seconds => base.saturating_mul(100),
                TimeUnit::Unspecified
                    if base <= 180
                        && observed.is_some_and(|obs| {
                            let max_secs_with_inc = base
                                .saturating_add(inc_secs.saturating_mul(4))
                                .saturating_mul(100);
                            obs > max_secs_with_inc.saturating_mul(3)
                                && obs <= base.saturating_mul(6000).saturating_mul(3)
                        }) =>
                {
                    base.saturating_mul(6000)
                }
                TimeUnit::Unspecified => base.saturating_mul(100),
            };
            return Some(base_centis);
        }
    }
    max_mainline_clock(game, Some(2))
}

/// Extract the latest White and Black clocks along a game's mainline.
#[must_use]
pub fn extract_latest_clocks(game: &Game) -> (Option<Clock>, Option<Clock>) {
    let mut white_clk = None;
    let mut black_clk = None;
    let mut node_idx = 0usize;
    while let Some(&next_idx) = game.nodes.get(node_idx).and_then(|n| n.children.first()) {
        if let Some(node) = game.nodes.get(next_idx)
            && let Some(clk) = node.clock
        {
            let color = node
                .mv
                .as_ref()
                .map(|m| m.color)
                .unwrap_or_else(|| node.pos.turn().other());
            if color == Color::White {
                white_clk = Some(clk);
            } else {
                black_clk = Some(clk);
            }
        }
        node_idx = next_idx;
    }
    (white_clk, black_clk)
}

/// Apply player titles, ratings, country flags, and live clock tags to `game`
/// so Brett's player strips and clock badges display complete server metadata.
pub fn apply_live_metadata_to_game(game: &mut Game, entry: &LiveGameEntry) {
    if let Some(t) = entry.white.title
        && game.header("WhiteTitle").unwrap_or("").trim().is_empty()
    {
        game.set_header("WhiteTitle", t.short().to_string());
    }
    if let Some(t) = entry.black.title
        && game.header("BlackTitle").unwrap_or("").trim().is_empty()
    {
        game.set_header("BlackTitle", t.short().to_string());
    }
    if let Some(r) = entry.white.rating
        && game.header("WhiteElo").unwrap_or("").trim().is_empty()
    {
        game.set_header("WhiteElo", r.to_string());
    }
    if let Some(r) = entry.black.rating
        && game.header("BlackElo").unwrap_or("").trim().is_empty()
    {
        game.set_header("BlackElo", r.to_string());
    }
    if let Some(cc) = &entry.white.country_code
        && game.header("WhiteCountry").unwrap_or("").trim().is_empty()
        && game.header("WhiteFed").unwrap_or("").trim().is_empty()
    {
        game.set_header("WhiteFed", cc.clone());
    }
    if let Some(cc) = &entry.black.country_code
        && game.header("BlackCountry").unwrap_or("").trim().is_empty()
        && game.header("BlackFed").unwrap_or("").trim().is_empty()
    {
        game.set_header("BlackFed", cc.clone());
    }
    if let Some(fid) = entry.white.fide_id.filter(|&id| id > 0)
        && game.header("WhiteFideId").unwrap_or("").trim().is_empty()
    {
        game.set_header("WhiteFideId", fid.to_string());
    }
    if let Some(fid) = entry.black.fide_id.filter(|&id| id > 0)
        && game.header("BlackFideId").unwrap_or("").trim().is_empty()
    {
        game.set_header("BlackFideId", fid.to_string());
    }
    if !entry.url.is_empty() && game.header("Site").unwrap_or("").trim().is_empty() {
        game.set_header("Site", entry.url.clone());
    }
    if is_missing_pgn_date(game.header("Date")) {
        if let Some(utc) = game
            .header("UTCDate")
            .filter(|d| !is_missing_pgn_date(Some(d)))
            .map(str::to_string)
        {
            game.set_header("Date", utc);
        } else {
            game.set_header("Date", current_utc_pgn_date());
        }
    }
    // Ensure final mainline node carries the latest known clock if PGN omitted `[%clk]`
    let (w_clk, b_clk) = extract_latest_clocks(game);
    if w_clk.is_none() || b_clk.is_none() {
        let mut last_white = None;
        let mut last_black = None;
        let mut cur = 0usize;
        while let Some(&next) = game.nodes.get(cur).and_then(|n| n.children.first()) {
            if let Some(node) = game.nodes.get(next) {
                let color = node
                    .mv
                    .as_ref()
                    .map(|m| m.color)
                    .unwrap_or_else(|| node.pos.turn().other());
                if color == Color::White {
                    last_white = Some(next);
                } else {
                    last_black = Some(next);
                }
            }
            cur = next;
        }
        if w_clk.is_none()
            && let (Some(idx), Some(clk)) = (last_white, entry.white.clock)
            && let Some(node) = game.nodes.get_mut(idx)
        {
            node.clock = Some(clk);
        }
        if b_clk.is_none()
            && let (Some(idx), Some(clk)) = (last_black, entry.black.clock)
            && let Some(node) = game.nodes.get_mut(idx)
        {
            node.clock = Some(clk);
        }
    }
}

/// Format clock cleanly for compact live lists (e.g. `2:58` or `0:14.5`).
#[must_use]
pub fn format_live_clock(clk: Clock) -> String {
    if clk.centis < 2000 {
        let secs = clk.centis / 100;
        let tenths = (clk.centis % 100) / 10;
        format!("0:{secs:02}.{tenths}")
    } else {
        clk.display()
    }
}

fn tour_info_str(tour: &Value, key: &str) -> Option<String> {
    tour.get("info")
        .and_then(|v| v.get(key))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn tour_description(tour: &Value) -> Option<String> {
    tour.get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Parse Lichess `/api/broadcast` NDJSON lines into [`LiveBroadcastSummary`].
#[must_use]
pub fn parse_lichess_broadcasts(body: &str) -> Vec<LiveBroadcastSummary> {
    let mut out = Vec::new();
    for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let tour = v.get("tour").unwrap_or(&v);
        let tour_id = tour
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let tour_name = tour
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Broadcast")
            .to_string();
        let rounds_arr = v
            .get("rounds")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let parsed_rounds: Vec<LichessBroadcastRound> = rounds_arr
            .iter()
            .filter_map(|r| {
                let id = r.get("id").and_then(Value::as_str)?.trim().to_string();
                if id.is_empty() {
                    return None;
                }
                let name = r
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(&id)
                    .to_string();
                Some(LichessBroadcastRound {
                    pgn_url: format!("https://lichess.org/api/broadcast/round/{id}.pgn"),
                    id,
                    name,
                    ongoing: r.get("ongoing").and_then(Value::as_bool).unwrap_or(false),
                    finished: r.get("finished").and_then(Value::as_bool).unwrap_or(false),
                    starts_at_ms: r.get("startsAt").and_then(Value::as_i64),
                    starts_after_previous: r
                        .get("startsAfterPrevious")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                })
            })
            .collect();
        if let Some(round) = rounds_arr
            .iter()
            .find(|r| r.get("ongoing").and_then(Value::as_bool) == Some(true))
            .or_else(|| {
                rounds_arr
                    .iter()
                    .find(|r| r.get("finished").and_then(Value::as_bool) != Some(true))
            })
            .or_else(|| rounds_arr.last())
        {
            let round_id = round
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let round_name = round
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Round")
                .to_string();
            let ongoing = round
                .get("ongoing")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let finished = round
                .get("finished")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let starts_after_previous = round
                .get("startsAfterPrevious")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let url = round
                .get("url")
                .and_then(Value::as_str)
                .or_else(|| tour.get("url").and_then(Value::as_str))
                .unwrap_or("")
                .to_string();
            if !round_id.is_empty() {
                out.push(LiveBroadcastSummary {
                    tour_id,
                    tour_name,
                    round_id,
                    round_name,
                    ongoing,
                    finished,
                    is_past: !ongoing && finished,
                    starts_at_ms: round.get("startsAt").and_then(Value::as_i64).or_else(|| {
                        (!starts_after_previous)
                            .then(|| {
                                tour.get("dates")
                                    .and_then(Value::as_array)
                                    .and_then(|dates| dates.first())
                                    .and_then(Value::as_i64)
                            })
                            .flatten()
                    }),
                    starts_after_previous,
                    is_upcoming: !ongoing && !finished,
                    url,
                    rounds: parsed_rounds,
                    format: tour_info_str(tour, "format"),
                    time_control: tour_info_str(tour, "tc"),
                    fide_tc: tour_info_str(tour, "fideTC"),
                    location: tour_info_str(tour, "location"),
                    players: tour_info_str(tour, "players"),
                    tier: tour.get("tier").and_then(Value::as_u64).map(|t| t as u8),
                    description: tour_description(tour),
                    image_url: tour
                        .get("image")
                        .and_then(Value::as_str)
                        .or_else(|| {
                            tour.get("info")
                                .and_then(|i| i.get("image"))
                                .and_then(Value::as_str)
                        })
                        .map(str::trim)
                        .filter(|u| u.starts_with("https://"))
                        .map(str::to_string),
                });
            }
        }
    }
    // Live/ongoing broadcasts first
    out.sort_by_key(|b| !b.ongoing);
    out
}

fn parse_top_broadcast_item(
    item: &Value,
    is_past: bool,
    is_upcoming: bool,
) -> Option<LiveBroadcastSummary> {
    let tour = item.get("tour")?;
    let tour_id = tour.get("id").and_then(Value::as_str)?.trim().to_string();
    if tour_id.is_empty() {
        return None;
    }
    let tour_name = tour
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Broadcast")
        .to_string();
    let round = item
        .get("roundToLink")
        .filter(|r| r.get("id").and_then(Value::as_str).is_some())
        .or_else(|| item.get("round"))?;
    let round_id = round.get("id").and_then(Value::as_str)?.trim().to_string();
    if round_id.is_empty() {
        return None;
    }
    let round_name = round
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Round")
        .to_string();
    let ongoing = round
        .get("ongoing")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let finished = round
        .get("finished")
        .and_then(Value::as_bool)
        .unwrap_or(is_past);
    let url = round
        .get("url")
        .and_then(Value::as_str)
        .or_else(|| tour.get("url").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let starts_after_previous = round
        .get("startsAfterPrevious")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some(LiveBroadcastSummary {
        tour_id,
        tour_name,
        round_id,
        round_name,
        ongoing,
        finished,
        is_past,
        starts_at_ms: round.get("startsAt").and_then(Value::as_i64).or_else(|| {
            (!starts_after_previous)
                .then(|| {
                    tour.get("dates")
                        .and_then(Value::as_array)
                        .and_then(|dates| dates.first())
                        .and_then(Value::as_i64)
                })
                .flatten()
        }),
        starts_after_previous,
        is_upcoming,
        url,
        rounds: Vec::new(),
        format: tour_info_str(tour, "format"),
        time_control: tour_info_str(tour, "tc"),
        fide_tc: tour_info_str(tour, "fideTC"),
        location: tour_info_str(tour, "location"),
        players: tour_info_str(tour, "players"),
        tier: tour.get("tier").and_then(Value::as_u64).map(|t| t as u8),
        description: tour_description(tour),
        image_url: tour
            .get("image")
            .and_then(Value::as_str)
            .or_else(|| {
                tour.get("info")
                    .and_then(|i| i.get("image"))
                    .and_then(Value::as_str)
            })
            .map(str::trim)
            .filter(|u| u.starts_with("https://"))
            .map(str::to_string),
    })
}

/// Parse Lichess `/api/broadcast/top` JSON (active + past + upcoming broadcasts).
#[must_use]
pub fn parse_lichess_broadcast_top(body: &str) -> Vec<LiveBroadcastSummary> {
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return parse_lichess_broadcasts(body);
    };
    let mut out = Vec::new();
    let mut seen_tours = std::collections::HashSet::new();
    if let Some(arr) = v.get("active").and_then(Value::as_array) {
        for item in arr {
            if let Some(sum) = parse_top_broadcast_item(item, false, false)
                && seen_tours.insert(sum.tour_id.clone())
            {
                out.push(sum);
            }
        }
    }
    if let Some(arr) = v.get("upcoming").and_then(Value::as_array) {
        for item in arr {
            if let Some(sum) = parse_top_broadcast_item(item, false, true)
                && seen_tours.insert(sum.tour_id.clone())
            {
                out.push(sum);
            }
        }
    }
    if let Some(arr) = v
        .get("past")
        .and_then(|p| p.get("currentPageResults"))
        .and_then(Value::as_array)
    {
        for item in arr {
            if let Some(sum) = parse_top_broadcast_item(item, true, false)
                && seen_tours.insert(sum.tour_id.clone())
            {
                out.push(sum);
            }
        }
    }
    out
}

/// Return the number of games expected in a broadcast round when the round has
/// a non-empty `games` array.
#[must_use]
pub fn parse_broadcast_round_expected_games(json: &Value) -> Option<usize> {
    let games = json.get("games").and_then(Value::as_array)?;
    (!games.is_empty()).then_some(games.len())
}

/// Extract and trim the tournament time control from broadcast round metadata.
#[must_use]
pub fn parse_broadcast_round_tour_tc(json: &Value) -> Option<String> {
    json.get("tour")
        .and_then(|tour| tour.get("info"))
        .and_then(|info| info.get("tc"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|tc| !tc.is_empty())
        .map(str::to_string)
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month as u32, day as u32)
}

fn utc_hh_mm(ts_ms: i64) -> (String, String) {
    let total_secs = ts_ms.div_euclid(1000);
    let day = total_secs.div_euclid(86_400);
    let day_secs = total_secs.rem_euclid(86_400);
    let hour = day_secs / 3600;
    let minute = day_secs % 3600 / 60;
    let (year, month, date) = civil_from_days(day);
    (
        format!("{hour:02}:{minute:02}"),
        format!("{year:04}-{month:02}-{date:02} {hour:02}:{minute:02}"),
    )
}

/// Format an expected broadcast start relative to a supplied Unix timestamp.
#[must_use]
pub fn format_expected_start(
    starts_at_ms: Option<i64>,
    starts_after_previous: bool,
    now_ms: i64,
) -> Option<String> {
    if let Some(ts) = starts_at_ms {
        let delta_secs = ts.saturating_sub(now_ms) / 1000;
        let (hh_mm, date_time) = utc_hh_mm(ts);
        if delta_secs >= 86_400 {
            let days = delta_secs / 86_400;
            let hours = delta_secs % 86_400 / 3600;
            Some(format!("Expected {date_time} UTC (in {days}d {hours}h)"))
        } else if delta_secs >= 3600 {
            let hours = delta_secs / 3600;
            let minutes = delta_secs % 3600 / 60;
            Some(format!("Expected {hh_mm} UTC (in {hours}h {minutes}m)"))
        } else if delta_secs >= 60 {
            Some(format!("Expected {hh_mm} UTC (in {}m)", delta_secs / 60))
        } else if delta_secs > -3600 {
            Some(format!("Expected to start shortly ({hh_mm} UTC)"))
        } else {
            None
        }
    } else if starts_after_previous {
        Some("Starts after previous round".to_string())
    } else {
        None
    }
}

fn month_short_name(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "?",
    }
}

fn offset_parts(ts_ms: i64, tz_offset_secs: i64) -> (i64, i64, u32, u32, i64, i64) {
    let local_secs = ts_ms.div_euclid(1000).saturating_add(tz_offset_secs);
    let day = local_secs.div_euclid(86_400);
    let day_secs = local_secs.rem_euclid(86_400);
    let hour = day_secs / 3600;
    let minute = day_secs % 3600 / 60;
    let (year, month, date) = civil_from_days(day);
    (day, year, month, date, hour, minute)
}

/// Parse a TZif v1/v2/v3 binary buffer and return `(utoff_secs, abbr)` active at `epoch_secs`.
#[must_use]
pub fn parse_tzif_offset(data: &[u8], epoch_secs: i64) -> Option<(i64, String)> {
    if data.len() < 44 || &data[0..4] != b"TZif" {
        return None;
    }
    let read_u32 = |buf: &[u8], off: usize| -> Option<u32> {
        let s = buf.get(off..off + 4)?;
        Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    };
    let read_i32 = |buf: &[u8], off: usize| -> Option<i32> {
        let s = buf.get(off..off + 4)?;
        Some(i32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    };
    let read_i64 = |buf: &[u8], off: usize| -> Option<i64> {
        let s = buf.get(off..off + 8)?;
        Some(i64::from_be_bytes([
            s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
        ]))
    };
    let parse_block = |buf: &[u8], time_size: usize| -> Option<(i64, String)> {
        let isutcnt = read_u32(buf, 20)? as usize;
        let isstdcnt = read_u32(buf, 24)? as usize;
        let leapcnt = read_u32(buf, 28)? as usize;
        let timecnt = read_u32(buf, 32)? as usize;
        let typecnt = read_u32(buf, 36)? as usize;
        let charcnt = read_u32(buf, 40)? as usize;
        if typecnt == 0 {
            return None;
        }
        let mut cur = 44usize;
        let times_start = cur;
        cur = cur.checked_add(timecnt.checked_mul(time_size)?)?;
        let type_idx_start = cur;
        cur = cur.checked_add(timecnt)?;
        let ttinfo_start = cur;
        cur = cur.checked_add(typecnt.checked_mul(6)?)?;
        let abbr_start = cur;
        cur = cur.checked_add(charcnt)?;
        let _leap_end = cur
            .checked_add(leapcnt.checked_mul(time_size + 4)?)?
            .checked_add(isstdcnt)?
            .checked_add(isutcnt)?;
        if buf.len() < abbr_start + charcnt {
            return None;
        }
        let mut chosen_type = 0usize;
        let mut found = false;
        for i in 0..timecnt {
            let t = if time_size == 8 {
                read_i64(buf, times_start + i * 8)?
            } else {
                i64::from(read_i32(buf, times_start + i * 4)?)
            };
            if t <= epoch_secs {
                chosen_type = usize::from(*buf.get(type_idx_start + i)?);
                found = true;
            } else {
                break;
            }
        }
        if !found {
            chosen_type = 0;
        }
        if chosen_type >= typecnt {
            chosen_type = 0;
        }
        let tt_off = ttinfo_start + chosen_type * 6;
        let utoff = i64::from(read_i32(buf, tt_off)?);
        let abbr_idx = usize::from(*buf.get(tt_off + 5)?);
        let abbr_bytes = buf.get(abbr_start + abbr_idx..abbr_start + charcnt)?;
        let end = abbr_bytes
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(abbr_bytes.len());
        let abbr = std::str::from_utf8(&abbr_bytes[..end])
            .ok()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("UTC")
            .to_string();
        Some((utoff, abbr))
    };

    let version = data[4];
    if version == b'2' || version == b'3' {
        let isutcnt = read_u32(data, 20)? as usize;
        let isstdcnt = read_u32(data, 24)? as usize;
        let leapcnt = read_u32(data, 28)? as usize;
        let timecnt = read_u32(data, 32)? as usize;
        let typecnt = read_u32(data, 36)? as usize;
        let charcnt = read_u32(data, 40)? as usize;
        let v1_len = 44usize
            .checked_add(timecnt.checked_mul(4)?)?
            .checked_add(timecnt)?
            .checked_add(typecnt.checked_mul(6)?)?
            .checked_add(charcnt)?
            .checked_add(leapcnt.checked_mul(8)?)?
            .checked_add(isstdcnt)?
            .checked_add(isutcnt)?;
        if let Some(v2) = data.get(v1_len..)
            && v2.len() >= 44
            && &v2[0..4] == b"TZif"
            && let Some(parsed) = parse_block(v2, 8)
        {
            return Some(parsed);
        }
    }
    parse_block(data, 4)
}

#[cfg(unix)]
fn local_utc_offset_at(epoch_secs: i64) -> (i64, String) {
    use std::sync::OnceLock;
    static TZIF: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let bytes = TZIF.get_or_init(|| std::fs::read("/etc/localtime").ok());
    bytes
        .as_deref()
        .and_then(|b| parse_tzif_offset(b, epoch_secs))
        .unwrap_or_else(|| (0, "UTC".to_string()))
}

#[cfg(target_os = "windows")]
fn local_utc_offset_at(_epoch_secs: i64) -> (i64, String) {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SystemTimeWin {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }
    #[repr(C)]
    struct TimeZoneInformation {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: SystemTimeWin,
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: SystemTimeWin,
        daylight_bias: i32,
    }
    unsafe extern "system" {
        fn GetTimeZoneInformation(lp_time_zone_information: *mut TimeZoneInformation) -> u32;
    }
    const TIME_ZONE_ID_DAYLIGHT: u32 = 2;
    const TIME_ZONE_ID_INVALID: u32 = u32::MAX;
    let zero_st = SystemTimeWin {
        w_year: 0,
        w_month: 0,
        w_day_of_week: 0,
        w_day: 0,
        w_hour: 0,
        w_minute: 0,
        w_second: 0,
        w_milliseconds: 0,
    };
    let mut tzi = TimeZoneInformation {
        bias: 0,
        standard_name: [0; 32],
        standard_date: zero_st,
        standard_bias: 0,
        daylight_name: [0; 32],
        daylight_date: zero_st,
        daylight_bias: 0,
    };
    // SAFETY: `tzi` is valid, zero-initialized memory matching the Win32 ABI.
    let id = unsafe { GetTimeZoneInformation(&mut tzi) };
    if id == TIME_ZONE_ID_INVALID {
        return (0, "UTC".to_string());
    }
    let total_bias_mins = if id == TIME_ZONE_ID_DAYLIGHT {
        tzi.bias.saturating_add(tzi.daylight_bias)
    } else {
        tzi.bias.saturating_add(tzi.standard_bias)
    };
    let utc_offset_secs = -(i64::from(total_bias_mins) * 60);
    let abs_mins = total_bias_mins.unsigned_abs();
    let sign = if total_bias_mins <= 0 { '+' } else { '-' };
    let abbr = if abs_mins == 0 {
        "UTC".to_string()
    } else if abs_mins.is_multiple_of(60) {
        format!("UTC{sign}{}", abs_mins / 60)
    } else {
        format!("UTC{sign}{}:{:02}", abs_mins / 60, abs_mins % 60)
    };
    (utc_offset_secs, abbr)
}

#[cfg(all(not(unix), not(target_os = "windows")))]
fn local_utc_offset_at(_epoch_secs: i64) -> (i64, String) {
    (0, "UTC".to_string())
}

/// Format an expected broadcast start using an explicit timezone offset and abbreviation.
#[must_use]
pub fn format_expected_start_with_offset(
    starts_at_ms: Option<i64>,
    starts_after_previous: bool,
    now_ms: i64,
    tz_offset_secs: i64,
    tz_abbr: &str,
) -> Option<String> {
    if let Some(ts) = starts_at_ms {
        let delta_secs = ts.saturating_sub(now_ms) / 1000;
        let (target_day, year, month, date, hour, minute) = offset_parts(ts, tz_offset_secs);
        let (now_day, _, _, _, _, _) = offset_parts(now_ms, tz_offset_secs);
        let hh_mm = format!("{hour:02}:{minute:02}");
        let tz = if tz_abbr.trim().is_empty() {
            "UTC"
        } else {
            tz_abbr.trim()
        };
        let day_diff = target_day - now_day;
        if delta_secs >= 86_400 {
            let days = delta_secs / 86_400;
            let hours = delta_secs % 86_400 / 3600;
            let when = if day_diff == 1 {
                format!("Tomorrow {hh_mm} {tz}")
            } else if day_diff < 180 {
                format!("{} {date:02} {hh_mm} {tz}", month_short_name(month))
            } else {
                format!("{year:04}-{month:02}-{date:02} {hh_mm} {tz}")
            };
            Some(format!("Starts {when} (in {days}d {hours}h)"))
        } else if delta_secs >= 3600 {
            let hours = delta_secs / 3600;
            let minutes = delta_secs % 3600 / 60;
            let prefix = if day_diff == 1 { "Tomorrow " } else { "" };
            Some(format!(
                "Starts {prefix}{hh_mm} {tz} (in {hours}h {minutes}m)"
            ))
        } else if delta_secs >= 60 {
            let prefix = if day_diff == 1 { "Tomorrow " } else { "" };
            Some(format!(
                "Starts {prefix}{hh_mm} {tz} (in {}m)",
                delta_secs / 60
            ))
        } else if delta_secs > -3600 {
            Some(format!("Starts shortly ({hh_mm} {tz})"))
        } else {
            None
        }
    } else if starts_after_previous {
        Some("Starts after previous round".to_string())
    } else {
        None
    }
}

/// Short inline label for future round pills and broadcast rows using an explicit timezone offset.
#[must_use]
pub fn format_expected_start_compact_with_offset(
    starts_at_ms: Option<i64>,
    starts_after_previous: bool,
    now_ms: i64,
    tz_offset_secs: i64,
) -> Option<String> {
    if let Some(ts) = starts_at_ms {
        let delta_secs = ts.saturating_sub(now_ms) / 1000;
        if delta_secs <= -3600 {
            return None;
        }
        let (target_day, year, month, date, hour, minute) = offset_parts(ts, tz_offset_secs);
        let (now_day, _, _, _, _, _) = offset_parts(now_ms, tz_offset_secs);
        let day_diff = target_day - now_day;
        if day_diff == 0 {
            Some(format!("{hour:02}:{minute:02}"))
        } else if day_diff == 1 {
            Some(format!("Tom {hour:02}:{minute:02}"))
        } else if (2..180).contains(&day_diff) {
            Some(format!(
                "{} {date:02} {hour:02}:{minute:02}",
                month_short_name(month)
            ))
        } else {
            Some(format!(
                "{year:04}-{month:02}-{date:02} {hour:02}:{minute:02}"
            ))
        }
    } else if starts_after_previous {
        Some("after prev".to_string())
    } else {
        None
    }
}

/// Format an expected broadcast start in the host's local timezone.
#[must_use]
pub fn format_expected_start_local(
    starts_at_ms: Option<i64>,
    starts_after_previous: bool,
    now_ms: i64,
) -> Option<String> {
    let ref_secs = starts_at_ms.unwrap_or(now_ms).div_euclid(1000);
    let (off, abbr) = local_utc_offset_at(ref_secs);
    format_expected_start_with_offset(starts_at_ms, starts_after_previous, now_ms, off, &abbr)
}

/// Short inline expected start time in the host's local timezone.
#[must_use]
pub fn format_expected_start_compact(
    starts_at_ms: Option<i64>,
    starts_after_previous: bool,
    now_ms: i64,
) -> Option<String> {
    let ref_secs = starts_at_ms.unwrap_or(now_ms).div_euclid(1000);
    let (off, _) = local_utc_offset_at(ref_secs);
    format_expected_start_compact_with_offset(starts_at_ms, starts_after_previous, now_ms, off)
}

/// Fetch active and recent Lichess official broadcasts (mirroring `lichess.org/broadcast`).
/// Public broadcast endpoints are called anonymously so scoped user tokens never trigger 403.
pub fn fetch_lichess_broadcasts(_token: Option<&str>) -> Result<Vec<LiveBroadcastSummary>> {
    if let Ok(top_text) = get_text(
        "https://lichess.org/api/broadcast/top",
        "application/json",
        None,
    ) {
        let parsed = parse_lichess_broadcast_top(&top_text);
        if !parsed.is_empty() {
            return Ok(parsed);
        }
    }
    let text = get_text(
        "https://lichess.org/api/broadcast?nb=25",
        "application/x-ndjson, application/json",
        None,
    )?;
    Ok(parse_lichess_broadcasts(&text))
}

/// Fetch all rounds belonging to a specific Lichess broadcast tournament (`/api/broadcast/{tour_id}`).
pub fn fetch_lichess_broadcast_tour_rounds(tour_id: &str) -> Result<Vec<LichessBroadcastRound>> {
    let id = tour_id.trim();
    if id.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!("https://lichess.org/api/broadcast/{id}");
    let v = get_json(&url, None)?;
    let Some(arr) = v.get("rounds").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    Ok(arr
        .iter()
        .filter_map(|r| {
            let rid = r.get("id").and_then(Value::as_str)?.trim().to_string();
            if rid.is_empty() {
                return None;
            }
            let rname = r
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(&rid)
                .to_string();
            Some(LichessBroadcastRound {
                pgn_url: format!("https://lichess.org/api/broadcast/round/{rid}.pgn"),
                id: rid,
                name: rname,
                ongoing: r.get("ongoing").and_then(Value::as_bool).unwrap_or(false),
                finished: r.get("finished").and_then(Value::as_bool).unwrap_or(false),
                starts_at_ms: r.get("startsAt").and_then(Value::as_i64),
                starts_after_previous: r
                    .get("startsAfterPrevious")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect())
}

/// Parse a broadcast board number from `[Board "..."]` or dotted `[Round "7.1"]`.
#[must_use]
pub fn parse_board_number(game: &Game) -> Option<u32> {
    if let Some(board) = game
        .header("Board")
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|&n| n >= 1)
    {
        return Some(board);
    }
    let round = game.header("Round")?.trim();
    let (_, board_part) = round.rsplit_once('.')?;
    board_part.trim().parse::<u32>().ok().filter(|&n| n >= 1)
}

/// Summarize a shared time control across a broadcast round's games.
/// Returns `Some(tc)` formatted cleanly (`45' + 30"`, `40/90' + 30' + 30"`).
/// When `fallback` (`tour.info.tc`) parses as multi-stage (e.g. move 40/60 bonus),
/// it is preferred over single-stage PGN strings so extra time info is preserved.
#[must_use]
pub fn summarize_round_time_control(
    entries: &[LiveGameEntry],
    fallback: Option<&str>,
) -> Option<String> {
    let fallback_clean = fallback
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "?" && *s != "-");
    let fallback_parsed = fallback_clean.and_then(|s| parse_time_control(s, true));
    if let Some(ref fb_tc) = fallback_parsed
        && fb_tc.stages.len() > 1
    {
        return Some(fb_tc.format_compact());
    }

    let mut counts: Vec<(String, usize)> = Vec::new();
    let mut total = 0usize;
    for entry in entries {
        let tc = entry.time_control.trim();
        if tc.is_empty() || tc == "?" || tc == "-" {
            continue;
        }
        let formatted = format_time_control_display(tc, false);
        if formatted.is_empty() {
            continue;
        }
        total += 1;
        if let Some((_, count)) = counts
            .iter_mut()
            .find(|(existing, _)| existing.eq_ignore_ascii_case(&formatted))
        {
            *count += 1;
        } else {
            counts.push((formatted, 1));
        }
    }
    if total > 0
        && let Some((top_tc, top_count)) = counts.into_iter().max_by_key(|(_, c)| *c)
        && top_count * 5 >= total * 3
    {
        return Some(top_tc);
    }
    fallback_clean.map(|s| format_time_control_display(s, true))
}

fn game_to_live_entry(
    mut game: Game,
    source: LiveSource,
    url: String,
    ongoing: bool,
    pgn_round_id: Option<String>,
    refresh_target: Option<LiveRefreshTarget>,
) -> LiveGameEntry {
    let board_number = parse_board_number(&game);
    let (w_clk, b_clk) = extract_latest_clocks(&game);
    let team_country = |tag: &str| {
        game.header(tag)
            .map(str::trim)
            .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_alphabetic()))
            .and_then(country::normalize)
            .map(|co| co.code.to_string())
    };
    let white = LivePlayerInfo {
        name: game.white().to_string(),
        real_name: None,
        title: game.header("WhiteTitle").and_then(titles::normalize),
        rating: game.header("WhiteElo").and_then(|s| s.trim().parse().ok()),
        fide_id: game
            .header("WhiteFideId")
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|&id| id > 0),
        country_code: game
            .header("WhiteCountry")
            .or_else(|| game.header("WhiteFed"))
            .and_then(|c| country::normalize(c).map(|co| co.code.to_string()))
            .or_else(|| team_country("WhiteTeam")),
        flair: None,
        avatar_url: None,
        twitch_url: None,
        clock: w_clk,
    };
    let black = LivePlayerInfo {
        name: game.black().to_string(),
        real_name: None,
        title: game.header("BlackTitle").and_then(titles::normalize),
        rating: game.header("BlackElo").and_then(|s| s.trim().parse().ok()),
        fide_id: game
            .header("BlackFideId")
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|&id| id > 0),
        country_code: game
            .header("BlackCountry")
            .or_else(|| game.header("BlackFed"))
            .and_then(|c| country::normalize(c).map(|co| co.code.to_string()))
            .or_else(|| team_country("BlackTeam")),
        flair: None,
        avatar_url: None,
        twitch_url: None,
        clock: b_clk,
    };
    let event = game.event().to_string();
    let tc = game.header("TimeControl").unwrap_or("").to_string();
    let initial_centis = parse_initial_time_centis(&game);
    let increment_centis = parse_broadcast_tc_centis(&tc).and_then(|(_, increment)| increment);
    let res = game.result().trim().to_string();
    let status_text = if ongoing || res == "*" {
        "Live".to_string()
    } else {
        res.clone()
    };
    let game_url = game
        .header("GameURL")
        .or_else(|| game.header("Link"))
        .or_else(|| game.header("Site"))
        .map(str::to_string)
        .unwrap_or(url);
    let key = format!("{}|{}", white.name, black.name);
    if game.header("Result").is_none() && ongoing {
        game.set_header("Result", "*".to_string());
    }
    LiveGameEntry {
        id: key,
        source,
        event,
        url: game_url,
        tour_id: None,
        white,
        black,
        time_control: tc,
        board_number,
        ongoing: ongoing || res == "*",
        status_text,
        pgn_round_id,
        refresh_target,
        think_time_secs: None,
        initial_centis,
        increment_centis,
        game: Some(game),
    }
}

/// Fetch Lichess broadcast round JSON (`/api/broadcast/-/-/{round_id}`), which
/// carries live `clock` (centis) and `thinkTime` (elapsed seconds on current move).
pub fn fetch_lichess_broadcast_round_meta(round_id: &str) -> Result<Value> {
    let url = format!("https://lichess.org/api/broadcast/-/-/{round_id}");
    get_json(&url, None)
}

/// Parse live player clocks, federations, FIDE IDs, photos, and `thinkTime` from Lichess
/// `/api/broadcast/-/-/{round_id}` JSON.
#[must_use]
pub fn parse_broadcast_round_clock_overlay(json: &Value) -> Vec<BroadcastGameOverlay> {
    let Some(games) = json.get("games").and_then(Value::as_array) else {
        return Vec::new();
    };
    let photos = json.get("photos").and_then(Value::as_object);
    let photo_for = |fid: Option<u64>| -> Option<String> {
        let key = fid?.to_string();
        let obj = photos?.get(&key)?;
        obj.get("small")
            .or_else(|| obj.get("medium"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let mut out = Vec::with_capacity(games.len());
    for g in games {
        let Some(id) = g.get("id").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let players = g.get("players").and_then(Value::as_array);
        let p_w = players.and_then(|arr| arr.first());
        let p_b = players.and_then(|arr| arr.get(1));
        let name_of = |p: Option<&Value>| -> String {
            p.and_then(|v| v.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let clock_of = |p: Option<&Value>| -> Option<u64> {
            p.and_then(|v| v.get("clock")).and_then(Value::as_u64)
        };
        let fed_of = |p: Option<&Value>| -> Option<String> {
            p.and_then(|v| v.get("fed"))
                .and_then(Value::as_str)
                .and_then(|c| country::normalize(c).map(|co| co.code.to_string()))
        };
        let title_of = |p: Option<&Value>| -> Option<PlayerTitle> {
            p.and_then(|v| v.get("title"))
                .and_then(Value::as_str)
                .and_then(titles::normalize)
        };
        let rating_of = |p: Option<&Value>| -> Option<u32> {
            p.and_then(|v| v.get("rating"))
                .and_then(Value::as_u64)
                .map(|r| r as u32)
        };
        let fide_id_of = |p: Option<&Value>| -> Option<u64> {
            p.and_then(|v| v.get("fideId"))
                .and_then(Value::as_u64)
                .filter(|&id| id > 0)
        };
        let white_fide_id = fide_id_of(p_w);
        let black_fide_id = fide_id_of(p_b);
        let status = g.get("status").and_then(Value::as_str).unwrap_or("").trim();
        let ongoing = status == "*";
        let finished = matches!(status, "1-0" | "0-1" | "1/2-1/2" | "½-½");
        let think_time_secs = g.get("thinkTime").and_then(Value::as_u64);
        out.push(BroadcastGameOverlay {
            id: id.to_string(),
            white_name: name_of(p_w),
            black_name: name_of(p_b),
            white_clock_centis: clock_of(p_w),
            black_clock_centis: clock_of(p_b),
            white_fed: fed_of(p_w),
            black_fed: fed_of(p_b),
            white_title: title_of(p_w),
            black_title: title_of(p_b),
            white_rating: rating_of(p_w),
            black_rating: rating_of(p_b),
            white_fide_id,
            black_fide_id,
            white_avatar_url: photo_for(white_fide_id),
            black_avatar_url: photo_for(black_fide_id),
            think_time_secs,
            status: (!status.is_empty()).then(|| status.to_string()),
            ongoing,
            finished,
        });
    }
    out
}

/// Apply parsed broadcast JSON clock/metadata overlay onto a [`LiveGameEntry`] list.
pub fn apply_broadcast_round_overlays(
    entries: &mut [LiveGameEntry],
    overlays: &[BroadcastGameOverlay],
) {
    if overlays.is_empty() {
        return;
    }
    let mut used = vec![false; overlays.len()];
    let mut matched_idx: Vec<Option<usize>> = vec![None; entries.len()];
    // Pass 1: exact game URL id match.
    for (ei, entry) in entries.iter().enumerate() {
        let url_id = entry
            .url
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("");
        if url_id.is_empty() {
            continue;
        }
        if let Some(oi) = overlays
            .iter()
            .enumerate()
            .position(|(i, ov)| !used[i] && ov.id == url_id)
        {
            used[oi] = true;
            matched_idx[ei] = Some(oi);
        }
    }
    // Pass 2: consume unused overlays by player-name pair.
    for (ei, entry) in entries.iter().enumerate() {
        if matched_idx[ei].is_some() {
            continue;
        }
        if let Some(oi) = overlays.iter().enumerate().position(|(i, ov)| {
            !used[i]
                && !ov.white_name.is_empty()
                && !ov.black_name.is_empty()
                && ov.white_name.eq_ignore_ascii_case(entry.white.name.trim())
                && ov.black_name.eq_ignore_ascii_case(entry.black.name.trim())
        }) {
            used[oi] = true;
            matched_idx[ei] = Some(oi);
        }
    }
    for (entry, oi_opt) in entries.iter_mut().zip(matched_idx) {
        let Some(oi) = oi_opt else {
            continue;
        };
        let ov = &overlays[oi];
        if ov.ongoing {
            entry.ongoing = true;
            if entry.status_text.is_empty() {
                entry.status_text = "Live".to_string();
            }
        } else if ov.finished {
            entry.ongoing = false;
            if let Some(st) = ov.status.as_deref() {
                let normalized = if st == "½-½" { "1/2-1/2" } else { st };
                entry.status_text = normalized.to_string();
                if let Some(game) = entry.game.as_mut()
                    && game.header("Result").unwrap_or("*").trim() == "*"
                {
                    game.set_header("Result", normalized.to_string());
                }
            }
        }
        entry.think_time_secs = ov.think_time_secs;
        if let Some(wc) = ov.white_clock_centis {
            entry.white.clock = Some(Clock { centis: wc });
        }
        if let Some(bc) = ov.black_clock_centis {
            entry.black.clock = Some(Clock { centis: bc });
        }
        if entry.white.country_code.is_none() {
            entry.white.country_code = ov.white_fed.clone();
        }
        if entry.black.country_code.is_none() {
            entry.black.country_code = ov.black_fed.clone();
        }
        if entry.white.title.is_none() {
            entry.white.title = ov.white_title;
        }
        if entry.black.title.is_none() {
            entry.black.title = ov.black_title;
        }
        if entry.white.rating.is_none() {
            entry.white.rating = ov.white_rating;
        }
        if entry.black.rating.is_none() {
            entry.black.rating = ov.black_rating;
        }
        if entry.white.fide_id.is_none() {
            entry.white.fide_id = ov.white_fide_id;
        }
        if entry.black.fide_id.is_none() {
            entry.black.fide_id = ov.black_fide_id;
        }
        if entry.white.avatar_url.is_none() {
            entry.white.avatar_url = ov.white_avatar_url.clone();
        }
        if entry.black.avatar_url.is_none() {
            entry.black.avatar_url = ov.black_avatar_url.clone();
        }
        if let Some(mut game) = entry.game.take() {
            apply_live_metadata_to_game(&mut game, entry);
            entry.game = Some(game);
        }
    }
}

/// Fetch all games in a Lichess broadcast round PGN (`/api/broadcast/round/{id}.pgn`),
/// enriched with live JSON `clock` and `thinkTime` from `/api/broadcast/-/-/{id}`.
/// Never sends an auth token because public broadcast PGNs reject tokens lacking `study:read`.
pub fn fetch_lichess_broadcast_round_games(
    round_id: &str,
    tour_name: &str,
    _token: Option<&str>,
) -> Result<Vec<LiveGameEntry>> {
    let url = format!("https://lichess.org/api/broadcast/round/{round_id}.pgn");
    let pgn_text = get_text(&url, "application/x-chess-pgn", None)?;
    let games = parse_pgn(pgn_text.as_bytes()).with_context(|| "parsing broadcast round PGN")?;
    let mut entries: Vec<LiveGameEntry> = games
        .into_iter()
        .enumerate()
        .map(|(idx, mut g)| {
            let key = format!("{}|{}", g.white(), g.black());
            if g.event().trim().is_empty() || g.event() == "?" {
                g.set_header("Event", tour_name.to_string());
            }
            let ongoing = g.result().trim() == "*";
            let mut entry = game_to_live_entry(
                g,
                LiveSource::LichessBroadcast,
                format!("https://lichess.org/broadcast/-/-/{round_id}"),
                ongoing,
                Some(round_id.to_string()),
                Some(LiveRefreshTarget::LichessBroadcastRound {
                    round_id: round_id.to_string(),
                    game_key: key,
                }),
            );
            if entry.board_number.is_none() {
                entry.board_number = Some((idx + 1) as u32);
            }
            entry
        })
        .collect();
    if let Ok(meta) = fetch_lichess_broadcast_round_meta(round_id) {
        let tour_id = meta
            .get("tour")
            .and_then(|t| t.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let overlays = parse_broadcast_round_clock_overlay(&meta);
        apply_broadcast_round_overlays(&mut entries, &overlays);
        let tour_tc = parse_broadcast_round_tour_tc(&meta);
        let tour_tc_struct = tour_tc
            .as_deref()
            .and_then(|tc| parse_time_control(tc, true));
        let tour_parsed = tour_tc_struct
            .as_ref()
            .and_then(|tc| tc.initial_centis().map(|i| (i, tc.increment_centis())));
        for entry in &mut entries {
            if entry.tour_id.is_none() {
                entry.tour_id = tour_id.clone();
            }
            let game_init = entry.game.as_ref().and_then(parse_initial_time_centis);
            let live_max = entry
                .white
                .clock
                .into_iter()
                .chain(entry.black.clock)
                .map(|clock| clock.centis)
                .max();
            let prefer_tour = tour_parsed.is_some_and(|(tour_init, _)| {
                game_init.is_none_or(|game_init| {
                    live_max.is_some_and(|live| {
                        live > game_init.saturating_mul(3) && live <= tour_init.saturating_mul(3)
                    })
                })
            });
            let (initial_centis, increment_centis) = match (tour_parsed, prefer_tour) {
                (Some((tour_init, tour_increment)), true) => {
                    (Some(tour_init), tour_increment.or(entry.increment_centis))
                }
                _ => (
                    game_init.or(entry.initial_centis),
                    entry.increment_centis.or_else(|| {
                        parse_broadcast_tc_centis(&entry.time_control)
                            .and_then(|(_, increment)| increment)
                    }),
                ),
            };
            entry.initial_centis = initial_centis;
            entry.increment_centis = increment_centis;
            let tour_is_multistage = tour_tc_struct.as_ref().is_some_and(|t| t.stages.len() > 1);
            if (entry.time_control.is_empty() || tour_is_multistage)
                && let Some(tc) = tour_tc.as_ref()
            {
                entry.time_control = tour_tc_struct
                    .as_ref()
                    .map(ParsedTimeControl::format_compact)
                    .unwrap_or_else(|| tc.clone());
            }
        }
    }
    Ok(entries)
}

/// Parse Lichess `/api/tv/channels` JSON into [`LiveGameEntry`] stubs, ready
/// for full PGN + clock fetch when opened.
#[must_use]
pub fn parse_lichess_tv_channels(v: &Value) -> Vec<LiveGameEntry> {
    let Some(obj) = v.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (channel, ch_val) in obj {
        let Some(game_id) = ch_val.get("gameId").and_then(Value::as_str) else {
            continue;
        };
        let user_obj = ch_val.get("user").unwrap_or(&Value::Null);
        let name = user_obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Unknown")
            .to_string();
        let title = user_obj
            .get("title")
            .and_then(Value::as_str)
            .and_then(titles::normalize);
        let flair = user_obj
            .get("flair")
            .and_then(Value::as_str)
            .map(str::to_string);
        let rating = ch_val
            .get("rating")
            .and_then(Value::as_u64)
            .map(|r| r as u32);
        let color = ch_val
            .get("color")
            .and_then(Value::as_str)
            .unwrap_or("white");
        let featured = LivePlayerInfo {
            name: name.clone(),
            title,
            rating,
            fide_id: None,
            country_code: None,
            flair,
            avatar_url: None,
            twitch_url: None,
            real_name: None,
            clock: None,
        };
        let opp = LivePlayerInfo {
            name: "Featured opponent".to_string(),
            ..Default::default()
        };
        let (white, black) = if color == "black" {
            (opp, featured)
        } else {
            (featured, opp)
        };
        let channel_lower = channel.to_ascii_lowercase();
        let status_text = if matches!(
            channel_lower.as_str(),
            "antichess"
                | "atomic"
                | "crazyhouse"
                | "horde"
                | "kingofthehill"
                | "racingkings"
                | "threecheck"
        ) {
            format!("Unsupported ({channel})")
        } else {
            "Live TV".to_string()
        };
        out.push(LiveGameEntry {
            id: game_id.to_string(),
            source: LiveSource::LichessServer,
            event: format!("Lichess TV · {channel}"),
            url: format!("https://lichess.org/{game_id}"),
            tour_id: None,
            white,
            black,
            time_control: channel.to_string(),
            board_number: None,
            ongoing: true,
            status_text,
            pgn_round_id: None,
            refresh_target: Some(LiveRefreshTarget::LichessGameId(game_id.to_string())),
            think_time_secs: None,
            initial_centis: None,
            increment_centis: None,
            game: None,
        });
    }
    out
}

/// Convert UTC Unix epoch milliseconds to PGN `YYYY.MM.DD`.
#[must_use]
pub fn pgn_date_from_epoch_ms(ms: i64) -> Option<String> {
    if ms < 0 {
        return None;
    }
    let (_, y, m, d, _, _) = offset_parts(ms, 0);
    if !(1900..=2100).contains(&y) {
        return None;
    }
    Some(format!("{y:04}.{m:02}.{d:02}"))
}

/// Current UTC date formatted as PGN `YYYY.MM.DD`.
#[must_use]
pub fn current_utc_pgn_date() -> String {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    pgn_date_from_epoch_ms(now_ms).unwrap_or_else(|| "????.??.??".to_string())
}

/// Returns `true` when a PGN `Date` header is absent, blank, or contains `?` wildcards.
#[must_use]
pub fn is_missing_pgn_date(raw: Option<&str>) -> bool {
    match raw.map(str::trim) {
        None | Some("") | Some("?") => true,
        Some(s) => s.contains('?'),
    }
}

/// Parse Lichess JSON game payload (`/game/export/{id}?pgnInJson=true&clocks=true`
/// or `/api/user/{u}/current-game?pgnInJson=true&clocks=true`).
pub fn parse_lichess_game_json(v: &Value) -> Result<LiveGameEntry> {
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let pgn_str = v
        .get("pgn")
        .and_then(Value::as_str)
        .context("Lichess game JSON missing `pgn`")?;
    let mut game = parse_pgn(pgn_str.as_bytes())?
        .into_iter()
        .next()
        .context("empty Lichess game PGN")?;
    if is_missing_pgn_date(game.header("Date")) {
        let resolved_date = game
            .header("UTCDate")
            .filter(|d| !is_missing_pgn_date(Some(d)))
            .map(str::to_string)
            .or_else(|| {
                v.get("createdAt")
                    .and_then(Value::as_i64)
                    .and_then(pgn_date_from_epoch_ms)
            })
            .unwrap_or_else(current_utc_pgn_date);
        game.set_header("Date", resolved_date);
    }
    let ongoing = v
        .get("status")
        .and_then(Value::as_str)
        .is_some_and(|s| s == "started" || s == "created");

    let parse_side = |side: &str, fallback_name: &str| -> LivePlayerInfo {
        let p = v
            .get("players")
            .and_then(|ps| ps.get(side))
            .unwrap_or(&Value::Null);
        let u = p.get("user").unwrap_or(&Value::Null);
        let name = u
            .get("name")
            .or_else(|| u.get("id"))
            .and_then(Value::as_str)
            .unwrap_or(fallback_name)
            .to_string();
        let title = u
            .get("title")
            .and_then(Value::as_str)
            .and_then(titles::normalize);
        let flair = u.get("flair").and_then(Value::as_str).map(str::to_string);
        let rating = p.get("rating").and_then(Value::as_u64).map(|r| r as u32);
        LivePlayerInfo {
            name,
            title,
            rating,
            fide_id: None,
            country_code: None,
            flair,
            avatar_url: None,
            twitch_url: None,
            real_name: None,
            clock: None,
        }
    };

    let mut white = parse_side("white", game.white());
    let mut black = parse_side("black", game.black());
    let (w_clk, b_clk) = extract_latest_clocks(&game);
    white.clock = w_clk.or_else(|| {
        v.get("clock")
            .and_then(|c| c.get("initial"))
            .and_then(Value::as_u64)
            .map(|s| Clock { centis: s * 100 })
    });
    black.clock = b_clk;

    let speed = v
        .get("speed")
        .and_then(Value::as_str)
        .unwrap_or("live")
        .to_string();
    let url = if id.is_empty() {
        "https://lichess.org".to_string()
    } else {
        format!("https://lichess.org/{id}")
    };
    let time_control = game.header("TimeControl").unwrap_or(&speed).to_string();
    let initial_centis = parse_initial_time_centis(&game);
    let increment_centis =
        parse_broadcast_tc_centis(&time_control).and_then(|(_, increment)| increment);
    let board_number = parse_board_number(&game);
    let mut entry = LiveGameEntry {
        id: id.clone(),
        source: LiveSource::LichessServer,
        event: format!("Lichess {speed}"),
        url,
        tour_id: None,
        white,
        black,
        time_control,
        board_number,
        ongoing,
        status_text: v
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("live")
            .to_string(),
        pgn_round_id: None,
        refresh_target: (!id.is_empty()).then_some(LiveRefreshTarget::LichessGameId(id)),
        think_time_secs: None,
        initial_centis,
        increment_centis,
        game: None,
    };
    apply_live_metadata_to_game(&mut game, &entry);
    entry.game = Some(game);
    Ok(entry)
}

/// Fetch Lichess TV channels (standard chess only, batch-enriching both players,
/// clocks, titles, real names, and country flags).
pub fn fetch_lichess_tv_channels(_token: Option<&str>) -> Result<Vec<LiveGameEntry>> {
    let val = get_json("https://lichess.org/api/tv/channels", None)?;
    let raw = parse_lichess_tv_channels(&val);
    Ok(enrich_lichess_tv_entries(raw))
}

fn tv_channel_order(channel: &str) -> Option<(usize, &'static str)> {
    match channel.trim().to_ascii_lowercase().as_str() {
        "best" => Some((0, "Top Rated")),
        "classical" => Some((1, "Classical")),
        "rapid" => Some((2, "Rapid")),
        "blitz" => Some((3, "Blitz")),
        "bullet" => Some((4, "Bullet")),
        "ultrabullet" => Some((5, "UltraBullet")),
        _ => None,
    }
}

fn enrich_lichess_entries_profiles(entries: &mut [LiveGameEntry]) {
    let mut usernames = Vec::new();
    let mut seen_users = std::collections::HashSet::new();
    for entry in entries.iter() {
        for name in [&entry.white.name, &entry.black.name] {
            let key = name.trim().to_ascii_lowercase();
            if !key.is_empty()
                && key != "unknown"
                && key != "featured opponent"
                && seen_users.insert(key.clone())
            {
                usernames.push(key);
            }
        }
    }
    if usernames.is_empty() {
        return;
    }
    let agent = http_agent();
    if let Ok(resp) = agent
        .post("https://lichess.org/api/users")
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/json")
        .set("Content-Type", "text/plain")
        .send_string(&usernames.join(","))
        && let Ok(text) = resp.into_string()
        && let Ok(Value::Array(users)) = serde_json::from_str::<Value>(&text)
    {
        let mut profiles: std::collections::HashMap<String, (Option<String>, Option<String>)> =
            std::collections::HashMap::new();
        for u in users {
            let Some(id) = u
                .get("id")
                .and_then(Value::as_str)
                .map(|s| s.to_ascii_lowercase())
            else {
                continue;
            };
            let prof = u.get("profile").unwrap_or(&Value::Null);
            let real_name = prof
                .get("realName")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    let first = prof
                        .get("firstName")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let last = prof
                        .get("lastName")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let joined = format!("{first} {last}").trim().to_string();
                    (!joined.is_empty()).then_some(joined)
                });
            let flag = prof
                .get("flag")
                .and_then(Value::as_str)
                .and_then(crate::country::normalize)
                .map(|c| c.code().to_string());
            profiles.insert(id, (real_name, flag));
        }
        for entry in entries.iter_mut() {
            for side in [&mut entry.white, &mut entry.black] {
                if let Some((rn, fl)) = profiles.get(&side.name.trim().to_ascii_lowercase()) {
                    if side.real_name.is_none() {
                        side.real_name = rn.clone();
                    }
                    if side.country_code.is_none() {
                        side.country_code = fl.clone();
                    }
                }
            }
        }
    }
}

fn enrich_lichess_tv_entries(entries: Vec<LiveGameEntry>) -> Vec<LiveGameEntry> {
    let mut standard: Vec<(usize, &'static str, LiveGameEntry)> = entries
        .into_iter()
        .filter_map(|e| tv_channel_order(&e.time_control).map(|(ord, ch_lbl)| (ord, ch_lbl, e)))
        .collect();
    standard.sort_by_key(|(ord, _, _)| *ord);
    if standard.is_empty() {
        return Vec::new();
    }

    let ids: Vec<String> = {
        let mut seen = std::collections::HashSet::new();
        standard
            .iter()
            .filter(|(_, _, e)| seen.insert(e.id.clone()))
            .map(|(_, _, e)| e.id.clone())
            .collect()
    };

    let agent = http_agent();
    let mut full_by_id: std::collections::HashMap<String, LiveGameEntry> =
        std::collections::HashMap::new();
    if !ids.is_empty()
        && let Ok(resp) = agent
            .post(
                "https://lichess.org/api/games/export/_ids?pgnInJson=true&clocks=true&evals=false",
            )
            .set("User-Agent", USER_AGENT)
            .set("Accept", "application/x-ndjson")
            .set("Accept-Language", "en-US,en;q=0.9")
            .set("Content-Type", "text/plain")
            .send_string(&ids.join(","))
        && let Ok(body) = resp.into_string()
    {
        for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if let Ok(v) = serde_json::from_str::<Value>(line)
                && let Ok(parsed) = parse_lichess_game_json(&v)
            {
                full_by_id.insert(parsed.id.clone(), parsed);
            }
        }
    }

    let mut out = Vec::with_capacity(standard.len());
    for (_, ch_lbl, base) in standard {
        let entry = if let Some(mut full) = full_by_id.get(&base.id).cloned() {
            full.event = ch_lbl.to_string();
            full.ongoing = true;
            full
        } else {
            let mut e = base;
            e.event = ch_lbl.to_string();
            e
        };
        out.push(entry);
    }

    enrich_lichess_entries_profiles(&mut out);
    out
}

/// Parse NDJSON returned by `GET https://lichess.org/api/tv/{channel}?nb=N&clocks=true&pgnInJson=true`.
#[must_use]
pub fn parse_lichess_tv_channel_ndjson(body: &str, channel_label: &str) -> Vec<LiveGameEntry> {
    let mut out = Vec::new();
    for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Ok(v) = serde_json::from_str::<Value>(line)
            && let Ok(mut entry) = parse_lichess_game_json(&v)
        {
            entry.event = channel_label.to_string();
            out.push(entry);
        }
    }
    out
}

/// Fetch top live games for a specific Lichess TV channel (e.g. `best`, `blitz`, `classical`).
pub fn fetch_lichess_tv_channel_games(
    channel_slug: &str,
    channel_label: &str,
    nb: usize,
    token: Option<&str>,
) -> Result<Vec<LiveGameEntry>> {
    let slug = channel_slug.trim();
    if slug.is_empty() {
        bail!("Empty Lichess TV channel");
    }
    let url = format!(
        "https://lichess.org/api/tv/{}?nb={}&clocks=true&pgnInJson=true",
        percent_encode_path_segment(slug),
        nb.clamp(1, 30)
    );
    let mut req = http_agent()
        .get(&url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/x-ndjson")
        .set("Accept-Language", "en-US,en;q=0.9");
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    let body = req
        .call()
        .with_context(|| format!("Lichess TV channel request failed ({slug})"))?
        .into_string()
        .with_context(|| format!("reading Lichess TV channel response ({slug})"))?;
    let mut entries = parse_lichess_tv_channel_ndjson(&body, channel_label);
    enrich_lichess_entries_profiles(&mut entries);
    Ok(entries)
}

/// Approved Lichess live streamer returned by `GET /api/streamer/live`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LichessLiveStreamer {
    pub id: String,
    pub name: String,
    pub title: Option<PlayerTitle>,
    pub service: String,
    pub stream_status: String,
    pub stream_url: Option<String>,
    pub avatar_url: Option<String>,
    pub playing_game_id: Option<String>,
}

/// Parse `GET https://lichess.org/api/streamer/live` JSON array.
#[must_use]
pub fn parse_lichess_live_streamers(v: &Value) -> Vec<LichessLiveStreamer> {
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(name) = item
            .get("name")
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(name)
            .to_ascii_lowercase();
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .and_then(titles::normalize);
        let stream_obj = item.get("stream").unwrap_or(&Value::Null);
        let service = stream_obj
            .get("service")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let stream_status = stream_obj
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let streamer_obj = item.get("streamer").unwrap_or(&Value::Null);
        let stream_url = streamer_obj
            .get("twitch")
            .or_else(|| streamer_obj.get("youtube"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let avatar_url = streamer_obj
            .get("image")
            .or_else(|| item.get("avatar"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        out.push(LichessLiveStreamer {
            id,
            name: name.to_string(),
            title,
            service,
            stream_status,
            stream_url,
            avatar_url,
            playing_game_id: None,
        });
    }
    out
}

/// Fetch currently live Lichess streamers and batch-export active games for those currently playing.
pub fn fetch_lichess_live_streamers_games(
    _token: Option<&str>,
) -> Result<(Vec<LichessLiveStreamer>, Vec<LiveGameEntry>)> {
    let val = get_json("https://lichess.org/api/streamer/live", None)?;
    let mut streamers = parse_lichess_live_streamers(&val);
    if streamers.is_empty() {
        return Ok((streamers, Vec::new()));
    }
    let ids: Vec<String> = streamers.iter().take(30).map(|s| s.id.clone()).collect();
    if let Ok(playing) = fetch_lichess_users_playing_status(&ids) {
        let playing_map: HashMap<String, String> = playing
            .into_iter()
            .map(|(u, gid)| (u.trim().to_ascii_lowercase(), gid))
            .collect();
        for s in &mut streamers {
            if let Some(gid) = playing_map.get(&s.id) {
                s.playing_game_id = Some(gid.clone());
            }
        }
    }

    let mut game_ids = Vec::new();
    let mut seen_gids = std::collections::HashSet::new();
    let mut streamer_by_gid: HashMap<String, &LichessLiveStreamer> = HashMap::new();
    for s in &streamers {
        if let Some(ref gid) = s.playing_game_id
            && seen_gids.insert(gid.clone())
        {
            streamer_by_gid.insert(gid.clone(), s);
            game_ids.push(gid.clone());
            if game_ids.len() >= 12 {
                break;
            }
        }
    }

    let mut entries = Vec::new();
    if !game_ids.is_empty()
        && let Ok(resp) = http_agent()
            .post(
                "https://lichess.org/api/games/export/_ids?pgnInJson=true&clocks=true&evals=false",
            )
            .set("User-Agent", USER_AGENT)
            .set("Accept", "application/x-ndjson")
            .set("Accept-Language", "en-US,en;q=0.9")
            .set("Content-Type", "text/plain")
            .send_string(&game_ids.join(","))
        && let Ok(body) = resp.into_string()
    {
        for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if let Ok(v) = serde_json::from_str::<Value>(line)
                && let Ok(mut entry) = parse_lichess_game_json(&v)
            {
                if let Some(s) = streamer_by_gid.get(&entry.id) {
                    entry.event = format!("Stream · {}", s.name);
                    for side in [&mut entry.white, &mut entry.black] {
                        if side.name.eq_ignore_ascii_case(&s.name)
                            || side.name.eq_ignore_ascii_case(&s.id)
                        {
                            if side.avatar_url.is_none() {
                                side.avatar_url = s.avatar_url.clone();
                            }
                            if side.twitch_url.is_none() {
                                side.twitch_url = s.stream_url.clone();
                            }
                        }
                    }
                }
                entries.push(entry);
            }
        }
    }
    enrich_lichess_entries_profiles(&mut entries);
    Ok((streamers, entries))
}

/// Live presence & game state returned by [`fetch_lichess_user_live_status`].
#[derive(Clone, Debug)]
pub enum LichessUserLiveStatus {
    Playing(Box<LiveGameEntry>),
    NotPlaying {
        username: String,
        online: bool,
        title: Option<PlayerTitle>,
        profile_url: String,
    },
    NotFound(String),
    Error(String),
}

/// Parse `/api/users/status?ids=...&withGameIds=true` for a specific username.
/// Returns `(canonical_name, online, title, playing_game_id)`.
#[must_use]
pub fn parse_lichess_user_online_status(
    v: &Value,
    username: &str,
) -> Option<(String, bool, Option<PlayerTitle>, Option<String>)> {
    let arr = v.as_array()?;
    let target = username.trim();
    let item = arr
        .iter()
        .find(|entry| {
            entry
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| id.eq_ignore_ascii_case(target))
                || entry
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| name.eq_ignore_ascii_case(target))
        })
        .or_else(|| arr.first())?;
    let name = item
        .get("name")
        .or_else(|| item.get("id"))
        .and_then(Value::as_str)
        .unwrap_or(target)
        .to_string();
    let online = item.get("online").and_then(Value::as_bool).unwrap_or(false);
    let title = item
        .get("title")
        .and_then(Value::as_str)
        .and_then(titles::normalize);
    let playing_id = item
        .get("playingId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some((name, online, title, playing_id))
}

/// Look up whether a Lichess user is currently playing, online/idle, offline, or not found.
pub fn fetch_lichess_user_live_status(
    username: &str,
    token: Option<&str>,
) -> LichessUserLiveStatus {
    let user = username.trim();
    if user.is_empty() {
        return LichessUserLiveStatus::Error("Enter a Lichess username.".to_string());
    }
    if let Ok(mut entry) = fetch_lichess_user_current_game(user, token) {
        enrich_lichess_entries_profiles(std::slice::from_mut(&mut entry));
        return LichessUserLiveStatus::Playing(Box::new(entry));
    }
    let url = format!(
        "https://lichess.org/api/users/status?ids={}&withGameIds=true",
        percent_encode_path_segment(user)
    );
    match get_json(&url, token) {
        Ok(val) => {
            if let Some((canonical_name, online, title, playing_id)) =
                parse_lichess_user_online_status(&val, user)
            {
                if let Some(gid) = playing_id
                    && let Ok(mut entry) = fetch_lichess_game_full(&gid, token)
                {
                    enrich_lichess_entries_profiles(std::slice::from_mut(&mut entry));
                    return LichessUserLiveStatus::Playing(Box::new(entry));
                }
                let profile_url = format!("https://lichess.org/@/{canonical_name}");
                LichessUserLiveStatus::NotPlaying {
                    username: canonical_name,
                    online,
                    title,
                    profile_url,
                }
            } else if val.as_array().is_some_and(|a| a.is_empty()) {
                LichessUserLiveStatus::NotFound(user.to_string())
            } else {
                LichessUserLiveStatus::Error(format!("Unexpected status response for {user}."))
            }
        }
        Err(e) => LichessUserLiveStatus::Error(format!("{e:#}")),
    }
}

/// Fetch full live PGN + metadata + clocks for a specific Lichess game ID.
pub fn fetch_lichess_game_full(game_id: &str, _token: Option<&str>) -> Result<LiveGameEntry> {
    let url = format!(
        "https://lichess.org/game/export/{}?pgnInJson=true&clocks=true&evals=false",
        game_id.trim()
    );
    let val = get_json(&url, None)?;
    parse_lichess_game_json(&val)
}

/// Stream a live Lichess game in real time via `/api/stream/game/{id}` NDJSON.
/// Emits an initial catch-up snapshot and then one snapshot per incoming move/state line.
pub fn stream_lichess_game(
    game_id: &str,
    stop: Arc<AtomicBool>,
    mut on_update: impl FnMut(LiveStreamUpdate),
) {
    let gid = game_id.trim();
    if gid.is_empty() {
        on_update(LiveStreamUpdate::Error("Empty Lichess game ID".to_string()));
        return;
    }
    if stop.load(Ordering::Relaxed) {
        return;
    }
    let url = format!("https://lichess.org/api/stream/game/{gid}");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(90))
        .build();
    let resp = match agent
        .get(&url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/x-ndjson")
        .set("Accept-Language", "en-US,en;q=0.9")
        .call()
    {
        Ok(r) => r,
        Err(err) => {
            if !stop.load(Ordering::Relaxed) {
                on_update(LiveStreamUpdate::Error(format!("GET {url}: {err}")));
            }
            return;
        }
    };

    let mut reader = BufReader::new(resp.into_reader());
    let mut line = String::new();

    // Line 1: stream header JSON
    loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => return,
            Ok(_) => {
                if !line.trim().is_empty() {
                    break;
                }
            }
            Err(err) => {
                if !stop.load(Ordering::Relaxed) {
                    on_update(LiveStreamUpdate::Error(format!("Stream read error: {err}")));
                }
                return;
            }
        }
    }
    let Ok(header_val) = serde_json::from_str::<Value>(line.trim()) else {
        on_update(LiveStreamUpdate::Error(
            "Invalid Lichess stream header".to_string(),
        ));
        return;
    };
    let stream_variant = header_val
        .get("variant")
        .and_then(|v| v.get("key").or(Some(v)))
        .and_then(Value::as_str)
        .unwrap_or("standard");
    if !is_supported_standard_variant(stream_variant) {
        on_update(LiveStreamUpdate::Error(format!(
            "Variant '{stream_variant}' is not supported for live board replay."
        )));
        return;
    }

    let parse_side = |side: &str| -> LivePlayerInfo {
        let p = header_val
            .get("players")
            .and_then(|ps| ps.get(side))
            .unwrap_or(&Value::Null);
        let u = p.get("user").unwrap_or(&Value::Null);
        let name = u
            .get("name")
            .or_else(|| u.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_string();
        let title = u
            .get("title")
            .and_then(Value::as_str)
            .and_then(titles::normalize);
        let flair = u.get("flair").and_then(Value::as_str).map(str::to_string);
        let rating = p.get("rating").and_then(Value::as_u64).map(|r| r as u32);
        LivePlayerInfo {
            name,
            title,
            rating,
            fide_id: None,
            country_code: None,
            flair,
            avatar_url: None,
            twitch_url: None,
            real_name: None,
            clock: None,
        }
    };

    let mut white = parse_side("white");
    let mut black = parse_side("black");
    let speed = header_val
        .get("speed")
        .and_then(Value::as_str)
        .unwrap_or("live")
        .to_string();
    let mut initial_centis = header_val
        .get("clock")
        .and_then(|c| c.get("initial"))
        .and_then(Value::as_u64)
        .map(|s| s * 100);
    let increment_centis = header_val
        .get("clock")
        .and_then(|c| c.get("increment"))
        .and_then(Value::as_u64)
        .unwrap_or(0)
        * 100;
    let tc_header = match (initial_centis, increment_centis) {
        (Some(init), inc) => format!("{}+{}", init / 100, inc / 100),
        _ => speed.clone(),
    };
    let stream_date = header_val
        .get("createdAt")
        .and_then(Value::as_i64)
        .and_then(pgn_date_from_epoch_ms)
        .unwrap_or_else(current_utc_pgn_date);
    let mut headers = vec![
        ("Event".to_string(), format!("Lichess {speed}")),
        ("Site".to_string(), format!("https://lichess.org/{gid}")),
        ("Date".to_string(), stream_date),
        ("White".to_string(), white.name.clone()),
        ("Black".to_string(), black.name.clone()),
        ("Result".to_string(), "*".to_string()),
        ("TimeControl".to_string(), tc_header.clone()),
    ];
    if let Some(t) = white.title {
        headers.push(("WhiteTitle".to_string(), t.short().to_string()));
    }
    if let Some(t) = black.title {
        headers.push(("BlackTitle".to_string(), t.short().to_string()));
    }
    if let Some(r) = white.rating {
        headers.push(("WhiteElo".to_string(), r.to_string()));
    }
    if let Some(r) = black.rating {
        headers.push(("BlackElo".to_string(), r.to_string()));
    }

    let is_chess960 = matches!(
        stream_variant.trim().to_ascii_lowercase().as_str(),
        "chess960" | "fischerandom"
    );
    let castling_mode = if is_chess960 {
        CastlingMode::Chess960
    } else {
        CastlingMode::Standard
    };
    if is_chess960 {
        headers.push(("Variant".to_string(), "Chess960".to_string()));
    }
    let raw_initial_fen = header_val
        .get("initialFen")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let start_pos = match raw_initial_fen {
        Some(fen_str) if !fen_str.eq_ignore_ascii_case("startpos") => {
            if let Ok(fen) = Fen::from_ascii(fen_str.as_bytes())
                && let Ok(parsed) = fen.into_position(castling_mode)
            {
                if is_chess960
                    || !fen_str.starts_with("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -")
                {
                    headers.push(("SetUp".to_string(), "1".to_string()));
                    headers.push(("FEN".to_string(), fen_str.to_string()));
                }
                parsed
            } else {
                Fen::from_ascii(b"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
                    .ok()
                    .and_then(|f| f.into_position(castling_mode).ok())
                    .unwrap_or_default()
            }
        }
        _ if is_chess960 => {
            Fen::from_ascii(b"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
                .ok()
                .and_then(|f| f.into_position(CastlingMode::Chess960).ok())
                .unwrap_or_default()
        }
        _ => Chess::default(),
    };

    let mut game = Game {
        headers,
        nodes: vec![Node {
            mv: None,
            comment: String::new(),
            clock: None,
            eval: None,
            shapes: Vec::new(),
            nags: Vec::new(),
            parent: None,
            children: Vec::new(),
            pos: start_pos,
        }],
        errors: Vec::new(),
    };
    let mut tip_idx = 0usize;
    let mut white_centis = initial_centis;
    let mut black_centis = initial_centis;
    let mut had_error = false;
    let mut ongoing = true;
    let mut status_text = "started".to_string();
    let stream_started = Instant::now();
    let mut initial_emitted = false;
    let mut last_line_time = Instant::now();

    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => {
                ongoing = false;
                break;
            }
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    if !initial_emitted && !game.nodes[0].children.is_empty() {
                        initial_emitted = true;
                        white.clock = white_centis.map(|c| Clock { centis: c });
                        black.clock = black_centis.map(|c| Clock { centis: c });
                        let entry = LiveGameEntry {
                            id: gid.to_string(),
                            source: LiveSource::LichessServer,
                            event: format!("Lichess {speed}"),
                            url: format!("https://lichess.org/{gid}"),
                            tour_id: None,
                            white: white.clone(),
                            black: black.clone(),
                            time_control: tc_header.clone(),
                            board_number: None,
                            ongoing,
                            status_text: status_text.clone(),
                            pgn_round_id: None,
                            refresh_target: Some(LiveRefreshTarget::LichessGameId(gid.to_string())),
                            think_time_secs: None,
                            initial_centis,
                            increment_centis: Some(increment_centis),
                            game: Some(game.clone()),
                        };
                        on_update(LiveStreamUpdate::Snapshot {
                            entry,
                            initial_centis,
                            increment_centis,
                            white_centis,
                            black_centis,
                            ongoing,
                        });
                    }
                    continue;
                }
                let Ok(ev) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                if let Some(wc) = ev.get("wc").and_then(Value::as_u64) {
                    white_centis = Some(wc * 100);
                    if initial_centis.is_none() && tip_idx == 0 {
                        initial_centis = Some(wc * 100);
                    }
                }
                if let Some(bc) = ev.get("bc").and_then(Value::as_u64) {
                    black_centis = Some(bc * 100);
                    if initial_centis.is_none() && tip_idx == 0 {
                        initial_centis = Some(bc * 100);
                    }
                }
                let mut move_applied = false;
                if let Some(lm) = ev.get("lm").and_then(Value::as_str)
                    && let Ok(uci) = UciMove::from_ascii(lm.as_bytes())
                {
                    let cur_pos = game.nodes[tip_idx].pos.clone();
                    if let Ok(mv) = uci.to_move(&cur_pos) {
                        let mover_color = cur_pos.turn();
                        let move_num = cur_pos.fullmoves().get();
                        let san = SanPlus::from_move(cur_pos.clone(), mv).to_string();
                        let next_pos = cur_pos.play_unchecked(mv);
                        let clk = match mover_color {
                            Color::White => white_centis.map(|c| Clock { centis: c }),
                            Color::Black => black_centis.map(|c| Clock { centis: c }),
                        };
                        let new_idx = game.nodes.len();
                        game.nodes.push(Node {
                            mv: Some(Ply {
                                san,
                                uci: lm.to_string(),
                                number: move_num,
                                color: mover_color,
                            }),
                            comment: String::new(),
                            clock: clk,
                            eval: None,
                            shapes: Vec::new(),
                            nags: Vec::new(),
                            parent: Some(tip_idx),
                            children: Vec::new(),
                            pos: next_pos,
                        });
                        game.nodes[tip_idx].children.push(new_idx);
                        tip_idx = new_idx;
                        move_applied = true;
                    }
                } else if tip_idx == 0
                    && let Some(fen_str) = ev.get("fen").and_then(Value::as_str)
                    && let Ok(fen) = Fen::from_ascii(fen_str.as_bytes())
                    && let Ok(parsed_pos) = fen.into_position(castling_mode)
                    && !fen_str
                        .trim()
                        .starts_with("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -")
                {
                    game.nodes[0].pos = parsed_pos;
                    game.set_header("SetUp", "1".to_string());
                    game.set_header("FEN", fen_str.to_string());
                }

                if let Some(st_obj) = ev.get("status") {
                    if let Some(name) = st_obj.get("name").and_then(Value::as_str) {
                        status_text = name.to_string();
                    } else if let Some(s) = st_obj.as_str() {
                        status_text = s.to_string();
                    }
                    let finished_status = matches!(
                        status_text.as_str(),
                        "mate"
                            | "resign"
                            | "stalemate"
                            | "timeout"
                            | "draw"
                            | "outoftime"
                            | "cheat"
                            | "noStart"
                            | "aborted"
                            | "variantEnd"
                    );
                    if finished_status {
                        ongoing = false;
                        let res = match ev.get("winner").and_then(Value::as_str) {
                            Some("white") => "1-0",
                            Some("black") => "0-1",
                            _ if status_text == "aborted" || status_text == "noStart" => "*",
                            _ => "1/2-1/2",
                        };
                        game.set_header("Result", res.to_string());
                    }
                }

                let elapsed_since_last = last_line_time.elapsed();
                last_line_time = Instant::now();
                let should_emit = if !initial_emitted {
                    // During initial history burst (<200ms since stream opened), emit once burst settles or after 300ms
                    elapsed_since_last > Duration::from_millis(40)
                        || stream_started.elapsed() > Duration::from_millis(300)
                        || !ongoing
                } else {
                    move_applied || !ongoing || ev.get("wc").is_some() || ev.get("bc").is_some()
                };
                if should_emit {
                    initial_emitted = true;
                    white.clock = white_centis.map(|c| Clock { centis: c });
                    black.clock = black_centis.map(|c| Clock { centis: c });
                    let entry = LiveGameEntry {
                        id: gid.to_string(),
                        source: LiveSource::LichessServer,
                        event: format!("Lichess {speed}"),
                        url: format!("https://lichess.org/{gid}"),
                        tour_id: None,
                        white: white.clone(),
                        black: black.clone(),
                        time_control: tc_header.clone(),
                        board_number: None,
                        ongoing,
                        status_text: status_text.clone(),
                        pgn_round_id: None,
                        refresh_target: Some(LiveRefreshTarget::LichessGameId(gid.to_string())),
                        think_time_secs: None,
                        initial_centis,
                        increment_centis: Some(increment_centis),
                        game: Some(game.clone()),
                    };
                    on_update(LiveStreamUpdate::Snapshot {
                        entry,
                        initial_centis,
                        increment_centis,
                        white_centis,
                        black_centis,
                        ongoing,
                    });
                }
                if let Some(rematch_id) = ev
                    .get("rematch")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && *s != gid)
                {
                    on_update(LiveStreamUpdate::Rematch(rematch_id.to_string()));
                }
                if !ongoing {
                    break;
                }
            }
            Err(err) => {
                had_error = true;
                if !stop.load(Ordering::Relaxed) {
                    on_update(LiveStreamUpdate::Error(format!("Stream closed: {err}")));
                }
                break;
            }
        }
    }
    if !initial_emitted && !had_error && !stop.load(Ordering::Relaxed) {
        white.clock = white_centis.map(|c| Clock { centis: c });
        black.clock = black_centis.map(|c| Clock { centis: c });
        let entry = LiveGameEntry {
            id: gid.to_string(),
            source: LiveSource::LichessServer,
            event: format!("Lichess {speed}"),
            url: format!("https://lichess.org/{gid}"),
            tour_id: None,
            white,
            black,
            time_control: tc_header,
            board_number: None,
            ongoing,
            status_text,
            pgn_round_id: None,
            refresh_target: Some(LiveRefreshTarget::LichessGameId(gid.to_string())),
            think_time_secs: None,
            initial_centis,
            increment_centis: Some(increment_centis),
            game: Some(game),
        };
        on_update(LiveStreamUpdate::Snapshot {
            entry,
            initial_centis,
            increment_centis,
            white_centis,
            black_centis,
            ongoing,
        });
    }
}

/// Fetch the currently running Lichess server game for `username`.
pub fn fetch_lichess_user_current_game(
    username: &str,
    token: Option<&str>,
) -> Result<LiveGameEntry> {
    let user = username.trim();
    if user.is_empty() {
        bail!("Enter a Lichess username.");
    }
    let url = format!(
        "https://lichess.org/api/user/{}/current-game?pgnInJson=true&clocks=true",
        user
    );
    let val = get_json(&url, token)?;
    parse_lichess_game_json(&val)
}

fn players_match_pair(a1: &str, a2: &str, b1: &str, b2: &str) -> bool {
    let a1 = a1.trim();
    let a2 = a2.trim();
    let b1 = b1.trim();
    let b2 = b2.trim();
    !a1.is_empty()
        && !a2.is_empty()
        && ((a1.eq_ignore_ascii_case(b1) && a2.eq_ignore_ascii_case(b2))
            || (a1.eq_ignore_ascii_case(b2) && a2.eq_ignore_ascii_case(b1)))
}

/// Poll Lichess for a rematch spawned from `finished_game_id` (via the game's
/// `rematch` field or either player's active current game against the same opponent).
pub fn poll_lichess_rematch(
    finished_game_id: &str,
    white_user: &str,
    black_user: &str,
    token: Option<&str>,
) -> Option<LiveGameEntry> {
    let gid = finished_game_id.trim();
    if !gid.is_empty() {
        let export_url =
            format!("https://lichess.org/game/export/{gid}?pgnInJson=true&clocks=true&evals=false");
        if let Ok(val) = get_json(&export_url, None)
            && let Some(rematch_id) = val
                .get("rematch")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != gid)
            && let Ok(entry) = fetch_lichess_game_full(rematch_id, token)
        {
            return Some(entry);
        }
    }
    for player in [white_user, black_user] {
        let trimmed = player.trim();
        if trimmed.is_empty() || trimmed == "?" || trimmed.eq_ignore_ascii_case("Featured opponent")
        {
            continue;
        }
        if let Ok(entry) = fetch_lichess_user_current_game(trimmed, token)
            && entry.ongoing
            && entry.id != gid
            && players_match_pair(&entry.white.name, &entry.black.name, white_user, black_user)
        {
            return Some(entry);
        }
    }
    None
}

/// Poll Chess.com for a newer game between `white_user` and `black_user`
/// strictly newer than `prev_game_url` in the player's current monthly archive.
pub fn poll_chesscom_rematch(
    prev_game_url: &str,
    white_user: &str,
    black_user: &str,
) -> Option<LiveGameEntry> {
    let prev = prev_game_url.trim();
    let user = [white_user, black_user]
        .into_iter()
        .map(str::trim)
        .find(|u| !u.is_empty() && *u != "?")?;
    let entries = fetch_chesscom_live_games(Some(user)).ok()?;
    for entry in entries {
        if !prev.is_empty() && entry.url == prev {
            break;
        }
        if players_match_pair(&entry.white.name, &entry.black.name, white_user, black_user) {
            return Some(entry);
        }
    }
    None
}

/// Parse Chess.com `/pub/player/{user}` profile metadata.
#[must_use]
pub fn parse_chesscom_profile(v: &Value) -> LivePlayerInfo {
    let name = v
        .get("username")
        .or_else(|| v.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let real_name = v
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && !s.eq_ignore_ascii_case(&name)
                && crate::online::is_plausible_human_name(s)
        })
        .map(str::to_string);
    let title = v
        .get("title")
        .and_then(Value::as_str)
        .and_then(titles::normalize);
    let avatar_url = v
        .get("avatar")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let country_code = v
        .get("country")
        .and_then(Value::as_str)
        .and_then(|url| url.rsplit('/').next())
        .and_then(|iso2| country::normalize(iso2).map(|c| c.code.to_string()));
    LivePlayerInfo {
        name,
        real_name,
        title,
        rating: None,
        fide_id: None,
        country_code,
        flair: None,
        avatar_url,
        twitch_url: None,
        clock: None,
    }
}

/// Parse live Chess.com streamers (`/pub/streamers`) and leaderboard entries.
#[must_use]
pub fn parse_chesscom_streamers(v: &Value) -> Vec<LivePlayerInfo> {
    let Some(arr) = v.get("streamers").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter(|s| s.get("is_live").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|s| {
            let username = s.get("username").and_then(Value::as_str)?.to_string();
            Some(LivePlayerInfo {
                name: username,
                title: s
                    .get("title")
                    .and_then(Value::as_str)
                    .and_then(titles::normalize),
                rating: None,
                fide_id: None,
                country_code: None,
                flair: Some("LIVE".to_string()),
                avatar_url: s.get("avatar").and_then(Value::as_str).map(str::to_string),
                twitch_url: s
                    .get("twitch_url")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|u| u.starts_with("https://"))
                    .map(str::to_string),
                real_name: None,
                clock: None,
            })
        })
        .collect()
}

/// Fetch Chess.com live/recent games for a player (with avatars, titles, flags & clocks),
/// or featured live Chess.com streamers/masters when `username_opt` is empty.
pub fn fetch_chesscom_live_games(username_opt: Option<&str>) -> Result<Vec<LiveGameEntry>> {
    let target_users: Vec<LivePlayerInfo> =
        if let Some(u) = username_opt.map(str::trim).filter(|s| !s.is_empty()) {
            let prof_url = format!(
                "https://api.chess.com/pub/player/{}",
                u.to_ascii_lowercase()
            );
            let mut p = get_json(&prof_url, None)
                .map(|v| parse_chesscom_profile(&v))
                .unwrap_or_else(|_| LivePlayerInfo {
                    name: u.to_string(),
                    ..Default::default()
                });
            if p.name.is_empty() {
                p.name = u.to_string();
            }
            vec![p]
        } else {
            let streamers_val = get_json("https://api.chess.com/pub/streamers", None)?;
            let mut live = parse_chesscom_streamers(&streamers_val);
            live.truncate(6);
            live
        };

    let mut profiles: HashMap<String, LivePlayerInfo> = HashMap::new();
    for u in &target_users {
        profiles.insert(u.name.to_ascii_lowercase(), u.clone());
    }

    let mut entries = Vec::new();
    for user in &target_users {
        let arch_url = format!(
            "https://api.chess.com/pub/player/{}/games/archives",
            user.name.to_ascii_lowercase()
        );
        let Ok(arch_val) = get_json(&arch_url, None) else {
            continue;
        };
        let Some(latest_url) = arch_val
            .get("archives")
            .and_then(Value::as_array)
            .and_then(|arr| arr.last())
            .and_then(Value::as_str)
        else {
            continue;
        };
        let Ok(games_val) = get_json(latest_url, None) else {
            continue;
        };
        let Some(games_arr) = games_val.get("games").and_then(Value::as_array) else {
            continue;
        };
        for item in games_arr
            .iter()
            .rev()
            .take(if username_opt.is_some() { 15 } else { 2 })
        {
            let Some(pgn_str) = item.get("pgn").and_then(Value::as_str) else {
                continue;
            };
            let Ok(parsed) = parse_pgn(pgn_str.as_bytes()) else {
                continue;
            };
            let Some(mut game) = parsed.into_iter().next() else {
                continue;
            };
            let game_url = item
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("https://www.chess.com")
                .to_string();
            let tc = item
                .get("time_control")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let time_class = item
                .get("time_class")
                .and_then(Value::as_str)
                .unwrap_or("live");
            let mut entry = game_to_live_entry(
                game.clone(),
                LiveSource::ChessComLive,
                game_url,
                false,
                None,
                Some(LiveRefreshTarget::ChessComPlayer(user.name.clone())),
            );
            entry.time_control = format!("{time_class} {tc}").trim().to_string();
            entry.event = format!("Chess.com {}", time_class);
            if let Some(p) = profiles.get(&entry.white.name.to_ascii_lowercase()) {
                entry.white.real_name = entry
                    .white
                    .real_name
                    .clone()
                    .or_else(|| p.real_name.clone());
                entry.white.avatar_url = p.avatar_url.clone();
                entry.white.title = entry.white.title.or(p.title);
                entry.white.country_code = entry
                    .white
                    .country_code
                    .clone()
                    .or_else(|| p.country_code.clone());
                entry.white.flair = entry.white.flair.clone().or_else(|| p.flair.clone());
            }
            if let Some(p) = profiles.get(&entry.black.name.to_ascii_lowercase()) {
                entry.black.real_name = entry
                    .black
                    .real_name
                    .clone()
                    .or_else(|| p.real_name.clone());
                entry.black.avatar_url = p.avatar_url.clone();
                entry.black.title = entry.black.title.or(p.title);
                entry.black.country_code = entry
                    .black
                    .country_code
                    .clone()
                    .or_else(|| p.country_code.clone());
                entry.black.flair = entry.black.flair.clone().or_else(|| p.flair.clone());
            }
            apply_live_metadata_to_game(&mut game, &entry);
            entry.game = Some(game);
            entries.push(entry);
        }
    }
    Ok(entries)
}

/// Download and disk-cache an avatar URL (`~/.cache/brett/live_avatars/`) and
/// decode into RGBA8 pixels `(bytes, width, height)`.
pub fn fetch_avatar_rgba(url: &str) -> Option<(Vec<u8>, u32, u32)> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cache_dir = dirs_avatar_cache();
    let _ = fs::create_dir_all(&cache_dir);
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in trimmed.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    let cache_path = cache_dir.join(format!("{hash:016x}.img"));
    let raw = if let Ok(cached) = fs::read(&cache_path)
        && !cached.is_empty()
    {
        cached
    } else {
        let resp = http_agent()
            .get(trimmed)
            .set("User-Agent", USER_AGENT)
            .call()
            .ok()?;
        let mut buf = Vec::new();
        resp.into_reader()
            .take(2 * 1024 * 1024)
            .read_to_end(&mut buf)
            .ok()?;
        if !buf.is_empty() {
            let _ = fs::write(&cache_path, &buf);
        }
        buf
    };
    let dyn_img = image::load_from_memory(&raw).ok()?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((rgba.into_raw(), w, h))
}

fn dirs_avatar_cache() -> PathBuf {
    crate::settings::cache_dir()
        .unwrap_or_else(|| std::env::temp_dir().join("brett"))
        .join("live_avatars")
}

/// Persistent watchlist for starred players/rounds and desktop alerts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveWatchlist {
    pub players: Vec<String>,
    pub rounds: Vec<String>,
    pub desktop_notifications: bool,
}

impl Default for LiveWatchlist {
    fn default() -> Self {
        Self {
            players: Vec::new(),
            rounds: Vec::new(),
            desktop_notifications: true,
        }
    }
}

impl LiveWatchlist {
    #[must_use]
    pub fn is_player_watched(&self, name: &str) -> bool {
        let needle = name.trim();
        if needle.is_empty() {
            return false;
        }
        let needle_key = crate::players::player_key(needle);
        self.players.iter().any(|p| {
            p.eq_ignore_ascii_case(needle)
                || (needle_key.is_some() && crate::players::player_key(p) == needle_key)
        })
    }

    pub fn toggle_player(&mut self, name: &str) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let needle_key = crate::players::player_key(trimmed);
        if let Some(pos) = self.players.iter().position(|p| {
            p.eq_ignore_ascii_case(trimmed)
                || (needle_key.is_some() && crate::players::player_key(p) == needle_key)
        }) {
            self.players.remove(pos);
            false
        } else {
            self.players.push(trimmed.to_string());
            true
        }
    }

    #[must_use]
    pub fn is_round_watched(&self, round_id: &str) -> bool {
        let needle = round_id.trim();
        !needle.is_empty() && self.rounds.iter().any(|r| r == needle)
    }

    pub fn toggle_round(&mut self, round_id: &str) -> bool {
        let trimmed = round_id.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(pos) = self.rounds.iter().position(|r| r == trimmed) {
            self.rounds.remove(pos);
            false
        } else {
            self.rounds.push(trimmed.to_string());
            true
        }
    }

    /// Set whether a round is watched, returning `true` when the watchlist changed.
    pub fn set_round_watched(&mut self, round_id: &str, watched: bool) -> bool {
        let trimmed = round_id.trim();
        if trimmed.is_empty() {
            return false;
        }
        let existing = self.rounds.iter().position(|r| r == trimmed);
        match (watched, existing) {
            (true, None) => {
                self.rounds.push(trimmed.to_string());
                true
            }
            (false, Some(pos)) => {
                self.rounds.remove(pos);
                true
            }
            _ => false,
        }
    }

    /// Set several rounds to the same watched state, returning how many rounds changed.
    pub fn set_rounds_watched(&mut self, round_ids: &[String], watched: bool) -> usize {
        round_ids
            .iter()
            .filter(|round_id| self.set_round_watched(round_id, watched))
            .count()
    }

    /// Remove a round from the watchlist, returning `true` if it was present.
    pub fn remove_round(&mut self, round_id: &str) -> bool {
        self.set_round_watched(round_id, false)
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&serde_json::json!({
            "players": self.players,
            "rounds": self.rounds,
            "desktop_notifications": self.desktop_notifications,
        }))
        .unwrap_or_else(|_| "{}".to_string())
    }

    #[must_use]
    pub fn from_json(text: &str) -> Self {
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return Self::default();
        };
        let players = v
            .get("players")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let rounds = v
            .get("rounds")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let desktop_notifications = v
            .get("desktop_notifications")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        Self {
            players,
            rounds,
            desktop_notifications,
        }
    }
}

#[must_use]
pub fn live_watchlist_path() -> Option<PathBuf> {
    crate::settings::config_dir().map(|dir| dir.join("live_watchlist.json"))
}

#[must_use]
pub fn load_live_watchlist() -> LiveWatchlist {
    live_watchlist_path()
        .and_then(|p| crate::settings::read_with_backup_json(&p))
        .map(|text| LiveWatchlist::from_json(&text))
        .unwrap_or_default()
}

pub fn save_live_watchlist(watchlist: &LiveWatchlist) -> anyhow::Result<()> {
    let path = live_watchlist_path()
        .ok_or_else(|| anyhow::anyhow!("No config directory for live watchlist"))?;
    crate::settings::write_atomic_with_backup(&path, &watchlist.to_json())
}

/// Returns `true` when an upcoming round starts within `lead_secs` seconds of `now_ms`.
#[must_use]
pub fn upcoming_round_notification_due(
    starts_at_ms: Option<i64>,
    now_ms: i64,
    lead_secs: i64,
) -> bool {
    let Some(ts) = starts_at_ms else {
        return false;
    };
    let delta_secs = ts.saturating_sub(now_ms) / 1000;
    delta_secs > 0 && delta_secs <= lead_secs
}

/// Snapshot of a broadcast round's metadata and whether any games have left the
/// initial position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BroadcastRoundActivity {
    pub round_id: String,
    pub tour_name: String,
    pub round_name: String,
    pub ongoing: bool,
    pub finished: bool,
    pub total_games: usize,
    pub games_with_moves: usize,
}

impl BroadcastRoundActivity {
    #[must_use]
    pub fn has_moves_started(&self) -> bool {
        self.games_with_moves > 0
    }
}

/// Parse Lichess `/api/broadcast/-/-/{round_id}` JSON into round activity.
#[must_use]
pub fn parse_broadcast_round_activity(round_id: &str, json: &Value) -> BroadcastRoundActivity {
    let tour_name = json
        .pointer("/tour/name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Broadcast")
        .to_string();
    let round_name = json
        .pointer("/round/name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(round_id)
        .to_string();
    let ongoing = json
        .pointer("/round/ongoing")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let finished = json
        .pointer("/round/finished")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let games = json.get("games").and_then(Value::as_array);
    let total_games = games.map_or(0, Vec::len);
    let games_with_moves = games.map_or(0, |games| {
        games
            .iter()
            .filter(|g| {
                let has_last_move = g
                    .get("lastMove")
                    .and_then(Value::as_str)
                    .is_some_and(|m| !m.trim().is_empty());
                // A Chess960/custom game at move 0 has a non-standard board layout but still
                // starts at White to move on fullmove 1 (`... w ... 1`). Checking turn/fullmove
                // avoids false positives on Chess960 pairings before any move is played.
                let advanced_fen = g.get("fen").and_then(Value::as_str).is_some_and(|f| {
                    let mut parts = f.split_whitespace();
                    let board = parts.next().unwrap_or("");
                    let turn = parts.next().unwrap_or("w");
                    let fullmove = parts
                        .nth(3)
                        .and_then(|n| n.parse::<u32>().ok())
                        .unwrap_or(1);
                    !board.is_empty() && (turn == "b" || fullmove > 1)
                });
                has_last_move || advanced_fen
            })
            .count()
    });
    BroadcastRoundActivity {
        round_id: round_id.to_string(),
        tour_name,
        round_name,
        ongoing,
        finished,
        total_games,
        games_with_moves,
    }
}

/// Fetch metadata for up to 24 watched round IDs and report which ones have
/// games that have started moving.
#[must_use]
pub fn check_watched_rounds_moves_started(round_ids: &[String]) -> Vec<BroadcastRoundActivity> {
    let mut out = Vec::new();
    let mut checked = 0usize;
    for raw_id in round_ids {
        if checked >= 24 {
            break;
        }
        let rid = raw_id.trim();
        if rid.is_empty() {
            continue;
        }
        checked += 1;
        if let Ok(meta) = fetch_lichess_broadcast_round_meta(rid) {
            out.push(parse_broadcast_round_activity(rid, &meta));
        }
    }
    out
}

/// A tiebreak entry returned by Lichess broadcast player stats.
#[derive(Clone, Debug, PartialEq)]
pub struct BroadcastTiebreak {
    pub code: String,
    pub description: String,
    pub points: f64,
}

/// One game entry inside a player's Lichess broadcast tournament statistics.
#[derive(Clone, Debug, PartialEq)]
pub struct BroadcastPlayerGame {
    pub round_id: String,
    pub game_id: String,
    pub opponent_name: String,
    pub opponent_title: Option<PlayerTitle>,
    pub opponent_rating: Option<u32>,
    pub opponent_fide_id: Option<u64>,
    pub opponent_fed: Option<String>,
    pub color: Color,
    pub points: String,
    pub rating_diff: Option<i32>,
}

/// Full player statistics for a Lichess broadcast tournament.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveBroadcastPlayerStats {
    pub tour_id: String,
    pub tour_name: String,
    pub player_id: String,
    pub name: String,
    pub title: Option<PlayerTitle>,
    pub rating: Option<u32>,
    pub fide_id: Option<u64>,
    pub fed: Option<String>,
    pub birth_year: Option<i32>,
    pub rank: Option<u32>,
    pub played: u32,
    pub score: f64,
    pub rating_diff: Option<i32>,
    pub performance: Option<u32>,
    pub performance_uncertain: bool,
    pub fide_standard: Option<u16>,
    pub fide_rapid: Option<u16>,
    pub fide_blitz: Option<u16>,
    pub tiebreaks: Vec<BroadcastTiebreak>,
    pub games: Vec<BroadcastPlayerGame>,
}

/// One rating category from Lichess `/api/user/{username}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LichessPerfStat {
    pub label: String,
    pub rating: u32,
    pub games: u32,
    pub prog: i32,
    pub provisional: bool,
}

/// Online profile statistics from Lichess `/api/user/{username}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveLichessUserStats {
    pub username: String,
    pub real_name: Option<String>,
    pub title: Option<PlayerTitle>,
    pub country_code: Option<String>,
    pub location: Option<String>,
    pub bio: Option<String>,
    pub fide_rating: Option<u16>,
    pub url: String,
    pub total_games: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub perfs: Vec<LichessPerfStat>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LivePlayerStats {
    Broadcast(LiveBroadcastPlayerStats),
    LichessUser(LiveLichessUserStats),
}

fn percent_encode_path_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            let hi = b >> 4;
            let lo = b & 0x0f;
            out.push(
                char::from_digit(u32::from(hi), 16)
                    .unwrap_or('0')
                    .to_ascii_uppercase(),
            );
            out.push(
                char::from_digit(u32::from(lo), 16)
                    .unwrap_or('0')
                    .to_ascii_uppercase(),
            );
        }
    }
    out
}

/// Extract a Lichess broadcast tournament ID from a 2-segment tour URL
/// (`https://lichess.org/broadcast/{slug}/{tour_id}`). Round URLs with 3+
/// segments return `None` because their final segment is a round ID.
#[must_use]
pub fn extract_broadcast_tour_id_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim().trim_end_matches('/');
    let after = trimmed.split("/broadcast/").nth(1)?;
    let parts: Vec<&str> = after.split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [tour_id] if *tour_id != "-" => Some((*tour_id).to_string()),
        [_, tour_id] if *tour_id != "-" => Some((*tour_id).to_string()),
        _ => None,
    }
}

/// Parse a Lichess broadcast player JSON response (detail or list item).
pub fn parse_lichess_broadcast_player_stats(
    tour_id: &str,
    tour_name: &str,
    player_id: &str,
    v: &Value,
) -> Result<LiveBroadcastPlayerStats> {
    let name = v
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .context("broadcast player JSON missing `name`")?
        .to_string();
    let title = v
        .get("title")
        .and_then(Value::as_str)
        .and_then(titles::normalize);
    let rating = v.get("rating").and_then(Value::as_u64).map(|r| r as u32);
    let fide_id = v.get("fideId").and_then(Value::as_u64).filter(|&id| id > 0);
    let fed = v
        .get("fed")
        .and_then(Value::as_str)
        .and_then(|c| country::normalize(c).map(|co| co.code.to_string()));
    let played = v.get("played").and_then(Value::as_u64).unwrap_or(0) as u32;
    let score = v.get("score").and_then(Value::as_f64).unwrap_or(0.0);
    let rank = v.get("rank").and_then(Value::as_u64).map(|r| r as u32);
    let rating_diff = v
        .get("ratingDiffs")
        .and_then(Value::as_object)
        .and_then(|m| {
            m.get("standard")
                .or_else(|| m.values().next())
                .and_then(Value::as_i64)
        })
        .map(|d| d as i32);
    let perf_obj = v
        .get("performances")
        .and_then(Value::as_object)
        .and_then(|m| m.get("standard").or_else(|| m.values().next()));
    let performance = perf_obj
        .and_then(|p| p.get("rating"))
        .and_then(Value::as_u64)
        .map(|r| r as u32);
    let performance_uncertain = perf_obj
        .and_then(|p| p.get("isUncertain"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let fide_obj = v.get("fide");
    let birth_year = fide_obj
        .and_then(|f| f.get("year"))
        .and_then(Value::as_i64)
        .map(|y| y as i32);
    let fide_ratings = fide_obj.and_then(|f| f.get("ratings"));
    let fide_standard = fide_ratings
        .and_then(|r| r.get("standard"))
        .and_then(Value::as_u64)
        .map(|r| r as u16);
    let fide_rapid = fide_ratings
        .and_then(|r| r.get("rapid"))
        .and_then(Value::as_u64)
        .map(|r| r as u16);
    let fide_blitz = fide_ratings
        .and_then(|r| r.get("blitz"))
        .and_then(Value::as_u64)
        .map(|r| r as u16);
    let tiebreaks = v
        .get("tiebreaks")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|tb| {
                    let code = tb
                        .get("extendedCode")
                        .and_then(Value::as_str)?
                        .trim()
                        .to_string();
                    let description = tb
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or(&code)
                        .to_string();
                    let points = tb.get("points").and_then(Value::as_f64)?;
                    Some(BroadcastTiebreak {
                        code,
                        description,
                        points,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let games = v
        .get("games")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|g| {
                    let round_id = g.get("round").and_then(Value::as_str)?.trim().to_string();
                    let game_id = g.get("id").and_then(Value::as_str)?.trim().to_string();
                    let opp = g.get("opponent").unwrap_or(&Value::Null);
                    let opponent_name = opp
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("?")
                        .trim()
                        .to_string();
                    let opponent_title = opp
                        .get("title")
                        .and_then(Value::as_str)
                        .and_then(titles::normalize);
                    let opponent_rating =
                        opp.get("rating").and_then(Value::as_u64).map(|r| r as u32);
                    let opponent_fide_id = opp
                        .get("fideId")
                        .and_then(Value::as_u64)
                        .filter(|&id| id > 0);
                    let opponent_fed = opp
                        .get("fed")
                        .and_then(Value::as_str)
                        .and_then(|c| country::normalize(c).map(|co| co.code.to_string()));
                    let color = match g.get("color").and_then(Value::as_str) {
                        Some("black") => Color::Black,
                        _ => Color::White,
                    };
                    let points = g
                        .get("points")
                        .and_then(Value::as_str)
                        .unwrap_or("*")
                        .trim()
                        .to_string();
                    let rating_diff = g
                        .get("ratingDiff")
                        .and_then(Value::as_i64)
                        .map(|d| d as i32);
                    Some(BroadcastPlayerGame {
                        round_id,
                        game_id,
                        opponent_name,
                        opponent_title,
                        opponent_rating,
                        opponent_fide_id,
                        opponent_fed,
                        color,
                        points,
                        rating_diff,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let resolved_pid = if !player_id.trim().is_empty() {
        player_id.trim().to_string()
    } else if let Some(fid) = fide_id {
        fid.to_string()
    } else {
        name.clone()
    };
    Ok(LiveBroadcastPlayerStats {
        tour_id: tour_id.to_string(),
        tour_name: tour_name.to_string(),
        player_id: resolved_pid,
        name,
        title,
        rating,
        fide_id,
        fed,
        birth_year,
        rank,
        played,
        score,
        rating_diff,
        performance,
        performance_uncertain,
        fide_standard,
        fide_rapid,
        fide_blitz,
        tiebreaks,
        games,
    })
}

/// Fetch broadcast player tournament statistics from Lichess (`GET /broadcast/{tour_id}/players/{id}`).
/// Note: Lichess serves these JSON endpoints without the `/api/` prefix when `Accept: application/json` is sent.
pub fn fetch_lichess_broadcast_player_stats(
    tour_id: &str,
    tour_name: &str,
    player_name: &str,
    fide_id: Option<u64>,
) -> Result<LiveBroadcastPlayerStats> {
    let tid = tour_id.trim();
    if tid.is_empty() {
        bail!("Missing Lichess broadcast tournament ID");
    }
    if let Some(fid) = fide_id.filter(|&id| id > 0) {
        let fid_str = fid.to_string();
        let url = format!("https://lichess.org/broadcast/{tid}/players/{fid_str}");
        if let Ok(v) = get_json(&url, None)
            && v.get("name").is_some()
        {
            return parse_lichess_broadcast_player_stats(tid, tour_name, &fid_str, &v);
        }
    }
    let clean_name = player_name.trim();
    if !clean_name.is_empty() {
        let encoded = percent_encode_path_segment(clean_name);
        let url = format!("https://lichess.org/broadcast/{tid}/players/{encoded}");
        if let Ok(v) = get_json(&url, None)
            && v.get("name").is_some()
        {
            return parse_lichess_broadcast_player_stats(tid, tour_name, clean_name, &v);
        }
    }
    let list_url = format!("https://lichess.org/broadcast/{tid}/players");
    let list_val = get_json(&list_url, None)?;
    let arr = list_val
        .as_array()
        .context("broadcast players response was not a JSON array")?;
    let needle_key = crate::players::player_key(clean_name);
    let matched = arr.iter().find(|entry| {
        if let Some(fid) = fide_id.filter(|&id| id > 0)
            && entry.get("fideId").and_then(Value::as_u64) == Some(fid)
        {
            return true;
        }
        let Some(ename) = entry.get("name").and_then(Value::as_str) else {
            return false;
        };
        ename.eq_ignore_ascii_case(clean_name)
            || (needle_key.is_some() && crate::players::player_key(ename) == needle_key)
    });
    let item =
        matched.with_context(|| format!("Player '{clean_name}' not found in broadcast {tid}"))?;
    let exact_id = item
        .get("fideId")
        .and_then(Value::as_u64)
        .filter(|&id| id > 0)
        .map(|id| id.to_string())
        .or_else(|| {
            item.get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| clean_name.to_string());
    let detail_url = format!(
        "https://lichess.org/broadcast/{tid}/players/{}",
        percent_encode_path_segment(&exact_id)
    );
    if let Ok(detail_val) = get_json(&detail_url, None)
        && detail_val.get("name").is_some()
    {
        return parse_lichess_broadcast_player_stats(tid, tour_name, &exact_id, &detail_val);
    }
    parse_lichess_broadcast_player_stats(tid, tour_name, &exact_id, item)
}

/// Standings source for a broadcast tournament: official player standings or
/// all games across rounds as a fallback crosstable input.
#[derive(Clone, Debug)]
pub enum BroadcastStandingsData {
    /// Official tournament standings from Lichess `GET /broadcast/{tour_id}/players`.
    Official(Vec<LiveBroadcastPlayerStats>),
    /// Fallback crosstable computed from all tournament rounds (`GET /api/broadcast/{tour_id}.pgn`).
    AllRoundsGames(Vec<Game>),
}

/// Parse and sort Lichess broadcast tournament standings (`GET /broadcast/{tour_id}/players`).
pub fn parse_lichess_broadcast_standings(
    tour_id: &str,
    tour_name: &str,
    v: &Value,
) -> Result<Vec<LiveBroadcastPlayerStats>> {
    let arr = v
        .as_array()
        .context("broadcast standings response was not a JSON array")?;
    let mut rows = Vec::with_capacity(arr.len());
    for item in arr {
        if let Ok(stats) = parse_lichess_broadcast_player_stats(tour_id, tour_name, "", item) {
            rows.push(stats);
        }
    }
    rows.sort_by(|a, b| {
        let rank_order = match (a.rank, b.rank) {
            (Some(ra), Some(rb)) => ra.cmp(&rb),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        };
        let tiebreak_order = {
            let max_len = a.tiebreaks.len().max(b.tiebreaks.len());
            let mut ord = std::cmp::Ordering::Equal;
            for idx in 0..max_len {
                let step = match (a.tiebreaks.get(idx), b.tiebreaks.get(idx)) {
                    (Some(ta), Some(tb)) => tb.points.total_cmp(&ta.points),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                };
                if step != std::cmp::Ordering::Equal {
                    ord = step;
                    break;
                }
            }
            ord
        };
        let rating_order = match (a.rating, b.rating) {
            (Some(ra), Some(rb)) => rb.cmp(&ra),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        };
        rank_order
            .then_with(|| b.score.total_cmp(&a.score))
            .then(tiebreak_order)
            .then(rating_order)
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
    });
    if rows.is_empty() {
        bail!("Lichess broadcast standings for {tour_name} ({tour_id}) contained no players");
    }
    Ok(rows)
}

/// Fetch broadcast tournament standings from Lichess, falling back to all
/// tournament PGN games when official standings are unavailable.
pub fn fetch_lichess_broadcast_standings(
    tour_id: &str,
    tour_name: &str,
) -> Result<BroadcastStandingsData> {
    let tid = tour_id.trim();
    if tid.is_empty() {
        bail!("Missing Lichess broadcast tournament ID");
    }
    let players_url = format!("https://lichess.org/broadcast/{tid}/players");
    if let Ok(val) = get_json(&players_url, None)
        && let Ok(rows) = parse_lichess_broadcast_standings(tid, tour_name, &val)
        && !rows.is_empty()
    {
        return Ok(BroadcastStandingsData::Official(rows));
    }
    let pgn_url = format!("https://lichess.org/api/broadcast/{tid}.pgn");
    let pgn_text = get_text(&pgn_url, "application/x-chess-pgn", None)
        .with_context(|| format!("fetching broadcast tournament PGN for {tour_name} ({tid})"))?;
    let games = parse_pgn(pgn_text.as_bytes())
        .with_context(|| format!("parsing broadcast tournament PGN for {tour_name} ({tid})"))?;
    if !games.is_empty() {
        return Ok(BroadcastStandingsData::AllRoundsGames(games));
    }
    bail!("No broadcast standings or tournament games found for {tour_name} ({tid})")
}

/// Parse Lichess `/api/user/{username}` profile statistics.
pub fn parse_lichess_user_stats(v: &Value) -> Result<LiveLichessUserStats> {
    let username = v
        .get("username")
        .or_else(|| v.get("id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .context("Lichess user JSON missing `username`")?
        .to_string();
    let title = v
        .get("title")
        .and_then(Value::as_str)
        .and_then(titles::normalize);
    let profile = v.get("profile").unwrap_or(&Value::Null);
    let real_name = profile
        .get("realName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let country_code = profile
        .get("flag")
        .and_then(Value::as_str)
        .and_then(|c| country::normalize(c).map(|co| co.code.to_string()));
    let location = profile
        .get("location")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let bio = profile
        .get("bio")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let fide_rating = profile
        .get("fideRating")
        .and_then(Value::as_u64)
        .map(|r| r as u16);
    let url = v
        .get("url")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://lichess.org/@/{username}"));
    let count = v.get("count").unwrap_or(&Value::Null);
    let total_games = count.get("all").and_then(Value::as_u64).unwrap_or(0) as u32;
    let wins = count.get("win").and_then(Value::as_u64).unwrap_or(0) as u32;
    let draws = count.get("draw").and_then(Value::as_u64).unwrap_or(0) as u32;
    let losses = count.get("loss").and_then(Value::as_u64).unwrap_or(0) as u32;

    let mut perfs = Vec::new();
    if let Some(perfs_obj) = v.get("perfs").and_then(Value::as_object) {
        for (key, label) in [
            ("bullet", "Bullet"),
            ("blitz", "Blitz"),
            ("rapid", "Rapid"),
            ("classical", "Classical"),
        ] {
            if let Some(p) = perfs_obj.get(key) {
                let games = p.get("games").and_then(Value::as_u64).unwrap_or(0) as u32;
                let rating = p.get("rating").and_then(Value::as_u64).unwrap_or(0) as u32;
                if games > 0 && rating > 0 {
                    perfs.push(LichessPerfStat {
                        label: label.to_string(),
                        rating,
                        games,
                        prog: p.get("prog").and_then(Value::as_i64).unwrap_or(0) as i32,
                        provisional: p.get("prov").and_then(Value::as_bool).unwrap_or(false),
                    });
                }
            }
        }
    }

    Ok(LiveLichessUserStats {
        username,
        real_name,
        title,
        country_code,
        location,
        bio,
        fide_rating,
        url,
        total_games,
        wins,
        draws,
        losses,
        perfs,
    })
}

/// Fetch online Lichess user profile statistics (`GET /api/user/{username}`).
pub fn fetch_lichess_user_stats(username: &str) -> Result<LiveLichessUserStats> {
    let clean = username.trim();
    if clean.is_empty() {
        bail!("Empty Lichess username");
    }
    let url = format!(
        "https://lichess.org/api/user/{}",
        percent_encode_path_segment(clean)
    );
    let val = get_json(&url, None)?;
    parse_lichess_user_stats(&val)
}

/// A live game detected for a tracked player across supported servers
/// (Lichess Broadcasts, Lichess online games, or Chess.com live).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackedLiveMatch {
    pub player_name: String,
    pub source: LiveSource,
    pub game_id: String,
    pub label: String,
    pub url: String,
    pub round_id: Option<String>,
    pub tour_name: Option<String>,
}

/// Check Lichess `/api/users/status?ids=...&withGameIds=true` in one request.
/// Returns `(username, playing_game_id)` for handles currently playing online.
pub fn fetch_lichess_users_playing_status(handles: &[String]) -> Result<Vec<(String, String)>> {
    let clean: Vec<String> = handles
        .iter()
        .map(|h| h.trim())
        .filter(|h| !h.is_empty() && !h.contains(' ') && h.len() <= 30)
        .take(100)
        .map(str::to_string)
        .collect();
    if clean.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!(
        "https://lichess.org/api/users/status?ids={}&withGameIds=true",
        clean.join(",")
    );
    let val = get_json(&url, None)?;
    Ok(parse_lichess_users_playing_status(&val))
}

#[must_use]
pub fn parse_lichess_users_playing_status(val: &Value) -> Vec<(String, String)> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(gid) = item
            .get("playingId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(name) = item
            .get("name")
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        out.push((name.to_string(), gid.to_string()));
    }
    out
}

/// Poll Lichess (broadcasts + user status) first, then Chess.com live as fallback,
/// to find currently live games for tracked players.
#[must_use]
pub fn check_tracked_players_live(
    watchlist: &LiveWatchlist,
    broadcasts: &[LiveBroadcastSummary],
    token: Option<&str>,
) -> Vec<TrackedLiveMatch> {
    if watchlist.players.is_empty() {
        return Vec::new();
    }
    let mut matches: Vec<TrackedLiveMatch> = Vec::new();
    let mut matched_keys: std::collections::HashSet<String> = std::collections::HashSet::new();

    // 1. Lichess Broadcasts (top 6 ongoing tours)
    for bc in broadcasts.iter().filter(|b| b.ongoing).take(6) {
        let Ok(games) = fetch_lichess_broadcast_round_games(&bc.round_id, &bc.tour_name, token)
        else {
            continue;
        };
        for g in games {
            if !g.ongoing {
                continue;
            }
            for pname in [&g.white.name, &g.black.name] {
                if watchlist.is_player_watched(pname) {
                    let pkey = crate::players::player_key(pname)
                        .unwrap_or_else(|| pname.to_ascii_lowercase());
                    if matched_keys.insert(pkey) {
                        matches.push(TrackedLiveMatch {
                            player_name: pname.clone(),
                            source: LiveSource::LichessBroadcast,
                            game_id: g.id.clone(),
                            label: format!(
                                "{} vs {} ({})",
                                g.white.name, g.black.name, bc.tour_name
                            ),
                            url: g.url.clone(),
                            round_id: Some(bc.round_id.clone()),
                            tour_name: Some(bc.tour_name.clone()),
                        });
                    }
                }
            }
        }
    }

    // 2. Lichess user handles (preferred over Chess.com)
    let handles: Vec<String> = watchlist
        .players
        .iter()
        .filter(|p| {
            !p.contains(' ')
                && !p.contains(',')
                && !matched_keys.contains(
                    &crate::players::player_key(p).unwrap_or_else(|| p.to_ascii_lowercase()),
                )
        })
        .cloned()
        .collect();
    if let Ok(playing) = fetch_lichess_users_playing_status(&handles) {
        for (uname, gid) in playing {
            let pkey =
                crate::players::player_key(&uname).unwrap_or_else(|| uname.to_ascii_lowercase());
            if matched_keys.insert(pkey) {
                matches.push(TrackedLiveMatch {
                    player_name: uname.clone(),
                    source: LiveSource::LichessServer,
                    game_id: gid.clone(),
                    label: format!("{uname} playing live on Lichess"),
                    url: format!("https://lichess.org/{gid}"),
                    round_id: None,
                    tour_name: None,
                });
            }
        }
    }

    // 3. Chess.com live streamers fallback (only for players not already matched on Lichess)
    let any_remaining = watchlist.players.iter().any(|p| {
        let k = crate::players::player_key(p).unwrap_or_else(|| p.to_ascii_lowercase());
        !matched_keys.contains(&k)
    });
    if any_remaining && let Ok(cc_games) = fetch_chesscom_live_games(None) {
        for g in cc_games {
            if !g.ongoing {
                continue;
            }
            for pname in [&g.white.name, &g.black.name] {
                if watchlist.is_player_watched(pname) {
                    let pkey = crate::players::player_key(pname)
                        .unwrap_or_else(|| pname.to_ascii_lowercase());
                    if matched_keys.insert(pkey) {
                        matches.push(TrackedLiveMatch {
                            player_name: pname.clone(),
                            source: LiveSource::ChessComLive,
                            game_id: g.id.clone(),
                            label: format!("{} vs {} (Chess.com)", g.white.name, g.black.name),
                            url: g.url.clone(),
                            round_id: None,
                            tour_name: None,
                        });
                    }
                }
            }
        }
    }

    matches
}

/// Escape a string for safe inclusion inside a single-quoted GVariant literal.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn gvariant_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch == '\0' {
            continue;
        }
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            ch if ch.is_control() => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

/// Escape and sanitize arbitrary text for inclusion in XML element content or
/// attribute values. Invalid XML 1.0 control characters are stripped and
/// whitespace controls are flattened to spaces.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn xml_escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(2048));
    for ch in s.chars().take(2048) {
        if matches!(ch, '\t' | '\n' | '\r') {
            out.push(' ');
            continue;
        }
        if ch < '\u{20}' || matches!(ch, '\u{FFFE}' | '\u{FFFF}') {
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Build the Windows toast XML payload from plain summary/body text.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn build_windows_toast_xml(summary: &str, body: &str) -> String {
    format!(
        "<toast><visual><binding template=\"ToastText02\"><text id=\"1\">{}</text><text id=\"2\">{}</text></binding></visual></toast>",
        xml_escape_text(summary),
        xml_escape_text(body)
    )
}

/// Static PowerShell WinRT toast script. Untrusted text is passed through the
/// `BRETT_TOAST_XML` environment variable so it is never interpolated into
/// PowerShell source or command arguments.
#[cfg(any(target_os = "windows", test))]
pub(crate) const WINDOWS_TOAST_SCRIPT: &str = "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; $xml = [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime]::new(); $xml.LoadXml($env:BRETT_TOAST_XML); [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Brett').Show([Windows.UI.Notifications.ToastNotification]::new($xml))";

/// Send a cross-platform desktop notification:
/// - Linux: `notify-send`, falling back to `gdbus` desktop portal notification
/// - macOS: `osascript` notification (env-var backed, zero interpolation)
/// - Windows: hidden PowerShell WinRT toast notification (env-var backed, zero interpolation)
pub fn send_desktop_notification(summary: &str, body: &str) {
    #[cfg(test)]
    {
        let _ = (summary, body);
    }
    #[cfg(not(test))]
    {
        let summary: String = summary
            .chars()
            .filter(|&c| c != '\0')
            .take(512)
            .collect();
        let body: String = body.chars().filter(|&c| c != '\0').take(2048).collect();
        std::thread::spawn(move || {
            #[cfg(target_os = "linux")]
            {
                let portal = || {
                    let payload = format!(
                        "{{'title': <'{}'>, 'body': <'{}'>, 'priority': <'normal'>}}",
                        gvariant_escape(&summary),
                        gvariant_escape(&body)
                    );
                    let _ = std::process::Command::new("gdbus")
                        .args([
                            "call",
                            "--session",
                            "--dest",
                            "org.freedesktop.portal.Desktop",
                            "--object-path",
                            "/org/freedesktop/portal/desktop",
                            "--method",
                            "org.freedesktop.portal.Notification.AddNotification",
                            "brett-notification",
                            &payload,
                        ])
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                };
                let in_flatpak = std::path::Path::new("/.flatpak-info").exists()
                    || std::env::var_os("FLATPAK_ID").is_some();
                if in_flatpak {
                    portal();
                    return;
                }
                let ok = std::process::Command::new("notify-send")
                    .args(["--app-name=Brett", "--icon=brett", "--", &summary, &body])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success());
                if !ok {
                    portal();
                }
            }
            #[cfg(target_os = "macos")]
            {
                let _ = std::process::Command::new("osascript")
                    .args([
                        "-e",
                        "display notification (system attribute \"BRETT_NOTIFY_BODY\") with title (system attribute \"BRETT_NOTIFY_TITLE\")",
                    ])
                    .env("BRETT_NOTIFY_TITLE", &summary)
                    .env("BRETT_NOTIFY_BODY", &body)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                let toast_xml = build_windows_toast_xml(&summary, &body);
                let _ = std::process::Command::new("powershell")
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-WindowStyle",
                        "Hidden",
                        "-Command",
                        WINDOWS_TOAST_SCRIPT,
                    ])
                    .env("BRETT_TOAST_XML", &toast_xml)
                    .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_lichess_broadcast_ndjson_and_prefers_ongoing_round() {
        let ndjson = concat!(
            r#"{"tour":{"id":"t1","name":"Tata Steel"},"rounds":[{"id":"r1","name":"Round 1","ongoing":false},{"id":"r2","name":"Round 2","ongoing":true,"url":"https://lichess.org/broadcast/tata/r2"}]}"#,
            "\n"
        );
        let parsed = parse_lichess_broadcasts(ndjson);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].round_id, "r2");
        assert!(parsed[0].ongoing);
        assert_eq!(parsed[0].tour_name, "Tata Steel");
    }

    #[test]
    fn parses_lichess_broadcast_top_active_and_past() {
        let top = serde_json::json!({
            "active": [{
                "tour": {
                    "id": "a1",
                    "name": "World Championship",
                    "tier": 5,
                    "description": "Classical match",
                    "info": {
                        "format": "Match",
                        "tc": "120 min + 30s",
                        "fideTC": "standard",
                        "location": "Geneva",
                        "players": "Gukesh vs Sindarov"
                    }
                },
                "round": {"id": "r2", "name": "Game 2"},
                "roundToLink": {"id": "r1", "name": "Game 1", "finished": true}
            }],
            "past": {
                "currentPageResults": [{
                    "tour": {"id": "p1", "name": "Past Invitational"},
                    "round": {"id": "pr9", "name": "Round 9", "finished": true}
                }]
            }
        })
        .to_string();
        let parsed = parse_lichess_broadcast_top(&top);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].tour_id, "a1");
        assert_eq!(parsed[0].round_id, "r1");
        assert!(!parsed[0].is_past);
        assert_eq!(parsed[0].location.as_deref(), Some("Geneva"));
        assert_eq!(parsed[0].players.as_deref(), Some("Gukesh vs Sindarov"));
        assert_eq!(parsed[0].tier, Some(5));
        assert_eq!(parsed[1].tour_id, "p1");
        assert!(parsed[1].is_past);
        assert!(parsed[1].finished);
    }

    #[test]
    fn parses_lichess_broadcast_top_upcoming_and_expected_starts() {
        let top = json!({
            "active": [{
                "tour": {"id": "active", "name": "Active"},
                "round": {"id": "active-round"}
            }],
            "upcoming": [
                {
                    "tour": {"id": "active", "name": "Duplicate"},
                    "round": {"id": "duplicate-round"}
                },
                {
                    "tour": {
                        "id": "upcoming",
                        "name": "Upcoming",
                        "dates": [1_800_000_000_000_i64]
                    },
                    "round": {
                        "id": "upcoming-round",
                        "startsAt": 1_800_000_123_000_i64,
                        "startsAfterPrevious": true
                    }
                },
                {
                    "tour": {"id": "upcoming-fallback", "dates": [1_800_000_456_000_i64]},
                    "round": {"id": "upcoming-fallback-round"}
                }
            ],
            "past": {
                "currentPageResults": [{
                    "tour": {"id": "past"},
                    "round": {"id": "past-round", "finished": true}
                }]
            }
        })
        .to_string();

        let parsed = parse_lichess_broadcast_top(&top);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].tour_id, "active");
        assert!(!parsed[0].is_upcoming);
        assert_eq!(parsed[1].tour_id, "upcoming");
        assert!(parsed[1].is_upcoming);
        assert!(!parsed[1].is_past);
        assert_eq!(parsed[1].starts_at_ms, Some(1_800_000_123_000));
        assert!(parsed[1].starts_after_previous);
        assert_eq!(parsed[2].starts_at_ms, Some(1_800_000_456_000));
        assert!(parsed[2].is_upcoming);
        assert_eq!(parsed[3].tour_id, "past");
        assert!(parsed[3].is_past);
        assert!(!parsed[3].is_upcoming);
    }

    #[test]
    fn parses_initial_time_centis_from_headers_and_clocks() {
        let g = parse_pgn(b"[TimeControl \"60+0\"]\n\n1. e4 {[%clk 0:01:00]} *")
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(parse_initial_time_centis(&g), Some(6000));

        let g2 = parse_pgn(b"[TimeControl \"120'/40m + 30'/end\"]\n\n1. d4 *")
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(parse_initial_time_centis(&g2), Some(720_000));
    }

    #[test]
    fn parses_rapid_and_explicit_time_controls_accurately() {
        let rapid = parse_pgn(
            b"[TimeControl \"15+10\"]\n\n1. e4 {[%clk 14:59]} e5 {[%clk 14:58]} 2. Nf3 {[%clk 14:57]} *",
        )
        .unwrap()
        .remove(0);
        assert_eq!(parse_initial_time_centis(&rapid), Some(90_000));

        let pgn_seconds = parse_pgn(b"[TimeControl \"900+10\"]\n\n1. e4 *")
            .unwrap()
            .remove(0);
        assert_eq!(parse_initial_time_centis(&pgn_seconds), Some(90_000));

        let short_seconds = parse_pgn(b"[TimeControl \"60+0\"]\n\n1. e4 *")
            .unwrap()
            .remove(0);
        assert_eq!(parse_initial_time_centis(&short_seconds), Some(6_000));

        let sixty_second_game =
            parse_pgn(b"[TimeControl \"60+0\"]\n\n1. e4 {[%clk 0:58]} 1... e5 {[%clk 0:57]} *")
                .unwrap()
                .remove(0);
        assert_eq!(parse_initial_time_centis(&sixty_second_game), Some(6_000));

        for (tc, expected) in [
            ("15m+10s", 90_000),
            ("90'+30\"", 540_000),
            ("15 min + 10 sec", 90_000),
        ] {
            let pgn = format!("[TimeControl \"{tc}\"]\n\n1. e4 *");
            let game = parse_pgn(pgn.as_bytes()).unwrap().remove(0);
            assert_eq!(parse_initial_time_centis(&game), Some(expected), "{tc}");
        }

        let no_tc = parse_pgn(b"\n\n1. e4 {[%clk 0:10]} e5 {[%clk 0:15]} *")
            .unwrap()
            .remove(0);
        assert_eq!(parse_initial_time_centis(&no_tc), Some(1_500));
    }

    #[test]
    fn parses_broadcast_time_controls_and_round_metadata() {
        for (tc, expected) in [
            ("15+10", (90_000, Some(1_000))),
            ("3+2", (18_000, Some(200))),
            ("90'+30\"", (540_000, Some(3_000))),
            ("90 min + 30 sec", (540_000, Some(3_000))),
            ("40/90' + 30' + 30\"", (540_000, Some(3_000))),
            ("40/90+30", (540_000, Some(3_000))),
            ("15m+10s", (90_000, Some(1_000))),
            ("900+10", (90_000, Some(1_000))),
        ] {
            assert_eq!(parse_broadcast_tc_centis(tc), Some(expected), "{tc}");
        }

        let meta = json!({
            "games": [{"id": "a"}, {"id": "b"}],
            "tour": {"info": {"tc": " 15+10 "}}
        });
        assert_eq!(parse_broadcast_round_expected_games(&meta), Some(2));
        assert_eq!(
            parse_broadcast_round_expected_games(&json!({"games": []})),
            None
        );
        assert_eq!(
            parse_broadcast_round_tour_tc(&meta).as_deref(),
            Some("15+10")
        );
        assert_eq!(
            parse_broadcast_round_tour_tc(&json!({"tour": {"info": {"tc": "  "}}})),
            None
        );
    }

    #[test]
    fn formats_expected_broadcast_start_times() {
        assert_eq!(
            format_expected_start(Some(90_000_000), false, 0).as_deref(),
            Some("Expected 1970-01-02 01:00 UTC (in 1d 1h)")
        );
        assert_eq!(
            format_expected_start(Some(3_723_000), false, 0).as_deref(),
            Some("Expected 01:02 UTC (in 1h 2m)")
        );
        assert_eq!(
            format_expected_start(Some(300_000), false, 0).as_deref(),
            Some("Expected 00:05 UTC (in 5m)")
        );
        assert_eq!(
            format_expected_start(Some(30_000), false, 0).as_deref(),
            Some("Expected to start shortly (00:00 UTC)")
        );
        assert_eq!(
            format_expected_start(Some(-30_000), false, 0).as_deref(),
            Some("Expected to start shortly (23:59 UTC)")
        );
        assert_eq!(format_expected_start(Some(-3_600_000), true, 0), None);
        assert_eq!(
            format_expected_start(None, true, 0).as_deref(),
            Some("Starts after previous round")
        );
        assert_eq!(format_expected_start(None, false, 0), None);
    }

    #[test]
    fn formats_local_and_compact_broadcast_start_times() {
        // Base time: 2026-12-22 10:00 UTC = 11:00 CET (+3600s)
        let now_ms = 1_797_933_600_000_i64; // 2026-12-22T10:00:00Z
        let (day_check, y, m, d, h, min) = offset_parts(now_ms, 3600);
        assert_eq!((y, m, d, h, min), (2026, 12, 22, 11, 0));
        assert!(day_check > 0);

        // Same day (+4h -> 15:00 CET)
        let same_day = now_ms + 4 * 3_600_000;
        assert_eq!(
            format_expected_start_compact_with_offset(Some(same_day), false, now_ms, 3600)
                .as_deref(),
            Some("15:00")
        );
        assert_eq!(
            format_expected_start_with_offset(Some(same_day), false, now_ms, 3600, "CET")
                .as_deref(),
            Some("Starts 15:00 CET (in 4h 0m)")
        );

        // Tomorrow (+27h -> Dec 23 14:00 CET)
        let tomorrow = now_ms + 27 * 3_600_000;
        assert_eq!(
            format_expected_start_compact_with_offset(Some(tomorrow), false, now_ms, 3600)
                .as_deref(),
            Some("Tom 14:00")
        );
        assert_eq!(
            format_expected_start_with_offset(Some(tomorrow), false, now_ms, 3600, "CET")
                .as_deref(),
            Some("Starts Tomorrow 14:00 CET (in 1d 3h)")
        );

        // Multi-day (+3d 2h -> Dec 25 13:00 CET)
        let multi_day = now_ms + (3 * 86_400 + 2 * 3600) * 1000;
        assert_eq!(
            format_expected_start_compact_with_offset(Some(multi_day), false, now_ms, 3600)
                .as_deref(),
            Some("Dec 25 13:00")
        );
        assert_eq!(
            format_expected_start_with_offset(Some(multi_day), false, now_ms, 3600, "CET")
                .as_deref(),
            Some("Starts Dec 25 13:00 CET (in 3d 2h)")
        );

        // Negative offset (-5h -> EST, same day in UTC becomes previous day locally)
        let est_early = now_ms - 6 * 3_600_000; // 04:00 UTC = 2026-12-21 23:00 EST
        assert_eq!(
            format_expected_start_with_offset(
                Some(now_ms + 2 * 3_600_000),
                false,
                now_ms,
                -5 * 3600,
                "EST"
            )
            .as_deref(),
            Some("Starts 07:00 EST (in 2h 0m)")
        );
        let (_, ey, em, ed, eh, emin) = offset_parts(est_early, -5 * 3600);
        assert_eq!((ey, em, ed, eh, emin), (2026, 12, 21, 23, 0));

        // starts_after_previous & expired
        assert_eq!(
            format_expected_start_compact_with_offset(None, true, now_ms, 3600).as_deref(),
            Some("after prev")
        );
        assert_eq!(
            format_expected_start_compact_with_offset(Some(now_ms - 3_600_000), false, now_ms, 0),
            None
        );
    }

    #[test]
    fn parses_tzif_v2_offset_and_rejects_invalid_bytes() {
        assert_eq!(parse_tzif_offset(b"not tzif", 0), None);
        assert_eq!(parse_tzif_offset(&[], 0), None);

        // Minimal synthetic TZif v2 payload: v1 empty (1 type UTC+0), v2 with 1 transition -> CET (+3600)
        let mut buf = Vec::new();
        let write_header =
            |out: &mut Vec<u8>, version: u8, timecnt: u32, typecnt: u32, charcnt: u32| {
                out.extend_from_slice(b"TZif");
                out.push(version);
                out.extend_from_slice(&[0u8; 15]);
                out.extend_from_slice(&0u32.to_be_bytes()); // isutcnt
                out.extend_from_slice(&0u32.to_be_bytes()); // isstdcnt
                out.extend_from_slice(&0u32.to_be_bytes()); // leapcnt
                out.extend_from_slice(&timecnt.to_be_bytes());
                out.extend_from_slice(&typecnt.to_be_bytes());
                out.extend_from_slice(&charcnt.to_be_bytes());
            };
        // v1 block: 0 transitions, 1 ttinfo ("UTC\0")
        write_header(&mut buf, b'2', 0, 1, 4);
        buf.extend_from_slice(&0i32.to_be_bytes()); // utoff=0
        buf.push(0); // isdst=0
        buf.push(0); // abbr_idx=0
        buf.extend_from_slice(b"UTC\0");

        // v2 block: 1 transition at t=1000 -> type 1 (CET +3600)
        write_header(&mut buf, b'2', 1, 2, 8);
        buf.extend_from_slice(&1000i64.to_be_bytes()); // transition time (8 bytes)
        buf.push(1); // type index for transition 0
        // ttinfo[0]: UTC (+0)
        buf.extend_from_slice(&0i32.to_be_bytes());
        buf.push(0);
        buf.push(0);
        // ttinfo[1]: CET (+3600)
        buf.extend_from_slice(&3600i32.to_be_bytes());
        buf.push(0);
        buf.push(4);
        buf.extend_from_slice(b"UTC\0CET\0");

        assert_eq!(parse_tzif_offset(&buf, 500), Some((0, "UTC".to_string())));
        assert_eq!(
            parse_tzif_offset(&buf, 1500),
            Some((3600, "CET".to_string()))
        );
    }

    #[test]
    fn parses_lichess_tv_channels_and_game_clocks_titles() {
        let tv = json!({
            "blitz": {
                "gameId": "AbCd1234",
                "rating": 2820,
                "color": "white",
                "user": {"name": "DrNykterstein", "title": "GM", "flair": "smileys.fire"}
            }
        });
        let list = parse_lichess_tv_channels(&tv);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].white.title, Some(PlayerTitle::Gm));
        assert_eq!(list[0].white.rating, Some(2820));
        assert_eq!(list[0].white.flair.as_deref(), Some("smileys.fire"));

        let game_json = json!({
            "id": "AbCd1234",
            "speed": "blitz",
            "status": "started",
            "players": {
                "white": {"rating": 2820, "user": {"name": "DrNykterstein", "title": "GM"}},
                "black": {"rating": 2790, "user": {"name": "Firouzja2003", "title": "GM"}}
            },
            "pgn": "[White \"DrNykterstein\"]\n[Black \"Firouzja2003\"]\n\n1. e4 {[%clk 0:02:58.4]} e5 {[%clk 0:02:59.1]} *"
        });
        let entry = parse_lichess_game_json(&game_json).unwrap();
        assert!(entry.ongoing);
        assert_eq!(entry.white.clock, Some(Clock { centis: 17840 }));
        assert_eq!(entry.black.clock, Some(Clock { centis: 17910 }));
        let g = entry.game.unwrap();
        assert_eq!(g.header("WhiteTitle"), Some("GM"));
        assert_eq!(g.header("WhiteElo"), Some("2820"));
    }

    #[test]
    fn parses_lichess_tv_channel_ndjson_and_streamers_and_user_status() {
        let ndjson = concat!(
            r#"{"id":"G1","speed":"blitz","status":"started","players":{"white":{"rating":2700,"user":{"name":"A"}},"black":{"rating":2680,"user":{"name":"B"}}},"pgn":"[White \"A\"]\n[Black \"B\"]\n\n1. e4 e5 *"}"#,
            "\n\n",
            r#"{"id":"G2","speed":"blitz","status":"started","players":{"white":{"rating":2650,"user":{"name":"C"}},"black":{"rating":2640,"user":{"name":"D"}}},"pgn":"[White \"C\"]\n[Black \"D\"]\n\n1. d4 d5 *"}"#
        );
        let parsed = parse_lichess_tv_channel_ndjson(ndjson, "Blitz");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].event, "Blitz");
        assert_eq!(parsed[0].id, "G1");
        assert_eq!(parsed[1].id, "G2");

        let streamers_val = json!([
            {
                "id": "third_move_chess",
                "name": "third_move_chess",
                "title": "IM",
                "stream": { "service": "youtube", "status": "Blitz Speedrun" },
                "streamer": { "youtube": "https://youtube.com/@thirdmove", "image": "https://img/a.webp" }
            }
        ]);
        let streamers = parse_lichess_live_streamers(&streamers_val);
        assert_eq!(streamers.len(), 1);
        assert_eq!(streamers[0].title, Some(PlayerTitle::Im));
        assert_eq!(streamers[0].service, "youtube");
        assert_eq!(streamers[0].stream_status, "Blitz Speedrun");
        assert_eq!(
            streamers[0].stream_url.as_deref(),
            Some("https://youtube.com/@thirdmove")
        );
        assert_eq!(
            streamers[0].avatar_url.as_deref(),
            Some("https://img/a.webp")
        );

        let status_val = json!([
            {
                "id": "drnykterstein",
                "name": "DrNykterstein",
                "title": "GM",
                "online": true,
                "playingId": "AbCd1234"
            }
        ]);
        assert_eq!(
            parse_lichess_user_online_status(&status_val, "DrNykterstein"),
            Some((
                "DrNykterstein".to_string(),
                true,
                Some(PlayerTitle::Gm),
                Some("AbCd1234".to_string()),
            ))
        );
        assert_eq!(parse_lichess_user_online_status(&json!([]), "nobody"), None);
    }

    #[test]
    fn parse_broadcast_tc_centis_multi_stage_and_increment_plausibility() {
        assert_eq!(
            parse_broadcast_tc_centis("40/5400:20/1800:900+30"),
            Some((540_000, Some(3_000)))
        );
        let g_inc = parse_pgn(
            b"[Event \"Inc\"]\n[TimeControl \"10+60\"]\n\n1. e4 {[%clk 0:01:08]} e5 {[%clk 0:01:09]} *\n",
        )
        .unwrap()
        .remove(0);
        assert_eq!(
            parse_initial_time_centis(&g_inc),
            Some(1_000),
            "10+60 with ~1m clocks due to +60s increment must stay 10s, not 10m"
        );
    }

    #[test]
    fn parses_chesscom_profile_and_live_streamers() {
        let prof = parse_chesscom_profile(&json!({
            "username": "Hikaru",
            "title": "GM",
            "avatar": "https://images.chesscomfiles.com/uploads/v1/user/123.jpg",
            "country": "https://api.chess.com/pub/country/US"
        }));
        assert_eq!(prof.title, Some(PlayerTitle::Gm));
        assert_eq!(prof.country_code.as_deref(), Some("USA"));
        assert!(prof.avatar_url.is_some());

        let streamers = parse_chesscom_streamers(&json!({
            "streamers": [
                {"username": "Hikaru", "is_live": true, "title": "GM", "avatar": "https://x/a.jpg"},
                {"username": "OfflineUser", "is_live": false}
            ]
        }));
        assert_eq!(streamers.len(), 1);
        assert_eq!(streamers[0].name, "Hikaru");
    }

    #[test]
    fn validates_supported_variants_and_rematch_player_pairs() {
        assert!(is_supported_standard_variant("standard"));
        assert!(is_supported_standard_variant("Chess960"));
        assert!(is_supported_standard_variant(""));
        assert!(!is_supported_standard_variant("antichess"));
        assert!(!is_supported_standard_variant("crazyhouse"));
        assert!(!is_supported_standard_variant("atomic"));

        assert!(players_match_pair("Alice", "Bob", "bob", "alice"));
        assert!(!players_match_pair("Alice", "Bob", "Alice", "Charlie"));
    }

    #[test]
    fn parses_and_applies_broadcast_round_clock_and_think_time_overlay() {
        let round_json = json!({
            "games": [{
                "id": "pFgPkWvG",
                "name": "Bai, Jinshi - Wang, Hao",
                "fen": "8/5pkp/4p1p1/2bp1b2/8/2P3P1/Pq2QPBP/4R1K1 b - - 1 26",
                "players": [
                    {"name": "Bai, Jinshi", "title": "GM", "rating": 2600, "fed": "CHN", "clock": 40500},
                    {"name": "Wang, Hao", "title": "GM", "rating": 2694, "fed": "CHN", "clock": 44400}
                ],
                "lastMove": "a6e2",
                "thinkTime": 600,
                "status": "*"
            }]
        });
        let overlays = parse_broadcast_round_clock_overlay(&round_json);
        assert_eq!(overlays.len(), 1);
        assert_eq!(overlays[0].id, "pFgPkWvG");
        assert_eq!(overlays[0].white_clock_centis, Some(40_500));
        assert_eq!(overlays[0].black_clock_centis, Some(44_400));
        assert_eq!(overlays[0].think_time_secs, Some(600));
        assert_eq!(overlays[0].white_fed.as_deref(), Some("CHN"));
        assert!(overlays[0].ongoing);

        let g = parse_pgn(
            b"[Event \"League\"]\n[White \"Bai, Jinshi\"]\n[Black \"Wang, Hao\"]\n[GameURL \"https://lichess.org/broadcast/x/z3Me1x7F/pFgPkWvG\"]\n\n1. e4 *\n",
        )
        .unwrap()
        .remove(0);
        let mut entries = vec![game_to_live_entry(
            g,
            LiveSource::LichessBroadcast,
            "https://lichess.org/broadcast/x/z3Me1x7F".to_string(),
            true,
            Some("z3Me1x7F".to_string()),
            None,
        )];
        apply_broadcast_round_overlays(&mut entries, &overlays);
        assert_eq!(entries[0].think_time_secs, Some(600));
        assert_eq!(entries[0].white.clock, Some(Clock { centis: 40_500 }));
        assert_eq!(entries[0].black.clock, Some(Clock { centis: 44_400 }));
        assert_eq!(entries[0].white.country_code.as_deref(), Some("CHN"));
        assert!(entries[0].ongoing);

        let finished_json = json!({
            "games": [{
                "id": "pFgPkWvG",
                "status": "1-0",
                "players": []
            }]
        });
        let fin_overlays = parse_broadcast_round_clock_overlay(&finished_json);
        assert!(fin_overlays[0].finished);
        apply_broadcast_round_overlays(&mut entries, &fin_overlays);
        assert!(!entries[0].ongoing);
    }

    #[test]
    fn parses_board_numbers_and_summarizes_round_time_controls() {
        let g_round =
            parse_pgn(b"[Round \"7.14\"]\n[TimeControl \"90 min + 30 s/move\"]\n\n1. e4 *\n")
                .unwrap()
                .remove(0);
        assert_eq!(parse_board_number(&g_round), Some(14));

        let g_board = parse_pgn(b"[Round \"3\"]\n[Board \"4\"]\n\n1. d4 *\n")
            .unwrap()
            .remove(0);
        assert_eq!(parse_board_number(&g_board), Some(4));

        let g_plain = parse_pgn(b"[Round \"5\"]\n\n1. c4 *\n").unwrap().remove(0);
        assert_eq!(parse_board_number(&g_plain), None);

        let e1 = game_to_live_entry(
            g_round,
            LiveSource::LichessBroadcast,
            "https://lichess.org/b/1".to_string(),
            true,
            None,
            None,
        );
        let e2 = game_to_live_entry(
            g_board,
            LiveSource::LichessBroadcast,
            "https://lichess.org/b/2".to_string(),
            true,
            None,
            None,
        );
        let mut e3 = e1.clone();
        e3.time_control = "90 min + 30 s/move".to_string();
        assert_eq!(
            summarize_round_time_control(&[e1, e2, e3], Some("fallback")).as_deref(),
            Some("90' + 30\"")
        );
    }

    #[test]
    fn formats_classical_and_multistage_time_controls_readably() {
        for (raw, prefer_mins, expected) in [
            ("2700+30", false, "45' + 30\""),
            ("5400+30", false, "90' + 30\""),
            ("900+10", false, "15' + 10\""),
            ("300+0", false, "5'"),
            ("180+2", false, "3' + 2\""),
            ("60+0", false, "1'"),
            ("30+0", false, "30\""),
            ("90+30", true, "90' + 30\""),
            ("90 + 30", true, "90' + 30\""),
            ("90+30", false, "90' + 30\""),
            ("15+10", true, "15' + 10\""),
            ("G/90;+30", true, "90' + 30\""),
            ("G/90;30", true, "90' + 30\""),
            ("90'/40 + 30' + 30\"", true, "40/90' + 30' + 30\""),
            (
                "90 min / 40 moves + 30 min + 30 sec / move",
                true,
                "40/90' + 30' + 30\"",
            ),
            ("40/5400+30:1800+30", false, "40/90' + 30' + 30\""),
            (
                "40/5400:20/1800:900+30",
                false,
                "40/90' + 20/30' + 15' + 30\"",
            ),
            (
                "40 moves in 90 min f.b. 30 minutes with 30 seconds added per move",
                true,
                "40/90' + 30' + 30\"",
            ),
            (
                "90min/40moves+30min/end+30sec increment per move starting from move 1",
                true,
                "40/90' + 30' + 30\"",
            ),
            ("90 min + 30 min", true, "90' + 30'"),
            ("45 min + 30 sec / move", true, "45' + 30\""),
            ("90′ + 30″", true, "90' + 30\""),
            ("90' + 30''", true, "90' + 30\""),
        ] {
            assert_eq!(
                format_time_control_display(raw, prefer_mins),
                expected,
                "raw={raw:?} prefer_mins={prefer_mins}"
            );
        }

        assert_eq!(
            parse_broadcast_tc_centis("90' + 30\""),
            Some((540_000, Some(3_000)))
        );
        assert_eq!(
            parse_broadcast_tc_centis("90' + 30''"),
            Some((540_000, Some(3_000)))
        );

        let two_stage = parse_time_control("40/5400:20/1800:900+30", false).unwrap();
        assert_eq!(two_stage.next_bonus_after_move(28), Some((40, 1800)));
        assert_eq!(two_stage.next_bonus_after_move(40), Some((40, 1800)));
        assert_eq!(two_stage.next_bonus_after_move(45), Some((60, 900)));
        assert_eq!(two_stage.next_bonus_after_move(61), None);
    }

    #[test]
    fn summarize_round_prefers_multistage_tour_tc_over_single_stage_pgn() {
        let g = parse_pgn(b"[TimeControl \"5400+30\"]\n\n1. e4 *\n")
            .unwrap()
            .remove(0);
        let entry = game_to_live_entry(
            g,
            LiveSource::LichessBroadcast,
            "https://lichess.org/b/1".to_string(),
            true,
            None,
            None,
        );
        assert_eq!(
            summarize_round_time_control(
                &[entry],
                Some("90 min / 40 moves + 30 min + 30 sec / move")
            )
            .as_deref(),
            Some("40/90' + 30' + 30\"")
        );
    }

    #[test]
    fn apply_live_metadata_writes_fed_tags_instead_of_team_tags() {
        let mut g = parse_pgn(
            b"[Event \"Ladder Legends\"]\n[White \"Bachmann, Axel\"]\n[Black \"Krasteva, Beloslava\"]\n\n1. c4 *\n",
        )
        .unwrap()
        .remove(0);
        let mut entry = game_to_live_entry(
            g.clone(),
            LiveSource::LichessBroadcast,
            "https://lichess.org/broadcast/x/r1/g1".to_string(),
            true,
            Some("r1".to_string()),
            None,
        );
        entry.white.country_code = Some("PAR".to_string());
        entry.black.country_code = Some("BUL".to_string());
        entry.white.fide_id = Some(3_700_488);
        entry.black.fide_id = Some(2_922_029);

        apply_live_metadata_to_game(&mut g, &entry);
        assert_eq!(g.header("WhiteFed"), Some("PAR"));
        assert_eq!(g.header("BlackFed"), Some("BUL"));
        assert_eq!(g.header("WhiteTeam"), None);
        assert_eq!(g.header("BlackTeam"), None);
        assert_eq!(g.header("WhiteFideId"), Some("3700488"));
        assert_eq!(g.header("BlackFideId"), Some("2922029"));
    }

    #[test]
    fn parses_lichess_broadcast_player_stats_and_user_stats() {
        let payload = json!({
            "name": "Van Foreest, Lucas",
            "title": "GM",
            "rating": 2558,
            "fideId": 1039792,
            "fed": "NED",
            "played": 9,
            "score": 7.5,
            "ratingDiffs": {"standard": 13},
            "performances": {"standard": {"rating": 2676, "isUncertain": false}},
            "rank": 1,
            "tiebreaks": [{"extendedCode": "BH-C1", "description": "Buchholz Cut1", "points": 42.5}],
            "fide": {"year": 2001, "ratings": {"standard": 2558, "rapid": 2473, "blitz": 2555}},
            "games": [{
                "round": "98jCYgnN",
                "id": "JS4wYjJz",
                "opponent": {"name": "Beerdsen, Thomas", "title": "GM", "rating": 2514, "fideId": 1030108, "fed": "NED"},
                "color": "black",
                "points": "1/2",
                "ratingDiff": -1
            }]
        });
        let stats =
            parse_lichess_broadcast_player_stats("1TRgailV", "Groningen Open", "1039792", &payload)
                .unwrap();
        assert_eq!(stats.rank, Some(1));
        assert_eq!(stats.played, 9);
        assert!((stats.score - 7.5).abs() < f64::EPSILON);
        assert_eq!(stats.performance, Some(2676));
        assert_eq!(stats.rating_diff, Some(13));
        assert_eq!(stats.fide_rapid, Some(2473));
        assert_eq!(stats.birth_year, Some(2001));
        assert_eq!(stats.tiebreaks.len(), 1);
        assert_eq!(stats.games.len(), 1);
        assert_eq!(stats.games[0].color, Color::Black);
        assert_eq!(stats.games[0].rating_diff, Some(-1));

        let user_payload = json!({
            "username": "ABachmann",
            "title": "GM",
            "url": "https://lichess.org/@/ABachmann",
            "profile": {"realName": "Axel Bachmann", "flag": "PY", "fideRating": 2587, "location": "Ciudad del Este"},
            "count": {"all": 18471, "win": 11016, "draw": 1132, "loss": 6323},
            "perfs": {
                "bullet": {"games": 12975, "rating": 3017, "prog": -43},
                "blitz": {"games": 3065, "rating": 2809, "prog": 16},
                "rapid": {"games": 72, "rating": 2479, "prog": 239, "prov": true},
                "classical": {"games": 1, "rating": 1741, "prog": 0, "prov": true}
            }
        });
        let ustats = parse_lichess_user_stats(&user_payload).unwrap();
        assert_eq!(ustats.country_code.as_deref(), Some("PAR"));
        assert_eq!(ustats.wins, 11016);
        assert_eq!(ustats.perfs.len(), 4);
        assert_eq!(ustats.perfs[0].label, "Bullet");
        assert_eq!(ustats.perfs[0].rating, 3017);

        assert_eq!(
            extract_broadcast_tour_id_from_url("https://lichess.org/broadcast/foo/kbyPaSJT"),
            Some("kbyPaSJT".to_string())
        );
        assert_eq!(
            extract_broadcast_tour_id_from_url("https://lichess.org/broadcast/foo/game-1/1E4rrn8z"),
            None
        );
    }

    #[test]
    fn live_watchlist_json_round_trip_and_upcoming_notification() {
        let mut wl = LiveWatchlist::default();
        assert!(wl.toggle_player("Keymer, Vincent"));
        assert!(wl.is_player_watched("keymer, vincent"));
        assert!(wl.toggle_round("round-42"));
        assert!(wl.is_round_watched("round-42"));
        wl.desktop_notifications = false;

        let parsed = LiveWatchlist::from_json(&wl.to_json());
        assert_eq!(parsed, wl);

        let now_ms = 1_700_000_000_000i64;
        assert!(upcoming_round_notification_due(
            Some(now_ms + 300_000),
            now_ms,
            600
        ));
        assert!(!upcoming_round_notification_due(
            Some(now_ms + 900_000),
            now_ms,
            600
        ));
        assert!(!upcoming_round_notification_due(
            Some(now_ms - 5_000),
            now_ms,
            600
        ));
        assert!(!upcoming_round_notification_due(None, now_ms, 600));
    }

    #[test]
    fn parses_hour_suffix_and_bare_blitz_time_controls() {
        let hour_tc = parse_time_control("1h + 30s", true).unwrap();
        assert_eq!(hour_tc.format_compact(), "60' + 30\"");
        let multi = parse_time_control("2h/40 + 1h/20 + 30'", true).unwrap();
        assert_eq!(multi.format_compact(), "40/120' + 20/60' + 30'");

        assert_eq!(format_time_control_display("3+2", true), "3' + 2\"");
        assert_eq!(format_time_control_display("180+2", false), "3' + 2\"");
    }

    #[test]
    fn populates_live_lichess_date_from_created_at_utc_date_or_today() {
        assert_eq!(
            pgn_date_from_epoch_ms(1_797_933_600_000),
            Some("2026.12.22".to_string())
        );
        assert!(is_missing_pgn_date(None));
        assert!(is_missing_pgn_date(Some("????.??.??")));
        assert!(!is_missing_pgn_date(Some("2026.12.22")));

        let j_created = json!({
            "id": "abc123",
            "status": "started",
            "speed": "blitz",
            "createdAt": 1_797_933_600_000i64,
            "players": {
                "white": {"user": {"name": "Alice"}, "rating": 2000},
                "black": {"user": {"name": "Bob"}, "rating": 1950}
            },
            "pgn": "[Event \"Rated Blitz\"]\n\n1. e4 e5 *"
        });
        let entry = parse_lichess_game_json(&j_created).unwrap();
        assert_eq!(entry.game.as_ref().unwrap().date(), "2026.12.22");

        let j_utc = json!({
            "id": "def456",
            "status": "started",
            "speed": "rapid",
            "players": {
                "white": {"user": {"name": "Alice"}, "rating": 2000},
                "black": {"user": {"name": "Bob"}, "rating": 1950}
            },
            "pgn": "[UTCDate \"2026.12.20\"]\n[Date \"????.??.??\"]\n\n1. d4 d5 *"
        });
        let entry_utc = parse_lichess_game_json(&j_utc).unwrap();
        assert_eq!(entry_utc.game.as_ref().unwrap().date(), "2026.12.20");
    }

    #[test]
    fn watchlist_matches_reordered_player_keys_and_parses_lichess_status() {
        let mut wl = LiveWatchlist::default();
        assert!(wl.toggle_player("Carlsen, Magnus"));
        assert!(wl.is_player_watched("Magnus Carlsen"));
        assert!(wl.is_player_watched("carlsen, magnus"));

        let status = json!([
            {"id": "drnykterstein", "name": "DrNykterstein", "online": true, "playingId": "xyz789"},
            {"id": "hikaru", "name": "Hikaru", "online": true}
        ]);
        let playing = parse_lichess_users_playing_status(&status);
        assert_eq!(
            playing,
            vec![("DrNykterstein".to_string(), "xyz789".to_string())]
        );
    }

    #[test]
    fn broadcast_summary_extracts_lichess_tour_image_url() {
        let top = r#"{
            "active": [
                {
                    "tour": {
                        "id": "tata2026",
                        "name": "Tata Steel 2026",
                        "image": "https://image.lichess1.org/display?fmt=webp&h=400&op=thumbnail&path=relay:tata.png",
                        "info": { "format": "Round Robin", "tc": "100+30" }
                    },
                    "round": { "id": "r1", "name": "Round 1", "ongoing": true }
                }
            ]
        }"#;
        let list = parse_lichess_broadcast_top(top);
        assert_eq!(list.len(), 1);
        assert_eq!(
            list[0].image_url.as_deref(),
            Some("https://image.lichess1.org/display?fmt=webp&h=400&op=thumbnail&path=relay:tata.png")
        );
    }

    #[test]
    fn windows_toast_xml_escapes_untrusted_text_and_isolates_script() {
        let summary = "A\u{2018}B\u{2019}C\u{201A}D\u{201B}E & <tag> \"q\" 's'";
        let body = "line1\nline2\r\n$(calc); & < > \" ' \0\u{0007}\u{FFFE}\u{FFFF}tail";
        let xml = build_windows_toast_xml(summary, body);
        assert_eq!(
            xml,
            concat!(
                "<toast><visual><binding template=\"ToastText02\">",
                "<text id=\"1\">A\u{2018}B\u{2019}C\u{201A}D\u{201B}E &amp; &lt;tag&gt; &quot;q&quot; &apos;s&apos;</text>",
                "<text id=\"2\">line1 line2  $(calc); &amp; &lt; &gt; &quot; &apos; tail</text>",
                "</binding></visual></toast>"
            )
        );
        assert!(!xml.contains('\0'));
        assert!(!xml.contains('\n'));
        assert!(!xml.contains('\r'));
        assert!(!xml.contains('\u{0007}'));
        assert!(!xml.contains('\u{FFFE}'));
        assert!(!xml.contains('\u{FFFF}'));
        assert!(xml.contains("$(calc);"));
        assert!(WINDOWS_TOAST_SCRIPT.contains("$env:BRETT_TOAST_XML"));
        assert!(!WINDOWS_TOAST_SCRIPT.contains("$xml.LoadXml('"));

        assert_eq!(
            xml_escape_text("a\u{0001}\u{001F}\u{FFFE}\u{FFFF}b\tc\nd\re"),
            "ab c d e"
        );
        assert_eq!(xml_escape_text("&<>\"'"), "&amp;&lt;&gt;&quot;&apos;");
    }

    #[test]
    fn gvariant_escape_filters_nul_controls_and_escapes_quotes() {
        let escaped = gvariant_escape("a\0b\nc\rd\te\x07f'g\\h");
        assert_eq!(escaped, "ab c d e f\\'g\\\\h");
        assert!(!escaped.contains('\0'));
        assert_eq!(gvariant_escape("plain"), "plain");
    }

    #[test]
    fn live_watchlist_batch_round_helpers() {
        let mut wl = LiveWatchlist::default();
        assert!(wl.set_round_watched(" r1 ", true));
        assert!(!wl.set_round_watched("r1", true));
        assert!(wl.is_round_watched("r1"));
        assert!(!wl.set_round_watched("", true));
        assert!(!wl.set_round_watched("   ", true));

        assert_eq!(
            wl.set_rounds_watched(
                &[
                    "r2".to_string(),
                    "r3".to_string(),
                    "r1".to_string(),
                    " ".to_string(),
                    "r3".to_string(),
                ],
                true
            ),
            2
        );
        assert_eq!(
            wl.rounds,
            vec!["r1".to_string(), "r2".to_string(), "r3".to_string()]
        );
        assert_eq!(
            wl.set_rounds_watched(&["r1".to_string(), "missing".to_string()], false),
            1
        );
        assert!(!wl.is_round_watched("r1"));
        assert!(wl.remove_round(" r2 "));
        assert!(!wl.remove_round("r2"));
        assert!(!wl.remove_round(""));
        assert_eq!(wl.rounds, vec!["r3".to_string()]);
        assert!(wl.set_round_watched("r3", false));
        assert!(!wl.set_round_watched("r3", false));
        assert!(wl.rounds.is_empty());
    }

    #[test]
    fn parse_lichess_broadcast_standings_sorts_and_extracts_stats() {
        let payload = json!([
            {
                "name": "bob",
                "rank": 2,
                "score": 4.5,
                "rating": 2400,
                "tiebreaks": [{"extendedCode": "BH", "description": "Buchholz", "points": 11.0}],
                "ratingDiffs": {"rapid": -3},
                "performances": {"rapid": {"rating": 2410, "isUncertain": true}}
            },
            {
                "name": "Cara",
                "rank": 2,
                "score": 4.5,
                "rating": 2450,
                "tiebreaks": [{"extendedCode": "BH", "description": "Buchholz", "points": 11.0}]
            },
            {"score": 3.0},
            "junk",
            {
                "name": "dave",
                "rank": 2,
                "score": 4.5,
                "rating": 2600,
                "tiebreaks": [{"extendedCode": "BH", "description": "Buchholz", "points": 10.0}]
            },
            {
                "name": "carol",
                "rank": 2,
                "score": 4.5,
                "rating": 2450,
                "tiebreaks": [{"extendedCode": "BH", "description": "Buchholz", "points": 11.0}]
            },
            {
                "name": "alice",
                "rank": 1,
                "score": 5.0,
                "rating": 2500,
                "tiebreaks": [{"extendedCode": "BH", "description": "Buchholz", "points": 12.0}],
                "ratingDiffs": {"standard": 7},
                "performances": {"standard": {"rating": 2700, "isUncertain": false}}
            },
            {
                "name": "ranked3",
                "rank": 3,
                "score": 5.5,
                "rating": 2000
            },
            {
                "name": "Unranked High",
                "score": 6.5,
                "rating": 2300
            },
            {
                "name": "unranked low",
                "score": 6.0,
                "rating": 2300
            }
        ]);
        let rows = parse_lichess_broadcast_standings("tid1", "Tata Steel", &payload).unwrap();
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "alice",
                "Cara",
                "carol",
                "bob",
                "dave",
                "ranked3",
                "Unranked High",
                "unranked low"
            ]
        );
        assert_eq!(rows.len(), 8);
        assert_eq!(rows[0].tour_id, "tid1");
        assert_eq!(rows[0].tour_name, "Tata Steel");
        assert_eq!(rows[0].rating_diff, Some(7));
        assert_eq!(rows[0].performance, Some(2700));
        assert!(!rows[0].performance_uncertain);
        let bob = rows.iter().find(|r| r.name == "bob").unwrap();
        assert_eq!(bob.rating_diff, Some(-3));
        assert_eq!(bob.performance, Some(2410));
        assert!(bob.performance_uncertain);
        assert!(parse_lichess_broadcast_standings("tid1", "T", &json!({})).is_err());
        assert!(parse_lichess_broadcast_standings("tid1", "T", &json!([])).is_err());
    }

    #[test]
    fn parse_broadcast_round_activity_detects_move_start() {
        let empty_future = json!({
            "tour": {"name": "Candidates 2026"},
            "round": {"name": "Round 9", "ongoing": false, "finished": false},
            "games": []
        });
        let activity = parse_broadcast_round_activity("r9", &empty_future);
        assert_eq!(
            activity,
            BroadcastRoundActivity {
                round_id: "r9".to_string(),
                tour_name: "Candidates 2026".to_string(),
                round_name: "Round 9".to_string(),
                ongoing: false,
                finished: false,
                total_games: 0,
                games_with_moves: 0,
            }
        );
        assert!(!activity.has_moves_started());

        let fallback = parse_broadcast_round_activity("rfallback", &json!({}));
        assert_eq!(fallback.tour_name, "Broadcast");
        assert_eq!(fallback.round_name, "rfallback");
        assert_eq!(fallback.total_games, 0);
        assert!(!fallback.has_moves_started());

        let starting_fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let pairings = json!({
            "tour": {"name": "Candidates 2026"},
            "round": {"name": "Round 1", "ongoing": true, "finished": false},
            "games": [
                {"id": "g1", "fen": starting_fen},
                {"id": "g2", "fen": starting_fen, "lastMove": "   "},
                {"id": "g3"}
            ]
        });
        let activity = parse_broadcast_round_activity("r1", &pairings);
        assert_eq!(activity.total_games, 3);
        assert_eq!(activity.games_with_moves, 0);
        assert!(!activity.has_moves_started());
        assert!(activity.ongoing);
        assert!(!activity.finished);

        let first_move = json!({
            "tour": {"name": "Candidates 2026"},
            "round": {"name": "Round 1", "ongoing": true, "finished": false},
            "games": [
                {"id": "g1", "fen": starting_fen, "lastMove": "e2e4"},
                {"id": "g2", "fen": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"},
                {"id": "g3", "fen": starting_fen}
            ]
        });
        let activity = parse_broadcast_round_activity("r1", &first_move);
        assert_eq!(activity.total_games, 3);
        assert_eq!(activity.games_with_moves, 2);
        assert!(activity.has_moves_started());

        let chess960_start = json!({
            "tour": {"name": "Freestyle 2026"},
            "round": {"name": "Round 1", "ongoing": true, "finished": false},
            "games": [
                {"id": "g960", "fen": "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w KQkq - 0 1"}
            ]
        });
        let act960 = parse_broadcast_round_activity("r960", &chess960_start);
        assert_eq!(act960.total_games, 1);
        assert_eq!(act960.games_with_moves, 0);
        assert!(!act960.has_moves_started());

        let mixed_tb = json!([
            {"name": "A", "rank": 1, "score": 5.0, "rating": 2600, "tiebreaks": [{"extendedCode": "BH", "points": 10.0}]},
            {"name": "B", "rank": 1, "score": 5.0, "rating": 2500},
            {"name": "C", "rank": 1, "score": 5.0, "rating": 2400, "tiebreaks": [{"extendedCode": "BH", "points": 12.0}]}
        ]);
        let sorted_mixed = parse_lichess_broadcast_standings("tid2", "Mixed", &mixed_tb).unwrap();
        let mixed_names: Vec<&str> = sorted_mixed.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(mixed_names, vec!["C", "A", "B"]);
    }
}
