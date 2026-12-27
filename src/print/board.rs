//! Self-contained SVG chess-board diagrams.
//!
//! Each diagram is a single SVG document with an explicit 420 × 420 viewBox so
//! Typst and LaTeX can embed the same asset without depending on fonts for the
//! board itself. The twelve cburnett piece files are compiled into the binary
//! and their inner artwork is copied into the diagram.

use crate::chess::{Chess, Color, File, Piece, Position, Rank, Role, Square};

const MARGIN: i32 = 24;
const CELL: i32 = 45;
const LIGHT: &str = "#EBECD0";
const DARK: &str = "#779656";
const TEXT: &str = "#333333";

const ATTRIBUTION: &str = "<!-- Pieces: cburnett by Colin M. L. Burnett, CC BY-SA 3.0, https://creativecommons.org/licenses/by-sa/3.0/ -->";

/// Render one position as a standalone SVG diagram (White at bottom, no arrow).
pub(super) fn board_svg(pos: &Chess) -> String {
    board_svg_oriented_with_arrow(pos, Color::White, None)
}

/// Render one position as a standalone SVG diagram with optional Black orientation
/// and an explicit vector move arrow (`from` → `to`) showing where the piece stood before.
pub(super) fn board_svg_oriented_with_arrow(
    pos: &Chess,
    orientation: Color,
    arrow: Option<(Square, Square)>,
) -> String {
    let mut svg = String::with_capacity(8 * 1024);
    svg.push_str(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 420 420\" width=\"420\" height=\"420\" role=\"img\" aria-label=\"Chess diagram\">\n",
    );
    svg.push_str(ATTRIBUTION);
    svg.push('\n');

    let sq_to_xy = |sq: Square| -> (i32, i32) {
        let f = sq.file().to_u32() as i32;
        let r = sq.rank().to_u32() as i32;
        let (col, row) = match orientation {
            Color::White => (f, 7 - r),
            Color::Black => (7 - f, r),
        };
        (MARGIN + col * CELL, MARGIN + row * CELL)
    };

    for row in 0..8i32 {
        for col in 0..8i32 {
            let (file, rank) = match orientation {
                Color::White => (col, 7 - row),
                Color::Black => (7 - col, row),
            };
            let dark = (file + rank) % 2 == 0;
            let x = MARGIN + col * CELL;
            let y = MARGIN + row * CELL;
            svg.push_str(&format!(
                "<rect class=\"square\" x=\"{x}\" y=\"{y}\" width=\"{CELL}\" height=\"{CELL}\" fill=\"{}\"/>\n",
                if dark { DARK } else { LIGHT }
            ));
        }
    }

    if let Some((from, to)) = arrow {
        for sq in [from, to] {
            let (x, y) = sq_to_xy(sq);
            svg.push_str(&format!(
                "<rect class=\"highlight\" x=\"{x}\" y=\"{y}\" width=\"{CELL}\" height=\"{CELL}\" fill=\"#F6D860\" fill-opacity=\"0.42\"/>\n"
            ));
        }
    }

    for col in 0..8i32 {
        let x = MARGIN + col * CELL + CELL / 2;
        let file = match orientation {
            Color::White => col,
            Color::Black => 7 - col,
        };
        let letter = (b'a' + file as u8) as char;
        for y in [16, 410] {
            svg.push_str(&format!(
                "<text class=\"coordinate\" x=\"{x}\" y=\"{y}\" dy=\".35em\" text-anchor=\"middle\" font-family=\"DejaVu Sans, Liberation Sans, sans-serif\" font-size=\"12\" fill=\"{TEXT}\">{letter}</text>\n"
            ));
        }
    }

    for row in 0..8i32 {
        let y = MARGIN + row * CELL + CELL / 2;
        let rank = match orientation {
            Color::White => 7 - row,
            Color::Black => row,
        };
        let number = rank + 1;
        for x in [12, 402] {
            svg.push_str(&format!(
                "<text class=\"coordinate\" x=\"{x}\" y=\"{y}\" dy=\".35em\" text-anchor=\"middle\" font-family=\"DejaVu Sans, Liberation Sans, sans-serif\" font-size=\"12\" fill=\"{TEXT}\">{number}</text>\n"
            ));
        }
    }

    for rank in 0..8u32 {
        for file in 0..8u32 {
            let square = Square::from_coords(File::new(file), Rank::new(rank));
            let Some(piece) = pos.board().piece_at(square) else {
                continue;
            };
            let (x, y) = sq_to_xy(square);
            let (name, markup) = piece_assets(piece);
            svg.push_str(&format!(
                "<g class=\"piece\" data-piece=\"{name}\" transform=\"translate({x} {y})\">"
            ));
            svg.push_str(piece_inner(markup));
            svg.push_str("</g>\n");
        }
    }

    // Explicit vector move arrow (no <marker> tags so Typst/resvg render it identically).
    if let Some((from, to)) = arrow
        && from != to
    {
        let (fx, fy) = sq_to_xy(from);
        let (tx, ty) = sq_to_xy(to);
        let x1 = fx as f32 + CELL as f32 * 0.5;
        let y1 = fy as f32 + CELL as f32 * 0.5;
        let x2 = tx as f32 + CELL as f32 * 0.5;
        let y2 = ty as f32 + CELL as f32 * 0.5;
        let dx = x2 - x1;
        let dy = y2 - y1;
        let len = (dx * dx + dy * dy).sqrt();
        if len > 1.0 {
            let ux = dx / len;
            let uy = dy / len;
            let px = -uy;
            let py = ux;
            let shorten = CELL as f32 * 0.24;
            let tip_x = x2 - ux * shorten;
            let tip_y = y2 - uy * shorten;
            let head_len = CELL as f32 * 0.42;
            let head_half_w = CELL as f32 * 0.23;
            let base_x = tip_x - ux * head_len;
            let base_y = tip_y - uy * head_len;
            let lx = base_x + px * head_half_w;
            let ly = base_y + py * head_half_w;
            let rx = base_x - px * head_half_w;
            let ry = base_y - py * head_half_w;
            svg.push_str(&format!(
                "<line class=\"move-arrow-shaft\" x1=\"{x1:.1}\" y1=\"{y1:.1}\" x2=\"{base_x:.1}\" y2=\"{base_y:.1}\" stroke=\"#D98A1A\" stroke-width=\"8\" stroke-linecap=\"round\" stroke-opacity=\"0.84\"/>\n\
                 <polygon class=\"move-arrow-head\" points=\"{tip_x:.1},{tip_y:.1} {lx:.1},{ly:.1} {rx:.1},{ry:.1}\" fill=\"#D98A1A\" fill-opacity=\"0.84\"/>\n"
            ));
        }
    }

    let side = match pos.turn() {
        Color::White => "white",
        Color::Black => "black",
    };
    let cy = match (orientation, pos.turn()) {
        (Color::White, Color::White) | (Color::Black, Color::Black) => {
            MARGIN + 7 * CELL + CELL / 2
        }
        (Color::White, Color::Black) | (Color::Black, Color::White) => MARGIN + CELL / 2,
    };
    svg.push_str(&format!(
        "<circle class=\"side-to-move\" data-side-to-move=\"{side}\" cx=\"414\" cy=\"{cy}\" r=\"5\" fill=\"{TEXT}\"/>\n"
    ));
    svg.push_str("</svg>\n");
    svg
}

fn piece_assets(piece: Piece) -> (&'static str, &'static str) {
    match (piece.color, piece.role) {
        (Color::White, Role::King) => ("wK", include_str!("../../assets/pieces/wK.svg")),
        (Color::White, Role::Queen) => ("wQ", include_str!("../../assets/pieces/wQ.svg")),
        (Color::White, Role::Rook) => ("wR", include_str!("../../assets/pieces/wR.svg")),
        (Color::White, Role::Bishop) => ("wB", include_str!("../../assets/pieces/wB.svg")),
        (Color::White, Role::Knight) => ("wN", include_str!("../../assets/pieces/wN.svg")),
        (Color::White, Role::Pawn) => ("wP", include_str!("../../assets/pieces/wP.svg")),
        (Color::Black, Role::King) => ("bK", include_str!("../../assets/pieces/bK.svg")),
        (Color::Black, Role::Queen) => ("bQ", include_str!("../../assets/pieces/bQ.svg")),
        (Color::Black, Role::Rook) => ("bR", include_str!("../../assets/pieces/bR.svg")),
        (Color::Black, Role::Bishop) => ("bB", include_str!("../../assets/pieces/bB.svg")),
        (Color::Black, Role::Knight) => ("bN", include_str!("../../assets/pieces/bN.svg")),
        (Color::Black, Role::Pawn) => ("bP", include_str!("../../assets/pieces/bP.svg")),
    }
}

/// Strip the outer `<svg>` element from a cburnett file, keeping its artwork.
fn piece_inner(markup: &str) -> &str {
    let start = markup.find('>').map_or(0, |index| index + 1);
    let end = markup.rfind("</svg>").unwrap_or(markup.len());
    markup[start..end].trim()
}

/// Render a clean print-friendly SVG evaluation graph (`±8` pawns).
pub(super) fn eval_graph_svg(points: &[(usize, f64)], total_positions: usize) -> String {
    let w = 560.0_f64;
    let h = 136.0_f64;
    let pad_l = 30.0_f64;
    let pad_r = 10.0_f64;
    let pad_y = 10.0_f64;
    let mid_y = h * 0.5;
    let plot_w = w - pad_l - pad_r;
    let half_h = mid_y - pad_y;
    let denom = total_positions.max(2).saturating_sub(1) as f64;

    let mut svg = String::with_capacity(4096);
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\" role=\"img\" aria-label=\"Evaluation graph\">\n"
    ));
    svg.push_str(&format!(
        "<rect x=\"0.5\" y=\"0.5\" width=\"{}\" height=\"{}\" rx=\"4\" fill=\"#FFFFFF\" stroke=\"#CBD2DC\"/>\n",
        w - 1.0,
        h - 1.0
    ));
    // Subtle +/- 4 pawn guide lines
    for cp in [-400.0_f64, 400.0_f64] {
        let gy = mid_y - (cp / 800.0) * half_h;
        svg.push_str(&format!(
            "<line x1=\"{pad_l:.1}\" y1=\"{gy:.1}\" x2=\"{:.1}\" y2=\"{gy:.1}\" stroke=\"#EEF1F5\" stroke-width=\"1\"/>\n",
            w - pad_r
        ));
    }
    // Zero equality line
    svg.push_str(&format!(
        "<line x1=\"{pad_l:.1}\" y1=\"{mid_y:.1}\" x2=\"{:.1}\" y2=\"{mid_y:.1}\" stroke=\"#9AA3B2\" stroke-width=\"1\" stroke-dasharray=\"3 3\"/>\n",
        w - pad_r
    ));

    for (label, y) in [("+8", pad_y + 4.0), ("0", mid_y + 3.0), ("-8", h - pad_y)] {
        svg.push_str(&format!(
            "<text x=\"6\" y=\"{y:.1}\" font-family=\"DejaVu Sans Mono, monospace\" font-size=\"8.5\" fill=\"#6B7280\">{label}</text>\n"
        ));
    }

    if !points.is_empty() {
        let coords: Vec<(f64, f64)> = points
            .iter()
            .map(|&(idx, cp)| {
                let x = pad_l + (idx as f64 / denom).clamp(0.0, 1.0) * plot_w;
                let y = mid_y - (cp.clamp(-800.0, 800.0) / 800.0) * half_h;
                (x, y)
            })
            .collect();

        // White advantage area (above mid_y) and Black advantage area (below mid_y)
        let first_x = coords[0].0;
        let last_x = coords[coords.len() - 1].0;
        let mut white_poly = format!("{first_x:.1},{mid_y:.1}");
        let mut black_poly = format!("{first_x:.1},{mid_y:.1}");
        let mut line_pts = String::new();
        for (i, &(x, y)) in coords.iter().enumerate() {
            let wy = y.min(mid_y);
            let by = y.max(mid_y);
            white_poly.push_str(&format!(" {x:.1},{wy:.1}"));
            black_poly.push_str(&format!(" {x:.1},{by:.1}"));
            if i > 0 {
                line_pts.push(' ');
            }
            line_pts.push_str(&format!("{x:.1},{y:.1}"));
        }
        white_poly.push_str(&format!(" {last_x:.1},{mid_y:.1}"));
        black_poly.push_str(&format!(" {last_x:.1},{mid_y:.1}"));

        svg.push_str(&format!(
            "<polygon points=\"{white_poly}\" fill=\"#F5EDE0\" opacity=\"0.85\"/>\n"
        ));
        svg.push_str(&format!(
            "<polygon points=\"{black_poly}\" fill=\"#D8DEE8\" opacity=\"0.85\"/>\n"
        ));
        svg.push_str(&format!(
            "<polyline fill=\"none\" stroke=\"#222730\" stroke-width=\"1.6\" stroke-linejoin=\"round\" stroke-linecap=\"round\" points=\"{line_pts}\"/>\n"
        ));
    }

    svg.push_str("</svg>\n");
    svg
}
