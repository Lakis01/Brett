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

/// ChessDojo-inspired optimal remaining-time fraction `f(move) ∈ [0.08, 1.0]`.
///
/// Normalized to a standard `stage_moves` (e.g. 40) horizon:
/// - `m = 1`  -> ~0.99 (opening recall / fast setup)
/// - `m = 10` -> ~0.89 (exit preparation)
/// - `m = 20` -> ~0.64 (peak middlegame investment)
/// - `m = 30` -> ~0.34 (late middlegame transition)
/// - `m = 40` -> ~0.18 (safe buffer at move 40 / time control)
#[must_use]
pub fn ideal_remaining_fraction(move_number: u32, stage_moves: u32) -> f64 {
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
}

/// Complete Clock Usage Analysis report (Quick, Standard, or Thorough).
#[derive(Clone, Debug, PartialEq)]
pub struct ClockAnalysisReport {
    pub subject_name: String,
    pub cache_key: String,
    pub level: ClockAnalysisLevel,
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
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Some(Self {
            subject_name,
            cache_key,
            level,
            games_analyzed: v.get("games_analyzed").and_then(Value::as_u64).unwrap_or(0) as usize,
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
            "- **Analysis Level:** {}\n- **Clocked Games Analyzed:** {} (of {} scanned)\n- **Archetype:** {} — {}\n",
            self.level.label(),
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
                "- **Median Prep Exit:** Move {mv} ({dt:.0}s think)\n"
            ));
        }
        if let Some(r) = self.time_complexity_r {
            out.push_str(&format!(
                "- **Time–Complexity Alignment (Pearson r):** {r:+.2}\n"
            ));
        }
        out.push_str("\n## Remaining Clock Curve (Ideal vs Actual)\n\n");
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
                out.push_str(&format!(
                    "- **{} · {}** [{}] — spent {:.0}s (rem {:.0}s{}{}): {}\n",
                    m.game_label,
                    m.move_label,
                    m.tag_label,
                    m.move_time_secs,
                    m.remaining_secs,
                    cx,
                    wd,
                    m.note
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

fn parse_tc_base_inc(tc: Option<&str>) -> (Option<f64>, f64) {
    let Some(raw) = tc
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "-" && *s != "?")
    else {
        return (None, 0.0);
    };
    let stage = raw.split(':').next().unwrap_or(raw);
    let after_moves = stage.rsplit('/').next().unwrap_or(stage);
    let mut parts = after_moves.split('+');
    let base = parts
        .next()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0);
    let inc = parts
        .next()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(0.0);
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

/// Build an instant **Quick (Clock-Only)** report across `games` matching `matches_player`.
#[must_use]
pub fn build_quick_report<F: Fn(&str) -> bool>(
    subject_name: &str,
    cache_key: &str,
    games: &[Game],
    games_scanned: usize,
    has_more_unscanned: bool,
    matches_player: F,
) -> ClockAnalysisReport {
    const CHECKPOINTS: [u32; 8] = [5, 10, 15, 20, 25, 30, 35, 40];
    let mut buckets: Vec<Vec<f64>> = vec![Vec::new(); CHECKPOINTS.len()];
    let mut game_scores = Vec::new();
    let mut exit_moves: Vec<(u32, f64)> = Vec::new();
    let mut top_thinks: Vec<ClockMoment> = Vec::new();
    let mut clocked_games = 0usize;
    let mut trouble_games = 0usize;

    for game in games {
        let is_w = matches_player(game.white());
        let is_b = matches_player(game.black());
        if !is_w && !is_b {
            continue;
        }
        let target_color = if is_w { Color::White } else { Color::Black };
        let (tc_base, inc) = parse_tc_base_inc(game.header("TimeControl"));
        let mut prev_rem = tc_base;
        let mut clocks: Vec<(u32, usize, f64, Option<f64>, String, String)> = Vec::new();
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
            let dt = prev_rem.map(|p| (p - rem + inc).max(0.0));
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
            clocks.push((ply.number, node, rem, dt, mv_lbl, fen));
        }
        if clocks.len() < 4 {
            continue;
        }
        clocked_games += 1;
        let initial = tc_base
            .or_else(|| clocks.first().map(|c| c.2))
            .unwrap_or(0.0);
        let trouble_thresh = if initial >= 2_400.0 {
            300.0
        } else if initial >= 480.0 {
            30.0
        } else {
            10.0
        };
        let in_tt = clocks.iter().any(|c| c.2 <= trouble_thresh);
        if in_tt {
            trouble_games += 1;
        }
        let mut dev_sum = 0.0f64;
        let mut dev_cnt = 0usize;
        if initial > 0.0 {
            for (ci, &cp) in CHECKPOINTS.iter().enumerate() {
                if let Some(c) = clocks.iter().find(|c| c.0 == cp) {
                    let act_pct = (c.2 / initial * 100.0).clamp(0.0, 120.0);
                    buckets[ci].push(act_pct);
                    let ideal_pct = ideal_remaining_fraction(cp, 40) * 100.0;
                    dev_sum += (act_pct - ideal_pct).abs();
                    dev_cnt += 1;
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

        // Prep exit spike detection
        let min_spike = (initial * 0.06).clamp(15.0, 120.0);
        let mut early_sum = 0.0;
        let mut early_cnt = 0usize;
        for c in &clocks {
            let Some(dt) = c.3 else {
                continue;
            };
            if (4..=25).contains(&c.0) {
                let early_avg = if early_cnt > 0 {
                    (early_sum / early_cnt as f64).max(3.0)
                } else {
                    8.0
                };
                if dt >= min_spike && dt >= early_avg * 3.0 {
                    exit_moves.push((c.0, dt));
                    break;
                }
            }
            if c.0 <= 10 {
                early_sum += dt;
                early_cnt += 1;
            }
        }

        // Longest single think in this game
        if let Some(longest) = clocks
            .iter()
            .filter_map(|c| c.3.map(|dt| (dt, c)))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            && longest.0 > 0.0
        {
            let g_lbl = format!("{} – {} ({})", game.white(), game.black(), game.date());
            let pct_of_init = if initial > 0.0 {
                format!(" ({:.0}% of start)", longest.0 / initial * 100.0)
            } else {
                String::new()
            };
            top_thinks.push(ClockMoment {
                game_label: g_lbl,
                move_label: longest.1.4.clone(),
                node: longest.1.1,
                fen: longest.1.5.clone(),
                tag_label: "Long Think".to_string(),
                move_time_secs: longest.0,
                remaining_secs: longest.1.2,
                complexity: None,
                win_drop_pct: None,
                note: format!("Longest think of the game{pct_of_init}"),
            });
        }
    }

    top_thinks.sort_by(|a, b| b.move_time_secs.total_cmp(&a.move_time_secs));
    top_thinks.truncate(12);

    let curve: Vec<CurvePoint> = CHECKPOINTS
        .iter()
        .enumerate()
        .map(|(i, &mv)| {
            let vals = &buckets[i];
            let actual_pct = (!vals.is_empty()).then(|| vals.iter().sum::<f64>() / vals.len() as f64);
            CurvePoint {
                move_number: mv,
                ideal_pct: ideal_remaining_fraction(mv, 40) * 100.0,
                actual_pct,
                samples: vals.len(),
            }
        })
        .collect();

    let tt_rate = if clocked_games > 0 {
        trouble_games as f64 / clocked_games as f64 * 100.0
    } else {
        0.0
    };
    let ewma = ewma_time_rating(&game_scores, 0.25);
    let archetype = classify_archetype(&curve, tt_rate, &game_scores);
    let prep_exit_move = (!exit_moves.is_empty()).then(|| {
        exit_moves.sort_by_key(|&(mv, _)| mv);
        let med_mv = exit_moves[exit_moves.len() / 2].0;
        let avg_dt = exit_moves.iter().map(|(_, d)| *d).sum::<f64>() / exit_moves.len() as f64;
        (med_mv, avg_dt)
    });

    ClockAnalysisReport {
        subject_name: subject_name.to_string(),
        cache_key: cache_key.to_string(),
        level: ClockAnalysisLevel::Quick,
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

    for (g_lbl, game, target_color, moves) in reviewed_games {
        let mut median_dt = moves
            .iter()
            .filter(|m| m.color == *target_color)
            .filter_map(|m| m.move_time_secs)
            .collect::<Vec<_>>();
        median_dt.sort_by(|a, b| a.total_cmp(b));
        let med = median_dt.get(median_dt.len() / 2).copied().unwrap_or(10.0).max(2.0);

        for mov in moves.iter().filter(|m| m.color == *target_color) {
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
                moments.push(ClockMoment {
                    game_label: g_lbl.clone(),
                    move_label: mv_lbl,
                    node: mov.node,
                    fen,
                    tag_label: tag.badge().to_string(),
                    move_time_secs: dt,
                    remaining_secs: mov.clock_remaining_secs.unwrap_or(0.0),
                    complexity: mov.complexity,
                    win_drop_pct: win_drop,
                    note: crate::review::explain_move(mov)
                        .unwrap_or_else(|| tag.tooltip().to_string()),
                });
            }
        }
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
}
