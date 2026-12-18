//! Read-only Lichess puzzle client, offline puzzle verifier, and local-only
//! tactical rating tracker.
//!
//! Security & rating integrity:
//! - Uses **strictly unauthenticated** read-only HTTP GET requests to
//!   `lichess.org/api/puzzle/{daily,next,batch/*}`. Never attaches OAuth tokens
//!   and never submits results back to Lichess.
//! - User puzzle ratings and streaks are persisted strictly locally in
//!   `<config_dir>/puzzles.json`.
//! - While a puzzle is active in [`PuzzleStatus::Solving`], `App` enforces a
//!   hard lockout on local UCI engines, cloud evaluations, and the eval bar.

use std::io::Read;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

use crate::chess::{
    CastlingMode, Chess, Color, EnPassantMode, Fen, Move, Position, San, SanPlus, Square, UciMove,
};
use crate::settings::{config_dir, read_with_backup_json, write_atomic_with_backup};

const USER_AGENT: &str = "Brett/0.3 (native chess workspace)";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Supported Lichess puzzle theme filters (`GET /api/puzzle/batch/{angle}`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PuzzleTheme {
    #[default]
    Mix,
    Mate,
    MateIn1,
    MateIn2,
    MateIn3,
    BackRankMate,
    Fork,
    Pin,
    Skewer,
    DiscoveredAttack,
    Sacrifice,
    Attraction,
    Deflection,
    DefensiveMove,
    QuietMove,
    Endgame,
    Middlegame,
    Opening,
}

impl PuzzleTheme {
    pub const ALL: [Self; 18] = [
        Self::Mix,
        Self::Mate,
        Self::MateIn1,
        Self::MateIn2,
        Self::MateIn3,
        Self::BackRankMate,
        Self::Fork,
        Self::Pin,
        Self::Skewer,
        Self::DiscoveredAttack,
        Self::Sacrifice,
        Self::Attraction,
        Self::Deflection,
        Self::DefensiveMove,
        Self::QuietMove,
        Self::Endgame,
        Self::Middlegame,
        Self::Opening,
    ];

    #[must_use]
    pub fn api_angle(self) -> &'static str {
        match self {
            Self::Mix => "mix",
            Self::Mate => "mate",
            Self::MateIn1 => "mateIn1",
            Self::MateIn2 => "mateIn2",
            Self::MateIn3 => "mateIn3",
            Self::BackRankMate => "backRankMate",
            Self::Fork => "fork",
            Self::Pin => "pin",
            Self::Skewer => "skewer",
            Self::DiscoveredAttack => "discoveredAttack",
            Self::Sacrifice => "sacrifice",
            Self::Attraction => "attraction",
            Self::Deflection => "deflection",
            Self::DefensiveMove => "defensiveMove",
            Self::QuietMove => "quietMove",
            Self::Endgame => "endgame",
            Self::Middlegame => "middlegame",
            Self::Opening => "opening",
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Mix => "Mixed",
            Self::Mate => "Checkmate",
            Self::MateIn1 => "Mate in 1",
            Self::MateIn2 => "Mate in 2",
            Self::MateIn3 => "Mate in 3",
            Self::BackRankMate => "Back-rank mate",
            Self::Fork => "Fork",
            Self::Pin => "Pin",
            Self::Skewer => "Skewer",
            Self::DiscoveredAttack => "Discovered attack",
            Self::Sacrifice => "Sacrifice",
            Self::Attraction => "Attraction",
            Self::Deflection => "Deflection",
            Self::DefensiveMove => "Defensive move",
            Self::QuietMove => "Quiet move",
            Self::Endgame => "Endgame",
            Self::Middlegame => "Middlegame",
            Self::Opening => "Opening",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PuzzleData {
    pub id: String,
    pub rating: i32,
    pub plays: u64,
    pub themes: Vec<String>,
    pub solution_uci: Vec<String>,
    pub start_pos: Chess,
    pub start_fen: String,
    pub setup_last_move: Option<(Square, Square)>,
    pub solver_color: Color,
    pub source_game_id: Option<String>,
    pub white_label: String,
    pub black_label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PuzzleStatus {
    Solving,
    Solved,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PuzzleMoveOutcome {
    Ignored,
    CorrectContinue,
    Solved,
    Wrong,
}

#[derive(Clone, Debug)]
pub struct ActivePuzzleSession {
    pub puzzle: PuzzleData,
    pub current_pos: Chess,
    pub ply_index: usize,
    pub status: PuzzleStatus,
    pub last_move: Option<(Square, Square)>,
    pub hint_level: u8,
    pub assisted: bool,
    pub rating_applied: bool,
    pub rating_delta: Option<i32>,
    pub move_history_san: Vec<String>,
    pub feedback: String,
}

impl ActivePuzzleSession {
    #[must_use]
    pub fn new(puzzle: PuzzleData) -> Self {
        let prompt = match puzzle.solver_color {
            Color::White => "White to play — find the best move.",
            Color::Black => "Black to play — find the best move.",
        };
        Self {
            current_pos: puzzle.start_pos.clone(),
            last_move: puzzle.setup_last_move,
            puzzle,
            ply_index: 0,
            status: PuzzleStatus::Solving,
            hint_level: 0,
            assisted: false,
            rating_applied: false,
            rating_delta: None,
            move_history_san: Vec::new(),
            feedback: prompt.to_string(),
        }
    }

    pub fn try_solver_move(&mut self, mv: Move) -> PuzzleMoveOutcome {
        if self.status != PuzzleStatus::Solving {
            return PuzzleMoveOutcome::Ignored;
        }
        let Some(expected_uci) = self.puzzle.solution_uci.get(self.ply_index).cloned() else {
            self.status = PuzzleStatus::Solved;
            return PuzzleMoveOutcome::Solved;
        };
        let played_uci = UciMove::from_move(mv, CastlingMode::Standard).to_string();
        let Ok(next_pos) = self.current_pos.clone().play(mv) else {
            return PuzzleMoveOutcome::Ignored;
        };
        let san = SanPlus::from_move(self.current_pos.clone(), mv).to_string();

        // Accept either the canonical Lichess solution move OR any immediate checkmate.
        let is_correct = played_uci == expected_uci || next_pos.is_checkmate();
        if !is_correct {
            self.status = PuzzleStatus::Failed;
            self.feedback = format!("{san} is not the strongest move.");
            return PuzzleMoveOutcome::Wrong;
        }

        self.current_pos = next_pos;
        self.last_move = mv.from().map(|from| (from, mv.to()));
        self.move_history_san.push(san);
        self.ply_index += 1;
        self.hint_level = 0;

        if self.current_pos.is_checkmate() || self.ply_index >= self.puzzle.solution_uci.len() {
            self.status = PuzzleStatus::Solved;
            self.feedback = "Puzzle solved!".to_string();
            return PuzzleMoveOutcome::Solved;
        }

        // Auto-play the opponent's forced reply from the Lichess line.
        if let Some(reply_uci) = self.puzzle.solution_uci.get(self.ply_index).cloned()
            && let Some((opp_mv, after_opp, opp_san)) = play_uci(&self.current_pos, &reply_uci)
        {
            self.current_pos = after_opp;
            self.last_move = opp_mv.from().map(|from| (from, opp_mv.to()));
            self.move_history_san.push(opp_san);
            self.ply_index += 1;
        }

        if self.ply_index >= self.puzzle.solution_uci.len() {
            self.status = PuzzleStatus::Solved;
            self.feedback = "Puzzle solved!".to_string();
            PuzzleMoveOutcome::Solved
        } else {
            self.feedback = "Best move — find the continuation.".to_string();
            PuzzleMoveOutcome::CorrectContinue
        }
    }

    pub fn advance_hint(&mut self) -> Option<(Square, Option<Square>)> {
        if self.status != PuzzleStatus::Solving {
            return None;
        }
        let uci = self.puzzle.solution_uci.get(self.ply_index)?;
        let parsed = UciMove::from_ascii(uci.as_bytes()).ok()?;
        let mv = parsed.to_move(&self.current_pos).ok()?;
        let from = mv.from()?;
        self.hint_level = (self.hint_level + 1).min(2);
        self.assisted = true;
        self.feedback = if self.hint_level == 1 {
            format!("Hint: move the piece on {from}.")
        } else {
            format!("Hint: try {from} -> {}.", mv.to())
        };
        self.hint_squares()
    }

    #[must_use]
    pub fn hint_squares(&self) -> Option<(Square, Option<Square>)> {
        if self.hint_level == 0 || self.status != PuzzleStatus::Solving {
            return None;
        }
        let uci = self.puzzle.solution_uci.get(self.ply_index)?;
        let parsed = UciMove::from_ascii(uci.as_bytes()).ok()?;
        let mv = parsed.to_move(&self.current_pos).ok()?;
        let from = mv.from()?;
        if self.hint_level == 1 {
            Some((from, None))
        } else {
            Some((from, Some(mv.to())))
        }
    }

    pub fn reveal_solution(&mut self) {
        if self.status == PuzzleStatus::Solving {
            self.status = PuzzleStatus::Failed;
            self.assisted = true;
        }
        while let Some(uci) = self.puzzle.solution_uci.get(self.ply_index).cloned() {
            let Some((mv, next_pos, san)) = play_uci(&self.current_pos, &uci) else {
                break;
            };
            self.current_pos = next_pos;
            self.last_move = mv.from().map(|from| (from, mv.to()));
            self.move_history_san.push(san);
            self.ply_index += 1;
        }
        self.hint_level = 0;
        self.feedback = "Solution revealed.".to_string();
    }

    pub fn retry_unrated(&mut self) {
        self.current_pos = self.puzzle.start_pos.clone();
        self.last_move = self.puzzle.setup_last_move;
        self.ply_index = 0;
        self.status = PuzzleStatus::Solving;
        self.hint_level = 0;
        self.assisted = true;
        self.rating_applied = true;
        self.move_history_san.clear();
        self.feedback = "Unrated retry — find the best move.".to_string();
    }
}

/// Local-only puzzle rating and solve counters stored in `<config_dir>/puzzles.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuzzleStats {
    pub local_rating: i32,
    pub solved: u32,
    pub failed: u32,
    pub streak: u32,
    pub best_streak: u32,
    pub solved_ids: Vec<String>,
}

impl Default for PuzzleStats {
    fn default() -> Self {
        Self {
            local_rating: 1500,
            solved: 0,
            failed: 0,
            streak: 0,
            best_streak: 0,
            solved_ids: Vec::new(),
        }
    }
}

impl PuzzleStats {
    #[must_use]
    pub fn file_path() -> Option<PathBuf> {
        config_dir().map(|dir| dir.join("puzzles.json"))
    }

    #[must_use]
    pub fn load() -> Self {
        let Some(path) = Self::file_path() else {
            return Self::default();
        };
        read_with_backup_json(&path)
            .map(|text| Self::from_json(&text))
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::file_path().context("no XDG config or HOME directory is available")?;
        write_atomic_with_backup(&path, &self.to_json())
    }

    #[must_use]
    pub fn from_json(text: &str) -> Self {
        let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let local_rating = value
            .get("local_rating")
            .and_then(Value::as_i64)
            .unwrap_or(1500)
            .clamp(400, 3200) as i32;
        let solved = value.get("solved").and_then(Value::as_u64).unwrap_or(0) as u32;
        let failed = value.get("failed").and_then(Value::as_u64).unwrap_or(0) as u32;
        let streak = value.get("streak").and_then(Value::as_u64).unwrap_or(0) as u32;
        let best_streak = value
            .get("best_streak")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        let solved_ids = value
            .get("solved_ids")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            local_rating,
            solved,
            failed,
            streak,
            best_streak: best_streak.max(streak),
            solved_ids,
        }
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&json!({
            "local_rating": self.local_rating,
            "solved": self.solved,
            "failed": self.failed,
            "streak": self.streak,
            "best_streak": self.best_streak,
            "solved_ids": self.solved_ids,
        }))
        .unwrap_or_default()
    }

    /// Record a solved/failed puzzle locally and return the Elo delta (`0` when assisted or repeated).
    pub fn record_outcome(
        &mut self,
        puzzle_id: &str,
        puzzle_rating: i32,
        solved: bool,
        assisted: bool,
    ) -> i32 {
        let already_recorded = self.solved_ids.iter().any(|id| id == puzzle_id);
        if solved {
            self.solved = self.solved.saturating_add(1);
            self.streak = self.streak.saturating_add(1);
            self.best_streak = self.best_streak.max(self.streak);
        } else {
            self.failed = self.failed.saturating_add(1);
            self.streak = 0;
        }
        if assisted || already_recorded {
            if solved && !already_recorded {
                self.solved_ids.push(puzzle_id.to_string());
                if self.solved_ids.len() > 500 {
                    let drop_count = self.solved_ids.len() - 500;
                    self.solved_ids.drain(..drop_count);
                }
            }
            return 0;
        }
        let (next_rating, delta) = update_local_rating(self.local_rating, puzzle_rating, solved);
        self.local_rating = next_rating;
        if solved {
            self.solved_ids.push(puzzle_id.to_string());
            if self.solved_ids.len() > 500 {
                let drop_count = self.solved_ids.len() - 500;
                self.solved_ids.drain(..drop_count);
            }
        }
        delta
    }
}

#[must_use]
pub fn update_local_rating(player: i32, puzzle_rating: i32, solved: bool) -> (i32, i32) {
    let expected = 1.0 / (1.0 + 10.0_f64.powf(f64::from(puzzle_rating - player) / 400.0));
    let score = if solved { 1.0 } else { 0.0 };
    let raw_delta = (32.0 * (score - expected)).round() as i32;
    let delta = if solved {
        raw_delta.max(1)
    } else {
        raw_delta.min(-1)
    };
    let next = (player + delta).clamp(400, 3200);
    (next, next - player)
}

fn lichess_puzzle_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(USER_AGENT)
        .timeout(REQUEST_TIMEOUT)
        .build()
}

fn get_json(url: &str) -> Result<Value> {
    // Strictly unauthenticated read-only fetch: never send user tokens.
    let resp = lichess_puzzle_agent()
        .get(url)
        .set("Accept", "application/json")
        .call()
        .with_context(|| format!("fetching {url}"))?;
    let mut body = String::new();
    resp.into_reader()
        .take(4 * 1024 * 1024)
        .read_to_string(&mut body)
        .with_context(|| format!("reading response from {url}"))?;
    serde_json::from_str(&body).with_context(|| format!("decoding JSON from {url}"))
}

pub fn fetch_daily_puzzle() -> Result<PuzzleData> {
    let val = get_json("https://lichess.org/api/puzzle/daily")?;
    parse_puzzle_object(&val)
}

pub fn fetch_next_puzzle() -> Result<PuzzleData> {
    let val = get_json("https://lichess.org/api/puzzle/next")?;
    parse_puzzle_object(&val)
}

pub fn fetch_puzzle_batch(theme: PuzzleTheme, nb: usize) -> Result<Vec<PuzzleData>> {
    let count = nb.clamp(1, 20);
    let url = format!(
        "https://lichess.org/api/puzzle/batch/{}?nb={count}",
        theme.api_angle()
    );
    let val = get_json(&url)?;
    parse_puzzle_batch_value(&val)
}

pub fn parse_puzzle_batch_value(val: &Value) -> Result<Vec<PuzzleData>> {
    let arr = val
        .get("puzzles")
        .and_then(Value::as_array)
        .context("missing 'puzzles' array in batch response")?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        if let Ok(p) = parse_puzzle_object(item) {
            out.push(p);
        }
    }
    if out.is_empty() {
        bail!("No valid puzzles in Lichess batch response");
    }
    Ok(out)
}

pub fn parse_puzzle_object(val: &Value) -> Result<PuzzleData> {
    let puzzle = val
        .get("puzzle")
        .context("missing 'puzzle' object in Lichess response")?;
    let game = val.get("game");

    let id = puzzle
        .get("id")
        .and_then(Value::as_str)
        .context("missing puzzle.id")?
        .to_string();
    let rating = puzzle
        .get("rating")
        .and_then(Value::as_i64)
        .unwrap_or(1500)
        .clamp(400, 3500) as i32;
    let plays = puzzle.get("plays").and_then(Value::as_u64).unwrap_or(0);
    let solution_uci: Vec<String> = puzzle
        .get("solution")
        .and_then(Value::as_array)
        .context("missing puzzle.solution")?
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if solution_uci.is_empty() {
        bail!("puzzle {id} has empty solution");
    }
    let themes: Vec<String> = puzzle
        .get("themes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let source_game_id = game
        .and_then(|g| g.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let (white_label, black_label) = extract_players_labels(game);

    let initial_ply = puzzle
        .get("initialPly")
        .and_then(Value::as_u64)
        .map(|p| p as usize);
    let pgn_text = game
        .and_then(|g| g.get("pgn"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let fen_opt = puzzle.get("fen").and_then(Value::as_str);
    let last_move_uci = puzzle.get("lastMove").and_then(Value::as_str);

    let (start_pos, setup_last_move) = reconstruct_start_position(
        pgn_text,
        initial_ply,
        fen_opt,
        last_move_uci,
        &solution_uci[0],
    )?;
    let start_fen = Fen::from_position(&start_pos, EnPassantMode::Legal).to_string();
    let solver_color = start_pos.turn();

    Ok(PuzzleData {
        id,
        rating,
        plays,
        themes,
        solution_uci,
        start_pos,
        start_fen,
        setup_last_move,
        solver_color,
        source_game_id,
        white_label,
        black_label,
    })
}

fn extract_players_labels(game: Option<&Value>) -> (String, String) {
    let mut white = String::from("White");
    let mut black = String::from("Black");
    if let Some(players) = game
        .and_then(|g| g.get("players"))
        .and_then(Value::as_array)
    {
        for p in players {
            let color = p.get("color").and_then(Value::as_str).unwrap_or("");
            let name = p
                .get("name")
                .and_then(Value::as_str)
                .or_else(|| p.get("id").and_then(Value::as_str))
                .unwrap_or("?");
            let formatted = if let Some(r) = p.get("rating").and_then(Value::as_i64) {
                format!("{name} ({r})")
            } else {
                name.to_string()
            };
            if color.eq_ignore_ascii_case("white") {
                white = formatted;
            } else if color.eq_ignore_ascii_case("black") {
                black = formatted;
            }
        }
    }
    (white, black)
}

fn reconstruct_start_position(
    pgn_text: &str,
    initial_ply: Option<usize>,
    fen_opt: Option<&str>,
    last_move_uci: Option<&str>,
    first_solution_uci: &str,
) -> Result<(Chess, Option<(Square, Square)>)> {
    if !pgn_text.trim().is_empty()
        && let Some(ply) = initial_ply
    {
        let mut pos = Chess::default();
        let mut history: Vec<(Chess, Option<(Square, Square)>)> = vec![(pos.clone(), None)];
        for tok in pgn_text.split_whitespace() {
            if tok.ends_with('.') || matches!(tok, "1-0" | "0-1" | "1/2-1/2" | "*") {
                continue;
            }
            if let Ok(mv) = San::Raw(tok.to_string()).to_move(&pos)
                && let Ok(next) = pos.clone().play(mv)
            {
                history.push((next.clone(), mv.from().map(|from| (from, mv.to()))));
                pos = next;
                if history.len() > ply + 2 {
                    break;
                }
            } else {
                break;
            }
        }

        // Lichess `initialPly` is normally the 0-indexed ply of the setup move (`ply + 1` half-moves).
        // Verify `first_solution_uci` legality against both `ply + 1` and `ply` to handle all cases.
        for target in [ply + 1, ply] {
            if let Some((candidate_pos, last_mv)) = history.get(target)
                && is_uci_legal(candidate_pos, first_solution_uci)
            {
                return Ok((candidate_pos.clone(), *last_mv));
            }
        }
    }

    if let Some(fen_str) = fen_opt {
        let fen = Fen::from_str(fen_str).map_err(|e| anyhow!("invalid puzzle FEN: {e}"))?;
        let pos = fen
            .into_position(CastlingMode::Standard)
            .map_err(|e| anyhow!("illegal puzzle FEN position: {e}"))?;
        let last_mv = last_move_uci.and_then(|u| {
            let parsed = UciMove::from_ascii(u.as_bytes()).ok()?;
            match parsed {
                UciMove::Normal { from, to, .. } => Some((from, to)),
                _ => None,
            }
        });
        return Ok((pos, last_mv));
    }

    bail!("could not reconstruct puzzle position")
}

fn is_uci_legal(pos: &Chess, uci: &str) -> bool {
    let Ok(parsed) = UciMove::from_ascii(uci.as_bytes()) else {
        return false;
    };
    parsed.to_move(pos).is_ok()
}

fn play_uci(pos: &Chess, uci: &str) -> Option<(Move, Chess, String)> {
    let parsed = UciMove::from_ascii(uci.as_bytes()).ok()?;
    let mv = parsed.to_move(pos).ok()?;
    let next = pos.clone().play(mv).ok()?;
    let san = SanPlus::from_move(pos.clone(), mv).to_string();
    Some((mv, next, san))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_payload() -> Value {
        json!({
            "game": {
                "id": "abc12345",
                "players": [
                    { "name": "Alice", "rating": 1950, "color": "white" },
                    { "name": "Bob", "rating": 1920, "color": "black" }
                ],
                "pgn": "e4 e5 Qh5 Nc6 Bc4 Nf6"
            },
            "puzzle": {
                "id": "mate01",
                "rating": 1200,
                "plays": 5000,
                "initialPly": 5,
                "solution": ["h5f7"],
                "themes": ["mate", "mateIn1", "short"]
            }
        })
    }

    #[test]
    fn parses_lichess_puzzle_and_verifies_checkmate_and_reply() {
        let data = parse_puzzle_object(&sample_payload()).unwrap();
        assert_eq!(data.id, "mate01");
        assert_eq!(data.solver_color, Color::White);
        assert_eq!(data.setup_last_move, Some((Square::G8, Square::F6)));

        let mut session = ActivePuzzleSession::new(data.clone());
        let wrong = UciMove::from_ascii(b"h5e5")
            .unwrap()
            .to_move(&session.current_pos)
            .unwrap();
        assert_eq!(session.try_solver_move(wrong), PuzzleMoveOutcome::Wrong);
        assert_eq!(session.status, PuzzleStatus::Failed);

        let mut solve_session = ActivePuzzleSession::new(data);
        let winning = UciMove::from_ascii(b"h5f7")
            .unwrap()
            .to_move(&solve_session.current_pos)
            .unwrap();
        assert_eq!(
            solve_session.try_solver_move(winning),
            PuzzleMoveOutcome::Solved
        );
        assert_eq!(solve_session.status, PuzzleStatus::Solved);
    }

    #[test]
    fn batch_parser_and_multi_move_line_work() {
        let batch = json!({
            "puzzles": [{
                "game": {
                    "id": "line02",
                    "pgn": "e4 e5 Nf3 d6"
                },
                "puzzle": {
                    "id": "multi01",
                    "rating": 1600,
                    "plays": 42,
                    "initialPly": 3,
                    "solution": ["f1c4", "c8g4", "c4f7"],
                    "themes": ["fork", "short"]
                }
            }]
        });
        let puzzles = parse_puzzle_batch_value(&batch).unwrap();
        assert_eq!(puzzles.len(), 1);
        let mut s = ActivePuzzleSession::new(puzzles.into_iter().next().unwrap());
        let m1 = UciMove::from_ascii(b"f1c4")
            .unwrap()
            .to_move(&s.current_pos)
            .unwrap();
        assert_eq!(s.try_solver_move(m1), PuzzleMoveOutcome::CorrectContinue);
        // Opponent's c8g4 should have been auto-played.
        assert_eq!(s.ply_index, 2);
        let m2 = UciMove::from_ascii(b"c4f7")
            .unwrap()
            .to_move(&s.current_pos)
            .unwrap();
        assert_eq!(s.try_solver_move(m2), PuzzleMoveOutcome::Solved);
    }

    #[test]
    fn local_rating_updates_without_allowing_repeat_or_hint_farming() {
        let mut stats = PuzzleStats::default();
        assert_eq!(stats.local_rating, 1500);
        let delta = stats.record_outcome("p1", 1500, true, false);
        assert!(delta > 0);
        let after_first = stats.local_rating;
        // Replaying same puzzle ID gives 0 Elo
        assert_eq!(stats.record_outcome("p1", 1500, true, false), 0);
        // Assisted solve gives 0 Elo
        assert_eq!(stats.record_outcome("p2", 2000, true, true), 0);
        assert_eq!(stats.local_rating, after_first);
        // Unassisted fail reduces rating
        let loss = stats.record_outcome("p3", 1400, false, false);
        assert!(loss < 0);
    }
}
