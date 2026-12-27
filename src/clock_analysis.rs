//! Multi-level Clock Usage Analysis modeled on optimal time-budget curves
//! (ChessDojo-inspired S-curve, EWMA rating, and player archetypes) paired with
//! a multi-signal position complexity metric and Save / Print reporting.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::chess::{Chess, Color, Position, Role};
use crate::domain::Game;
use crate::engine::Score;
use crate::eval::WhiteScore;
use crate::review::{MoveReview, Quality, TimeManagementTag};

/// Analysis depth level for Clock Usage Analysis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClockAnalysisLevel {
    /// Instant clock-only pacing analysis (no engine required).
    #[default]
    Quick,
    /// Fast engine pass (Depth 12, MultiPV 3) correlating move time, complexity, and errors.
    Standard,
    /// Deep engine pass (Depth 18, MultiPV 3 + full depth-flip instability tracking).
    Thorough,
}

impl ClockAnalysisLevel {
    pub const ALL: [Self; 3] = [Self::Quick, Self::Standard, Self::Thorough];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Quick => "Quick (Clock-Only)",
            Self::Standard => "Standard (Depth 12)",
            Self::Thorough => "Thorough (Depth 18)",
        }
    }

    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Quick => "Quick",
            Self::Standard => "Standard",
            Self::Thorough => "Thorough",
        }
    }

    #[must_use]
    pub const fn engine_depth(self) -> Option<u32> {
        match self {
            Self::Quick => None,
            Self::Standard => Some(12),
            Self::Thorough => Some(18),
        }
    }

    #[must_use]
    pub const fn multipv(self) -> usize {
        match self {
            Self::Quick => 1,
            Self::Standard | Self::Thorough => 3,
        }
    }

    #[must_use]
    pub const fn max_games(self) -> usize {
        match self {
            Self::Quick => 120,
            Self::Standard => 10,
            Self::Thorough => 15,
        }
    }

    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Quick => {
                "Instant clock-only curve, archetype, EWMA score, and top long thinks. No engine complexity."
            }
            Self::Standard => {
                "Depth 12 · MultiPV 3 (reuses analysis.db cache). Adds position complexity & error correlation."
            }
            Self::Thorough => {
                "Depth 18 · MultiPV 3 + depth-flip instability. Thorough background report; auto-saved when done."
            }
        }
    }

    #[must_use]
    pub const fn config_value(self) -> &'static str {
        match self {
            Self::Quick => "quick",
            Self::Standard => "standard",
            Self::Thorough => "thorough",
        }
    }

    #[must_use]
    pub fn from_config(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "standard" => Self::Standard,
            "thorough" => Self::Thorough,
            _ => Self::Quick,
        }
    }
}

/// Time-management archetype inferred from comparing the actual remaining-clock
/// curve against the ideal curve and time-trouble rate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClockArchetype {
    #[default]
    Balanced,
    /// Consistently plays far faster than the optimal curve, leaving large reserves unused.
    BunnyFast,
    /// Consumes too much clock early, risking chronic late-game time trouble.
    TurtleSlow,
    /// Erratic pacing: fast early then severe collapse, or high game-to-game variance.
    BoomBust,
}

impl ClockArchetype {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::BunnyFast => "Bunny (Too Fast)",
            Self::TurtleSlow => "Turtle (Too Slow)",
            Self::BoomBust => "Boom–Bust (Erratic)",
        }
    }

    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Balanced => {
                "Pacing tracks the optimal S-curve smoothly, investing main thinks in the middlegame while preserving a safe endgame buffer."
            }
            Self::BunnyFast => {
                "Consistently stays well above the optimal curve — often blitzing critical decisions and finishing with large unspent time."
            }
            Self::TurtleSlow => {
                "Consistently drops below the optimal curve early — over-investing time in routine positions and creating self-inflicted time pressure."
            }
            Self::BoomBust => {
                "High variance between fast early phases and sudden deep drains or frequent time-trouble scrambles."
            }
        }
    }

    #[must_use]
    pub const fn config_value(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::BunnyFast => "bunny",
            Self::TurtleSlow => "turtle",
            Self::BoomBust => "boom_bust",
        }
    }

    #[must_use]
    pub fn from_config(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "bunny" => Self::BunnyFast,
            "turtle" => Self::TurtleSlow,
            "boom_bust" => Self::BoomBust,
            _ => Self::Balanced,
        }
    }
}

/// Search-instability stats collected during a single engine search across depths.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DepthTrajectory {
    pub best_move_flips: u32,
    pub eval_win_stddev: f64,
    pub shallow_best_matches_final: bool,
    pub shallow_obvious: bool,
}

/// Temporal decay mode weighting older games lower than recent games.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClockDecayMode {
    /// Exponential half-life of 2 years (~730 days) relative to most recent dated game.
    #[default]
    HalfLife2Years,
    /// Exponential half-life of 1 year (~365 days) for sharper focus on recent form.
    HalfLife1Year,
    /// Equal weight across all games regardless of age.
    AllEqual,
}

impl ClockDecayMode {
    pub const ALL: [Self; 3] = [Self::HalfLife2Years, Self::HalfLife1Year, Self::AllEqual];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::HalfLife2Years => "2y half-life (default)",
            Self::HalfLife1Year => "1y half-life (recent focus)",
            Self::AllEqual => "All equal (no decay)",
        }
    }

    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::HalfLife2Years => "2y half-life",
            Self::HalfLife1Year => "1y half-life",
            Self::AllEqual => "All equal",
        }
    }

    #[must_use]
    pub const fn half_life_days(self) -> Option<f64> {
        match self {
            Self::HalfLife2Years => Some(730.0),
            Self::HalfLife1Year => Some(365.0),
            Self::AllEqual => None,
        }
    }

    #[must_use]
    pub const fn config_value(self) -> &'static str {
        match self {
            Self::HalfLife2Years => "2y",
            Self::HalfLife1Year => "1y",
            Self::AllEqual => "none",
        }
    }

    #[must_use]
    pub fn from_config(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "1y" => Self::HalfLife1Year,
            "none" | "equal" | "all" => Self::AllEqual,
            _ => Self::HalfLife2Years,
        }
    }
}

/// Format a remaining clock readout cleanly (e.g. `1:23:05`, `2:53`, `0:47`).
#[must_use]
pub fn format_clock_readout(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Format a spent-time duration cleanly (e.g. `1h 12m`, `1:33`, `47s`).
#[must_use]
pub fn format_spent_duration(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    if total >= 3600 {
        let h = total / 3600;
        let m = (total % 3600) / 60;
        format!("{h}h {m:02}m")
    } else if total >= 60 {
        let m = total / 60;
        let s = total % 60;
        format!("{m}:{s:02}")
    } else {
        format!("{total}s")
    }
}

/// Parse a PGN date string (`YYYY.MM.DD`, supporting `??` wildcards) into approximate days.
fn parse_game_date_days(raw: &str) -> Option<f64> {
    let mut parts = raw.trim().split('.');
    let year_s = parts.next()?.trim();
    if year_s.len() != 4 || !year_s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i64 = year_s.parse().ok()?;
    if !(1800..=2200).contains(&year) {
        return None;
    }
    let month: i64 = parts
        .next()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .filter(|m| (1..=12).contains(m))
        .unwrap_or(7);
    let day_default = if month == 7 && raw.contains("??.??") {
        1
    } else {
        15
    };
    let day: i64 = parts
        .next()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .filter(|d| (1..=31).contains(d))
        .unwrap_or(day_default);
    const M_DAYS: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    let mut days = (year - 1970) * 365 + (year - 1969).div_euclid(4)
        - (year - 1901).div_euclid(100)
        + (year - 1601).div_euclid(400);
    days += M_DAYS[(month - 1) as usize];
    if is_leap && month > 2 {
        days += 1;
    }
    days += day - 1;
    Some(days as f64)
}

/// ChessDojo-inspired optimal remaining-time fraction `f(move) ∈ [0.08, 1.0]`.
///
/// Normalized to a standard `stage_moves` (e.g. 40) horizon:
/// - `Move 0`  -> 1.00 (start of game / after discounting Move 1)
/// - `Move 1`  -> ~0.99 (opening recall / fast setup)
/// - `Move 10` -> ~0.89 (exit preparation)
/// - `Move 20` -> ~0.64 (peak middlegame investment)
/// - `Move 30` -> ~0.34 (late middlegame transition)
/// - `Move 40` -> ~0.18 (safe buffer at move 40 / time control)
#[must_use]
pub fn ideal_remaining_fraction(move_number: u32, stage_moves: u32) -> f64 {
    if move_number == 0 {
        return 1.0;
    }
    let denom = stage_moves.max(25) as f64;
    let m = (move_number as f64 / denom) * 40.0;
    let s = 1.0 / (1.0 + (-0.15 * (m - 22.0)).exp());
    let s0 = 1.0 / (1.0 + (0.15 * 22.0_f64).exp());
    let norm = ((s - s0) / (1.0 - s0)).clamp(0.0, 1.0);
    (1.0 - 0.86 * norm).clamp(0.08, 1.0)
}

/// Exponentially Weighted Moving Average time-management rating (`0.0..=100.0`)
/// over chronologically ordered game scores (oldest -> newest).
#[must_use]
pub fn ewma_time_rating(game_scores: &[f64], alpha: f64) -> Option<f64> {
    if game_scores.is_empty() {
        return None;
    }
    let a = alpha.clamp(0.05, 0.95);
    let mut rating = game_scores[0].clamp(0.0, 100.0);
    for &s in &game_scores[1..] {
        rating = a * s.clamp(0.0, 100.0) + (1.0 - a) * rating;
    }
    Some(rating.clamp(0.0, 100.0))
}

fn piece_material_weight(role: Role) -> f64 {
    match role {
        Role::Pawn => 0.0,
        Role::Knight | Role::Bishop => 1.0,
        Role::Rook => 2.0,
        Role::Queen => 4.0,
        Role::King => 0.0,
    }
}

/// Fast geometric tactical-tension proxy (`0.0..=1.0`).
///
/// Combines captures available, pawn-tension pairs, checks available, and
/// remaining middlegame piece phase so sparse queen endgames with many quiet
/// squares do not inflate complexity.
#[must_use]
pub fn board_tactical_tension(pos: &Chess) -> f64 {
    let legal = pos.legal_moves();
    if legal.len() <= 1 {
        return 0.0;
    }
    let board = pos.board();
    let mut phase = 0.0f64;
    for role in [Role::Knight, Role::Bishop, Role::Rook, Role::Queen] {
        let count = (board.colored_pieces_mask(Color::White, role)
            | board.colored_pieces_mask(Color::Black, role))
        .count_ones() as f64;
        phase += count * piece_material_weight(role);
    }
    // Standard starting position has phase = 4*1 + 4*1 + 4*2 + 2*4 = 24.
    let phase_norm = (phase / 24.0).clamp(0.15, 1.0);

    let mut captures = 0usize;
    let mut checks = 0usize;
    let mut pawn_captures = 0usize;
    for mv in legal.iter() {
        let is_cap = board.piece_at(mv.to()).is_some()
            || matches!(mv, crate::chess::Move::EnPassant { .. });
        if is_cap {
            captures += 1;
            if let Some(from) = mv.from()
                && board.piece_at(from).is_some_and(|p| p.role == Role::Pawn)
            {
                pawn_captures += 1;
            }
        }
        if checks < 6 {
            let next = pos.clone().play_unchecked(*mv);
            if next.is_check() {
                checks += 1;
            }
        }
    }
    let cap_term = (captures as f64 / 6.0).clamp(0.0, 1.0);
    let check_term = (checks as f64 / 4.0).clamp(0.0, 1.0);
    let pawn_term = (pawn_captures as f64 / 3.0).clamp(0.0, 1.0);
    ((0.45 * cap_term + 0.30 * check_term + 0.25 * pawn_term) * (0.45 + 0.55 * phase_norm))
        .clamp(0.0, 1.0)
}

/// Multi-signal Position Complexity metric (`0.0..=100.0`).
///
/// Combines:
/// 1. **Competitive tension** — decays near 0 in already-decided (±5.0) positions.
/// 2. **Decision sharpness** — MultiPV spread between PV1, PV2, and PV3 win probabilities.
/// 3. **Search instability** — PV1 best-move flips and win-prob volatility across depths.
/// 4. **Board tactical tension** — captures, pawn levers, checks, weighted by phase.
///
/// Trivial forced moves return `0.0`; obvious recaptures / shallow-obvious moves cap at `15.0`.
#[must_use]
pub fn compute_position_complexity(
    pos: &Chess,
    pv1: Option<Score>,
    pv2: Option<Score>,
    pv3: Option<Score>,
    trajectory: Option<&DepthTrajectory>,
    legal_moves: usize,
    is_trivial_recapture: bool,
) -> f64 {
    if legal_moves <= 1 {
        return 0.0;
    }
    let turn = pos.turn();
    let w1 = pv1
        .map(|s| WhiteScore::from_side_to_move(s, turn).win_percent_for(turn))
        .unwrap_or(50.0);
    let comp_tension = (1.0 - ((w1 - 50.0).abs() / 50.0).powf(2.2)).clamp(0.0, 1.0);

    let sharpness = match (pv1, pv2, pv3) {
        (Some(_), Some(s2), opt_s3) => {
            let w2 = WhiteScore::from_side_to_move(s2, turn).win_percent_for(turn);
            let dw12 = (w1 - w2).max(0.0);
            let dw13 = opt_s3
                .map(|s3| {
                    let w3 = WhiteScore::from_side_to_move(s3, turn).win_percent_for(turn);
                    (w1 - w3).max(0.0)
                })
                .unwrap_or(dw12);
            (dw12 / 22.0).clamp(0.0, 1.0) * 0.70 + (dw13 / 30.0).clamp(0.0, 1.0) * 0.30
        }
        _ => 0.25,
    };

    let instability = trajectory
        .map(|t| {
            let flips = (t.best_move_flips as f64 / 3.0).clamp(0.0, 1.0);
            let stddev = (t.eval_win_stddev / 12.0).clamp(0.0, 1.0);
            flips * 0.60 + stddev * 0.40
        })
        .unwrap_or(0.0);

    let tension = board_tactical_tension(pos);
    let raw = comp_tension * (0.45 * sharpness + 0.35 * instability + 0.20 * tension) * 100.0;
    let capped = if is_trivial_recapture || trajectory.is_some_and(|t| t.shallow_obvious) {
        raw.min(15.0)
    } else {
        raw
    };
    capped.clamp(0.0, 100.0)
}

/// Sample point on a remaining-clock curve (`move_number`, `ideal_pct`, `actual_pct`).
#[derive(Clone, Debug, PartialEq)]
pub struct CurvePoint {
    pub move_number: u32,
    pub ideal_pct: f64,
    pub actual_pct: Option<f64>,
    pub samples: usize,
}

/// Error/accuracy breakdown for a single clock state bucket.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClockStateBucket {
    pub label: String,
    pub moves: usize,
    pub inaccuracies: usize,
    pub mistakes: usize,
    pub blunders: usize,
    pub avg_accuracy: Option<f64>,
    pub avg_complexity: Option<f64>,
}

/// Endgame clock usage metrics collected past Move 40.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EndgameClockStats {
    pub games_reaching_endgame: usize,
    pub sudden_death_games: usize,
    pub stage_bonus_games: usize,
    pub avg_move_time_secs: Option<f64>,
    pub middlegame_avg_move_time_secs: Option<f64>,
    pub endgame_time_trouble_rate_pct: f64,
    pub avg_endgame_accuracy: Option<f64>,
    pub endgame_blunders: usize,
}

/// Highlighted move moment for Clock Usage Analysis.
#[derive(Clone, Debug, PartialEq)]
pub struct ClockMoment {
    pub game_label: String,
    pub move_label: String,
    pub node: usize,
    pub fen: String,
    pub tag_label: String,
    pub move_time_secs: f64,
    pub remaining_secs: f64,
    pub complexity: Option<f64>,
    pub win_drop_pct: Option<f64>,
    pub note: String,
    pub move_uci: Option<String>,
    pub mover_color: Option<Color>,
    pub prev_remaining_secs: Option<f64>,
    pub initial_secs: Option<f64>,
    pub increment_secs: Option<f64>,
}

/// Complete Clock Usage Analysis report (Quick, Standard, or Thorough).
#[derive(Clone, Debug, PartialEq)]
pub struct ClockAnalysisReport {
    pub subject_name: String,
    pub cache_key: String,
    pub level: ClockAnalysisLevel,
    pub decay_mode: ClockDecayMode,
    pub effective_games: f64,
    pub games_analyzed: usize,
    pub games_scanned: usize,
    pub has_more_unscanned: bool,
    pub ewma_score: Option<f64>,
    pub archetype: ClockArchetype,
    pub time_trouble_rate_pct: f64,
    pub prep_exit_move: Option<(u32, f64)>,
    pub curve: Vec<CurvePoint>,
    /// Pearson correlation `r ∈ [-1, 1]` between normalized move time and position complexity.
    pub time_complexity_r: Option<f64>,
    pub state_buckets: Vec<ClockStateBucket>,
    pub endgame_stats: Option<EndgameClockStats>,
    pub key_moments: Vec<ClockMoment>,
    pub generated_at_unix: i64,
}

impl ClockAnalysisReport {
    /// Serialize the report to pretty JSON for caching and export.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&json!({
            "subject_name": self.subject_name,
            "cache_key": self.cache_key,
            "level": self.level.config_value(),
            "decay_mode": self.decay_mode.config_value(),
            "effective_games": self.effective_games,
            "games_analyzed": self.games_analyzed,
            "games_scanned": self.games_scanned,
            "has_more_unscanned": self.has_more_unscanned,
            "ewma_score": self.ewma_score,
            "archetype": self.archetype.config_value(),
            "time_trouble_rate_pct": self.time_trouble_rate_pct,
            "prep_exit_move": self.prep_exit_move.map(|(m, s)| json!([m, s])),
            "curve": self.curve.iter().map(|p| json!({
                "move": p.move_number,
                "ideal_pct": p.ideal_pct,
                "actual_pct": p.actual_pct,
                "samples": p.samples,
            })).collect::<Vec<_>>(),
            "time_complexity_r": self.time_complexity_r,
            "state_buckets": self.state_buckets.iter().map(|b| json!({
                "label": b.label,
                "moves": b.moves,
                "inaccuracies": b.inaccuracies,
                "mistakes": b.mistakes,
                "blunders": b.blunders,
                "avg_accuracy": b.avg_accuracy,
                "avg_complexity": b.avg_complexity,
            })).collect::<Vec<_>>(),
            "endgame_stats": self.endgame_stats.as_ref().map(|e| json!({
                "games_reaching_endgame": e.games_reaching_endgame,
                "sudden_death_games": e.sudden_death_games,
                "stage_bonus_games": e.stage_bonus_games,
                "avg_move_time_secs": e.avg_move_time_secs,
                "middlegame_avg_move_time_secs": e.middlegame_avg_move_time_secs,
                "endgame_time_trouble_rate_pct": e.endgame_time_trouble_rate_pct,
                "avg_endgame_accuracy": e.avg_endgame_accuracy,
                "endgame_blunders": e.endgame_blunders,
            })),
            "key_moments": self.key_moments.iter().map(|m| json!({
                "game_label": m.game_label,
                "move_label": m.move_label,
                "node": m.node,
                "fen": m.fen,
                "tag_label": m.tag_label,
                "move_time_secs": m.move_time_secs,
                "remaining_secs": m.remaining_secs,
                "complexity": m.complexity,
                "win_drop_pct": m.win_drop_pct,
                "note": m.note,
                "move_uci": m.move_uci,
                "mover_color": m.mover_color.map(|c| if c == Color::White { "w" } else { "b" }),
                "prev_remaining_secs": m.prev_remaining_secs,
                "initial_secs": m.initial_secs,
                "increment_secs": m.increment_secs,
            })).collect::<Vec<_>>(),
            "generated_at_unix": self.generated_at_unix,
        }))
        .unwrap_or_else(|_| "{}".to_string())
    }

    /// Deserialize a report from JSON.
    #[must_use]
    pub fn from_json(text: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        let subject_name = v.get("subject_name")?.as_str()?.to_string();
        let cache_key = v
            .get("cache_key")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let level = v
            .get("level")
            .and_then(Value::as_str)
            .map(ClockAnalysisLevel::from_config)
            .unwrap_or_default();
        let decay_mode = v
            .get("decay_mode")
            .and_then(Value::as_str)
            .map(ClockDecayMode::from_config)
            .unwrap_or_default();
        let archetype = v
            .get("archetype")
            .and_then(Value::as_str)
            .map(ClockArchetype::from_config)
            .unwrap_or_default();
        let prep_exit_move = v
            .get("prep_exit_move")
            .and_then(Value::as_array)
            .and_then(|arr| {
                Some((
                    u32::try_from(arr.first()?.as_u64()?).ok()?,
                    arr.get(1)?.as_f64()?,
                ))
            });
        let curve = v
            .get("curve")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| {
                        Some(CurvePoint {
                            move_number: u32::try_from(p.get("move")?.as_u64()?).ok()?,
                            ideal_pct: p.get("ideal_pct")?.as_f64()?,
                            actual_pct: p.get("actual_pct").and_then(Value::as_f64),
                            samples: p.get("samples").and_then(Value::as_u64).unwrap_or(0) as usize,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let state_buckets = v
            .get("state_buckets")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|b| {
                        Some(ClockStateBucket {
                            label: b.get("label")?.as_str()?.to_string(),
                            moves: b.get("moves").and_then(Value::as_u64).unwrap_or(0) as usize,
                            inaccuracies: b
                                .get("inaccuracies")
                                .and_then(Value::as_u64)
                                .unwrap_or(0) as usize,
                            mistakes: b.get("mistakes").and_then(Value::as_u64).unwrap_or(0)
                                as usize,
                            blunders: b.get("blunders").and_then(Value::as_u64).unwrap_or(0)
                                as usize,
                            avg_accuracy: b.get("avg_accuracy").and_then(Value::as_f64),
                            avg_complexity: b.get("avg_complexity").and_then(Value::as_f64),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let endgame_stats = v.get("endgame_stats").and_then(|e| {
            if e.is_null() {
                return None;
            }
            Some(EndgameClockStats {
                games_reaching_endgame: e
                    .get("games_reaching_endgame")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize,
                sudden_death_games: e
                    .get("sudden_death_games")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize,
                stage_bonus_games: e
                    .get("stage_bonus_games")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize,
                avg_move_time_secs: e.get("avg_move_time_secs").and_then(Value::as_f64),
                middlegame_avg_move_time_secs: e
                    .get("middlegame_avg_move_time_secs")
                    .and_then(Value::as_f64),
                endgame_time_trouble_rate_pct: e
                    .get("endgame_time_trouble_rate_pct")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                avg_endgame_accuracy: e.get("avg_endgame_accuracy").and_then(Value::as_f64),
                endgame_blunders: e
                    .get("endgame_blunders")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize,
            })
        });
        let key_moments = v
            .get("key_moments")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| {
                        Some(ClockMoment {
                            game_label: m.get("game_label")?.as_str()?.to_string(),
                            move_label: m.get("move_label")?.as_str()?.to_string(),
                            node: m.get("node").and_then(Value::as_u64).unwrap_or(0) as usize,
                            fen: m.get("fen")?.as_str()?.to_string(),
                            tag_label: m
                                .get("tag_label")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            move_time_secs: m
                                .get("move_time_secs")
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0),
                            remaining_secs: m
                                .get("remaining_secs")
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0),
                            complexity: m.get("complexity").and_then(Value::as_f64),
                            win_drop_pct: m.get("win_drop_pct").and_then(Value::as_f64),
                            note: m
                                .get("note")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            move_uci: m
                                .get("move_uci")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                            mover_color: m.get("mover_color").and_then(Value::as_str).and_then(
                                |c| match c {
                                    "w" => Some(Color::White),
                                    "b" => Some(Color::Black),
                                    _ => None,
                                },
                            ),
                            prev_remaining_secs: m
                                .get("prev_remaining_secs")
                                .and_then(Value::as_f64),
                            initial_secs: m.get("initial_secs").and_then(Value::as_f64),
                            increment_secs: m.get("increment_secs").and_then(Value::as_f64),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let games_analyzed = v.get("games_analyzed").and_then(Value::as_u64).unwrap_or(0) as usize;
        let effective_games = v
            .get("effective_games")
            .and_then(Value::as_f64)
            .unwrap_or(games_analyzed as f64);

        Some(Self {
            subject_name,
            cache_key,
            level,
            decay_mode,
            effective_games,
            games_analyzed,
            games_scanned: v.get("games_scanned").and_then(Value::as_u64).unwrap_or(0) as usize,
            has_more_unscanned: v
                .get("has_more_unscanned")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            ewma_score: v.get("ewma_score").and_then(Value::as_f64),
            archetype,
            time_trouble_rate_pct: v
                .get("time_trouble_rate_pct")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            prep_exit_move,
            curve,
            time_complexity_r: v.get("time_complexity_r").and_then(Value::as_f64),
            state_buckets,
            endgame_stats,
            key_moments,
            generated_at_unix: v
                .get("generated_at_unix")
                .and_then(Value::as_i64)
                .unwrap_or(0),
        })
    }

    /// Format a clean human-readable Markdown report suitable for saving or sharing.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = String::with_capacity(2048);
        out.push_str(&format!("# Clock Usage Analysis — {}\n\n", self.subject_name));
        out.push_str(&format!(
            "- **Analysis Level:** {}\n- **Temporal Weighting:** {} (effective recent games N_eff = {:.1})\n- **Clocked Games Analyzed:** {} (of {} scanned)\n- **Archetype:** {} — {}\n",
            self.level.label(),
            self.decay_mode.label(),
            self.effective_games,
            self.games_analyzed,
            self.games_scanned,
            self.archetype.label(),
            self.archetype.description(),
        ));
        if let Some(score) = self.ewma_score {
            out.push_str(&format!("- **EWMA Time Management Score:** {score:.0} / 100\n"));
        }
        out.push_str(&format!(
            "- **Time Trouble Rate:** {:.0}%\n",
            self.time_trouble_rate_pct
        ));
        if let Some((mv, dt)) = self.prep_exit_move {
            out.push_str(&format!(
                "- **Median Prep Exit:** Move {mv} ({} think)\n",
                format_spent_duration(dt)
            ));
        }
        if let Some(r) = self.time_complexity_r {
            out.push_str(&format!(
                "- **Time–Complexity Alignment (Pearson r):** {r:+.2}\n"
            ));
        }
        out.push_str("\n## Remaining Clock Curve (Move 1 discounted; Ideal vs Actual)\n\n");
        out.push_str("| Move | Ideal % | Actual % | Samples |\n|---:|---:|---:|---:|\n");
        for p in &self.curve {
            let act = p
                .actual_pct
                .map(|v| format!("{v:.0}%"))
                .unwrap_or_else(|| "—".to_string());
            out.push_str(&format!(
                "| {} | {:.0}% | {} | {} |\n",
                p.move_number, p.ideal_pct, act, p.samples
            ));
        }
        if let Some(eg) = &self.endgame_stats
            && eg.games_reaching_endgame > 0
        {
            out.push_str("\n## Endgame Clock Usage (Move 41+)\n\n");
            out.push_str(&format!(
                "- **Games reaching Move 41+:** {} ({} sudden-death, {} with move-40 time bonus)\n",
                eg.games_reaching_endgame, eg.sudden_death_games, eg.stage_bonus_games
            ));
            if let Some(avg_eg) = eg.avg_move_time_secs {
                let cmp = eg
                    .middlegame_avg_move_time_secs
                    .map(|mg| format!(" (vs {} avg in moves 15–40)", format_spent_duration(mg)))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "- **Avg think per move (41+):** {}{cmp}\n",
                    format_spent_duration(avg_eg)
                ));
            }
            out.push_str(&format!(
                "- **Endgame time-trouble rate:** {:.0}%\n",
                eg.endgame_time_trouble_rate_pct
            ));
            if let Some(acc) = eg.avg_endgame_accuracy {
                out.push_str(&format!(
                    "- **Avg endgame accuracy (41+):** {acc:.0}% ({} blunders)\n",
                    eg.endgame_blunders
                ));
            }
        }
        if !self.state_buckets.is_empty() {
            out.push_str("\n## Accuracy & Errors by Clock State\n\n");
            out.push_str("| Clock State | Moves | ?! | ? | ?? | Accuracy | Avg Complexity |\n");
            out.push_str("|---|---:|---:|---:|---:|---:|---:|\n");
            for b in &self.state_buckets {
                let acc = b
                    .avg_accuracy
                    .map(|v| format!("{v:.0}%"))
                    .unwrap_or_else(|| "—".to_string());
                let cx = b
                    .avg_complexity
                    .map(|v| format!("{v:.0}"))
                    .unwrap_or_else(|| "—".to_string());
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} | {} |\n",
                    b.label, b.moves, b.inaccuracies, b.mistakes, b.blunders, acc, cx
                ));
            }
        }
        if !self.key_moments.is_empty() {
            out.push_str("\n## Notable Clock Moments\n\n");
            for m in &self.key_moments {
                let cx = m
                    .complexity
                    .map(|v| format!(", C={v:.0}"))
                    .unwrap_or_default();
                let wd = m
                    .win_drop_pct
                    .map(|v| format!(", -{v:.0}% win"))
                    .unwrap_or_default();
                let drop = if let Some(prev) = m.prev_remaining_secs {
                    format!(
                        "{} → {} (spent {})",
                        format_clock_readout(prev),
                        format_clock_readout(m.remaining_secs),
                        format_spent_duration(m.move_time_secs)
                    )
                } else {
                    format!(
                        "spent {} (rem {})",
                        format_spent_duration(m.move_time_secs),
                        format_clock_readout(m.remaining_secs)
                    )
                };
                out.push_str(&format!(
                    "- **{} · {}** [{}] — {drop}{cx}{wd}: {}\n",
                    m.game_label, m.move_label, m.tag_label, m.note
                ));
            }
        }
        out
    }
}

/// Directory storing cached completed Clock Usage Analysis reports.
#[must_use]
pub fn reports_cache_dir() -> PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir().join(format!("brett-test-clock-reports-{}", std::process::id()))
    }
    #[cfg(not(test))]
    {
        crate::settings::cache_dir()
            .unwrap_or_else(|| std::env::temp_dir().join("brett"))
            .join("clock_reports")
    }
}

fn sanitize_cache_key(key: &str) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in key.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    format!("{hash:016x}.json")
}

pub fn save_cached_report(report: &ClockAnalysisReport) -> Result<PathBuf> {
    let dir = reports_cache_dir();
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let path = dir.join(sanitize_cache_key(&report.cache_key));
    crate::settings::write_atomic_with_backup(&path, &report.to_json())?;
    Ok(path)
}

#[must_use]
pub fn load_cached_report(cache_key: &str) -> Option<ClockAnalysisReport> {
    let path = reports_cache_dir().join(sanitize_cache_key(cache_key));
    let raw = crate::settings::read_with_backup_json(&path)?;
    ClockAnalysisReport::from_json(&raw)
}

/// Pearson correlation coefficient `r ∈ [-1.0, 1.0]` for paired slices.
#[must_use]
pub fn pearson_correlation(xs: &[f64], ys: &[f64]) -> Option<f64> {
    let n = xs.len().min(ys.len());
    if n < 5 {
        return None;
    }
    let mx = xs[..n].iter().sum::<f64>() / n as f64;
    let my = ys[..n].iter().sum::<f64>() / n as f64;
    let mut cov = 0.0f64;
    let mut vx = 0.0f64;
    let mut vy = 0.0f64;
    for i in 0..n {
        let dx = xs[i] - mx;
        let dy = ys[i] - my;
        cov += dx * dy;
        vx += dx * dx;
        vy += dy * dy;
    }
    let denom = (vx * vy).sqrt();
    if denom < 1e-9 {
        return None;
    }
    Some((cov / denom).clamp(-1.0, 1.0))
}

/// Parse PGN `TimeControl` stages: `(stage1_moves, base_secs, inc_secs, stage2_bonus_secs)`.
///
/// Supports sudden-death (`900+10`, `180+0`) and multi-stage classical
/// (`40/5400+30:1800+30`, `40/7200:3600+30`).
#[must_use]
pub fn parse_tc_stages(tc: Option<&str>) -> (Option<u32>, Option<f64>, f64, Option<f64>) {
    let Some(raw) = tc
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "-" && *s != "?")
    else {
        return (None, None, 0.0, None);
    };
    let mut stage_iter = raw.split(':');
    let stage1 = stage_iter.next().unwrap_or(raw).trim();
    let (stage1_moves, after_moves) = if let Some((m_str, rest)) = stage1.split_once('/') {
        let m = m_str
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|v| *v >= 10 && *v <= 120);
        (m, rest.trim())
    } else {
        (None, stage1)
    };
    let mut parts = after_moves.split('+');
    let base = parts
        .next()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0);
    let mut inc = parts
        .next()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0);
    let stage2_bonus = stage_iter.next().and_then(|st2| {
        let rest = st2.rsplit('/').next().unwrap_or(st2).trim();
        let mut p2 = rest.split('+');
        let bonus = p2
            .next()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0);
        if inc.is_none() {
            inc = p2
                .next()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v >= 0.0);
        }
        bonus
    });
    (stage1_moves, base, inc.unwrap_or(0.0), stage2_bonus)
}

fn parse_tc_base_inc(tc: Option<&str>) -> (Option<f64>, f64) {
    let (_, base, inc, _) = parse_tc_stages(tc);
    (base, inc)
}

fn classify_archetype(curve: &[CurvePoint], time_trouble_rate_pct: f64, game_scores: &[f64]) -> ClockArchetype {
    let mut diffs = Vec::new();
    for p in curve {
        if (10..=35).contains(&p.move_number)
            && let Some(act) = p.actual_pct
        {
            diffs.push(act - p.ideal_pct);
        }
    }
    if diffs.is_empty() {
        return ClockArchetype::Balanced;
    }
    let avg_diff = diffs.iter().sum::<f64>() / diffs.len() as f64;
    let var = if game_scores.len() >= 3 {
        let m = game_scores.iter().sum::<f64>() / game_scores.len() as f64;
        game_scores
            .iter()
            .map(|s| {
                let d = s - m;
                d * d
            })
            .sum::<f64>()
            / game_scores.len() as f64
    } else {
        0.0
    };
    let score_std = var.sqrt();
    if score_std >= 22.0 && time_trouble_rate_pct >= 25.0 {
        ClockArchetype::BoomBust
    } else if avg_diff >= 14.0 && time_trouble_rate_pct < 20.0 {
        ClockArchetype::BunnyFast
    } else if avg_diff <= -14.0 || time_trouble_rate_pct >= 45.0 {
        ClockArchetype::TurtleSlow
    } else {
        ClockArchetype::Balanced
    }
}

/// Build an instant **Quick (Clock-Only)** report across `games` matching `matches_player`
/// using the default 2-year temporal decay half-life.
#[must_use]
pub fn build_quick_report<F: Fn(&str) -> bool>(
    subject_name: &str,
    cache_key: &str,
    games: &[Game],
    games_scanned: usize,
    has_more_unscanned: bool,
    matches_player: F,
) -> ClockAnalysisReport {
    build_quick_report_with_decay(
        subject_name,
        cache_key,
        games,
        games_scanned,
        has_more_unscanned,
        ClockDecayMode::HalfLife2Years,
        matches_player,
    )
}

/// Build an instant **Quick (Clock-Only)** report with configurable temporal decay,
/// Move-1 time discounting, Move-0 baseline, and Move-41+ endgame clock analytics.
#[must_use]
pub fn build_quick_report_with_decay<F: Fn(&str) -> bool>(
    subject_name: &str,
    cache_key: &str,
    games: &[Game],
    games_scanned: usize,
    has_more_unscanned: bool,
    decay_mode: ClockDecayMode,
    matches_player: F,
) -> ClockAnalysisReport {
    const CHECKPOINTS: [u32; 12] = [5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 55, 60];
    const BASELINE_COUNT: usize = 8; // 5..=40

    // Pre-pass: gather matched games and find reference date (newest dated game) so
    // retired/historical players keep meaningful weights while active players emphasize recent years.
    struct MatchedClockEntry<'a> {
        game: &'a Game,
        target_color: Color,
        game_day: Option<f64>,
    }
    let mut matched: Vec<MatchedClockEntry<'_>> = Vec::new();
    let mut t_ref: Option<f64> = None;
    for game in games {
        let is_w = matches_player(game.white());
        let is_b = matches_player(game.black());
        if !is_w && !is_b {
            continue;
        }
        let target_color = if is_w { Color::White } else { Color::Black };
        let gd = parse_game_date_days(game.date());
        if let Some(d) = gd {
            t_ref = Some(t_ref.map_or(d, |cur| cur.max(d)));
        }
        matched.push(MatchedClockEntry {
            game,
            target_color,
            game_day: gd,
        });
    }

    let mut bucket_wsum = [0.0f64; 12];
    let mut bucket_w = [0.0f64; 12];
    let mut bucket_n = [0usize; 12];
    let mut game_scores: Vec<f64> = Vec::new();
    let mut game_weights: Vec<f64> = Vec::new();
    let mut exit_moves: Vec<(u32, f64, f64)> = Vec::new(); // (move, dt, weight)
    let mut ranked_thinks: Vec<(f64, ClockMoment)> = Vec::new();
    let mut clocked_games = 0usize;
    let mut sum_w = 0.0f64;
    let mut sum_w2 = 0.0f64;
    let mut tt_wsum = 0.0f64;

    // Endgame (move 41+) accumulators
    let mut eg_games = 0usize;
    let mut eg_sudden_death = 0usize;
    let mut eg_stage_bonus = 0usize;
    let mut eg_wsum_games = 0.0f64;
    let mut eg_tt_wsum = 0.0f64;
    let mut eg_dt_wsum = 0.0f64;
    let mut eg_dt_w = 0.0f64;
    let mut mg_dt_wsum = 0.0f64;
    let mut mg_dt_w = 0.0f64;

    for entry in &matched {
        let game = entry.game;
        let target_color = entry.target_color;
        let (stage1_moves, tc_base, inc, stage2_bonus) =
            parse_tc_stages(game.header("TimeControl"));
        let mut prev_rem = tc_base;
        let mut has_stage_bonus = stage2_bonus.is_some();
        struct PlyClk {
            mv_no: u32,
            node: usize,
            rem: f64,
            prev_rem: Option<f64>,
            dt: Option<f64>,
            mv_lbl: String,
            uci: String,
            fen: String,
        }
        let mut clocks: Vec<PlyClk> = Vec::new();
        for node in game.mainline() {
            let Some(ply) = game.nodes[node].mv.as_ref() else {
                continue;
            };
            if ply.color != target_color {
                continue;
            }
            let Some(clk) = game.nodes[node].clock else {
                continue;
            };
            let rem = clk.centis as f64 / 100.0;
            let prev_before = prev_rem;
            let jumped_up = prev_before.is_some_and(|p| ply.number >= 38 && rem > p + inc + 120.0);
            if jumped_up {
                has_stage_bonus = true;
            }
            let dt = if jumped_up {
                None
            } else {
                prev_before.map(|p| (p - rem + inc).max(0.0))
            };
            prev_rem = Some(rem);
            let mv_lbl = if ply.color == Color::White {
                format!("{}. {}", ply.number, ply.san)
            } else {
                format!("{}… {}", ply.number, ply.san)
            };
            let fen = crate::chess::Fen::from_position(
                &game.nodes[node].pos,
                crate::chess::EnPassantMode::Legal,
            )
            .to_string();
            clocks.push(PlyClk {
                mv_no: ply.number,
                node,
                rem,
                prev_rem: prev_before,
                dt,
                mv_lbl,
                uci: ply.uci.clone(),
                fen,
            });
        }
        if clocks.len() < 4 {
            continue;
        }
        let weight = match (decay_mode.half_life_days(), t_ref, entry.game_day) {
            (Some(hl), Some(tr), Some(gd)) => 0.5_f64.powf(((tr - gd).max(0.0)) / hl),
            (Some(_), Some(_), None) => 0.25,
            _ => 1.0,
        };
        clocked_games += 1;
        sum_w += weight;
        sum_w2 += weight * weight;

        // Discount Move 1 thinking / arrival delay across the entire game so the curve
        // genuinely starts at 100% on Move 0/1.
        let rem_m1 = clocks
            .iter()
            .find(|c| c.mv_no == 1)
            .map(|c| c.rem)
            .filter(|r| *r > 0.0);
        let effective_initial = match (rem_m1, tc_base) {
            (Some(r1), Some(base)) => r1.min(base),
            (Some(r1), None) => r1,
            (None, Some(base)) => base,
            (None, None) => clocks.first().map(|c| c.rem).unwrap_or(0.0),
        };
        let scale_denom = effective_initial;
        let _ = stage1_moves;
        let trouble_thresh = if effective_initial >= 2_400.0 {
            300.0
        } else if effective_initial >= 480.0 {
            30.0
        } else {
            10.0
        };
        let in_tt = clocks.iter().any(|c| c.rem <= trouble_thresh);
        if in_tt {
            tt_wsum += weight;
        }

        let mut dev_sum = 0.0f64;
        let mut dev_cnt = 0usize;
        if scale_denom > 0.0 {
            for (ci, &cp) in CHECKPOINTS.iter().enumerate() {
                if let Some(c) = clocks.iter().find(|c| c.mv_no == cp) {
                    let act_pct = (c.rem / scale_denom * 100.0).clamp(0.0, 120.0);
                    bucket_wsum[ci] += act_pct * weight;
                    bucket_w[ci] += weight;
                    bucket_n[ci] += 1;
                    if ci < BASELINE_COUNT {
                        let ideal_pct = ideal_remaining_fraction(cp, 40) * 100.0;
                        dev_sum += (act_pct - ideal_pct).abs();
                        dev_cnt += 1;
                    }
                }
            }
        }
        let mean_dev = if dev_cnt > 0 {
            dev_sum / dev_cnt as f64
        } else {
            15.0
        };
        let tt_penalty = if in_tt { 15.0 } else { 0.0 };
        game_scores.push((100.0 - mean_dev * 1.4 - tt_penalty).clamp(0.0, 100.0));
        game_weights.push(weight);

        // Endgame tracking (move 41+)
        let eg_moves: Vec<&PlyClk> = clocks.iter().filter(|c| c.mv_no > 40).collect();
        if !eg_moves.is_empty() {
            eg_games += 1;
            eg_wsum_games += weight;
            if has_stage_bonus {
                eg_stage_bonus += 1;
            } else {
                eg_sudden_death += 1;
            }
            if eg_moves.iter().any(|c| c.rem <= trouble_thresh) {
                eg_tt_wsum += weight;
            }
            for c in &eg_moves {
                if let Some(dt) = c.dt {
                    eg_dt_wsum += dt * weight;
                    eg_dt_w += weight;
                }
            }
        }
        for c in clocks.iter().filter(|c| (15..=40).contains(&c.mv_no)) {
            if let Some(dt) = c.dt {
                mg_dt_wsum += dt * weight;
                mg_dt_w += weight;
            }
        }

        // Prep exit spike detection (skip move 1)
        let min_spike = (effective_initial * 0.06).clamp(15.0, 120.0);
        let mut early_sum = 0.0;
        let mut early_cnt = 0usize;
        for c in &clocks {
            let Some(dt) = c.dt else {
                continue;
            };
            if c.mv_no == 1 {
                continue;
            }
            if (4..=25).contains(&c.mv_no) {
                let early_avg = if early_cnt > 0 {
                    (early_sum / early_cnt as f64).max(3.0)
                } else {
                    8.0
                };
                if dt >= min_spike && dt >= early_avg * 3.0 {
                    exit_moves.push((c.mv_no, dt, weight));
                    break;
                }
            }
            if c.mv_no <= 10 {
                early_sum += dt;
                early_cnt += 1;
            }
        }

        // Longest single think in this game (skip Move 1 so arrival/first-move latency isn't flagged)
        if let Some(longest) = clocks
            .iter()
            .filter(|c| c.mv_no > 1)
            .filter_map(|c| c.dt.map(|dt| (dt, c)))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            && longest.0 > 0.0
        {
            let g_lbl = format!("{} – {} ({})", game.white(), game.black(), game.date());
            let pct_of_init = if effective_initial > 0.0 {
                format!(
                    " ({:.0}% of start)",
                    longest.0 / effective_initial * 100.0
                )
            } else {
                String::new()
            };
            let rank_score = if matched.len() > 1 && decay_mode.half_life_days().is_some() {
                longest.0 * (0.35 + 0.65 * weight.sqrt())
            } else {
                longest.0
            };
            ranked_thinks.push((
                rank_score,
                ClockMoment {
                    game_label: g_lbl,
                    move_label: longest.1.mv_lbl.clone(),
                    node: longest.1.node,
                    fen: longest.1.fen.clone(),
                    tag_label: "Long Think".to_string(),
                    move_time_secs: longest.0,
                    remaining_secs: longest.1.rem,
                    complexity: None,
                    win_drop_pct: None,
                    note: format!("Longest think of the game{pct_of_init}"),
                    move_uci: Some(longest.1.uci.clone()),
                    mover_color: Some(target_color),
                    prev_remaining_secs: longest.1.prev_rem,
                    initial_secs: (effective_initial > 0.0).then_some(effective_initial),
                    increment_secs: Some(inc),
                },
            ));
        }
    }

    ranked_thinks.sort_by(|a, b| b.0.total_cmp(&a.0));
    ranked_thinks.truncate(12);
    let top_thinks: Vec<ClockMoment> = ranked_thinks.into_iter().map(|(_, m)| m).collect();

    let mut curve: Vec<CurvePoint> = Vec::with_capacity(CHECKPOINTS.len() + 1);
    if clocked_games > 0 {
        curve.push(CurvePoint {
            move_number: 0,
            ideal_pct: 100.0,
            actual_pct: Some(100.0),
            samples: clocked_games,
        });
    }
    for (i, &mv) in CHECKPOINTS.iter().enumerate() {
        let actual_pct = (bucket_w[i] > 0.0).then(|| bucket_wsum[i] / bucket_w[i]);
        curve.push(CurvePoint {
            move_number: mv,
            ideal_pct: ideal_remaining_fraction(mv, 40) * 100.0,
            actual_pct,
            samples: bucket_n[i],
        });
    }
    // Trim trailing >40 checkpoints when no endgame clocks reached them.
    while let Some(last) = curve.last() {
        if last.move_number > 40 && last.samples == 0 {
            curve.pop();
        } else {
            break;
        }
    }

    let tt_rate = if sum_w > 0.0 {
        (tt_wsum / sum_w * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let effective_games = if sum_w2 > 0.0 {
        (sum_w * sum_w) / sum_w2
    } else {
        clocked_games as f64
    };
    let ewma = if game_scores.is_empty() {
        None
    } else if decay_mode.half_life_days().is_some() && sum_w > 0.0 {
        let w_mean: f64 = game_scores
            .iter()
            .zip(game_weights.iter())
            .map(|(s, w)| s * w)
            .sum::<f64>()
            / sum_w;
        let raw_ewma = ewma_time_rating(&game_scores, 0.25).unwrap_or(w_mean);
        Some((0.75 * w_mean + 0.25 * raw_ewma).clamp(0.0, 100.0))
    } else {
        ewma_time_rating(&game_scores, 0.25)
    };
    let archetype = classify_archetype(&curve, tt_rate, &game_scores);
    let prep_exit_move = (!exit_moves.is_empty()).then(|| {
        exit_moves.sort_by_key(|&(mv, _, _)| mv);
        let total_ew: f64 = exit_moves.iter().map(|(_, _, w)| *w).sum();
        let half = total_ew * 0.5;
        let mut acc = 0.0;
        let mut med_mv = exit_moves[exit_moves.len() / 2].0;
        for &(mv, _, w) in &exit_moves {
            acc += w;
            if acc >= half {
                med_mv = mv;
                break;
            }
        }
        let avg_dt = if total_ew > 0.0 {
            exit_moves.iter().map(|(_, d, w)| d * w).sum::<f64>() / total_ew
        } else {
            exit_moves.iter().map(|(_, d, _)| *d).sum::<f64>() / exit_moves.len() as f64
        };
        (med_mv, avg_dt)
    });

    let endgame_stats = (eg_games > 0).then(|| EndgameClockStats {
        games_reaching_endgame: eg_games,
        sudden_death_games: eg_sudden_death,
        stage_bonus_games: eg_stage_bonus,
        avg_move_time_secs: (eg_dt_w > 0.0).then(|| eg_dt_wsum / eg_dt_w),
        middlegame_avg_move_time_secs: (mg_dt_w > 0.0).then(|| mg_dt_wsum / mg_dt_w),
        endgame_time_trouble_rate_pct: if eg_wsum_games > 0.0 {
            (eg_tt_wsum / eg_wsum_games * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        },
        avg_endgame_accuracy: None,
        endgame_blunders: 0,
    });

    ClockAnalysisReport {
        subject_name: subject_name.to_string(),
        cache_key: cache_key.to_string(),
        level: ClockAnalysisLevel::Quick,
        decay_mode,
        effective_games,
        games_analyzed: clocked_games,
        games_scanned,
        has_more_unscanned,
        ewma_score: ewma,
        archetype,
        time_trouble_rate_pct: tt_rate,
        prep_exit_move,
        curve,
        time_complexity_r: None,
        state_buckets: Vec::new(),
        endgame_stats,
        key_moments: top_thinks,
        generated_at_unix: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0),
    }
}

/// Enrich a [`ClockAnalysisReport`] from reviewed moves (from one or more games)
/// so Standard/Thorough runs correlate move times, complexity, and errors.
pub fn enrich_report_from_reviews(
    report: &mut ClockAnalysisReport,
    level: ClockAnalysisLevel,
    reviewed_games: &[(String, &Game, Color, Vec<MoveReview>)],
) {
    report.level = level;
    let mut xs_time = Vec::new();
    let mut ys_comp = Vec::new();
    let mut moments = Vec::new();

    let mut b_rushed = ClockStateBucket {
        label: "Rushed (ample clock)".to_string(),
        ..Default::default()
    };
    let mut b_tt = ClockStateBucket {
        label: "Time trouble".to_string(),
        ..Default::default()
    };
    let mut b_over = ClockStateBucket {
        label: "Long think / Overthink".to_string(),
        ..Default::default()
    };
    let mut b_normal = ClockStateBucket {
        label: "Normal pacing".to_string(),
        ..Default::default()
    };
    let mut acc_sums = [0.0f64; 4];
    let mut acc_cnts = [0usize; 4];
    let mut cx_sums = [0.0f64; 4];
    let mut cx_cnts = [0usize; 4];
    let mut eg_acc_sum = 0.0f64;
    let mut eg_acc_cnt = 0usize;
    let mut eg_blunders = 0usize;

    for (g_lbl, game, target_color, moves) in reviewed_games {
        let (_, tc_base, inc) = {
            let (_, b, i, _) = parse_tc_stages(game.header("TimeControl"));
            ((), b, i)
        };
        let mut median_dt = moves
            .iter()
            .filter(|m| m.color == *target_color)
            .filter_map(|m| m.move_time_secs)
            .collect::<Vec<_>>();
        median_dt.sort_by(|a, b| a.total_cmp(b));
        let med = median_dt.get(median_dt.len() / 2).copied().unwrap_or(10.0).max(2.0);
        let mut prev_rem = tc_base;

        for mov in moves.iter().filter(|m| m.color == *target_color) {
            let prev_before = prev_rem;
            if let Some(rem) = mov.clock_remaining_secs {
                prev_rem = Some(rem);
            }
            if mov.number > 40 {
                if let Some(acc) = mov.accuracy {
                    eg_acc_sum += acc;
                    eg_acc_cnt += 1;
                }
                if mov.quality == Quality::Blunder {
                    eg_blunders += 1;
                }
            }
            let Some(dt) = mov.move_time_secs else {
                continue;
            };
            if let Some(cx) = mov.complexity {
                xs_time.push((dt / med).clamp(0.0, 8.0));
                ys_comp.push(cx);
            }
            let (bucket_idx, bucket) = match mov.time_tag {
                Some(TimeManagementTag::Rushed) => (0, &mut b_rushed),
                Some(TimeManagementTag::TimeTrouble) => (1, &mut b_tt),
                Some(TimeManagementTag::Overthink) => (2, &mut b_over),
                Some(TimeManagementTag::Clutch) | None => (3, &mut b_normal),
            };
            bucket.moves += 1;
            match mov.quality {
                Quality::Inaccuracy => bucket.inaccuracies += 1,
                Quality::Mistake => bucket.mistakes += 1,
                Quality::Blunder => bucket.blunders += 1,
                _ => {}
            }
            if let Some(acc) = mov.accuracy {
                acc_sums[bucket_idx] += acc;
                acc_cnts[bucket_idx] += 1;
            }
            if let Some(cx) = mov.complexity {
                cx_sums[bucket_idx] += cx;
                cx_cnts[bucket_idx] += 1;
            }
            if let Some(tag) = mov.time_tag {
                let win_drop = mov
                    .win_before
                    .zip(mov.win_after)
                    .map(|(b, a)| (b - a).max(0.0));
                let mv_lbl = if mov.color == Color::White {
                    format!("{}. {}", mov.number, mov.san)
                } else {
                    format!("{}… {}", mov.number, mov.san)
                };
                let fen = game
                    .nodes
                    .get(mov.node)
                    .map(|n| {
                        crate::chess::Fen::from_position(&n.pos, crate::chess::EnPassantMode::Legal)
                            .to_string()
                    })
                    .unwrap_or_default();
                let rem_now = mov.clock_remaining_secs.unwrap_or(0.0);
                let inferred_prev = prev_before.or_else(|| {
                    (mov.clock_remaining_secs.is_some()).then(|| (rem_now + dt - inc).max(rem_now))
                });
                moments.push(ClockMoment {
                    game_label: g_lbl.clone(),
                    move_label: mv_lbl,
                    node: mov.node,
                    fen,
                    tag_label: tag.badge().to_string(),
                    move_time_secs: dt,
                    remaining_secs: rem_now,
                    complexity: mov.complexity,
                    win_drop_pct: win_drop,
                    note: crate::review::explain_move(mov)
                        .unwrap_or_else(|| tag.tooltip().to_string()),
                    move_uci: (!mov.played.is_empty()).then(|| mov.played.clone()),
                    mover_color: Some(mov.color),
                    prev_remaining_secs: inferred_prev,
                    initial_secs: tc_base,
                    increment_secs: Some(inc),
                });
            }
        }
    }

    if let Some(eg) = report.endgame_stats.as_mut() {
        if eg_acc_cnt > 0 {
            eg.avg_endgame_accuracy = Some(eg_acc_sum / eg_acc_cnt as f64);
        }
        eg.endgame_blunders = eg_blunders;
    }

    let finalize = |mut b: ClockStateBucket, idx: usize| -> ClockStateBucket {
        if acc_cnts[idx] > 0 {
            b.avg_accuracy = Some(acc_sums[idx] / acc_cnts[idx] as f64);
        }
        if cx_cnts[idx] > 0 {
            b.avg_complexity = Some(cx_sums[idx] / cx_cnts[idx] as f64);
        }
        b
    };

    report.time_complexity_r = pearson_correlation(&xs_time, &ys_comp);
    report.state_buckets = vec![
        finalize(b_rushed, 0),
        finalize(b_tt, 1),
        finalize(b_over, 2),
        finalize(b_normal, 3),
    ];
    if !moments.is_empty() {
        moments.sort_by(|a, b| {
            b.win_drop_pct
                .unwrap_or(0.0)
                .total_cmp(&a.win_drop_pct.unwrap_or(0.0))
                .then_with(|| b.move_time_secs.total_cmp(&a.move_time_secs))
        });
        moments.truncate(16);
        report.key_moments = moments;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ideal_curve_is_monotone_and_hits_expected_targets() {
        let m1 = ideal_remaining_fraction(1, 40);
        let m10 = ideal_remaining_fraction(10, 40);
        let m20 = ideal_remaining_fraction(20, 40);
        let m30 = ideal_remaining_fraction(30, 40);
        let m40 = ideal_remaining_fraction(40, 40);
        assert!(m1 > m10 && m10 > m20 && m20 > m30 && m30 > m40);
        assert!((0.95..=1.0).contains(&m1));
        assert!((0.80..=0.95).contains(&m10));
        assert!((0.55..=0.72).contains(&m20));
        assert!((0.24..=0.45).contains(&m30));
        assert!((0.12..=0.25).contains(&m40));
    }

    #[test]
    fn ewma_weights_recent_games_more_heavily() {
        let rating = ewma_time_rating(&[40.0, 40.0, 90.0], 0.5).unwrap();
        assert!(rating > 60.0 && rating < 70.0);
        assert!(ewma_time_rating(&[], 0.25).is_none());
    }

    #[test]
    fn complexity_suppresses_forced_and_decided_positions() {
        let pos = Chess::default();
        assert_eq!(
            compute_position_complexity(&pos, Some(Score::Cp(20)), Some(Score::Cp(15)), None, None, 1, false),
            0.0
        );
        let decided = compute_position_complexity(
            &pos,
            Some(Score::Cp(800)),
            Some(Score::Cp(100)),
            Some(Score::Cp(0)),
            Some(&DepthTrajectory {
                best_move_flips: 3,
                eval_win_stddev: 12.0,
                shallow_best_matches_final: false,
                shallow_obvious: false,
            }),
            20,
            false,
        );
        let sharp = compute_position_complexity(
            &pos,
            Some(Score::Cp(20)),
            Some(Score::Cp(-180)),
            Some(Score::Cp(-250)),
            Some(&DepthTrajectory {
                best_move_flips: 3,
                eval_win_stddev: 12.0,
                shallow_best_matches_final: false,
                shallow_obvious: false,
            }),
            20,
            false,
        );
        assert!(sharp > decided * 2.0, "sharp={sharp} should dominate decided={decided}");
        let trivial = compute_position_complexity(
            &pos,
            Some(Score::Cp(20)),
            Some(Score::Cp(-200)),
            Some(Score::Cp(-250)),
            None,
            20,
            true,
        );
        assert!(trivial <= 15.0);
    }

    #[test]
    fn quick_report_and_json_round_trip() {
        let pgn = b"[Event \"Test\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Date \"2026.01.01\"]\n[TimeControl \"900+10\"]\n\n\
1. e4 {[%clk 0:14:55]} 1... e5 {[%clk 0:14:55]} \
2. Nf3 {[%clk 0:14:50]} 2... Nc6 {[%clk 0:14:50]} \
3. Bb5 {[%clk 0:14:40]} 3... a6 {[%clk 0:14:40]} \
4. Ba4 {[%clk 0:14:30]} 4... Nf6 {[%clk 0:14:30]} \
5. O-O {[%clk 0:12:00]} 5... Be7 {[%clk 0:14:20]} *\n";
        let games = crate::domain::parse_pgn(pgn).unwrap();
        let rep = build_quick_report("Alice", "alice-test", &games, 1, false, |n| n == "Alice");
        assert_eq!(rep.games_analyzed, 1);
        assert!(rep.ewma_score.is_some());
        let json = rep.to_json();
        let parsed = ClockAnalysisReport::from_json(&json).unwrap();
        assert_eq!(parsed.subject_name, "Alice");
        assert_eq!(parsed.games_analyzed, 1);
        assert!(rep.to_markdown().contains("Remaining Clock Curve"));
    }

    #[test]
    fn move_zero_starts_at_100_and_discounts_move_one_latency() {
        // Player arrives 3 minutes late / spends 3 min on Move 1 in a 15+0 game (900s -> 720s).
        // Move 5 at 648s should therefore be 90% of effective start (720s), not 72% of 900s!
        let pgn = b"[Event \"Late\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Date \"2026.05.01\"]\n[TimeControl \"900+0\"]\n\n\
1. e4 {[%clk 0:12:00]} 1... e5 {[%clk 0:15:00]} \
2. Nf3 {[%clk 0:11:50]} 2... Nc6 {[%clk 0:14:50]} \
3. Bb5 {[%clk 0:11:30]} 3... a6 {[%clk 0:14:40]} \
4. Ba4 {[%clk 0:11:10]} 4... Nf6 {[%clk 0:14:30]} \
5. O-O {[%clk 0:10:48]} 5... Be7 {[%clk 0:14:20]} *\n";
        let games = crate::domain::parse_pgn(pgn).unwrap();
        let rep = build_quick_report("Alice", "alice-m1", &games, 1, false, |n| n == "Alice");
        assert_eq!(rep.curve[0].move_number, 0);
        assert_eq!(rep.curve[0].actual_pct, Some(100.0));
        let p5 = rep.curve.iter().find(|p| p.move_number == 5).unwrap();
        let act5 = p5.actual_pct.unwrap();
        assert!((act5 - 90.0).abs() < 1.0, "expected ~90% after discounting move 1, got {act5}");
        // Longest think must skip Move 1 (so 5. O-O = 22s, not 1. e4 = 180s).
        let top = &rep.key_moments[0];
        assert_eq!(top.move_label, "5. O-O");
        assert_eq!(top.move_uci.as_deref(), Some("e1g1"));
        assert_eq!(top.mover_color, Some(Color::White));
        assert!((top.move_time_secs - 22.0).abs() < 0.5);
        assert!((top.prev_remaining_secs.unwrap() - 670.0).abs() < 0.5);
        assert!((top.remaining_secs - 648.0).abs() < 0.5);
    }

    #[test]
    fn temporal_decay_downweights_decade_old_game_and_tracks_neff() {
        // Old game (2016): burns down to 10% by move 5 (severe trouble).
        // Recent game (2026): calm pacing at 95% by move 5.
        let pgn = b"[Event \"Old\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Date \"2016.01.01\"]\n[TimeControl \"600+0\"]\n\n\
1. e4 {[%clk 0:10:00]} 1... e5 {[%clk 0:10:00]} \
2. Nf3 {[%clk 0:06:00]} 2... Nc6 {[%clk 0:09:50]} \
3. Bb5 {[%clk 0:04:00]} 3... a6 {[%clk 0:09:40]} \
4. Ba4 {[%clk 0:02:00]} 4... Nf6 {[%clk 0:09:30]} \
5. O-O {[%clk 0:01:00]} 5... Be7 {[%clk 0:09:20]} *\n\n\
[Event \"New\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Date \"2026.01.01\"]\n[TimeControl \"600+0\"]\n\n\
1. e4 {[%clk 0:10:00]} 1... e5 {[%clk 0:10:00]} \
2. Nf3 {[%clk 0:09:55]} 2... Nc6 {[%clk 0:09:50]} \
3. Bb5 {[%clk 0:09:50]} 3... a6 {[%clk 0:09:40]} \
4. Ba4 {[%clk 0:09:40]} 4... Nf6 {[%clk 0:09:30]} \
5. O-O {[%clk 0:09:30]} 5... Be7 {[%clk 0:09:20]} *\n";
        let games = crate::domain::parse_pgn(pgn).unwrap();
        let decayed = build_quick_report_with_decay(
            "Alice",
            "d",
            &games,
            2,
            false,
            ClockDecayMode::HalfLife2Years,
            |n| n == "Alice",
        );
        let equal = build_quick_report_with_decay(
            "Alice",
            "e",
            &games,
            2,
            false,
            ClockDecayMode::AllEqual,
            |n| n == "Alice",
        );
        let d5 = decayed.curve.iter().find(|p| p.move_number == 5).unwrap().actual_pct.unwrap();
        let e5 = equal.curve.iter().find(|p| p.move_number == 5).unwrap().actual_pct.unwrap();
        assert!(d5 > 90.0, "recent game should dominate decayed curve: {d5}");
        assert!(e5 < 60.0, "equal weighting should average old & new: {e5}");
        assert!(decayed.effective_games < 1.2);
        assert!((equal.effective_games - 2.0).abs() < 0.01);
    }

    #[test]
    fn endgame_stats_distinguish_sudden_death_and_stage_bonus_and_round_trip() {
        assert_eq!(
            parse_tc_stages(Some("40/5400+30:1800+30")),
            (Some(40), Some(5400.0), 30.0, Some(1800.0))
        );
        assert_eq!(
            format_clock_readout(173.0),
            "2:53"
        );
        assert_eq!(
            format_clock_readout(3665.0),
            "1:01:05"
        );
        assert_eq!(
            format_spent_duration(93.0),
            "1:33"
        );
        assert_eq!(
            format_spent_duration(47.0),
            "47s"
        );
        assert_eq!(
            format_spent_duration(4320.0),
            "1h 12m"
        );

        let mut pgn = String::from(
            "[Event \"EG\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Date \"2026.06.01\"]\n[TimeControl \"40/5400+30:1800+30\"]\n\n",
        );
        for mv in 1..=46u32 {
            let w_rem = if mv <= 40 { 5400 - mv * 60 } else { 4800 - (mv - 40) * 60 };
            let (ws, bs) = if mv % 2 == 1 { ("Nf3", "Nf6") } else { ("Ng1", "Ng8") };
            pgn.push_str(&format!(
                "{mv}. {ws} {{[%clk {}]}} {mv}... {bs} {{[%clk {}]}} ",
                format_clock_readout(w_rem as f64),
                format_clock_readout(w_rem as f64),
            ));
        }
        pgn.push_str("*\n");
        let games = crate::domain::parse_pgn(pgn.as_bytes()).unwrap();
        let rep = build_quick_report("Alice", "alice-eg", &games, 1, false, |n| n == "Alice");
        assert!(
            rep.curve.iter().any(|p| p.move_number == 45 && p.samples == 1),
            "curve should extend to move 45 when endgame clocks exist"
        );
        let eg = rep.endgame_stats.as_ref().expect("endgame_stats populated");
        assert_eq!(eg.games_reaching_endgame, 1);
        assert_eq!(eg.stage_bonus_games, 1);
        assert_eq!(eg.sudden_death_games, 0);

        let json = rep.to_json();
        let parsed = ClockAnalysisReport::from_json(&json).unwrap();
        assert_eq!(parsed.endgame_stats, rep.endgame_stats);
        assert_eq!(parsed.decay_mode, rep.decay_mode);
        assert_eq!(parsed.key_moments[0].prev_remaining_secs, rep.key_moments[0].prev_remaining_secs);
        assert!(rep.to_markdown().contains("Endgame Clock Usage (Move 41+)"));
    }
}
