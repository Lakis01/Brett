//! Match-day & team preparation intelligence:
//! - Repertoire intersection / battleground finder (`P(you) × P(opponent)`) with
//!   adaptive frontier depth and strict sparse-sample gating.
//! - Opponent repertoire drift & novelty detector.
//! - Clock & time-trouble profiling from `[%clk]` tags.
//! - One-click Team Match Dossier builder for league club rosters.

use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};
use std::cmp::Ordering;

use crate::chess::{CastlingMode, Chess, Color, EnPassantMode, Fen, Position, SanPlus, UciMove};
use crate::domain::Game;
use crate::league_import::LeagueRosterIndex;
use crate::players::{self, PlayerBook};
use crate::position::{decode_move, position_key};

/// Configuration for the repertoire intersection / battleground finder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BattlegroundConfig {
    /// Maximum search depth in half-moves (default 20 = 10 full moves).
    pub max_plies: usize,
    /// Stop expanding opponent nodes with fewer than this many games.
    pub min_opp_games: u32,
    /// Minimum encounter probability `P(you) × P(opponent)` to report.
    pub min_prob: f64,
    /// Maximum number of distinct pre-round lines returned.
    pub max_results: usize,
    /// Minimum user games at a line before score-lag warnings are considered reliable.
    pub min_reliable_user_games: u32,
}

impl Default for BattlegroundConfig {
    fn default() -> Self {
        Self {
            max_plies: 20,
            min_opp_games: 2,
            min_prob: 0.005,
            max_results: 5,
            min_reliable_user_games: 5,
        }
    }
}

/// One ranked high-probability pre-round battleground line.
#[derive(Clone, Debug, PartialEq)]
pub struct BattlegroundLine {
    pub san_line: Vec<String>,
    pub uci_line: Vec<String>,
    pub final_fen: String,
    pub plies: usize,
    pub reach_prob: f64,
    pub opp_games: u32,
    pub opp_score_pct: f32,
    pub your_games: u32,
    pub your_score_pct: Option<f32>,
    /// True ONLY when `your_games >= config.min_reliable_user_games`.
    pub your_score_reliable: bool,
    /// Positive lag (`expected_baseline - your_score_pct`) when reliable and ≥ 8%.
    pub score_lag_pct: Option<f32>,
    pub frontier_reason: &'static str,
}

#[derive(Clone)]
struct BeamState {
    prob: f64,
    pos: Chess,
    san_line: Vec<String>,
    uci_line: Vec<String>,
    opp_games: u32,
    opp_score_pct: f32,
    your_games: u32,
    your_score_pct: Option<f32>,
}

impl PartialEq for BeamState {
    fn eq(&self, other: &Self) -> bool {
        self.prob == other.prob
    }
}
impl Eq for BeamState {}
impl PartialOrd for BeamState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for BeamState {
    fn cmp(&self, other: &Self) -> Ordering {
        self.prob
            .partial_cmp(&other.prob)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.san_line.len().cmp(&self.san_line.len()))
    }
}

fn collect_repertoire_move_counts(
    games: &[Game],
    our_color: Color,
) -> HashMap<u64, BTreeMap<u32, u32>> {
    let mut map: HashMap<u64, BTreeMap<u32, u32>> = HashMap::new();
    for game in games {
        let mut cur = 0usize;
        while let Some(&next) = game.nodes.get(cur).and_then(|n| n.children.first()) {
            let parent = &game.nodes[cur];
            let child = &game.nodes[next];
            if parent.pos.turn() == our_color
                && let Some(ply_mv) = &child.mv
                && let Ok(uci) = ply_mv.uci.parse::<UciMove>()
                && let Ok(mv) = uci.to_move(&parent.pos)
                && let Some(code) = crate::position::encode_move(mv)
            {
                let key = position_key(&parent.pos);
                *map.entry(key).or_default().entry(code).or_default() += 1;
            }
            cur = next;
        }
    }
    map
}

/// Find the top highest-probability pre-round lines by intersecting our choices
/// (`our_repertoire_games` and/or `our_book` built from `My Games`) with
/// `opp_book`'s observed frequencies.
///
/// Stopping is adaptive: branches end naturally at `opp_games < min_opp_games`,
/// `max_plies`, or `prob < min_prob`. Score-lag warnings are strictly gated on
/// `your_games >= min_reliable_user_games`.
#[must_use]
pub fn find_battlegrounds(
    our_book: Option<&PlayerBook>,
    our_repertoire_games: &[Game],
    opp_book: &PlayerBook,
    our_color: Color,
    start_pos: &Chess,
    config: BattlegroundConfig,
) -> Vec<BattlegroundLine> {
    let rep_map = collect_repertoire_move_counts(our_repertoire_games, our_color);
    let mut heap = BinaryHeap::new();
    heap.push(BeamState {
        prob: 1.0,
        pos: start_pos.clone(),
        san_line: Vec::new(),
        uci_line: Vec::new(),
        opp_games: 0,
        opp_score_pct: 50.0,
        your_games: 0,
        your_score_pct: None,
    });

    let mut raw_leaves: Vec<BattlegroundLine> = Vec::new();
    let mut expansions = 0usize;
    const MAX_EXPANSIONS: usize = 320;

    let finalize_leaf = |st: &BeamState, reason: &'static str| -> BattlegroundLine {
        let reliable = st.your_games >= config.min_reliable_user_games;
        let lag = if reliable
            && let Some(ys) = st.your_score_pct
        {
            // Compare against neutral 50% (white edge slightly higher at 52%).
            let baseline = if our_color == Color::White { 52.0 } else { 48.0 };
            let diff = baseline - ys;
            (diff >= 8.0).then_some(diff)
        } else {
            None
        };
        BattlegroundLine {
            san_line: st.san_line.clone(),
            uci_line: st.uci_line.clone(),
            final_fen: Fen::from_position(&st.pos, EnPassantMode::Legal).to_string(),
            plies: st.san_line.len(),
            reach_prob: st.prob,
            opp_games: st.opp_games,
            opp_score_pct: st.opp_score_pct,
            your_games: st.your_games,
            your_score_pct: st.your_score_pct,
            your_score_reliable: reliable,
            score_lag_pct: lag,
            frontier_reason: reason,
        }
    };

    while let Some(st) = heap.pop() {
        if st.san_line.len() >= config.max_plies {
            raw_leaves.push(finalize_leaf(&st, "Max depth"));
            continue;
        }
        if expansions >= MAX_EXPANSIONS {
            if !st.san_line.is_empty() {
                raw_leaves.push(finalize_leaf(&st, "Beam limit"));
            }
            continue;
        }
        expansions += 1;

        let key = position_key(&st.pos);
        let turn = st.pos.turn();
        let mut next_moves: Vec<(u32, f64, u32, f32, u32, Option<f32>)> = Vec::new();
        // Tuple: (move_code, share, opp_g, opp_sc_pct, your_g, your_sc_pct)

        if turn == our_color {
            if let Some(rep_moves) = rep_map.get(&key) {
                let total: f64 = rep_moves.values().map(|&c| f64::from(c)).sum();
                if total > 0.0 {
                    for (&mv_code, &cnt) in rep_moves {
                        let book_stat = our_book.and_then(|b| {
                            b.moves_for_color(key, our_color)
                                .into_iter()
                                .find(|m| m.mv == mv_code)
                        });
                        let yg = book_stat.map_or(0, |m| m.games);
                        let ys = book_stat
                            .filter(|m| m.wins + m.draws + m.losses > 0)
                            .map(|m| m.score() * 100.0);
                        next_moves.push((
                            mv_code,
                            f64::from(cnt) / total,
                            st.opp_games,
                            st.opp_score_pct,
                            yg,
                            ys,
                        ));
                    }
                }
            } else if let Some(ub) = our_book {
                let stats = ub.moves_for_color(key, our_color);
                let total: f64 = stats.iter().map(|m| f64::from(m.games)).sum();
                if total > 0.0 {
                    for m in stats.into_iter().take(4) {
                        let ys = (m.wins + m.draws + m.losses > 0).then(|| m.score() * 100.0);
                        next_moves.push((
                            m.mv,
                            f64::from(m.games) / total,
                            st.opp_games,
                            st.opp_score_pct,
                            m.games,
                            ys,
                        ));
                    }
                }
            }
            // Fallback when neither repertoire nor user book covers this node.
            if next_moves.is_empty() && st.san_line.len() < 4 {
                let opp_stats = opp_book.filtered_replies(
                    key,
                    our_color.other(),
                    &crate::players::PrepFilterConfig::default(),
                );
                let top_moves: Vec<_> = opp_stats.into_iter().take(2).collect();
                let total: f64 = top_moves.iter().map(|m| f64::from(m.games)).sum();
                if total > 0.0 {
                    for m in top_moves {
                        next_moves.push((
                            m.mv,
                            f64::from(m.games) / total,
                            st.opp_games,
                            st.opp_score_pct,
                            0,
                            None,
                        ));
                    }
                }
            }
        } else {
            let opp_stats = opp_book.moves_for_color(key, our_color.other());
            let total_games: u32 = opp_stats.iter().map(|m| m.games).sum();
            if total_games < config.min_opp_games {
                if !st.san_line.is_empty() {
                    raw_leaves.push(finalize_leaf(&st, "Opponent frontier (<min games)"));
                }
                continue;
            }
            let alpha = 0.25;
            let k = opp_stats.len().max(1) as f64;
            let denom = f64::from(total_games) + alpha * k;
            for m in opp_stats.into_iter().take(4) {
                let share = (f64::from(m.games) + alpha) / denom;
                let osc = if m.wins + m.draws + m.losses > 0 {
                    m.score() * 100.0
                } else {
                    50.0
                };
                next_moves.push((
                    m.mv,
                    share,
                    m.games,
                    osc,
                    st.your_games,
                    st.your_score_pct,
                ));
            }
        }

        if next_moves.is_empty() {
            if !st.san_line.is_empty() {
                raw_leaves.push(finalize_leaf(&st, "Repertoire leaf"));
            }
            continue;
        }

        let mut pushed_any = false;
        for (mv_code, share, og, osc, yg, ys) in next_moves {
            let next_prob = st.prob * share;
            if next_prob < config.min_prob {
                continue;
            }
            let Some(mv) = decode_move(&st.pos, mv_code) else {
                continue;
            };
            let san = SanPlus::from_move(st.pos.clone(), mv).to_string();
            let next_pos = st.pos.clone().play_unchecked(mv);
            let uci = UciMove::from_move(mv, CastlingMode::Standard).to_string();
            let mut san_line = st.san_line.clone();
            san_line.push(san);
            let mut uci_line = st.uci_line.clone();
            uci_line.push(uci);
            heap.push(BeamState {
                prob: next_prob,
                pos: next_pos,
                san_line,
                uci_line,
                opp_games: og,
                opp_score_pct: osc,
                your_games: yg,
                your_score_pct: ys,
            });
            pushed_any = true;
        }

        if !pushed_any && !st.san_line.is_empty() {
            raw_leaves.push(finalize_leaf(&st, "Below probability cutoff"));
        }
    }

    raw_leaves.sort_by(|a, b| {
        b.reach_prob
            .partial_cmp(&a.reach_prob)
            .unwrap_or(Ordering::Equal)
            .then_with(|| b.plies.cmp(&a.plies))
    });

    // Deduplicate prefix-dominated lines and exact duplicates.
    let mut picked: Vec<BattlegroundLine> = Vec::new();
    let mut seen_fen: HashSet<String> = HashSet::new();
    for cand in raw_leaves {
        if !seen_fen.insert(cand.final_fen.clone()) {
            continue;
        }
        let dominates = picked.iter().any(|p| {
            let min_l = p.uci_line.len().min(cand.uci_line.len());
            min_l >= 6 && p.uci_line[..min_l] == cand.uci_line[..min_l]
        });
        if dominates {
            continue;
        }
        picked.push(cand);
        if picked.len() >= config.max_results {
            break;
        }
    }
    picked
}

/// One detected shift in an opponent's recent opening choices.
#[derive(Clone, Debug, PartialEq)]
pub struct RepertoireDriftItem {
    pub fen: String,
    pub prefix_san: String,
    pub move_san: String,
    pub recent_games: u32,
    pub recent_share: f32,
    pub older_games: u32,
    pub older_share: f32,
    pub delta_pct: f32,
    pub latest_date: u32,
    pub is_new_weapon: bool,
}

fn parse_date_yyyymmdd(raw: &str) -> u32 {
    let mut nums = raw.split(['.', '-', '/']).filter_map(|p| p.parse::<u32>().ok());
    let y = nums.next().unwrap_or(0);
    if y < 1000 {
        return 0;
    }
    let m = nums.next().unwrap_or(0).min(12);
    let d = nums.next().unwrap_or(0).min(31);
    y * 10_000 + m * 100 + d
}

/// Diff opponent's recent opening frequencies (`date >= recent_cutoff_yyyymmdd`)
/// against older history to spotlight newly adopted or abandoned lines.
#[must_use]
pub fn analyze_repertoire_drift(
    games: &[Game],
    player_keys: &[String],
    color: Color,
    recent_cutoff_yyyymmdd: u32,
) -> Vec<RepertoireDriftItem> {
    let key_set: HashSet<&str> = player_keys.iter().map(String::as_str).collect();
    if key_set.is_empty() {
        return Vec::new();
    }

    #[derive(Default)]
    struct NodeBucket {
        fen: String,
        prefix_san: String,
        recent_total: u32,
        older_total: u32,
        recent_moves: HashMap<String, (u32, u32)>, // san -> (count, latest_date)
        older_moves: HashMap<String, u32>,
    }

    let mut nodes: HashMap<u64, NodeBucket> = HashMap::new();
    for game in games {
        let side_name = if color == Color::White {
            game.white()
        } else {
            game.black()
        };
        let Some(pk) = players::player_key(side_name) else {
            continue;
        };
        if !key_set.contains(pk.as_str()) {
            continue;
        }
        let date = parse_date_yyyymmdd(game.date());
        let is_recent = date >= recent_cutoff_yyyymmdd && date > 0;
        let mut cur = 0usize;
        let mut prefix = Vec::new();
        let mut ply = 0usize;
        while ply <= 10
            && let Some(&next) = game.nodes.get(cur).and_then(|n| n.children.first())
        {
            let parent = &game.nodes[cur];
            let child = &game.nodes[next];
            if parent.pos.turn() == color {
                let k = position_key(&parent.pos);
                let entry = nodes.entry(k).or_insert_with(|| NodeBucket {
                    fen: Fen::from_position(&parent.pos, EnPassantMode::Legal).to_string(),
                    prefix_san: prefix.join(" "),
                    ..NodeBucket::default()
                });
                let san = child.mv.as_ref().map(|m| m.san.clone()).unwrap_or_default();
                if is_recent {
                    entry.recent_total += 1;
                    let mv_e = entry.recent_moves.entry(san).or_insert((0, 0));
                    mv_e.0 += 1;
                    mv_e.1 = mv_e.1.max(date);
                } else {
                    entry.older_total += 1;
                    *entry.older_moves.entry(san).or_default() += 1;
                }
            }
            if let Some(ply_mv) = &child.mv
                && !ply_mv.san.is_empty()
            {
                prefix.push(ply_mv.san.clone());
            }
            cur = next;
            ply += 1;
        }
    }

    let mut out = Vec::new();
    for bucket in nodes.into_values() {
        if bucket.recent_total < 2 || bucket.older_total < 2 {
            continue;
        }
        let all_moves: HashSet<String> = bucket
            .recent_moves
            .keys()
            .chain(bucket.older_moves.keys())
            .cloned()
            .collect();
        for mv_san in all_moves {
            let (rg, latest_date) = bucket.recent_moves.get(&mv_san).copied().unwrap_or((0, 0));
            let og = bucket.older_moves.get(&mv_san).copied().unwrap_or(0);
            let rs = rg as f32 / bucket.recent_total as f32;
            let os = og as f32 / bucket.older_total as f32;
            let delta = (rs - os) * 100.0;
            let is_new = og == 0 && rg >= 2;
            if is_new || (delta.abs() >= 15.0 && (rg >= 2 || og >= 3)) {
                out.push(RepertoireDriftItem {
                    fen: bucket.fen.clone(),
                    prefix_san: bucket.prefix_san.clone(),
                    move_san: mv_san,
                    recent_games: rg,
                    recent_share: rs * 100.0,
                    older_games: og,
                    older_share: os * 100.0,
                    delta_pct: delta,
                    latest_date,
                    is_new_weapon: is_new,
                });
            }
        }
    }
    out.sort_by(|a, b| {
        b.is_new_weapon
            .cmp(&a.is_new_weapon)
            .then_with(|| {
                b.delta_pct
                    .abs()
                    .partial_cmp(&a.delta_pct.abs())
                    .unwrap_or(Ordering::Equal)
            })
    });
    out.truncate(20);
    out
}

/// Clock & time-trouble profile mined from `[%clk]` tags.
#[derive(Clone, Debug, PartialEq)]
pub struct ClockProfile {
    pub games_with_clocks: usize,
    pub avg_book_exit_ply: Option<f32>,
    pub median_opening_secs: Option<f32>,
    pub median_middlegame_secs: Option<f32>,
    pub median_endgame_secs: Option<f32>,
    pub time_trouble_games: usize,
    pub time_trouble_rate_pct: f32,
    pub avg_clock_move_30_secs: Option<f32>,
}

fn median_f32(vals: &mut [f32]) -> Option<f32> {
    if vals.is_empty() {
        return None;
    }
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let mid = vals.len() / 2;
    if vals.len() % 2 == 1 {
        Some(vals[mid])
    } else {
        Some((vals[mid - 1] + vals[mid]) * 0.5)
    }
}

/// Profile a player's clock habits and time-trouble frequency across `games`.
#[must_use]
pub fn analyze_clock_profile(games: &[Game], player_keys: &[String]) -> Option<ClockProfile> {
    let key_set: HashSet<&str> = player_keys.iter().map(String::as_str).collect();
    if key_set.is_empty() {
        return None;
    }

    let mut games_with_clocks = 0usize;
    let mut book_exit_plies: Vec<f32> = Vec::new();
    let mut opening_times: Vec<f32> = Vec::new();
    let mut middle_times: Vec<f32> = Vec::new();
    let mut end_times: Vec<f32> = Vec::new();
    let mut move_30_clocks: Vec<f32> = Vec::new();
    let mut time_trouble_games = 0usize;

    for game in games {
        let w_match = players::player_key(game.white())
            .is_some_and(|k| key_set.contains(k.as_str()));
        let b_match = players::player_key(game.black())
            .is_some_and(|k| key_set.contains(k.as_str()));
        if !w_match && !b_match {
            continue;
        }
        let target_color = if w_match { Color::White } else { Color::Black };
        let initial_secs = crate::live::parse_initial_time_centis(game)
            .map(|c| c as f32 / 100.0)
            .unwrap_or(0.0);
        let inc_secs = game
            .header("TimeControl")
            .and_then(|tc| tc.split(':').next())
            .and_then(|stage| stage.split('+').nth(1))
            .and_then(|s| {
                let trimmed = s.trim();
                let prefix_len = trimmed
                    .bytes()
                    .take_while(|b| b.is_ascii_digit() || *b == b'.')
                    .count();
                if prefix_len == 0 {
                    None
                } else {
                    trimmed[..prefix_len].parse::<f32>().ok()
                }
            })
            .filter(|v| v.is_finite())
            .unwrap_or(0.0);

        let mut prev_clk: Option<f32> = None;
        let mut saw_clock = false;
        let mut saw_exit = false;
        let mut saw_tt = false;
        let mut cur = 0usize;
        let mut ply = 0usize;
        while let Some(&next) = game.nodes.get(cur).and_then(|n| n.children.first()) {
            let parent_turn = game.nodes[cur].pos.turn();
            let node = &game.nodes[next];
            ply += 1;
            if parent_turn == target_color
                && let Some(clk) = node.clock
            {
                let rem = clk.centis as f32 / 100.0;
                saw_clock = true;
                let base_init = if initial_secs > 0.0 {
                    initial_secs
                } else {
                    prev_clk.unwrap_or(rem).max(rem)
                };
                if let Some(prev) = prev_clk {
                    let spent = (prev + inc_secs - rem).max(0.0);
                    if ply <= 20 {
                        opening_times.push(spent);
                    } else if ply <= 60 {
                        middle_times.push(spent);
                    } else {
                        end_times.push(spent);
                    }
                    let exit_thresh = (base_init * 0.04).max(25.0);
                    if !saw_exit && ply >= 4 && spent >= exit_thresh {
                        saw_exit = true;
                        book_exit_plies.push(ply as f32);
                    }
                }
                let move_num = ply.div_ceil(2);
                if move_num == 30 {
                    move_30_clocks.push(rem);
                }
                let tt_thresh = (base_init * 0.10).min(300.0).max(30.0);
                if move_num <= 35 && rem <= tt_thresh {
                    saw_tt = true;
                }
                prev_clk = Some(rem);
            }
            cur = next;
        }
        if saw_clock {
            games_with_clocks += 1;
            if saw_tt {
                time_trouble_games += 1;
            }
        }
    }

    if games_with_clocks == 0 {
        return None;
    }
    let avg_book_exit_ply = (!book_exit_plies.is_empty())
        .then(|| book_exit_plies.iter().sum::<f32>() / book_exit_plies.len() as f32);
    let avg_clock_move_30_secs = (!move_30_clocks.is_empty())
        .then(|| move_30_clocks.iter().sum::<f32>() / move_30_clocks.len() as f32);
    Some(ClockProfile {
        games_with_clocks,
        avg_book_exit_ply,
        median_opening_secs: median_f32(&mut opening_times),
        median_middlegame_secs: median_f32(&mut middle_times),
        median_endgame_secs: median_f32(&mut end_times),
        time_trouble_games,
        time_trouble_rate_pct: (time_trouble_games as f32 / games_with_clocks as f32) * 100.0,
        avg_clock_move_30_secs,
    })
}

/// Top opening line summary for a player in a [`TeamDossier`].
#[derive(Clone, Debug, PartialEq)]
pub struct TeamOpeningLine {
    pub eco: String,
    pub line_san: String,
    pub games: u32,
    pub score_pct: f32,
}

/// One player brief inside a [`TeamDossier`].
#[derive(Clone, Debug, PartialEq)]
pub struct TeamPlayerBrief {
    pub board_rank: usize,
    pub name: String,
    pub elo: Option<u32>,
    pub games: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub white_openings: Vec<TeamOpeningLine>,
    pub black_vs_e4: Vec<TeamOpeningLine>,
    pub black_vs_d4: Vec<TeamOpeningLine>,
}

/// Side-by-side Board 1..N scouting dossier for a club/team from a [`LeagueRoster`].
#[derive(Clone, Debug, PartialEq)]
pub struct TeamDossier {
    pub club_name: String,
    pub event_title: String,
    pub players: Vec<TeamPlayerBrief>,
}

fn first_n_san(game: &Game, plies: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = 0usize;
    while out.len() < plies
        && let Some(&next) = game.nodes.get(cur).and_then(|n| n.children.first())
    {
        let san = game.nodes[next]
            .mv
            .as_ref()
            .map_or("", |m| m.san.trim());
        if !san.is_empty() {
            out.push(san.to_string());
        }
        cur = next;
    }
    out
}

fn summarize_openings(entries: &[(String, String, f32)]) -> Vec<TeamOpeningLine> {
    let mut buckets: HashMap<String, (String, u32, f32)> = HashMap::new();
    for (eco, line, score) in entries {
        if line.is_empty() {
            continue;
        }
        let e = buckets
            .entry(line.clone())
            .or_insert_with(|| (eco.clone(), 0, 0.0));
        if e.0.is_empty() && !eco.is_empty() {
            e.0 = eco.clone();
        }
        e.1 += 1;
        e.2 += *score;
    }
    let mut out: Vec<TeamOpeningLine> = buckets
        .into_iter()
        .map(|(line_san, (eco, games, sum))| TeamOpeningLine {
            eco,
            line_san,
            games,
            score_pct: (sum / games as f32) * 100.0,
        })
        .collect();
    out.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| a.line_san.cmp(&b.line_san)));
    out.truncate(3);
    out
}

/// Build a Board 1..`max_boards` scouting sheet for `club_name` from `roster`.
#[must_use]
pub fn build_team_dossier(
    club_name: &str,
    roster: &LeagueRosterIndex,
    max_boards: usize,
) -> TeamDossier {
    let club_lower = club_name.trim().to_lowercase();
    let mut candidates: Vec<_> = roster
        .players
        .iter()
        .filter(|p| {
            p.clubs
                .iter()
                .any(|c| c.to_lowercase() == club_lower || c.to_lowercase().contains(&club_lower))
        })
        .collect();
    candidates.sort_by(|a, b| {
        b.elo
            .unwrap_or(0)
            .cmp(&a.elo.unwrap_or(0))
            .then_with(|| b.games.cmp(&a.games))
            .then_with(|| a.name.cmp(&b.name))
    });
    candidates.truncate(max_boards.max(1));

    let mut briefs = Vec::new();
    for (idx, p) in candidates.into_iter().enumerate() {
        let p_key = players::player_key(&p.name);
        let mut wins = 0u32;
        let mut draws = 0u32;
        let mut losses = 0u32;
        let mut white_lines = Vec::new();
        let mut black_e4 = Vec::new();
        let mut black_d4 = Vec::new();
        for g in &roster.games {
            let is_w = players::player_key(g.white()) == p_key && p_key.is_some();
            let is_b = players::player_key(g.black()) == p_key && p_key.is_some();
            if !is_w && !is_b {
                continue;
            }
            let res = g.result().trim();
            let score = match (res, is_w) {
                ("1-0", true) | ("0-1", false) => {
                    wins += 1;
                    Some(1.0f32)
                }
                ("1/2-1/2", _) => {
                    draws += 1;
                    Some(0.5f32)
                }
                ("0-1", true) | ("1-0", false) => {
                    losses += 1;
                    Some(0.0f32)
                }
                _ => None,
            };
            let san_6 = first_n_san(g, 6);
            let eco = g.header("ECO").unwrap_or("").to_string();
            let line = san_6.join(" ");
            let sc = score.unwrap_or(0.5);
            if is_w {
                white_lines.push((eco, line, sc));
            } else if let Some(first) = san_6.first() {
                if first == "e4" {
                    black_e4.push((eco, line, sc));
                } else if first == "d4" {
                    black_d4.push((eco, line, sc));
                }
            }
        }
        briefs.push(TeamPlayerBrief {
            board_rank: idx + 1,
            name: p.name.clone(),
            elo: p.elo.map(u32::from),
            games: wins + draws + losses,
            wins,
            draws,
            losses,
            white_openings: summarize_openings(&white_lines),
            black_vs_e4: summarize_openings(&black_e4),
            black_vs_d4: summarize_openings(&black_d4),
        });
    }

    TeamDossier {
        club_name: club_name.to_string(),
        event_title: roster.title.clone(),
        players: briefs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::parse_pgn;
    use crate::players::PredictionConfig;

    fn make_game(pgn: &str) -> Game {
        parse_pgn(pgn.as_bytes()).unwrap().into_iter().next().unwrap()
    }

    #[test]
    fn battlegrounds_respect_sparse_sample_gating_and_adaptive_depth() {
        let opp_games = vec![
            make_game("[White \"Me\"][Black \"Opp\"][Result \"1-0\"][Date \"2026.01.01\"] 1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 1-0"),
            make_game("[White \"Other\"][Black \"Opp\"][Result \"0-1\"][Date \"2026.02.01\"] 1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 0-1"),
            make_game("[White \"Other2\"][Black \"Opp\"][Result \"1/2-1/2\"][Date \"2026.03.01\"] 1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 1/2-1/2"),
        ];
        let opp_book = PlayerBook::from_games("opp", "Opp", &opp_games, PredictionConfig::default(), 20261201);

        let our_games = vec![
            make_game("[White \"Me\"][Black \"X\"][Result \"0-1\"][Date \"2026.01.01\"] 1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 0-1"),
            make_game("[White \"Me\"][Black \"Y\"][Result \"0-1\"][Date \"2026.02.01\"] 1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 0-1"),
        ];
        let our_book = PlayerBook::from_games("me", "Me", &our_games, PredictionConfig::default(), 20261201);

        let cfg = BattlegroundConfig {
            min_reliable_user_games: 5,
            min_opp_games: 2,
            max_plies: 12,
            ..BattlegroundConfig::default()
        };
        let lines = find_battlegrounds(
            Some(&our_book),
            &[],
            &opp_book,
            Color::White,
            &Chess::default(),
            cfg,
        );
        assert!(!lines.is_empty());
        // With only 2 user games, score_lag_pct MUST be None (unreliable).
        assert!(lines.iter().all(|l| !l.your_score_reliable && l.score_lag_pct.is_none()));
    }

    #[test]
    fn analyzes_repertoire_drift_and_clock_profile() {
        let games = vec![
            make_game("[White \"Opp\"][Black \"A\"][Result \"1-0\"][Date \"2024.01.01\"] 1. e4 e5 2. Nf3 Nc6 1-0"),
            make_game("[White \"Opp\"][Black \"B\"][Result \"1-0\"][Date \"2024.02.01\"] 1. e4 e5 2. Nf3 Nc6 1-0"),
            make_game("[White \"Opp\"][Black \"C\"][Result \"1-0\"][Date \"2026.05.01\"] 1. d4 d5 2. c4 e6 1-0"),
            make_game("[White \"Opp\"][Black \"D\"][Result \"1-0\"][Date \"2026.06.01\"] 1. d4 d5 2. c4 e6 1-0"),
        ];
        let keys = vec![players::player_key("Opp").unwrap()];
        let drift = analyze_repertoire_drift(&games, &keys, Color::White, 20250101);
        assert!(drift.iter().any(|d| d.move_san == "d4" && d.is_new_weapon));

        let clk_games = vec![make_game(
            "[White \"Opp\"][Black \"A\"][TimeControl \"600+5\"][Result \"1-0\"] 1. e4 {[%clk 0:09:58]} e5 {[%clk 0:09:59]} 2. Nf3 {[%clk 0:09:55]} Nc6 {[%clk 0:09:55]} 3. Bb5 {[%clk 0:08:30]} a6 {[%clk 0:09:40]} 4. Ba4 {[%clk 0:00:40]} 1-0",
        )];
        let profile = analyze_clock_profile(&clk_games, &keys).expect("clock profile");
        assert_eq!(profile.games_with_clocks, 1);
        assert!(profile.avg_book_exit_ply.is_some());
        assert_eq!(profile.time_trouble_games, 1);
    }
}
