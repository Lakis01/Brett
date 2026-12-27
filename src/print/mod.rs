//! Backend-neutral document model for print export.
//!
//! The builder walks Brett's arena-based game tree once and produces a flat,
//! deterministic list of printable items. A renderer (Typst first, LaTeX
//! later) only has to turn that list into typeset source; it never needs to
//! understand chess moves or the game tree.

use std::collections::{BTreeMap, BTreeSet};

use crate::chess::{Chess, Color, EnPassantMode, Fen, Position, UciMove};
use crate::domain::{self, Game, Node, PgnEval};
use crate::engine::Score;
use crate::review::{Quality, ReviewState, accuracy_summary, compute_takeaways, explain_move};

mod board;
pub mod typst;

#[cfg(test)]
mod tests;

/// Render a standalone SVG diagram for any chess position.
#[must_use]
pub fn render_board_svg(pos: &Chess) -> String {
    board::board_svg(pos)
}

/// Render a standalone SVG diagram with explicit orientation and optional move arrow (`from` → `to`).
#[must_use]
pub fn render_board_svg_with_arrow(
    pos: &Chess,
    orientation: Color,
    arrow: Option<(crate::chess::Square, crate::chess::Square)>,
) -> String {
    board::board_svg_oriented_with_arrow(pos, orientation, arrow)
}

/// One diagram entry for a Prep Dossier, Tactical Worksheet, or Structure Handout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StudioDiagram {
    pub title: String,
    pub subtitle: String,
    pub solution: String,
    pub svg: String,
}

/// Printable opponent or team-match scouting dossier.
#[derive(Clone, Debug, PartialEq)]
pub struct PrepDossierDoc {
    pub meta: PrintMeta,
    pub title: String,
    pub subtitle: String,
    pub bullets: Vec<(String, String)>,
    pub table_headers: Vec<String>,
    pub table_rows: Vec<Vec<String>>,
    pub diagrams: Vec<StudioDiagram>,
}

/// Two-page tactical worksheet (page 1: puzzles, page 2: answer key).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacticalWorksheetDoc {
    pub meta: PrintMeta,
    pub title: String,
    pub subtitle: String,
    pub items: Vec<StudioDiagram>,
}

/// Strategic pawn-structure handout with SVG diagrams and White/Black plans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructureHandoutDoc {
    pub meta: PrintMeta,
    pub family_name: String,
    pub plans: Vec<StudioDiagram>,
}

/// Build a printable [`StructureHandoutDoc`] for any [`crate::search::StructureFamily`].
#[must_use]
pub fn build_structure_handout(
    family: crate::search::StructureFamily,
    meta: PrintMeta,
) -> StructureHandoutDoc {
    let mut plans = Vec::new();
    for plan in crate::structure_plans::plans_for_family(family) {
        let Ok(fen) = plan.setup_fen.parse::<Fen>() else {
            continue;
        };
        let Ok(pos) = fen.into_position(crate::chess::CastlingMode::Standard) else {
            continue;
        };
        let side = if plan.side == Color::White {
            "White"
        } else {
            "Black"
        };
        let subtitle = match (plan.animated_moves.is_empty(), plan.game_label.is_empty()) {
            (true, true) => String::new(),
            (false, true) => format!("Moves: {}", plan.animated_moves.join(" ")),
            (true, false) => plan.game_label.to_string(),
            (false, false) => format!(
                "{}  ·  Moves: {}",
                plan.game_label,
                plan.animated_moves.join(" ")
            ),
        };
        plans.push(StudioDiagram {
            title: format!("{side} Plan {}: {}", plan.plan_number, plan.title),
            subtitle,
            solution: plan.summary.to_string(),
            svg: board::board_svg(&pos),
        });
    }
    StructureHandoutDoc {
        meta,
        family_name: family.label().to_string(),
        plans,
    }
}

/// Build a printable [`TacticalWorksheetDoc`] from a slice of [`crate::srs_drills::DrillCard`]s.
#[must_use]
pub fn build_tactical_worksheet(
    title: impl Into<String>,
    subtitle: impl Into<String>,
    cards: &[crate::srs_drills::DrillCard],
    meta: PrintMeta,
) -> TacticalWorksheetDoc {
    let mut items = Vec::new();
    for card in cards {
        let Ok(fen) = card.fen.parse::<Fen>() else {
            continue;
        };
        let Ok(pos) = fen.into_position(crate::chess::CastlingMode::Standard) else {
            continue;
        };
        let turn = if card.solver_color == Color::White {
            "White to play"
        } else {
            "Black to play"
        };
        let swing = card
            .eval_swing_cp
            .map(|c| format!(" ({:.1})", c as f32 / 100.0))
            .unwrap_or_default();
        items.push(StudioDiagram {
            title: card.context_label.clone(),
            subtitle: turn.to_string(),
            solution: format!("{}{swing}", card.solution_uci.join(" ")),
            svg: board::board_svg(&pos),
        });
    }
    TacticalWorksheetDoc {
        meta,
        title: title.into(),
        subtitle: subtitle.into(),
        items,
    }
}

/// The orthodox starting position, used to decide whether a game needs an
/// explicit start FEN in its printed heading.
const STANDARD_START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// Page-level metadata shown in the running header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintMeta {
    pub source: String,
    pub owner: String,
    pub date: String,
}

/// One game, ready to be rendered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintDocument {
    pub meta: PrintMeta,
    pub game: PrintGame,
    /// Every requested diagram, sorted by node id. Item references are
    /// indexes into this vector.
    pub diagrams: Vec<Diagram>,
}

/// The printable parts of one game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintGame {
    pub headers: Vec<(String, String)>,
    /// Present only for custom starts and Chess960 positions.
    pub start_fen: Option<String>,
    pub variant: Option<String>,
    pub items: Vec<PrintItem>,
    pub result: String,
}

/// A piece of printed game content, in reading order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrintItem {
    Move(PrintMove),
    /// A human comment, printed as an indented block.
    Comment(String),
    /// Clock and/or evaluation data, printed as a compact bracketed note.
    Annotation(String),
    /// An indented variation line.
    Variation(Vec<PrintItem>),
    /// A reference into [`PrintDocument::diagrams`].
    Diagram(usize),
}

/// One move token in the printed move list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintMove {
    pub text: String,
    /// Mainline moves are bold; variation moves are not.
    pub bold: bool,
}

/// A board diagram at one node of the game tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagram {
    pub node: usize,
    pub fen: String,
    pub caption: String,
    /// SVG source. Filled in by the board renderer.
    pub svg: String,
}

/// Build the printable representation of one game.
///
/// `selected` contains node ids chosen by the user. Invalid ids are ignored.
/// When `include_final` is set, the final mainline position is added (and
/// deduplicated against the selection).
pub fn build_document(
    game: &Game,
    meta: PrintMeta,
    selected: &BTreeSet<usize>,
    include_final: bool,
) -> PrintDocument {
    build_document_with_depth(game, meta, selected, include_final, usize::MAX)
}

/// Build the printable representation with an explicit maximum variation depth.
///
/// - `max_variation_depth = 0`: mainline only (no variations).
/// - `max_variation_depth = 1`: direct variations only (no nested variations).
/// - `max_variation_depth >= 2`: all variations.
pub fn build_document_with_depth(
    game: &Game,
    meta: PrintMeta,
    selected: &BTreeSet<usize>,
    include_final: bool,
    max_variation_depth: usize,
) -> PrintDocument {
    let final_node = game.mainline().last().copied().unwrap_or(0);

    let mut nodes: Vec<usize> = selected
        .iter()
        .copied()
        .filter(|node| game.nodes.get(*node).is_some())
        .collect();
    if include_final {
        nodes.push(final_node);
    }
    nodes.sort_unstable();
    nodes.dedup();

    let diagrams: Vec<Diagram> = nodes
        .iter()
        .map(|&node| {
            let (fen, svg) = match game.nodes.get(node) {
                Some(node) => (
                    Fen::from_position(&node.pos, EnPassantMode::Legal).to_string(),
                    board::board_svg(&node.pos),
                ),
                // A malformed empty game still gets a well-defined board.
                None => {
                    let start = Chess::default();
                    (
                        Fen::from_position(&start, EnPassantMode::Legal).to_string(),
                        board::board_svg(&start),
                    )
                }
            };
            Diagram {
                node,
                fen,
                caption: diagram_caption(game, node, final_node),
                svg,
            }
        })
        .collect();

    let diagram_at: BTreeMap<usize, usize> = diagrams
        .iter()
        .enumerate()
        .map(|(index, diagram)| (diagram.node, index))
        .collect();

    let mut items = Vec::new();
    if let Some(root) = game.nodes.first() {
        if !root.comment.is_empty() {
            items.push(PrintItem::Comment(root.comment.clone()));
        }
        if let Some(annotation) = annotation_text(root) {
            items.push(PrintItem::Annotation(annotation));
        }
        // A start-position diagram is only placed when there is a move list
        // for it to introduce. An empty game still carries the diagram in
        // `diagrams`, and the renderer can print it after the heading.
        if !root.children.is_empty()
            && let Some(&index) = diagram_at.get(&0)
        {
            items.push(PrintItem::Diagram(index));
        }
    }

    let ctx = PrintContext {
        game,
        diagram_at: &diagram_at,
        max_variation_depth,
        final_node,
    };

    emit_sequence(&ctx, 0, 0, true, &mut items);

    PrintDocument {
        meta,
        game: PrintGame {
            headers: game.headers.clone(),
            start_fen: start_fen(game),
            variant: game.header("Variant").map(str::to_string),
            items,
            result: game.result().to_string(),
        },
        diagrams,
    }
}

struct PrintContext<'a> {
    game: &'a Game,
    diagram_at: &'a BTreeMap<usize, usize>,
    max_variation_depth: usize,
    final_node: usize,
}

/// Emit the children of `parent` as one printed line.
///
/// `children[0]` is the continuation; every later child is an alternative to
/// it and becomes an indented variation after the continuation's move.
fn emit_sequence(
    ctx: &PrintContext<'_>,
    parent: usize,
    depth: usize,
    mut line_start: bool,
    items: &mut Vec<PrintItem>,
) {
    let Some(parent_node) = ctx.game.nodes.get(parent) else {
        return;
    };
    let Some(&main) = parent_node.children.first() else {
        return;
    };

    emit_move(ctx.game, main, depth, &mut line_start, items);
    emit_extras(ctx, main, items);

    if depth < ctx.max_variation_depth {
        for &alternative in &parent_node.children[1..] {
            let mut variation = Vec::new();
            emit_variation(ctx, alternative, depth + 1, &mut variation);
            items.push(PrintItem::Variation(variation));
            // A black continuation after a variation needs its move number again.
            line_start = true;
        }
    }

    emit_sequence(ctx, main, depth, line_start, items);
}

/// Emit a variation whose first move is `first`.
fn emit_variation(ctx: &PrintContext<'_>, first: usize, depth: usize, items: &mut Vec<PrintItem>) {
    let mut line_start = true;
    emit_move(ctx.game, first, depth, &mut line_start, items);
    emit_extras(ctx, first, items);
    emit_sequence(ctx, first, depth, line_start, items);
}

fn emit_move(
    game: &Game,
    node: usize,
    depth: usize,
    line_start: &mut bool,
    items: &mut Vec<PrintItem>,
) {
    let Some(node) = game.nodes.get(node) else {
        return;
    };
    let Some(ply) = node.mv.as_ref() else {
        return;
    };

    let mut text = String::new();
    if ply.color == Color::White {
        text.push_str(&ply.number.to_string());
        text.push('.');
    } else if *line_start {
        text.push_str(&ply.number.to_string());
        text.push_str("...");
    }
    text.push_str(&ply.san);
    append_nags(&mut text, &node.nags);

    items.push(PrintItem::Move(PrintMove {
        text,
        bold: depth == 0,
    }));
    *line_start = false;
}

fn emit_extras(ctx: &PrintContext<'_>, node: usize, items: &mut Vec<PrintItem>) {
    let Some(node_ref) = ctx.game.nodes.get(node) else {
        return;
    };
    if node != ctx.final_node && !node_ref.comment.is_empty() {
        items.push(PrintItem::Comment(node_ref.comment.clone()));
    }
    if let Some(annotation) = annotation_text(node_ref) {
        items.push(PrintItem::Annotation(annotation));
    }
    if node != ctx.final_node
        && let Some(&index) = ctx.diagram_at.get(&node)
    {
        items.push(PrintItem::Diagram(index));
    }
}

fn append_nags(text: &mut String, nags: &[u8]) {
    for &nag in nags {
        if let Some(symbol) = domain::nag_symbol(nag) {
            text.push_str(symbol);
        }
    }
}

fn annotation_text(node: &Node) -> Option<String> {
    match (node.clock, node.eval) {
        (None, None) => None,
        (Some(clock), None) => Some(format!("[clk {}]", clock.display())),
        (None, Some(eval)) => Some(format!("[eval {}]", eval_text(eval))),
        (Some(clock), Some(eval)) => Some(format!(
            "[clk {}; eval {}]",
            clock.display(),
            eval_text(eval)
        )),
    }
}

fn eval_text(eval: PgnEval) -> String {
    if let Some(mate) = eval.mate {
        return format!("#{mate}");
    }
    match eval.cp {
        Some(cp) if cp > 0 => format!("+{:.2}", cp as f64 / 100.0),
        Some(cp) => format!("{:.2}", cp as f64 / 100.0),
        None => "?".to_string(),
    }
}

fn start_fen(game: &Game) -> Option<String> {
    let root = game.nodes.first()?;
    let fen = Fen::from_position(&root.pos, EnPassantMode::Legal).to_string();
    (fen != STANDARD_START_FEN).then_some(fen)
}

fn diagram_caption(game: &Game, node: usize, final_node: usize) -> String {
    if node == 0 {
        return "start position".to_string();
    }
    if node == final_node {
        return "final position".to_string();
    }
    match full_move_text(game, node) {
        Some(text) => format!("after {text}"),
        None => format!("after node {node}"),
    }
}

fn full_move_text(game: &Game, node: usize) -> Option<String> {
    let node = game.nodes.get(node)?;
    let ply = node.mv.as_ref()?;
    let mut text = format!(
        "{}{}",
        ply.number,
        if ply.color == Color::White {
            "."
        } else {
            "..."
        }
    );
    text.push_str(&ply.san);
    append_nags(&mut text, &node.nags);
    Some(text)
}

/// One critical moment highlighted in a printed Game Review report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewPrintMoment {
    pub move_label: String,
    pub symbol: String,
    pub quality_label: String,
    pub eval_text: String,
    pub cp_loss: Option<i32>,
    pub explanation: String,
    pub best_line: String,
}

/// Complete printable Game Review report containing summary metrics, an SVG
/// evaluation chart, key moments, and the annotated game score with diagrams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewPrintReport {
    pub meta: PrintMeta,
    pub game_doc: PrintDocument,
    pub white_name: String,
    pub black_name: String,
    pub white_elo: Option<String>,
    pub black_elo: Option<String>,
    pub event_line: String,
    pub date: String,
    pub result: String,
    pub eco: String,
    pub book_plies: usize,
    pub white_accuracy: Option<String>,
    pub black_accuracy: Option<String>,
    pub white_acpl: Option<String>,
    pub black_acpl: Option<String>,
    pub phase_lines: Vec<(String, String, String)>,
    pub quality_rows: Vec<(String, String, usize, usize)>,
    pub takeaways: Vec<(String, String)>,
    pub eval_svg: String,
    pub key_moments: Vec<ReviewPrintMoment>,
}

fn review_quality_nag(quality: Quality) -> Option<u8> {
    match quality {
        Quality::Best => Some(1),
        Quality::Inaccuracy => Some(6),
        Quality::Mistake => Some(2),
        Quality::Blunder => Some(4),
        Quality::Excellent | Quality::Good | Quality::Forced | Quality::Unknown => None,
    }
}

fn format_review_eval(score: Option<Score>, turn: Color) -> String {
    let Some(score) = score else {
        return "—".to_string();
    };
    let white_score = crate::eval::WhiteScore::from_side_to_move(score, turn);
    match white_score {
        crate::eval::WhiteScore::Cp(_)
        | crate::eval::WhiteScore::Mate(_)
        | crate::eval::WhiteScore::Checkmate { .. } => white_score.label(),
    }
}

fn pv_san_line(game: &Game, move_node: usize, best: Option<&str>, best_pv: &[String]) -> String {
    let Some(mut pos) = game
        .nodes
        .get(move_node)
        .and_then(|n| n.parent)
        .and_then(|p| game.nodes.get(p))
        .map(|n| n.pos.clone())
    else {
        return String::new();
    };
    let line_source: Vec<&str> = if best_pv.is_empty() {
        best.into_iter().collect()
    } else {
        best_pv.iter().take(4).map(String::as_str).collect()
    };
    let mut sans = Vec::new();
    for uci_str in line_source {
        let Some(san) = crate::cloud::uci_san(&pos, uci_str) else {
            break;
        };
        sans.push(san);
        let Ok(uci) = uci_str.parse::<UciMove>() else {
            break;
        };
        let Ok(mv) = uci.to_move(&pos) else {
            break;
        };
        pos = pos.play_unchecked(mv);
    }
    sans.join(" ")
}

/// Build a printable Game Review report from `game` and `review` without
/// mutating `game`.
pub fn build_review_report(
    game: &Game,
    review: &ReviewState,
    meta: PrintMeta,
) -> ReviewPrintReport {
    let moves = review.moves(game);
    let summary = accuracy_summary(&moves);
    let counts = review.quality_counts_by_color(&moves);
    let tk = compute_takeaways(&moves, &summary);
    let eval_svg = board::eval_graph_svg(&review.eval_points(), review.total());

    // Clone the game and annotate it for print (NAGs + refutation variations)
    // without touching the user's open PGN.
    let mut annotated = game.clone();
    for mov in &moves {
        if let Some(nag) = review_quality_nag(mov.quality)
            && let Some(node) = annotated.nodes.get_mut(mov.node)
            && !node.nags.contains(&nag)
        {
            node.nags.push(nag);
        }
        if matches!(mov.quality, Quality::Mistake | Quality::Blunder)
            && mov.best.as_deref().is_some_and(|b| b != mov.played)
            && !mov.best_pv.is_empty()
            && let Some(parent) = annotated.nodes.get(mov.node).and_then(|n| n.parent)
        {
            let mut cur = parent;
            for uci_str in mov.best_pv.iter().take(6) {
                let pos = annotated.nodes[cur].pos.clone();
                let Ok(uci) = uci_str.parse::<UciMove>() else {
                    break;
                };
                let Ok(mv) = uci.to_move(&pos) else {
                    break;
                };
                cur = annotated.add_move(cur, mv);
            }
        }
    }

    // Automatically choose up to 6 key positions for inline board diagrams.
    let mut diagram_candidates: Vec<(usize, i32)> = Vec::new();
    if let Some(tp) = &tk.turning_point {
        diagram_candidates.push((tp.node, 10_000));
    }
    if let Some(mg) = &tk.missed_or_great {
        diagram_candidates.push((mg.node, 9_000));
    }
    for mov in &moves {
        if matches!(mov.quality, Quality::Blunder | Quality::Mistake) || mov.is_only_move_great {
            let weight = mov.cp_loss.unwrap_or(150) + if mov.is_only_move_great { 300 } else { 0 };
            diagram_candidates.push((mov.node, weight));
        }
    }
    diagram_candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut selected_diagrams = BTreeSet::new();
    for (node, _) in diagram_candidates {
        if selected_diagrams.len() >= 6 {
            break;
        }
        selected_diagrams.insert(node);
    }

    let game_doc = build_document_with_depth(&annotated, meta.clone(), &selected_diagrams, true, 1);

    let mut phase_lines = Vec::new();
    let fmt_pct = |v: Option<f64>| {
        v.map(|p| format!("{p:.0}%"))
            .unwrap_or_else(|| "—".to_string())
    };
    if summary.white_opening.is_some() || summary.black_opening.is_some() {
        phase_lines.push((
            "Opening".to_string(),
            fmt_pct(summary.white_opening),
            fmt_pct(summary.black_opening),
        ));
    }
    if summary.white_middlegame.is_some() || summary.black_middlegame.is_some() {
        phase_lines.push((
            "Middlegame".to_string(),
            fmt_pct(summary.white_middlegame),
            fmt_pct(summary.black_middlegame),
        ));
    }
    if summary.white_endgame.is_some() || summary.black_endgame.is_some() {
        phase_lines.push((
            "Endgame".to_string(),
            fmt_pct(summary.white_endgame),
            fmt_pct(summary.black_endgame),
        ));
    }
    if summary.white_time_discipline.is_some() || summary.black_time_discipline.is_some() {
        phase_lines.push((
            "Time discipline".to_string(),
            fmt_pct(summary.white_time_discipline),
            fmt_pct(summary.black_time_discipline),
        ));
    }

    let mut quality_rows = Vec::new();
    if counts.white_great > 0 || counts.black_great > 0 {
        quality_rows.push((
            "!".to_string(),
            "Great / Only move".to_string(),
            counts.white_great,
            counts.black_great,
        ));
    }
    for q in [
        Quality::Best,
        Quality::Excellent,
        Quality::Good,
        Quality::Inaccuracy,
        Quality::Mistake,
        Quality::Blunder,
        Quality::Forced,
    ] {
        let wc = counts.white[q.index()];
        let bc = counts.black[q.index()];
        if wc > 0 || bc > 0 {
            quality_rows.push((q.symbol().to_string(), q.label().to_string(), wc, bc));
        }
    }

    let mut takeaways = Vec::new();
    if let Some(tp) = tk.turning_point {
        takeaways.push((
            "Turning point".to_string(),
            format!("{} — {}", tp.move_label, tp.reason),
        ));
    }
    if let Some(mg) = tk.missed_or_great {
        takeaways.push((
            "Highlight".to_string(),
            format!("{} — {}", mg.move_label, mg.reason),
        ));
    }
    if let Some(pnote) = tk.phase_note {
        takeaways.push(("Phases".to_string(), pnote));
    }
    if let Some(cnote) = tk.clock_note {
        takeaways.push(("Clock".to_string(), cnote));
    }

    let mut key_moments = Vec::new();
    for mov in moves.iter().filter(|m| m.is_key_moment()) {
        let move_label = if mov.color == Color::White {
            format!("{}. {}", mov.number, mov.san)
        } else {
            format!("{}... {}", mov.number, mov.san)
        };
        let symbol = if mov.is_only_move_great {
            "!".to_string()
        } else {
            mov.quality.symbol().to_string()
        };
        let quality_label = if mov.is_only_move_great {
            "Great".to_string()
        } else {
            mov.quality.label().to_string()
        };
        let eval_text = format_review_eval(mov.eval_after, mov.color.other());
        let explanation = explain_move(mov).unwrap_or_else(|| quality_label.clone());
        let best_line = if mov.best.as_deref().is_some_and(|b| b != mov.played)
            && matches!(
                mov.quality,
                Quality::Inaccuracy | Quality::Mistake | Quality::Blunder
            ) {
            pv_san_line(game, mov.node, mov.best.as_deref(), &mov.best_pv)
        } else {
            String::new()
        };
        key_moments.push(ReviewPrintMoment {
            move_label,
            symbol,
            quality_label,
            eval_text,
            cp_loss: mov.cp_loss.filter(|&l| l > 0),
            explanation,
            best_line,
        });
    }

    let event_line = ["Event", "Site", "Round"]
        .iter()
        .filter_map(|k| game.header(k))
        .filter(|v| !v.trim().is_empty() && *v != "?")
        .collect::<Vec<_>>()
        .join(" · ");

    ReviewPrintReport {
        meta,
        game_doc,
        white_name: game.white().to_string(),
        black_name: game.black().to_string(),
        white_elo: game
            .header("WhiteElo")
            .filter(|s| !s.trim().is_empty() && *s != "?")
            .map(str::to_string),
        black_elo: game
            .header("BlackElo")
            .filter(|s| !s.trim().is_empty() && *s != "?")
            .map(str::to_string),
        event_line,
        date: game
            .header("Date")
            .filter(|s| !s.trim().is_empty() && *s != "????.??.??")
            .unwrap_or("")
            .to_string(),
        result: game.result().to_string(),
        eco: game
            .header("ECO")
            .filter(|s| !s.trim().is_empty() && *s != "?")
            .unwrap_or("")
            .to_string(),
        book_plies: review.book_plies,
        white_accuracy: summary.white.map(|w| format!("{w:.1}%")),
        black_accuracy: summary.black.map(|b| format!("{b:.1}%")),
        white_acpl: summary.white_acpl.map(|a| format!("{a:.0}")),
        black_acpl: summary.black_acpl.map(|a| format!("{a:.0}")),
        phase_lines,
        quality_rows,
        takeaways,
        eval_svg,
        key_moments,
    }
}
