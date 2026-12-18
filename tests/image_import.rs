//! Recognizes boards rendered at test time from Brett's own piece set, so no
//! image fixture is committed.
#![cfg(feature = "image-import")]

use brett::image_import::recognize;
use image::{DynamicImage, Rgb, RgbImage, imageops};

const CELL: u32 = 80;

fn piece_png(piece: char) -> &'static [u8] {
    macro_rules! png {
        ($name:literal) => {
            include_bytes!(concat!("../assets/pieces/", $name, ".png"))
        };
    }
    match piece {
        'K' => png!("wK"),
        'Q' => png!("wQ"),
        'R' => png!("wR"),
        'B' => png!("wB"),
        'N' => png!("wN"),
        'P' => png!("wP"),
        'k' => png!("bK"),
        'q' => png!("bQ"),
        'r' => png!("bR"),
        'b' => png!("bB"),
        'n' => png!("bN"),
        'p' => png!("bP"),
        other => panic!("unknown piece {other}"),
    }
}

/// Draws a FEN piece-placement field as an 8x8 board filling the whole image.
fn render(placement: &str) -> DynamicImage {
    let mut board = RgbImage::from_fn(8 * CELL, 8 * CELL, |x, y| {
        if (x / CELL + y / CELL).is_multiple_of(2) {
            Rgb([240, 217, 181])
        } else {
            Rgb([181, 136, 99])
        }
    });
    for (row, rank) in placement.split('/').enumerate() {
        let mut col = 0;
        for c in rank.chars() {
            if let Some(skip) = c.to_digit(10) {
                col += skip;
                continue;
            }
            let piece = image::load_from_memory(piece_png(c))
                .unwrap()
                .resize_exact(CELL, CELL, imageops::FilterType::Triangle)
                .to_rgba8();
            for (x, y, pixel) in piece.enumerate_pixels() {
                let alpha = u32::from(pixel[3]);
                let target = board.get_pixel_mut(col * CELL + x, row as u32 * CELL + y);
                for i in 0..3 {
                    let mixed = u32::from(pixel[i]) * alpha + u32::from(target[i]) * (255 - alpha);
                    target[i] = (mixed / 255) as u8;
                }
            }
            col += 1;
        }
    }
    board.into()
}

#[test]
fn reads_rendered_positions() {
    for placement in [
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR",
        "r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2N2N2/PP2BPPP/R1BQ1RK1",
        "8/5pk1/6p1/3R4/1r5P/6P1/5PK1/8",
    ] {
        let position = recognize(&render(placement)).unwrap();
        assert_eq!(position.placement, placement);
        assert!(position.confident);
    }
}

#[test]
fn an_image_without_a_board_is_not_confident() {
    let blank = RgbImage::from_pixel(400, 400, Rgb([128, 128, 128]));
    assert!(!recognize(&blank.into()).unwrap().confident);
}
