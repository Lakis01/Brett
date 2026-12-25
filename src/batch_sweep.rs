//! Background batch engine blunder sweep across a subset of games.
//!
//! Uses a single persistent [`EngineHandle`] worker, skips opening book plies,
//! computes ACPL / book-exit / `?! ? ??` counts, extracts [`DrillCard`]s for
//! mistakes & blunders, and streams progress back to the UI thread.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use crate::chess::{Color, EnPassantMode, Fen, Position};
use crate::domain::Game;
use crate::engine::{EngineEvent, EngineHandle, EngineOptions, SearchLimit};
use crate::players;
use crate::review::score_white_cp;
use crate::srs_drills::{DrillCard, DrillSource};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchSweepConfig {
    pub depth: u32,
    pub blunder_cp: i32,
    pub mistake_cp: i32,
    pub inaccuracy_cp: i32,
    pub skip_book_plies: usize,
    pub max_games: usize,
}

impl Default for BatchSweepConfig {
    fn default() -> Self {
        Self {
            depth: 12,
            blunder_cp: 200,
            mistake_cp: 100,
            inaccuracy_cp: 50,
            skip_book_plies: 6,
            max_games: 25,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatchSweepGameResult {
    pub game_index: usize,
    pub label: String,
    pub white: String,
    pub black: String,
    pub white_acpl: f32,
    pub black_acpl: f32,
    pub book_exit_ply: usize,
    pub inaccuracies: usize,
    pub mistakes: usize,
    pub blunders: usize,
    pub drills: Vec<DrillCard>,
    pub evals: Vec<(usize, i32)>,
}

#[derive(Clone, Debug)]
pub enum BatchSweepMsg {
    Progress {
        done: usize,
        total: usize,
        current_label: String,
    },
    GameDone(BatchSweepGameResult),
    Finished {
        completed: usize,
        cancelled: bool,
    },
    Error(String),
}

fn player_matches(name: &str, targets: &[String]) -> bool {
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

/// Pure scoring & drill-extraction pass over `(node_idx, white_cp)` evaluations.
#[must_use]
pub fn summarize_sweep_evals(
    game_index: usize,
    game: &Game,
    white_cps: &[(usize, i32)],
    best_ucis: &[(usize, String)],
    config: &BatchSweepConfig,
    player_names: &[String],
) -> BatchSweepGameResult {
    let white = game.white().to_string();
    let black = game.black().to_string();
    let label = format!("{white} – {black}");
    let want_w = player_matches(&white, player_names);
    let want_b = player_matches(&black, player_names);

    let mut w_losses = Vec::new();
    let mut b_losses = Vec::new();
    let mut inaccuracies = 0usize;
    let mut mistakes = 0usize;
    let mut blunders = 0usize;
    let mut book_exit_ply = config.skip_book_plies;
    let mut saw_exit = false;
    let mut drills = Vec::new();

    for (ply_idx, win) in white_cps.windows(2).enumerate() {
        let (prev_node, prev_cp) = win[0];
        let (curr_node, curr_cp) = win[1];
        let Some(parent) = game.nodes.get(prev_node) else {
            continue;
        };
        let Some(child) = game.nodes.get(curr_node) else {
            continue;
        };
        let mover = parent.pos.turn();
        let best_uci = best_ucis
            .iter()
            .find(|(n, _)| *n == prev_node)
            .map(|(_, u)| u.as_str())
            .filter(|u| !u.is_empty() && *u != "(none)");
        let played_is_best = best_uci.is_some_and(|best| {
            child
                .mv
                .as_ref()
                .is_some_and(|m| m.uci.eq_ignore_ascii_case(best))
        });
        // Clamp extreme positions so mating swings don't distort ACPL wildly.
        let p_clamped = prev_cp.clamp(-1000, 1000);
        let c_clamped = curr_cp.clamp(-1000, 1000);
        let loss = if played_is_best {
            0
        } else if mover == Color::White {
            (p_clamped - c_clamped).max(0)
        } else {
            (c_clamped - p_clamped).max(0)
        };
        if mover == Color::White {
            w_losses.push(loss as f32);
        } else {
            b_losses.push(loss as f32);
        }
        let child_ply = child
            .mv
            .as_ref()
            .map_or(config.skip_book_plies + ply_idx + 1, |m| {
                (m.number as usize) * 2 - usize::from(m.color == Color::White)
            });
        let child_san = child.mv.as_ref().map_or("", |m| m.san.as_str());
        if !saw_exit && loss >= config.inaccuracy_cp {
            saw_exit = true;
            book_exit_ply = child_ply;
        }
        if loss >= config.blunder_cp {
            blunders += 1;
        } else if loss >= config.mistake_cp {
            mistakes += 1;
        } else if loss >= config.inaccuracy_cp {
            inaccuracies += 1;
        }

        let want_side = (mover == Color::White && want_w) || (mover == Color::Black && want_b);
        if want_side
            && !played_is_best
            && loss >= config.mistake_cp
            && let Some(best_uci) = best_uci
        {
            let fen = Fen::from_position(&parent.pos, EnPassantMode::Legal).to_string();
            let id = format!("sweep:{white}:{black}:{curr_node}:{best_uci}");
            let mut card = DrillCard::new(
                id,
                DrillSource::MyGamesBlunder,
                fen,
                vec![best_uci.to_string()],
                mover,
                format!("{white} vs {black} · ply {child_ply} (played {child_san}?)"),
            );
            card.played_bad_uci = child.mv.as_ref().map(|m| m.uci.clone());
            card.eval_swing_cp = Some(-loss);
            drills.push(card);
        }
    }

    let white_acpl = if w_losses.is_empty() {
        0.0
    } else {
        w_losses.iter().sum::<f32>() / w_losses.len() as f32
    };
    let black_acpl = if b_losses.is_empty() {
        0.0
    } else {
        b_losses.iter().sum::<f32>() / b_losses.len() as f32
    };

    BatchSweepGameResult {
        game_index,
        label,
        white,
        black,
        white_acpl,
        black_acpl,
        book_exit_ply,
        inaccuracies,
        mistakes,
        blunders,
        drills,
        evals: white_cps.to_vec(),
    }
}

/// Execute a batch engine sweep synchronously (intended to run on a worker thread).
pub fn run_batch_sweep(
    engine_path: &Path,
    options: EngineOptions,
    games: Vec<(usize, Game)>,
    config: BatchSweepConfig,
    player_names: Vec<String>,
    cancel: Arc<AtomicBool>,
    tx: Sender<BatchSweepMsg>,
    ctx: egui::Context,
) {
    let mut engine = match EngineHandle::spawn_with_options(engine_path, options) {
        Ok(e) => e,
        Err(err) => {
            let _ = tx.send(BatchSweepMsg::Error(format!(
                "Could not start engine {}: {err:#}",
                engine_path.display()
            )));
            ctx.request_repaint();
            return;
        }
    };

    // Wait briefly for UCI Ready.
    let mut ready = false;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while std::time::Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            let _ = tx.send(BatchSweepMsg::Finished {
                completed: 0,
                cancelled: true,
            });
            ctx.request_repaint();
            return;
        }
        match engine.try_recv() {
            Some(EngineEvent::Ready) => {
                ready = true;
                break;
            }
            Some(EngineEvent::Error(msg)) => {
                let _ = tx.send(BatchSweepMsg::Error(msg));
                ctx.request_repaint();
                return;
            }
            Some(EngineEvent::Exited) => {
                let _ = tx.send(BatchSweepMsg::Error("Engine exited unexpectedly".to_string()));
                ctx.request_repaint();
                return;
            }
            Some(_) => {}
            None => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
    }
    if !ready {
        let _ = tx.send(BatchSweepMsg::Error("Engine timed out before ready".to_string()));
        ctx.request_repaint();
        return;
    }

    let total = games.len();
    let mut completed = 0usize;
    let limit = SearchLimit::Depth(config.depth.clamp(4, 24));

    for (game_index, game) in games {
        if cancel.load(Ordering::Relaxed) {
            let _ = tx.send(BatchSweepMsg::Finished {
                completed,
                cancelled: true,
            });
            ctx.request_repaint();
            return;
        }
        let g_label = format!("{} – {}", game.white(), game.black());
        let _ = tx.send(BatchSweepMsg::Progress {
            done: completed,
            total,
            current_label: g_label,
        });
        ctx.request_repaint();

        let ml = game.mainline();
        let start = config.skip_book_plies.min(ml.len());
        let mut nodes = Vec::new();
        if start > 0 && start <= ml.len() {
            nodes.push(ml[start - 1]);
        } else {
            nodes.push(0);
        }
        if start < ml.len() {
            nodes.extend_from_slice(&ml[start..]);
        }

        let mut white_cps = Vec::new();
        let mut best_ucis = Vec::new();
        for node_idx in nodes {
            if cancel.load(Ordering::Relaxed) {
                let _ = tx.send(BatchSweepMsg::Finished {
                    completed,
                    cancelled: true,
                });
                ctx.request_repaint();
                return;
            }
            let Some(node) = game.nodes.get(node_idx) else {
                continue;
            };
            let fen = Fen::from_position(&node.pos, EnPassantMode::Legal).to_string();
            let req = engine.analyze(fen, 1, limit);
            let mut last_cp: Option<i32> = None;
            let best_mv: String;
            let turn = node.pos.turn();
            loop {
                if cancel.load(Ordering::Relaxed) {
                    engine.stop();
                    let _ = tx.send(BatchSweepMsg::Finished {
                        completed,
                        cancelled: true,
                    });
                    ctx.request_repaint();
                    return;
                }
                match engine.try_recv() {
                    Some(EngineEvent::Info { request, info }) if request == req => {
                        if let Some(sc) = info.score
                            && (info.bound.is_none() || last_cp.is_none())
                        {
                            last_cp = Some(score_white_cp(sc, turn).round() as i32);
                        }
                    }
                    Some(EngineEvent::BestMove { request, best, .. }) if request == req => {
                        best_mv = best;
                        break;
                    }
                    Some(EngineEvent::Error(msg)) => {
                        let _ = tx.send(BatchSweepMsg::Error(msg));
                        ctx.request_repaint();
                        return;
                    }
                    Some(EngineEvent::Exited) => {
                        let _ = tx.send(BatchSweepMsg::Finished {
                            completed,
                            cancelled: false,
                        });
                        ctx.request_repaint();
                        return;
                    }
                    Some(_) => {}
                    None => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                }
            }
            if let Some(cp) = last_cp {
                white_cps.push((node_idx, cp));
                if !best_mv.is_empty() && best_mv != "(none)" {
                    best_ucis.push((node_idx, best_mv));
                }
            }
        }

        let summary =
            summarize_sweep_evals(game_index, &game, &white_cps, &best_ucis, &config, &player_names);
        let _ = tx.send(BatchSweepMsg::GameDone(summary));
        completed += 1;
        ctx.request_repaint();
    }

    let _ = tx.send(BatchSweepMsg::Finished {
        completed,
        cancelled: false,
    });
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::parse_pgn;

    #[test]
    fn summarize_sweep_evals_computes_acpl_counts_and_drills() {
        let game = parse_pgn(
            b"[White \"Me\"][Black \"Opp\"][Result \"0-1\"] 1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 0-1",
        )
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
        let ml = game.mainline();
        // Pretend White dropped 260cp on move 2 (ml[2]), Black played accurately.
        let cps = vec![
            (0, 30),
            (ml[0], 25),
            (ml[1], 30),
            (ml[2], -230),
            (ml[3], -220),
        ];
        let bests = vec![(ml[1], "g1f3".to_string())];
        let res = summarize_sweep_evals(
            4,
            &game,
            &cps,
            &bests,
            &BatchSweepConfig::default(),
            &["Me".to_string()],
        );
        assert_eq!(res.game_index, 4);
        assert_eq!(res.blunders, 1);
        assert!(res.white_acpl > 100.0);
        assert!(res.black_acpl < 20.0);
        assert_eq!(res.drills.len(), 1);
        assert_eq!(res.drills[0].solution_uci, vec!["g1f3".to_string()]);
        assert_eq!(res.drills[0].eval_swing_cp, Some(-260));
    }
}
