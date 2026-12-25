//! Syzygy endgame tablebase integration: unauthenticated Lichess 7-piece API
//! probing, local `.rtbw`/`.rtbz` folder scanning for Stockfish `SyzygyPath`,
//! optimal defense selection, and built-in zero-download test positions.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::chess::{Chess, Position};

const USER_AGENT: &str = "Brett/0.3 (https://github.com/brett-chess/brett)";
const TABLEBASE_ENDPOINT: &str = "https://tablebase.lichess.ovh/standard";

/// Built-in classic endgame positions (≤ 5 pieces) so users can test
/// tablebases immediately without downloading multi-gigabyte Syzygy packs.
pub const TABLEBASE_TEST_POSITIONS: &[(&str, &str, &str)] = &[
    (
        "Lucena (KRP vs KR)",
        "1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1",
        "Winning rook endgame — build the bridge",
    ),
    (
        "Philidor (KR vs KRP)",
        "4k3/8/4P3/4K3/8/8/r7/5R2 b - - 0 1",
        "Drawing 6th-rank defense",
    ),
    (
        "Bishop + Knight Mate",
        "8/8/8/4k3/8/8/8/4KBN1 w - - 0 1",
        "Force the king into a corner matching the bishop",
    ),
    (
        "Queen vs Rook (KQ vs KR)",
        "8/8/8/3k4/8/3r4/8/3KQ3 w - - 0 1",
        "Winning 4-piece endgame",
    ),
];

/// Exact 5-value Syzygy WDL outcome from the side-to-move's perspective.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TablebaseWdl {
    Win,
    CursedWin,
    Draw,
    BlessedLoss,
    Loss,
}

impl TablebaseWdl {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Win => "WIN",
            Self::CursedWin => "WIN (50-move)",
            Self::Draw => "DRAW",
            Self::BlessedLoss => "LOSS (50-move)",
            Self::Loss => "LOSS",
        }
    }

    #[must_use]
    pub const fn short_code(self) -> &'static str {
        match self {
            Self::Win => "WIN",
            Self::CursedWin => "CWIN",
            Self::Draw => "DRAW",
            Self::BlessedLoss => "BLOSS",
            Self::Loss => "LOSS",
        }
    }

    /// Flip perspective between mover and opponent.
    #[must_use]
    pub const fn inverted(self) -> Self {
        match self {
            Self::Win => Self::Loss,
            Self::CursedWin => Self::BlessedLoss,
            Self::Draw => Self::Draw,
            Self::BlessedLoss => Self::CursedWin,
            Self::Loss => Self::Win,
        }
    }

    /// Parse a Lichess tablebase `category` string from the side-to-move's perspective.
    #[must_use]
    pub fn from_lichess_category(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "win" | "maybe-win" => Some(Self::Win),
            "cursed-win" => Some(Self::CursedWin),
            "draw" => Some(Self::Draw),
            "blessed-loss" => Some(Self::BlessedLoss),
            "loss" | "maybe-loss" => Some(Self::Loss),
            _ => None,
        }
    }

    /// Rank outcome quality for sorting moves (higher is better for the mover).
    #[must_use]
    pub const fn rank(self) -> i8 {
        match self {
            Self::Win => 2,
            Self::CursedWin => 1,
            Self::Draw => 0,
            Self::BlessedLoss => -1,
            Self::Loss => -2,
        }
    }
}

/// One legal move returned by the Syzygy tablebase probe.
/// `wdl` and `dtz`/`dtm` are normalized to the **mover's** perspective
/// (i.e. `Win` means playing this move wins for the current side to move).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablebaseMove {
    pub uci: String,
    pub san: String,
    pub wdl: TablebaseWdl,
    pub dtz: Option<i32>,
    pub dtm: Option<i32>,
    pub zeroing: bool,
    pub checkmate: bool,
    pub stalemate: bool,
}

/// Full Syzygy probe response for a position with ≤ 7 pieces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablebaseResult {
    pub fen: String,
    pub category: String,
    pub wdl: TablebaseWdl,
    pub dtz: Option<i32>,
    pub dtm: Option<i32>,
    pub moves: Vec<TablebaseMove>,
}

/// Summary of local `.rtbw`/`.rtbz` Syzygy files in a configured folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalSyzygySummary {
    pub path: PathBuf,
    pub rtbw_count: usize,
    pub rtbz_count: usize,
    pub max_pieces: u8,
}

impl LocalSyzygySummary {
    #[must_use]
    pub fn total_files(&self) -> usize {
        self.rtbw_count + self.rtbz_count
    }

    #[must_use]
    pub fn status_line(&self) -> String {
        if self.total_files() == 0 {
            "No .rtbw/.rtbz files found in this folder".to_string()
        } else if self.max_pieces >= 3 {
            format!(
                "{} file(s) ({} .rtbw, {} .rtbz) · up to {}-piece",
                self.total_files(),
                self.rtbw_count,
                self.rtbz_count,
                self.max_pieces
            )
        } else {
            format!(
                "{} file(s) ({} .rtbw, {} .rtbz)",
                self.total_files(),
                self.rtbw_count,
                self.rtbz_count
            )
        }
    }
}

/// Count total pieces on the board (including both kings).
#[must_use]
pub fn piece_count_from_pos(pos: &Chess) -> u32 {
    pos.board().occupied_mask().count_ones()
}

/// Minimal URL query encoding suitable for FEN strings (` ` -> `%20`, `/` -> `%2F`).
fn encode_query_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 16);
    for b in raw.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Parse a Lichess `/standard?fen=...` JSON response into [`TablebaseResult`].
///
/// Lichess reports the root `category` from the side-to-move's perspective,
/// whereas each child move's `category` (and signed `dtz`/`dtm`) is reported
/// from the **opponent's** perspective after playing that move. We invert child
/// moves here so callers always read mover-perspective outcomes.
pub fn parse_lichess_tablebase_json(fen: &str, body: &str) -> Result<TablebaseResult> {
    let val: Value = serde_json::from_str(body).context("parsing Lichess tablebase JSON")?;
    let category = val
        .get("category")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let Some(wdl) = TablebaseWdl::from_lichess_category(&category) else {
        bail!("Tablebase returned unknown category '{category}'");
    };
    let dtz = val.get("dtz").and_then(Value::as_i64).map(|n| n as i32);
    let dtm = val.get("dtm").and_then(Value::as_i64).map(|n| n as i32);

    let mut moves = Vec::new();
    if let Some(arr) = val.get("moves").and_then(Value::as_array) {
        for item in arr {
            let Some(uci) = item
                .get("uci")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let san = item
                .get("san")
                .and_then(Value::as_str)
                .unwrap_or(uci)
                .to_string();
            let child_cat = item
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let checkmate = item
                .get("checkmate")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let stalemate = item
                .get("stalemate")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mover_wdl = if checkmate {
                TablebaseWdl::Win
            } else if stalemate {
                TablebaseWdl::Draw
            } else {
                TablebaseWdl::from_lichess_category(child_cat)
                    .map(TablebaseWdl::inverted)
                    .unwrap_or(TablebaseWdl::Draw)
            };
            let move_dtz = item
                .get("dtz")
                .and_then(Value::as_i64)
                .map(|n| -(n as i32));
            let move_dtm = item
                .get("dtm")
                .and_then(Value::as_i64)
                .map(|n| -(n as i32));
            let zeroing = item
                .get("zeroing")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            moves.push(TablebaseMove {
                uci: uci.to_string(),
                san,
                wdl: mover_wdl,
                dtz: move_dtz,
                dtm: move_dtm,
                zeroing,
                checkmate,
                stalemate,
            });
        }
    }
    sort_tablebase_moves(&mut moves);
    Ok(TablebaseResult {
        fen: fen.trim().to_string(),
        category,
        wdl,
        dtz,
        dtm,
        moves,
    })
}

fn sort_tablebase_moves(moves: &mut [TablebaseMove]) {
    moves.sort_by(|a, b| {
        b.wdl
            .rank()
            .cmp(&a.wdl.rank())
            .then_with(|| match a.wdl {
                TablebaseWdl::Win | TablebaseWdl::CursedWin => {
                    // Prefer immediate checkmate, then zeroing moves (root DTZ = 1),
                    // then smallest child DTZ/DTM.
                    b.checkmate
                        .cmp(&a.checkmate)
                        .then_with(|| b.zeroing.cmp(&a.zeroing))
                        .then_with(|| {
                            a.dtz
                                .map(i32::unsigned_abs)
                                .unwrap_or(u32::MAX)
                                .cmp(&b.dtz.map(i32::unsigned_abs).unwrap_or(u32::MAX))
                        })
                        .then_with(|| {
                            a.dtm
                                .map(i32::unsigned_abs)
                                .unwrap_or(u32::MAX)
                                .cmp(&b.dtm.map(i32::unsigned_abs).unwrap_or(u32::MAX))
                        })
                }
                TablebaseWdl::Loss | TablebaseWdl::BlessedLoss => {
                    // Maximize resistance: non-zeroing defenses first (preserve
                    // the 50-move clock), then largest DTZ/DTM.
                    a.zeroing
                        .cmp(&b.zeroing)
                        .then_with(|| {
                            b.dtz
                                .map(i32::unsigned_abs)
                                .unwrap_or(0)
                                .cmp(&a.dtz.map(i32::unsigned_abs).unwrap_or(0))
                        })
                        .then_with(|| {
                            b.dtm
                                .map(i32::unsigned_abs)
                                .unwrap_or(0)
                                .cmp(&a.dtm.map(i32::unsigned_abs).unwrap_or(0))
                        })
                }
                TablebaseWdl::Draw => b.stalemate.cmp(&a.stalemate),
            })
            .then_with(|| a.san.cmp(&b.san))
    });
}

/// Select the optimal move for the side to move (best WDL, fastest win /
/// longest resistance).
#[must_use]
pub fn pick_optimal_defense_move(res: &TablebaseResult) -> Option<&TablebaseMove> {
    res.moves.first()
}

/// Fetch a 7-piece Syzygy lookup from the public, unauthenticated Lichess
/// tablebase API.
pub fn fetch_lichess_tablebase(fen: &str) -> Result<TablebaseResult> {
    let trimmed = fen.trim();
    if trimmed.is_empty() {
        bail!("Empty FEN");
    }
    let board_part = trimmed.split_whitespace().next().unwrap_or(trimmed);
    let pieces = board_part
        .bytes()
        .filter(|b| matches!(b, b'K' | b'Q' | b'R' | b'B' | b'N' | b'P' | b'k' | b'q' | b'r' | b'b' | b'n' | b'p'))
        .count();
    if pieces > 7 {
        bail!("Position has {pieces} pieces (Syzygy supports up to 7)");
    }
    let url = format!("{TABLEBASE_ENDPOINT}?fen={}", encode_query_component(trimmed));
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(6))
        .build();
    let resp = agent
        .get(&url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/json")
        .call()
        .with_context(|| format!("GET {url}"))?;
    let body = resp.into_string().context("reading tablebase response")?;
    parse_lichess_tablebase_json(trimmed, &body)
}

fn infer_piece_count_from_syzygy_stem(stem: &str) -> u8 {
    let mut count = 0u8;
    for ch in stem.bytes() {
        if matches!(ch, b'K' | b'Q' | b'R' | b'B' | b'N' | b'P' | b'k' | b'q' | b'r' | b'b' | b'n' | b'p') {
            count = count.saturating_add(1);
        }
    }
    if (2..=7).contains(&count) { count } else { 0 }
}

/// Scan a local directory (and one subdirectory level) for `.rtbw` / `.rtbz`
/// Syzygy tablebase files.
#[must_use]
pub fn scan_local_syzygy_dir(path: &Path) -> LocalSyzygySummary {
    let mut rtbw_count = 0usize;
    let mut rtbz_count = 0usize;
    let mut max_pieces = 0u8;
    let mut seen = HashSet::new();

    let mut visit_dir = |dir: &Path, subdirs: &mut Vec<PathBuf>| {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                subdirs.push(p);
                continue;
            }
            if !seen.insert(p.clone()) {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "rtbw" {
                rtbw_count += 1;
            } else if ext == "rtbz" {
                rtbz_count += 1;
            } else {
                continue;
            }
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                max_pieces = max_pieces.max(infer_piece_count_from_syzygy_stem(stem));
            }
        }
    };

    let mut subdirs = Vec::new();
    visit_dir(path, &mut subdirs);
    for sub in subdirs {
        let mut ignore = Vec::new();
        visit_dir(&sub, &mut ignore);
    }

    LocalSyzygySummary {
        path: path.to_path_buf(),
        rtbw_count,
        rtbz_count,
        max_pieces,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chess::{CastlingMode, Fen};

    #[test]
    fn test_positions_are_valid_and_within_seven_pieces() {
        assert_eq!(TABLEBASE_TEST_POSITIONS.len(), 4);
        for (name, fen_str, _) in TABLEBASE_TEST_POSITIONS {
            let fen: Fen = fen_str
                .parse()
                .unwrap_or_else(|e| panic!("invalid FEN for {name}: {e}"));
            let pos: Chess = fen
                .into_position(CastlingMode::Standard)
                .unwrap_or_else(|e| panic!("invalid pos for {name}: {e}"));
            let count = piece_count_from_pos(&pos);
            assert!(
                (3..=7).contains(&count),
                "{name} piece count {count} out of range"
            );
        }
    }

    #[test]
    fn parses_lichess_tablebase_json_and_inverts_child_wdl() {
        let body = r#"{
            "category": "win",
            "dtz": 19,
            "dtm": 31,
            "moves": [
                {
                    "uci": "c1c4",
                    "san": "Rc4",
                    "category": "loss",
                    "dtz": -18,
                    "dtm": -30,
                    "zeroing": false,
                    "checkmate": false,
                    "stalemate": false
                },
                {
                    "uci": "c1c2",
                    "san": "Rc2",
                    "category": "draw",
                    "dtz": 0,
                    "dtm": null,
                    "zeroing": false,
                    "checkmate": false,
                    "stalemate": false
                },
                {
                    "uci": "b8c8",
                    "san": "Kc8",
                    "category": "win",
                    "dtz": 5,
                    "dtm": 9,
                    "zeroing": false,
                    "checkmate": false,
                    "stalemate": false
                },
                {
                    "uci": "c1d1",
                    "san": "Rd1#",
                    "category": "loss",
                    "dtz": -1,
                    "dtm": -1,
                    "zeroing": false,
                    "checkmate": true,
                    "stalemate": false
                }
            ]
        }"#;
        let res = parse_lichess_tablebase_json("1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1", body)
            .expect("valid JSON");
        assert_eq!(res.wdl, TablebaseWdl::Win);
        assert_eq!(res.dtz, Some(19));
        assert_eq!(res.moves.len(), 4);
        // Checkmate sorts first, then winning move Rc4, then draw Rc2, then losing Kc8.
        assert_eq!(res.moves[0].san, "Rd1#");
        assert_eq!(res.moves[0].wdl, TablebaseWdl::Win);
        assert_eq!(res.moves[1].san, "Rc4");
        assert_eq!(res.moves[1].wdl, TablebaseWdl::Win);
        assert_eq!(res.moves[1].dtz, Some(18));
        assert_eq!(res.moves[2].san, "Rc2");
        assert_eq!(res.moves[2].wdl, TablebaseWdl::Draw);
        assert_eq!(res.moves[3].san, "Kc8");
        assert_eq!(res.moves[3].wdl, TablebaseWdl::Loss);
        assert_eq!(pick_optimal_defense_move(&res).map(|m| m.san.as_str()), Some("Rd1#"));
    }

    #[test]
    fn losing_position_picks_longest_resistance() {
        let body = r#"{
            "category": "loss",
            "dtz": -10,
            "moves": [
                {"uci": "a1a2", "san": "Ra2", "category": "win", "dtz": 4, "zeroing": false, "checkmate": false, "stalemate": false},
                {"uci": "a1b1", "san": "Rb1", "category": "win", "dtz": 16, "zeroing": false, "checkmate": false, "stalemate": false}
            ]
        }"#;
        let res = parse_lichess_tablebase_json("8/8/8/3k4/8/3r4/8/3KQ3 b - - 0 1", body).unwrap();
        assert_eq!(res.wdl, TablebaseWdl::Loss);
        assert_eq!(
            pick_optimal_defense_move(&res).map(|m| m.san.as_str()),
            Some("Rb1")
        );
    }

    #[test]
    fn scan_local_syzygy_dir_counts_files_and_max_pieces() {
        let dir = std::env::temp_dir().join(format!(
            "brett-syz-test-{}",
            std::process::id()
        ));
        let sub = dir.join("4-piece");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.join("KQvK.rtbw"), []).unwrap();
        std::fs::write(dir.join("KQvK.rtbz"), []).unwrap();
        std::fs::write(sub.join("KRPvKR.rtbw"), []).unwrap();
        std::fs::write(dir.join("README.txt"), []).unwrap();

        let summary = scan_local_syzygy_dir(&dir);
        assert_eq!(summary.rtbw_count, 2);
        assert_eq!(summary.rtbz_count, 1);
        assert_eq!(summary.max_pieces, 5);
        assert!(summary.status_line().contains("3 file(s)"));
        assert!(summary.status_line().contains("5-piece"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
