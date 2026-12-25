//! FSRS-inspired spaced-repetition drill queue built from `My Games` blunders
//! (`review.rs`) and strategic `structure_plans.rs` motifs.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::chess::{CastlingMode, Color, EnPassantMode, Fen, Position, San, UciMove};
use crate::domain::Game;
use crate::players;
use crate::repertoire::RecallGrade;
use crate::review::{Quality, ReviewState};
use crate::search::StructureFamily;
use crate::settings::{config_dir, read_with_backup_json, write_atomic_with_backup};
use crate::structure_plans;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrillSource {
    MyGamesBlunder,
    StructurePlan,
    Custom,
}

impl DrillSource {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::MyGamesBlunder => "blunder",
            Self::StructurePlan => "structure",
            Self::Custom => "custom",
        }
    }

    #[must_use]
    pub fn from_code(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "structure" => Self::StructurePlan,
            "custom" => Self::Custom,
            _ => Self::MyGamesBlunder,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::MyGamesBlunder => "Blunder",
            Self::StructurePlan => "Structure Plan",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DrillCard {
    pub id: String,
    pub source: DrillSource,
    pub fen: String,
    pub solution_uci: Vec<String>,
    pub played_bad_uci: Option<String>,
    pub eval_swing_cp: Option<i32>,
    pub context_label: String,
    pub solver_color: Color,
    /// FSRS stability in days (expected interval for 90% retention).
    pub stability: f32,
    /// FSRS difficulty in `1.0..=10.0`.
    pub difficulty: f32,
    pub reps: u32,
    pub lapses: u32,
    pub due_day: u64,
    pub last_reviewed_day: Option<u64>,
}

impl DrillCard {
    #[must_use]
    pub fn new(
        id: String,
        source: DrillSource,
        fen: String,
        solution_uci: Vec<String>,
        solver_color: Color,
        context_label: String,
    ) -> Self {
        Self {
            id,
            source,
            fen,
            solution_uci,
            played_bad_uci: None,
            eval_swing_cp: None,
            context_label,
            solver_color,
            stability: 0.0,
            difficulty: 5.0,
            reps: 0,
            lapses: 0,
            due_day: 0,
            last_reviewed_day: None,
        }
    }
}

/// Preview the next interval in whole days for grading `card` with `grade`.
#[must_use]
pub fn preview_fsrs_interval_days(card: &DrillCard, grade: RecallGrade) -> u64 {
    let mut clone = card.clone();
    review_fsrs_card(&mut clone, grade, 0);
    clone.due_day
}

/// Clean-room FSRS-inspired scheduling update on `card`.
pub fn review_fsrs_card(card: &mut DrillCard, grade: RecallGrade, today_day: u64) {
    let d_delta = match grade {
        RecallGrade::Again => 0.8,
        RecallGrade::Hard => 0.35,
        RecallGrade::Good => -0.1,
        RecallGrade::Easy => -0.6,
    };
    card.difficulty = (card.difficulty + d_delta).clamp(1.0, 10.0);

    let next_stability = if card.stability <= 0.0 || (card.reps == 0 && card.lapses == 0) {
        match grade {
            RecallGrade::Again => 0.4,
            RecallGrade::Hard => 1.0,
            RecallGrade::Good => 3.0,
            RecallGrade::Easy => 7.0,
        }
    } else {
        // Difficulty factor: easier cards grow faster, harder cards grow conservatively.
        let ease = 1.0 + (11.0 - card.difficulty) * 0.14;
        match grade {
            RecallGrade::Again => (card.stability * 0.35).max(0.4),
            RecallGrade::Hard => (card.stability * (1.05 + (ease - 1.0) * 0.35)).max(1.0),
            RecallGrade::Good => (card.stability * ease).max(1.5),
            RecallGrade::Easy => (card.stability * ease * 1.45).max(3.0),
        }
    };

    card.stability = next_stability.clamp(0.4, 3650.0);
    match grade {
        RecallGrade::Again => {
            card.reps = 0;
            card.lapses = card.lapses.saturating_add(1);
            card.due_day = today_day;
        }
        RecallGrade::Hard | RecallGrade::Good | RecallGrade::Easy => {
            card.reps = card.reps.saturating_add(1);
            let days = card.stability.round().max(1.0) as u64;
            card.due_day = today_day.saturating_add(days);
        }
    }
    card.last_reviewed_day = Some(today_day);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrillDeck {
    pub cards: Vec<DrillCard>,
}

impl DrillDeck {
    /// Return indices of cards due on or before `today_day`, ordered by due day
    /// then lapses descending.
    #[must_use]
    pub fn due_cards(&self, today_day: u64) -> Vec<usize> {
        let mut idx: Vec<usize> = self
            .cards
            .iter()
            .enumerate()
            .filter(|(_, c)| c.due_day <= today_day)
            .map(|(i, _)| i)
            .collect();
        idx.sort_by(|&a, &b| {
            self.cards[a]
                .due_day
                .cmp(&self.cards[b].due_day)
                .then_with(|| self.cards[b].lapses.cmp(&self.cards[a].lapses))
        });
        idx
    }

    /// Insert new cards, skipping any whose `id` is already present.
    /// Returns the number of newly added cards.
    pub fn upsert_cards(&mut self, new_cards: Vec<DrillCard>) -> usize {
        let mut added = 0usize;
        for card in new_cards {
            if !self.cards.iter().any(|c| c.id == card.id) {
                self.cards.push(card);
                added += 1;
            }
        }
        added
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let arr: Vec<Value> = self
            .cards
            .iter()
            .map(|c| {
                json!({
                    "id": c.id,
                    "source": c.source.code(),
                    "fen": c.fen,
                    "solution_uci": c.solution_uci,
                    "played_bad_uci": c.played_bad_uci,
                    "eval_swing_cp": c.eval_swing_cp,
                    "context_label": c.context_label,
                    "solver_color": if c.solver_color == Color::White { "white" } else { "black" },
                    "stability": c.stability,
                    "difficulty": c.difficulty,
                    "reps": c.reps,
                    "lapses": c.lapses,
                    "due_day": c.due_day,
                    "last_reviewed_day": c.last_reviewed_day,
                })
            })
            .collect();
        serde_json::to_string_pretty(&arr).unwrap_or_else(|_| "[]".to_string())
    }

    #[must_use]
    pub fn from_json(text: &str) -> Self {
        let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(text) else {
            return Self::default();
        };
        let mut cards = Vec::new();
        for item in arr {
            let Some(id) = item
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
            else {
                continue;
            };
            let Some(fen) = item
                .get("fen")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
            else {
                continue;
            };
            let solution_uci: Vec<String> = item
                .get("solution_uci")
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
            if solution_uci.is_empty() {
                continue;
            }
            let solver_color = match item
                .get("solver_color")
                .and_then(Value::as_str)
                .unwrap_or("white")
                .to_ascii_lowercase()
                .as_str()
            {
                "black" | "b" => Color::Black,
                _ => Color::White,
            };
            cards.push(DrillCard {
                id,
                source: DrillSource::from_code(
                    item.get("source").and_then(Value::as_str).unwrap_or("blunder"),
                ),
                fen,
                solution_uci,
                played_bad_uci: item
                    .get("played_bad_uci")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                eval_swing_cp: item
                    .get("eval_swing_cp")
                    .and_then(Value::as_i64)
                    .map(|n| n as i32),
                context_label: item
                    .get("context_label")
                    .and_then(Value::as_str)
                    .unwrap_or("Drill")
                    .to_string(),
                solver_color,
                stability: item
                    .get("stability")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32,
                difficulty: item
                    .get("difficulty")
                    .and_then(Value::as_f64)
                    .unwrap_or(5.0)
                    .clamp(1.0, 10.0) as f32,
                reps: item.get("reps").and_then(Value::as_u64).unwrap_or(0) as u32,
                lapses: item.get("lapses").and_then(Value::as_u64).unwrap_or(0) as u32,
                due_day: item.get("due_day").and_then(Value::as_u64).unwrap_or(0),
                last_reviewed_day: item.get("last_reviewed_day").and_then(Value::as_u64),
            });
        }
        Self { cards }
    }
}

#[must_use]
pub fn drill_deck_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("srs_drills.json"))
}

#[must_use]
pub fn load_drill_deck_from(path: &Path) -> DrillDeck {
    read_with_backup_json(path)
        .map(|text| DrillDeck::from_json(&text))
        .unwrap_or_default()
}

#[must_use]
pub fn load_drill_deck() -> DrillDeck {
    drill_deck_path()
        .map(|p| load_drill_deck_from(&p))
        .unwrap_or_default()
}

pub fn save_drill_deck_to(path: &Path, deck: &DrillDeck) -> anyhow::Result<()> {
    write_atomic_with_backup(path, &deck.to_json())
}

pub fn save_drill_deck(deck: &DrillDeck) -> anyhow::Result<()> {
    let path = drill_deck_path()
        .ok_or_else(|| anyhow::anyhow!("No config directory for SRS drills"))?;
    save_drill_deck_to(&path, deck)
}

fn player_matches_any(name: &str, targets: &[String]) -> bool {
    if targets.is_empty() {
        return true;
    }
    let Some(nk) = players::player_key(name) else {
        return false;
    };
    targets
        .iter()
        .filter_map(|t| players::player_key(t))
        .any(|tk| tk == nk)
}

/// Extract drill cards for mistakes and blunders from a completed [`ReviewState`].
/// If `player_names` is non-empty, only blunders played by matching player(s) are extracted.
#[must_use]
pub fn extract_drills_from_review(
    game: &Game,
    review: &ReviewState,
    player_names: &[String],
) -> Vec<DrillCard> {
    let white = game.white();
    let black = game.black();
    let want_white = player_matches_any(white, player_names);
    let want_black = player_matches_any(black, player_names);
    let mut out = Vec::new();
    for mr in review.moves(game) {
        if !matches!(mr.quality, Quality::Blunder | Quality::Mistake) {
            continue;
        }
        if (mr.color == Color::White && !want_white) || (mr.color == Color::Black && !want_black) {
            continue;
        }
        let Some(node) = game.nodes.get(mr.node) else {
            continue;
        };
        let Some(parent_id) = node.parent else {
            continue;
        };
        let Some(parent) = game.nodes.get(parent_id) else {
            continue;
        };
        let fen = Fen::from_position(&parent.pos, EnPassantMode::Legal).to_string();
        let solution_uci: Vec<String> = if !mr.best_pv.is_empty() {
            mr.best_pv.iter().take(3).cloned().collect()
        } else if let Some(best) = &mr.best {
            vec![best.clone()]
        } else {
            continue;
        };
        let played_uci = node.mv.as_ref().map(|m| m.uci.clone());
        let swing_cp = mr.cp_loss.map(|v| -v);
        let id = format!(
            "rev:{}:{}:{}:{}",
            white, black, mr.node, solution_uci[0]
        );
        let ctx = format!(
            "{white} vs {black} · {} {} (played {}?)",
            mr.number,
            if mr.color == Color::White { "W" } else { "B" },
            mr.san
        );
        let mut card = DrillCard::new(
            id,
            DrillSource::MyGamesBlunder,
            fen,
            solution_uci,
            mr.color,
            ctx,
        );
        card.played_bad_uci = played_uci;
        card.eval_swing_cp = swing_cp;
        out.push(card);
    }
    out
}

/// Convert a [`StructureFamily`]'s strategic plans into drillable SRS cards.
#[must_use]
pub fn extract_drills_from_structure_plans(family: StructureFamily) -> Vec<DrillCard> {
    let mut out = Vec::new();
    for plan in structure_plans::plans_for_family(family) {
        let Ok(fen) = plan.setup_fen.parse::<Fen>() else {
            continue;
        };
        let Ok(mut pos) = fen.into_position(CastlingMode::Standard) else {
            continue;
        };
        if pos.turn() != plan.side {
            continue;
        }
        let mut ucis = Vec::new();
        for san_str in plan.animated_moves.iter().take(3) {
            let clean = san_str.trim().trim_start_matches('.').trim();
            if let Ok(mv) = San::Raw(clean.to_string()).to_move(&pos) {
                ucis.push(UciMove::from_move(mv, CastlingMode::Standard).to_string());
                pos = pos.play_unchecked(mv);
            } else {
                break;
            }
        }
        if ucis.is_empty() {
            continue;
        }
        let id = format!("plan:{:?}:{}", plan.family, plan.plan_number);
        let ctx = format!(
            "{} — Plan {}: {}",
            plan.family.label(),
            plan.plan_number,
            plan.title
        );
        out.push(DrillCard::new(
            id,
            DrillSource::StructurePlan,
            plan.setup_fen.to_string(),
            ucis,
            plan.side,
            ctx,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fsrs_scheduler_grows_intervals_and_handles_lapses() {
        let mut card = DrillCard::new(
            "t1".to_string(),
            DrillSource::Custom,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".to_string(),
            vec!["e2e4".to_string()],
            Color::White,
            "Test".to_string(),
        );
        assert_eq!(preview_fsrs_interval_days(&card, RecallGrade::Again), 0);
        assert_eq!(preview_fsrs_interval_days(&card, RecallGrade::Hard), 1);
        assert_eq!(preview_fsrs_interval_days(&card, RecallGrade::Good), 3);
        assert_eq!(preview_fsrs_interval_days(&card, RecallGrade::Easy), 7);

        review_fsrs_card(&mut card, RecallGrade::Good, 100);
        assert_eq!(card.reps, 1);
        assert_eq!(card.due_day, 103);
        let first_s = card.stability;

        review_fsrs_card(&mut card, RecallGrade::Good, 103);
        assert_eq!(card.reps, 2);
        assert!(card.stability > first_s);
        assert!(card.due_day > 106);

        review_fsrs_card(&mut card, RecallGrade::Again, 110);
        assert_eq!(card.reps, 0);
        assert_eq!(card.lapses, 1);
        assert_eq!(card.due_day, 110);
    }

    #[test]
    fn deck_round_trips_json_and_deduplicates() {
        let mut deck = DrillDeck::default();
        let c1 = DrillCard::new(
            "id-1".into(),
            DrillSource::MyGamesBlunder,
            "8/8/8/8/8/8/4K3/4k3 w - - 0 1".into(),
            vec!["e2e3".into()],
            Color::White,
            "Ctx 1".into(),
        );
        assert_eq!(deck.upsert_cards(vec![c1.clone(), c1]), 1);
        assert_eq!(deck.due_cards(50), vec![0]);

        let parsed = DrillDeck::from_json(&deck.to_json());
        assert_eq!(parsed, deck);
    }

    #[test]
    fn extracts_drills_from_structure_plans() {
        let cards = extract_drills_from_structure_plans(StructureFamily::Stonewall);
        assert!(
            !cards.is_empty(),
            "Stonewall plans should produce drillable cards"
        );
        assert!(cards.iter().all(|c| !c.solution_uci.is_empty()));
    }
}
