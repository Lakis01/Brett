//! Bridge for importing PGN games from German, regional, international, and
//! custom chess league/tournament providers.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::domain::{Game, parse_pgn};

pub const LIGAMANAGER_BASE_URL: &str = "https://ligamanager.schachbund-bayern.de";
pub const DSB_BASE_URL: &str = "https://ergebnisdienst.schachbund.de";
pub const CHESS_RESULTS_POST_PREFIX: &str = "brett-cr-post:";
pub const FOUR_NCL_DIV_PREFIX: &str = "brett-4ncl-div:";

const USER_AGENT: &str = "Brett/0.3 (+https://github.com/Lakis01/Brett)";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LeaguePortal {
    #[default]
    LigaManagerBayern,
    DsbErgebnisdienst,
}

impl LeaguePortal {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::LigaManagerBayern => "LigaManager Bayern",
            Self::DsbErgebnisdienst => "DSB Ergebnisdienst",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CountryRegion {
    Dach,
    WesternEurope,
    NorthernEurope,
    CentralEasternEurope,
    SouthernBalkans,
    Americas,
    AsiaPacificAfrica,
    International,
    Custom,
}

impl CountryRegion {
    pub const ALL: [Self; 9] = [
        Self::Dach,
        Self::WesternEurope,
        Self::NorthernEurope,
        Self::CentralEasternEurope,
        Self::SouthernBalkans,
        Self::Americas,
        Self::AsiaPacificAfrica,
        Self::International,
        Self::Custom,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dach => "DACH",
            Self::WesternEurope => "Western Europe",
            Self::NorthernEurope => "Northern Europe",
            Self::CentralEasternEurope => "Central & Eastern Europe",
            Self::SouthernBalkans => "Southern Europe & Balkans",
            Self::Americas => "Americas",
            Self::AsiaPacificAfrica => "Asia-Pacific & Africa",
            Self::International => "International",
            Self::Custom => "Custom",
        }
    }
}

#[must_use]
pub fn country_region(country_code: &str, country_name: &str) -> CountryRegion {
    let code = country_code.trim().to_ascii_uppercase();
    match code.as_str() {
        "GER" | "AUT" | "SUI" | "LIE" => CountryRegion::Dach,
        "ENG" | "SCO" | "WLS" | "IRL" | "FRA" | "NED" | "BEL" | "LUX" => {
            CountryRegion::WesternEurope
        }
        "SWE" | "NOR" | "DEN" | "FIN" | "ISL" | "FAI" | "EST" | "LAT" | "LTU" => {
            CountryRegion::NorthernEurope
        }
        "POL" | "CZE" | "SVK" | "HUN" | "ROU" | "UKR" | "MDA" | "GEO" | "ARM" | "AZE" | "KAZ"
        | "UZB" => CountryRegion::CentralEasternEurope,
        "ESP" | "POR" | "ITA" | "GRE" | "CYP" | "MLT" | "CRO" | "SLO" | "SRB" | "BIH" | "MNE"
        | "MKD" | "ALB" | "BUL" | "TUR" | "ISR" => CountryRegion::SouthernBalkans,
        "USA" | "CAN" | "MEX" | "ARG" | "BRA" | "CHI" | "COL" | "PER" | "CUB" | "URU" => {
            CountryRegion::Americas
        }
        "IND" | "CHN" | "VIE" | "PHI" | "SGP" | "MAS" | "INA" | "AUS" | "NZL" | "JPN" | "KOR"
        | "EGY" | "RSA" | "MAR" | "TUN" | "ALG" | "UAE" => CountryRegion::AsiaPacificAfrica,
        _ => match country_name {
            "Custom" => CountryRegion::Custom,
            "International" | "" => CountryRegion::International,
            _ => CountryRegion::International,
        },
    }
}

/// European-style chess league season selector (split seasons start ~Aug/Sep).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LeagueSeason {
    #[default]
    Current,
    /// Split season starting in `start_year`, e.g. `Split(2025)` = `2025/26`.
    Split(u32),
    All,
}

#[must_use]
pub fn current_split_season_start_year() -> u32 {
    let today = crate::players::today();
    let year = today / 10_000;
    let month = (today / 100) % 100;
    if month >= 8 {
        year
    } else {
        year.saturating_sub(1)
    }
}

impl LeagueSeason {
    #[must_use]
    pub fn effective_start_year(self) -> Option<u32> {
        match self {
            Self::Current => Some(current_split_season_start_year()),
            Self::Split(y) => Some(y),
            Self::All => None,
        }
    }

    #[must_use]
    pub fn recent_options(past_count: usize) -> Vec<Self> {
        let cur = current_split_season_start_year();
        let mut out = vec![Self::Current];
        for offset in 1..=past_count {
            if let Some(y) = cur.checked_sub(offset as u32)
                && y >= 2000
            {
                out.push(Self::Split(y));
            }
        }
        out.push(Self::All);
        out
    }

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Current => {
                let y = current_split_season_start_year();
                format!("Current ({y}/{:02})", (y + 1) % 100)
            }
            Self::Split(y) => format!("{y}/{:02}", (y + 1) % 100),
            Self::All => "All seasons".to_string(),
        }
    }

    #[must_use]
    pub fn short_label(self) -> String {
        match self {
            Self::Current | Self::Split(_) => {
                let y = self
                    .effective_start_year()
                    .unwrap_or_else(current_split_season_start_year);
                format!("{y}/{:02}", (y + 1) % 100)
            }
            Self::All => "All".to_string(),
        }
    }

    #[must_use]
    pub fn ligamanager_slug(self) -> Option<String> {
        match self {
            Self::Current => None,
            Self::Split(y) => Some(format!("{y}-{}", y + 1)),
            Self::All => None,
        }
    }

    #[must_use]
    pub fn cr_date_bounds(self) -> Option<(String, String)> {
        self.effective_start_year()
            .map(|y| (format!("{y}-07-01"), format!("{}-08-31", y + 1)))
    }

    #[must_use]
    pub fn storage_key(self) -> String {
        match self {
            Self::Current => "current".to_string(),
            Self::Split(y) => format!("split:{y}"),
            Self::All => "all".to_string(),
        }
    }

    #[must_use]
    pub fn from_storage_key(raw: &str) -> Self {
        let t = raw.trim();
        if let Some(y) = t.strip_prefix("split:").and_then(|s| s.parse::<u32>().ok()) {
            Self::Split(y)
        } else if t.eq_ignore_ascii_case("all") {
            Self::All
        } else {
            Self::Current
        }
    }

    #[must_use]
    pub fn matches_tournament(self, start_date: &str, end_date: &str, title: &str) -> bool {
        let Some(target_start) = self.effective_start_year() else {
            return true;
        };
        if let Some(title_start) = detect_split_season_in_text(title) {
            return title_start == target_start;
        }
        if let Some((sy, sm)) = parse_cr_year_month(start_date) {
            let inferred_start = if sm >= 8 { sy } else { sy.saturating_sub(1) };
            if inferred_start == target_start {
                return true;
            }
            // Individual/summer events during target_start+1 up to August still belong to target_start.
            if sy == target_start + 1 && sm <= 8 {
                return true;
            }
            // Multi-season check if end_date reaches into target_start+1.
            if let Some((ey, em)) = parse_cr_year_month(end_date) {
                let end_season = if em >= 8 { ey } else { ey.saturating_sub(1) };
                return end_season == target_start;
            }
            return false;
        }
        if let Some(year_only) = extract_single_year_in_text(title) {
            return year_only == target_start || year_only == target_start + 1;
        }
        true
    }
}

fn parse_cr_year_month(raw: &str) -> Option<(u32, u32)> {
    let digits: Vec<&str> = raw
        .trim()
        .split(['/', '-', '.'])
        .filter(|s| !s.is_empty())
        .collect();
    if digits.len() >= 2 && digits[0].len() == 4 {
        let y = digits[0].parse::<u32>().ok()?;
        let m = digits[1]
            .parse::<u32>()
            .ok()
            .filter(|&m| (1..=12).contains(&m))?;
        return Some((y, m));
    }
    if digits.len() >= 3 && digits[2].len() == 4 {
        let y = digits[2].parse::<u32>().ok()?;
        let m = digits[1]
            .parse::<u32>()
            .ok()
            .filter(|&m| (1..=12).contains(&m))?;
        return Some((y, m));
    }
    None
}

fn detect_split_season_in_text(text: &str) -> Option<u32> {
    let bytes = text.as_bytes();
    for i in 0..bytes.len() {
        if i + 4 > bytes.len() || !bytes[i..i + 4].iter().all(u8::is_ascii_digit) {
            continue;
        }
        if i > 0 && bytes[i - 1].is_ascii_digit() {
            continue;
        }
        let Ok(y1) = text[i..i + 4].parse::<u32>() else {
            continue;
        };
        if !(1990..=2099).contains(&y1) {
            continue;
        }
        let Some(&sep) = bytes.get(i + 4) else {
            continue;
        };
        if sep != b'/' && sep != b'-' {
            continue;
        }
        let tail = &bytes[i + 5..];
        if tail.len() >= 4
            && tail[..4].iter().all(u8::is_ascii_digit)
            && !tail.get(4).is_some_and(u8::is_ascii_digit)
            && let Ok(y2) = text[i + 5..i + 9].parse::<u32>()
            && y2 == y1 + 1
        {
            return Some(y1);
        }
        if tail.len() >= 2
            && tail[..2].iter().all(u8::is_ascii_digit)
            && !tail.get(2).is_some_and(u8::is_ascii_digit)
            && let Ok(y2_short) = text[i + 5..i + 7].parse::<u32>()
            && y2_short == (y1 + 1) % 100
        {
            return Some(y1);
        }
    }
    None
}

fn extract_single_year_in_text(text: &str) -> Option<u32> {
    let bytes = text.as_bytes();
    let mut found = None;
    for i in 0..bytes.len() {
        if i + 4 > bytes.len() || !bytes[i..i + 4].iter().all(u8::is_ascii_digit) {
            continue;
        }
        let prev_d = i > 0 && bytes[i - 1].is_ascii_digit();
        let next_d = bytes.get(i + 4).is_some_and(u8::is_ascii_digit);
        if prev_d || next_d {
            continue;
        }
        if let Ok(y) = text[i..i + 4].parse::<u32>()
            && (2000..=2099).contains(&y)
        {
            found = Some(y);
        }
    }
    found
}

/// Strip redundant season suffixes/years (`Saison 2025/26`, `2025/2026`, `2025-26`)
/// so league labels remain compact inside a selected season view.
#[must_use]
pub fn strip_season_from_title(title: &str) -> String {
    let mut s = title.trim().to_string();
    let tokens: Vec<&str> = s.split_whitespace().collect();
    let mut kept: Vec<String> = Vec::with_capacity(tokens.len());
    let mut skip_next = false;
    for (idx, &tok) in tokens.iter().enumerate() {
        if skip_next {
            skip_next = false;
            continue;
        }
        let clean =
            tok.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ',' | '-' | '–'));
        let lower = clean.to_ascii_lowercase();
        if (lower == "saison" || lower == "season" || lower == "sezon" || lower == "stagione")
            && tokens.get(idx + 1).is_some_and(|n| {
                detect_split_season_in_text(n).is_some() || extract_single_year_in_text(n).is_some()
            })
        {
            skip_next = true;
            continue;
        }
        if detect_split_season_in_text(clean).is_some() && clean.len() <= 11 {
            continue;
        }
        if idx + 1 == tokens.len()
            && clean.len() == 4
            && extract_single_year_in_text(clean).is_some()
        {
            continue;
        }
        kept.push(tok.to_string());
    }
    s = kept.join(" ");
    let trimmed = s
        .trim_matches(|c: char| matches!(c, '-' | '–' | '/' | ':' | '·' | ' '))
        .to_string();
    if trimmed.is_empty() {
        title.trim().to_string()
    } else {
        trimmed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    LigaManagerBayern,
    DsbErgebnisdienst,
    LichessBroadcast,
    ChessResultsFederation,
    RegionalHtmlPortal,
    CustomUrl,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChessResultsTournamentType {
    #[default]
    TeamRoundRobin,
    TeamSwiss,
    All,
    IndividualSwiss,
    IndividualRoundRobin,
}

impl ChessResultsTournamentType {
    pub const ALL: [Self; 5] = [
        Self::TeamRoundRobin,
        Self::TeamSwiss,
        Self::All,
        Self::IndividualSwiss,
        Self::IndividualRoundRobin,
    ];

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::TeamRoundRobin => "2",
            Self::TeamSwiss => "3",
            Self::All => "5",
            Self::IndividualSwiss => "0",
            Self::IndividualRoundRobin => "1",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::TeamRoundRobin => "Team Leagues (RR)",
            Self::TeamSwiss => "Team Swiss",
            Self::All => "All Tournaments",
            Self::IndividualSwiss => "Individual Swiss",
            Self::IndividualRoundRobin => "Individual RR",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChessResultsTournament {
    pub tnr: String,
    pub title: String,
    pub fed: String,
    pub last_update: String,
    pub start_date: String,
    pub end_date: String,
    pub bulk_pgn_url: String,
}

#[must_use]
pub fn parse_cr_default_query(default_query: Option<&str>) -> (String, ChessResultsTournamentType) {
    let raw = default_query.unwrap_or("").trim();
    if raw.is_empty() {
        return ("-".to_string(), ChessResultsTournamentType::All);
    }
    let (fed_raw, kind_raw) = raw.split_once(':').unwrap_or((raw, "all"));
    let fed = if fed_raw.trim().is_empty() {
        "-".to_string()
    } else {
        fed_raw.trim().to_ascii_uppercase()
    };
    let tour_type = match kind_raw.trim().to_ascii_lowercase().as_str() {
        "team" | "rr" => ChessResultsTournamentType::TeamRoundRobin,
        "teamswiss" => ChessResultsTournamentType::TeamSwiss,
        "swiss" => ChessResultsTournamentType::IndividualSwiss,
        "indrr" => ChessResultsTournamentType::IndividualRoundRobin,
        _ => ChessResultsTournamentType::All,
    };
    (fed, tour_type)
}

#[derive(Clone, Copy, Debug)]
pub struct ProviderDescriptor {
    pub id: &'static str,
    pub name: &'static str,
    pub region: &'static str,
    pub country_code: &'static str,
    pub country_name: &'static str,
    pub kind: ProviderKind,
    pub url: &'static str,
    pub keywords: &'static str,
    pub default_query: Option<&'static str>,
}

pub static PROVIDER_CATALOG: &[ProviderDescriptor] = &[
    // --- DACH (Germany, Austria, Switzerland) ---
    ProviderDescriptor {
        id: "dsb-ergebnisdienst",
        name: "DSB Ergebnisdienst (Bundesliga & Oberligen)",
        region: "Germany (DSB)",
        country_code: "GER",
        country_name: "Germany",
        kind: ProviderKind::DsbErgebnisdienst,
        url: "https://ergebnisdienst.schachbund.de",
        keywords: "dsb schachbund bundesliga oberliga nrw landesliga deutschland germany bedh",
        default_query: None,
    },
    ProviderDescriptor {
        id: "ligamanager-bayern",
        name: "LigaManager Bayern (BSB)",
        region: "Bavaria (BSB)",
        country_code: "GER",
        country_name: "Germany",
        kind: ProviderKind::LigaManagerBayern,
        url: "https://ligamanager.schachbund-bayern.de",
        keywords: "bayern bavaria bsb muenchen nuernberg oberliga landesliga regionalliga bezirksliga kreisliga erlangen passau",
        default_query: None,
    },
    ProviderDescriptor {
        id: "chess-results-ger",
        name: "Germany — Team Leagues (Chess-Results)",
        region: "Germany",
        country_code: "GER",
        country_name: "Germany",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=GER",
        keywords: "germany deutschland chess-results bundesliga mannschaft team pgn",
        default_query: Some("GER:team"),
    },
    ProviderDescriptor {
        id: "chess-results-aut",
        name: "Austria — Bundesliga & Landesligen (Chess-Results)",
        region: "Austria",
        country_code: "AUT",
        country_name: "Austria",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=AUT",
        keywords: "oesterreich austria wien graz salzburg tirol vorarlberg bundesliga landesliga oesb chess-results",
        default_query: Some("AUT:team"),
    },
    ProviderDescriptor {
        id: "chess-results-aut-all",
        name: "Austria — Opens & Staatsmeisterschaft (Chess-Results)",
        region: "Austria",
        country_code: "AUT",
        country_name: "Austria",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=AUT",
        keywords: "oesterreich austria open staatsmeisterschaft turnier chess-results",
        default_query: Some("AUT:all"),
    },
    ProviderDescriptor {
        id: "smm-switzerland",
        name: "Switzerland — SMM Nationalliga (Lichess)",
        region: "Switzerland (SMM)",
        country_code: "SUI",
        country_name: "Switzerland",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "schweiz switzerland smm nationalliga nla zurich basel genf ssb",
        default_query: Some("SMM"),
    },
    ProviderDescriptor {
        id: "sgm-switzerland",
        name: "Switzerland — SGM Bundesliga (Lichess)",
        region: "Switzerland (SGM)",
        country_code: "SUI",
        country_name: "Switzerland",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "schweiz switzerland sgm bundesliga gruppenmeisterschaft ssb",
        default_query: Some("SGM"),
    },
    ProviderDescriptor {
        id: "chess-results-sui",
        name: "Switzerland — Tournaments with PGNs (Chess-Results)",
        region: "Switzerland",
        country_code: "SUI",
        country_name: "Switzerland",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=SUI",
        keywords: "schweiz switzerland biel davos bundesturnier chess-results pgn",
        default_query: Some("SUI:all"),
    },
    // --- Western Europe ---
    ProviderDescriptor {
        id: "4ncl-uk",
        name: "4NCL — Divisions & Seasons Archive",
        region: "United Kingdom (4NCL)",
        country_code: "ENG",
        country_name: "United Kingdom",
        kind: ProviderKind::RegionalHtmlPortal,
        url: "https://4ncl.co.uk/pgn-replay.htm",
        keywords: "4ncl uk england british league division 1 2 3 4 london pgn",
        default_query: None,
    },
    ProviderDescriptor {
        id: "4ncl-lichess",
        name: "4NCL — Live Broadcasts (Lichess)",
        region: "United Kingdom (Lichess)",
        country_code: "ENG",
        country_name: "United Kingdom",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "4ncl uk england british league lichess broadcast",
        default_query: Some("4NCL"),
    },
    ProviderDescriptor {
        id: "chess-results-eng",
        name: "United Kingdom — Tournaments with PGNs (Chess-Results)",
        region: "United Kingdom",
        country_code: "ENG",
        country_name: "United Kingdom",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=ENG",
        keywords: "england uk british varsity league open london chess-results pgn",
        default_query: Some("ENG:all"),
    },
    ProviderDescriptor {
        id: "meesterklasse-nl",
        name: "Netherlands — Meesterklasse (Lichess)",
        region: "Netherlands",
        country_code: "NED",
        country_name: "Netherlands",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "netherlands holland knsb meesterklasse kennemer amsterdam",
        default_query: Some("Dutch Meesterklasse"),
    },
    ProviderDescriptor {
        id: "chess-results-ned",
        name: "Netherlands — KNSB Meesterklasse (Chess-Results)",
        region: "Netherlands",
        country_code: "NED",
        country_name: "Netherlands",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=NED",
        keywords: "netherlands holland knsb meesterklasse chess-results pgn",
        default_query: Some("NED:team"),
    },
    ProviderDescriptor {
        id: "top16-france",
        name: "France — Top 16 Club Championship (Lichess)",
        region: "France",
        country_code: "FRA",
        country_name: "France",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "france top 16 top16 ffe paris lyon marseille bordeaux",
        default_query: Some("French Top 16"),
    },
    // --- Northern Europe ---
    ProviderDescriptor {
        id: "skakligaen-denmark",
        name: "Denmark — Skakligaen (Lichess)",
        region: "Denmark",
        country_code: "DEN",
        country_name: "Denmark",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "denmark danmark skakligaen copenhagen",
        default_query: Some("Skakligaen"),
    },
    ProviderDescriptor {
        id: "eliteserien-norway",
        name: "Norway — Eliteserien (Lichess)",
        region: "Norway",
        country_code: "NOR",
        country_name: "Norway",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "norway norge eliteserien oslo offerspill",
        default_query: Some("Norwegian Team League Eliteserien"),
    },
    ProviderDescriptor {
        id: "elitserien-sweden",
        name: "Sweden — Elitserien (Lichess)",
        region: "Sweden",
        country_code: "SWE",
        country_name: "Sweden",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "sweden sverige elitserien stockholm lund",
        default_query: Some("Elitserien"),
    },
    ProviderDescriptor {
        id: "chess-results-fai",
        name: "Faroe Islands — Liðkappingin (Chess-Results)",
        region: "Faroe Islands",
        country_code: "FAI",
        country_name: "Faroe Islands",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=FAI",
        keywords: "faroe torshavn lidkappingin chess-results",
        default_query: Some("FAI:team"),
    },
    ProviderDescriptor {
        id: "chess-results-ltu",
        name: "Lithuania — LŠL & Pirma Lyga (Chess-Results)",
        region: "Lithuania",
        country_code: "LTU",
        country_name: "Lithuania",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=LTU",
        keywords: "lithuania lietuva vilnius kaunas lsl chess-results",
        default_query: Some("LTU:team"),
    },
    // --- Central & Eastern Europe ---
    ProviderDescriptor {
        id: "ekstraliga-poland",
        name: "Poland — Ekstraliga (Lichess)",
        region: "Poland",
        country_code: "POL",
        country_name: "Poland",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "poland polska ekstraliga pzszach warsaw wroclaw",
        default_query: Some("Ekstraliga"),
    },
    ProviderDescriptor {
        id: "extraliga-czech",
        name: "Czechia — Extraliga (Lichess)",
        region: "Czechia",
        country_code: "CZE",
        country_name: "Czechia",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "czech extraliga prague novy bor",
        default_query: Some("sachy.cz Extraliga"),
    },
    ProviderDescriptor {
        id: "chess-results-cze",
        name: "Czechia — Team Leagues (Chess-Results)",
        region: "Czechia",
        country_code: "CZE",
        country_name: "Czechia",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=CZE",
        keywords: "czechia czech extraliga liga prebor chess-results pgn",
        default_query: Some("CZE:team"),
    },
    ProviderDescriptor {
        id: "chess-results-svk",
        name: "Slovakia — Extraliga & 1. Liga (Chess-Results)",
        region: "Slovakia",
        country_code: "SVK",
        country_name: "Slovakia",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=SVK",
        keywords: "slovakia slovak extraliga 1.liga chess-results pgn bratislava",
        default_query: Some("SVK:team"),
    },
    ProviderDescriptor {
        id: "extraliga-slovakia",
        name: "Slovakia — Extraliga (Lichess)",
        region: "Slovakia",
        country_code: "SVK",
        country_name: "Slovakia",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "slovakia slovak extraliga tipos bratislava",
        default_query: Some("šachová extraliga"),
    },
    ProviderDescriptor {
        id: "superleague-hungary",
        name: "Hungary — Superleague / NB I (Lichess)",
        region: "Hungary",
        country_code: "HUN",
        country_name: "Hungary",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "hungary magyar hungarian budapest superleague team",
        default_query: Some("Hungarian Superleague"),
    },
    ProviderDescriptor {
        id: "chess-results-hun",
        name: "Hungary — Team Leagues (Chess-Results)",
        region: "Hungary",
        country_code: "HUN",
        country_name: "Hungary",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=HUN",
        keywords: "hungary magyar csapatbajnoksag chess-results pgn",
        default_query: Some("HUN:team"),
    },
    ProviderDescriptor {
        id: "superliga-romania",
        name: "Romania — Superliga (Lichess)",
        region: "Romania",
        country_code: "ROU",
        country_name: "Romania",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "romania superliga bucharest cluj",
        default_query: Some("Romanian Team Championships Superliga"),
    },
    ProviderDescriptor {
        id: "chess-results-rou",
        name: "Romania — Superliga (Chess-Results)",
        region: "Romania",
        country_code: "ROU",
        country_name: "Romania",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=ROU",
        keywords: "romania superliga campionatul chess-results pgn",
        default_query: Some("ROU:team"),
    },
    // --- Southern Europe & Balkans ---
    ProviderDescriptor {
        id: "ceclub-spain",
        name: "Spain — CECLUB / División de Honor (Lichess)",
        region: "Spain",
        country_code: "ESP",
        country_name: "Spain",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "spain espana ceclub fedo madrid barcelona",
        default_query: Some("CECLUB"),
    },
    ProviderDescriptor {
        id: "chess-results-esp",
        name: "Spain — Team Leagues (Chess-Results)",
        region: "Spain",
        country_code: "ESP",
        country_name: "Spain",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=ESP",
        keywords: "spain espana equipos liga chess-results pgn",
        default_query: Some("ESP:team"),
    },
    ProviderDescriptor {
        id: "cis-italy",
        name: "Italy — CIS Serie Master (Lichess)",
        region: "Italy",
        country_code: "ITA",
        country_name: "Italy",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "italy italia cis fsi serie master roma milano",
        default_query: Some("CIS"),
    },
    ProviderDescriptor {
        id: "chess-results-ita",
        name: "Italy — CIS Serie Leagues (Chess-Results)",
        region: "Italy",
        country_code: "ITA",
        country_name: "Italy",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=ITA",
        keywords: "italy italia cis fsi serie chess-results pgn",
        default_query: Some("ITA:team"),
    },
    ProviderDescriptor {
        id: "croatia-team-lichess",
        name: "Croatia — 1. A / 1. B HŠL (Lichess)",
        region: "Croatia",
        country_code: "CRO",
        country_name: "Croatia",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "croatia hrvatska ekipno prvenstvo hsl",
        default_query: Some("Croatian Team"),
    },
    ProviderDescriptor {
        id: "chess-results-cro",
        name: "Croatia — Team Leagues (Chess-Results)",
        region: "Croatia",
        country_code: "CRO",
        country_name: "Croatia",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=CRO",
        keywords: "croatia hrvatska ekipno prvenstvo liga chess-results pgn",
        default_query: Some("CRO:team"),
    },
    ProviderDescriptor {
        id: "chess-results-slo",
        name: "Slovenia — Team Leagues (Chess-Results)",
        region: "Slovenia",
        country_code: "SLO",
        country_name: "Slovenia",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=SLO",
        keywords: "slovenia slovenija drzavna clanska liga chess-results pgn",
        default_query: Some("SLO:team"),
    },
    ProviderDescriptor {
        id: "prva-liga-serbia",
        name: "Serbia — Super League (Lichess)",
        region: "Serbia",
        country_code: "SRB",
        country_name: "Serbia",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "serbia srbija prva liga super league belgrade novi sad",
        default_query: Some("Serbian Super League"),
    },
    ProviderDescriptor {
        id: "chess-results-srb",
        name: "Serbia — Prva & Druga Liga (Chess-Results)",
        region: "Serbia",
        country_code: "SRB",
        country_name: "Serbia",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=SRB",
        keywords: "serbia srbija prva liga druga liga chess-results pgn",
        default_query: Some("SRB:team"),
    },
    ProviderDescriptor {
        id: "chess-results-bih",
        name: "Bosnia & Herzegovina — Premijer Liga (Chess-Results)",
        region: "Bosnia & Herzegovina",
        country_code: "BIH",
        country_name: "Bosnia & Herzegovina",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=BIH",
        keywords: "bosnia herzegovina sarajevo bih premijer liga chess-results",
        default_query: Some("BIH:team"),
    },
    ProviderDescriptor {
        id: "chess-results-mkd",
        name: "North Macedonia — First League (Chess-Results)",
        region: "North Macedonia",
        country_code: "MKD",
        country_name: "North Macedonia",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=MKD",
        keywords: "macedonia skopje struga ekipen sampionat chess-results",
        default_query: Some("MKD:team"),
    },
    ProviderDescriptor {
        id: "superleague-turkey",
        name: "Turkey — Super League / TSF (Lichess)",
        region: "Turkey",
        country_code: "TUR",
        country_name: "Turkey",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "turkey turkiye tsf turkish super league istanbul ankara",
        default_query: Some("Turkish Super League"),
    },
    ProviderDescriptor {
        id: "chess-results-isr",
        name: "Israel — National League (Chess-Results)",
        region: "Israel",
        country_code: "ISR",
        country_name: "Israel",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=ISR",
        keywords: "israel tel aviv jerusalem beer sheva leumit national team chess-results",
        default_query: Some("ISR:team"),
    },
    // --- Americas ---
    ProviderDescriptor {
        id: "chess-results-arg",
        name: "Argentina — Team Leagues (Chess-Results)",
        region: "Argentina",
        country_code: "ARG",
        country_name: "Argentina",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=ARG",
        keywords: "argentina buenos aires fada liga nacional fasgba chess-results",
        default_query: Some("ARG:team"),
    },
    ProviderDescriptor {
        id: "chess-results-bra",
        name: "Brazil — Interclubes & Ligas (Chess-Results)",
        region: "Brazil",
        country_code: "BRA",
        country_name: "Brazil",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=BRA",
        keywords: "brazil brasil sao paulo rio interclubes cbx chess-results",
        default_query: Some("BRA:team"),
    },
    ProviderDescriptor {
        id: "chess-results-mex",
        name: "Mexico — Liga Regional por Equipos (Chess-Results)",
        region: "Mexico",
        country_code: "MEX",
        country_name: "Mexico",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=MEX",
        keywords: "mexico cdmx fenamac liga equipos chess-results",
        default_query: Some("MEX:team"),
    },
    // --- Asia-Pacific & Africa ---
    ProviderDescriptor {
        id: "chinese-league-lichess",
        name: "China — Chinese Chess League (Lichess)",
        region: "China",
        country_code: "CHN",
        country_name: "China",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "china ccl chinese chess league division a",
        default_query: Some("Chinese Chess League"),
    },
    ProviderDescriptor {
        id: "chess-results-chn",
        name: "China — Chinese Chess League (Chess-Results)",
        region: "China",
        country_code: "CHN",
        country_name: "China",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=CHN",
        keywords: "china ccl beijing shanghai shenzhen division chess-results",
        default_query: Some("CHN:teamswiss"),
    },
    ProviderDescriptor {
        id: "chess-results-rsa",
        name: "South Africa — CTCF League (Chess-Results)",
        region: "South Africa",
        country_code: "RSA",
        country_name: "South Africa",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=RSA",
        keywords: "south africa cape town johannesburg ctcf league chessa chess-results",
        default_query: Some("RSA:team"),
    },
    ProviderDescriptor {
        id: "chess-results-mar",
        name: "Morocco — Championnat National Par Équipe (Chess-Results)",
        region: "Morocco",
        country_code: "MAR",
        country_name: "Morocco",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/fed.aspx?lan=1&fed=MAR",
        keywords: "morocco casablanca rabat frme equipe chess-results",
        default_query: Some("MAR:team"),
    },
    // --- International & Custom ---
    ProviderDescriptor {
        id: "lichess-broadcasts",
        name: "Lichess Broadcasts (OTB & Tournaments)",
        region: "International",
        country_code: "",
        country_name: "International",
        kind: ProviderKind::LichessBroadcast,
        url: "https://lichess.org/broadcast",
        keywords: "lichess broadcast tournament otb tata steel candidates olympiad open world cup",
        default_query: None,
    },
    ProviderDescriptor {
        id: "chess-results",
        name: "Chess-Results.com (All Countries · PGN Directory)",
        region: "International",
        country_code: "",
        country_name: "International",
        kind: ProviderKind::ChessResultsFederation,
        url: "https://s1.chess-results.com/TurnierSuche.aspx?lan=1",
        keywords: "chess-results partiesuche turniersuche swiss open fide club pgn tnr",
        default_query: Some("-:all"),
    },
    ProviderDescriptor {
        id: "pgnmentor",
        name: "PGN Mentor Archives (.zip PGN collections)",
        region: "International",
        country_code: "",
        country_name: "International",
        kind: ProviderKind::RegionalHtmlPortal,
        url: "https://www.pgnmentor.com/files.html",
        keywords: "pgnmentor archives openings players tournaments zip",
        default_query: None,
    },
    ProviderDescriptor {
        id: "custom-url",
        name: "Custom URL (.pgn, .zip, Chess-Results, or tournament page)",
        region: "Custom",
        country_code: "",
        country_name: "Custom",
        kind: ProviderKind::CustomUrl,
        url: "",
        keywords: "custom url direct pgn zip link paste html website",
        default_query: None,
    },
];

#[must_use]
pub fn filter_providers(query: &str) -> Vec<&'static ProviderDescriptor> {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if terms.is_empty() {
        return PROVIDER_CATALOG.iter().collect();
    }
    PROVIDER_CATALOG
        .iter()
        .filter(|p| {
            let hay = format!(
                "{} {} {} {} {} {} {}",
                p.id, p.name, p.region, p.country_name, p.country_code, p.url, p.keywords
            )
            .to_lowercase();
            terms.iter().all(|t| hay.contains(t))
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LichessBroadcastRound {
    pub id: String,
    pub name: String,
    pub ongoing: bool,
    pub finished: bool,
    pub pgn_url: String,
    pub starts_at_ms: Option<i64>,
    pub starts_after_previous: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LichessBroadcastTour {
    pub id: String,
    pub name: String,
    pub location: Option<String>,
    pub info: Option<String>,
    pub dates: Vec<i64>,
    pub all_pgn_url: String,
    pub rounds: Vec<LichessBroadcastRound>,
}

fn epoch_ms_to_ym(ms: i64) -> Option<(u32, u32)> {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant algorithm)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    if (1990..=2100).contains(&year) && (1..=12).contains(&m) {
        Some((year as u32, m as u32))
    } else {
        None
    }
}

impl LichessBroadcastTour {
    /// Infer the league split-season start year (e.g. `2026` for `2026/27`) from
    /// the broadcast title and start/end dates.
    #[must_use]
    pub fn inferred_season(&self) -> Option<LeagueSeason> {
        if let Some(y1) = detect_split_season_in_text(&self.name) {
            return Some(LeagueSeason::Split(y1));
        }
        let start_ym = self.dates.first().copied().and_then(epoch_ms_to_ym);
        let end_ym = self.dates.last().copied().and_then(epoch_ms_to_ym);
        if let Some((sy, sm)) = start_ym {
            if sm >= 8 {
                return Some(LeagueSeason::Split(sy));
            }
            if let Some((ey, em)) = end_ym
                && ey == sy
                && em >= 8
            {
                // Spring-through-autumn calendar-year league (e.g. Swiss SMM Mar–Oct 2026)
                return Some(LeagueSeason::Split(sy));
            }
            return Some(LeagueSeason::Split(sy.saturating_sub(1)));
        }
        extract_single_year_in_text(&self.name).map(LeagueSeason::Split)
    }
}

/// Distinct seasons present in a Lichess broadcast result list, newest first.
#[must_use]
pub fn available_broadcast_seasons(tours: &[LichessBroadcastTour]) -> Vec<LeagueSeason> {
    let mut years: BTreeSet<u32> = BTreeSet::new();
    for t in tours {
        if let Some(LeagueSeason::Split(y)) = t.inferred_season() {
            years.insert(y);
        }
    }
    let cur = current_split_season_start_year();
    let mut out: Vec<LeagueSeason> = years
        .into_iter()
        .rev()
        .map(|y| {
            if y == cur {
                LeagueSeason::Current
            } else {
                LeagueSeason::Split(y)
            }
        })
        .collect();
    if !out.is_empty() {
        out.push(LeagueSeason::All);
    }
    out
}

fn push_broadcast_value(value: &Value, out: &mut Vec<LichessBroadcastTour>) {
    let tour = value.get("tour").unwrap_or(value);
    let Some(id) = tour.get("id").and_then(Value::as_str).map(str::trim) else {
        return;
    };
    if id.is_empty() {
        return;
    }
    let name = tour
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(id)
        .to_string();
    let info_obj = tour.get("info");
    let location = info_obj
        .and_then(|v| v.get("location"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut info_parts = Vec::new();
    for key in ["format", "tc"] {
        if let Some(val) = info_obj
            .and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            info_parts.push(val);
        }
    }
    let info = (!info_parts.is_empty()).then(|| info_parts.join(" · "));
    let dates: Vec<i64> = tour
        .get("dates")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default();
    let rounds = value
        .get("rounds")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|r| {
                    let rid = r.get("id").and_then(Value::as_str).map(str::trim)?;
                    if rid.is_empty() {
                        return None;
                    }
                    let rname = r
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(rid)
                        .to_string();
                    Some(LichessBroadcastRound {
                        id: rid.to_string(),
                        name: rname,
                        ongoing: r.get("ongoing").and_then(Value::as_bool).unwrap_or(false),
                        finished: r.get("finished").and_then(Value::as_bool).unwrap_or(false),
                        pgn_url: format!("https://lichess.org/api/broadcast/round/{rid}.pgn"),
                        starts_at_ms: r.get("startsAt").and_then(Value::as_i64),
                        starts_after_previous: r
                            .get("startsAfterPrevious")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    out.push(LichessBroadcastTour {
        id: id.to_string(),
        name,
        location,
        info,
        dates,
        all_pgn_url: format!("https://lichess.org/api/broadcast/{id}.pgn"),
        rounds,
    });
}

/// Parse Lichess `/api/broadcast` NDJSON (or `/api/broadcast/search` JSON) payloads.
#[must_use]
pub fn parse_lichess_broadcasts_ndjson(body: &str) -> Vec<LichessBroadcastTour> {
    let mut out = Vec::new();
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return out;
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        if let Some(arr) = value.as_array() {
            for item in arr {
                push_broadcast_value(item, &mut out);
            }
            return out;
        }
        if let Some(arr) = value.get("currentPageResults").and_then(Value::as_array) {
            for item in arr {
                push_broadcast_value(item, &mut out);
            }
            return out;
        }
        let mut grouped = false;
        for group in ["active", "upcoming", "past"] {
            if let Some(arr) = value.get(group).and_then(Value::as_array) {
                grouped = true;
                for item in arr {
                    push_broadcast_value(item, &mut out);
                }
            }
        }
        if grouped {
            return out;
        }
        push_broadcast_value(&value, &mut out);
        return out;
    }

    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<Value>(line) {
            push_broadcast_value(&value, &mut out);
        }
    }
    out
}

fn encode_query_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{:02X}", other)),
        }
    }
    out
}

pub fn fetch_lichess_broadcasts(
    limit: usize,
    search_query: Option<&str>,
) -> Result<Vec<LichessBroadcastTour>> {
    let q = search_query.map(str::trim).unwrap_or("");
    let url = if q.is_empty() {
        format!(
            "https://lichess.org/api/broadcast?nb={}",
            limit.clamp(1, 100)
        )
    } else {
        format!(
            "https://lichess.org/api/broadcast/search?q={}",
            encode_query_component(q)
        )
    };
    let resp = http_agent()
        .get(&url)
        .set("Accept", "application/x-ndjson, application/json")
        .set("Accept-Language", "en-US,en;q=0.9")
        .call()
        .with_context(|| format!("fetching {url}"))?;
    let mut reader = resp.into_reader();
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut reader, &mut raw)
        .with_context(|| format!("reading response from {url}"))?;
    let text = String::from_utf8_lossy(&raw);
    Ok(parse_lichess_broadcasts_ndjson(&text))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredPgnLink {
    pub title: String,
    pub pgn_url: String,
    pub source_label: String,
    pub initial_round: Option<u16>,
}

fn url_scheme_and_origin(url: &str) -> Option<(&str, &str, &str)> {
    let (scheme, rest) = if let Some(r) = url.strip_prefix("https://") {
        ("https", r)
    } else {
        ("http", url.strip_prefix("http://")?)
    };
    let (authority, path_and_query) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return None;
    }
    Some((scheme, authority, path_and_query))
}

#[must_use]
pub fn resolve_generic_url(base_url: &str, href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty()
        || href.starts_with('#')
        || href.to_ascii_lowercase().starts_with("javascript:")
        || href.to_ascii_lowercase().starts_with("mailto:")
    {
        return None;
    }
    if href.starts_with("http://") || href.starts_with("https://") {
        return Some(href.to_string());
    }
    let (scheme, authority, base_tail) = url_scheme_and_origin(base_url.trim())?;
    if href.starts_with("//") {
        return Some(format!("{scheme}:{href}"));
    }
    if href.starts_with('/') {
        return Some(format!("{scheme}://{authority}{href}"));
    }
    let base_path = base_tail.split(['?', '#']).next().unwrap_or("");
    let base_dir = match base_path.rfind('/') {
        Some(idx) => &base_path[..=idx],
        None => "/",
    };
    let (href_path, href_suffix) = match href.find(['?', '#']) {
        Some(idx) => (&href[..idx], &href[idx..]),
        None => (href, ""),
    };
    let mut stack: Vec<&str> = base_dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in href_path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    let mut resolved = format!("{scheme}://{authority}/{}", stack.join("/"));
    if href_path.ends_with('/') && !resolved.ends_with('/') {
        resolved.push('/');
    }
    resolved.push_str(href_suffix);
    Some(resolved)
}

fn looks_like_pgn_href(resolved_url: &str, anchor_text: &str) -> bool {
    let lower_url = resolved_url.to_ascii_lowercase();
    let path_only = lower_url.split(['?', '#']).next().unwrap_or("");
    if path_only.ends_with(".pgn")
        || lower_url.contains(".pgn?")
        || lower_url.contains(".pgn&")
        || lower_url.contains("format=pgn")
        || lower_url.contains("output=pgn")
        || lower_url.contains("export=pgn")
    {
        return true;
    }
    let text_lower = anchor_text.to_ascii_lowercase();
    if (path_only.ends_with(".zip") || lower_url.contains(".zip?"))
        && (lower_url.contains("pgn")
            || lower_url.contains("games")
            || lower_url.contains("partien")
            || lower_url.contains("pgnmentor")
            || lower_url.contains("twic")
            || lower_url.contains("bundesliga")
            || lower_url.contains("liga")
            || lower_url.contains("archive")
            || lower_url.contains("download")
            || text_lower.contains("pgn")
            || text_lower.contains("games")
            || text_lower.contains("partien"))
    {
        return true;
    }
    text_lower.contains("pgn")
        && (lower_url.contains("download")
            || lower_url.contains("export")
            || lower_url.contains("/pgn"))
        && !path_only.ends_with(".html")
        && !path_only.ends_with(".htm")
        && !path_only.ends_with(".pdf")
}

/// Extract deduplicated `.pgn` and PGN-`.zip` download links from an arbitrary portal HTML page.
#[must_use]
pub fn discover_html_pgn_links(html: &str, page_url: &str) -> Vec<DiscoveredPgnLink> {
    let source_label = url_scheme_and_origin(page_url.trim())
        .map(|(_, host, _)| host.to_string())
        .unwrap_or_else(|| page_url.trim().to_string());
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (_, href, text) in extract_anchors(html) {
        let Some(pgn_url) = resolve_generic_url(page_url, &href) else {
            continue;
        };
        if !looks_like_pgn_href(&pgn_url, &text) {
            continue;
        }
        if !seen.insert(pgn_url.clone()) {
            continue;
        }
        let cleaned = text.trim();
        let title = if cleaned.is_empty()
            || cleaned.eq_ignore_ascii_case("pgn")
            || cleaned.eq_ignore_ascii_case("download")
        {
            pgn_url
                .split(['?', '#'])
                .next()
                .and_then(|p| p.rsplit('/').find(|s| !s.is_empty()))
                .unwrap_or("PGN Download")
                .to_string()
        } else {
            cleaned.to_string()
        };
        out.push(DiscoveredPgnLink {
            title,
            pgn_url,
            source_label: source_label.clone(),
            initial_round: None,
        });
    }
    out
}

fn rewrite_direct_portal_pgn_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let clean = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    let clean_lower = clean.to_ascii_lowercase();
    if clean_lower.ends_with(".pgn") || clean_lower.ends_with(".zip") {
        return Some(trimmed.to_string());
    }
    let (_, authority, tail) = url_scheme_and_origin(trimmed)?;
    if !authority.eq_ignore_ascii_case("lichess.org")
        && !authority.eq_ignore_ascii_case("www.lichess.org")
    {
        return None;
    }
    let path = tail.split(['?', '#']).next().unwrap_or("");
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segs.first().copied() == Some("study") && segs.len() >= 2 {
        return Some(format!("https://lichess.org/api/study/{}.pgn", segs[1]));
    }
    if segs.first().copied() == Some("broadcast") {
        if segs.len() >= 4 {
            return Some(format!(
                "https://lichess.org/api/broadcast/round/{}.pgn",
                segs[3]
            ));
        }
        if segs.len() == 3 {
            return Some(format!("https://lichess.org/api/broadcast/{}.pgn", segs[2]));
        }
    }
    None
}

fn is_chess_results_host(url: &str) -> bool {
    let Some((_, authority, _)) = url_scheme_and_origin(url.trim()) else {
        return false;
    };
    let host = authority
        .split(':')
        .next()
        .unwrap_or(authority)
        .to_ascii_lowercase();
    host == "chess-results.com" || host.ends_with(".chess-results.com")
}

fn normalize_chess_results_url(url: &str) -> String {
    let trimmed = url.trim();
    if !is_chess_results_host(trimmed) {
        return trimmed.to_string();
    }
    let (base, frag) = match trimmed.find('#') {
        Some(idx) => (&trimmed[..idx], &trimmed[idx..]),
        None => (trimmed, ""),
    };
    let lower = base.to_ascii_lowercase();
    if lower.contains("?lan=") || lower.contains("&lan=") {
        return trimmed.to_string();
    }
    let sep = if base.contains('?') { '&' } else { '?' };
    format!("{base}{sep}lan=1{frag}")
}

fn extract_chess_results_tnr(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    if let Some(idx) = lower.find("tnr=") {
        let digits: String = url[idx + 4..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if !digits.is_empty() {
            return Some(digits);
        }
    }
    if let Some(idx) = lower.find("/tnr") {
        let digits: String = url[idx + 4..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if !digits.is_empty() {
            return Some(digits);
        }
    }
    let trimmed = url.trim_start_matches(['/', '.', '\\']);
    if trimmed.to_ascii_lowercase().starts_with("tnr") {
        let digits: String = trimmed[3..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if !digits.is_empty() {
            return Some(digits);
        }
    }
    None
}

fn extract_hidden_input(html: &str, name: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<input") {
        let start = pos + rel;
        let Some(end_rel) = html[start..].find('>') else {
            break;
        };
        let tag_inner = &html[start + 6..start + end_rel];
        if attr_value(tag_inner, "name").is_some_and(|n| n.eq_ignore_ascii_case(name)) {
            return Some(attr_value(tag_inner, "value").unwrap_or_default());
        }
        pos = start + end_rel + 1;
    }
    None
}

fn collect_chess_results_form_inputs(html: &str) -> (Vec<(String, String)>, Option<String>) {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut pgn_button_value = None;
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<input") {
        let start = pos + rel;
        let Some(end_rel) = html[start..].find('>') else {
            break;
        };
        let tag_inner = &html[start + 6..start + end_rel];
        let input_type = attr_value(tag_inner, "type")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let name = attr_value(tag_inner, "name").unwrap_or_default();
        if name.eq_ignore_ascii_case("ctl00$P1$cb_DownLoadPGN") {
            let val = attr_value(tag_inner, "value").unwrap_or_default();
            if !val.is_empty() {
                pgn_button_value = Some(val);
            }
        } else if !name.is_empty()
            && matches!(input_type.as_str(), "hidden" | "text" | "date" | "")
            && seen.insert(name.clone())
        {
            let val = attr_value(tag_inner, "value").unwrap_or_default();
            out.push((name, val));
        }
        pos = start + end_rel + 1;
    }
    (out, pgn_button_value)
}

fn clean_cr_move_token(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    let digit_len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len > 0 && s[digit_len..].starts_with('.') {
        s = s[digit_len..].trim_start_matches('.').trim();
    }
    let s = s.trim_end_matches(['!', '?', '‼', '⁉', '⁈', '⁇']).trim();
    if s.is_empty()
        || s == "..."
        || s == ".."
        || matches!(s, "1-0" | "0-1" | "1/2-1/2" | "½-½" | "*")
    {
        return None;
    }
    if let Some(rest) = s.strip_prefix("0-0-0") {
        return Some(format!("O-O-O{rest}"));
    }
    if let Some(rest) = s.strip_prefix("0-0") {
        return Some(format!("O-O{rest}"));
    }
    Some(s.to_string())
}

fn extract_chess_results_round(url: &str) -> Option<u16> {
    let lower = url.to_ascii_lowercase();
    for pat in ["?rd=", "&rd="] {
        if let Some(idx) = lower.find(pat) {
            let digits: String = url[idx + pat.len()..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            if let Ok(r) = digits.parse::<u16>()
                && r > 0
            {
                return Some(r);
            }
        }
    }
    None
}

fn extract_chess_results_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut h_pos = 0usize;
    while let Some(rel) = lower[h_pos..].find("<h2") {
        let start = h_pos + rel;
        let Some(gt_rel) = html[start..].find('>') else {
            break;
        };
        let body_start = start + gt_rel + 1;
        let Some(close_rel) = lower[body_start..].find("</h2>") else {
            break;
        };
        let txt = decode_entities(&strip_tags(&html[body_start..body_start + close_rel]))
            .trim()
            .to_string();
        if !txt.is_empty()
            && !txt.eq_ignore_ascii_case("Game-Database of Chess Results")
            && !txt.eq_ignore_ascii_case("Board Pairings")
            && !txt.to_ascii_lowercase().starts_with("ranking")
        {
            return Some(txt);
        }
        h_pos = body_start + close_rel + 5;
    }
    if let Some(ts) = lower.find("<title")
        && let Some(gt) = html[ts..].find('>')
        && let Some(te) = lower[ts + gt + 1..].find("</title>")
    {
        let raw = decode_entities(&strip_tags(&html[ts + gt + 1..ts + gt + 1 + te]));
        let cleaned = raw
            .trim()
            .trim_start_matches("Chess-Results Server Chess-results.com - ")
            .trim_start_matches("Chess-Results.com - ")
            .trim();
        if !cleaned.is_empty()
            && !cleaned.eq_ignore_ascii_case("Partien")
            && !cleaned.eq_ignore_ascii_case("Game-Database of Chess Results")
        {
            return Some(cleaned.to_string());
        }
    }
    None
}

fn chess_results_bulk_post_url(page_url: &str, tnr: &str) -> Option<String> {
    let (scheme, auth, _) = url_scheme_and_origin(page_url.trim())?;
    Some(format!(
        "{CHESS_RESULTS_POST_PREFIX}{scheme}://{auth}/PartieSuche.aspx?lan=1&art=4&tnr={tnr}"
    ))
}

fn looks_like_cloudflare_challenge(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    lower.contains("cf-browser-verification")
        || lower.contains("challenge-platform")
        || lower.contains("/cdn-cgi/challenge-platform")
        || (lower.contains("just a moment...") && lower.contains("cloudflare"))
}

fn extract_form_action(html: &str, base_url: &str) -> String {
    let lower = html.to_ascii_lowercase();
    if let Some(start) = lower.find("<form")
        && let Some(end_rel) = html[start..].find('>')
        && let Some(action) = attr_value(&html[start + 5..start + end_rel], "action")
        && let Some(resolved) = resolve_generic_url(base_url, &action)
    {
        return resolved;
    }
    base_url.to_string()
}

fn german_san_to_english(san: &str) -> String {
    let mut chars = san.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let rest: String = chars.collect();
    let mut out = String::with_capacity(san.len());
    match first {
        'D' => out.push('Q'),
        'T' => out.push('R'),
        'L' => out.push('B'),
        'S' => out.push('N'),
        c => out.push(c),
    }
    if let Some(eq_idx) = rest.find('=') {
        out.push_str(&rest[..=eq_idx]);
        for c in rest[eq_idx + 1..].chars() {
            match c {
                'D' => out.push('Q'),
                'T' => out.push('R'),
                'L' => out.push('B'),
                'S' => out.push('N'),
                other => out.push(other),
            }
        }
    } else {
        out.push_str(&rest);
    }
    out
}

fn parse_cr_player_and_elo(raw: &str) -> (String, Option<String>) {
    let cleaned = decode_entities(&strip_tags(raw)).trim().to_string();
    if let Some(open) = cleaned.rfind('(')
        && cleaned.ends_with(')')
    {
        let inner = cleaned[open + 1..cleaned.len() - 1].trim();
        if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit()) {
            let name = cleaned[..open].trim().to_string();
            return (name, Some(inner.to_string()));
        }
    }
    (cleaned, None)
}

fn format_cr_date_to_pgn(raw: &str) -> Option<String> {
    for token in raw.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        let t = token.trim();
        let parts: Vec<&str> = t.split('.').collect();
        if parts.len() == 3
            && parts[0].len() <= 2
            && parts[1].len() <= 2
            && parts[2].len() == 4
            && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()))
        {
            return Some(format!("{}.{:0>2}.{:0>2}", parts[2], parts[1], parts[0]));
        }
    }
    None
}

fn escape_pgn_tag(val: &str) -> String {
    val.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Parse a Chess-Results single-game viewer page (`PartieSuche.aspx?art=36&id=...`)
/// where moves live in `<a class="game0" href="javascript:c(N)">SAN</a>`.
pub fn parse_chess_results_single_game_html(html: &str, url: &str) -> Result<Game> {
    let lower = html.to_ascii_lowercase();
    let mut moves_san: Vec<String> = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<a") {
        let start = pos + rel;
        let Some(tag_close_rel) = html[start..].find('>') else {
            break;
        };
        let tag_end = start + tag_close_rel;
        let tag_inner = &html[start + 2..tag_end];
        let is_game0 = attr_value(tag_inner, "class").is_some_and(|c| {
            c.split_whitespace()
                .any(|tok| tok.eq_ignore_ascii_case("game0"))
        });
        if !is_game0 {
            pos = tag_end + 1;
            continue;
        }
        let body_start = tag_end + 1;
        let tail = &lower[body_start..];
        let close_rel = tail.find("</a>");
        let next_open_rel = find_next_open_anchor(tail);
        let (body_end, next_pos) = match (close_rel, next_open_rel) {
            (Some(c), Some(o)) if o < c => (body_start + o, body_start + o),
            (Some(c), _) => (body_start + c, body_start + c + 4),
            (None, Some(o)) => (body_start + o, body_start + o),
            (None, None) => break,
        };
        let raw = decode_entities(&strip_tags(&html[body_start..body_end]));
        if let Some(token) = clean_cr_move_token(&raw) {
            moves_san.push(token);
        }
        pos = next_pos;
    }
    if moves_san.is_empty() {
        bail!("No Chess-Results game0 move elements found at {url}");
    }

    let mut white = "?".to_string();
    let mut black = "?".to_string();
    let mut white_elo: Option<String> = None;
    let mut black_elo: Option<String> = None;
    let mut event = "Chess-Results".to_string();
    let mut date_pgn: Option<String> = None;
    let mut result_str = "*".to_string();

    let mut p_pos = 0usize;
    while let Some(rel) = lower[p_pos..].find("<p") {
        let start = p_pos + rel;
        let Some(tag_close_rel) = html[start..].find('>') else {
            break;
        };
        let body_start = start + tag_close_rel + 1;
        let Some(close_rel) = lower[body_start..].find("</p>") else {
            break;
        };
        let body = &html[body_start..body_start + close_rel];
        let body_lower = body.to_ascii_lowercase();
        let stripped = decode_entities(&strip_tags(body)).trim().to_string();
        if (body_lower.contains("<b>") || white == "?")
            && let Some((w_part, rest)) = body.split_once(" - ")
            && (w_part.to_ascii_lowercase().contains("<b>") || stripped.contains(" - "))
        {
            let rest_lower = rest.to_ascii_lowercase();
            let br_split = rest_lower
                .find("<br")
                .map(|i| &rest[..i])
                .unwrap_or(rest);
            let (wn, we) = parse_cr_player_and_elo(w_part);
            let (bn, be) = parse_cr_player_and_elo(br_split);
            if !wn.is_empty() && !bn.is_empty() {
                white = wn;
                black = bn;
                white_elo = we;
                black_elo = be;
            }
            if let Some(br_idx) = body_lower.find("<br")
                && let Some(gt_rel) = body[br_idx..].find('>')
            {
                let meta_raw = decode_entities(&strip_tags(&body[br_idx + gt_rel + 1..]));
                let meta_trimmed = meta_raw.trim();
                if !meta_trimmed.is_empty() {
                    if let Some(d) = format_cr_date_to_pgn(meta_trimmed) {
                        date_pgn = Some(d);
                    }
                    let ev_part = meta_trimmed
                        .rsplit_once(',')
                        .map(|(e, _)| e.trim())
                        .unwrap_or(meta_trimmed);
                    if !ev_part.is_empty() {
                        event = ev_part.to_string();
                    }
                }
            }
        } else {
            match stripped.as_str() {
                "1-0" | "0-1" | "1/2-1/2" | "*" => {
                    result_str = stripped;
                }
                "½-½" => {
                    result_str = "1/2-1/2".to_string();
                }
                _ => {}
            }
        }
        p_pos = body_start + close_rel + 4;
    }

    let build_pgn = |tokens: &[String]| -> String {
        let mut s = format!(
            "[Event \"{}\"]\n[Site \"{}\"]\n[White \"{}\"]\n[Black \"{}\"]\n[Result \"{}\"]\n",
            escape_pgn_tag(&event),
            escape_pgn_tag(url),
            escape_pgn_tag(&white),
            escape_pgn_tag(&black),
            escape_pgn_tag(&result_str),
        );
        if let Some(d) = &date_pgn {
            s.push_str(&format!("[Date \"{d}\"]\n"));
        }
        if let Some(we) = &white_elo {
            s.push_str(&format!("[WhiteElo \"{we}\"]\n"));
        }
        if let Some(be) = &black_elo {
            s.push_str(&format!("[BlackElo \"{be}\"]\n"));
        }
        s.push('\n');
        for (idx, mv) in tokens.iter().enumerate() {
            if idx % 2 == 0 {
                s.push_str(&format!("{}. {mv} ", idx / 2 + 1));
            } else {
                s.push_str(&format!("{mv} "));
            }
        }
        s.push_str(&result_str);
        s.push('\n');
        s
    };

    let pgn_raw = build_pgn(&moves_san);
    if let Ok(mut games) = parse_pgn(pgn_raw.as_bytes())
        && let Some(game) = games.pop()
        && game.errors.is_empty()
        && game.nodes.len() > 1
        && game.nodes.len() > moves_san.len()
    {
        return Ok(game);
    }

    let translated: Vec<String> = moves_san.iter().map(|m| german_san_to_english(m)).collect();
    let pgn_en = build_pgn(&translated);
    let mut games = parse_pgn(pgn_en.as_bytes())
        .with_context(|| format!("parsing Chess-Results game HTML from {url}"))?;
    games
        .pop()
        .ok_or_else(|| anyhow!("No valid game parsed from Chess-Results page {url}"))
}

fn download_chess_results_pgn_post(page_url: &str) -> Result<Vec<u8>> {
    let url = normalize_chess_results_url(page_url);
    let agent = http_agent();
    let get_resp = agent
        .get(&url)
        .call()
        .with_context(|| format!("fetching Chess-Results form page {url}"))?;
    let mut cookies: Vec<String> = Vec::new();
    for sc in get_resp.all("set-cookie") {
        if let Some(pair) = sc.split(';').next().map(str::trim)
            && !pair.is_empty()
        {
            cookies.push(pair.to_string());
        }
    }
    let mut reader = get_resp.into_reader();
    let mut html_bytes = Vec::new();
    std::io::Read::read_to_end(&mut reader, &mut html_bytes)
        .with_context(|| format!("reading Chess-Results form HTML from {url}"))?;
    let html = decode_web_text(&html_bytes);

    let (mut form_fields, pgn_btn_val) = collect_chess_results_form_inputs(&html);
    if !form_fields
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("__VIEWSTATE"))
        && let Some(vs) = extract_hidden_input(&html, "__VIEWSTATE") {
            form_fields.push(("__VIEWSTATE".to_string(), vs));
        }
    if form_fields.is_empty() {
        bail!("No ASP.NET __VIEWSTATE found on Chess-Results page {url}");
    }
    form_fields.push((
        "ctl00$P1$cb_DownLoadPGN".to_string(),
        pgn_btn_val.unwrap_or_else(|| "Download as PGN-File".to_string()),
    ));

    let post_url = extract_form_action(&html, &url);
    let mut req = agent.post(&post_url).set("Referer", &url);
    if !cookies.is_empty() {
        req = req.set("Cookie", &cookies.join("; "));
    }
    let pairs: Vec<(&str, &str)> = form_fields
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let post_resp = req
        .send_form(&pairs)
        .with_context(|| format!("posting PGN download to {post_url}"))?;
    let mut post_reader = post_resp.into_reader();
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut post_reader, &mut out)
        .with_context(|| format!("reading PGN response from {post_url}"))?;
    if !out.starts_with(b"PK\x03\x04") {
        let preview = decode_web_text(&out);
        let trimmed = preview.trim_start();
        let lower = trimmed.to_ascii_lowercase();
        if (trimmed.starts_with('<') || lower.contains("<!doctype") || lower.contains("<html"))
            && !preview.contains("[Event ")
        {
            bail!(
                "Chess-Results did not return a PGN file for {url} (no games published or download form changed)"
            );
        }
    }
    Ok(out)
}

fn collect_chess_results_page_links(
    html: &str,
    page_url: &str,
    source_label: &str,
) -> Vec<DiscoveredPgnLink> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let html_lower = html.to_ascii_lowercase();

    // 1. Single-game viewer page (`PartieSuche.aspx?art=36&id=...`): return ONLY this
    // single normalized game (ignoring unclosed `<a ...&fsize=42>` links).
    if html_lower.contains("class=\"game0\"") || html_lower.contains("class='game0'") {
        let clean_single_url = normalize_chess_results_url(page_url);
        let title = parse_chess_results_single_game_html(html, &clean_single_url)
            .map(|g| format!("{} - {} ({})", g.white(), g.black(), g.event()))
            .unwrap_or_else(|_| "Chess-Results Game".to_string());
        out.push(DiscoveredPgnLink {
            title,
            pgn_url: clean_single_url,
            source_label: source_label.to_string(),
            initial_round: None,
        });
        return out;
    }

    // 2. Direct `PartieSuche.aspx` download page (`cb_DownLoadPGN`): emit bulk POST link.
    let tour_title = extract_chess_results_title(html);
    let initial_round = extract_chess_results_round(page_url);
    if html_lower.contains("cb_downloadpgn") {
        let post_url = format!(
            "{CHESS_RESULTS_POST_PREFIX}{}",
            normalize_chess_results_url(page_url)
        );
        let title = tour_title
            .clone()
            .or_else(|| extract_chess_results_tnr(page_url).map(|t| format!("Tournament {t}")))
            .map(|t| format!("{t} — All Games (Chess-Results PGN)"))
            .unwrap_or_else(|| "All Games (Chess-Results PGN)".to_string());
        out.push(DiscoveredPgnLink {
            title,
            pgn_url: post_url,
            source_label: source_label.to_string(),
            initial_round,
        });
        return out;
    }

    // 3. Tournament / pairings page with `tnr=` (e.g. `tnr1410724.aspx?art=0` or `art=3&rd=5`):
    // collapse into one bulk tournament PGN via `PartieSuche.aspx?lan=1&art=4&tnr=...`
    // so Brett builds the full Players/Clubs/Rounds index cleanly without `PGN` spam rows.
    let anchor_tnr = extract_anchors(html).into_iter().find_map(|(_, href, _)| {
        let resolved = resolve_generic_url(page_url, &href)?;
        if resolved.to_ascii_lowercase().contains("partiesuche.aspx") {
            extract_chess_results_tnr(&resolved)
        } else {
            None
        }
    });
    if let Some(tnr) = extract_chess_results_tnr(page_url).or(anchor_tnr)
        && let Some(post_url) = chess_results_bulk_post_url(page_url, &tnr)
    {
        let label_base = tour_title.unwrap_or_else(|| format!("Tournament {tnr}"));
        out.push(DiscoveredPgnLink {
            title: format!("{label_base} — All Games (Chess-Results PGN)"),
            pgn_url: post_url,
            source_label: source_label.to_string(),
            initial_round,
        });
        return out;
    }

    for link in discover_html_pgn_links(html, page_url) {
        if seen.insert(link.pgn_url.clone()) {
            out.push(link);
        }
    }

    for (_, href, text) in extract_anchors(html) {
        let Some(resolved) = resolve_generic_url(page_url, &href) else {
            continue;
        };
        let r_lower = resolved.to_ascii_lowercase();
        if r_lower.contains("partiesuche.aspx")
            && r_lower.contains("art=36")
            && r_lower.contains("id=")
            && !r_lower.contains("fsize=")
        {
            let norm = normalize_chess_results_url(&resolved);
            if seen.insert(norm.clone()) {
                let title = if text.trim().is_empty() {
                    "Chess-Results Game".to_string()
                } else {
                    text.trim().to_string()
                };
                out.push(DiscoveredPgnLink {
                    title,
                    pgn_url: norm,
                    source_label: source_label.to_string(),
                    initial_round: None,
                });
            }
        }
    }

    out
}

/// Parse 4NCL (`4ncl.co.uk/pgn-replay.htm`) into per-season All-Divisions + individual Division links.
#[must_use]
pub fn parse_4ncl_pgn_archive(html: &str, page_url: &str) -> Vec<DiscoveredPgnLink> {
    let mut seasons_all: BTreeMap<String, String> = BTreeMap::new();
    let mut seasons_divs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for (_, href, _) in extract_anchors(html) {
        let Some(resolved) = resolve_generic_url(page_url, &href) else {
            continue;
        };
        let lower = resolved.to_ascii_lowercase();
        if let Some(pos) = lower.find("/pgn/") {
            let rest = &lower[pos + 5..];
            let segs: Vec<&str> = rest.split('/').collect();
            if segs.len() >= 3
                && segs[0].len() == 4
                && segs[0].bytes().all(|b| b.is_ascii_digit())
                && segs[1] == "otb"
                && segs[2].ends_with("all.pgn")
            {
                seasons_all.entry(segs[0].to_string()).or_insert(resolved);
            }
        } else if let Some(pos) = lower.find("/replay/") {
            let rest = &lower[pos + 8..];
            let segs: Vec<&str> = rest.split('/').collect();
            if segs.len() >= 3
                && segs[0].len() == 4
                && segs[0].bytes().all(|b| b.is_ascii_digit())
                && segs[1] == "otb"
                && segs[2].starts_with("div")
                && segs[2].ends_with(".htm")
            {
                let div_key = segs[2].trim_end_matches(".htm").to_string();
                seasons_divs
                    .entry(segs[0].to_string())
                    .or_default()
                    .insert(div_key);
            }
        }
    }

    let div_meta = |key: &str| -> (u8, &'static str, &'static str) {
        match key {
            "div1" => (1, "4NCL Division 1", "4NCL Division One"),
            "div2" => (2, "4NCL Division 2", "4NCL Division Two"),
            "div3b" => (
                3,
                "4NCL Division 3 (Bishops)",
                "4NCL Division Three Bishops",
            ),
            "div3k" => (
                4,
                "4NCL Division 3 (Knights)",
                "4NCL Division Three Knights",
            ),
            "div3" => (5, "4NCL Division 3", "4NCL Division Three"),
            "div4" => (6, "4NCL Division 4", "4NCL Division Four"),
            _ => (9, "4NCL Division", "4NCL Division"),
        }
    };

    let mut out = Vec::new();
    for (yyzz, all_url) in seasons_all.into_iter().rev() {
        let Ok(y1) = yyzz[..2].parse::<u32>() else {
            continue;
        };
        let Ok(y2) = yyzz[2..4].parse::<u32>() else {
            continue;
        };
        let season_label = format!("{}/{:02}", 2000 + y1, y2);
        out.push(DiscoveredPgnLink {
            title: format!("4NCL OTB — All Divisions ({season_label})"),
            pgn_url: all_url.clone(),
            source_label: season_label.clone(),
            initial_round: None,
        });
        let mut divs: Vec<(u8, String, String)> = seasons_divs
            .get(&yyzz)
            .into_iter()
            .flat_map(|set| set.iter())
            .filter_map(|dk| {
                let (ord, lbl, ev) = div_meta(dk);
                (ord < 9).then(|| (ord, lbl.to_string(), ev.to_string()))
            })
            .collect();
        if divs.is_empty() {
            divs = vec![
                (
                    1,
                    "4NCL Division 1".to_string(),
                    "4NCL Division One".to_string(),
                ),
                (
                    2,
                    "4NCL Division 2".to_string(),
                    "4NCL Division Two".to_string(),
                ),
                (
                    3,
                    "4NCL Division 3 (Bishops)".to_string(),
                    "4NCL Division Three Bishops".to_string(),
                ),
                (
                    4,
                    "4NCL Division 3 (Knights)".to_string(),
                    "4NCL Division Three Knights".to_string(),
                ),
                (
                    6,
                    "4NCL Division 4".to_string(),
                    "4NCL Division Four".to_string(),
                ),
            ];
        }
        divs.sort_by_key(|d| d.0);
        for (_, label, event_tag) in divs {
            out.push(DiscoveredPgnLink {
                title: format!("{label} ({season_label})"),
                pgn_url: format!("{FOUR_NCL_DIV_PREFIX}{all_url}#{event_tag}"),
                source_label: season_label.clone(),
                initial_round: None,
            });
        }
    }
    out
}

/// Extract distinct seasons present in parsed 4NCL links (newest first).
#[must_use]
pub fn available_4ncl_seasons(links: &[DiscoveredPgnLink]) -> Vec<LeagueSeason> {
    let mut years = BTreeSet::new();
    for l in links {
        if let Some(y1) = detect_split_season_in_text(&l.source_label) {
            years.insert(y1);
        }
    }
    let cur = current_split_season_start_year();
    let mut out: Vec<LeagueSeason> = years
        .into_iter()
        .rev()
        .map(|y| {
            if y == cur {
                LeagueSeason::Current
            } else {
                LeagueSeason::Split(y)
            }
        })
        .collect();
    if !out.is_empty() {
        out.push(LeagueSeason::All);
    }
    out
}

/// Fetch a portal URL, Chess-Results page, `.zip` archive, or pasted `.pgn` URL and return all downloadable PGN links found.
pub fn fetch_portal_pgn_links(portal_url: &str) -> Result<Vec<DiscoveredPgnLink>> {
    let trimmed = portal_url.trim();
    if trimmed.is_empty() {
        bail!("Enter a portal or PGN URL first.");
    }
    let normalized = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let normalized = normalize_chess_results_url(&normalized);
    let source_label = url_scheme_and_origin(&normalized)
        .map(|(_, host, _)| host.to_string())
        .unwrap_or_else(|| normalized.clone());

    if let Some(direct) = rewrite_direct_portal_pgn_url(&normalized) {
        let title = direct
            .split(['?', '#'])
            .next()
            .and_then(|p| p.rsplit('/').find(|s| !s.is_empty()))
            .unwrap_or("Direct PGN")
            .to_string();
        return Ok(vec![DiscoveredPgnLink {
            title,
            pgn_url: direct,
            source_label,
            initial_round: None,
        }]);
    }

    let bytes = fetch_bytes(&normalized)?;
    if bytes.starts_with(b"PK\x03\x04") {
        let title = normalized
            .split(['?', '#'])
            .next()
            .and_then(|p| p.rsplit('/').find(|s| !s.is_empty()))
            .unwrap_or("PGN Zip Archive")
            .to_string();
        return Ok(vec![DiscoveredPgnLink {
            title,
            pgn_url: normalized,
            source_label,
            initial_round: None,
        }]);
    }
    let text = decode_web_text(&bytes);
    if looks_like_cloudflare_challenge(&text) {
        bail!(
            "Site blocked automated requests behind a Cloudflare challenge ({normalized}). Use “Open in browser ↗” or paste a direct PGN / Chess-Results link."
        );
    }
    let preview = text.trim_start();
    if preview.starts_with("[Event ")
        || preview.starts_with("[Site ")
        || preview.starts_with("[White ")
        || (preview.starts_with("1.") && !preview.contains("<html"))
    {
        let title = normalized
            .split(['?', '#'])
            .next()
            .and_then(|p| p.rsplit('/').find(|s| !s.is_empty()))
            .unwrap_or("Direct PGN")
            .to_string();
        return Ok(vec![DiscoveredPgnLink {
            title,
            pgn_url: normalized,
            source_label,
            initial_round: None,
        }]);
    }

    if is_chess_results_host(&normalized) {
        let mut cr_links = collect_chess_results_page_links(&text, &normalized, &source_label);
        if cr_links.is_empty() {
            let mut next_url = None;
            for (_, href, _) in extract_anchors(&text) {
                if let Some(resolved) = resolve_generic_url(&normalized, &href)
                    && resolved.to_ascii_lowercase().contains("partiesuche.aspx")
                {
                    next_url = Some(normalize_chess_results_url(&resolved));
                    break;
                }
            }
            if next_url.is_none()
                && let Some(tnr) = extract_chess_results_tnr(&normalized)
                && let Some((scheme, auth, _)) = url_scheme_and_origin(&normalized)
            {
                next_url = Some(format!(
                    "{scheme}://{auth}/PartieSuche.aspx?art=4&tnr={tnr}&lan=1"
                ));
            }
            if let Some(sub_url) = next_url
                && sub_url != normalized
                && let Ok(sub_html) = fetch_html(&sub_url)
            {
                cr_links = collect_chess_results_page_links(&sub_html, &sub_url, &source_label);
            }
        }
        return Ok(cr_links);
    }

    if let Some((_, host, _)) = url_scheme_and_origin(&normalized)
        && (host.eq_ignore_ascii_case("4ncl.co.uk") || host.eq_ignore_ascii_case("www.4ncl.co.uk"))
    {
        let four_ncl = parse_4ncl_pgn_archive(&text, &normalized);
        if !four_ncl.is_empty() {
            return Ok(four_ncl);
        }
    }

    let mut links = discover_html_pgn_links(&text, &normalized);
    let mut seen_pgns: BTreeSet<String> = links.iter().map(|l| l.pgn_url.clone()).collect();
    let mut seen_tnr = BTreeSet::new();
    let collect_external_links =
        |page_html: &str,
         page_url: &str,
         links: &mut Vec<DiscoveredPgnLink>,
         seen_pgns: &mut BTreeSet<String>,
         seen_tnr: &mut BTreeSet<String>| {
            for (_, href, anchor_text) in extract_anchors(page_html) {
                let Some(resolved) = resolve_generic_url(page_url, &href) else {
                    continue;
                };
                if is_chess_results_host(&resolved)
                    && let Some(tnr) = extract_chess_results_tnr(&resolved)
                    && seen_tnr.insert(tnr.clone())
                    && let Some(bulk_url) = chess_results_bulk_post_url(&resolved, &tnr)
                    && seen_pgns.insert(bulk_url.clone())
                {
                    let clean_text = anchor_text.trim();
                    let title = if clean_text.is_empty() {
                        format!("Chess-Results Tournament {tnr}")
                    } else {
                        format!("{clean_text} [Chess-Results]")
                    };
                    links.push(DiscoveredPgnLink {
                        title,
                        pgn_url: bulk_url,
                        source_label: url_scheme_and_origin(&resolved)
                            .map(|(_, h, _)| h.to_string())
                            .unwrap_or_else(|| "chess-results.com".to_string()),
                        initial_round: extract_chess_results_round(&resolved),
                    });
                } else if let Some(lichess_pgn) = rewrite_direct_portal_pgn_url(&resolved)
                    && seen_pgns.insert(lichess_pgn.clone())
                {
                    let clean_text = anchor_text.trim();
                    let title = if clean_text.is_empty() {
                        lichess_pgn
                            .rsplit('/')
                            .next()
                            .unwrap_or("Lichess Broadcast PGN")
                            .to_string()
                    } else {
                        clean_text.to_string()
                    };
                    links.push(DiscoveredPgnLink {
                        title,
                        pgn_url: lichess_pgn,
                        source_label: url_scheme_and_origin(&resolved)
                            .map(|(_, h, _)| h.to_string())
                            .unwrap_or_else(|| "lichess.org".to_string()),
                        initial_round: None,
                    });
                }
            }
        };

    collect_external_links(
        &text,
        &normalized,
        &mut links,
        &mut seen_pgns,
        &mut seen_tnr,
    );
    if links.is_empty() {
        let base_host = url_scheme_and_origin(&normalized).map(|(_, h, _)| h.to_ascii_lowercase());
        let mut seen_urls = BTreeSet::new();
        let mut sub_pages = Vec::new();
        for (_, href, anchor_text) in extract_anchors(&text) {
            let Some(sub_url) = resolve_generic_url(&normalized, &href) else {
                continue;
            };
            if sub_url == normalized || !seen_urls.insert(sub_url.clone()) {
                continue;
            }
            let same_host = url_scheme_and_origin(&sub_url).map(|(_, h, _)| h.to_ascii_lowercase())
                == base_host;
            if !same_host {
                continue;
            }
            let hay = format!("{} {}", sub_url, anchor_text).to_ascii_lowercase();
            let path_only = hay.split(['?', '#']).next().unwrap_or("");
            if path_only.ends_with(".pdf")
                || path_only.ends_with(".png")
                || path_only.ends_with(".jpg")
            {
                continue;
            }
            if hay.contains("pgn")
                || hay.contains("partien")
                || hay.contains("download")
                || hay.contains("bundesliga")
                || hay.contains("games")
                || hay.contains("archiv")
                || hay.contains("partie")
                || hay.contains("smm")
                || hay.contains("sgm")
                || hay.contains("nationalliga")
                || hay.contains("meisterschaft")
                || hay.contains("turnier")
            {
                sub_pages.push(sub_url);
                if sub_pages.len() >= 8 {
                    break;
                }
            }
        }
        for sub_url in sub_pages {
            if let Ok(sub_html) = fetch_html(&sub_url) {
                for l in discover_html_pgn_links(&sub_html, &sub_url) {
                    if seen_pgns.insert(l.pgn_url.clone()) {
                        links.push(l);
                    }
                }
                collect_external_links(
                    &sub_html,
                    &sub_url,
                    &mut links,
                    &mut seen_pgns,
                    &mut seen_tnr,
                );
            }
        }
    }

    if links.is_empty()
        && let Some((_, host, _)) = url_scheme_and_origin(&normalized)
        && (host.eq_ignore_ascii_case("swisschess.ch")
            || host.to_ascii_lowercase().ends_with(".swisschess.ch"))
    {
        if let Ok(tours) = fetch_lichess_broadcasts(12, Some("SMM")) {
            for tour in tours {
                let lower_name = tour.name.to_ascii_lowercase();
                if !(lower_name.contains("smm")
                    || lower_name.contains("swiss")
                    || lower_name.contains("nationalliga"))
                {
                    continue;
                }
                if seen_pgns.insert(tour.all_pgn_url.clone()) {
                    links.push(DiscoveredPgnLink {
                        title: format!("{} [Lichess Broadcast]", tour.name),
                        pgn_url: tour.all_pgn_url,
                        source_label: "lichess.org (SMM)".to_string(),
                        initial_round: None,
                    });
                }
            }
        }
        if let Ok(cr_sui) =
            fetch_chess_results_tournaments("SUI", ChessResultsTournamentType::All, true, "", "0")
        {
            for item in cr_sui.into_iter().take(25) {
                if seen_pgns.insert(item.bulk_pgn_url.clone()) {
                    links.push(DiscoveredPgnLink {
                        title: format!("{} [Chess-Results SUI]", item.title),
                        pgn_url: item.bulk_pgn_url,
                        source_label: "chess-results.com (SUI)".to_string(),
                        initial_round: None,
                    });
                }
            }
        }
    }
    Ok(links)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LigaManagerLeague {
    pub district: String,
    pub name: String,
    /// Path prefix without trailing `/spielplan`, e.g. `"/bsb/2026-2027/oberliga-2571"`.
    pub path_prefix: String,
    pub teams_searchable: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LigaManagerDirectory {
    pub current_season: String,
    pub seasons: Vec<String>,
    pub leagues: Vec<LigaManagerLeague>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LigaManagerRoundLink {
    pub label: String,
    pub games_hint: Option<String>,
    pub pgn_url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LigaManagerDownloads {
    pub title: String,
    pub season: String,
    pub all_pgn_url: Option<String>,
    pub rounds: Vec<LigaManagerRoundLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DsbLeagueEntry {
    pub code: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DsbSeasonEntry {
    pub label: String,
    /// Prefix relative to DSB root, e.g. `""` for current season or `"saison2025-26/"`.
    pub prefix: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DsbDirectory {
    pub seasons: Vec<DsbSeasonEntry>,
    pub leagues: Vec<DsbLeagueEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DsbLeaguePgn {
    pub league_name: String,
    pub pgn_url: String,
    pub last_modified: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedLeagueUrl {
    DirectPgn {
        portal: Option<LeaguePortal>,
        label: String,
        pgn_url: String,
    },
    LigaManagerLeague {
        path_prefix: String,
    },
    DsbLeague {
        season_prefix: String,
        league_code: String,
    },
}

fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(30))
        .build()
}

fn fetch_html(url: &str) -> Result<String> {
    let bytes = fetch_bytes(url)?;
    Ok(decode_web_text(&bytes))
}

fn fetch_bytes(url: &str) -> Result<Vec<u8>> {
    match http_agent()
        .get(url)
        .set("Accept-Language", "en-US,en;q=0.9")
        .call()
    {
        Ok(resp) => {
            let mut reader = resp.into_reader();
            let mut out = Vec::new();
            std::io::Read::read_to_end(&mut reader, &mut out)
                .with_context(|| format!("reading response from {url}"))?;
            Ok(out)
        }
        Err(ureq::Error::Status(code, resp)) => {
            let cf_header = resp.header("cf-mitigated").is_some();
            let mut body_bytes = Vec::new();
            let _ = std::io::Read::read_to_end(&mut resp.into_reader(), &mut body_bytes);
            let body_text = decode_web_text(&body_bytes);
            if cf_header
                || ((code == 403 || code == 503) && looks_like_cloudflare_challenge(&body_text))
            {
                bail!(
                    "Site blocked automated downloads behind a Cloudflare challenge (HTTP {code}) at {url}. Use “Open in browser ↗” or paste a Chess-Results / direct .pgn link."
                );
            }
            bail!("fetching {url}: HTTP status {code}");
        }
        Err(err) => Err(anyhow::Error::new(err).context(format!("fetching {url}"))),
    }
}

const CP1252_HIGH: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// Decode raw web/PGN bytes stripping any UTF-8 BOM and converting Windows-1252 / Latin-1 to UTF-8 if needed.
#[must_use]
pub fn decode_pgn_bytes_utf8(raw: &[u8]) -> Vec<u8> {
    let trimmed = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
    if std::str::from_utf8(trimmed).is_ok() {
        return trimmed.to_vec();
    }
    let mut out = String::with_capacity(trimmed.len() + trimmed.len() / 8);
    for &b in trimmed {
        match b {
            0x80..=0x9f => out.push(CP1252_HIGH[(b - 0x80) as usize]),
            _ => out.push(b as char),
        }
    }
    out.into_bytes()
}

#[must_use]
fn decode_web_text(raw: &[u8]) -> String {
    let utf8 = decode_pgn_bytes_utf8(raw);
    String::from_utf8_lossy(&utf8).into_owned()
}

fn named_html_entity(name: &str) -> Option<&'static str> {
    match name {
        "amp" => Some("&"),
        "lt" => Some("<"),
        "gt" => Some(">"),
        "quot" => Some("\""),
        "apos" => Some("'"),
        "nbsp" => Some(" "),
        "ndash" => Some("-"),
        "mdash" => Some("-"),
        "lsquo" => Some("'"),
        "rsquo" => Some("'"),
        "sbquo" => Some("'"),
        "ldquo" => Some("\""),
        "rdquo" => Some("\""),
        "bdquo" => Some("\""),
        "laquo" => Some("«"),
        "raquo" => Some("»"),
        "hellip" => Some("…"),
        "deg" => Some("°"),
        "middot" => Some("·"),
        "bull" => Some("•"),
        "copy" => Some("©"),
        "reg" => Some("®"),
        "euro" => Some("€"),
        "frac12" => Some("½"),
        "frac14" => Some("¼"),
        "frac34" => Some("¾"),
        "auml" => Some("ä"),
        "ouml" => Some("ö"),
        "uuml" => Some("ü"),
        "Auml" => Some("Ä"),
        "Ouml" => Some("Ö"),
        "Uuml" => Some("Ü"),
        "szlig" => Some("ß"),
        "aacute" => Some("á"),
        "eacute" => Some("é"),
        "iacute" => Some("í"),
        "oacute" => Some("ó"),
        "uacute" => Some("ú"),
        "yacute" => Some("ý"),
        "Aacute" => Some("Á"),
        "Eacute" => Some("É"),
        "Iacute" => Some("Í"),
        "Oacute" => Some("Ó"),
        "Uacute" => Some("Ú"),
        "Yacute" => Some("Ý"),
        "agrave" => Some("à"),
        "egrave" => Some("è"),
        "igrave" => Some("ì"),
        "ograve" => Some("ò"),
        "ugrave" => Some("ù"),
        "Agrave" => Some("À"),
        "Egrave" => Some("È"),
        "Igrave" => Some("Ì"),
        "Ograve" => Some("Ò"),
        "Ugrave" => Some("Ù"),
        "acirc" => Some("â"),
        "ecirc" => Some("ê"),
        "icirc" => Some("î"),
        "ocirc" => Some("ô"),
        "ucirc" => Some("û"),
        "Acirc" => Some("Â"),
        "Ecirc" => Some("Ê"),
        "Icirc" => Some("Î"),
        "Ocirc" => Some("Ô"),
        "Ucirc" => Some("Û"),
        "ccedil" => Some("ç"),
        "Ccedil" => Some("Ç"),
        "ntilde" => Some("ñ"),
        "Ntilde" => Some("Ñ"),
        "aring" => Some("å"),
        "Aring" => Some("Å"),
        "oslash" => Some("ø"),
        "Oslash" => Some("Ø"),
        "aelig" => Some("æ"),
        "AElig" => Some("Æ"),
        "scaron" => Some("š"),
        "Scaron" => Some("Š"),
        "zcaron" => Some("ž"),
        "Zcaron" => Some("Ž"),
        _ => None,
    }
}

fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find('&') {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + 1..];
        if let Some(semi) = after.find(';')
            && semi > 0
            && semi <= 10
        {
            let body = &after[..semi];
            if let Some(num) = body.strip_prefix('#') {
                let code = if let Some(hex) = num.strip_prefix(['x', 'X']) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    num.parse::<u32>().ok()
                };
                if let Some(ch) = code.and_then(char::from_u32) {
                    out.push(ch);
                    rest = &after[semi + 1..];
                    continue;
                }
            } else if let Some(rep) = named_html_entity(body) {
                out.push_str(rep);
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

fn strip_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => {
                in_tag = true;
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode_entities(&out)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn attr_value(tag_inner: &str, attr: &str) -> Option<String> {
    let lower = tag_inner.to_ascii_lowercase();
    let needle = format!("{attr}=");
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find(&needle) {
        let idx = pos + rel;
        let boundary_ok = idx == 0 || lower.as_bytes()[idx - 1].is_ascii_whitespace();
        if !boundary_ok {
            pos = idx + needle.len();
            continue;
        }
        let rest = tag_inner[idx + needle.len()..].trim_start();
        if let Some(after_q) = rest.strip_prefix('"') {
            let end = after_q.find('"')?;
            return Some(decode_entities(&after_q[..end]));
        }
        if let Some(after_q) = rest.strip_prefix('\'') {
            let end = after_q.find('\'')?;
            return Some(decode_entities(&after_q[..end]));
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        return Some(decode_entities(&rest[..end]));
    }
    None
}

fn find_next_open_anchor(lower: &str) -> Option<usize> {
    let mut search = 0usize;
    while let Some(rel) = lower[search..].find("<a") {
        let at = search + rel;
        let next = lower[at + 2..].chars().next();
        if next.is_some_and(|c| c.is_whitespace() || c == '>') {
            return Some(at);
        }
        search = at + 2;
    }
    None
}

fn extract_anchors(html: &str) -> Vec<(usize, String, String)> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<a") {
        let start = pos + rel;
        let next_ch = html[start + 2..].chars().next();
        if !next_ch.is_some_and(|c| c.is_whitespace() || c == '>') {
            pos = start + 2;
            continue;
        }
        let Some(tag_close_rel) = html[start..].find('>') else {
            break;
        };
        let tag_end = start + tag_close_rel;
        let tag_inner = &html[start + 2..tag_end];
        let body_start = tag_end + 1;
        let tail = &lower[body_start..];
        let close_rel = tail.find("</a>");
        let next_open_rel = find_next_open_anchor(tail);
        let (body_end, next_pos) = match (close_rel, next_open_rel) {
            (Some(c), Some(o)) if o < c => (body_start + o, body_start + o),
            (Some(c), _) => (body_start + c, body_start + c + 4),
            (None, Some(o)) => (body_start + o, body_start + o),
            (None, None) => break,
        };
        if let Some(href) = attr_value(tag_inner, "href") {
            let text = strip_tags(&html[body_start..body_end]);
            out.push((start, href, text));
        }
        pos = next_pos;
    }
    out
}

fn is_season_slug(seg: &str) -> bool {
    let bytes = seg.as_bytes();
    bytes.len() == 9
        && bytes[4] == b'-'
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5..].iter().all(u8::is_ascii_digit)
}

#[must_use]
pub fn resolve_ligamanager_url(href: &str) -> String {
    let trimmed = href.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else if trimmed.starts_with('/') {
        format!("{LIGAMANAGER_BASE_URL}{trimmed}")
    } else {
        format!("{LIGAMANAGER_BASE_URL}/{trimmed}")
    }
}

/// Parse LigaManager Bayern `/YYYY-YYYY/gesamt` directory HTML into seasons & leagues.
#[must_use]
pub fn parse_ligamanager_directory(html: &str) -> LigaManagerDirectory {
    let lower = html.to_ascii_lowercase();
    let mut seasons_set = BTreeSet::new();
    let mut current_season = String::new();

    if let Some(canon_at) = lower.find("rel=\"canonical\"")
        && let Some(line_start) = lower[..canon_at].rfind('<')
        && let Some(line_end_rel) = html[line_start..].find('>')
        && let Some(href) = attr_value(&html[line_start..line_start + line_end_rel], "href")
    {
        for part in href.split('/') {
            if is_season_slug(part) {
                current_season = part.to_string();
                seasons_set.insert(part.to_string());
                break;
            }
        }
    }

    for (_, href, _) in extract_anchors(html) {
        if let Some(rest) = href.strip_prefix('/')
            && let Some((seg, tail)) = rest.split_once('/')
            && is_season_slug(seg)
            && tail.starts_with("gesamt")
        {
            seasons_set.insert(seg.to_string());
        }
    }

    // Collect `<h2 ...>` card headers for district/association names.
    let mut card_titles: Vec<(usize, String)> = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<h2") {
        let start = pos + rel;
        let Some(gt) = html[start..].find('>') else {
            break;
        };
        let body_start = start + gt + 1;
        let Some(end_rel) = lower[body_start..].find("</h2>") else {
            break;
        };
        let title = strip_tags(&html[body_start..body_start + end_rel]);
        if !title.is_empty() {
            card_titles.push((start, title));
        }
        pos = body_start + end_rel + 5;
    }

    let mut leagues = Vec::new();
    let mut seen_prefixes = BTreeSet::new();
    let mut row_pos = 0usize;
    while let Some(rel) = lower[row_pos..].find("gesamt-league-row") {
        let marker = row_pos + rel;
        let tr_start = lower[..marker].rfind("<tr").unwrap_or(marker);
        let Some(tr_tag_end_rel) = html[tr_start..].find('>') else {
            break;
        };
        let tr_tag = &html[tr_start + 3..tr_start + tr_tag_end_rel];
        let tr_close_rel = lower[tr_start..].find("</tr>").unwrap_or(1024);
        let tr_end = html.ceil_char_boundary((tr_start + tr_close_rel + 5).min(html.len()));
        let row_html = &html[tr_start..tr_end];

        let data_team = attr_value(tr_tag, "data-team").unwrap_or_default();
        let data_league = attr_value(tr_tag, "data-league").unwrap_or_default();
        let district = card_titles
            .iter()
            .rfind(|(hpos, _)| *hpos <= tr_start)
            .map(|(_, title)| title.clone())
            .unwrap_or_default();

        for (_, href, text) in extract_anchors(row_html) {
            if let Some(prefix) = href.strip_suffix("/spielplan")
                && seen_prefixes.insert(prefix.to_string())
            {
                if current_season.is_empty() {
                    for part in prefix.split('/') {
                        if is_season_slug(part) {
                            current_season = part.to_string();
                            break;
                        }
                    }
                }
                let name = if text.is_empty() {
                    data_league.clone()
                } else {
                    text
                };
                leagues.push(LigaManagerLeague {
                    district: district.clone(),
                    name,
                    path_prefix: prefix.to_string(),
                    teams_searchable: data_team.clone(),
                });
                break;
            }
        }
        row_pos = tr_end.max(marker + 17);
    }

    let seasons: Vec<String> = seasons_set.into_iter().rev().collect();
    if current_season.is_empty()
        && let Some(first) = seasons.first()
    {
        current_season = first.clone();
    }
    LigaManagerDirectory {
        current_season,
        seasons,
        leagues,
    }
}

/// Filter LigaManager leagues by space-separated search terms matching district,
/// league name, URL path, or club/team names.
#[must_use]
pub fn filter_ligamanager_leagues<'a>(
    leagues: &'a [LigaManagerLeague],
    query: &str,
) -> Vec<&'a LigaManagerLeague> {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|s| s.to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    leagues
        .iter()
        .filter(|item| {
            if terms.is_empty() {
                return true;
            }
            let hay = format!(
                "{} {} {} {}",
                item.district, item.name, item.path_prefix, item.teams_searchable
            )
            .to_lowercase();
            terms.iter().all(|term| hay.contains(term))
        })
        .collect()
}

/// Parse `/{verband}/{season}/{slug}/partien/download` HTML into `alle.pgn` and `runde-N.pgn` links.
#[must_use]
pub fn parse_ligamanager_downloads(html: &str) -> LigaManagerDownloads {
    let lower = html.to_ascii_lowercase();
    let mut title = String::new();
    if let Some(h1_at) = lower.find("<h1")
        && let Some(gt) = html[h1_at..].find('>')
        && let Some(end_rel) = lower[h1_at + gt + 1..].find("</h1>")
    {
        title = strip_tags(&html[h1_at + gt + 1..h1_at + gt + 1 + end_rel]);
        if let Some(stripped) = title.strip_suffix("- Download") {
            title = stripped.trim().to_string();
        }
    }
    let mut season = String::new();
    for part in html.split('/') {
        if is_season_slug(part) {
            season = part.to_string();
            break;
        }
    }

    let mut all_pgn_url = None;
    let mut rounds = Vec::new();
    let mut seen_rounds = BTreeSet::new();

    for (pos, href, _) in extract_anchors(html) {
        let clean = href.split('?').next().unwrap_or(&href);
        if !clean.to_ascii_lowercase().ends_with(".pgn") {
            continue;
        }
        let url = resolve_ligamanager_url(&href);
        if clean.to_ascii_lowercase().ends_with("/alle.pgn") {
            all_pgn_url = Some(url);
            continue;
        }
        if !seen_rounds.insert(url.clone()) {
            continue;
        }
        // Extract label and game count hint from surrounding `<li>...</li>`.
        let li_start = lower[..pos]
            .rfind("<li")
            .unwrap_or_else(|| lower.floor_char_boundary(pos.saturating_sub(300)));
        let li_text = strip_tags(&html[li_start..pos]);
        let mut label = clean
            .rsplit('/')
            .next()
            .unwrap_or("Runde")
            .trim_end_matches(".pgn")
            .replace('-', " ");
        let mut games_hint = None;
        if let Some(at) = li_text.find("Runde ") {
            let tail = &li_text[at..];
            let tokens: Vec<&str> = tail.split_whitespace().collect();
            if tokens.len() >= 2 {
                label = format!("{} {}", tokens[0], tokens[1]);
            }
            if let Some(p_idx) = tokens.iter().position(|t| t.starts_with("Part"))
                && p_idx > 0
            {
                games_hint = Some(format!("{} Partien", tokens[p_idx - 1]));
            }
        }
        rounds.push(LigaManagerRoundLink {
            label,
            games_hint,
            pgn_url: url,
        });
    }

    LigaManagerDownloads {
        title,
        season,
        all_pgn_url,
        rounds,
    }
}

fn extract_selected_select_option(html: &str, select_id: &str) -> Option<(String, String)> {
    let lower = html.to_ascii_lowercase();
    let marker = format!("id=\"{select_id}\"");
    let start = lower.find(&marker)?;
    let end = lower[start..].find("</select>").map(|e| start + e)?;
    let block = &html[start..end];
    let block_lower = block.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = block_lower[pos..].find("<option") {
        let opt_start = pos + rel;
        let Some(gt_rel) = block[opt_start..].find('>') else {
            break;
        };
        let tag_inner = &block[opt_start + 7..opt_start + gt_rel];
        let body_start = opt_start + gt_rel + 1;
        let close_rel = block_lower[body_start..]
            .find("</option>")
            .or_else(|| block_lower[body_start..].find("<option"))
            .unwrap_or(block.len() - body_start);
        if tag_inner.to_ascii_lowercase().contains("selected") {
            let val = attr_value(tag_inner, "value").unwrap_or_default();
            let label = strip_tags(&block[body_start..body_start + close_rel]);
            if !val.is_empty() && !label.is_empty() {
                return Some((val, label));
            }
        }
        pos = body_start + close_rel;
    }
    None
}

fn extract_select_options(html: &str, select_id: &str) -> Vec<(String, String)> {
    let lower = html.to_ascii_lowercase();
    let marker = format!("id=\"{select_id}\"");
    let Some(id_at) = lower
        .find(&marker)
        .or_else(|| lower.find(&format!("name=\"{select_id}\"")))
    else {
        return Vec::new();
    };
    let select_start = lower[..id_at].rfind("<select").unwrap_or(id_at);
    let Some(end_rel) = lower[select_start..].find("</select>") else {
        return Vec::new();
    };
    let block = &html[select_start..select_start + end_rel];
    let block_lower = block.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = block_lower[pos..].find("<option") {
        let start = pos + rel;
        let Some(gt) = block[start..].find('>') else {
            break;
        };
        let attrs = &block[start + 7..start + gt];
        let body_start = start + gt + 1;
        let close_rel = block_lower[body_start..].find("</option>").unwrap_or(0);
        let label = strip_tags(&block[body_start..body_start + close_rel]);
        if let Some(val) = attr_value(attrs, "value")
            && !val.trim().is_empty()
        {
            out.push((val.trim().to_string(), label));
        }
        pos = body_start + close_rel;
    }
    out
}

/// Resolve a relative DSB `href` (such as `./pgn/bl2627.pgn?v=123` or `../pgn/bl2526.pgn?v=123`)
/// against `{DSB_BASE_URL}/{season_prefix}`.
#[must_use]
pub fn resolve_dsb_relative_url(season_prefix: &str, href: &str) -> String {
    let trimmed = href.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return trimmed.to_string();
    }
    if trimmed.starts_with("//") {
        return format!("https:{trimmed}");
    }
    if trimmed.starts_with('/') {
        return format!("{DSB_BASE_URL}{trimmed}");
    }
    let mut base_segments: Vec<&str> = season_prefix
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let mut path_part = trimmed;
    let mut query_part = "";
    if let Some((p, q)) = trimmed.split_once('?') {
        path_part = p;
        query_part = q;
    }
    for seg in path_part.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                base_segments.pop();
            }
            other => base_segments.push(other),
        }
    }
    let joined = base_segments.join("/");
    if query_part.is_empty() {
        format!("{DSB_BASE_URL}/{joined}")
    } else {
        format!("{DSB_BASE_URL}/{joined}?{query_part}")
    }
}

/// Parse DSB Ergebnisdienst `bedh.php` directory HTML into seasons and leagues.
#[must_use]
pub fn parse_dsb_directory(html: &str, current_season_prefix: &str) -> DsbDirectory {
    let mut seasons = Vec::new();
    for (val, label) in extract_select_options(html, "auswahl_saison") {
        let resolved = resolve_dsb_relative_url(current_season_prefix, &val);
        let rel = resolved
            .strip_prefix(DSB_BASE_URL)
            .unwrap_or(&resolved)
            .trim_start_matches('/');
        let prefix = if let Some(idx) = rel.find("bedh.php") {
            rel[..idx].to_string()
        } else {
            String::new()
        };
        if !seasons.iter().any(|s: &DsbSeasonEntry| s.prefix == prefix) {
            seasons.push(DsbSeasonEntry { label, prefix });
        }
    }

    let mut leagues = Vec::new();
    for (val, name) in extract_select_options(html, "auswahl_liga") {
        if let Some((_, query)) = val.split_once('?') {
            for pair in query.split('&') {
                if let Some((k, v)) = pair.split_once('=')
                    && k.eq_ignore_ascii_case("liga")
                    && !v.trim().is_empty()
                    && !leagues.iter().any(|l: &DsbLeagueEntry| l.code == v.trim())
                {
                    leagues.push(DsbLeagueEntry {
                        code: v.trim().to_string(),
                        name: name.clone(),
                    });
                }
            }
        }
    }

    DsbDirectory { seasons, leagues }
}

/// Filter DSB leagues by space-separated search terms matching league code or name.
#[must_use]
pub fn filter_dsb_leagues<'a>(
    leagues: &'a [DsbLeagueEntry],
    query: &str,
) -> Vec<&'a DsbLeagueEntry> {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|s| s.to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    leagues
        .iter()
        .filter(|item| {
            if terms.is_empty() {
                return true;
            }
            let hay = format!("{} {}", item.code, item.name).to_lowercase();
            terms.iter().all(|t| hay.contains(t))
        })
        .collect()
}

/// Parse DSB Ergebnisdienst `bedh.php?liga=...` HTML for the PGN download URL.
#[must_use]
pub fn parse_dsb_league_pgn(html: &str, season_prefix: &str) -> Option<DsbLeaguePgn> {
    let lower = html.to_ascii_lowercase();
    let mut league_name = extract_selected_select_option(html, "auswahl_liga")
        .map(|(_, label)| label)
        .unwrap_or_default();
    if league_name.is_empty()
        && let Some(h2_at) = lower.find("<h2")
        && let Some(gt) = html[h2_at..].find('>')
        && let Some(end_rel) = lower[h2_at + gt + 1..].find("</h2>")
    {
        let h2 = strip_tags(&html[h2_at + gt + 1..h2_at + gt + 1 + end_rel]);
        if !h2.to_ascii_lowercase().starts_with("ligen:") {
            league_name = h2;
        }
    }
    if league_name.is_empty() {
        for (_, label) in extract_select_options(html, "auswahl_liga") {
            if !label.is_empty() {
                league_name = label;
                break;
            }
        }
    }

    for (pos, href, _) in extract_anchors(html) {
        let path_only = href.split('?').next().unwrap_or(&href);
        if path_only.to_ascii_lowercase().ends_with(".pgn") {
            let pgn_url = resolve_dsb_relative_url(season_prefix, &href);
            let tail_cap = html.floor_char_boundary((pos + 220).min(html.len()));
            let para_end = lower[pos..tail_cap]
                .find("</p>")
                .or_else(|| lower[pos..tail_cap].find("</div>"))
                .or_else(|| lower[pos..tail_cap].find("</li>"))
                .map_or(tail_cap, |rel| pos + rel);
            let tail_text = strip_tags(&html[pos..para_end]);
            let last_modified = tail_text
                .find("letzte Änderung")
                .map(|i| tail_text[i..].trim().to_string());
            return Some(DsbLeaguePgn {
                league_name,
                pgn_url,
                last_modified,
            });
        }
    }
    None
}

/// Resolve any user-pasted LigaManager Bayern or DSB Ergebnisdienst URL.
pub fn resolve_league_url(input: &str) -> Result<ResolvedLeagueUrl> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        bail!("Enter a LigaManager Bayern or DSB Ergebnisdienst URL.");
    }
    let normalized = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let after_scheme = normalized
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(&normalized);
    let (host_raw, path_and_query) = match after_scheme.find('/') {
        Some(idx) => (&after_scheme[..idx], &after_scheme[idx..]),
        None => (after_scheme, "/"),
    };
    let host = host_raw.to_ascii_lowercase();
    let (path_only, query) = path_and_query
        .split_once('?')
        .unwrap_or((path_and_query, ""));

    let portal = if host.ends_with("ligamanager.schachbund-bayern.de") {
        Some(LeaguePortal::LigaManagerBayern)
    } else if host.ends_with("ergebnisdienst.schachbund.de") {
        Some(LeaguePortal::DsbErgebnisdienst)
    } else {
        None
    };

    if path_only.to_ascii_lowercase().ends_with(".pgn") {
        let label = path_only
            .rsplit('/')
            .next()
            .unwrap_or("league.pgn")
            .to_string();
        return Ok(ResolvedLeagueUrl::DirectPgn {
            portal,
            label,
            pgn_url: normalized,
        });
    }

    match portal {
        Some(LeaguePortal::LigaManagerBayern) => {
            let segs: Vec<&str> = path_only.split('/').filter(|s| !s.is_empty()).collect();
            if segs.len() >= 3 && is_season_slug(segs[1]) {
                let prefix = format!("/{}/{}/{}", segs[0], segs[1], segs[2]);
                return Ok(ResolvedLeagueUrl::LigaManagerLeague {
                    path_prefix: prefix,
                });
            }
            bail!(
                "Paste a LigaManager league URL such as https://ligamanager.schachbund-bayern.de/bsb/2026-2027/oberliga-2571/spielplan or a direct .pgn link."
            );
        }
        Some(LeaguePortal::DsbErgebnisdienst) => {
            let mut league_code = String::new();
            for pair in query.split('&') {
                if let Some((k, v)) = pair.split_once('=')
                    && k.eq_ignore_ascii_case("liga")
                    && !v.trim().is_empty()
                {
                    league_code = v.trim().to_string();
                    break;
                }
            }
            if league_code.is_empty() {
                bail!(
                    "DSB Ergebnisdienst URL must contain `?liga=CODE` (e.g. bedh.php?liga=bl) or end in .pgn."
                );
            }
            let segs: Vec<&str> = path_only.split('/').filter(|s| !s.is_empty()).collect();
            let season_prefix = if segs.len() >= 2 && segs[0].starts_with("saison") {
                format!("{}/", segs[0])
            } else {
                String::new()
            };
            Ok(ResolvedLeagueUrl::DsbLeague {
                season_prefix,
                league_code,
            })
        }
        None => {
            bail!(
                "Unsupported league URL host '{host}'. Supported portals: ligamanager.schachbund-bayern.de and ergebnisdienst.schachbund.de (or any direct .pgn URL)."
            );
        }
    }
}

/// Directory for cached league listings and PGN downloads
/// (`$XDG_CACHE_HOME/brett/league_cache` or `~/.cache/brett/league_cache`).
#[must_use]
pub fn league_cache_dir() -> PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir().join("brett-test-league-cache")
    }
    #[cfg(not(test))]
    {
        if let Some(dir) = std::env::var_os("XDG_CACHE_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
        {
            return dir.join("brett").join("league_cache");
        }
        if let Some(home) = std::env::var_os("HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
        {
            return home.join(".cache").join("brett").join("league_cache");
        }
        std::env::temp_dir().join("brett").join("league_cache")
    }
}

fn cache_key_hash(key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(key.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for b in &digest[..16] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn season_cache_ttl(season: Option<LeagueSeason>) -> Duration {
    match season {
        Some(LeagueSeason::Split(y)) if y < current_split_season_start_year() => {
            Duration::from_secs(30 * 24 * 3600)
        }
        _ => Duration::from_secs(2 * 3600),
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_cache_atomic(path: &Path, bytes: &[u8]) {
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = parent.join(format!(
        "{}.tmp.{}.{seq}",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("cache"),
        std::process::id()
    ));
    if fs::write(&tmp, bytes).is_ok() {
        if fs::rename(&tmp, path).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    } else {
        let _ = fs::remove_file(&tmp);
    }
}

fn read_cached_json(key: &str, max_age: Duration) -> Option<Value> {
    let path = league_cache_dir().join(format!("{}.json", cache_key_hash(key)));
    let meta = fs::metadata(&path).ok()?;
    let modified = meta.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    if age > max_age {
        return None;
    }
    let raw = fs::read_to_string(&path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let saved_at = val.get("saved_at").and_then(Value::as_u64).unwrap_or(0);
    if saved_at > 0 && now_unix_secs().saturating_sub(saved_at) > max_age.as_secs() {
        return None;
    }
    val.get("payload").cloned()
}

fn write_cached_json(key: &str, payload: &Value) {
    let path = league_cache_dir().join(format!("{}.json", cache_key_hash(key)));
    let wrapped = json!({
        "saved_at": now_unix_secs(),
        "key": key,
        "payload": payload,
    });
    if let Ok(bytes) = serde_json::to_vec(&wrapped) {
        write_cache_atomic(&path, &bytes);
    }
}

fn read_cached_bytes(key: &str, ext: &str, max_age: Duration) -> Option<Vec<u8>> {
    let path = league_cache_dir().join(format!("{}.{ext}", cache_key_hash(key)));
    let meta = fs::metadata(&path).ok()?;
    let modified = meta.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    if age > max_age {
        return None;
    }
    fs::read(&path).ok()
}

fn write_cached_bytes(key: &str, ext: &str, bytes: &[u8]) {
    let path = league_cache_dir().join(format!("{}.{ext}", cache_key_hash(key)));
    write_cache_atomic(&path, bytes);
}

/// Remove ephemeral downloaded PGN files (and temp files / expired directory JSON)
/// from `league_cache_dir()` so unused league downloads never pile up after the
/// Leagues & Portals window closes.
pub fn clear_ephemeral_pgn_cache() {
    let dir = league_cache_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let max_json_age = Duration::from_secs(24 * 3600);
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "pgn" || name.contains(".tmp.") {
            let _ = fs::remove_file(&path);
        } else if ext == "json"
            && let Ok(meta) = entry.metadata()
            && let Ok(modified) = meta.modified()
            && SystemTime::now()
                .duration_since(modified)
                .is_ok_and(|age| age > max_json_age)
        {
            let _ = fs::remove_file(&path);
        }
    }
}

pub fn fetch_ligamanager_directory(season: Option<&str>) -> Result<LigaManagerDirectory> {
    let url = match season.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => format!("{LIGAMANAGER_BASE_URL}/{s}/gesamt"),
        None => format!("{LIGAMANAGER_BASE_URL}/"),
    };
    let html = fetch_html(&url)?;
    let dir = parse_ligamanager_directory(&html);
    if dir.leagues.is_empty() {
        bail!("No leagues found in LigaManager directory at {url}");
    }
    Ok(dir)
}

pub fn fetch_ligamanager_directory_cached(
    season: LeagueSeason,
    force_refresh: bool,
) -> Result<LigaManagerDirectory> {
    let slug = season.ligamanager_slug();
    let cache_key = format!("lm-dir:{}", slug.as_deref().unwrap_or("current"));
    let ttl = season_cache_ttl(Some(season));
    if !force_refresh
        && let Some(val) = read_cached_json(&cache_key, ttl)
        && let (Some(cur), Some(seasons_arr), Some(leagues_arr)) = (
            val.get("current_season").and_then(Value::as_str),
            val.get("seasons").and_then(Value::as_array),
            val.get("leagues").and_then(Value::as_array),
        )
    {
        let seasons: Vec<String> = seasons_arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let leagues: Vec<LigaManagerLeague> = leagues_arr
            .iter()
            .filter_map(|item| {
                Some(LigaManagerLeague {
                    district: item.get("district")?.as_str()?.to_string(),
                    name: item.get("name")?.as_str()?.to_string(),
                    path_prefix: item.get("path_prefix")?.as_str()?.to_string(),
                    teams_searchable: item
                        .get("teams_searchable")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
            })
            .collect();
        if !leagues.is_empty() {
            return Ok(LigaManagerDirectory {
                current_season: cur.to_string(),
                seasons,
                leagues,
            });
        }
    }
    let dir = fetch_ligamanager_directory(slug.as_deref())?;
    let payload = json!({
        "current_season": dir.current_season,
        "seasons": dir.seasons,
        "leagues": dir.leagues.iter().map(|l| json!({
            "district": l.district,
            "name": l.name,
            "path_prefix": l.path_prefix,
            "teams_searchable": l.teams_searchable,
        })).collect::<Vec<_>>(),
    });
    write_cached_json(&cache_key, &payload);
    Ok(dir)
}

pub fn fetch_ligamanager_downloads(path_prefix: &str) -> Result<LigaManagerDownloads> {
    let prefix = path_prefix.trim();
    let url = format!(
        "{}/{}/partien/download",
        LIGAMANAGER_BASE_URL,
        prefix.trim_start_matches('/')
    );
    let html = fetch_html(&url)?;
    let dl = parse_ligamanager_downloads(&html);
    if dl.all_pgn_url.is_none() && dl.rounds.is_empty() {
        bail!("No PGN downloads are published yet at {url}");
    }
    Ok(dl)
}

pub fn fetch_dsb_directory(season_prefix: &str) -> Result<DsbDirectory> {
    let prefix = season_prefix.trim_start_matches('/');
    let url = format!("{DSB_BASE_URL}/{prefix}bedh.php?liga=bl");
    let html = fetch_html(&url)?;
    let dir = parse_dsb_directory(&html, prefix);
    if dir.leagues.is_empty() {
        bail!("No leagues found in DSB Ergebnisdienst at {url}");
    }
    Ok(dir)
}

pub fn fetch_dsb_directory_cached(
    season_prefix: &str,
    force_refresh: bool,
) -> Result<DsbDirectory> {
    let prefix = season_prefix.trim_start_matches('/');
    let cache_key = format!("dsb-dir:{prefix}");
    let ttl = if prefix.is_empty() {
        Duration::from_secs(2 * 3600)
    } else {
        Duration::from_secs(30 * 24 * 3600)
    };
    if !force_refresh
        && let Some(val) = read_cached_json(&cache_key, ttl)
        && let (Some(seasons_arr), Some(leagues_arr)) = (
            val.get("seasons").and_then(Value::as_array),
            val.get("leagues").and_then(Value::as_array),
        )
    {
        let seasons: Vec<DsbSeasonEntry> = seasons_arr
            .iter()
            .filter_map(|s| {
                Some(DsbSeasonEntry {
                    label: s.get("label")?.as_str()?.to_string(),
                    prefix: s.get("prefix")?.as_str()?.to_string(),
                })
            })
            .collect();
        let leagues: Vec<DsbLeagueEntry> = leagues_arr
            .iter()
            .filter_map(|l| {
                Some(DsbLeagueEntry {
                    code: l.get("code")?.as_str()?.to_string(),
                    name: l.get("name")?.as_str()?.to_string(),
                })
            })
            .collect();
        if !leagues.is_empty() {
            return Ok(DsbDirectory { seasons, leagues });
        }
    }
    let dir = fetch_dsb_directory(prefix)?;
    let payload = json!({
        "seasons": dir.seasons.iter().map(|s| json!({
            "label": s.label,
            "prefix": s.prefix,
        })).collect::<Vec<_>>(),
        "leagues": dir.leagues.iter().map(|l| json!({
            "code": l.code,
            "name": l.name,
        })).collect::<Vec<_>>(),
    });
    write_cached_json(&cache_key, &payload);
    Ok(dir)
}

pub fn fetch_dsb_league_pgn(season_prefix: &str, league_code: &str) -> Result<DsbLeaguePgn> {
    let prefix = season_prefix.trim_start_matches('/');
    let url = format!("{DSB_BASE_URL}/{prefix}bedh.php?liga={league_code}");
    let html = fetch_html(&url)?;
    parse_dsb_league_pgn(&html, prefix)
        .ok_or_else(|| anyhow!("No PGN download link found on DSB Ergebnisdienst page {url}"))
}

/// Resolve the DSB `season_prefix` matching `season` using DSB's own season picker.
pub fn resolve_dsb_season_prefix_for_season(
    season: LeagueSeason,
    force_refresh: bool,
) -> Result<String> {
    let Some(target_start) = season.effective_start_year() else {
        return Ok(String::new());
    };
    let dir = fetch_dsb_directory_cached("", force_refresh)?;
    let needle_full = format!("{target_start}/{}", target_start + 1);
    let needle_short = format!("{target_start}/{:02}", (target_start + 1) % 100);
    let needle_dash = format!("{target_start}-{:02}", (target_start + 1) % 100);
    if let Some(found) = dir.seasons.iter().find(|s| {
        s.label.contains(&needle_full)
            || s.label.contains(&needle_short)
            || s.prefix.contains(&needle_dash)
            || s.prefix.contains(&format!("{target_start}"))
    }) {
        return Ok(found.prefix.clone());
    }
    Ok(String::new())
}

/// Parse Chess-Results `TurnierSuche.aspx` result rows (`<tr class="CRg1|CRg2">`).
#[must_use]
pub fn parse_chess_results_search_results(
    html: &str,
    base_url: &str,
) -> Vec<ChessResultsTournament> {
    let lower = html.to_ascii_lowercase();
    let (scheme, auth) = url_scheme_and_origin(base_url.trim())
        .map(|(s, a, _)| (s.to_string(), a.to_string()))
        .unwrap_or_else(|| ("https".to_string(), "s1.chess-results.com".to_string()));
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut pos = 0usize;

    while let Some(rel) = lower[pos..].find("<tr") {
        let tr_start = pos + rel;
        let Some(gt_rel) = html[tr_start..].find('>') else {
            break;
        };
        let tr_tag = &html[tr_start + 3..tr_start + gt_rel];
        let body_start = tr_start + gt_rel + 1;
        let Some(close_rel) = lower[body_start..].find("</tr>") else {
            break;
        };
        let row_html = &html[body_start..body_start + close_rel];
        pos = body_start + close_rel + 5;

        let cls = attr_value(tr_tag, "class").unwrap_or_default();
        if !(cls.eq_ignore_ascii_case("CRg1") || cls.eq_ignore_ascii_case("CRg2")) {
            continue;
        }
        let Some((_, href, link_text)) = extract_anchors(row_html)
            .into_iter()
            .find(|(_, href, _)| extract_chess_results_tnr(href).is_some())
        else {
            continue;
        };
        let Some(tnr) = extract_chess_results_tnr(&href) else {
            continue;
        };
        if !seen.insert(tnr.clone()) {
            continue;
        }

        let mut tds = Vec::new();
        let row_lower = row_html.to_ascii_lowercase();
        let mut td_pos = 0usize;
        while let Some(td_rel) = row_lower[td_pos..].find("<td") {
            let td_start = td_pos + td_rel;
            let Some(td_gt) = row_html[td_start..].find('>') else {
                break;
            };
            let td_body = td_start + td_gt + 1;
            let Some(td_close) = row_lower[td_body..].find("</td>") else {
                break;
            };
            tds.push(strip_tags(&row_html[td_body..td_body + td_close]));
            td_pos = td_body + td_close + 5;
        }

        let title = if link_text.trim().is_empty() {
            tds.get(1)
                .cloned()
                .unwrap_or_else(|| format!("Tournament {tnr}"))
        } else {
            link_text
        };
        let fed = tds.get(2).cloned().unwrap_or_default();
        let last_update = tds.get(4).cloned().unwrap_or_default();
        let start_date = tds.get(5).cloned().unwrap_or_default();
        let end_date = tds.get(6).cloned().unwrap_or_default();
        let bulk_pgn_url = format!(
            "{CHESS_RESULTS_POST_PREFIX}{scheme}://{auth}/PartieSuche.aspx?lan=1&art=4&tnr={tnr}"
        );
        out.push(ChessResultsTournament {
            tnr,
            title,
            fed,
            last_update,
            start_date,
            end_date,
            bulk_pgn_url,
        });
    }
    out
}

fn fetch_chess_results_tournaments_once(
    mirror_host: &str,
    fed: &str,
    tour_type: ChessResultsTournamentType,
    only_with_games: bool,
    name_filter: &str,
    season: LeagueSeason,
    max_rows_code: &str,
) -> Result<Vec<ChessResultsTournament>> {
    let url = format!("https://{mirror_host}/TurnierSuche.aspx?lan=1");
    let agent = http_agent();
    let get_resp = agent
        .get(&url)
        .call()
        .with_context(|| format!("fetching Chess-Results directory {url}"))?;
    let mut cookies = Vec::new();
    for sc in get_resp.all("set-cookie") {
        if let Some(pair) = sc.split(';').next().map(str::trim)
            && !pair.is_empty()
        {
            cookies.push(pair.to_string());
        }
    }
    let mut reader = get_resp.into_reader();
    let mut html_bytes = Vec::new();
    std::io::Read::read_to_end(&mut reader, &mut html_bytes)
        .with_context(|| format!("reading Chess-Results directory {url}"))?;
    let html = decode_web_text(&html_bytes);
    if looks_like_cloudflare_challenge(&html) {
        bail!("Chess-Results blocked automated search behind Cloudflare.");
    }

    let (mut form_fields, _) = collect_chess_results_form_inputs(&html);
    if !form_fields
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("__VIEWSTATE"))
        && let Some(vs) = extract_hidden_input(&html, "__VIEWSTATE")
    {
        form_fields.push(("__VIEWSTATE".to_string(), vs));
    }
    let set_field = |fields: &mut Vec<(String, String)>, name: &str, val: &str| {
        if let Some(existing) = fields.iter_mut().find(|(k, _)| k == name) {
            existing.1 = val.to_string();
        } else {
            fields.push((name.to_string(), val.to_string()));
        }
    };
    let fed_clean = fed.trim().to_ascii_uppercase();
    let fed_val = if fed_clean.is_empty() || fed_clean == "ALL" {
        "-".to_string()
    } else {
        fed_clean
    };
    set_field(&mut form_fields, "ctl00$P1$combo_land", &fed_val);
    set_field(&mut form_fields, "ctl00$P1$combo_art", tour_type.code());
    set_field(&mut form_fields, "ctl00$P1$combo_sort", "1");
    set_field(&mut form_fields, "ctl00$P1$combo_bedenkzeit", "0");
    set_field(
        &mut form_fields,
        "ctl00$P1$combo_anzahl_zeilen",
        if max_rows_code.is_empty() {
            "3"
        } else {
            max_rows_code
        },
    );
    if let Some((from_date, to_date)) = season.cr_date_bounds() {
        set_field(&mut form_fields, "ctl00$P1$txt_von_tag", &from_date);
        set_field(&mut form_fields, "ctl00$P1$txt_bis_tag", &to_date);
    }
    set_field(&mut form_fields, "ctl00$P1$txt_bez", name_filter.trim());
    if only_with_games {
        set_field(&mut form_fields, "ctl00$P1$cbox_partien_vorhanden", "on");
    } else {
        form_fields.retain(|(k, _)| k != "ctl00$P1$cbox_partien_vorhanden");
    }
    set_field(&mut form_fields, "ctl00$P1$cb_suchen", "Search");

    let post_url = extract_form_action(&html, &url);
    let mut req = agent.post(&post_url).set("Referer", &url);
    if !cookies.is_empty() {
        req = req.set("Cookie", &cookies.join("; "));
    }
    let pairs: Vec<(&str, &str)> = form_fields
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let post_resp = req
        .send_form(&pairs)
        .with_context(|| format!("searching Chess-Results directory at {post_url}"))?;
    let mut post_reader = post_resp.into_reader();
    let mut resp_bytes = Vec::new();
    std::io::Read::read_to_end(&mut post_reader, &mut resp_bytes)
        .with_context(|| format!("reading Chess-Results search results from {post_url}"))?;
    let resp_html = decode_web_text(&resp_bytes);
    if looks_like_cloudflare_challenge(&resp_html) {
        bail!("Chess-Results blocked automated search behind Cloudflare.");
    }
    let mut parsed = parse_chess_results_search_results(&resp_html, &post_url);
    parsed.retain(|t| season.matches_tournament(&t.start_date, &t.end_date, &t.title));
    Ok(parsed)
}

/// Query Chess-Results `TurnierSuche.aspx` for all tournaments matching federation,
/// tournament type, optional PGN availability filter, name substring, and season,
/// with mirror fallback (`s1` -> `s2`) and persistent disk caching.
pub fn fetch_chess_results_tournaments_for_season(
    fed: &str,
    tour_type: ChessResultsTournamentType,
    only_with_games: bool,
    name_filter: &str,
    season: LeagueSeason,
    max_rows_code: &str,
    force_refresh: bool,
) -> Result<Vec<ChessResultsTournament>> {
    let rows_code = if max_rows_code.is_empty() {
        "3"
    } else {
        max_rows_code
    };
    let cache_key = format!(
        "cr-dir:{}:{}:{}:{}:{}:{}",
        fed.trim().to_ascii_uppercase(),
        tour_type.code(),
        only_with_games,
        name_filter.trim().to_ascii_lowercase(),
        season.storage_key(),
        rows_code
    );
    let ttl = season_cache_ttl(Some(season));
    if !force_refresh
        && let Some(val) = read_cached_json(&cache_key, ttl)
        && let Some(arr) = val.as_array()
    {
        let items: Vec<ChessResultsTournament> = arr
            .iter()
            .filter_map(|v| {
                Some(ChessResultsTournament {
                    tnr: v.get("tnr")?.as_str()?.to_string(),
                    title: v.get("title")?.as_str()?.to_string(),
                    fed: v
                        .get("fed")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    last_update: v
                        .get("last_update")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    start_date: v
                        .get("start_date")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    end_date: v
                        .get("end_date")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    bulk_pgn_url: v.get("bulk_pgn_url")?.as_str()?.to_string(),
                })
            })
            .collect();
        return Ok(items);
    }

    let mut last_err = None;
    for host in ["s1.chess-results.com", "s2.chess-results.com"] {
        match fetch_chess_results_tournaments_once(
            host,
            fed,
            tour_type,
            only_with_games,
            name_filter,
            season,
            rows_code,
        ) {
            Ok(items) => {
                let payload = Value::Array(
                    items
                        .iter()
                        .map(|t| {
                            json!({
                                "tnr": t.tnr,
                                "title": t.title,
                                "fed": t.fed,
                                "last_update": t.last_update,
                                "start_date": t.start_date,
                                "end_date": t.end_date,
                                "bulk_pgn_url": t.bulk_pgn_url,
                            })
                        })
                        .collect(),
                );
                write_cached_json(&cache_key, &payload);
                return Ok(items);
            }
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow!("Chess-Results search failed.")))
}

/// Query Chess-Results `TurnierSuche.aspx` for all tournaments matching federation,
/// tournament type, optional PGN availability filter, and name substring.
pub fn fetch_chess_results_tournaments(
    fed: &str,
    tour_type: ChessResultsTournamentType,
    only_with_games: bool,
    name_filter: &str,
    max_rows_code: &str,
) -> Result<Vec<ChessResultsTournament>> {
    fetch_chess_results_tournaments_for_season(
        fed,
        tour_type,
        only_with_games,
        name_filter,
        LeagueSeason::All,
        max_rows_code,
        false,
    )
}

/// Filter parsed league PGN games by optional comma/semicolon-separated player or
/// club/team queries (a game matches if ANY clause has all whitespace terms in
/// `White`, `Black`, `WhiteTeam`, `BlackTeam`, `Event`, or `Site`).
#[must_use]
pub fn filter_league_games(games: Vec<Game>, filter_expr: &str) -> Vec<Game> {
    let clauses: Vec<Vec<String>> = filter_expr
        .split([';', '|'])
        .map(|clause| {
            clause
                .split_whitespace()
                .map(|w| w.trim_matches(',').to_lowercase())
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|terms| !terms.is_empty())
        .collect();
    if clauses.is_empty() {
        return games;
    }
    games
        .into_iter()
        .filter(|g| {
            let hay = format!(
                "{} {} {} {} {} {}",
                g.white(),
                g.black(),
                g.header("WhiteTeam").unwrap_or(""),
                g.header("BlackTeam").unwrap_or(""),
                g.event(),
                g.header("Site").unwrap_or(""),
            )
            .to_lowercase();
            clauses
                .iter()
                .any(|terms| terms.iter().all(|term| hay.contains(term)))
        })
        .collect()
}

fn unpack_pgn_or_zip(raw: &[u8]) -> Result<Vec<u8>> {
    if raw.starts_with(b"PK\x03\x04") {
        crate::twic::extract_pgn_from_zip(raw)
    } else {
        Ok(raw.to_vec())
    }
}

pub fn parse_league_pgn_bytes(raw: &[u8], filter_expr: &str) -> Result<Vec<Game>> {
    let unpacked = unpack_pgn_or_zip(raw)?;
    let utf8 = decode_pgn_bytes_utf8(&unpacked);
    let games = parse_pgn(&utf8)?;
    Ok(filter_league_games(games, filter_expr))
}

pub fn download_raw_league_games_cached(
    pgn_url: &str,
    season_hint: Option<LeagueSeason>,
    force_refresh: bool,
) -> Result<Vec<Game>> {
    if let Some(spec) = pgn_url.strip_prefix(FOUR_NCL_DIV_PREFIX)
        && let Some((all_url, event_filter)) = spec.split_once('#')
    {
        let mut all_games = download_raw_league_games_cached(all_url, season_hint, force_refresh)?;
        let wanted = event_filter.trim().to_ascii_lowercase();
        all_games.retain(|g| {
            let ev = g.event().trim().to_ascii_lowercase();
            ev == wanted || ev.contains(&wanted)
        });
        return Ok(all_games);
    }
    let ttl = season_cache_ttl(season_hint);
    let cache_key = format!("league-pgn:{pgn_url}");
    if !force_refresh
        && let Some(cached) = read_cached_bytes(&cache_key, "pgn", ttl)
        && let Ok(games) = parse_pgn(&cached)
        && !games.is_empty()
    {
        return Ok(games);
    }
    if let Some(page_url) = pgn_url.strip_prefix(CHESS_RESULTS_POST_PREFIX) {
        let raw = download_chess_results_pgn_post(page_url)?;
        let unpacked = unpack_pgn_or_zip(&raw)?;
        let utf8 = decode_pgn_bytes_utf8(&unpacked);
        let games = parse_pgn(&utf8)?;
        if !games.is_empty() {
            write_cached_bytes(&cache_key, "pgn", &utf8);
        }
        return Ok(games);
    }
    let normalized = normalize_chess_results_url(pgn_url);
    let raw = fetch_bytes(&normalized)?;
    if !raw.starts_with(b"PK\x03\x04") && is_chess_results_host(&normalized) {
        let text = decode_web_text(&raw);
        let trimmed = text.trim_start();
        if !trimmed.starts_with("[Event ")
            && (text.contains("class=\"game0\"") || text.contains("class='game0'"))
        {
            return Ok(vec![parse_chess_results_single_game_html(
                &text,
                &normalized,
            )?]);
        }
    }
    let unpacked = unpack_pgn_or_zip(&raw)?;
    let utf8 = decode_pgn_bytes_utf8(&unpacked);
    let games = parse_pgn(&utf8)?;
    if !games.is_empty() {
        write_cached_bytes(&cache_key, "pgn", &utf8);
    }
    Ok(games)
}

fn download_raw_league_games(pgn_url: &str) -> Result<Vec<Game>> {
    download_raw_league_games_cached(pgn_url, None, false)
}

pub fn download_and_parse_league_pgn(
    pgn_url: &str,
    filter_expr: &str,
) -> Result<(usize, Vec<Game>)> {
    let all_games = download_raw_league_games(pgn_url)?;
    let total_downloaded = all_games.len();
    let filtered = filter_league_games(all_games, filter_expr);
    Ok((total_downloaded, filtered))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaguePlayerEntry {
    pub name: String,
    pub clubs: Vec<String>,
    pub games: usize,
    pub elo: Option<u16>,
    pub rounds: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeagueClubEntry {
    pub name: String,
    pub players: usize,
    pub games: usize,
    pub rounds: Vec<u16>,
}

#[derive(Clone, Debug, Default)]
pub struct LeagueRosterIndex {
    pub source_url: String,
    pub title: String,
    pub games: Vec<Game>,
    /// Canonical `(white_club, black_club)` resolved for each game in `games`.
    pub game_clubs: Vec<(Option<String>, Option<String>)>,
    pub players: Vec<LeaguePlayerEntry>,
    pub clubs: Vec<LeagueClubEntry>,
    pub rounds: Vec<u16>,
}

#[must_use]
pub fn parse_game_round_number(game: &Game) -> Option<u16> {
    let raw = game.header("Round")?.trim();
    if raw.is_empty() || raw == "?" {
        return None;
    }
    let digits: String = raw
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse::<u16>().ok().filter(|&n| n > 0)
}

#[must_use]
pub fn parse_game_board_number(game: &Game) -> Option<u16> {
    let raw = game.header("Round")?.trim();
    let (_, board_part) = raw.split_once('.')?;
    let digits: String = board_part
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse::<u16>().ok().filter(|&n| n > 0)
}

fn strip_dsb_event_prefix(raw: &str) -> &str {
    let trimmed = raw.trim();
    let mut parts = trimmed.splitn(3, ' ');
    let Some(code) = parts.next() else {
        return trimmed;
    };
    let Some(season_tok) = parts.next() else {
        return trimmed;
    };
    let Some(rest) = parts.next() else {
        return trimmed;
    };
    let is_league_code = (2..=8).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-');
    let is_split_digits = season_tok.len() == 4
        && season_tok.bytes().all(|b| b.is_ascii_digit())
        && season_tok[..2]
            .parse::<u32>()
            .ok()
            .zip(season_tok[2..].parse::<u32>().ok())
            .is_some_and(|(a, b)| (10..=40).contains(&a) && b == (a + 1) % 100);
    if is_league_code && is_split_digits && !rest.trim().is_empty() {
        rest.trim()
    } else {
        trimmed
    }
}

#[derive(Clone, Debug)]
enum RawGameTeams {
    Explicit {
        white: Option<String>,
        black: Option<String>,
    },
    EventMatch {
        home: String,
        away: String,
        event_byte_len: usize,
        event_char_len: usize,
        has_dsb_prefix: bool,
    },
    None,
}

#[allow(clippy::enum_variant_names)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BoardColorRule {
    HomeWhiteAll,
    HomeWhiteOdd,
    HomeBlackOdd,
}

impl BoardColorRule {
    fn resolve(self, home: &str, away: &str, board: Option<u16>) -> (String, String) {
        let swap = match self {
            Self::HomeWhiteAll => false,
            Self::HomeWhiteOdd => board.is_some_and(|b| b % 2 == 0),
            Self::HomeBlackOdd => board.is_some_and(|b| b % 2 == 1),
        };
        if swap {
            (away.to_string(), home.to_string())
        } else {
            (home.to_string(), away.to_string())
        }
    }
}

fn extract_raw_game_teams(game: &Game) -> RawGameTeams {
    let clean = |s: Option<&str>| -> Option<String> {
        let t = s?.trim();
        if t.is_empty() || t == "?" || t == "-" {
            None
        } else {
            Some(strip_dsb_event_prefix(t).to_string())
        }
    };
    let wt = clean(game.header("WhiteTeam"));
    let bt = clean(game.header("BlackTeam"));
    if wt.is_some() || bt.is_some() {
        return RawGameTeams::Explicit {
            white: wt,
            black: bt,
        };
    }
    let ev = game.event().trim();
    if !ev.is_empty() && ev != "?" {
        let event_byte_len = ev.len();
        let event_char_len = ev.chars().count();
        let has_dsb_prefix = strip_dsb_event_prefix(ev) != ev;
        if let Some((l, r)) = ev.split_once(" - ") {
            let l = strip_dsb_event_prefix(l);
            let r = strip_dsb_event_prefix(r);
            if !l.is_empty() && !r.is_empty() {
                return RawGameTeams::EventMatch {
                    home: l.to_string(),
                    away: r.to_string(),
                    event_byte_len,
                    event_char_len,
                    has_dsb_prefix,
                };
            }
        }
        if let Some((l, r)) = ev.split_once('-') {
            let l = strip_dsb_event_prefix(l);
            let r = strip_dsb_event_prefix(r);
            // Avoid splitting hyphenated single tokens like "Baden-Baden" unless multiple words exist.
            if !l.is_empty() && !r.is_empty() && (l.contains(' ') || r.contains(' ')) {
                return RawGameTeams::EventMatch {
                    home: l.to_string(),
                    away: r.to_string(),
                    event_byte_len,
                    event_char_len,
                    has_dsb_prefix,
                };
            }
        }
    }
    RawGameTeams::None
}

fn canonicalize_event_match_teams(games: &[Game], raw_teams: &mut [RawGameTeams]) {
    let mut non_truncated: BTreeSet<String> = BTreeSet::new();
    for rt in raw_teams.iter() {
        match rt {
            RawGameTeams::Explicit { white, black } => {
                if let Some(w) = white {
                    non_truncated.insert(w.clone());
                }
                if let Some(b) = black {
                    non_truncated.insert(b.clone());
                }
            }
            RawGameTeams::EventMatch {
                home,
                away,
                event_byte_len,
                event_char_len,
                ..
            } => {
                non_truncated.insert(home.clone());
                if *event_byte_len < 39 && *event_char_len < 39 {
                    non_truncated.insert(away.clone());
                }
            }
            RawGameTeams::None => {}
        }
    }

    let mut team_players: HashMap<String, HashSet<String>> = HashMap::new();
    for (game, rt) in games.iter().zip(raw_teams.iter()) {
        let w = game.white().trim();
        let b = game.black().trim();
        let insert_for = |map: &mut HashMap<String, HashSet<String>>, club: &str| {
            let entry = map.entry(club.to_string()).or_default();
            if !w.is_empty() && w != "?" {
                entry.insert(w.to_string());
            }
            if !b.is_empty() && b != "?" {
                entry.insert(b.to_string());
            }
        };
        match rt {
            RawGameTeams::Explicit { white, black } => {
                if let Some(c) = white {
                    insert_for(&mut team_players, c);
                }
                if let Some(c) = black {
                    insert_for(&mut team_players, c);
                }
            }
            RawGameTeams::EventMatch { home, away, .. } => {
                insert_for(&mut team_players, home);
                insert_for(&mut team_players, away);
            }
            RawGameTeams::None => {}
        }
    }

    let mut canonical_map: HashMap<String, String> = HashMap::new();
    for rt in raw_teams.iter() {
        let RawGameTeams::EventMatch {
            away,
            event_byte_len,
            event_char_len,
            ..
        } = rt
        else {
            continue;
        };
        let maybe_truncated =
            *event_byte_len >= 39 || *event_char_len >= 39 || !non_truncated.contains(away);
        if !maybe_truncated || canonical_map.contains_key(away) || away.chars().count() < 4 {
            continue;
        }
        let away_lower = away.to_lowercase();
        let candidates: Vec<&String> = non_truncated
            .iter()
            .filter(|full| full.len() > away.len() && full.to_lowercase().starts_with(&away_lower))
            .collect();
        if candidates.len() == 1 {
            canonical_map.insert(away.clone(), candidates[0].clone());
        } else if candidates.len() > 1
            && let Some(short_players) = team_players.get(away)
        {
            let mut scored: Vec<(&String, usize)> = candidates
                .iter()
                .map(|&cand| {
                    let shared = team_players
                        .get(cand)
                        .map(|pset| pset.intersection(short_players).count())
                        .unwrap_or(0);
                    (cand, shared)
                })
                .collect();
            scored.sort_by_key(|a| std::cmp::Reverse(a.1));
            if scored[0].1 > 0 && scored.get(1).is_none_or(|second| second.1 < scored[0].1) {
                canonical_map.insert(away.clone(), scored[0].0.clone());
            }
        }
    }

    for rt in raw_teams.iter_mut() {
        if let RawGameTeams::EventMatch { home, away, .. } = rt {
            if let Some(full) = canonical_map.get(home) {
                *home = full.clone();
            }
            if let Some(full) = canonical_map.get(away) {
                *away = full.clone();
            }
        }
    }
}

fn infer_board_color_rule(games: &[Game], raw_teams: &[RawGameTeams]) -> BoardColorRule {
    let mut has_dsb_board = false;
    let mut has_event_match = false;
    for (game, rt) in games.iter().zip(raw_teams.iter()) {
        if let RawGameTeams::EventMatch { has_dsb_prefix, .. } = rt {
            has_event_match = true;
            if *has_dsb_prefix && parse_game_board_number(game).is_some() {
                has_dsb_board = true;
            }
        }
    }
    if !has_event_match {
        return BoardColorRule::HomeWhiteAll;
    }

    let score_rule = |rule: BoardColorRule| -> (usize, usize) {
        let mut player_clubs: HashMap<&str, HashSet<String>> = HashMap::new();
        for (game, rt) in games.iter().zip(raw_teams.iter()) {
            let (wc, bc) = match rt {
                RawGameTeams::Explicit { white, black } => (white.clone(), black.clone()),
                RawGameTeams::EventMatch { home, away, .. } => {
                    let (w, b) = rule.resolve(home, away, parse_game_board_number(game));
                    (Some(w), Some(b))
                }
                RawGameTeams::None => (None, None),
            };
            let wp = game.white().trim();
            if !wp.is_empty()
                && wp != "?"
                && let Some(c) = wc
            {
                player_clubs.entry(wp).or_default().insert(c);
            }
            let bp = game.black().trim();
            if !bp.is_empty()
                && bp != "?"
                && let Some(c) = bc
            {
                player_clubs.entry(bp).or_default().insert(c);
            }
        }
        let total_extra: usize = player_clubs
            .values()
            .map(|s| s.len().saturating_sub(1))
            .sum();
        let multi_players: usize = player_clubs.values().filter(|s| s.len() > 1).count();
        (total_extra, multi_players)
    };

    let mut rules = if has_dsb_board {
        [
            BoardColorRule::HomeBlackOdd,
            BoardColorRule::HomeWhiteOdd,
            BoardColorRule::HomeWhiteAll,
        ]
    } else {
        [
            BoardColorRule::HomeWhiteAll,
            BoardColorRule::HomeBlackOdd,
            BoardColorRule::HomeWhiteOdd,
        ]
    };
    rules.sort_by_key(|&r| score_rule(r));
    rules[0]
}

#[must_use]
pub fn extract_game_clubs(game: &Game) -> (Option<String>, Option<String>) {
    match extract_raw_game_teams(game) {
        RawGameTeams::Explicit { white, black } => (white, black),
        RawGameTeams::EventMatch { home, away, .. } => (Some(home), Some(away)),
        RawGameTeams::None => (None, None),
    }
}

#[must_use]
pub fn parse_round_spec(spec: &str) -> BTreeSet<u16> {
    let mut out = BTreeSet::new();
    for raw in spec.split([',', ';', ' ']) {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        let cleaned = token
            .trim_start_matches(|c: char| !c.is_ascii_digit())
            .trim();
        if let Some((a, b)) = cleaned.split_once('-').or_else(|| cleaned.split_once("..")) {
            let start = a.trim().parse::<u16>().ok();
            let end = b.trim().parse::<u16>().ok();
            if let (Some(s), Some(e)) = (start, end) {
                let (lo, hi) = if s <= e { (s, e) } else { (e, s) };
                for r in lo..=hi.min(lo.saturating_add(100)) {
                    if r > 0 {
                        out.insert(r);
                    }
                }
            }
        } else if let Ok(r) = cleaned.parse::<u16>()
            && r > 0
        {
            out.insert(r);
        }
    }
    out
}

#[must_use]
pub fn build_league_roster_index(
    source_url: String,
    title: String,
    games: Vec<Game>,
) -> LeagueRosterIndex {
    struct PlayerAcc {
        clubs: BTreeMap<String, usize>,
        games: usize,
        elo: Option<u16>,
        rounds: BTreeSet<u16>,
    }
    struct ClubAcc {
        players: BTreeSet<String>,
        games: usize,
        rounds: BTreeSet<u16>,
    }

    let mut raw_teams: Vec<RawGameTeams> = games.iter().map(extract_raw_game_teams).collect();
    canonicalize_event_match_teams(&games, &mut raw_teams);
    let board_rule = infer_board_color_rule(&games, &raw_teams);
    let game_clubs: Vec<(Option<String>, Option<String>)> = games
        .iter()
        .zip(raw_teams.iter())
        .map(|(game, rt)| match rt {
            RawGameTeams::Explicit { white, black } => (white.clone(), black.clone()),
            RawGameTeams::EventMatch { home, away, .. } => {
                let (w, b) = board_rule.resolve(home, away, parse_game_board_number(game));
                (Some(w), Some(b))
            }
            RawGameTeams::None => (None, None),
        })
        .collect();

    let mut player_map: BTreeMap<String, PlayerAcc> = BTreeMap::new();
    let mut club_map: BTreeMap<String, ClubAcc> = BTreeMap::new();
    let mut all_rounds = BTreeSet::new();

    for (game, (wc, bc)) in games.iter().zip(game_clubs.iter()) {
        let round = parse_game_round_number(game);
        if let Some(r) = round {
            all_rounds.insert(r);
        }
        let sides = [
            (
                game.white().trim(),
                wc.as_deref(),
                game.header("WhiteElo")
                    .and_then(|e| e.trim().parse::<u16>().ok()),
            ),
            (
                game.black().trim(),
                bc.as_deref(),
                game.header("BlackElo")
                    .and_then(|e| e.trim().parse::<u16>().ok()),
            ),
        ];
        for (pname, club_opt, elo_opt) in sides {
            if !pname.is_empty() && pname != "?" {
                let acc = player_map
                    .entry(pname.to_string())
                    .or_insert_with(|| PlayerAcc {
                        clubs: BTreeMap::new(),
                        games: 0,
                        elo: None,
                        rounds: BTreeSet::new(),
                    });
                acc.games += 1;
                if let Some(c) = club_opt {
                    *acc.clubs.entry(c.to_string()).or_insert(0) += 1;
                }
                if let Some(elo) = elo_opt {
                    acc.elo = Some(acc.elo.map_or(elo, |prev| prev.max(elo)));
                }
                if let Some(r) = round {
                    acc.rounds.insert(r);
                }
            }
            if let Some(club) = club_opt {
                let cacc = club_map.entry(club.to_string()).or_insert_with(|| ClubAcc {
                    players: BTreeSet::new(),
                    games: 0,
                    rounds: BTreeSet::new(),
                });
                if !pname.is_empty() && pname != "?" {
                    cacc.players.insert(pname.to_string());
                }
                if let Some(r) = round {
                    cacc.rounds.insert(r);
                }
            }
        }
        match (wc.as_deref(), bc.as_deref()) {
            (Some(w), Some(b)) if w.eq_ignore_ascii_case(b) => {
                if let Some(c) = club_map.get_mut(w) {
                    c.games += 1;
                }
            }
            (w_opt, b_opt) => {
                if let Some(w) = w_opt
                    && let Some(c) = club_map.get_mut(w)
                {
                    c.games += 1;
                }
                if let Some(b) = b_opt
                    && let Some(c) = club_map.get_mut(b)
                {
                    c.games += 1;
                }
            }
        }
    }

    let players = player_map
        .into_iter()
        .map(|(name, acc)| {
            let mut clubs_vec: Vec<(String, usize)> = acc.clubs.into_iter().collect();
            clubs_vec.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            LeaguePlayerEntry {
                name,
                clubs: clubs_vec.into_iter().map(|(c, _)| c).collect(),
                games: acc.games,
                elo: acc.elo,
                rounds: acc.rounds.into_iter().collect(),
            }
        })
        .collect();
    let clubs = club_map
        .into_iter()
        .map(|(name, acc)| LeagueClubEntry {
            name,
            players: acc.players.len(),
            games: acc.games,
            rounds: acc.rounds.into_iter().collect(),
        })
        .collect();

    LeagueRosterIndex {
        source_url,
        title,
        games,
        game_clubs,
        players,
        clubs,
        rounds: all_rounds.into_iter().collect(),
    }
}

#[must_use]
pub fn filter_roster_game_indices(
    roster: &LeagueRosterIndex,
    selected_players: &BTreeSet<String>,
    selected_clubs: &BTreeSet<String>,
    text_filter: &str,
    round_spec: &str,
) -> Vec<usize> {
    let rounds = parse_round_spec(round_spec);
    let clauses: Vec<Vec<String>> = text_filter
        .split([';', '|'])
        .map(|clause| {
            clause
                .split_whitespace()
                .map(|w| w.trim_matches(',').to_lowercase())
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|terms| !terms.is_empty())
        .collect();
    let has_entity_filter =
        !selected_players.is_empty() || !selected_clubs.is_empty() || !clauses.is_empty();

    roster
        .games
        .iter()
        .enumerate()
        .filter_map(|(idx, g)| {
            if !rounds.is_empty()
                && !parse_game_round_number(g).is_some_and(|r| rounds.contains(&r))
            {
                return None;
            }
            if !has_entity_filter {
                return Some(idx);
            }
            let w = g.white().trim();
            let b = g.black().trim();
            if selected_players.contains(w) || selected_players.contains(b) {
                return Some(idx);
            }
            if !selected_clubs.is_empty() {
                let (wc, bc) = roster
                    .game_clubs
                    .get(idx)
                    .cloned()
                    .unwrap_or_else(|| extract_game_clubs(g));
                if wc.as_deref().is_some_and(|c| selected_clubs.contains(c))
                    || bc.as_deref().is_some_and(|c| selected_clubs.contains(c))
                {
                    return Some(idx);
                }
            }
            if !clauses.is_empty() {
                let (wc, bc) = roster
                    .game_clubs
                    .get(idx)
                    .cloned()
                    .unwrap_or_else(|| extract_game_clubs(g));
                let hay = format!(
                    "{} {} {} {} {} {} {} {}",
                    w,
                    b,
                    g.header("WhiteTeam").unwrap_or(""),
                    g.header("BlackTeam").unwrap_or(""),
                    wc.as_deref().unwrap_or(""),
                    bc.as_deref().unwrap_or(""),
                    g.event(),
                    g.header("Site").unwrap_or(""),
                )
                .to_lowercase();
                if clauses
                    .iter()
                    .any(|terms| terms.iter().all(|term| hay.contains(term)))
                {
                    return Some(idx);
                }
            }
            None
        })
        .collect()
}

#[must_use]
pub fn filter_roster_games(
    roster: &LeagueRosterIndex,
    selected_players: &BTreeSet<String>,
    selected_clubs: &BTreeSet<String>,
    text_filter: &str,
    round_spec: &str,
) -> Vec<Game> {
    filter_roster_game_indices(
        roster,
        selected_players,
        selected_clubs,
        text_filter,
        round_spec,
    )
    .into_iter()
    .filter_map(|idx| roster.games.get(idx).cloned())
    .collect()
}

pub fn fetch_league_roster_index(pgn_url: &str, title: &str) -> Result<LeagueRosterIndex> {
    let games = download_raw_league_games(pgn_url)?;
    Ok(build_league_roster_index(
        pgn_url.to_string(),
        title.to_string(),
        games,
    ))
}

pub fn fetch_league_roster_index_cached(
    pgn_url: &str,
    title: &str,
    season_hint: Option<LeagueSeason>,
    force_refresh: bool,
) -> Result<LeagueRosterIndex> {
    let games = download_raw_league_games_cached(pgn_url, season_hint, force_refresh)?;
    Ok(build_league_roster_index(
        pgn_url.to_string(),
        title.to_string(),
        games,
    ))
}

/// Target action attached to a leaf inside [`LeagueTreeNode`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeagueLeafAction {
    LigaManager {
        path_prefix: String,
    },
    Dsb {
        season_prefix: String,
        league_code: String,
    },
    ChessResults {
        bulk_pgn_url: String,
        tnr: String,
    },
    LichessBroadcast {
        tour_id: String,
        all_pgn_url: String,
    },
    PortalLink {
        pgn_url: String,
        initial_round: Option<u16>,
    },
}

impl LeagueLeafAction {
    #[must_use]
    pub fn favorite_ref(&self) -> (&'static str, String) {
        match self {
            Self::LigaManager { path_prefix } => ("ligamanager", path_prefix.clone()),
            Self::Dsb { league_code, .. } => ("dsb", league_code.clone()),
            Self::ChessResults { bulk_pgn_url, .. } => ("chess_results", bulk_pgn_url.clone()),
            Self::LichessBroadcast { all_pgn_url, .. } => ("broadcast", all_pgn_url.clone()),
            Self::PortalLink { pgn_url, .. } => ("portal", pgn_url.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeagueTreeLeaf {
    pub id: String,
    pub label: String,
    pub subtitle: String,
    pub full_title: String,
    pub search_keywords: String,
    pub action: LeagueLeafAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeagueTreeNode {
    pub id: String,
    pub label: String,
    pub priority: i32,
    pub children: Vec<LeagueTreeNode>,
    pub leaves: Vec<LeagueTreeLeaf>,
}

impl LeagueTreeNode {
    #[must_use]
    pub fn leaf_count(&self) -> usize {
        self.leaves.len() + self.children.iter().map(Self::leaf_count).sum::<usize>()
    }

    #[must_use]
    pub fn has_sub_branches(&self) -> bool {
        !self.children.is_empty()
    }

    pub fn collect_branch_ids(&self, out: &mut Vec<String>) {
        out.push(self.id.clone());
        for child in &self.children {
            child.collect_branch_ids(out);
        }
    }

    #[must_use]
    pub fn all_branch_ids(roots: &[Self]) -> Vec<String> {
        let mut out = Vec::new();
        for root in roots {
            root.collect_branch_ids(&mut out);
        }
        out
    }

    #[must_use]
    pub fn filter_tree(roots: &[Self], query: &str) -> Vec<Self> {
        let terms: Vec<String> = query
            .split_whitespace()
            .map(|s| s.to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if terms.is_empty() {
            return roots.to_vec();
        }
        roots
            .iter()
            .filter_map(|node| node.filter_node(&terms, false))
            .collect()
    }

    fn filter_node(&self, terms: &[String], ancestor_matched: bool) -> Option<Self> {
        let branch_matches = ancestor_matched || {
            let hay = self.label.to_lowercase();
            terms.iter().all(|t| hay.contains(t))
        };
        let children: Vec<Self> = self
            .children
            .iter()
            .filter_map(|c| c.filter_node(terms, branch_matches))
            .collect();
        let leaves: Vec<LeagueTreeLeaf> = self
            .leaves
            .iter()
            .filter(|l| {
                branch_matches || {
                    let hay = format!(
                        "{} {} {} {}",
                        l.label, l.subtitle, l.full_title, l.search_keywords
                    )
                    .to_lowercase();
                    terms.iter().all(|t| hay.contains(t))
                }
            })
            .cloned()
            .collect();
        if children.is_empty() && leaves.is_empty() {
            None
        } else {
            Some(Self {
                id: self.id.clone(),
                label: self.label.clone(),
                priority: self.priority,
                children,
                leaves,
            })
        }
    }
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let (mut i, mut j) = (0usize, 0usize);
    while i < ab.len() && j < bb.len() {
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let i0 = i;
            let j0 = j;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let na: u64 = a[i0..i].parse().unwrap_or(0);
            let nb: u64 = b[j0..j].parse().unwrap_or(0);
            let ord = na.cmp(&nb).then_with(|| (i - i0).cmp(&(j - j0)));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        } else {
            let ca = (ab[i] as char).to_ascii_lowercase();
            let cb = (bb[j] as char).to_ascii_lowercase();
            let ord = ca.cmp(&cb).then_with(|| ab[i].cmp(&bb[j]));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            i += 1;
            j += 1;
        }
    }
    ab.len().cmp(&bb.len())
}

fn strip_ligamanager_code(raw: &str) -> (Option<u32>, String) {
    let trimmed = raw.trim().trim_matches(|c| c == '[' || c == ']').trim();
    let digits_len = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if digits_len >= 3 {
        let code = trimmed[..digits_len].parse::<u32>().ok();
        let rest = trimmed[digits_len..]
            .trim_start_matches(|c: char| c.is_whitespace() || c == '-' || c == ':')
            .trim();
        let clean = if rest.is_empty() {
            trimmed.to_string()
        } else {
            rest.to_string()
        };
        return (code, clean);
    }
    (None, trimmed.to_string())
}

fn ligamanager_bsb_tier(name: &str) -> (&'static str, i32) {
    let lower = name.to_ascii_lowercase();
    if lower.contains("bundesliga") {
        ("Bundesliga", 5)
    } else if lower.contains("oberliga") {
        ("Oberliga", 10)
    } else if lower.contains("regionalliga") {
        ("Regionalliga", 15)
    } else if lower.contains("landesliga") {
        ("Landesliga", 20)
    } else if lower.contains("frauen") || lower.contains("damen") {
        ("Frauen", 25)
    } else if lower.contains("jugend") || lower.starts_with("u1") || lower.starts_with("u2") {
        ("Jugend", 30)
    } else if lower.contains("pokal") {
        ("Pokal", 35)
    } else {
        ("Weitere Ligen", 40)
    }
}

fn bezirk_tier_from_league_name(name: &str) -> (&'static str, i32) {
    let lower = name.to_ascii_lowercase();
    if lower.contains("oberliga") {
        ("Oberliga", 5)
    } else if lower.contains("landesliga") {
        ("Landesliga", 10)
    } else if lower.contains("bezirksoberliga") || lower == "bol" {
        ("Bezirksoberliga", 15)
    } else if lower.contains("bezirksliga") {
        ("Bezirksliga", 20)
    } else if lower.contains("bezirksklasse") {
        ("Bezirksklasse", 25)
    } else if lower.contains("kreisliga") {
        ("Kreisliga", 30)
    } else if lower.contains("kreisklasse") {
        ("Kreisklasse", 35)
    } else if lower.contains("a-klasse") {
        ("A-Klasse", 40)
    } else if lower.contains("b-klasse") {
        ("B-Klasse", 45)
    } else if lower.contains("c-klasse") {
        ("C-Klasse", 50)
    } else if lower.contains("d-klasse") {
        ("D-Klasse", 55)
    } else if lower.contains("jugend") || lower.contains("u1") || lower.contains("u2") {
        ("Jugend", 60)
    } else if lower.contains("pokal") {
        ("Pokal", 65)
    } else {
        ("Sonstige Ligen", 70)
    }
}

fn known_bavarian_bezirk_name(bezirk_code: u32) -> &'static str {
    match bezirk_code {
        210 => "Mittelfranken",
        220 => "Niederbayern",
        230 => "München",
        240 => "Oberbayern",
        250 => "Oberfranken",
        260 => "Oberpfalz",
        270 => "Schwaben",
        280 => "Unterfranken",
        _ => "Bezirk",
    }
}

/// Extract a clean sibling stem + qualifier from a leaf label, e.g.
/// `Landesliga A` + `Landesliga B` -> stem `Landesliga`,
/// `2. Bundesliga Ost` + `2. Bundesliga West` -> stem `2. Bundesliga`,
/// `Kreisliga Nord 1` + `Kreisliga Nord 2` -> stem `Kreisliga Nord`.
fn split_sibling_stem(label: &str) -> Option<String> {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return None;
    }
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    if words.len() < 2 {
        return None;
    }
    let last = words[words.len() - 1]
        .trim_matches(|c: char| matches!(c, '(' | ')' | ',' | '.' | '-' | '–'));
    let lower_last = last.to_ascii_lowercase();
    let qualifier_word = |w: &str| -> bool {
        let wl = w.to_ascii_lowercase();
        matches!(
            wl.as_str(),
            "a" | "b"
                | "c"
                | "d"
                | "e"
                | "f"
                | "g"
                | "h"
                | "i"
                | "ii"
                | "iii"
                | "iv"
                | "v"
                | "vi"
                | "ost"
                | "west"
                | "nord"
                | "sued"
                | "süd"
                | "mitte"
                | "east"
                | "north"
                | "south"
                | "central"
                | "center"
                | "centre"
                | "nordost"
                | "nordwest"
                | "suedost"
                | "südost"
                | "suedwest"
                | "südwest"
        ) || (wl.len() <= 2 && wl.bytes().all(|b| b.is_ascii_digit()))
    };

    if qualifier_word(last) {
        // Check if previous word is `Gruppe` / `Staffel` / `Group` / `Pool` / `Div.` / `Zone`.
        if words.len() >= 3 {
            let prev = words[words.len() - 2]
                .trim_matches(|c: char| matches!(c, '.' | ':' | '-' | '('))
                .to_ascii_lowercase();
            if matches!(
                prev.as_str(),
                "gruppe"
                    | "gr"
                    | "group"
                    | "groupe"
                    | "grp"
                    | "staffel"
                    | "pool"
                    | "zone"
                    | "div"
                    | "division"
                    | "series"
                    | "serie"
                    | "poule"
            ) {
                let stem = words[..words.len() - 2].join(" ");
                if !stem.is_empty() {
                    return Some(stem);
                }
            }
        }
        let stem = words[..words.len() - 1].join(" ");
        if !stem.is_empty() {
            return Some(stem);
        }
    }
    let _ = lower_last;
    None
}

fn collapse_sibling_stems(node: &mut LeagueTreeNode) {
    for child in &mut node.children {
        collapse_sibling_stems(child);
    }
    node.leaves.sort_by(|a, b| natural_cmp(&a.label, &b.label));
    if node.leaves.len() < 2 {
        return;
    }
    let mut stem_groups: BTreeMap<String, Vec<LeagueTreeLeaf>> = BTreeMap::new();
    let mut ungrouped: Vec<LeagueTreeLeaf> = Vec::new();
    for leaf in std::mem::take(&mut node.leaves) {
        if let Some(stem) = split_sibling_stem(&leaf.label) {
            stem_groups.entry(stem).or_default().push(leaf);
        } else {
            ungrouped.push(leaf);
        }
    }
    let multi_group = stem_groups.len() > 1 || !ungrouped.is_empty();
    let node_lower = node.label.to_ascii_lowercase();
    for (stem, mut group) in stem_groups {
        let stem_lower = stem.to_ascii_lowercase();
        let redundant_single_stem =
            !multi_group && (stem_lower == node_lower || stem_lower.ends_with(&node_lower));
        if group.len() >= 2 && !redundant_single_stem {
            group.sort_by(|a, b| natural_cmp(&a.label, &b.label));
            let child_id = format!("{}/stem:{}", node.id, stem.to_ascii_lowercase());
            if let Some(existing) = node
                .children
                .iter_mut()
                .find(|c| c.label.eq_ignore_ascii_case(&stem))
            {
                existing.leaves.extend(group);
                existing
                    .leaves
                    .sort_by(|a, b| natural_cmp(&a.label, &b.label));
            } else {
                node.children.push(LeagueTreeNode {
                    id: child_id,
                    label: stem,
                    priority: 50,
                    children: Vec::new(),
                    leaves: group,
                });
            }
        } else {
            ungrouped.extend(group);
        }
    }
    ungrouped.sort_by(|a, b| natural_cmp(&a.label, &b.label));
    node.leaves = ungrouped;
    node.children.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| natural_cmp(&a.label, &b.label))
    });
}

fn promote_singleton_children(node: &mut LeagueTreeNode) {
    for child in &mut node.children {
        promote_singleton_children(child);
    }
    let mut kept = Vec::with_capacity(node.children.len());
    for mut child in std::mem::take(&mut node.children) {
        if child.children.is_empty() && child.leaves.len() == 1 {
            node.leaves.append(&mut child.leaves);
        } else {
            kept.push(child);
        }
    }
    node.children = kept;
    node.leaves.sort_by(|a, b| natural_cmp(&a.label, &b.label));
    node.children.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| natural_cmp(&a.label, &b.label))
    });
}

/// Build the clean, hierarchical LigaManager Bayern tree:
/// removes raw `[200 ...]` / `[210 ...]` numeric codes, groups statewide BSB
/// leagues cleanly (`Oberliga`, `Landesliga`, ...), and nests `Kreise` (`2X1..2X9`)
/// under their parent `Bezirk` (`2X0`).
#[must_use]
pub fn build_ligamanager_tree(leagues: &[LigaManagerLeague]) -> Vec<LeagueTreeNode> {
    let mut bsb_by_tier: BTreeMap<(i32, String), Vec<LigaManagerLeague>> = BTreeMap::new();
    let mut bezirke: BTreeMap<
        u32,
        (
            String,
            BTreeMap<Option<u32>, (String, Vec<LigaManagerLeague>)>,
        ),
    > = BTreeMap::new();
    let mut uncoded_districts: BTreeMap<String, Vec<LigaManagerLeague>> = BTreeMap::new();

    for l in leagues {
        let (code_opt, clean_district) = strip_ligamanager_code(&l.district);
        match code_opt {
            Some(200) => {
                let (tier, prio) = ligamanager_bsb_tier(&l.name);
                bsb_by_tier
                    .entry((prio, tier.to_string()))
                    .or_default()
                    .push(l.clone());
            }
            Some(code) if (210..=299).contains(&code) => {
                let bezirk_code = (code / 10) * 10;
                let entry = bezirke.entry(bezirk_code).or_insert_with(|| {
                    let b_name = if code == bezirk_code {
                        clean_district.clone()
                    } else {
                        known_bavarian_bezirk_name(bezirk_code).to_string()
                    };
                    (b_name, BTreeMap::new())
                });
                if code == bezirk_code && !clean_district.is_empty() {
                    entry.0 = clean_district.clone();
                }
                let sub_key = if code == bezirk_code {
                    None
                } else {
                    Some(code)
                };
                let sub_label = if code == bezirk_code {
                    "Bezirksebene".to_string()
                } else {
                    clean_district
                        .strip_prefix("Kreis ")
                        .unwrap_or(&clean_district)
                        .to_string()
                };
                let sub = entry
                    .1
                    .entry(sub_key)
                    .or_insert_with(|| (sub_label, Vec::new()));
                sub.1.push(l.clone());
            }
            _ => {
                let key = if clean_district.is_empty() {
                    "Bayerischer Schachbund".to_string()
                } else {
                    clean_district
                };
                uncoded_districts.entry(key).or_default().push(l.clone());
            }
        }
    }

    let make_leaf = |l: &LigaManagerLeague, sub: &str| LeagueTreeLeaf {
        id: format!("lm:{}", l.path_prefix),
        label: strip_season_from_title(&l.name),
        subtitle: sub.to_string(),
        full_title: l.name.clone(),
        search_keywords: l.teams_searchable.clone(),
        action: LeagueLeafAction::LigaManager {
            path_prefix: l.path_prefix.clone(),
        },
    };

    let mut roots: Vec<LeagueTreeNode> = Vec::new();
    for ((prio, tier), items) in bsb_by_tier {
        let mut node = LeagueTreeNode {
            id: format!("lm-bsb:{}", tier.to_ascii_lowercase()),
            label: tier.clone(),
            priority: prio,
            children: Vec::new(),
            leaves: items
                .iter()
                .map(|l| make_leaf(l, "Bayerischer Schachbund"))
                .collect(),
        };
        collapse_sibling_stems(&mut node);
        roots.push(node);
    }

    for (b_code, (b_name, sub_map)) in bezirke {
        let mut bezirk_node = LeagueTreeNode {
            id: format!("lm-bezirk:{b_code}"),
            label: b_name.clone(),
            priority: 100 + (b_code as i32),
            children: Vec::new(),
            leaves: Vec::new(),
        };
        for (sub_code_opt, (sub_label, items)) in sub_map {
            if sub_code_opt.is_none() {
                let mut tier_map: BTreeMap<(i32, String), Vec<LigaManagerLeague>> = BTreeMap::new();
                for l in items {
                    let (t, p) = bezirk_tier_from_league_name(&l.name);
                    tier_map.entry((p, t.to_string())).or_default().push(l);
                }
                for ((prio, t_label), t_items) in tier_map {
                    let mut tier_node = LeagueTreeNode {
                        id: format!("lm-bezirk:{b_code}:{}", t_label.to_ascii_lowercase()),
                        label: t_label,
                        priority: prio,
                        children: Vec::new(),
                        leaves: t_items.iter().map(|l| make_leaf(l, &b_name)).collect(),
                    };
                    collapse_sibling_stems(&mut tier_node);
                    if tier_node.children.is_empty() && tier_node.leaves.len() == 1 {
                        bezirk_node.leaves.extend(tier_node.leaves);
                    } else {
                        bezirk_node.children.push(tier_node);
                    }
                }
            } else {
                let mut k_node = LeagueTreeNode {
                    id: format!("lm-kreis:{}:{}", b_code, sub_code_opt.unwrap_or(0)),
                    label: format!("Kreis {sub_label}"),
                    priority: 80 + sub_code_opt.unwrap_or(0) as i32,
                    children: Vec::new(),
                    leaves: items.iter().map(|l| make_leaf(l, &sub_label)).collect(),
                };
                collapse_sibling_stems(&mut k_node);
                bezirk_node.children.push(k_node);
            }
        }
        bezirk_node.children.sort_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then_with(|| natural_cmp(&a.label, &b.label))
        });
        bezirk_node
            .leaves
            .sort_by(|a, b| natural_cmp(&a.label, &b.label));
        roots.push(bezirk_node);
    }

    for (d_name, items) in uncoded_districts {
        let mut node = LeagueTreeNode {
            id: format!("lm-dist:{}", d_name.to_ascii_lowercase()),
            label: d_name.clone(),
            priority: 500,
            children: Vec::new(),
            leaves: items.iter().map(|l| make_leaf(l, &d_name)).collect(),
        };
        collapse_sibling_stems(&mut node);
        roots.push(node);
    }

    roots.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| natural_cmp(&a.label, &b.label))
    });
    roots
}

/// Build hierarchical DSB Ergebnisdienst tree (1./2. Bundesliga, Frauen, Oberligen, Regional).
#[must_use]
pub fn build_dsb_tree(season_prefix: &str, leagues: &[DsbLeagueEntry]) -> Vec<LeagueTreeNode> {
    let mut groups: BTreeMap<(i32, &'static str), Vec<&DsbLeagueEntry>> = BTreeMap::new();
    for l in leagues {
        let lower = l.name.to_ascii_lowercase();
        let bucket = if lower.contains("frauen") && lower.contains("bundesliga") {
            (20, "Frauen-Bundesliga")
        } else if lower.contains("2.") && lower.contains("bundesliga") {
            (10, "2. Bundesliga")
        } else if lower.contains("bundesliga") {
            (5, "1. Bundesliga")
        } else if lower.contains("oberliga") {
            (30, "Oberligen")
        } else if lower.contains("landesliga")
            || lower.contains("verbandsliga")
            || lower.contains("regionalliga")
        {
            (40, "Regional- & Landesligen")
        } else {
            (50, "Pokal & Weitere")
        };
        groups.entry(bucket).or_default().push(l);
    }

    groups
        .into_iter()
        .map(|((prio, title), items)| {
            let mut node = LeagueTreeNode {
                id: format!("dsb:{}", title.to_ascii_lowercase()),
                label: title.to_string(),
                priority: prio,
                children: Vec::new(),
                leaves: items
                    .into_iter()
                    .map(|l| LeagueTreeLeaf {
                        id: format!("dsb:{season_prefix}:{}", l.code),
                        label: strip_season_from_title(&l.name),
                        subtitle: String::new(),
                        full_title: l.name.clone(),
                        search_keywords: l.code.clone(),
                        action: LeagueLeafAction::Dsb {
                            season_prefix: season_prefix.to_string(),
                            league_code: l.code.clone(),
                        },
                    })
                    .collect(),
            };
            collapse_sibling_stems(&mut node);
            node
        })
        .collect()
}

fn aut_bundesland_and_tier(title: &str) -> (Option<(&'static str, i32)>, (&'static str, i32)) {
    let lower = title.to_ascii_lowercase();
    let norm = deunicode::deunicode(title).to_ascii_lowercase();

    // National Austrian leagues check first
    if (norm.contains("1. bundesliga") || norm.contains("1.bundesliga"))
        && !norm.contains("frauen") && !norm.contains("damen") {
            return (None, ("1. Bundesliga", 5));
        }
    if (norm.contains("2. bundesliga") || norm.contains("2.bundesliga"))
        && !norm.contains("frauen") && !norm.contains("damen") {
            return (None, ("2. Bundesliga", 10));
        }
    if (norm.contains("frauen") || norm.contains("damen")) && norm.contains("bundesliga") {
        return (None, ("Frauenbundesliga", 15));
    }

    let bundesland = if norm.contains("wien") || norm.contains("wr.") || norm.contains("vienna") {
        Some(("Wien", 30))
    } else if norm.contains("niederosterreich")
        || norm.contains("no ")
        || norm.starts_with("no ")
        || norm.contains(" no-")
        || lower.contains("nö")
        || norm.contains("industrieviertel")
        || norm.contains("mostviertel")
        || norm.contains("waldviertel")
        || norm.contains("weinviertel")
    {
        Some(("Niederösterreich", 31))
    } else if norm.contains("burgenland") || norm.contains("bgld") {
        Some(("Burgenland", 32))
    } else if norm.contains("oberosterreich")
        || lower.contains("oö")
        || norm.contains(" oo ")
        || norm.contains("muhlviertel")
        || norm.contains("innviertel")
        || norm.contains("hausruck")
        || norm.contains("traunviertel")
    {
        Some(("Oberösterreich", 33))
    } else if norm.contains("salzburg")
        || norm.contains("sbg")
        || norm.contains("flachgau")
        || norm.contains("pongau")
        || norm.contains("pinzgau")
        || norm.contains("lungau")
    {
        Some(("Salzburg", 34))
    } else if norm.contains("tirol") || norm.contains("innsbruck") {
        Some(("Tirol", 35))
    } else if norm.contains("vorarlberg") || norm.contains("vbg") {
        Some(("Vorarlberg", 36))
    } else if norm.contains("steiermark")
        || norm.contains("stmk")
        || norm.contains("steirische")
        || norm.contains("graz")
    {
        Some(("Steiermark", 37))
    } else if norm.contains("karnten")
        || lower.contains("kärnten")
        || norm.contains("ktn")
        || norm.contains("klagenfurt")
        || norm.contains("villach")
    {
        Some(("Kärnten", 38))
    } else {
        None
    };

    let tier = if norm.contains("landesliga") || norm.contains("ll ") || norm.ends_with(" ll") {
        ("Landesliga", 10)
    } else if norm.contains("regionalliga") {
        ("Regionalliga", 15)
    } else if norm.contains("oberliga") {
        ("Oberliga", 20)
    } else if norm.contains("unterliga") {
        ("Unterliga", 25)
    } else if norm.contains("stadtliga") {
        ("Stadtliga", 30)
    } else if norm.contains("gebietsliga") {
        ("Gebietsliga", 32)
    } else if norm.contains("bezirksliga") {
        ("Bezirksliga", 35)
    } else if norm.contains("kreisliga") {
        ("Kreisliga", 38)
    } else if norm.contains("1. klasse") || norm.contains("1.klasse") {
        ("1. Klasse", 40)
    } else if norm.contains("2. klasse") || norm.contains("2.klasse") {
        ("2. Klasse", 42)
    } else if norm.contains("3. klasse") || norm.contains("3.klasse") {
        ("3. Klasse", 44)
    } else if norm.contains("4. klasse") || norm.contains("4.klasse") {
        ("4. Klasse", 46)
    } else if norm.contains("jugend")
        || norm.contains("schuler")
        || norm.contains("u1")
        || norm.contains("u2")
        || norm.contains("nachwuchs")
    {
        ("Jugend", 60)
    } else if norm.contains("cup") || norm.contains("pokal") {
        ("Cup & Pokal", 70)
    } else if bundesland.is_none()
        && (norm.contains("staatsmeisterschaft")
            || norm.contains("oesb")
            || norm.contains("österreichische")
            || norm.contains("osterreichische")
            || norm.contains("bundes"))
    {
        ("Staatsmeisterschaft & Bundesebene", 18)
    } else if bundesland.is_some() {
        ("Weitere Landesbewerbe", 80)
    } else {
        ("Opens & Turniere", 90)
    };

    (bundesland, tier)
}

fn generic_tier_for_country(fed: &str, title: &str) -> (&'static str, i32) {
    let norm = deunicode::deunicode(title).to_ascii_lowercase();
    let fed_upper = fed.trim().to_ascii_uppercase();
    if fed_upper == "SUI" {
        if norm.contains("nationalliga a") || norm.contains("nla") {
            return ("Nationalliga A", 5);
        }
        if norm.contains("nationalliga b") || norm.contains("nlb") {
            return ("Nationalliga B", 10);
        }
        if norm.contains("1. liga") || norm.contains("1.liga") {
            return ("1. Liga", 15);
        }
        if norm.contains("2. liga") || norm.contains("2.liga") {
            return ("2. Liga", 20);
        }
        if norm.contains("3. liga") || norm.contains("3.liga") {
            return ("3. Liga", 25);
        }
        if norm.contains("sgm") || norm.contains("bundesliga") {
            return ("SGM (Gruppenmeisterschaft)", 28);
        }
    }
    if norm.contains("extraliga")
        || norm.contains("ekstraliga")
        || norm.contains("superliga")
        || norm.contains("superleague")
        || norm.contains("meesterklasse")
        || norm.contains("top 16")
        || norm.contains("top16")
        || norm.contains("elitserien")
        || norm.contains("eliteserien")
        || norm.contains("premijer")
        || norm.contains("1. bundesliga")
        || norm.contains("division 1")
        || norm.contains("div. 1")
        || norm.contains("division a")
        || norm.contains("nationale 1")
        || norm.contains("serie a")
        || norm.contains("premier")
    {
        return ("Top Division", 5);
    }
    if norm.contains("2. bundesliga")
        || norm.contains("1. liga")
        || norm.contains("i liga")
        || norm.contains("i. liga")
        || norm.contains("prva liga")
        || norm.contains("nationale 2")
        || norm.contains("1e klasse")
        || norm.contains("division 2")
        || norm.contains("div. 2")
        || norm.contains("division b")
        || norm.contains("serie b")
    {
        return ("2nd Division", 15);
    }
    if norm.contains("2. liga")
        || norm.contains("ii liga")
        || norm.contains("ii. liga")
        || norm.contains("druga liga")
        || norm.contains("oberliga")
        || norm.contains("nationale 3")
        || norm.contains("2e klasse")
        || norm.contains("division 3")
        || norm.contains("div. 3")
    {
        return ("3rd Division & Regional", 25);
    }
    if norm.contains("women")
        || norm.contains("frauen")
        || norm.contains("damen")
        || norm.contains("feminin")
        || norm.contains("femenin")
        || norm.contains("kobiety")
    {
        return ("Women", 35);
    }
    if norm.contains("junior")
        || norm.contains("youth")
        || norm.contains("jugend")
        || norm.contains("u1")
        || norm.contains("u2")
        || norm.contains("cadets")
    {
        return ("Youth & Junior", 45);
    }
    if norm.contains("cup")
        || norm.contains("pokal")
        || norm.contains("copa")
        || norm.contains("coupe")
    {
        return ("Cup", 55);
    }
    if norm.contains("championship")
        || norm.contains("meisterschaft")
        || norm.contains("campeonato")
        || norm.contains("mistrzostwa")
        || norm.contains("championnat")
    {
        return ("Championships", 60);
    }
    ("Leagues & Opens", 80)
}

fn make_cr_leaf(t: &ChessResultsTournament) -> LeagueTreeLeaf {
    let clean = strip_season_from_title(&t.title);
    let mut parts = Vec::new();
    if !t.start_date.is_empty() {
        parts.push(t.start_date.clone());
    }
    if !t.last_update.is_empty() {
        parts.push(format!("upd {}", t.last_update));
    }
    LeagueTreeLeaf {
        id: format!("cr:{}", t.tnr),
        label: clean,
        subtitle: parts.join(" · "),
        full_title: t.title.clone(),
        search_keywords: format!("{} {}", t.fed, t.tnr),
        action: LeagueLeafAction::ChessResults {
            bulk_pgn_url: t.bulk_pgn_url.clone(),
            tnr: t.tnr.clone(),
        },
    }
}

/// Build a hierarchical league tree for any Chess-Results federation.
/// Austria (`AUT`) gets national tiers (`1. Bundesliga`, `2. Bundesliga -> Ost/Mitte/West`,
/// `Frauenbundesliga`, `Staatsmeisterschaft`) plus all 9 `Bundesländer` subdivided into
/// inner tiers & sibling stems (e.g. `Landesliga -> Landesliga A & B`); all other
/// countries receive national-tier classification plus sibling-stem auto-grouping.
#[must_use]
pub fn build_chess_results_tree(
    fed: &str,
    items: &[ChessResultsTournament],
) -> Vec<LeagueTreeNode> {
    let fed_upper = fed.trim().to_ascii_uppercase();
    if fed_upper == "AUT" {
        let mut national: BTreeMap<(i32, &'static str), Vec<&ChessResultsTournament>> =
            BTreeMap::new();
        let mut by_land: BTreeMap<
            (i32, &'static str),
            BTreeMap<(i32, &'static str), Vec<&ChessResultsTournament>>,
        > = BTreeMap::new();

        for item in items {
            let (land_opt, (tier_label, tier_prio)) = aut_bundesland_and_tier(&item.title);
            if let Some((land_name, land_prio)) = land_opt {
                by_land
                    .entry((land_prio, land_name))
                    .or_default()
                    .entry((tier_prio, tier_label))
                    .or_default()
                    .push(item);
            } else {
                national
                    .entry((tier_prio, tier_label))
                    .or_default()
                    .push(item);
            }
        }

        let mut roots = Vec::new();
        for ((prio, label), list) in national {
            let mut node = LeagueTreeNode {
                id: format!("aut-nat:{}", label.to_ascii_lowercase()),
                label: label.to_string(),
                priority: prio,
                children: Vec::new(),
                leaves: list.into_iter().map(make_cr_leaf).collect(),
            };
            collapse_sibling_stems(&mut node);
            roots.push(node);
        }

        for ((land_prio, land_name), tier_map) in by_land {
            let mut land_node = LeagueTreeNode {
                id: format!("aut-bl:{}", land_name.to_ascii_lowercase()),
                label: land_name.to_string(),
                priority: land_prio,
                children: Vec::new(),
                leaves: Vec::new(),
            };
            for ((t_prio, t_label), list) in tier_map {
                let mut tier_node = LeagueTreeNode {
                    id: format!(
                        "aut-bl:{}:{}",
                        land_name.to_ascii_lowercase(),
                        t_label.to_ascii_lowercase()
                    ),
                    label: t_label.to_string(),
                    priority: t_prio,
                    children: Vec::new(),
                    leaves: list.into_iter().map(make_cr_leaf).collect(),
                };
                collapse_sibling_stems(&mut tier_node);
                land_node.children.push(tier_node);
            }
            promote_singleton_children(&mut land_node);
            roots.push(land_node);
        }
        roots.sort_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then_with(|| natural_cmp(&a.label, &b.label))
        });
        return roots;
    }

    let mut tiers: BTreeMap<(i32, &'static str), Vec<&ChessResultsTournament>> = BTreeMap::new();
    for item in items {
        let (tier_label, prio) = generic_tier_for_country(&fed_upper, &item.title);
        tiers.entry((prio, tier_label)).or_default().push(item);
    }

    tiers
        .into_iter()
        .map(|((prio, label), list)| {
            let mut node = LeagueTreeNode {
                id: format!("cr-tier:{fed_upper}:{}", label.to_ascii_lowercase()),
                label: label.to_string(),
                priority: prio,
                children: Vec::new(),
                leaves: list.into_iter().map(make_cr_leaf).collect(),
            };
            collapse_sibling_stems(&mut node);
            node
        })
        .collect()
}

/// Build a clean hierarchical tree for Lichess Broadcast tours, optionally filtered by season.
#[must_use]
pub fn build_broadcast_tree_for_season(
    tours: &[LichessBroadcastTour],
    season: LeagueSeason,
) -> Vec<LeagueTreeNode> {
    let target_start = season.effective_start_year();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let mut live_tours = Vec::new();
    let mut upcoming_tours = Vec::new();
    let mut completed = Vec::new();
    for tour in tours {
        if let Some(target_y) = target_start
            && let Some(LeagueSeason::Split(tour_y)) = tour.inferred_season()
            && tour_y != target_y
        {
            continue;
        }
        let is_live = tour.rounds.iter().any(|r| r.ongoing);
        let next_upcoming = tour
            .rounds
            .iter()
            .filter(|r| !r.ongoing && !r.finished)
            .find(|r| r.starts_at_ms.is_some() || r.starts_after_previous);
        let upcoming_hint = next_upcoming.and_then(|r| {
            crate::live::format_expected_start_compact(
                r.starts_at_ms,
                r.starts_after_previous,
                now_ms,
            )
            .map(|when| format!("⏱ {when}"))
        });
        let base_subtitle = match (&tour.location, &tour.info) {
            (Some(loc), Some(info)) => format!("{loc} · {info}"),
            (Some(loc), None) => loc.clone(),
            (None, Some(info)) => info.clone(),
            (None, None) => String::new(),
        };
        let subtitle = match (base_subtitle.is_empty(), upcoming_hint) {
            (true, Some(hint)) => hint,
            (false, Some(hint)) if !is_live => format!("{hint} · {base_subtitle}"),
            _ => base_subtitle,
        };
        let label = if target_start.is_none() {
            tour.name.clone()
        } else {
            strip_season_from_title(&tour.name)
        };
        let leaf = LeagueTreeLeaf {
            id: format!("bc:{}", tour.id),
            label,
            subtitle,
            full_title: tour.name.clone(),
            search_keywords: tour.location.clone().unwrap_or_default(),
            action: LeagueLeafAction::LichessBroadcast {
                tour_id: tour.id.clone(),
                all_pgn_url: tour.all_pgn_url.clone(),
            },
        };
        if is_live {
            live_tours.push(leaf);
        } else if next_upcoming.is_some() {
            upcoming_tours.push(leaf);
        } else {
            completed.push(leaf);
        }
    }
    let mut out = Vec::new();
    if !live_tours.is_empty() {
        out.push(LeagueTreeNode {
            id: "bc:live".to_string(),
            label: "Live now".to_string(),
            priority: 5,
            children: Vec::new(),
            leaves: live_tours,
        });
    }
    if !upcoming_tours.is_empty() {
        out.push(LeagueTreeNode {
            id: "bc:upcoming".to_string(),
            label: "Upcoming".to_string(),
            priority: 7,
            children: Vec::new(),
            leaves: upcoming_tours,
        });
    }
    if !completed.is_empty() {
        let mut node = LeagueTreeNode {
            id: "bc:tours".to_string(),
            label: "Broadcasts & Leagues".to_string(),
            priority: 10,
            children: Vec::new(),
            leaves: completed,
        };
        collapse_sibling_stems(&mut node);
        out.push(node);
    }
    out
}

/// Build a clean hierarchical tree for Lichess Broadcast tours (all seasons).
#[must_use]
pub fn build_broadcast_tree(tours: &[LichessBroadcastTour]) -> Vec<LeagueTreeNode> {
    build_broadcast_tree_for_season(tours, LeagueSeason::All)
}

/// Build a clean hierarchical tree for scanned regional HTML portal PGN links,
/// filtering 4NCL season links when a specific `LeagueSeason` is selected.
#[must_use]
pub fn build_portal_tree_for_season(
    links: &[DiscoveredPgnLink],
    season: LeagueSeason,
) -> Vec<LeagueTreeNode> {
    let target_start = season.effective_start_year();
    let has_season_tags = links
        .iter()
        .any(|l| detect_split_season_in_text(&l.source_label).is_some());
    let mut groups: BTreeMap<String, Vec<LeagueTreeLeaf>> = BTreeMap::new();
    for link in links {
        if has_season_tags
            && let Some(target_y) = target_start
            && let Some(link_y) = detect_split_season_in_text(&link.source_label)
            && link_y != target_y
        {
            continue;
        }
        let cat = if link.source_label.trim().is_empty() {
            "PGN Links".to_string()
        } else if has_season_tags && detect_split_season_in_text(&link.source_label).is_some() {
            if target_start.is_some() {
                "4NCL Divisions".to_string()
            } else {
                format!("Season {}", link.source_label)
            }
        } else {
            link.source_label.clone()
        };
        let label = if target_start.is_none() && has_season_tags {
            link.title.clone()
        } else {
            strip_season_from_title(&link.title)
        };
        groups.entry(cat).or_default().push(LeagueTreeLeaf {
            id: format!("portal:{}", link.pgn_url),
            label,
            subtitle: if has_season_tags {
                String::new()
            } else {
                link.source_label.clone()
            },
            full_title: link.title.clone(),
            search_keywords: link.pgn_url.clone(),
            action: LeagueLeafAction::PortalLink {
                pgn_url: link.pgn_url.clone(),
                initial_round: link.initial_round,
            },
        });
    }
    groups
        .into_iter()
        .map(|(label, leaves)| {
            let mut node = LeagueTreeNode {
                id: format!("portal-cat:{}", label.to_ascii_lowercase()),
                label,
                priority: 10,
                children: Vec::new(),
                leaves,
            };
            if !has_season_tags {
                collapse_sibling_stems(&mut node);
            }
            node
        })
        .collect()
}

/// Build a clean hierarchical tree for scanned regional HTML portal PGN links.
#[must_use]
pub fn build_portal_tree(links: &[DiscoveredPgnLink]) -> Vec<LeagueTreeNode> {
    build_portal_tree_for_season(links, LeagueSeason::All)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_LM_DIR: &str = r#"<!DOCTYPE html>
<html><head>
<link rel="canonical" href="https://ligamanager.schachbund-bayern.de/2026-2027/gesamt">
</head><body>
<a href="/2026-2027/gesamt">2026/2027</a>
<a href="/2025-2026/gesamt">2025/2026</a>
<div class="liga-card">
  <h2 class="card-title"><a href="/bsb/2026-2027/uebersicht">200 Bayerischer Schachbund e.V.</a></h2>
  <table>
    <tr class="gesamt-league-row" data-league="oberliga" data-team="sc erlangen 1 sk passau 1 fc bayern münchen 2">
      <td><a href="/bsb/2026-2027/oberliga-2571/spielplan">Oberliga</a></td>
    </tr>
  </table>
</div>
<div class="liga-card">
  <h2 class="card-title"><a href="/mfr/2026-2027/uebersicht">Mittelfranken</a></h2>
  <table>
    <tr class="gesamt-league-row" data-league="bezirksliga 1" data-team="sc uffenheim 1 sg fürth 3">
      <td><a href="/mfr/2026-2027/bezirksliga-1-2602/spielplan">Bezirksliga 1</a></td>
    </tr>
  </table>
</div>
</body></html>"#;

    const SAMPLE_LM_DL: &str = r#"<html><body>
<div class="liga-page-heading">
  <h1 class="h2 mb-1">Oberliga - Download</h1>
</div>
<a href="/bsb/2025-2026/oberliga-2486/partien/download/alle.pgn">Alle Partien herunterladen</a>
<ul>
  <li id="runde-1">
    <div><span class="fw-semibold">Runde 1</span><span>40 Partien</span></div>
    <a href="/bsb/2025-2026/oberliga-2486/partien/download/runde-1.pgn">PGN</a>
  </li>
  <li id="runde-2">
    <div><span class="fw-semibold">Runde 2</span><span>38 Partien</span></div>
    <a href="/bsb/2025-2026/oberliga-2486/partien/download/runde-2.pgn">PGN</a>
  </li>
</ul>
</body></html>"#;

    const SAMPLE_DSB_DIR: &str = r#"<html><body>
<h2>Bundesliga</h2>
<select name="auswahl_liga" id="auswahl_liga">
  <option value="bedh.php?liga=bl" selected="selected">Bundesliga</option>
  <option value="bedh.php?liga=olby">Oberliga Bayern</option>
</select>
<select name="auswahl_saison" id="auswahl_saison">
  <option value="./bedh.php?liga=bl" selected="selected">2026/27</option>
  <option value="./saison2025-26/bedh.php?liga=bl">2025/26</option>
</select>
<p><a href="./pgn/bl2627.pgn?v=1795114939">Download der Partien (PGN)</a> - letzte Änderung 19.11.26 20:02</p>
</body></html>"#;

    #[test]
    fn parses_ligamanager_directory_and_filters_by_club() {
        let dir = parse_ligamanager_directory(SAMPLE_LM_DIR);
        assert_eq!(dir.current_season, "2026-2027");
        assert_eq!(dir.seasons, vec!["2026-2027", "2025-2026"]);
        assert_eq!(dir.leagues.len(), 2);
        assert_eq!(dir.leagues[0].path_prefix, "/bsb/2026-2027/oberliga-2571");
        assert_eq!(dir.leagues[1].district, "Mittelfranken");

        let found = filter_ligamanager_leagues(&dir.leagues, "passau");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Oberliga");
    }

    #[test]
    fn parses_ligamanager_downloads_page() {
        let dl = parse_ligamanager_downloads(SAMPLE_LM_DL);
        assert_eq!(dl.title, "Oberliga");
        assert_eq!(dl.season, "2025-2026");
        assert_eq!(
            dl.all_pgn_url.as_deref(),
            Some(
                "https://ligamanager.schachbund-bayern.de/bsb/2025-2026/oberliga-2486/partien/download/alle.pgn"
            )
        );
        assert_eq!(dl.rounds.len(), 2);
        assert_eq!(dl.rounds[0].label, "Runde 1");
        assert_eq!(dl.rounds[0].games_hint.as_deref(), Some("40 Partien"));
    }

    #[test]
    fn parses_dsb_directory_and_relative_pgn_urls() {
        let dir = parse_dsb_directory(SAMPLE_DSB_DIR, "");
        assert_eq!(dir.seasons.len(), 2);
        assert_eq!(dir.seasons[0].prefix, "");
        assert_eq!(dir.seasons[1].prefix, "saison2025-26/");
        assert_eq!(dir.leagues.len(), 2);
        assert_eq!(dir.leagues[1].code, "olby");

        let pgn = parse_dsb_league_pgn(SAMPLE_DSB_DIR, "").unwrap();
        assert_eq!(
            pgn.pgn_url,
            "https://ergebnisdienst.schachbund.de/pgn/bl2627.pgn?v=1795114939"
        );
        assert!(pgn.last_modified.unwrap().contains("19.11.26"));

        let archive_url =
            resolve_dsb_relative_url("saison2025-26/", "../pgn/bl2526.pgn?v=1777241450");
        assert_eq!(
            archive_url,
            "https://ergebnisdienst.schachbund.de/pgn/bl2526.pgn?v=1777241450"
        );
    }

    #[test]
    fn resolves_pasted_league_urls() {
        assert_eq!(
            resolve_league_url(
                "https://ligamanager.schachbund-bayern.de/bsb/2026-2027/oberliga-2571/spielplan"
            )
            .unwrap(),
            ResolvedLeagueUrl::LigaManagerLeague {
                path_prefix: "/bsb/2026-2027/oberliga-2571".to_string()
            }
        );
        assert_eq!(
            resolve_league_url(
                "https://ergebnisdienst.schachbund.de/saison2025-26/bedh.php?liga=olby"
            )
            .unwrap(),
            ResolvedLeagueUrl::DsbLeague {
                season_prefix: "saison2025-26/".to_string(),
                league_code: "olby".to_string()
            }
        );
        assert!(matches!(
            resolve_league_url("https://ergebnisdienst.schachbund.de/pgn/bl2627.pgn").unwrap(),
            ResolvedLeagueUrl::DirectPgn {
                portal: Some(LeaguePortal::DsbErgebnisdienst),
                ..
            }
        ));
    }

    #[test]
    fn strips_bom_and_filters_by_player_or_team() {
        let mut pgn = vec![0xEF, 0xBB, 0xBF];
        pgn.extend_from_slice(
            r#"[Event "SK Passau 1-SF Augsburg 1"]
[White "Hinterreiter, Markus"]
[Black "Vuckovic, Zarko"]
[WhiteTeam "SK Passau 1"]
[BlackTeam "SF Augsburg 1"]
[Result "0-1"]

1. d4 d5 0-1

[Event "FC Bayern München 2-SC Erlangen 1"]
[White "Mustermann, Max"]
[Black "Beispiel, Erika"]
[WhiteTeam "FC Bayern München 2"]
[BlackTeam "SC Erlangen 1"]
[Result "1-0"]

1. e4 e5 1-0
"#
            .as_bytes(),
        );
        let filtered = parse_league_pgn_bytes(&pgn, "Passau").unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].white(), "Hinterreiter, Markus");

        let by_multi_name = parse_league_pgn_bytes(&pgn, "Mustermann; Vuckovic").unwrap();
        assert_eq!(by_multi_name.len(), 2);
    }
}

#[cfg(test)]
mod provider_portal_tests {
    use super::*;

    #[test]
    fn catalog_filters_regional_and_international_providers() {
        let all = filter_providers("");
        assert_eq!(
            all.iter().find(|p| p.country_code == "GER").map(|p| p.id),
            Some("dsb-ergebnisdienst"),
            "Germany should lead with national DSB Ergebnisdienst, not regional Bavaria"
        );
        assert!(all.iter().any(|p| p.id == "ligamanager-bayern"));
        assert!(all.iter().any(|p| p.id == "dsb-ergebnisdienst"));
        assert!(all.iter().any(|p| p.id == "lichess-broadcasts"));
        assert!(all.iter().any(|p| p.id == "custom-url"));

        let bsb = filter_providers("bayern bsb");
        assert_eq!(bsb.len(), 1);
        assert_eq!(bsb[0].id, "ligamanager-bayern");

        let bundesliga = filter_providers("bundesliga");
        assert!(bundesliga.iter().any(|p| p.id == "dsb-ergebnisdienst"));

        let austria = filter_providers("austria");
        assert!(austria.iter().any(|p| p.id == "chess-results-aut"));
        assert!(!all.iter().any(|p| p.url.contains("chess.at")));

        // Countries with no published league PGNs must not clutter the catalog.
        for empty_cc in ["BEL", "SCO", "WLS", "IRL", "LIE", "LUX", "FIN"] {
            assert!(
                !all.iter().any(|p| p.country_code == empty_cc),
                "unexpected country without PGN leagues: {empty_cc}"
            );
        }

        let countries: BTreeSet<&str> = all
            .iter()
            .filter(|p| !p.country_code.is_empty())
            .map(|p| p.country_code)
            .collect();
        assert!(
            countries.len() >= 25,
            "expected >= 25 verified country federations, got {}",
            countries.len()
        );
    }

    #[test]
    fn season_helper_strips_years_filters_tournaments_and_computes_bounds() {
        let cur = current_split_season_start_year();
        assert!(cur >= 2024);
        let past = LeagueSeason::Split(2023);
        assert_eq!(past.label(), "2023/24");
        assert_eq!(past.ligamanager_slug().as_deref(), Some("2023-2024"));
        assert_eq!(
            past.cr_date_bounds(),
            Some(("2023-07-01".to_string(), "2024-08-31".to_string()))
        );
        assert!(past.matches_tournament("2023/10/14", "2024/03/22", "1. Bundesliga 2023/2024"));
        assert!(!past.matches_tournament("2025/10/14", "2026/03/22", "1. Bundesliga 2025/2026"));

        assert_eq!(
            strip_season_from_title("1. BUNDESLIGA AUT 2026/2027"),
            "1. BUNDESLIGA AUT"
        );
        assert_eq!(
            strip_season_from_title("Oberliga Saison 2025/26"),
            "Oberliga"
        );
        assert_eq!(
            LeagueSeason::from_storage_key(&LeagueSeason::Split(2024).storage_key()),
            LeagueSeason::Split(2024)
        );
    }

    #[test]
    fn austria_tree_groups_national_bundesliga_and_all_bundeslaender_hierarchically() {
        let cr_item = |tnr: &str, title: &str| ChessResultsTournament {
            tnr: tnr.to_string(),
            title: title.to_string(),
            fed: "AUT".to_string(),
            last_update: "1d".to_string(),
            start_date: "2025/10/01".to_string(),
            end_date: "2026/04/01".to_string(),
            bulk_pgn_url: format!(
                "brett-cr-post:https://s1.chess-results.com/PartieSuche.aspx?lan=1&art=4&tnr={tnr}"
            ),
        };
        let items = vec![
            cr_item("1", "1. Bundesliga AUT 2025/2026"),
            cr_item("2", "2. Bundesliga Ost 2025/2026"),
            cr_item("3", "2. Bundesliga Mitte 2025/2026"),
            cr_item("4", "2. Bundesliga West 2025/2026"),
            cr_item("5", "Wiener Landesliga A 2025/2026"),
            cr_item("6", "Wiener Landesliga B 2025/2026"),
            cr_item("7", "Wiener 1. Klasse A 2025/2026"),
            cr_item("8", "NÖ Landesliga 2025/2026"),
            cr_item("9", "Steirische Landesliga 2025/2026"),
        ];
        let tree = build_chess_results_tree("AUT", &items);
        let top_labels: Vec<&str> = tree.iter().map(|n| n.label.as_str()).collect();
        assert!(top_labels.contains(&"1. Bundesliga"));
        assert!(top_labels.contains(&"2. Bundesliga"));
        assert!(top_labels.contains(&"Wien"));
        assert!(top_labels.contains(&"Niederösterreich"));
        assert!(top_labels.contains(&"Steiermark"));

        let bl2 = tree.iter().find(|n| n.label == "2. Bundesliga").unwrap();
        assert_eq!(bl2.leaf_count(), 3);

        let wien = tree.iter().find(|n| n.label == "Wien").unwrap();
        let ll = wien
            .children
            .iter()
            .find(|n| n.label == "Landesliga")
            .unwrap();
        assert_eq!(ll.leaves.len(), 2);
        let mut branch_ids = Vec::new();
        wien.collect_branch_ids(&mut branch_ids);
        assert!(branch_ids.contains(&wien.id));
        assert!(branch_ids.contains(&ll.id));
    }

    #[test]
    fn ligamanager_tree_strips_numeric_codes_and_nests_kreise_under_bezirke() {
        let lm_items = vec![
            LigaManagerLeague {
                district: "200 Bayerischer Schachbund e.V.".to_string(),
                name: "Oberliga".to_string(),
                path_prefix: "/bsb/2025-2026/oberliga".to_string(),
                teams_searchable: "SC Erlangen 1 SK Passau 1".to_string(),
            },
            LigaManagerLeague {
                district: "210 Mittelfranken".to_string(),
                name: "Bezirksliga 1".to_string(),
                path_prefix: "/mfr/2025-2026/bl1".to_string(),
                teams_searchable: String::new(),
            },
            LigaManagerLeague {
                district: "211 Kreis Mittelfranken-Nord".to_string(),
                name: "Kreisliga A".to_string(),
                path_prefix: "/mfrn/2025-2026/kla".to_string(),
                teams_searchable: String::new(),
            },
        ];
        let tree = build_ligamanager_tree(&lm_items);
        let oberliga = tree
            .iter()
            .find(|n| n.label == "Oberliga")
            .expect("clean Oberliga node");
        assert_eq!(oberliga.leaves[0].label, "Oberliga");
        assert!(!tree.iter().any(|n| n.label.contains("200")));
        let mfr = tree
            .iter()
            .find(|n| n.label == "Mittelfranken")
            .expect("clean Mittelfranken");
        assert!(
            mfr.children
                .iter()
                .any(|c| c.label.contains("Mittelfranken-Nord"))
        );
        let by_club = LeagueTreeNode::filter_tree(&tree, "Erlangen");
        assert_eq!(by_club.len(), 1);
        assert_eq!(by_club[0].label, "Oberliga");
    }

    #[test]
    fn non_dach_countries_group_tiers_and_collapse_sibling_stems() {
        let cr = |tnr: &str, fed: &str, title: &str| ChessResultsTournament {
            tnr: tnr.to_string(),
            title: title.to_string(),
            fed: fed.to_string(),
            last_update: String::new(),
            start_date: "2025/10/01".to_string(),
            end_date: "2026/05/01".to_string(),
            bulk_pgn_url: format!(
                "brett-cr-post:https://s1.chess-results.com/PartieSuche.aspx?lan=1&art=4&tnr={tnr}"
            ),
        };
        let sui = build_chess_results_tree(
            "SUI",
            &[
                cr("10", "SUI", "SMM Nationalliga A 2025"),
                cr("11", "SUI", "SMM Nationalliga B Ost 2025"),
                cr("12", "SUI", "SMM Nationalliga B West 2025"),
            ],
        );
        assert!(sui.iter().any(|n| n.label == "Nationalliga A"));
        let nlb = sui.iter().find(|n| n.label == "Nationalliga B").unwrap();
        assert_eq!(nlb.leaf_count(), 2);

        let fra = build_chess_results_tree(
            "FRA",
            &[
                cr("20", "FRA", "Nationale 1 Groupe A 2025/2026"),
                cr("21", "FRA", "Nationale 1 Groupe B 2025/2026"),
            ],
        );
        let top = fra.iter().find(|n| n.label == "Top Division").unwrap();
        assert_eq!(top.children.len(), 1);
        assert_eq!(top.children[0].label, "Nationale 1");
        assert_eq!(top.children[0].leaves.len(), 2);
    }

    #[test]
    fn decodes_numeric_html_entities_and_parses_cr_directory_rows() {
        assert_eq!(
            decode_entities("P&#345;ebor &amp; Dr&#382;avna &#8211; Test &#x2013; ok"),
            "Přebor & Državna – Test – ok"
        );
        let sample = r#"
        <table>
          <tr class="CRg1">
            <td>1</td>
            <td><a href="tnr1404438.aspx?lan=1">1. BUNDESLIGA AUT 2026/2027</a></td>
            <td>AUT</td><td></td><td>41 Minutes</td><td>2026/11/25</td><td>2027/03/14</td>
          </tr>
          <tr class="CRg2">
            <td>2</td>
            <td><a href="https://s1.chess-results.com/tnr1410724.aspx?lan=1">2. BUNDESLIGA WEST AUT 2026/2027</a></td>
            <td>AUT</td><td></td><td>4 Days</td><td>2026/10/16</td><td>2027/04/11</td>
          </tr>
        </table>
        "#;
        let parsed = parse_chess_results_search_results(
            sample,
            "https://s1.chess-results.com/TurnierSuche.aspx?lan=1",
        );
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].tnr, "1404438");
        assert_eq!(parsed[0].fed, "AUT");
        assert_eq!(
            parsed[0].bulk_pgn_url,
            "brett-cr-post:https://s1.chess-results.com/PartieSuche.aspx?lan=1&art=4&tnr=1404438"
        );
        assert_eq!(parsed[1].tnr, "1410724");

        assert_eq!(
            parse_cr_default_query(Some("AUT:team")),
            (
                "AUT".to_string(),
                ChessResultsTournamentType::TeamRoundRobin
            )
        );
        assert_eq!(
            parse_cr_default_query(Some("-:all")),
            ("-".to_string(), ChessResultsTournamentType::All)
        );
    }

    #[test]
    fn parses_lichess_broadcasts_ndjson_and_search_results() {
        let ndjson = concat!(
            r#"{"tour":{"id":"tour1111","name":"Tata Steel 2026","info":{"location":"Wijk aan Zee","format":"14-player RR","tc":"Classical"}},"rounds":[{"id":"rnd00001","name":"Round 1","ongoing":false,"finished":true},{"id":"rnd00002","name":"Round 2","ongoing":true,"finished":false}]}"#,
            "\n\n",
            r#"{"tour":{"id":"tour2222","name":"FIDE Candidates"},"rounds":[]}"#
        );
        let tours = parse_lichess_broadcasts_ndjson(ndjson);
        assert_eq!(tours.len(), 2);
        assert_eq!(tours[0].id, "tour1111");
        assert_eq!(tours[0].name, "Tata Steel 2026");
        assert_eq!(tours[0].location.as_deref(), Some("Wijk aan Zee"));
        assert_eq!(tours[0].info.as_deref(), Some("14-player RR · Classical"));
        assert_eq!(
            tours[0].all_pgn_url,
            "https://lichess.org/api/broadcast/tour1111.pgn"
        );
        assert_eq!(tours[0].rounds.len(), 2);
        assert_eq!(
            tours[0].rounds[0].pgn_url,
            "https://lichess.org/api/broadcast/round/rnd00001.pgn"
        );
        assert!(tours[0].rounds[0].finished);
        assert!(!tours[0].rounds[0].ongoing);
        assert!(tours[0].rounds[1].ongoing);
        assert_eq!(tours[1].name, "FIDE Candidates");

        let search_json = r#"{"currentPageResults":[{"tour":{"id":"srch1","name":"Bundesliga"},"rounds":[{"id":"srchr1","name":"Runde 1"}]}]}"#;
        let search_tours = parse_lichess_broadcasts_ndjson(search_json);
        assert_eq!(search_tours.len(), 1);
        assert_eq!(search_tours[0].rounds[0].name, "Runde 1");
    }

    #[test]
    fn resolves_urls_and_discovers_html_pgn_links() {
        assert_eq!(
            resolve_generic_url(
                "https://www.schachbund-nrw.de/liga/index.html",
                "pgn/r1.pgn"
            )
            .as_deref(),
            Some("https://www.schachbund-nrw.de/liga/pgn/r1.pgn")
        );
        assert_eq!(
            resolve_generic_url(
                "https://www.chess.at/turniere/open/",
                "../files/open.pgn?v=2"
            )
            .as_deref(),
            Some("https://www.chess.at/turniere/files/open.pgn?v=2")
        );
        assert_eq!(resolve_generic_url("https://example.org/", "#top"), None);
        assert_eq!(
            resolve_generic_url("https://example.org/", "javascript:void(0)"),
            None
        );

        let html = r#"
            <html><body>
                <a href="news.html">News</a>
                <a href="/downloads/oberliga_r1.pgn">Oberliga Round 1</a>
                <a href="/downloads/oberliga_r1.pgn">Duplicate link</a>
                <a href="files/all_games.pgn?dl=1">PGN</a>
                <a href="/export.php?format=pgn&id=7">Export Tournament</a>
                <a href="bulletin.pdf">Bulletin PDF</a>
            </body></html>
        "#;
        let links = discover_html_pgn_links(html, "https://www.example-chess.de/2026/table.html");
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].title, "Oberliga Round 1");
        assert_eq!(
            links[0].pgn_url,
            "https://www.example-chess.de/downloads/oberliga_r1.pgn"
        );
        assert_eq!(links[0].source_label, "www.example-chess.de");
        assert_eq!(links[1].title, "all_games.pgn");
        assert_eq!(
            links[1].pgn_url,
            "https://www.example-chess.de/2026/files/all_games.pgn?dl=1"
        );
        assert_eq!(links[2].title, "Export Tournament");
        assert_eq!(
            links[2].pgn_url,
            "https://www.example-chess.de/export.php?format=pgn&id=7"
        );
    }

    #[test]
    fn parses_chess_results_single_game_html_english_and_german() {
        let html_en = r#"
            <html><body>
            <p><b>Carlsen, Magnus</b> (2830) - <b>Caruana, Fabiano</b> (2805)<br>Candidates 2026, 15.04.2026</p>
            <a class="game0" href="javascript:c(0)">e4</a>
            <a class="game0" href="javascript:c(1)">e5</a>
            <a class="game0" href="javascript:c(2)">Nf3</a>
            <a class="game0" href="javascript:c(3)">Nc6</a>
            <p>1/2-1/2</p>
            </body></html>
        "#;
        let g_en = parse_chess_results_single_game_html(
            html_en,
            "https://s1.chess-results.com/PartieSuche.aspx?art=36&id=6716323",
        )
        .unwrap();
        assert_eq!(g_en.white(), "Carlsen, Magnus");
        assert_eq!(g_en.black(), "Caruana, Fabiano");
        assert_eq!(g_en.header("WhiteElo"), Some("2830"));
        assert_eq!(g_en.header("Date"), Some("2026.04.15"));
        assert_eq!(g_en.nodes.len(), 5);

        let html_de = r#"
            <html><body>
            <p><b>Mueller, Hans</b> (2150) - <b>Schmidt, Peter</b> (2090)<br>Oberliga Bayern, 01.03.2026</p>
            <a class="game0" href="javascript:c(0)">d4</a>
            <a class="game0" href="javascript:c(1)">d5</a>
            <a class="game0" href="javascript:c(2)">Lf4</a>
            <a class="game0" href="javascript:c(3)">Sf6</a>
            <p>1-0</p>
            </body></html>
        "#;
        let g_de = parse_chess_results_single_game_html(
            html_de,
            "https://s1.chess-results.com/PartieSuche.aspx?art=36&id=1",
        )
        .unwrap();
        assert_eq!(g_de.nodes.len(), 5);
        assert_eq!(g_de.result(), "1-0");
    }

    #[test]
    fn collects_chess_results_links_and_hidden_inputs() {
        let html = r#"
            <title>Chess-Results Server Chess-results.com - 2. BUNDESLIGA WEST AUT 2026/2027</title>
            <h2>2. BUNDESLIGA WEST AUT 2026/2027</h2>
            <input type="hidden" name="__VIEWSTATE" value="abc123&#038;xyz" />
            <input name="ctl00$P1$txt_dbkey" type="text" value="1410724" />
            <input type="submit" name="ctl00$P1$cb_DownLoadPGN" value="Download as PGN-File" />
            <a href="PartieSuche.aspx?art=36&id=6716323">Board 1</a>
        "#;
        assert_eq!(
            extract_hidden_input(html, "__VIEWSTATE").as_deref(),
            Some("abc123&xyz")
        );
        let (fields, btn_val) = collect_chess_results_form_inputs(html);
        assert!(
            fields
                .iter()
                .any(|(k, v)| k == "ctl00$P1$txt_dbkey" && v == "1410724")
        );
        assert_eq!(btn_val.as_deref(), Some("Download as PGN-File"));

        let links = collect_chess_results_page_links(
            html,
            "https://s1.chess-results.com/PartieSuche.aspx?art=4&tnr=1410724&lan=1",
            "s1.chess-results.com",
        );
        assert_eq!(links.len(), 1);
        assert!(links[0].pgn_url.starts_with(CHESS_RESULTS_POST_PREFIX));
        assert!(links[0].title.contains("2. BUNDESLIGA WEST AUT 2026/2027"));
    }

    #[test]
    fn parses_real_chess_results_6716323_fixture_with_moves_and_unclosed_fsize_tags() {
        let html = r#"<!DOCTYPE html><html><head>
        <title>Chess-Results.com - Partien</title></head><body>
        <a  href=partiesuche.aspx?lan=1&amp;art=36&amp;id=6716323&fsize=42>42<a>
        <a  href=partiesuche.aspx?lan=1&amp;art=36&amp;id=6716323&fsize=52>52<a>
        <p><b>Fedorovsky, Michael</b> (2347) - <b>Hinterreiter, Markus</b> (2205)<br>2. BUNDESLIGA WEST AUT 2026/2027, 22.11.2026</p>
        <p>
        <a class="game0" href="javascript:c(1)" id="l1">1.d4</a>
        <a class="game0" href="javascript:c(2)" id="l2">Nf6</a>
        <a class="game0" href="javascript:c(3)" id="l3">2.c4</a>
        <a class="game0" href="javascript:c(4)" id="l4">g6</a>
        <a class="game0" href="javascript:c(5)" id="l5">3.Nc3</a>
        <a class="game0" href="javascript:c(6)" id="l6">d5</a>
        <a class="game0" href="javascript:c(7)" id="l7">4.Nf3</a>
        <a class="game0" href="javascript:c(8)" id="l8">Bg7</a>
        <a class="game0" href="javascript:c(9)" id="l9">5.e3</a>
        <a class="game0" href="javascript:c(10)" id="l10">O-O</a>
        <a class="game0" href="javascript:c(11)" id="l11">6.Be2</a>
        <a class="game0" href="javascript:c(12)" id="l12">c5</a>
        </p>
        <p>1-0</p>
        </body></html>"#;

        let links = collect_chess_results_page_links(
            html,
            "https://s1.chess-results.com/PartieSuche.aspx?art=36&id=6716323&lan=1",
            "s1.chess-results.com",
        );
        assert_eq!(
            links.len(),
            1,
            "expected 1 deduped game link, got {links:?}"
        );
        assert!(links[0].title.contains("Fedorovsky, Michael"));
        assert!(links[0].title.contains("Hinterreiter, Markus"));
        assert!(!links[0].pgn_url.contains("fsize="));

        let g = parse_chess_results_single_game_html(html, &links[0].pgn_url).unwrap();
        assert_eq!(g.white(), "Fedorovsky, Michael");
        assert_eq!(g.black(), "Hinterreiter, Markus");
        assert_eq!(g.result(), "1-0");
        assert_eq!(g.header("Date"), Some("2026.11.22"));
        assert_eq!(g.mainline_len(), 12);
    }

    #[test]
    fn collects_single_bulk_link_from_tnr_round_and_overview_pages() {
        let html_rd5 = r#"
            <h2>2. BUNDESLIGA WEST AUT 2026/2027</h2>
            <h2>Board Pairings</h2>
            <a href="PartieSuche.aspx?lan=1&amp;id=50023&amp;tnr=1410724&amp;art=3">179 games available</a>
            <a href="PartieSuche.aspx?art=36&amp;id=6716308">PGN</a>
            <a href="PartieSuche.aspx?art=36&amp;id=6716309">PGN</a>
        "#;
        let rd5_links = collect_chess_results_page_links(
            html_rd5,
            "https://s1.chess-results.com/tnr1410724.aspx?lan=1&art=3&rd=5&SNode=S0",
            "s1.chess-results.com",
        );
        assert_eq!(rd5_links.len(), 1);
        assert_eq!(rd5_links[0].initial_round, Some(5));
        assert_eq!(
            rd5_links[0].pgn_url,
            "brett-cr-post:https://s1.chess-results.com/PartieSuche.aspx?lan=1&art=4&tnr=1410724"
        );
        assert!(
            rd5_links[0]
                .title
                .contains("2. BUNDESLIGA WEST AUT 2026/2027")
        );

        let html_art0 = r#"
            <h2>2. BUNDESLIGA WEST AUT 2026/2027</h2>
            <a href="PartieSuche.aspx?lan=1&amp;id=50023&amp;tnr=1410724&amp;art=3">179 games</a>
        "#;
        let art0_links = collect_chess_results_page_links(
            html_art0,
            "https://s3.chess-results.com/tnr1410724.aspx?lan=1&art=0&SNode=S0",
            "s3.chess-results.com",
        );
        assert_eq!(art0_links.len(), 1);
        assert_eq!(art0_links[0].initial_round, None);
        assert_eq!(
            art0_links[0].pgn_url,
            "brett-cr-post:https://s3.chess-results.com/PartieSuche.aspx?lan=1&art=4&tnr=1410724"
        );
    }

    #[test]
    fn roster_index_round_spec_and_filters_work() {
        let pgn = r#"[Event "SK Passau 1 - FC Bayern 2"]
[Round "1.1"]
[White "Doe, Jane"]
[Black "Miller, Max"]
[WhiteElo "2310"]
[BlackElo "2250"]
[WhiteTeam "SK Passau 1"]
[BlackTeam "FC Bayern 2"]
[Result "1-0"]

1. d4 d5 1-0

[Event "SK Passau 1 - SC Erlangen 1"]
[Round "3"]
[White "Doe, Jane"]
[Black "Weber, Paul"]
[WhiteElo "2320"]
[BlackElo "2400"]
[WhiteTeam "SK Passau 1"]
[BlackTeam "SC Erlangen 1"]
[Result "0-1"]

1. e4 c5 0-1

[Event "SC Erlangen 1 - FC Bayern 2"]
[Round "5.2"]
[White "Weber, Paul"]
[Black "Miller, Max"]
[WhiteTeam "SC Erlangen 1"]
[BlackTeam "FC Bayern 2"]
[Result "1/2-1/2"]

1. c4 e5 1/2-1/2
"#;
        let games = parse_pgn(pgn.as_bytes()).unwrap();
        let roster = build_league_roster_index(
            "https://example.org/alle.pgn".to_string(),
            "Oberliga".to_string(),
            games,
        );
        assert_eq!(roster.rounds, vec![1, 3, 5]);
        assert_eq!(roster.players.len(), 3);
        assert_eq!(roster.clubs.len(), 3);
        let doe = roster
            .players
            .iter()
            .find(|p| p.name == "Doe, Jane")
            .unwrap();
        assert_eq!(doe.elo, Some(2320));
        assert_eq!(doe.rounds, vec![1, 3]);

        assert_eq!(
            parse_round_spec("1-3, 5, 6")
                .into_iter()
                .collect::<Vec<_>>(),
            vec![1, 2, 3, 5, 6]
        );

        let mut sel_players = BTreeSet::new();
        sel_players.insert("Doe, Jane".to_string());
        let kept = filter_roster_games(&roster, &sel_players, &BTreeSet::new(), "", "1-2, 5");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].black(), "Miller, Max");

        let mut sel_clubs = BTreeSet::new();
        sel_clubs.insert("FC Bayern 2".to_string());
        let club_kept = filter_roster_games(&roster, &BTreeSet::new(), &sel_clubs, "", "5");
        assert_eq!(club_kept.len(), 1);
        assert_eq!(club_kept[0].white(), "Weber, Paul");

        let indices = filter_roster_game_indices(&roster, &BTreeSet::new(), &sel_clubs, "", "5");
        assert_eq!(indices, vec![2]);
    }

    #[test]
    fn international_league_catalog_entries_present() {
        let all = filter_providers("");
        for expected in [
            "4ncl-uk",
            "pgnmentor",
            "chess-results-aut",
            "chess-results-sui",
            "smm-switzerland",
            "top16-france",
            "meesterklasse-nl",
            "ceclub-spain",
            "cis-italy",
            "ekstraliga-poland",
            "extraliga-czech",
            "elitserien-sweden",
            "skakligaen-denmark",
            "eliteserien-norway",
            "chess-results-cro",
            "chess-results-slo",
        ] {
            let p = all
                .iter()
                .find(|p| p.id == expected)
                .unwrap_or_else(|| panic!("missing provider {expected}"));
            assert!(
                !p.country_name.is_empty(),
                "empty country_name on {expected}"
            );
        }
    }

    #[test]
    #[ignore = "live network smoke test"]
    fn live_chess_results_single_game_6716323() {
        let links = fetch_portal_pgn_links(
            "https://s1.chess-results.com/PartieSuche.aspx?art=36&id=6716323",
        )
        .expect("fetch id=6716323");
        assert_eq!(links.len(), 1, "expected 1 deduped link, got {links:?}");
        let (total, games) =
            download_and_parse_league_pgn(&links[0].pgn_url, "").expect("parse game");
        assert_eq!(total, 1);
        assert_eq!(games.len(), 1);
        let g = &games[0];
        println!(
            "live 6716323: {} vs {} · {} · {} plies",
            g.white(),
            g.black(),
            g.result(),
            g.mainline_len()
        );
        assert!(g.white().contains("Fedorovsky"));
        assert!(g.black().contains("Hinterreiter"));
        assert!(
            g.mainline_len() >= 30,
            "expected >=30 plies, got {}",
            g.mainline_len()
        );
    }

    #[test]
    #[ignore = "live network smoke test"]
    fn live_chess_results_tournament_1410724_rd5_and_art0() {
        let rd5 = fetch_portal_pgn_links(
            "https://s1.chess-results.com/tnr1410724.aspx?lan=1&art=3&rd=5&SNode=S0",
        )
        .expect("fetch rd=5");
        assert_eq!(
            rd5.len(),
            1,
            "expected single bulk link on rd=5, got {rd5:?}"
        );
        assert_eq!(rd5[0].initial_round, Some(5));

        let art0 = fetch_portal_pgn_links(
            "https://s3.chess-results.com/tnr1410724.aspx?lan=1&art=0&SNode=S0",
        )
        .expect("fetch art=0");
        assert_eq!(
            art0.len(),
            1,
            "expected single bulk link on art=0, got {art0:?}"
        );
        assert_eq!(art0[0].initial_round, None);

        let roster = fetch_league_roster_index(&art0[0].pgn_url, &art0[0].title)
            .expect("compile tnr1410724 roster");
        println!(
            "live tnr1410724: {} games, {} players, {} clubs, rounds {:?}",
            roster.games.len(),
            roster.players.len(),
            roster.clubs.len(),
            roster.rounds
        );
        assert!(
            roster.games.len() >= 100,
            "got {} games",
            roster.games.len()
        );
        assert!(
            roster.players.len() >= 50,
            "got {} players",
            roster.players.len()
        );
        assert!(roster.clubs.len() >= 8, "got {} clubs", roster.clubs.len());
        assert!(
            roster
                .players
                .iter()
                .any(|p| p.name.to_lowercase().contains("hinterreiter")),
            "expected Hinterreiter in tnr1410724 roster"
        );
        for g in &roster.games {
            let cat = crate::players::classify_game_category(g);
            assert_ne!(
                cat,
                crate::players::GameCategory::Correspondence,
                "unexpected Correspondence classification on OTB game {} - {} ({} / {})",
                g.white(),
                g.black(),
                g.event(),
                g.header("Site").unwrap_or("")
            );
        }
    }

    #[test]
    #[ignore = "live network smoke test"]
    fn live_providers_smoke_check() {
        let lm_dir = fetch_ligamanager_directory(None).expect("LigaManager directory");
        println!("LigaManager Bayern leagues: {}", lm_dir.leagues.len());
        assert!(!lm_dir.leagues.is_empty());
        let first_lm = &lm_dir.leagues[0];
        let dl = fetch_ligamanager_downloads(&first_lm.path_prefix).expect("LM downloads");
        println!(
            "LM first league: {} (all={:?}, rounds={})",
            dl.title,
            dl.all_pgn_url,
            dl.rounds.len()
        );
        let lm_url = dl
            .all_pgn_url
            .clone()
            .or_else(|| dl.rounds.first().map(|r| r.pgn_url.clone()))
            .expect("LM download URL");
        let lm_roster = fetch_league_roster_index(&lm_url, &dl.title).expect("LM roster");
        println!(
            "LM roster: {} games, {} players",
            lm_roster.games.len(),
            lm_roster.players.len()
        );
        assert!(!lm_roster.games.is_empty());

        let dsb_dir = fetch_dsb_directory("").expect("DSB directory");
        println!("DSB leagues: {}", dsb_dir.leagues.len());
        assert!(!dsb_dir.leagues.is_empty());
        let dsb_pgn = fetch_dsb_league_pgn("", "bl").expect("DSB Bundesliga PGN");
        println!("DSB bl PGN: {}", dsb_pgn.pgn_url);
        assert!(dsb_pgn.pgn_url.contains(".pgn"));
        let dsb_roster = fetch_league_roster_index(&dsb_pgn.pgn_url, &dsb_pgn.league_name)
            .expect("DSB bl roster");
        println!(
            "DSB bl roster: {} games, {} clubs",
            dsb_roster.games.len(),
            dsb_roster.clubs.len()
        );
        assert!(!dsb_roster.games.is_empty());

        let broadcasts = fetch_lichess_broadcasts(10, None).expect("Lichess broadcasts");
        println!("Lichess broadcasts loaded: {}", broadcasts.len());
        assert!(!broadcasts.is_empty());
        let first_tour = &broadcasts[0];
        let tour_url = first_tour
            .rounds
            .iter()
            .find(|r| r.finished || r.ongoing)
            .map(|r| r.pgn_url.as_str())
            .unwrap_or(first_tour.all_pgn_url.as_str());
        let (bc_total, bc_games) =
            download_and_parse_league_pgn(tour_url, "").expect("Lichess broadcast PGN");
        println!(
            "Lichess broadcast '{}': {} games parsed",
            first_tour.name,
            bc_games.len()
        );
        assert!(bc_total > 0);

        let aut_leagues = fetch_chess_results_tournaments(
            "AUT",
            ChessResultsTournamentType::TeamRoundRobin,
            true,
            "",
            "0",
        )
        .expect("AUT Chess-Results team leagues");
        println!(
            "Chess-Results AUT team leagues with PGN: {}",
            aut_leagues.len()
        );
        assert!(!aut_leagues.is_empty());
        if let Some(first_aut) = aut_leagues.first() {
            let aut_roster = fetch_league_roster_index(&first_aut.bulk_pgn_url, &first_aut.title)
                .expect("AUT Chess-Results roster");
            println!(
                "AUT '{}': {} games",
                first_aut.title,
                aut_roster.games.len()
            );
            assert!(!aut_roster.games.is_empty());
        }

        let ch_links = fetch_portal_pgn_links("https://www.swisschess.ch").expect("SwissChess");
        println!("SwissChess links: {}", ch_links.len());
        assert!(!ch_links.is_empty());

        let uk = fetch_portal_pgn_links("https://www.4ncl.co.uk/").expect("4NCL UK");
        println!("4NCL UK links: {} (first: {})", uk.len(), uk[0].pgn_url);
        assert!(!uk.is_empty());

        let mentor =
            fetch_portal_pgn_links("https://www.pgnmentor.com/files.html").expect("PGN Mentor");
        println!("PGN Mentor links: {}", mentor.len());
        assert!(mentor.len() >= 100);
        if let Some(sample_zip) = mentor.iter().find(|l| l.pgn_url.ends_with(".zip")) {
            let (m_total, _) =
                download_and_parse_league_pgn(&sample_zip.pgn_url, "").expect("PGN Mentor zip");
            println!(
                "PGN Mentor sample '{}': {} games",
                sample_zip.title, m_total
            );
            assert!(m_total > 0);
        }
    }

    #[test]
    fn parses_dsb_real_selected_option_and_strips_dsb_club_prefixes() {
        let html = r#"<html><body>
            <h2>Ligen: 2026/27</h2>
            <select name="auswahl_liga" id="auswahl_liga">
              <option value="bedh.php?liga=bl">Bundesliga</option>
              <option value="bedh.php?liga=olob" selected="selected">2. Oberliga Ost A</option>
            </select>
            <p><a href="./pgn/olob2627.pgn?v=1796224086">Download der Partien (PGN)</a> - letzte Änderung 02.12.26 16:08</p>
            <p>Ligen: Mannschaft</p>
        </body></html>"#;
        let pgn = parse_dsb_league_pgn(html, "").unwrap();
        assert_eq!(pgn.league_name, "2. Oberliga Ost A");
        assert_eq!(
            pgn.last_modified.as_deref(),
            Some("letzte Änderung 02.12.26 16:08")
        );

        let game_str = r#"[Event "OLOB 2627 SK Dessau 93 - SG 1871 Löberitz"]
[White "Mierins, Emils Janis"]
[Black "Becker, Michael"]
[Result "1-0"]

1. e4 c5 1-0

[Event "BL 2627 SC 1957 Bad Königshofen - OSG Baden-Baden"]
[White "A"]
[Black "B"]
[Result "1/2-1/2"]

1. d4 d5 1/2-1/2
"#;
        let games = parse_pgn(game_str.as_bytes()).unwrap();
        assert_eq!(
            extract_game_clubs(&games[0]),
            (
                Some("SK Dessau 93".to_string()),
                Some("SG 1871 Löberitz".to_string())
            )
        );
        assert_eq!(
            extract_game_clubs(&games[1]),
            (
                Some("SC 1957 Bad Königshofen".to_string()),
                Some("OSG Baden-Baden".to_string())
            )
        );
    }

    #[test]
    fn broadcast_season_filtering_separates_smm_and_meesterklasse_years() {
        let tours = vec![
            LichessBroadcastTour {
                id: "smm26".into(),
                name: "Swiss National League A 2026 (SMM NLA)".into(),
                location: None,
                info: None,
                dates: vec![1_773_576_900_000, 1_791_710_100_000], // Mar–Oct 2026
                all_pgn_url: "https://lichess.org/api/broadcast/smm26.pgn".into(),
                rounds: vec![],
            },
            LichessBroadcastTour {
                id: "smm23".into(),
                name: "SMM Nationalliga 2023 NLA".into(),
                location: None,
                info: None,
                dates: vec![1_681_641_000_000, 1_697_360_400_000], // Apr–Oct 2023
                all_pgn_url: "https://lichess.org/api/broadcast/smm23.pgn".into(),
                rounds: vec![],
            },
            LichessBroadcastTour {
                id: "nl26".into(),
                name: "Dutch Meesterklasse 2026-2027".into(),
                location: None,
                info: None,
                dates: vec![1_789_815_600_000, 1_807_959_600_000],
                all_pgn_url: "https://lichess.org/api/broadcast/nl26.pgn".into(),
                rounds: vec![],
            },
            LichessBroadcastTour {
                id: "nl25".into(),
                name: "Dutch Meesterklasse 2025/26".into(),
                location: None,
                info: None,
                dates: vec![1_758_366_000_000, 1_775_905_200_000],
                all_pgn_url: "https://lichess.org/api/broadcast/nl25.pgn".into(),
                rounds: vec![],
            },
        ];
        assert_eq!(tours[0].inferred_season(), Some(LeagueSeason::Split(2026)));
        assert_eq!(tours[1].inferred_season(), Some(LeagueSeason::Split(2023)));
        assert_eq!(tours[2].inferred_season(), Some(LeagueSeason::Split(2026)));
        assert_eq!(tours[3].inferred_season(), Some(LeagueSeason::Split(2025)));

        let tree_26 = build_broadcast_tree_for_season(&tours, LeagueSeason::Split(2026));
        let titles_26: Vec<&str> = tree_26
            .iter()
            .flat_map(|n| n.leaves.iter().map(|l| l.full_title.as_str()))
            .collect();
        assert_eq!(
            titles_26,
            vec![
                "Dutch Meesterklasse 2026-2027",
                "Swiss National League A 2026 (SMM NLA)",
            ]
        );

        let tree_all = build_broadcast_tree_for_season(&tours, LeagueSeason::All);
        let labels_all: Vec<&str> = tree_all
            .iter()
            .flat_map(|n| {
                n.leaves
                    .iter()
                    .chain(n.children.iter().flat_map(|c| c.leaves.iter()))
                    .map(|l| l.label.as_str())
            })
            .collect();
        assert!(labels_all.contains(&"Dutch Meesterklasse 2026-2027"));
        assert!(labels_all.contains(&"Dutch Meesterklasse 2025/26"));
    }

    #[test]
    fn parses_4ncl_pgn_archive_seasons_and_divisions() {
        let html = r#"<html><body>
            <a href="https://www.4ncl.co.uk/pgn/2627/otb/4NCLotb2627all.pgn">All</a>
            <a href="https://www.4ncl.co.uk/replay/2627/otb/div1.htm">Div 1</a>
            <a href="https://www.4ncl.co.uk/replay/2627/otb/div2.htm">Div 2</a>
            <a href="https://www.4ncl.co.uk/pgn/2526/otb/4NCLotb2526all.pgn">All 25/26</a>
            <a href="https://www.4ncl.co.uk/replay/2526/otb/div1.htm">Div 1</a>
        </body></html>"#;
        let links = parse_4ncl_pgn_archive(html, "https://4ncl.co.uk/pgn-replay.htm");
        assert!(
            links
                .iter()
                .any(|l| l.title.contains("All Divisions (2026/27)"))
        );
        assert!(links.iter().any(|l| {
            l.pgn_url == "brett-4ncl-div:https://www.4ncl.co.uk/pgn/2627/otb/4NCLotb2627all.pgn#4NCL Division One"
        }));
        let seasons = available_4ncl_seasons(&links);
        assert!(seasons.contains(&LeagueSeason::Split(2025)));
        assert!(seasons.contains(&LeagueSeason::All));

        let tree_25 = build_portal_tree_for_season(&links, LeagueSeason::Split(2025));
        assert_eq!(tree_25.len(), 1);
        assert!(
            tree_25[0]
                .leaves
                .iter()
                .all(|l| l.full_title.contains("2025/26"))
        );
    }

    #[test]
    fn clear_ephemeral_pgn_cache_removes_pgn_and_tmp_only() {
        let dir = league_cache_dir();
        let _ = fs::create_dir_all(&dir);
        let pgn_path = dir.join("test_ephemeral_cleanup.pgn");
        let tmp_path = dir.join("test_ephemeral.tmp.999");
        let json_path = dir.join("test_ephemeral_dir.json");
        fs::write(&pgn_path, b"[Event \"Test\"]\n1. e4 e5 *\n").unwrap();
        fs::write(&tmp_path, b"tmp").unwrap();
        fs::write(&json_path, b"{}").unwrap();
        clear_ephemeral_pgn_cache();
        assert!(!pgn_path.exists());
        assert!(!tmp_path.exists());
        assert!(json_path.exists());
        let _ = fs::remove_file(&json_path);
    }

    #[test]
    #[ignore = "live network catalog verification"]
    fn live_verify_league_catalog() {
        // 1. Germany DSB
        let dsb_dir = fetch_dsb_directory("").expect("DSB directory");
        assert!(!dsb_dir.leagues.is_empty());
        let dsb_pgn = fetch_dsb_league_pgn("", "olob").expect("DSB olob");
        assert_eq!(dsb_pgn.league_name, "2. Oberliga Ost A");
        let dsb_games =
            download_raw_league_games_cached(&dsb_pgn.pgn_url, None, true).expect("DSB PGN");
        assert!(!dsb_games.is_empty());
        println!(
            "VERIFIED DSB olob: {} ({} games)",
            dsb_pgn.league_name,
            dsb_games.len()
        );

        // 2. Germany LigaManager Bayern
        let lm_dir = fetch_ligamanager_directory(None).expect("LM directory");
        let ol = lm_dir
            .leagues
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case("Oberliga"))
            .expect("LM Oberliga");
        let lm_dl = fetch_ligamanager_downloads(&ol.path_prefix).expect("LM downloads");
        let lm_url = lm_dl.all_pgn_url.as_deref().unwrap();
        let lm_games = download_raw_league_games_cached(lm_url, None, true).expect("LM PGN");
        assert!(!lm_games.is_empty());
        println!("VERIFIED LigaManager Oberliga: {} games", lm_games.len());

        // 3. UK 4NCL archive + Division 1 filter
        let ncl =
            fetch_portal_pgn_links("https://4ncl.co.uk/pgn-replay.htm").expect("4NCL archive");
        assert!(
            ncl.len() >= 6,
            "expected >= 6 4NCL season/division links, got {}",
            ncl.len()
        );
        let div1 = ncl
            .iter()
            .find(|l| l.title.contains("Division 1") && l.source_label == "2026/27")
            .expect("4NCL Div 1 2026/27");
        let div1_games =
            download_raw_league_games_cached(&div1.pgn_url, None, true).expect("4NCL Div 1 PGN");
        assert!(!div1_games.is_empty());
        println!("VERIFIED 4NCL Div 1 (2026/27): {} games", div1_games.len());

        // 4. Lichess Broadcast national leagues
        for p in PROVIDER_CATALOG
            .iter()
            .filter(|p| p.kind == ProviderKind::LichessBroadcast && p.default_query.is_some())
        {
            let q = p.default_query.unwrap();
            let tours = fetch_lichess_broadcasts(30, Some(q)).unwrap_or_else(|e| {
                panic!("Lichess broadcast '{}' ({q}) failed: {e}", p.id);
            });
            assert!(
                !tours.is_empty(),
                "Lichess broadcast '{}' ({q}) returned 0 tours",
                p.id
            );
            println!(
                "VERIFIED Lichess '{}': {} tours (first: {})",
                p.id,
                tours.len(),
                tours[0].name
            );
        }

        // 5. Chess-Results country portals (spot-check every region)
        for p in PROVIDER_CATALOG.iter().filter(|p| {
            p.kind == ProviderKind::ChessResultsFederation && !p.country_code.is_empty()
        }) {
            let (fed, ttype) = parse_cr_default_query(p.default_query);
            let list = fetch_chess_results_tournaments_for_season(
                &fed,
                ttype,
                true,
                "",
                LeagueSeason::Current,
                "1",
                true,
            )
            .unwrap_or_else(|e| panic!("CR '{}' ({fed}) failed: {e}", p.id));
            println!(
                "CHECKED CR '{}' ({fed}): {} tournaments (sample: {:?})",
                p.id,
                list.len(),
                list.first().map(|t| &t.title)
            );
        }
        clear_ephemeral_pgn_cache();
    }

    #[test]
    fn canonicalizes_truncated_dsb_clubs_and_infers_alternating_board_colors() {
        let pgn = r#"[Event "BL 2627 SV Erkenschwick 1923 - FC St. Pauli"]
[Round "1.1"]
[White "Baidetskyi, Valentin"]
[Black "Erk, Player One"]
[Result "1/2-1/2"]

1. e4 e5 1/2-1/2

[Event "BL 2627 SV Erkenschwick 1923 - FC St. Pauli"]
[Round "1.2"]
[White "Erk, Player Two"]
[Black "Eljanov, Pavel"]
[Result "0-1"]

1. d4 d5 0-1

[Event "BL 2627 SC Viernheim - SV Erkenschwick 1"]
[Round "2.1"]
[White "Erk, Player One"]
[Black "Viern, Player One"]
[Result "1-0"]

1. c4 e5 1-0

[Event "BL 2627 SC Viernheim - SV Erkenschwick 1"]
[Round "2.2"]
[White "Viern, Player Two"]
[Black "Erk, Player Two"]
[Result "1-0"]

1. Nf3 Nf6 1-0

[Event "BL 2627 SV Werder Bremen - SV Erkenschwi"]
[Round "3.1"]
[White "Erk, Player One"]
[Black "Werder, Player One"]
[Result "0-1"]

1. e4 c5 0-1

[Event "BL 2627 SV Werder Bremen - SV Erkenschwi"]
[Round "3.2"]
[White "Werder, Player Two"]
[Black "Erk, Player Two"]
[Result "1/2-1/2"]

1. d4 Nf6 1/2-1/2

[Event "BL 2627 FC St. Pauli - SC Viernheim"]
[Round "3.1"]
[White "Viern, Player One"]
[Black "Baidetskyi, Valentin"]
[Result "1-0"]

1. e4 e5 1-0

[Event "BL 2627 SV Werder Bremen - FC St. Pauli"]
[Round "2.2"]
[White "Werder, Player Two"]
[Black "Eljanov, Pavel"]
[Result "1-0"]

1. e4 e5 1-0
"#;
        let games = parse_pgn(pgn.as_bytes()).unwrap();
        let roster = build_league_roster_index(
            "https://ergebnisdienst.schachbund.de/pgn/bl2627.pgn".to_string(),
            "Bundesliga".to_string(),
            games,
        );
        let club_names: Vec<&str> = roster.clubs.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            club_names,
            vec![
                "FC St. Pauli",
                "SC Viernheim",
                "SV Erkenschwick 1923",
                "SV Werder Bremen",
            ]
        );
        for p in &roster.players {
            assert_eq!(
                p.clubs.len(),
                1,
                "expected single club for {}, got {:?}",
                p.name,
                p.clubs
            );
        }
        let erk1 = roster
            .players
            .iter()
            .find(|p| p.name == "Erk, Player One")
            .unwrap();
        assert_eq!(erk1.clubs, vec!["SV Erkenschwick 1923"]);
        let erk2 = roster
            .players
            .iter()
            .find(|p| p.name == "Erk, Player Two")
            .unwrap();
        assert_eq!(erk2.clubs, vec!["SV Erkenschwick 1923"]);
        let baid = roster
            .players
            .iter()
            .find(|p| p.name == "Baidetskyi, Valentin")
            .unwrap();
        assert_eq!(baid.clubs, vec!["FC St. Pauli"]);

        let mut sel_clubs = BTreeSet::new();
        sel_clubs.insert("SV Erkenschwick 1923".to_string());
        let indices = filter_roster_game_indices(&roster, &BTreeSet::new(), &sel_clubs, "", "");
        assert_eq!(indices, vec![0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn infers_home_white_odd_board_rule_when_matches_use_that_convention() {
        let pgn = r#"[Event "Team A - Team B"]
[Round "1.1"]
[White "A1"]
[Black "B1"]
[Result "1-0"]

1. e4 e5 1-0

[Event "Team A - Team B"]
[Round "1.2"]
[White "B2"]
[Black "A2"]
[Result "0-1"]

1. e4 e5 0-1

[Event "Team B - Team C"]
[Round "2.1"]
[White "B1"]
[Black "C1"]
[Result "1-0"]

1. e4 e5 1-0

[Event "Team C - Team A"]
[Round "3.2"]
[White "A2"]
[Black "C2"]
[Result "1-0"]

1. e4 e5 1-0
"#;
        let games = parse_pgn(pgn.as_bytes()).unwrap();
        let roster = build_league_roster_index(
            "https://example.org/league.pgn".to_string(),
            "League".to_string(),
            games,
        );
        for p in &roster.players {
            assert_eq!(p.clubs.len(), 1, "{} had {:?}", p.name, p.clubs);
        }
        assert_eq!(
            roster
                .players
                .iter()
                .find(|p| p.name == "A1")
                .unwrap()
                .clubs,
            vec!["Team A"]
        );
        assert_eq!(
            roster
                .players
                .iter()
                .find(|p| p.name == "A2")
                .unwrap()
                .clubs,
            vec!["Team A"]
        );
        assert_eq!(
            roster
                .players
                .iter()
                .find(|p| p.name == "B2")
                .unwrap()
                .clubs,
            vec!["Team B"]
        );
    }
}
