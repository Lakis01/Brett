//! Format-agnostic tournament crosstable engine.
//!
//! Builds a [`Crosstable`] from a flat list of [`TournamentGame`]s.
//! Classification:
//! - exactly 2 players and at least 2 games => [`CrosstableKind::Match`]
//! - at most 24 distinct players => [`CrosstableKind::RoundRobin`]
//! - more than 24 distinct players => [`CrosstableKind::Swiss`]

use std::collections::{BTreeSet, HashMap};

/// One game belonging to a tournament.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TournamentGame {
    pub game_index: usize,
    pub white: String,
    pub black: String,
    pub white_title: Option<String>,
    pub black_title: Option<String>,
    pub white_elo: Option<u32>,
    pub black_elo: Option<u32>,
    pub result: String,
    pub round: String,
    pub date: String,
}

/// One scored result from the perspective of the row player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellResult {
    pub game_index: usize,
    pub half_points: u8,
    pub is_white: bool,
    pub round: String,
}

/// A single game in a two-player match, kept in round/date order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchGameEntry {
    pub game_index: usize,
    pub white: String,
    pub black: String,
    pub result: String,
    pub round: String,
    pub date: String,
}

/// Two-player match table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchTable {
    pub players: [String; 2],
    pub entries: Vec<MatchGameEntry>,
}

/// All-play-all table. All vectors are aligned with `players` order
/// (sorted by points -> SB -> direct encounter -> elo).
#[derive(Clone, Debug, PartialEq)]
pub struct RoundRobinTable {
    pub players: Vec<String>,
    pub elos: Vec<Option<u32>>,
    /// `matrix[i][j]` holds row-player-`i` results vs `players[j]`.
    pub matrix: Vec<Vec<Vec<CellResult>>>,
    /// Total points in full points (e.g. 2.5).
    pub points: Vec<f32>,
    /// Sonneborn-Berger scores.
    pub sb: Vec<f32>,
    /// Buchholz scores (sum of opponents' total points).
    pub buchholz: Vec<f32>,
    /// Tournament performance ratings.
    pub tpr: Vec<Option<u32>>,
    /// Live FIDE rating delta estimates (0.1 Elo precision).
    pub elo_delta: Vec<Option<f32>>,
}

/// One ranked Swiss row.
#[derive(Clone, Debug, PartialEq)]
pub struct SwissRow {
    pub player: String,
    pub elo: Option<u32>,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub points: f32,
    pub buchholz: f32,
    pub sb: f32,
    pub tpr: Option<u32>,
    pub elo_delta: Option<f32>,
}

/// Swiss standings, sorted by points -> SB -> direct encounter -> elo.
#[derive(Clone, Debug, PartialEq)]
pub struct SwissTable {
    pub rows: Vec<SwissRow>,
}

/// Which shape the tournament takes.
#[derive(Clone, Debug, PartialEq)]
pub enum CrosstableKind {
    Match(MatchTable),
    RoundRobin(RoundRobinTable),
    Swiss(SwissTable),
}

/// Tournament crosstable.
#[derive(Clone, Debug, PartialEq)]
pub struct Crosstable {
    pub event: String,
    pub site: String,
    pub year: Option<u32>,
    pub games: usize,
    pub average_elo: Option<u32>,
    pub category: Option<u32>,
    pub kind: CrosstableKind,
}

impl Crosstable {
    /// Returns a concise notice when the loaded database clearly holds only
    /// part of the event's games (>25% missing Round-Robin pairings or <3 Swiss rounds).
    #[must_use]
    pub fn partial_table_notice(&self) -> Option<String> {
        match &self.kind {
            CrosstableKind::Match(_) => None,
            CrosstableKind::RoundRobin(rr) => {
                let n = rr.players.len();
                if n < 3 {
                    return None;
                }
                let total_pairs = n * (n - 1) / 2;
                let mut played_pairs = 0usize;
                for i in 0..n {
                    for j in (i + 1)..n {
                        if !rr.matrix[i][j].is_empty() || !rr.matrix[j][i].is_empty() {
                            played_pairs += 1;
                        }
                    }
                }
                (played_pairs * 4 < total_pairs * 3)
                    .then(|| format!("Partial table · {played_pairs}/{total_pairs} pairings in DB"))
            }
            CrosstableKind::Swiss(sw) => {
                let max_rounds = sw
                    .rows
                    .iter()
                    .map(|r| r.wins + r.draws + r.losses)
                    .max()
                    .unwrap_or(0);
                (max_rounds < 3).then(|| format!("Partial table · max {max_rounds} round(s) in DB"))
            }
        }
    }
}

/// Score a result string as `(white_half_points, black_half_points)`.
fn score_result(result: &str) -> Option<(u8, u8)> {
    match result.trim() {
        "1-0" => Some((2, 0)),
        "0-1" => Some((0, 2)),
        "1/2-1/2" => Some((1, 1)),
        _ => None,
    }
}

fn round_key(round: &str) -> (u8, Vec<u32>, String) {
    let trimmed = round.trim();
    if !trimmed.is_empty()
        && trimmed
            .split('.')
            .all(|seg| !seg.is_empty() && seg.parse::<u32>().is_ok())
    {
        let parts: Vec<u32> = trimmed
            .split('.')
            .filter_map(|seg| seg.parse::<u32>().ok())
            .collect();
        (0, parts, String::new())
    } else {
        (1, Vec::new(), trimmed.to_string())
    }
}

fn sorted_games(games: &[TournamentGame]) -> Vec<&TournamentGame> {
    let mut v: Vec<&TournamentGame> = games.iter().collect();
    v.sort_by(|a, b| {
        round_key(&a.round)
            .cmp(&round_key(&b.round))
            .then_with(|| a.date.cmp(&b.date))
            .then_with(|| a.game_index.cmp(&b.game_index))
    });
    v
}

fn player_elos(games: &[TournamentGame]) -> HashMap<String, Option<u32>> {
    let mut map: HashMap<String, Option<u32>> = HashMap::new();
    for g in games {
        let we = g.white_elo.filter(|&e| e > 0);
        let be = g.black_elo.filter(|&e| e > 0);
        map.entry(g.white.clone()).or_insert(we);
        map.entry(g.black.clone()).or_insert(be);
        if map.get(g.white.as_str()) == Some(&None) && we.is_some() {
            map.insert(g.white.clone(), we);
        }
        if map.get(g.black.as_str()) == Some(&None) && be.is_some() {
            map.insert(g.black.clone(), be);
        }
    }
    map
}

fn compute_average_elo(elo_map: &HashMap<String, Option<u32>>) -> Option<u32> {
    let elos: Vec<u32> = elo_map.values().filter_map(|e| *e).collect();
    if elos.is_empty() {
        return None;
    }
    let sum: u64 = elos.iter().map(|e| u64::from(*e)).sum();
    Some((sum as f64 / elos.len() as f64).round() as u32)
}

fn category_for(avg: Option<u32>) -> Option<u32> {
    match avg {
        Some(a) if a >= 2251 => Some(1 + (a - 2251) / 25),
        _ => None,
    }
}

/// Compute FIDE rating delta (`K = 10` for ≥ 2400, else `K = 20`) from
/// `(opponent_elo, score)` pairs, rounded to 0.1 Elo.
#[must_use]
pub fn fide_elo_delta(player_elo: u32, games: &[(u32, f32)]) -> f32 {
    if games.is_empty() {
        return 0.0;
    }
    let k = if player_elo >= 2400 { 10.0_f64 } else { 20.0_f64 };
    let mut delta = 0.0_f64;
    for &(opp_elo, score) in games {
        let diff = (f64::from(opp_elo) - f64::from(player_elo)).clamp(-400.0, 400.0);
        let expected = 1.0 / (1.0 + 10.0_f64.powf(diff / 400.0));
        delta += k * (f64::from(score) - expected);
    }
    let rounded = ((delta * 10.0).round() / 10.0) as f32;
    if rounded == 0.0 { 0.0 } else { rounded }
}

/// Performance rating via inverted logistic curve, clamped at the ends.
fn performance_rating(avg_opp: f64, score: f64, played: usize) -> Option<u32> {
    if played == 0 {
        return None;
    }
    let p = (score / played as f64).clamp(0.01, 0.99);
    let dp = -400.0 * (1.0 / p - 1.0).log10();
    Some((avg_opp + dp).round().clamp(0.0, 4000.0) as u32)
}

/// Build a crosstable from a flat game list.
#[allow(clippy::too_many_lines)]
pub fn build_crosstable(
    event: &str,
    site: &str,
    year: Option<u32>,
    games: &[TournamentGame],
) -> Crosstable {
    let mut names = BTreeSet::new();
    for g in games {
        names.insert(g.white.clone());
        names.insert(g.black.clone());
    }
    let elo_map = player_elos(games);
    let average_elo = compute_average_elo(&elo_map);
    let category = category_for(average_elo);

    let base = Crosstable {
        event: event.to_string(),
        site: site.to_string(),
        year,
        games: games.len(),
        average_elo,
        category,
        kind: CrosstableKind::RoundRobin(RoundRobinTable {
            players: Vec::new(),
            elos: Vec::new(),
            matrix: Vec::new(),
            points: Vec::new(),
            sb: Vec::new(),
            buchholz: Vec::new(),
            tpr: Vec::new(),
            elo_delta: Vec::new(),
        }),
    };

    if names.len() == 2 && games.len() >= 2 {
        let ordered: Vec<String> = names.into_iter().collect();
        let entries = sorted_games(games)
            .into_iter()
            .filter(|g| g.white != g.black)
            .map(|g| MatchGameEntry {
                game_index: g.game_index,
                white: g.white.clone(),
                black: g.black.clone(),
                result: g.result.clone(),
                round: g.round.clone(),
                date: g.date.clone(),
            })
            .collect();
        return Crosstable {
            kind: CrosstableKind::Match(MatchTable {
                players: [ordered[0].clone(), ordered[1].clone()],
                entries,
            }),
            ..base
        };
    }

    if names.len() <= 24 {
        return Crosstable {
            kind: CrosstableKind::RoundRobin(build_round_robin(games, &elo_map)),
            ..base
        };
    }

    Crosstable {
        kind: CrosstableKind::Swiss(build_swiss(games, &elo_map)),
        ..base
    }
}

fn build_round_robin(
    games: &[TournamentGame],
    elo_map: &HashMap<String, Option<u32>>,
) -> RoundRobinTable {
    let mut names: Vec<String> = {
        let mut s = BTreeSet::new();
        for g in games {
            s.insert(g.white.clone());
            s.insert(g.black.clone());
        }
        s.into_iter().collect()
    };
    names.sort();
    let n = names.len();
    let idx: HashMap<&str, usize> = names
        .iter()
        .enumerate()
        .map(|(i, p)| (p.as_str(), i))
        .collect();

    // half-points per player and points-vs-opponent (full points).
    let mut halves = vec![0u32; n];
    let mut vs: HashMap<(usize, usize), f32> = HashMap::new();
    let mut matrix: Vec<Vec<Vec<CellResult>>> = vec![vec![Vec::new(); n]; n];

    for g in games {
        let Some((w, b)) = score_result(&g.result) else {
            continue;
        };
        if g.white == g.black {
            continue;
        }
        let wi = idx[g.white.as_str()];
        let bi = idx[g.black.as_str()];
        halves[wi] += u32::from(w);
        halves[bi] += u32::from(b);
        *vs.entry((wi, bi)).or_insert(0.0) += f32::from(w) / 2.0;
        *vs.entry((bi, wi)).or_insert(0.0) += f32::from(b) / 2.0;
        matrix[wi][bi].push(CellResult {
            game_index: g.game_index,
            half_points: w,
            is_white: true,
            round: g.round.clone(),
        });
        matrix[bi][wi].push(CellResult {
            game_index: g.game_index,
            half_points: b,
            is_white: false,
            round: g.round.clone(),
        });
    }

    let totals: Vec<f32> = halves.iter().map(|h| *h as f32 / 2.0).collect();
    let mut sb = vec![0.0f32; n];
    let mut buchholz = vec![0.0f32; n];
    let mut tpr_vec: Vec<Option<u32>> = vec![None; n];
    let mut delta_vec: Vec<Option<f32>> = vec![None; n];
    for i in 0..n {
        let mut s = 0.0;
        let mut bh = 0.0;
        let mut opp_pairs: Vec<(u32, f32)> = Vec::new();
        let mut opp_elos: Vec<u32> = Vec::new();
        for j in 0..n {
            if i == j {
                continue;
            }
            let played = matrix[i][j].len();
            if played > 0 {
                bh += totals[j] * played as f32;
                if let Some(oe) = elo_map.get(&names[j]).copied().flatten() {
                    for cell in &matrix[i][j] {
                        opp_elos.push(oe);
                        opp_pairs.push((oe, f32::from(cell.half_points) / 2.0));
                    }
                }
            }
            s += vs.get(&(i, j)).copied().unwrap_or(0.0) * totals[j];
        }
        sb[i] = s;
        buchholz[i] = bh;
        if !opp_pairs.is_empty() {
            let avg = opp_elos.iter().map(|e| f64::from(*e)).sum::<f64>() / opp_elos.len() as f64;
            let opp_score: f64 = opp_pairs.iter().map(|(_, sc)| f64::from(*sc)).sum();
            tpr_vec[i] = performance_rating(avg, opp_score, opp_pairs.len());
        }
        if let Some(pe) = elo_map.get(&names[i]).copied().flatten()
            && !opp_pairs.is_empty()
        {
            delta_vec[i] = Some(fide_elo_delta(pe, &opp_pairs));
        }
    }

    let elo_of = |i: usize| -> u32 { elo_map.get(&names[i]).copied().flatten().unwrap_or(0) };
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        totals[b]
            .partial_cmp(&totals[a])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                sb[b]
                    .partial_cmp(&sb[a])
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| elo_of(b).cmp(&elo_of(a)))
            .then_with(|| names[a].cmp(&names[b]))
    });
    // Break remaining (points, sb) ties via transitive direct-encounter mini-table.
    let mut group_start = 0;
    while group_start < order.len() {
        let mut group_end = group_start + 1;
        while group_end < order.len()
            && (totals[order[group_end]] - totals[order[group_start]]).abs() < 1e-4
            && (sb[order[group_end]] - sb[order[group_start]]).abs() < 1e-4
        {
            group_end += 1;
        }
        if group_end - group_start > 1 {
            let group: Vec<usize> = order[group_start..group_end].to_vec();
            let de_scores: HashMap<usize, f32> = group
                .iter()
                .map(|&player| {
                    let score: f32 = group
                        .iter()
                        .filter(|&&opp| opp != player)
                        .map(|&opp| vs.get(&(player, opp)).copied().unwrap_or(0.0))
                        .sum();
                    (player, score)
                })
                .collect();
            order[group_start..group_end].sort_by(|&a, &b| {
                de_scores[&b]
                    .partial_cmp(&de_scores[&a])
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| elo_of(b).cmp(&elo_of(a)))
                    .then_with(|| names[a].cmp(&names[b]))
            });
        }
        group_start = group_end;
    }

    let permute = |v: &[f32]| order.iter().map(|&i| v[i]).collect::<Vec<_>>();
    let points = permute(&totals);
    let sb_sorted = permute(&sb);
    let buchholz_sorted = permute(&buchholz);
    let tpr_sorted = order.iter().map(|&i| tpr_vec[i]).collect::<Vec<_>>();
    let delta_sorted = order.iter().map(|&i| delta_vec[i]).collect::<Vec<_>>();
    let players = order.iter().map(|&i| names[i].clone()).collect::<Vec<_>>();
    let elos = order
        .iter()
        .map(|&i| elo_map.get(&names[i]).copied().flatten())
        .collect::<Vec<_>>();
    let mut m2: Vec<Vec<Vec<CellResult>>> = vec![vec![Vec::new(); n]; n];
    for (ni, &oi) in order.iter().enumerate() {
        for (nj, &oj) in order.iter().enumerate() {
            m2[ni][nj] = matrix[oi][oj].clone();
        }
    }
    RoundRobinTable {
        players,
        elos,
        matrix: m2,
        points,
        sb: sb_sorted,
        buchholz: buchholz_sorted,
        tpr: tpr_sorted,
        elo_delta: delta_sorted,
    }
}

fn build_swiss(games: &[TournamentGame], elo_map: &HashMap<String, Option<u32>>) -> SwissTable {
    #[derive(Default)]
    struct Acc {
        wins: u32,
        draws: u32,
        losses: u32,
        halves: u32,
        // (opponent name, half points scored in that game)
        scored: Vec<(String, u8)>,
    }
    let mut acc: HashMap<String, Acc> = HashMap::new();
    for g in games {
        acc.entry(g.white.clone()).or_default();
        acc.entry(g.black.clone()).or_default();
    }
    for g in games {
        let Some((w, b)) = score_result(&g.result) else {
            continue;
        };
        if g.white == g.black {
            continue;
        }
        {
            let a = acc.get_mut(g.white.as_str()).expect("white entry");
            a.halves += u32::from(w);
            match w {
                2 => a.wins += 1,
                1 => a.draws += 1,
                _ => a.losses += 1,
            }
            a.scored.push((g.black.clone(), w));
        }
        {
            let a = acc.get_mut(g.black.as_str()).expect("black entry");
            a.halves += u32::from(b);
            match b {
                2 => a.wins += 1,
                1 => a.draws += 1,
                _ => a.losses += 1,
            }
            a.scored.push((g.white.clone(), b));
        }
    }

    let totals: HashMap<String, f32> = acc
        .iter()
        .map(|(p, a)| (p.clone(), a.halves as f32 / 2.0))
        .collect();
    // head-to-head helper
    let mut vs: HashMap<(String, String), f32> = HashMap::new();
    for (p, a) in &acc {
        for (opp, h) in &a.scored {
            *vs.entry((p.clone(), opp.clone())).or_insert(0.0) += f32::from(*h) / 2.0;
        }
    }

    let mut rows: Vec<SwissRow> = acc
        .iter()
        .map(|(p, a)| {
            let points = a.halves as f32 / 2.0;
            let buchholz = a
                .scored
                .iter()
                .map(|(opp, _)| totals.get(opp).copied().unwrap_or(0.0))
                .sum();
            let sb = a
                .scored
                .iter()
                .map(|(opp, h)| f32::from(*h) / 2.0 * totals.get(opp).copied().unwrap_or(0.0))
                .sum();
            let opp_pairs: Vec<(u32, f32)> = a
                .scored
                .iter()
                .filter_map(|(opp, h)| {
                    elo_map
                        .get(opp)
                        .copied()
                        .flatten()
                        .map(|oe| (oe, f32::from(*h) / 2.0))
                })
                .collect();
            let opp_elos: Vec<u32> = opp_pairs.iter().map(|(e, _)| *e).collect();
            let tpr = if opp_elos.is_empty() {
                None
            } else {
                let avg =
                    opp_elos.iter().map(|e| f64::from(*e)).sum::<f64>() / opp_elos.len() as f64;
                let opp_score: f64 = opp_pairs.iter().map(|(_, sc)| f64::from(*sc)).sum();
                performance_rating(avg, opp_score, opp_pairs.len())
            };
            let my_elo = elo_map.get(p).copied().flatten();
            let elo_delta = my_elo
                .filter(|_| !opp_pairs.is_empty())
                .map(|pe| fide_elo_delta(pe, &opp_pairs));
            SwissRow {
                player: p.clone(),
                elo: my_elo,
                wins: a.wins,
                draws: a.draws,
                losses: a.losses,
                points,
                buchholz,
                sb,
                tpr,
                elo_delta,
            }
        })
        .collect();

    rows.sort_by(|a, b| {
        b.points
            .partial_cmp(&a.points)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.sb.partial_cmp(&a.sb).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(|| b.elo.unwrap_or(0).cmp(&a.elo.unwrap_or(0)))
            .then_with(|| a.player.cmp(&b.player))
    });
    // Break remaining (points, sb) ties via transitive direct-encounter mini-table.
    let mut group_start = 0;
    while group_start < rows.len() {
        let mut group_end = group_start + 1;
        while group_end < rows.len()
            && (rows[group_end].points - rows[group_start].points).abs() < 1e-4
            && (rows[group_end].sb - rows[group_start].sb).abs() < 1e-4
        {
            group_end += 1;
        }
        if group_end - group_start > 1 {
            let group_players: Vec<String> = rows[group_start..group_end]
                .iter()
                .map(|r| r.player.clone())
                .collect();
            let de_scores: HashMap<String, f32> = group_players
                .iter()
                .map(|player| {
                    let score: f32 = group_players
                        .iter()
                        .filter(|opp| *opp != player)
                        .map(|opp| {
                            vs.get(&(player.clone(), opp.clone()))
                                .copied()
                                .unwrap_or(0.0)
                        })
                        .sum();
                    (player.clone(), score)
                })
                .collect();
            rows[group_start..group_end].sort_by(|a, b| {
                de_scores[&b.player]
                    .partial_cmp(&de_scores[&a.player])
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| b.elo.unwrap_or(0).cmp(&a.elo.unwrap_or(0)))
                    .then_with(|| a.player.cmp(&b.player))
            });
        }
        group_start = group_end;
    }
    SwissTable { rows }
}

/// Convert a slice of parsed [`crate::domain::Game`]s (e.g. live broadcast
/// round games or league rosters) directly into a [`Crosstable`].
#[must_use]
pub fn build_crosstable_from_games(event: &str, games: &[crate::domain::Game]) -> Crosstable {
    let tg: Vec<TournamentGame> = games
        .iter()
        .enumerate()
        .map(|(idx, g)| TournamentGame {
            game_index: idx,
            white: g.white().to_string(),
            black: g.black().to_string(),
            white_title: g.header("WhiteTitle").map(str::to_string),
            black_title: g.header("BlackTitle").map(str::to_string),
            white_elo: g
                .header("WhiteElo")
                .and_then(|s| s.trim().parse::<u32>().ok())
                .filter(|&e| e > 0),
            black_elo: g
                .header("BlackElo")
                .and_then(|s| s.trim().parse::<u32>().ok())
                .filter(|&e| e > 0),
            result: g.result().to_string(),
            round: g.header("Round").unwrap_or("").to_string(),
            date: g.date().to_string(),
        })
        .collect();
    build_crosstable(event, "", None, &tg)
}

/// Return uniform ranked standings rows for Swiss, Round-Robin, or Match tables.
#[must_use]
pub fn standings_rows(table: &Crosstable) -> Vec<SwissRow> {
    match &table.kind {
        CrosstableKind::Swiss(sw) => sw.rows.clone(),
        CrosstableKind::RoundRobin(rr) => rr
            .players
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let mut w = 0u32;
                let mut d = 0u32;
                let mut l = 0u32;
                for j in 0..rr.players.len() {
                    if i == j {
                        continue;
                    }
                    for cell in &rr.matrix[i][j] {
                        match cell.half_points {
                            2 => w += 1,
                            1 => d += 1,
                            _ => l += 1,
                        }
                    }
                }
                SwissRow {
                    player: name.clone(),
                    elo: rr.elos.get(i).copied().flatten(),
                    wins: w,
                    draws: d,
                    losses: l,
                    points: rr.points.get(i).copied().unwrap_or(0.0),
                    buchholz: rr.buchholz.get(i).copied().unwrap_or(0.0),
                    sb: rr.sb.get(i).copied().unwrap_or(0.0),
                    tpr: rr.tpr.get(i).copied().flatten(),
                    elo_delta: rr.elo_delta.get(i).copied().flatten(),
                }
            })
            .collect(),
        CrosstableKind::Match(mt) => {
            let mut rows = Vec::new();
            for p in &mt.players {
                let mut w = 0u32;
                let mut d = 0u32;
                let mut l = 0u32;
                for e in &mt.entries {
                    let is_w = &e.white == p;
                    let is_b = &e.black == p;
                    if !is_w && !is_b {
                        continue;
                    }
                    match (e.result.trim(), is_w) {
                        ("1-0", true) | ("0-1", false) => w += 1,
                        ("1/2-1/2", _) => d += 1,
                        ("0-1", true) | ("1-0", false) => l += 1,
                        _ => {}
                    }
                }
                rows.push(SwissRow {
                    player: p.clone(),
                    elo: None,
                    wins: w,
                    draws: d,
                    losses: l,
                    points: w as f32 + d as f32 * 0.5,
                    buchholz: 0.0,
                    sb: 0.0,
                    tpr: None,
                    elo_delta: None,
                });
            }
            rows.sort_by(|a, b| {
                b.points
                    .partial_cmp(&a.points)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            rows
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(
        game_index: usize,
        white: &str,
        black: &str,
        white_elo: Option<u32>,
        black_elo: Option<u32>,
        result: &str,
        round: &str,
    ) -> TournamentGame {
        TournamentGame {
            game_index,
            white: white.to_string(),
            black: black.to_string(),
            white_title: None,
            black_title: None,
            white_elo,
            black_elo,
            result: result.to_string(),
            round: round.to_string(),
            date: "2024.11.01".to_string(),
        }
    }

    #[test]
    fn builds_match_table_for_two_player_world_championship() {
        let games = vec![
            game(
                0,
                "Ding Liren",
                "Gukesh D",
                Some(2728),
                Some(2783),
                "1/2-1/2",
                "1",
            ),
            game(
                1,
                "Gukesh D",
                "Ding Liren",
                Some(2783),
                Some(2728),
                "1-0",
                "2",
            ),
            game(
                2,
                "Ding Liren",
                "Gukesh D",
                Some(2728),
                Some(2783),
                "1-0",
                "3",
            ),
            game(
                3,
                "Gukesh D",
                "Ding Liren",
                Some(2783),
                Some(2728),
                "0-1",
                "4",
            ),
        ];
        let ct = build_crosstable("World Championship", "Singapore", Some(2024), &games);
        assert_eq!(ct.games, 4);
        let CrosstableKind::Match(m) = &ct.kind else {
            panic!("expected Match, got {:?}", ct.kind);
        };
        assert_eq!(m.players.len(), 2);
        assert!(m.players.contains(&"Ding Liren".to_string()));
        assert!(m.players.contains(&"Gukesh D".to_string()));
        // round/date order preserved
        let rounds: Vec<&str> = m.entries.iter().map(|e| e.round.as_str()).collect();
        assert_eq!(rounds, vec!["1", "2", "3", "4"]);
        // game_index click-through: entry order maps back to source games
        for e in &m.entries {
            let src = &games[e.game_index];
            assert_eq!(src.white, e.white);
            assert_eq!(src.black, e.black);
            assert_eq!(src.result, e.result);
        }
    }

    #[test]
    fn builds_all_play_all_crosstable_with_sonneborn_berger_tiebreak() {
        let games = vec![
            game(0, "Carlsen", "Nepo", Some(2830), Some(2758), "1-0", "1"),
            game(1, "Ding", "Gukesh", Some(2728), Some(2783), "1-0", "1"),
            game(2, "Carlsen", "Ding", Some(2830), Some(2728), "1/2-1/2", "2"),
            game(3, "Nepo", "Gukesh", Some(2758), Some(2783), "1-0", "2"),
            game(
                4,
                "Carlsen",
                "Gukesh",
                Some(2830),
                Some(2783),
                "1/2-1/2",
                "3",
            ),
            game(5, "Nepo", "Ding", Some(2758), Some(2728), "1/2-1/2", "3"),
        ];
        let ct = build_crosstable("Candidates Demo", "Madrid", Some(2024), &games);
        assert_eq!(ct.games, 6);
        let CrosstableKind::RoundRobin(rr) = &ct.kind else {
            panic!("expected RoundRobin, got {:?}", ct.kind);
        };
        // Carlsen and Ding both on 2.0; Carlsen wins on SB.
        assert_eq!(rr.players[0], "Carlsen");
        assert_eq!(rr.players[1], "Ding");
        assert!((rr.points[0] - 2.0).abs() < 1e-6);
        assert!((rr.points[1] - 2.0).abs() < 1e-6);
        assert!(rr.sb[0] > rr.sb[1]);
        // matrix dimensions and diagonal empty
        assert_eq!(rr.matrix.len(), 4);
        for (i, row) in rr.matrix.iter().enumerate() {
            assert_eq!(row.len(), 4);
            assert!(row[i].is_empty());
        }
        // Carlsen row vs Ding cell exists with a draw as white-or-black
        let ci = rr.players.iter().position(|p| p == "Carlsen").unwrap();
        let di = rr.players.iter().position(|p| p == "Ding").unwrap();
        assert_eq!(rr.matrix[ci][di].len(), 1);
        assert_eq!(rr.matrix[ci][di][0].half_points, 1);
        // category: avg of 2830,2758,2728,2783 = 2774.75 -> 2775
        // 1 + floor((2775-2251)/25) = 1 + 20 = 21
        assert_eq!(ct.average_elo, Some(2775));
        assert_eq!(ct.category, Some(21));
    }

    #[test]
    fn builds_swiss_standings_when_players_exceed_24() {
        let mut games = Vec::new();
        for i in 0..13 {
            let w = format!("Player{i:02}");
            let b = format!("Player{:02}", i + 13);
            games.push(game(
                i,
                &w,
                &b,
                Some(2000 + i as u32 * 10),
                Some(2000 + (i + 13) as u32 * 10),
                "1-0",
                "1",
            ));
        }
        let ct = build_crosstable("Open", "Nowhere", Some(2024), &games);
        let CrosstableKind::Swiss(swiss) = &ct.kind else {
            panic!("expected Swiss, got {:?}", ct.kind);
        };
        assert_eq!(swiss.rows.len(), 26);
        // winners sorted first
        assert!((swiss.rows[0].points - 1.0).abs() < 1e-6);
        assert_eq!(swiss.rows[0].wins, 1);
        assert_eq!(swiss.rows[0].draws, 0);
        assert_eq!(swiss.rows[0].losses, 0);
        // losers at the bottom
        let last = swiss.rows.last().unwrap();
        assert!((last.points - 0.0).abs() < 1e-6);
        assert_eq!(last.losses, 1);
        // TPR present for played games (winners beat rated opposition)
        assert!(swiss.rows[0].tpr.is_some());
        // points + SB present
        assert!(swiss.rows[0].sb >= 0.0);
        // Only 1 round present => partial-table warning appears.
        assert!(ct.partial_table_notice().is_some());

        let rr_complete = build_crosstable(
            "Full RR",
            "City",
            Some(2024),
            &[
                game(0, "A", "B", Some(2600), Some(2600), "1-0", "1"),
                game(1, "C", "D", Some(2600), Some(2600), "1-0", "1"),
                game(2, "A", "C", Some(2600), Some(2600), "1/2-1/2", "2"),
                game(3, "B", "D", Some(2600), Some(2600), "1-0", "2"),
                game(4, "A", "D", Some(2600), Some(2600), "1-0", "3"),
                game(5, "B", "C", Some(2600), Some(2600), "1/2-1/2", "3"),
            ],
        );
        assert_eq!(rr_complete.partial_table_notice(), None);

        let rr_sparse = build_crosstable(
            "Sparse RR",
            "City",
            Some(2024),
            &[
                game(0, "A", "B", Some(2600), Some(2600), "1-0", "1"),
                game(1, "C", "D", Some(2600), Some(2600), "1-0", "1"),
            ],
        );
        assert!(rr_sparse.partial_table_notice().is_some());
    }

    #[test]
    fn fide_elo_delta_buchholz_and_standings_rows_work() {
        // K=10 for >= 2400: even score vs equal opponent gives 0.0; win gives +5.0.
        assert!((fide_elo_delta(2500, &[(2500, 1.0)]) - 5.0).abs() < 0.15);
        assert!((fide_elo_delta(2500, &[(2500, 0.5)]) - 0.0).abs() < 0.05);
        // K=20 for < 2400: win vs equal opponent gives +10.0.
        assert!((fide_elo_delta(2200, &[(2200, 1.0)]) - 10.0).abs() < 0.15);

        let mut g1 = crate::domain::Game::default();
        g1.set_header("White", "Alpha".into());
        g1.set_header("Black", "Beta".into());
        g1.set_header("WhiteElo", "2450".into());
        g1.set_header("BlackElo", "2450".into());
        g1.set_header("Result", "1-0".into());
        g1.set_header("Round", "1".into());

        let mut g2 = crate::domain::Game::default();
        g2.set_header("White", "Gamma".into());
        g2.set_header("Black", "Alpha".into());
        g2.set_header("WhiteElo", "2450".into());
        g2.set_header("BlackElo", "2450".into());
        g2.set_header("Result", "0-1".into());
        g2.set_header("Round", "2".into());

        let mut g3 = crate::domain::Game::default();
        g3.set_header("White", "Beta".into());
        g3.set_header("Black", "Gamma".into());
        g3.set_header("WhiteElo", "2450".into());
        g3.set_header("BlackElo", "2450".into());
        g3.set_header("Result", "1-0".into());
        g3.set_header("Round", "3".into());

        let table = build_crosstable_from_games("Open Test", &[g1, g2, g3]);
        let rows = standings_rows(&table);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].player, "Alpha");
        assert!((rows[0].points - 2.0).abs() < 0.01);
        assert!(rows[0].buchholz > 0.0);
        assert!(rows[0].elo_delta.is_some_and(|d| d > 9.0));
        assert_eq!(rows[1].player, "Beta");
        assert_eq!(rows[2].player, "Gamma");
    }

    #[test]
    fn three_way_cycle_mixed_tpr_and_zero_delta_are_well_behaved() {
        let mk = |w: &str, b: &str, we: Option<&str>, be: Option<&str>, r: &str, rnd: &str| {
            let mut g = crate::domain::Game::default();
            g.set_header("White", w.into());
            g.set_header("Black", b.into());
            if let Some(e) = we {
                g.set_header("WhiteElo", e.into());
            }
            if let Some(e) = be {
                g.set_header("BlackElo", e.into());
            }
            g.set_header("Result", r.into());
            g.set_header("Round", rnd.into());
            g
        };
        // 3-way cyclic tie (A>B>C>A) with identical points and SB must sort without panic.
        let games = vec![
            mk("Alpha", "Beta", Some("2400"), Some("2400"), "1-0", "1"),
            mk("Beta", "Gamma", Some("2400"), Some("2400"), "1-0", "2"),
            mk("Gamma", "Alpha", Some("2400"), Some("2400"), "1-0", "3"),
        ];
        let table = build_crosstable_from_games("Cycle", &games);
        assert_eq!(standings_rows(&table).len(), 3);

        // Unrated opponent must not inflate/deflate denominator of TPR.
        let mixed = vec![
            mk("Hero", "RatedOpp", Some("2200"), Some("2200"), "1-0", "1"),
            mk("Hero", "UnratedOpp", Some("2200"), None, "0-1", "2"),
            mk("RatedOpp", "UnratedOpp", Some("2200"), None, "1-0", "3"),
        ];
        let mixed_table = build_crosstable_from_games("Mixed", &mixed);
        let hero = standings_rows(&mixed_table)
            .into_iter()
            .find(|r| r.player == "Hero")
            .unwrap();
        // Against RatedOpp (2200), Hero scored 1/1 -> clamped 0.99 performance (~2998), not 0.5/1.
        assert!(hero.tpr.unwrap() > 2800);

        let delta = fide_elo_delta(2500, &[(2500, 0.5)]);
        assert_eq!(delta, 0.0);
        assert!(delta.is_sign_positive());
    }
}
