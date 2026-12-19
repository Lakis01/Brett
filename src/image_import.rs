//! Reads a chess position from a picture of a board (diagram or screenshot).
//!
//! Recognition is done by the MIT-licensed `chesstal` crate and is compiled in
//! with the default `image-import` Cargo feature (disable with
//! `--no-default-features`). Everything that depends
//! on the feature lives in this module, so callers only check [`AVAILABLE`].

use std::path::Path;

use anyhow::Result;

/// Whether this build can recognize positions in images.
pub const AVAILABLE: bool = cfg!(feature = "image-import");

/// Image extensions offered by the file picker and accepted by drag and drop.
pub const EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];

/// A position read from an image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImagePosition {
    /// FEN piece-placement field, reading the top-left square of the image as a8.
    pub placement: String,
    /// False when no clear checkerboard was found, so the result may be wrong.
    pub confident: bool,
}

/// Whether `path` has one of the supported image [`EXTENSIONS`].
pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

/// Recognizes the board in an image file. Slow: call it off the UI thread.
#[cfg(feature = "image-import")]
pub fn recognize_file(path: &Path) -> Result<ImagePosition> {
    use anyhow::Context;

    let image = image::ImageReader::open(path)
        .and_then(|reader| reader.with_guessed_format())
        .with_context(|| format!("opening {}", path.display()))?
        .decode()
        .with_context(|| format!("decoding {}", path.display()))?;
    recognize(&image)
}

/// Stub for builds without the `image-import` feature.
#[cfg(not(feature = "image-import"))]
pub fn recognize_file(_path: &Path) -> Result<ImagePosition> {
    anyhow::bail!("this build of Brett does not include image recognition")
}

/// Recognizes the board in a decoded image.
#[cfg(feature = "image-import")]
pub fn recognize(image: &image::DynamicImage) -> Result<ImagePosition> {
    use std::sync::OnceLock;

    use chesstal::PieceRecognizer;

    /// Light and dark squares of a real board score well above this; pictures
    /// without a board stay close to zero.
    const MIN_CHECKER_SCORE: f64 = 1.0;

    // The model is loaded on first use and then reused.
    static RECOGNIZER: OnceLock<Result<PieceRecognizer, String>> = OnceLock::new();
    let recognizer = RECOGNIZER
        .get_or_init(|| PieceRecognizer::new().map_err(|err| err.to_string()))
        .as_ref()
        .map_err(|err| anyhow::anyhow!("{err}"))?;

    let scan = chesstal::scan_image(image, recognizer)?;
    Ok(ImagePosition {
        placement: scan.position(),
        confident: scan.score >= MIN_CHECKER_SCORE,
    })
}
