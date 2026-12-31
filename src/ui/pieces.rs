use std::collections::HashMap;
use std::path::Path;

use crate::chess::{Color, Piece, Role};
use crate::settings::PieceSetChoice;
use egui::{ColorImage, Context, TextureHandle, TextureOptions};

/// Textures for the twelve pieces, loaded once per `egui::Context`.
pub struct PieceTextures {
    map: HashMap<(Color, Role), TextureHandle>,
    material_map: HashMap<(Color, Role), TextureHandle>,
}

const PIECE_KEYS: [(Color, Role, &str); 12] = [
    (Color::White, Role::King, "wK"),
    (Color::White, Role::Queen, "wQ"),
    (Color::White, Role::Rook, "wR"),
    (Color::White, Role::Bishop, "wB"),
    (Color::White, Role::Knight, "wN"),
    (Color::White, Role::Pawn, "wP"),
    (Color::Black, Role::King, "bK"),
    (Color::Black, Role::Queen, "bQ"),
    (Color::Black, Role::Rook, "bR"),
    (Color::Black, Role::Bishop, "bB"),
    (Color::Black, Role::Knight, "bN"),
    (Color::Black, Role::Pawn, "bP"),
];

impl PieceTextures {
    pub fn load(ctx: &Context) -> Self {
        Self::load_with_choice(ctx, PieceSetChoice::Cburnett, None).0
    }

    pub fn load_with_choice(
        ctx: &Context,
        choice: PieceSetChoice,
        custom_dir: Option<&Path>,
    ) -> (Self, Option<String>) {
        let mut map = HashMap::with_capacity(12);
        let mut material_map = HashMap::with_capacity(10);
        for &(color, role, key) in &PIECE_KEYS {
            if role == Role::King {
                continue;
            }
            let (size, pixels) = build_material_icon_rgba(color, role, key);
            let color_image = ColorImage::from_rgba_unmultiplied(size, &pixels);
            material_map.insert(
                (color, role),
                ctx.load_texture(
                    format!("piece-material-{key}"),
                    color_image,
                    TextureOptions::LINEAR,
                ),
            );
        }
        let mut missing = Vec::new();
        let dir_ok =
            matches!(choice, PieceSetChoice::CustomFolder) && custom_dir.is_some_and(Path::is_dir);
        if matches!(choice, PieceSetChoice::CustomFolder) && !dir_ok {
            let msg = match custom_dir {
                Some(d) => format!("Custom piece folder does not exist: {}", d.display()),
                None => "Choose a folder containing wK.png .. bP.png.".to_string(),
            };
            for &(color, role, key) in &PIECE_KEYS {
                map.insert(
                    (color, role),
                    load_builtin_texture(ctx, PieceSetChoice::Cburnett, color, key),
                );
            }
            return (Self { map, material_map }, Some(msg));
        }

        for &(color, role, key) in &PIECE_KEYS {
            if choice == PieceSetChoice::CustomFolder
                && let Some(dir) = custom_dir
            {
                if let Some(tex) = load_custom_folder_piece(ctx, dir, key) {
                    map.insert((color, role), tex);
                    continue;
                }
                missing.push(format!("{key}.png"));
            }
            let effective = if choice == PieceSetChoice::CustomFolder {
                PieceSetChoice::Cburnett
            } else {
                choice
            };
            map.insert(
                (color, role),
                load_builtin_texture(ctx, effective, color, key),
            );
        }

        let notice = if !missing.is_empty() {
            Some(format!(
                "Missing custom pieces (using Classic fallback): {}",
                missing.join(", ")
            ))
        } else {
            None
        };
        (Self { map, material_map }, notice)
    }

    pub fn get(&self, piece: Piece) -> Option<&TextureHandle> {
        self.map.get(&(piece.color, piece.role))
    }

    pub fn get_material_icon(&self, piece: Piece) -> Option<&TextureHandle> {
        self.material_map
            .get(&(piece.color, piece.role))
            .or_else(|| self.get(piece))
    }
}

fn embedded_bytes(key: &str) -> &'static [u8] {
    match key {
        "wK" => include_bytes!("../../assets/pieces/wK.png"),
        "wQ" => include_bytes!("../../assets/pieces/wQ.png"),
        "wR" => include_bytes!("../../assets/pieces/wR.png"),
        "wB" => include_bytes!("../../assets/pieces/wB.png"),
        "wN" => include_bytes!("../../assets/pieces/wN.png"),
        "wP" => include_bytes!("../../assets/pieces/wP.png"),
        "bK" => include_bytes!("../../assets/pieces/bK.png"),
        "bQ" => include_bytes!("../../assets/pieces/bQ.png"),
        "bR" => include_bytes!("../../assets/pieces/bR.png"),
        "bB" => include_bytes!("../../assets/pieces/bB.png"),
        "bN" => include_bytes!("../../assets/pieces/bN.png"),
        "bP" => include_bytes!("../../assets/pieces/bP.png"),
        _ => unreachable!("unknown piece key"),
    }
}

fn tint_rgba(choice: PieceSetChoice, color: Color, rgba: &mut [u8]) {
    let (dark, light): ([u8; 3], [u8; 3]) = match (choice, color) {
        (PieceSetChoice::CburnettWarm, Color::White) => ([74, 48, 28], [252, 241, 214]),
        (PieceSetChoice::CburnettWarm, Color::Black) => ([62, 34, 18], [235, 210, 172]),
        (PieceSetChoice::CburnettHighContrast, Color::White) => ([14, 16, 20], [255, 255, 255]),
        (PieceSetChoice::CburnettHighContrast, Color::Black) => ([20, 24, 30], [242, 245, 250]),
        (PieceSetChoice::CburnettBlueSteel, Color::White) => ([28, 48, 76], [236, 243, 252]),
        (PieceSetChoice::CburnettBlueSteel, Color::Black) => ([32, 52, 82], [212, 226, 245]),
        (PieceSetChoice::Cburnett | PieceSetChoice::CustomFolder, _) => return,
    };

    for px in rgba.as_chunks_mut::<4>().0 {
        if px[3] == 0 {
            continue;
        }
        let lum = (0.299 * f32::from(px[0]) + 0.587 * f32::from(px[1]) + 0.114 * f32::from(px[2]))
            / 255.0;
        let t = lum.clamp(0.0, 1.0);
        for c in 0..3 {
            let v = f32::from(dark[c]) * (1.0 - t) + f32::from(light[c]) * t;
            px[c] = v.round().clamp(0.0, 255.0) as u8;
        }
    }
}

fn build_material_icon_rgba(color: Color, role: Role, key: &str) -> ([usize; 2], Vec<u8>) {
    let image = image::load_from_memory(embedded_bytes(key))
        .expect("embedded piece PNG must decode")
        .to_rgba8();
    let (w, h) = image.dimensions();
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0u32, 0u32);
    for (x, y, px) in image.enumerate_pixels() {
        if px[3] >= 16 {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    let cropped = if min_x <= max_x && min_y <= max_y {
        image::imageops::crop_imm(&image, min_x, min_y, max_x - min_x + 1, max_y - min_y + 1)
            .to_image()
    } else {
        image
    };
    let cw = cropped.width().max(1) as f32;
    let ch = cropped.height().max(1) as f32;
    let max_h = if role == Role::Pawn { 48.0 } else { 56.0 };
    let max_w = 58.0;
    let scale = (max_w / cw).min(max_h / ch);
    let target_w = (cw * scale).round().clamp(1.0, max_w) as u32;
    let target_h = (ch * scale).round().clamp(1.0, max_h) as u32;
    let resized = image::imageops::resize(
        &cropped,
        target_w,
        target_h,
        image::imageops::FilterType::Lanczos3,
    );

    const CANVAS: u32 = 64;
    const BASELINE_Y: u32 = CANVAS - 4;
    let mut canvas = image::RgbaImage::new(CANVAS, CANVAS);
    let offset_x = (CANVAS - target_w) / 2;
    let offset_y = BASELINE_Y.saturating_sub(target_h);
    let (dark, light) = match color {
        // Keep dark strokes legible against #1E222A pill surface so fine details
        // (such as wQ crown tips and wB mitre edges) do not vanish in dark mode.
        Color::White => ([96.0f32, 106.0, 122.0], [248.0f32, 250.0, 253.0]), // #606A7A -> #F8FAFD
        Color::Black => ([22.0f32, 26.0, 34.0], [200.0f32, 211.0, 226.0]),   // #161A22 -> #C8D3E2
    };
    for (x, y, px) in resized.enumerate_pixels() {
        let mut out = *px;
        if out[3] > 0 {
            let lum =
                (0.299 * f32::from(out[0]) + 0.587 * f32::from(out[1]) + 0.114 * f32::from(out[2]))
                    / 255.0;
            let t = match color {
                Color::White => lum.clamp(0.0, 1.0),
                Color::Black => (1.0 - lum).clamp(0.0, 1.0),
            };
            for c in 0..3 {
                out[c] = (dark[c] * (1.0 - t) + light[c] * t)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
        canvas.put_pixel(offset_x + x, offset_y + y, out);
    }
    ([CANVAS as usize, CANVAS as usize], canvas.into_raw())
}

fn load_builtin_texture(
    ctx: &Context,
    choice: PieceSetChoice,
    color: Color,
    key: &str,
) -> TextureHandle {
    let bytes = embedded_bytes(key);
    let image = image::load_from_memory(bytes)
        .expect("embedded piece PNG must decode")
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let mut pixels = image.into_raw();
    tint_rgba(choice, color, &mut pixels);
    let color_image = ColorImage::from_rgba_unmultiplied(size, &pixels);
    ctx.load_texture(
        format!("piece-{}-{key}", choice.config_value()),
        color_image,
        TextureOptions::LINEAR,
    )
}

fn load_custom_folder_piece(ctx: &Context, dir: &Path, key: &str) -> Option<TextureHandle> {
    let exts = ["png", "webp", "jpg", "jpeg"];
    let mut found: Option<std::path::PathBuf> = None;
    for ext in exts {
        let candidate = dir.join(format!("{key}.{ext}"));
        if candidate.is_file() {
            found = Some(candidate);
            break;
        }
    }
    if found.is_none()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        let key_lc = key.to_ascii_lowercase();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let stem_match = path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(&key_lc));
            let ext_match = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| exts.iter().any(|allowed| e.eq_ignore_ascii_case(allowed)));
            if stem_match && ext_match {
                found = Some(path);
                break;
            }
        }
    }
    let file_path = found?;
    let bytes = std::fs::read(&file_path).ok()?;
    let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let pixels = image.into_raw();
    let color_image = ColorImage::from_rgba_unmultiplied(size, &pixels);
    Some(ctx.load_texture(
        format!("piece-custom-{}-{key}", dir.display()),
        color_image,
        TextureOptions::LINEAR,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_piece_variants_decode_and_tint_cleanly() {
        for choice in [
            PieceSetChoice::Cburnett,
            PieceSetChoice::CburnettWarm,
            PieceSetChoice::CburnettHighContrast,
            PieceSetChoice::CburnettBlueSteel,
        ] {
            for &(color, _role, key) in &PIECE_KEYS {
                let image = image::load_from_memory(embedded_bytes(key))
                    .unwrap()
                    .to_rgba8();
                assert!(image.width() > 0 && image.height() > 0);
                let mut pixels = image.into_raw();
                let before = pixels.clone();
                tint_rgba(choice, color, &mut pixels);
                if choice == PieceSetChoice::Cburnett {
                    assert_eq!(pixels, before);
                } else {
                    assert_ne!(pixels, before);
                }
            }
        }
    }

    #[test]
    fn material_icons_have_high_contrast_for_both_colors() {
        for &(color, role, key) in &PIECE_KEYS {
            if role == Role::King {
                continue;
            }
            let (size, pixels) = build_material_icon_rgba(color, role, key);
            assert_eq!(size, [64, 64], "{key} must render on a 64x64 canvas");
            let mut sum_lum = 0.0f64;
            let mut count = 0usize;
            for px in pixels.as_chunks::<4>().0 {
                if px[3] >= 128 {
                    let lum = 0.299 * f64::from(px[0])
                        + 0.587 * f64::from(px[1])
                        + 0.114 * f64::from(px[2]);
                    sum_lum += lum;
                    count += 1;
                }
            }
            assert!(count > 100, "{key} should have substantial opaque area");
            let mean_lum = sum_lum / count as f64;
            assert!(
                mean_lum >= 140.0,
                "{key} mean opaque luminance too low for dark mode: {mean_lum:.1}"
            );
        }
    }
}
