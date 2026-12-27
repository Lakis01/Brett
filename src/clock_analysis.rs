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
    /// Deep engine pass (Depth 16, MultiPV 3 on subject / MultiPV 2 on opponent + depth-flip instability).
    Thorough,
}

impl ClockAnalysisLevel {
    pub const ALL: [Self; 3] = [Self::Quick, Self::Standard, Self::Thorough];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Quick => "Quick (Clock-Only)",
            Self::Standard => "Standard (Depth 12)",
            Self::Thorough => "Thorough (Depth 16)",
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
            Self::Thorough => Some(16),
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
    pub const fn default_games(self) -> usize {
        match self {
            Self::Quick => 120,
            Self::Standard => 20,
            Self::Thorough => 15,
        }
    }

    #[must_use]
    pub const fn max_games(self) -> usize {
        self.default_games()
    }

    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Quick => {
                "Instant clock-only curve, phase markers, peer comparison, EWMA score, and top long thinks. No engine needed."
            }
            Self::Standard => {
                "Depth 12 · MultiPV 3 on your turns / MultiPV 2 on opponent turns (reuses analysis.db cache). Adds complexity & error correlation."
            }
            Self::Thorough => {
                "Depth 16 · MultiPV 3 on your turns / MultiPV 2 on opponent turns + depth-flip instability & smart opening skip. Auto-saved when done."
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

/// Classical piece phase summing both sides (`N/B = 1, R = 2, Q = 4`; start = `24`).
#[must_use]
pub fn board_piece_phase(pos: &Chess) -> u32 {
    let board = pos.board();
    let mut phase = 0u32;
    for (role, w) in [
        (Role::Knight, 1u32),
        (Role::Bishop, 1),
        (Role::Rook, 2),
        (Role::Queen, 4),
    ] {
        phase += (board.colored_pieces_mask(Color::White, role)
            | board.colored_pieces_mask(Color::Black, role))
        .count_ones()
            * w;
    }
    phase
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
    pub peer_avg_accuracy: Option<f64>,
    pub peer_move_share_pct: Option<f64>,
}

/// Source used to derive the rating-group peer baseline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PeerBaselineSource {
    /// Derived from live opponent / same-database clocked games in the matching rating window.
    LiveCohort,
    /// Empirical rating-band reference norms (used when live sample < 8).
    #[default]
    RatingNorms,
    /// Blended combination of live cohort statistics and rating-band norms.
    Blended,
}

impl PeerBaselineSource {
    #[must_use]
    pub const fn config_value(self) -> &'static str {
        match self {
            Self::LiveCohort => "live",
            Self::RatingNorms => "norms",
            Self::Blended => "blended",
        }
    }

    #[must_use]
    pub fn from_config(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "live" => Self::LiveCohort,
            "blended" => Self::Blended,
            _ => Self::RatingNorms,
        }
    }

    #[must_use]
    pub fn label(self, live_count: usize) -> String {
        match self {
            Self::LiveCohort => format!("Live: {live_count} peer games"),
            Self::RatingNorms => "Rating-band reference norms".to_string(),
            Self::Blended => format!("Blended ({live_count} live + norms)"),
        }
    }
}

/// Semantic polarity for interpreting whether higher or lower values vs peers are preferable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PeerMetricPolarity {
    HigherBetter,
    LowerBetter,
    #[default]
    NeutralBalance,
}

impl PeerMetricPolarity {
    #[must_use]
    pub const fn config_value(self) -> &'static str {
        match self {
            Self::HigherBetter => "higher",
            Self::LowerBetter => "lower",
            Self::NeutralBalance => "neutral",
        }
    }

    #[must_use]
    pub fn from_config(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "higher" => Self::HigherBetter,
            "lower" => Self::LowerBetter,
            _ => Self::NeutralBalance,
        }
    }
}

/// One metric comparing the subject player against their rating-group peer mean.
#[derive(Clone, Debug, PartialEq)]
pub struct PeerMetricComparison {
    pub id: String,
    pub label: String,
    pub player_value: f64,
    pub peer_mean: f64,
    pub peer_std: f64,
    pub z_score: f64,
    pub unit: String,
    pub polarity: PeerMetricPolarity,
    pub summary_tag: String,
    pub detail: String,
    pub engine_derived: bool,
}

/// Aggregated peer rating-group comparison shown in the diverging bar chart and clock curve.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PeerClockComparison {
    pub player_elo: Option<u16>,
    pub rating_band_label: String,
    pub source: PeerBaselineSource,
    pub live_peer_games: usize,
    pub peer_curve: Vec<(u32, f64)>,
    pub metrics: Vec<PeerMetricComparison>,
    pub takeaway: String,
}

/// Single move sample for the interactive Time vs. Position Complexity scatter plot.
#[derive(Clone, Debug, PartialEq)]
pub struct ClockScatterPoint {
    pub game_label: String,
    pub move_label: String,
    pub node: usize,
    pub fen: String,
    pub complexity: f64,
    pub rel_time: f64,
    pub move_time_secs: f64,
    pub remaining_secs: f64,
    /// `0=Best/Good`, `1=Inaccuracy`, `2=Mistake`, `3=Blunder`.
    pub quality_code: u8,
    pub win_drop_pct: f64,
    /// `0=None`, `1=Rushed`, `2=Overthink`, `3=TimeTrouble`, `4=Clutch`.
    pub tag_code: u8,
}

/// Pre-run duration and cache-hit estimate before launching an engine clock analysis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EngineRunEstimate {
    pub games_selected: usize,
    pub total_available: usize,
    pub total_positions: usize,
    pub cached_positions: usize,
    pub positions_to_search: usize,
    pub min_secs: f64,
    pub max_secs: f64,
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
    pub engine_games_analyzed: usize,
    pub has_more_unscanned: bool,
    pub ewma_score: Option<f64>,
    pub archetype: ClockArchetype,
    pub time_trouble_rate_pct: f64,
    pub prep_exit_move: Option<(u32, f64)>,
    pub endgame_start_move: Option<u32>,
    pub curve: Vec<CurvePoint>,
    /// Pearson correlation `r ∈ [-1, 1]` between normalized move time and position complexity.
    pub time_complexity_r: Option<f64>,
    pub state_buckets: Vec<ClockStateBucket>,
    pub scatter_points: Vec<ClockScatterPoint>,
    pub peer_comparison: Option<PeerClockComparison>,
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
            "engine_games_analyzed": self.engine_games_analyzed,
            "has_more_unscanned": self.has_more_unscanned,
            "ewma_score": self.ewma_score,
            "archetype": self.archetype.config_value(),
            "time_trouble_rate_pct": self.time_trouble_rate_pct,
            "prep_exit_move": self.prep_exit_move.map(|(m, s)| json!([m, s])),
            "endgame_start_move": self.endgame_start_move,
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
                "peer_avg_accuracy": b.peer_avg_accuracy,
                "peer_move_share_pct": b.peer_move_share_pct,
            })).collect::<Vec<_>>(),
            "scatter_points": self.scatter_points.iter().map(|pt| json!({
                "game_label": pt.game_label,
                "move_label": pt.move_label,
                "node": pt.node,
                "fen": pt.fen,
                "complexity": pt.complexity,
                "rel_time": pt.rel_time,
                "move_time_secs": pt.move_time_secs,
                "remaining_secs": pt.remaining_secs,
                "quality_code": pt.quality_code,
                "win_drop_pct": pt.win_drop_pct,
                "tag_code": pt.tag_code,
            })).collect::<Vec<_>>(),
            "peer_comparison": self.peer_comparison.as_ref().map(|pc| json!({
                "player_elo": pc.player_elo,
                "rating_band_label": pc.rating_band_label,
                "source": pc.source.config_value(),
                "live_peer_games": pc.live_peer_games,
                "peer_curve": pc.peer_curve.iter().map(|(m, v)| json!([m, v])).collect::<Vec<_>>(),
                "metrics": pc.metrics.iter().map(|m| json!({
                    "id": m.id,
                    "label": m.label,
                    "player_value": m.player_value,
                    "peer_mean": m.peer_mean,
                    "peer_std": m.peer_std,
                    "z_score": m.z_score,
                    "unit": m.unit,
                    "polarity": m.polarity.config_value(),
                    "summary_tag": m.summary_tag,
                    "detail": m.detail,
                    "engine_derived": m.engine_derived,
                })).collect::<Vec<_>>(),
                "takeaway": pc.takeaway,
            })),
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
        let endgame_start_move = v
            .get("endgame_start_move")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok());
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
                            peer_avg_accuracy: b.get("peer_avg_accuracy").and_then(Value::as_f64),
                            peer_move_share_pct: b
                                .get("peer_move_share_pct")
                                .and_then(Value::as_f64),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let scatter_points = v
            .get("scatter_points")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|pt| {
                        Some(ClockScatterPoint {
                            game_label: pt.get("game_label")?.as_str()?.to_string(),
                            move_label: pt.get("move_label")?.as_str()?.to_string(),
                            node: pt.get("node").and_then(Value::as_u64).unwrap_or(0) as usize,
                            fen: pt.get("fen")?.as_str()?.to_string(),
                            complexity: pt.get("complexity")?.as_f64()?,
                            rel_time: pt.get("rel_time")?.as_f64()?,
                            move_time_secs: pt
                                .get("move_time_secs")
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0),
                            remaining_secs: pt
                                .get("remaining_secs")
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0),
                            quality_code: pt
                                .get("quality_code")
                                .and_then(Value::as_u64)
                                .unwrap_or(0) as u8,
                            win_drop_pct: pt
                                .get("win_drop_pct")
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0),
                            tag_code: pt.get("tag_code").and_then(Value::as_u64).unwrap_or(0) as u8,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let peer_comparison = v.get("peer_comparison").and_then(|pc| {
            if pc.is_null() {
                return None;
            }
            let player_elo = pc
                .get("player_elo")
                .and_then(Value::as_u64)
                .and_then(|n| u16::try_from(n).ok());
            let rating_band_label = pc
                .get("rating_band_label")
                .and_then(Value::as_str)
                .unwrap_or("All peers")
                .to_string();
            let source = pc
                .get("source")
                .and_then(Value::as_str)
                .map(PeerBaselineSource::from_config)
                .unwrap_or_default();
            let live_peer_games = pc
                .get("live_peer_games")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let peer_curve = pc
                .get("peer_curve")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|p| {
                            let pair = p.as_array()?;
                            Some((u32::try_from(pair.first()?.as_u64()?).ok()?, pair.get(1)?.as_f64()?))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let metrics = pc
                .get("metrics")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| {
                            Some(PeerMetricComparison {
                                id: m.get("id")?.as_str()?.to_string(),
                                label: m.get("label")?.as_str()?.to_string(),
                                player_value: m.get("player_value")?.as_f64()?,
                                peer_mean: m.get("peer_mean")?.as_f64()?,
                                peer_std: m.get("peer_std").and_then(Value::as_f64).unwrap_or(1.0),
                                z_score: m.get("z_score").and_then(Value::as_f64).unwrap_or(0.0),
                                unit: m
                                    .get("unit")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                polarity: m
                                    .get("polarity")
                                    .and_then(Value::as_str)
                                    .map(PeerMetricPolarity::from_config)
                                    .unwrap_or_default(),
                                summary_tag: m
                                    .get("summary_tag")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                detail: m
                                    .get("detail")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                engine_derived: m
                                    .get("engine_derived")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let takeaway = pc
                .get("takeaway")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Some(PeerClockComparison {
                player_elo,
                rating_band_label,
                source,
                live_peer_games,
                peer_curve,
                metrics,
                takeaway,
            })
        });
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
            engine_games_analyzed: v
                .get("engine_games_analyzed")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize,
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
            endgame_start_move,
            curve,
            time_complexity_r: v.get("time_complexity_r").and_then(Value::as_f64),
            state_buckets,
            scatter_points,
            peer_comparison,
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
        if let Some(eg_mv) = self.endgame_start_move {
            out.push_str(&format!(
                "- **Avg Endgame Start (phase ≤ 8):** Move {eg_mv}\n"
            ));
        }
        if let Some(r) = self.time_complexity_r {
            out.push_str(&format!(
                "- **Time–Complexity Alignment (Pearson r):** {r:+.2}\n"
            ));
        }
        if let Some(pc) = &self.peer_comparison
            && !pc.metrics.is_empty()
        {
            out.push_str(&format!(
                "\n## Peer Comparison (vs. {}, {})\n\n",
                pc.rating_band_label,
                pc.source.label(pc.live_peer_games)
            ));
            out.push_str("| Behavior | You | Peer Mean | Tendency |\n|---|---:|---:|---|\n");
            for m in &pc.metrics {
                out.push_str(&format!(
                    "| {} | {} | {} | {} |\n",
                    m.label,
                    format_peer_value(m.player_value, &m.unit),
                    format_peer_value(m.peer_mean, &m.unit),
                    m.summary_tag
                ));
            }
            if !pc.takeaway.is_empty() {
                out.push_str(&format!("\n> **Insight:** {}\n", pc.takeaway));
            }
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

fn format_peer_value(v: f64, unit: &str) -> String {
    match unit {
        "%" => format!("{v:.1}%"),
        "moves" => format!("Mv {v:.1}"),
        "r" => format!("{v:+.2}"),
        "" => format!("{v:+.2}"),
        u => format!("{v:.1} {u}"),
    }
}

/// Human-readable rating band label (`2000–2199 Elo`, `<1200 Elo`, `2600+ Elo`, or `All peers`).
#[must_use]
pub fn rating_band_label(elo: Option<u16>) -> String {
    match elo {
        Some(e) if e < 1200 => "<1200 Elo".to_string(),
        Some(e) if e >= 2600 => "2600+ Elo".to_string(),
        Some(e) => {
            let lo = (e / 200) * 200;
            format!("{lo}–{} Elo", lo + 199)
        }
        None => "All peers".to_string(),
    }
}

/// Leading rapid opening plies to skip during clock-analysis engine runs (capped at 6).
#[must_use]
pub fn fast_opening_skip_plies(game: &Game) -> usize {
    let mainline = game.mainline();
    if mainline.len() <= 8 {
        return 0;
    }
    let max_skip = 6usize.min(mainline.len().saturating_sub(4));
    let (_, tc_base, inc, _) = parse_tc_stages(game.header("TimeControl"));
    let mut prev_w = tc_base;
    let mut prev_b = tc_base;
    let mut skip = 0usize;
    for &node in mainline.iter().take(max_skip) {
        let Some(ply) = game.nodes[node].mv.as_ref() else {
            break;
        };
        let slot = match ply.color {
            Color::White => &mut prev_w,
            Color::Black => &mut prev_b,
        };
        let Some(clk) = game.nodes[node].clock else {
            if ply.number <= 1 {
                skip += 1;
                continue;
            }
            break;
        };
        let rem = clk.centis as f64 / 100.0;
        let dt = slot.map(|p| (p - rem + inc).max(0.0));
        *slot = Some(rem);
        if ply.number <= 1 || dt.is_some_and(|d| d < 8.0) {
            skip += 1;
        } else {
            break;
        }
    }
    skip
}

/// Estimate total positions, cache hits, and rough wall-clock duration range
/// before starting a Standard/Thorough engine clock analysis run.
#[must_use]
pub fn estimate_engine_run(
    games: &[(String, Game, Color)],
    level: ClockAnalysisLevel,
    game_limit: Option<usize>,
    threads: usize,
    cache: Option<&crate::analysis_cache::AnalysisCacheHandle>,
    observed_secs_per_ply: Option<f64>,
) -> Option<EngineRunEstimate> {
    let target_depth = level.engine_depth()?;
    if games.is_empty() {
        return None;
    }
    let n = game_limit
        .unwrap_or_else(|| level.max_games())
        .min(games.len())
        .max(1);
    let start = games.len().saturating_sub(n);
    let selected = &games[start..];

    let mut total_positions = 0usize;
    let mut cached_positions = 0usize;
    for (_, g, _) in selected {
        let mainline = g.mainline();
        let skip = fast_opening_skip_plies(g).min(mainline.len());
        let nodes_iter = if mainline.is_empty() {
            vec![0usize]
        } else if skip >= mainline.len() {
            Vec::new()
        } else if skip == 0 {
            let mut v = Vec::with_capacity(mainline.len() + 1);
            v.push(0);
            v.extend_from_slice(&mainline);
            v
        } else {
            let mut v = Vec::with_capacity(mainline.len() - skip + 1);
            v.push(mainline[skip - 1]);
            v.extend_from_slice(&mainline[skip..]);
            v
        };
        total_positions += nodes_iter.len();
        if let Some(c) = cache {
            for node in nodes_iter {
                let hash = g.nodes[node].pos.position_hash();
                let entries = c.query_position(hash);
                if entries.iter().any(|e| {
                    e.multipv == 1
                        && e.depth >= target_depth
                        && matches!(
                            e.engine_family,
                            crate::analysis_cache::EngineFamily::Stockfish
                                | crate::analysis_cache::EngineFamily::Generic
                        )
                }) {
                    cached_positions += 1;
                }
            }
        }
    }
    let positions_to_search = total_positions.saturating_sub(cached_positions);
    let t_scale = (threads.max(1) as f64 / 4.0).powf(0.55).clamp(0.45, 2.5);
    let (spp_lo, spp_hi) = if let Some(obs) = observed_secs_per_ply.filter(|v| *v > 0.005) {
        (obs * 0.75, obs * 1.35)
    } else if target_depth <= 12 {
        (0.045 / t_scale, 0.11 / t_scale)
    } else {
        (0.24 / t_scale, 0.60 / t_scale)
    };
    Some(EngineRunEstimate {
        games_selected: selected.len(),
        total_available: games.len(),
        total_positions,
        cached_positions,
        positions_to_search,
        min_secs: spp_lo * positions_to_search as f64,
        max_secs: spp_hi * positions_to_search as f64,
    })
}

fn parse_elo_header(raw: Option<&str>) -> Option<u16> {
    raw?.trim().parse::<u16>().ok().filter(|&e| (400..=3500).contains(&e))
}

#[derive(Clone, Debug)]
struct SideClockFeatures {
    elo: Option<u16>,
    cp_pcts: [Option<f64>; 12],
    in_time_trouble: bool,
    prep_exit_move: Option<u32>,
    deep_tank_rate_pct: f64,
    fast_mg_rush_rate_pct: f64,
    pacing_cv: f64,
}

fn extract_side_clock_features(game: &Game, side: Color) -> Option<SideClockFeatures> {
    const CHECKPOINTS: [u32; 12] = [5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 55, 60];
    let (_, tc_base, inc, _) = parse_tc_stages(game.header("TimeControl"));
    let mut prev_rem = tc_base;
    let mut pts: Vec<(u32, f64, Option<f64>, Option<f64>)> = Vec::new();
    for node in game.mainline() {
        let Some(ply) = game.nodes[node].mv.as_ref() else {
            continue;
        };
        if ply.color != side {
            continue;
        }
        let Some(clk) = game.nodes[node].clock else {
            continue;
        };
        let rem = clk.centis as f64 / 100.0;
        let prev_before = prev_rem;
        let jumped_up = prev_before.is_some_and(|p| ply.number >= 38 && rem > p + inc + 120.0);
        let dt = if jumped_up {
            None
        } else {
            prev_before.map(|p| (p - rem + inc).max(0.0))
        };
        prev_rem = Some(rem);
        pts.push((ply.number, rem, prev_before, dt));
    }
    if pts.len() < 4 {
        return None;
    }
    let rem_m1 = pts
        .iter()
        .find(|(m, _, _, _)| *m == 1)
        .map(|(_, r, _, _)| *r)
        .filter(|r| *r > 0.0);
    let effective_initial = match (rem_m1, tc_base) {
        (Some(r1), Some(base)) => r1.min(base),
        (Some(r1), None) => r1,
        (None, Some(base)) => base,
        (None, None) => pts.first().map(|(_, r, _, _)| *r).unwrap_or(0.0),
    };
    let trouble_thresh = if effective_initial >= 2_400.0 {
        300.0
    } else if effective_initial >= 480.0 {
        30.0
    } else {
        10.0
    };
    let in_time_trouble = pts.iter().any(|(_, r, _, _)| *r <= trouble_thresh);

    let mut cp_pcts = [None; 12];
    if effective_initial > 0.0 {
        for (ci, &cp) in CHECKPOINTS.iter().enumerate() {
            if let Some((_, rem, _, _)) = pts.iter().find(|(m, _, _, _)| *m == cp) {
                cp_pcts[ci] = Some((*rem / effective_initial * 100.0).clamp(0.0, 120.0));
            }
        }
    }

    let mut dts_non_m1: Vec<f64> = pts
        .iter()
        .filter(|(m, _, _, _)| *m > 1)
        .filter_map(|(_, _, _, dt)| *dt)
        .collect();
    dts_non_m1.sort_by(|a, b| a.total_cmp(b));
    let med = dts_non_m1
        .get(dts_non_m1.len() / 2)
        .copied()
        .unwrap_or(10.0)
        .max(2.0);

    let mut non_m1_total = 0usize;
    let mut deep_tanks = 0usize;
    let mut mg_total = 0usize;
    let mut mg_rush = 0usize;
    let mut cv_dts = Vec::new();
    let tc_fast_cap = if effective_initial >= 2_400.0 {
        8.0
    } else if effective_initial >= 480.0 {
        3.0
    } else {
        1.5
    };
    for &(mv_no, rem, prev_opt, dt_opt) in &pts {
        let Some(dt) = dt_opt else {
            continue;
        };
        if mv_no == 1 {
            continue;
        }
        non_m1_total += 1;
        if let Some(prev) = prev_opt
            && prev > 0.0
            && dt >= (med * 3.0).max(15.0)
            && (dt / prev) >= 0.08
        {
            deep_tanks += 1;
        }
        if (11..=35).contains(&mv_no) {
            mg_total += 1;
            if dt <= (med * 0.35).max(3.0)
                && dt <= tc_fast_cap
                && rem > effective_initial * 0.35
            {
                mg_rush += 1;
            }
        }
        if (5..=40).contains(&mv_no) {
            cv_dts.push(dt);
        }
    }
    let pacing_cv = if cv_dts.len() >= 4 {
        let mean = cv_dts.iter().sum::<f64>() / cv_dts.len() as f64;
        if mean > 0.5 {
            let var = cv_dts
                .iter()
                .map(|x| {
                    let d = x - mean;
                    d * d
                })
                .sum::<f64>()
                / cv_dts.len() as f64;
            (var.sqrt() / mean).clamp(0.0, 4.0)
        } else {
            0.0
        }
    } else {
        0.0
    };

    let min_spike = (effective_initial * 0.06).clamp(15.0, 120.0);
    let mut early_sum = 0.0;
    let mut early_cnt = 0usize;
    let mut prep_exit_move = None;
    for &(mv_no, _, _, dt_opt) in &pts {
        let Some(dt) = dt_opt else {
            continue;
        };
        if mv_no == 1 {
            continue;
        }
        if (4..=25).contains(&mv_no) {
            let early_avg = if early_cnt > 0 {
                (early_sum / early_cnt as f64).max(3.0)
            } else {
                8.0
            };
            if dt >= min_spike && dt >= early_avg * 3.0 {
                prep_exit_move = Some(mv_no);
                break;
            }
        }
        if mv_no <= 10 {
            early_sum += dt;
            early_cnt += 1;
        }
    }

    let elo = match side {
        Color::White => parse_elo_header(game.header("WhiteElo")),
        Color::Black => parse_elo_header(game.header("BlackElo")),
    };
    Some(SideClockFeatures {
        elo,
        cp_pcts,
        in_time_trouble,
        prep_exit_move,
        deep_tank_rate_pct: if non_m1_total > 0 {
            deep_tanks as f64 / non_m1_total as f64 * 100.0
        } else {
            0.0
        },
        fast_mg_rush_rate_pct: if mg_total > 0 {
            mg_rush as f64 / mg_total as f64 * 100.0
        } else {
            0.0
        },
        pacing_cv,
    })
}

/// Smooth empirical rating-band clock norms `(mean, std)` used as fallback/blending
/// when live peer samples are small (< 8 games).
#[derive(Clone, Copy, Debug)]
struct RatingBandNorms {
    move20_reserve: (f64, f64),
    prep_depth: (f64, f64),
    deep_tank_rate: (f64, f64),
    fast_mg_rush_rate: (f64, f64),
    time_trouble_rate: (f64, f64),
    overthink_engine_pct: (f64, f64),
    rush_engine_pct: (f64, f64),
    clutch_engine_pct: (f64, f64),
    complexity_r: (f64, f64),
}

fn rating_band_clock_norms(elo: Option<u16>) -> RatingBandNorms {
    let e = elo.unwrap_or(1900) as f64;
    // Normalized skill factor t ∈ [0, 1] spanning 1200 -> 2600 Elo.
    let t = ((e - 1200.0) / 1400.0).clamp(0.0, 1.0);
    RatingBandNorms {
        move20_reserve: (68.0 - 10.0 * t, 14.0),
        prep_depth: (5.5 + 8.0 * t, 3.2),
        deep_tank_rate: (9.5 - 2.0 * t, 4.5),
        fast_mg_rush_rate: (16.0 - 8.5 * t, 7.5),
        time_trouble_rate: (36.0 - 10.0 * t, 16.0),
        overthink_engine_pct: (6.5 - 2.5 * t, 3.2),
        rush_engine_pct: (8.0 - 4.0 * t, 3.5),
        clutch_engine_pct: (4.5 + 4.5 * t, 3.0),
        complexity_r: (0.14 + 0.24 * t, 0.16),
    }
}

fn mean_std(vals: &[f64]) -> Option<(f64, f64)> {
    if vals.is_empty() {
        return None;
    }
    let m = vals.iter().sum::<f64>() / vals.len() as f64;
    let var = if vals.len() >= 3 {
        vals.iter()
            .map(|v| {
                let d = v - m;
                d * d
            })
            .sum::<f64>()
            / vals.len() as f64
    } else {
        0.0
    };
    Some((m, var.sqrt()))
}

#[allow(clippy::too_many_arguments)]
fn build_peer_metric(
    id: &str,
    label: &str,
    player_value: f64,
    peer_mean: f64,
    peer_std: f64,
    unit: &str,
    polarity: PeerMetricPolarity,
    low_tag: &str,
    high_tag: &str,
    detail: String,
    engine_derived: bool,
) -> PeerMetricComparison {
    let safe_std = peer_std.max(0.5);
    let z = ((player_value - peer_mean) / safe_std).clamp(-3.0, 3.0);
    let summary_tag = if z.abs() < 0.45 {
        "On par".to_string()
    } else if z > 0.0 {
        high_tag.to_string()
    } else {
        low_tag.to_string()
    };
    PeerMetricComparison {
        id: id.to_string(),
        label: label.to_string(),
        player_value,
        peer_mean,
        peer_std: safe_std,
        z_score: z,
        unit: unit.to_string(),
        polarity,
        summary_tag,
        detail,
        engine_derived,
    }
}

fn compose_peer_takeaway(band: &str, metrics: &[PeerMetricComparison]) -> String {
    let mut notable: Vec<&PeerMetricComparison> = metrics
        .iter()
        .filter(|m| m.z_score.abs() >= 0.65)
        .collect();
    notable.sort_by(|a, b| b.z_score.abs().total_cmp(&a.z_score.abs()));
    if notable.is_empty() {
        return format!(
            "Clock habits closely match the {band} mean across pacing, prep depth, and time-trouble exposure."
        );
    }
    let parts: Vec<String> = notable
        .into_iter()
        .take(3)
        .map(|m| {
            let diff = m.player_value - m.peer_mean;
            let diff_s = match m.unit.as_str() {
                "%" => format!("{diff:+.1}%"),
                "moves" => format!("{diff:+.1} mv"),
                "r" | "" => format!("{diff:+.2}"),
                u => format!("{diff:+.1} {u}"),
            };
            format!("{} ({diff_s})", m.summary_tag.to_lowercase())
        })
        .collect();
    format!("Compared to {band} peers: {}.", parts.join(", "))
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
    build_quick_report_full(
        subject_name,
        cache_key,
        games,
        games_scanned,
        has_more_unscanned,
        decay_mode,
        None,
        &[],
        matches_player,
    )
}

/// Build an instant **Quick (Clock-Only)** report with temporal decay, chess-phase
/// endgame boundary detection, and apples-to-apples rating-group peer comparison.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn build_quick_report_full<F: Fn(&str) -> bool>(
    subject_name: &str,
    cache_key: &str,
    games: &[Game],
    games_scanned: usize,
    has_more_unscanned: bool,
    decay_mode: ClockDecayMode,
    subject_elo_hint: Option<u16>,
    extra_peer_games: &[Game],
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
    let mut endgame_starts: Vec<(u32, f64)> = Vec::new(); // (move, weight)
    let mut player_deep_tank_wsum = 0.0f64;
    let mut player_rush_wsum = 0.0f64;
    let mut player_elo_samples: Vec<u16> = Vec::new();
    let mut raw_peer_features: Vec<SideClockFeatures> = Vec::new();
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
        let mut game_eg_start: Option<u32> = None;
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
            if game_eg_start.is_none()
                && ply.number >= 12
                && board_piece_phase(&game.nodes[node].pos) <= 8
            {
                game_eg_start = Some(ply.number);
            }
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
        if let Some(eg_mv) = game_eg_start {
            endgame_starts.push((eg_mv, weight));
        }

        // Extract shared clock features for player + opponent (zero extra I/O!)
        if let Some(pf) = extract_side_clock_features(game, target_color) {
            if let Some(e) = pf.elo {
                player_elo_samples.push(e);
            }
            player_deep_tank_wsum += pf.deep_tank_rate_pct * weight;
            player_rush_wsum += pf.fast_mg_rush_rate_pct * weight;
            let _ = pf.pacing_cv;
        }
        if let Some(of) = extract_side_clock_features(game, target_color.other()) {
            raw_peer_features.push(of);
        }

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
        avg_move_time_secs: (eg_dt_w > 0.0).then_some(eg_dt_wsum / eg_dt_w),
        middlegame_avg_move_time_secs: (mg_dt_w > 0.0).then_some(mg_dt_wsum / mg_dt_w),
        endgame_time_trouble_rate_pct: if eg_wsum_games > 0.0 {
            (eg_tt_wsum / eg_wsum_games * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        },
        avg_endgame_accuracy: None,
        endgame_blunders: 0,
    });

    let endgame_start_move = (!endgame_starts.is_empty()).then(|| {
        endgame_starts.sort_by_key(|&(mv, _)| mv);
        let total_ew: f64 = endgame_starts.iter().map(|(_, w)| *w).sum();
        let half = total_ew * 0.5;
        let mut acc = 0.0;
        let mut med_mv = endgame_starts[endgame_starts.len() / 2].0;
        for &(mv, w) in &endgame_starts {
            acc += w;
            if acc >= half {
                med_mv = mv;
                break;
            }
        }
        med_mv
    });

    // Collect extra database peer samples (excluding subject player).
    for g in extra_peer_games {
        if !matches_player(g.white())
            && let Some(f) = extract_side_clock_features(g, Color::White)
        {
            raw_peer_features.push(f);
        }
        if !matches_player(g.black())
            && let Some(f) = extract_side_clock_features(g, Color::Black)
        {
            raw_peer_features.push(f);
        }
    }

    let player_elo = subject_elo_hint.or_else(|| {
        if player_elo_samples.is_empty() {
            return None;
        }
        player_elo_samples.sort_unstable();
        Some(player_elo_samples[player_elo_samples.len() / 2])
    });
    let band_label = rating_band_label(player_elo);
    let norms = rating_band_clock_norms(player_elo);

    // Filter peers to ±250 Elo when enough rated peers exist; else keep all same-DB/opponent peers.
    let peers: Vec<&SideClockFeatures> = if let Some(pe) = player_elo {
        let filtered: Vec<&SideClockFeatures> = raw_peer_features
            .iter()
            .filter(|f| f.elo.is_some_and(|e| e.abs_diff(pe) <= 250))
            .collect();
        if filtered.len() >= 8 {
            filtered
        } else {
            raw_peer_features.iter().collect()
        }
    } else {
        raw_peer_features.iter().collect()
    };
    let live_peer_games = peers.len();
    let peer_source = if live_peer_games >= 12 {
        PeerBaselineSource::LiveCohort
    } else if live_peer_games >= 4 {
        PeerBaselineSource::Blended
    } else {
        PeerBaselineSource::RatingNorms
    };

    // Build peer curve aligned with report.curve checkpoints.
    let mut peer_curve: Vec<(u32, f64)> = Vec::new();
    if clocked_games > 0 {
        peer_curve.push((0, 100.0));
        for cp_point in &curve {
            let mv = cp_point.move_number;
            if mv == 0 {
                continue;
            }
            if let Some(ci) = CHECKPOINTS.iter().position(|&c| c == mv) {
                let vals: Vec<f64> = peers.iter().filter_map(|p| p.cp_pcts[ci]).collect();
                if vals.len() >= 4 {
                    let avg = vals.iter().sum::<f64>() / vals.len() as f64;
                    peer_curve.push((mv, avg));
                } else {
                    // Fallback anchored to ideal curve slightly shifted for rating band.
                    let shift = (norms.move20_reserve.0 - ideal_remaining_fraction(20, 40) * 100.0)
                        * if mv <= 20 { mv as f64 / 20.0 } else { (40.0 - mv.min(40) as f64) / 20.0 };
                    peer_curve.push((mv, (cp_point.ideal_pct + shift * 0.5).clamp(5.0, 100.0)));
                }
            }
        }
    }

    let blend_stat = |live_vals: &[f64], norm: (f64, f64)| -> (f64, f64) {
        if let Some((lm, ls)) = mean_std(live_vals) {
            if live_vals.len() >= 12 {
                (lm, ls.max(norm.1 * 0.5))
            } else if live_vals.len() >= 4 {
                let alpha = (live_vals.len() as f64 / 12.0).clamp(0.25, 0.85);
                let bm = alpha * lm + (1.0 - alpha) * norm.0;
                let bs = (alpha * ls + (1.0 - alpha) * norm.1).max(norm.1 * 0.5);
                (bm, bs)
            } else {
                norm
            }
        } else {
            norm
        }
    };

    let peer_comparison = (clocked_games > 0).then(|| {
        let mut metrics = Vec::with_capacity(5);
        if let Some(m20) = curve
            .iter()
            .find(|p| p.move_number == 20)
            .and_then(|p| p.actual_pct)
        {
            let live: Vec<f64> = peers.iter().filter_map(|p| p.cp_pcts[3]).collect();
            let (pm, ps) = blend_stat(&live, norms.move20_reserve);
            metrics.push(build_peer_metric(
                "move20_reserve",
                "Move-20 Clock Reserve",
                m20,
                pm,
                ps,
                "%",
                PeerMetricPolarity::NeutralBalance,
                "Drains faster",
                "More reserve",
                "Remaining clock share at move 20 vs rating-group mean (Move 1 discounted).".to_string(),
                false,
            ));
        }
        if let Some((mv, _)) = prep_exit_move {
            let live: Vec<f64> = peers
                .iter()
                .filter_map(|p| p.prep_exit_move.map(|v| v as f64))
                .collect();
            let (pm, ps) = blend_stat(&live, norms.prep_depth);
            metrics.push(build_peer_metric(
                "prep_depth",
                "Prep Depth",
                mv as f64,
                pm,
                ps,
                "moves",
                PeerMetricPolarity::HigherBetter,
                "Exits earlier",
                "Deeper prep",
                "Median move where fast opening play gives way to the first major think.".to_string(),
                false,
            ));
        }
        if sum_w > 0.0 {
            let player_dt = player_deep_tank_wsum / sum_w;
            let live_dt: Vec<f64> = peers.iter().map(|p| p.deep_tank_rate_pct).collect();
            let (pm, ps) = blend_stat(&live_dt, norms.deep_tank_rate);
            metrics.push(build_peer_metric(
                "overthink_proxy",
                "Deep-Tank / Overthink Rate",
                player_dt,
                pm,
                ps,
                "%",
                PeerMetricPolarity::LowerBetter,
                "Fewer long tanks",
                "More long tanks",
                "Share of moves spending >3x your median think and >=8% of remaining clock. Run Standard/Thorough to separate flat overthinks from critical invests.".to_string(),
                false,
            ));

            let player_rush = player_rush_wsum / sum_w;
            let live_rush: Vec<f64> = peers.iter().map(|p| p.fast_mg_rush_rate_pct).collect();
            let (pm, ps) = blend_stat(&live_rush, norms.fast_mg_rush_rate);
            metrics.push(build_peer_metric(
                "rush_proxy",
                "Fast Middlegame Play (Rush)",
                player_rush,
                pm,
                ps,
                "%",
                PeerMetricPolarity::LowerBetter,
                "More deliberate",
                "Plays faster",
                "Share of moves 11–35 played rapidly while >35% clock remained. Run Standard/Thorough to verify rushed mistakes.".to_string(),
                false,
            ));
        }
        let live_tt: Vec<f64> = peers
            .iter()
            .map(|p| if p.in_time_trouble { 100.0 } else { 0.0 })
            .collect();
        let (tt_pm, tt_ps) = blend_stat(&live_tt, norms.time_trouble_rate);
        metrics.push(build_peer_metric(
            "time_trouble",
            "Time-Trouble Exposure",
            tt_rate,
            tt_pm,
            tt_ps.max(8.0),
            "%",
            PeerMetricPolarity::LowerBetter,
            "Less TT",
            "More TT",
            "Share of clocked games dropping into time trouble (<5m classical, <30s rapid, <10s blitz).".to_string(),
            false,
        ));
        let takeaway = compose_peer_takeaway(&band_label, &metrics);
        PeerClockComparison {
            player_elo,
            rating_band_label: band_label,
            source: peer_source,
            live_peer_games,
            peer_curve,
            metrics,
            takeaway,
        }
    });

    ClockAnalysisReport {
        subject_name: subject_name.to_string(),
        cache_key: cache_key.to_string(),
        level: ClockAnalysisLevel::Quick,
        decay_mode,
        effective_games,
        games_analyzed: clocked_games,
        games_scanned,
        engine_games_analyzed: 0,
        has_more_unscanned,
        ewma_score: ewma,
        archetype,
        time_trouble_rate_pct: tt_rate,
        prep_exit_move,
        endgame_start_move,
        curve,
        time_complexity_r: None,
        state_buckets: Vec::new(),
        scatter_points: Vec::new(),
        peer_comparison,
        endgame_stats,
        key_moments: top_thinks,
        generated_at_unix: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0),
    }
}

/// Enrich a [`ClockAnalysisReport`] from reviewed moves (from one or more games)
/// so Standard/Thorough runs correlate move times, complexity, and errors,
/// emit scatter-plot points, split `Clutch` into its own bucket, and compute
/// apple-to-apple opponent peer benchmarks.
pub fn enrich_report_from_reviews(
    report: &mut ClockAnalysisReport,
    level: ClockAnalysisLevel,
    reviewed_games: &[(String, &Game, Color, Vec<MoveReview>)],
) {
    report.level = level;
    report.engine_games_analyzed = reviewed_games.len();
    let mut xs_time = Vec::new();
    let mut ys_comp = Vec::new();
    let mut opp_xs_time = Vec::new();
    let mut opp_ys_comp = Vec::new();
    let mut moments = Vec::new();
    let mut scatter_priority: Vec<ClockScatterPoint> = Vec::new();
    let mut scatter_normal: Vec<ClockScatterPoint> = Vec::new();

    // 5 ordered buckets: Normal, Clutch, Rushed, Overthink, Time Trouble
    let mut buckets = [
        ClockStateBucket {
            label: "Normal pacing".to_string(),
            ..Default::default()
        },
        ClockStateBucket {
            label: "🎯 Clutch (Deep Critical)".to_string(),
            ..Default::default()
        },
        ClockStateBucket {
            label: "⚡ Rushed (Ample Clock)".to_string(),
            ..Default::default()
        },
        ClockStateBucket {
            label: "⏳ Overthink (Flat/Decided)".to_string(),
            ..Default::default()
        },
        ClockStateBucket {
            label: "🔥 Time Trouble".to_string(),
            ..Default::default()
        },
    ];
    let mut acc_sums = [0.0f64; 5];
    let mut acc_cnts = [0usize; 5];
    let mut cx_sums = [0.0f64; 5];
    let mut cx_cnts = [0usize; 5];

    let mut opp_moves_total = 0usize;
    let mut opp_bucket_moves = [0usize; 5];
    let mut opp_acc_sums = [0.0f64; 5];
    let mut opp_acc_cnts = [0usize; 5];

    let mut eg_acc_sum = 0.0f64;
    let mut eg_acc_cnt = 0usize;
    let mut eg_blunders = 0usize;

    for (g_lbl, game, target_color, moves) in reviewed_games {
        let (_, tc_base, inc, _) = parse_tc_stages(game.header("TimeControl"));
        let median_for = |side: Color| -> f64 {
            let mut dts: Vec<f64> = moves
                .iter()
                .filter(|m| m.color == side)
                .filter_map(|m| m.move_time_secs)
                .collect();
            dts.sort_by(|a, b| a.total_cmp(b));
            dts.get(dts.len() / 2).copied().unwrap_or(10.0).max(2.0)
        };
        let med_player = median_for(*target_color);
        let med_opp = median_for(target_color.other());
        let mut prev_rem_w = tc_base;
        let mut prev_rem_b = tc_base;

        for mov in moves {
            let prev_slot = match mov.color {
                Color::White => &mut prev_rem_w,
                Color::Black => &mut prev_rem_b,
            };
            let prev_before = *prev_slot;
            if let Some(rem) = mov.clock_remaining_secs {
                *prev_slot = Some(rem);
            }
            let is_player = mov.color == *target_color;
            let bucket_idx = match mov.time_tag {
                None => 0,
                Some(TimeManagementTag::Clutch) => 1,
                Some(TimeManagementTag::Rushed) => 2,
                Some(TimeManagementTag::Overthink) => 3,
                Some(TimeManagementTag::TimeTrouble) => 4,
            };

            if !is_player {
                if let Some(dt) = mov.move_time_secs {
                    opp_moves_total += 1;
                    opp_bucket_moves[bucket_idx] += 1;
                    if let Some(cx) = mov.complexity {
                        opp_xs_time.push((dt / med_opp).clamp(0.0, 8.0));
                        opp_ys_comp.push(cx);
                    }
                    if let Some(acc) = mov.accuracy {
                        opp_acc_sums[bucket_idx] += acc;
                        opp_acc_cnts[bucket_idx] += 1;
                    }
                }
                continue;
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
            let rel_time = (dt / med_player).clamp(0.0, 8.0);
            let fen = game
                .nodes
                .get(mov.node)
                .map(|n| {
                    crate::chess::Fen::from_position(&n.pos, crate::chess::EnPassantMode::Legal)
                        .to_string()
                })
                .unwrap_or_default();
            let mv_lbl = if mov.color == Color::White {
                format!("{}. {}", mov.number, mov.san)
            } else {
                format!("{}… {}", mov.number, mov.san)
            };
            let win_drop = mov
                .win_before
                .zip(mov.win_after)
                .map(|(b, a)| (b - a).max(0.0))
                .unwrap_or(0.0);
            if let Some(cx) = mov.complexity {
                xs_time.push(rel_time);
                ys_comp.push(cx);
                let quality_code = match mov.quality {
                    Quality::Inaccuracy => 1,
                    Quality::Mistake => 2,
                    Quality::Blunder => 3,
                    _ => 0,
                };
                let tag_code = match mov.time_tag {
                    None => 0,
                    Some(TimeManagementTag::Rushed) => 1,
                    Some(TimeManagementTag::Overthink) => 2,
                    Some(TimeManagementTag::TimeTrouble) => 3,
                    Some(TimeManagementTag::Clutch) => 4,
                };
                let sp = ClockScatterPoint {
                    game_label: g_lbl.clone(),
                    move_label: mv_lbl.clone(),
                    node: mov.node,
                    fen: fen.clone(),
                    complexity: cx,
                    rel_time: rel_time.min(5.0),
                    move_time_secs: dt,
                    remaining_secs: mov.clock_remaining_secs.unwrap_or(0.0),
                    quality_code,
                    win_drop_pct: win_drop,
                    tag_code,
                };
                if quality_code >= 2 || tag_code != 0 {
                    scatter_priority.push(sp);
                } else {
                    scatter_normal.push(sp);
                }
            }
            let bucket = &mut buckets[bucket_idx];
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
                let rem_now = mov.clock_remaining_secs.unwrap_or(0.0);
                let inferred_prev = prev_before.or_else(|| {
                    mov.clock_remaining_secs
                        .is_some()
                        .then(|| (rem_now + dt - inc).max(rem_now))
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
                    win_drop_pct: (win_drop > 0.0).then_some(win_drop),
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

    let player_total_moves: usize = buckets.iter().map(|b| b.moves).sum();
    for (idx, b) in buckets.iter_mut().enumerate() {
        if acc_cnts[idx] > 0 {
            b.avg_accuracy = Some(acc_sums[idx] / acc_cnts[idx] as f64);
        }
        if cx_cnts[idx] > 0 {
            b.avg_complexity = Some(cx_sums[idx] / cx_cnts[idx] as f64);
        }
        if opp_acc_cnts[idx] >= 8 {
            b.peer_avg_accuracy = Some(opp_acc_sums[idx] / opp_acc_cnts[idx] as f64);
        }
        if opp_moves_total >= 20 {
            b.peer_move_share_pct = Some(opp_bucket_moves[idx] as f64 / opp_moves_total as f64 * 100.0);
        }
    }

    // Cap scatter points at 600, keeping all priority (tagged/mistake/blunder) points.
    const MAX_SCATTER: usize = 600;
    let mut scatter_points = scatter_priority;
    if scatter_points.len() > MAX_SCATTER {
        scatter_points.truncate(MAX_SCATTER);
    } else {
        let room = MAX_SCATTER - scatter_points.len();
        if scatter_normal.len() <= room {
            scatter_points.extend(scatter_normal);
        } else if room > 0 {
            let step = scatter_normal.len() as f64 / room as f64;
            for i in 0..room {
                let idx = ((i as f64 * step) as usize).min(scatter_normal.len() - 1);
                scatter_points.push(scatter_normal[idx].clone());
            }
        }
    }

    report.time_complexity_r = pearson_correlation(&xs_time, &ys_comp);
    report.state_buckets = buckets.to_vec();
    report.scatter_points = scatter_points;

    // Upgrade peer_comparison with engine-verified behavioral rates (opponent cohort when large enough).
    if player_total_moves >= 10 {
        let opp_r = pearson_correlation(&opp_xs_time, &opp_ys_comp);
        let elo = report.peer_comparison.as_ref().and_then(|pc| pc.player_elo);
        let norms = rating_band_clock_norms(elo);
        let band_label = rating_band_label(elo);

        let p_clutch = report.state_buckets[1].moves as f64 / player_total_moves as f64 * 100.0;
        let p_rush = report.state_buckets[2].moves as f64 / player_total_moves as f64 * 100.0;
        let p_over = report.state_buckets[3].moves as f64 / player_total_moves as f64 * 100.0;

        let opp_has_cohort = opp_moves_total >= 40;
        let peer_over = if opp_has_cohort {
            opp_bucket_moves[3] as f64 / opp_moves_total as f64 * 100.0
        } else {
            norms.overthink_engine_pct.0
        };
        let peer_rush = if opp_has_cohort {
            opp_bucket_moves[2] as f64 / opp_moves_total as f64 * 100.0
        } else {
            norms.rush_engine_pct.0
        };
        let peer_clutch = if opp_has_cohort {
            opp_bucket_moves[1] as f64 / opp_moves_total as f64 * 100.0
        } else {
            norms.clutch_engine_pct.0
        };
        let peer_r = opp_r.unwrap_or(norms.complexity_r.0);

        let pc = report.peer_comparison.get_or_insert_with(|| PeerClockComparison {
            player_elo: elo,
            rating_band_label: band_label.clone(),
            source: if opp_has_cohort {
                PeerBaselineSource::Blended
            } else {
                PeerBaselineSource::RatingNorms
            },
            live_peer_games: reviewed_games.len(),
            peer_curve: Vec::new(),
            metrics: Vec::new(),
            takeaway: String::new(),
        });
        pc.metrics
            .retain(|m| m.id != "overthink_proxy" && m.id != "rush_proxy" && !m.engine_derived);
        pc.metrics.push(build_peer_metric(
            "overthink_engine",
            "Overthinking (Flat/Decided)",
            p_over,
            peer_over,
            norms.overthink_engine_pct.1,
            "%",
            PeerMetricPolarity::LowerBetter,
            "Leaner pacing",
            "Overthinks more",
            "Engine-verified share of moves burning >8% clock and >3x median in flat or already-decided positions.".to_string(),
            true,
        ));
        pc.metrics.push(build_peer_metric(
            "rush_engine",
            "Impulsive Rushed Errors",
            p_rush,
            peer_rush,
            norms.rush_engine_pct.1,
            "%",
            PeerMetricPolarity::LowerBetter,
            "More composed",
            "Rushes more",
            "Engine-verified share of moves making critical mistakes rapidly while ample clock remained.".to_string(),
            true,
        ));
        pc.metrics.push(build_peer_metric(
            "clutch_engine",
            "Clutch Deep Finds",
            p_clutch,
            peer_clutch,
            norms.clutch_engine_pct.1,
            "%",
            PeerMetricPolarity::HigherBetter,
            "Fewer clutch finds",
            "Stronger clutch",
            "Share of moves investing deep time on critical positions and finding the engine's #1 move.".to_string(),
            true,
        ));
        if let Some(pr) = report.time_complexity_r {
            pc.metrics.push(build_peer_metric(
                "complexity_fit",
                "Time–Complexity Fit (r)",
                pr,
                peer_r,
                norms.complexity_r.1,
                "r",
                PeerMetricPolarity::HigherBetter,
                "Weaker fit",
                "Sharper allocation",
                "Pearson correlation between normalized think time and 4-signal Position Complexity.".to_string(),
                true,
            ));
        }
        pc.takeaway = compose_peer_takeaway(&pc.rating_band_label, &pc.metrics);
    }

    if !moments.is_empty() {
        moments.sort_by(|a, b| {
            b.win_drop_pct
                .unwrap_or(0.0)
                .total_cmp(&a.win_drop_pct.unwrap_or(0.0))
                .then_with(|| b.move_time_secs.total_cmp(&a.move_time_secs))
        });
        moments.truncate(20);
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

    #[test]
    fn phase_detection_and_endgame_start_move() {
        let start = Chess::default();
        assert_eq!(board_piece_phase(&start), 24);
        assert_eq!(rating_band_label(Some(2050)), "2000–2199 Elo");
        assert_eq!(rating_band_label(Some(1100)), "<1200 Elo");
        assert_eq!(rating_band_label(Some(2750)), "2600+ Elo");
        assert_eq!(rating_band_label(None), "All peers");

        // Trade-down into a pure rook endgame (phase = 4 <= 8) at move 18.
        let pgn = b"[Event \"EndgamePhase\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Date \"2026.07.01\"]\n[TimeControl \"900+10\"]\n\n\
1. e4 {[%clk 0:15:00]} 1... e5 {[%clk 0:15:00]} \
2. d4 {[%clk 0:14:55]} 2... exd4 {[%clk 0:14:55]} \
3. Qxd4 {[%clk 0:14:50]} 3... Nc6 {[%clk 0:14:50]} \
4. Qa4 {[%clk 0:14:40]} 4... Nf6 {[%clk 0:14:40]} \
5. Nc3 {[%clk 0:14:30]} 5... d5 {[%clk 0:14:30]} \
6. exd5 {[%clk 0:14:20]} 6... Nxd5 {[%clk 0:14:20]} \
7. Nxd5 {[%clk 0:14:10]} 7... Qxd5 {[%clk 0:14:10]} \
8. Nf3 {[%clk 0:14:00]} 8... Bd7 {[%clk 0:14:00]} \
9. Be3 {[%clk 0:13:40]} 9... Bc5 {[%clk 0:13:40]} \
10. Bxc5 {[%clk 0:13:20]} 10... Qxc5 {[%clk 0:13:20]} \
11. O-O-O {[%clk 0:13:00]} 11... O-O-O {[%clk 0:13:00]} \
12. Bb5 {[%clk 0:12:40]} 12... a6 {[%clk 0:12:40]} \
13. Bxc6 {[%clk 0:12:20]} 13... Bxc6 {[%clk 0:12:20]} \
14. Rxd8+ {[%clk 0:12:00]} 14... Rxd8 {[%clk 0:12:00]} \
15. Qg4+ {[%clk 0:11:40]} 15... f5 {[%clk 0:11:40]} \
16. Qh3 {[%clk 0:11:20]} 16... Bxf3 {[%clk 0:11:20]} \
17. Qxf3 {[%clk 0:11:00]} 17... Qd5 {[%clk 0:11:00]} \
18. Qxd5 {[%clk 0:10:40]} 18... Rxd5 {[%clk 0:10:40]} *\n";
        let games = crate::domain::parse_pgn(pgn).unwrap();
        let rep = build_quick_report("Alice", "phase-test", &games, 1, false, |n| n == "Alice");
        assert_eq!(rep.endgame_start_move, Some(18));
    }

    #[test]
    fn peer_comparison_supports_norms_and_live_cohort() {
        let make_game = |white: &str, black: &str, w_elo: u16, b_elo: u16, w_drop: u32, b_drop: u32| -> String {
            let mut s = format!(
                "[Event \"Peer\"]\n[White \"{white}\"]\n[Black \"{black}\"]\n[WhiteElo \"{w_elo}\"]\n[BlackElo \"{b_elo}\"]\n[Date \"2026.06.01\"]\n[TimeControl \"900+0\"]\n\n"
            );
            for mv in 1..=22u32 {
                let wr = 900u32.saturating_sub(mv * w_drop);
                let br = 900u32.saturating_sub(mv * b_drop);
                let (ws, bs) = if mv % 2 == 1 { ("Nf3", "Nf6") } else { ("Ng1", "Ng8") };
                s.push_str(&format!(
                    "{mv}. {ws} {{[%clk {}]}} {mv}... {bs} {{[%clk {}]}} ",
                    format_clock_readout(wr as f64),
                    format_clock_readout(br as f64),
                ));
            }
            s.push_str("*\n\n");
            s
        };

        // Single game -> RatingNorms fallback
        let single_pgn = make_game("Alice", "Opp0", 2050, 2040, 35, 15);
        let single_games = crate::domain::parse_pgn(single_pgn.as_bytes()).unwrap();
        let norm_rep = build_quick_report_full(
            "Alice",
            "norm-test",
            &single_games,
            1,
            false,
            ClockDecayMode::AllEqual,
            Some(2050),
            &[],
            |n| n == "Alice",
        );
        let pc = norm_rep.peer_comparison.as_ref().expect("peer comparison present");
        assert_eq!(pc.source, PeerBaselineSource::RatingNorms);
        assert_eq!(pc.rating_band_label, "2000–2199 Elo");
        assert!(!pc.peer_curve.is_empty());
        assert!(pc.metrics.iter().any(|m| m.id == "time_trouble"));

        // 14 games against different peers -> LiveCohort baseline
        let mut cohort_pgn = String::new();
        for i in 0..14 {
            cohort_pgn.push_str(&make_game("Alice", &format!("Peer{i}"), 2050, 2050, 35, 12));
        }
        let cohort_games = crate::domain::parse_pgn(cohort_pgn.as_bytes()).unwrap();
        let live_rep = build_quick_report_full(
            "Alice",
            "live-test",
            &cohort_games,
            14,
            false,
            ClockDecayMode::AllEqual,
            Some(2050),
            &[],
            |n| n == "Alice",
        );
        let lpc = live_rep.peer_comparison.as_ref().expect("live peer comparison present");
        assert_eq!(lpc.source, PeerBaselineSource::LiveCohort);
        assert_eq!(lpc.live_peer_games, 14);
        let m20 = lpc.metrics.iter().find(|m| m.id == "move20_reserve").unwrap();
        assert!(m20.player_value < m20.peer_mean, "Alice drains faster than peers");
        assert!(m20.z_score < 0.0);
        assert!(live_rep.to_markdown().contains("## Peer Comparison"));
    }

    #[test]
    fn enrich_splits_clutch_builds_scatter_and_upgrades_peer_metrics() {
        let mut pgn = String::from(
            "[Event \"Enrich\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[WhiteElo \"2100\"]\n[BlackElo \"2100\"]\n[Date \"2026.06.01\"]\n[TimeControl \"900+10\"]\n\n",
        );
        for mv in 1..=14u32 {
            let (ws, bs) = if mv % 2 == 1 { ("Nf3", "Nf6") } else { ("Ng1", "Ng8") };
            pgn.push_str(&format!(
                "{mv}. {ws} {{[%clk {}]}} {mv}... {bs} {{[%clk {}]}} ",
                format_clock_readout((900 - mv * 20) as f64),
                format_clock_readout((900 - mv * 20) as f64),
            ));
        }
        pgn.push_str("*\n");
        let games = crate::domain::parse_pgn(pgn.as_bytes()).unwrap();
        let game = &games[0];
        let mut rep = build_quick_report("Alice", "enrich-test", &games, 1, false, |n| n == "Alice");

        let mainline = game.mainline();
        let mut reviews = Vec::new();
        for (i, &node) in mainline.iter().enumerate() {
            let ply = game.nodes[node].mv.as_ref().unwrap();
            let tag = match (ply.color, i) {
                (Color::White, 4) => Some(TimeManagementTag::Clutch),
                (Color::White, 8) => Some(TimeManagementTag::Rushed),
                (Color::White, 12) => Some(TimeManagementTag::Overthink),
                (Color::White, 16) => Some(TimeManagementTag::TimeTrouble),
                _ => None,
            };
            reviews.push(MoveReview {
                node,
                number: ply.number,
                color: ply.color,
                san: ply.san.clone(),
                played: ply.uci.clone(),
                eval_before: None,
                eval_after: None,
                best: None,
                best_pv: Vec::new(),
                cp_loss: None,
                win_before: Some(55.0),
                win_after: Some(if tag == Some(TimeManagementTag::Rushed) { 35.0 } else { 54.0 }),
                accuracy: Some(if tag == Some(TimeManagementTag::Rushed) { 45.0 } else { 90.0 }),
                quality: if tag == Some(TimeManagementTag::Rushed) {
                    Quality::Blunder
                } else {
                    Quality::Best
                },
                criticality: Some(15.0),
                is_brilliant: false,
                is_only_move_great: false,
                move_time_secs: Some(if tag == Some(TimeManagementTag::Overthink) { 90.0 } else { 15.0 }),
                clock_remaining_secs: Some(600.0),
                clock_effort: Some(0.05),
                complexity: Some(25.0 + (i as f64) * 2.0),
                time_tag: tag,
                from_cache: false,
            });
        }
        enrich_report_from_reviews(
            &mut rep,
            ClockAnalysisLevel::Thorough,
            &[("Alice – Bob".to_string(), game, Color::White, reviews)],
        );
        assert_eq!(ClockAnalysisLevel::Thorough.engine_depth(), Some(16));
        assert_eq!(rep.engine_games_analyzed, 1);
        assert_eq!(rep.state_buckets.len(), 5);
        assert!(rep.state_buckets[1].label.contains("Clutch"));
        assert_eq!(rep.state_buckets[1].moves, 1);
        assert_eq!(rep.state_buckets[2].moves, 1);
        assert_eq!(rep.state_buckets[3].moves, 1);
        assert_eq!(rep.state_buckets[4].moves, 1);
        assert_eq!(rep.scatter_points.len(), 14);
        assert!(rep.peer_comparison.as_ref().unwrap().metrics.iter().any(|m| m.engine_derived));

        // Round-trip v2 JSON and verify legacy v1 JSON without new fields still parses
        let json_v2 = rep.to_json();
        let parsed_v2 = ClockAnalysisReport::from_json(&json_v2).unwrap();
        assert_eq!(parsed_v2.scatter_points.len(), 14);
        assert_eq!(parsed_v2.state_buckets.len(), 5);
        assert_eq!(parsed_v2.engine_games_analyzed, 1);

        let legacy_v1 = r#"{
            "subject_name": "Legacy",
            "cache_key": "k",
            "level": "quick",
            "games_analyzed": 1,
            "games_scanned": 1,
            "archetype": "balanced",
            "time_trouble_rate_pct": 10.0,
            "curve": [],
            "state_buckets": [],
            "key_moments": []
        }"#;
        let parsed_v1 = ClockAnalysisReport::from_json(legacy_v1).unwrap();
        assert_eq!(parsed_v1.subject_name, "Legacy");
        assert!(parsed_v1.scatter_points.is_empty());
        assert!(parsed_v1.peer_comparison.is_none());
        assert_eq!(parsed_v1.endgame_start_move, None);
    }

    #[test]
    fn fast_opening_skip_and_engine_estimate_work() {
        let pgn = b"[Event \"Fast\"]\n[White \"A\"]\n[Black \"B\"]\n[Date \"2026.06.01\"]\n[TimeControl \"900+0\"]\n\n\
1. e4 {[%clk 0:15:00]} 1... e5 {[%clk 0:15:00]} \
2. Nf3 {[%clk 0:14:58]} 2... Nc6 {[%clk 0:14:57]} \
3. Bb5 {[%clk 0:14:55]} 3... a6 {[%clk 0:14:54]} \
4. Ba4 {[%clk 0:12:00]} 4... Nf6 {[%clk 0:14:50]} \
5. O-O {[%clk 0:11:30]} 5... Be7 {[%clk 0:14:20]} *\n";
        let games = crate::domain::parse_pgn(pgn).unwrap();
        let skip = fast_opening_skip_plies(&games[0]);
        assert_eq!(skip, 6);

        let jobs = vec![("A – B".to_string(), games[0].clone(), Color::White)];
        let est_std = estimate_engine_run(&jobs, ClockAnalysisLevel::Standard, None, 4, None, None).unwrap();
        let est_th = estimate_engine_run(&jobs, ClockAnalysisLevel::Thorough, None, 4, None, None).unwrap();
        assert_eq!(est_std.games_selected, 1);
        assert_eq!(est_std.total_positions, 5); // 10 plies - 6 skipped + 1 parent
        assert!(est_th.max_secs > est_std.max_secs);
        assert!(estimate_engine_run(&jobs, ClockAnalysisLevel::Quick, None, 4, None, None).is_none());
    }
}
