use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use rfd::FileDialog;

/// Supported chess database extensions.
/// Both lowercase and uppercase variants are listed explicitly because rfd's
/// XDG Desktop Portal backend converts each extension into a case-sensitive
/// `*.{ext}` glob on Linux.
pub const DATABASE_EXTENSIONS: &[&str] = &[
    "pgn", "PGN", "si4", "SI4", "si3", "SI3", "cbh", "CBH", "cbv", "CBV", "2cbh", "2CBH",
];

/// Supported native opening book extensions.
pub const BOOK_EXTENSIONS: &[&str] = &["bin", "BIN", "ctg", "CTG", "abk", "ABK", "bkt", "BKT"];

/// Supported reference database or opening book extensions.
pub const REFERENCE_EXTENSIONS: &[&str] = &[
    "2cbh", "2CBH", "cbh", "CBH", "cbv", "CBV", "si4", "SI4", "si3", "SI3", "pgn", "PGN", "bin",
    "BIN", "ctg", "CTG", "abk", "ABK", "bkt", "BKT",
];

/// Filter list used by the main "Open database" picker.
pub const OPEN_DATABASE_FILTERS: &[(&str, &[&str])] = &[
    ("Chess databases", DATABASE_EXTENSIONS),
    (
        "ChessBase databases",
        &["2cbh", "2CBH", "cbh", "CBH", "cbv", "CBV"],
    ),
    ("SCID databases", &["si4", "SI4", "si3", "SI3"]),
    ("PGN files", &["pgn", "PGN"]),
    ("Any", &["*"]),
];

pub fn spawn_dialog<T, F, W>(work: F, wake: W) -> Receiver<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    W: FnOnce() + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    #[cfg(target_os = "macos")]
    {
        // AppKit requires NSOpenPanel/NSSavePanel to run on the main thread.
        let result = work();
        let _ = tx.send(result);
        wake();
        rx
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::thread::spawn(move || {
            let result = work();
            let _ = tx.send(result);
            wake();
        });
        rx
    }
}

pub fn open_file_dialog_ex(
    title: &str,
    initial_dir: Option<&Path>,
    filters: &[(&str, &[&str])],
) -> Option<PathBuf> {
    let mut fd = FileDialog::new();
    fd = fd.set_title(title);
    if let Some(initial_dir) = initial_dir {
        fd = fd.set_directory(initial_dir);
    }
    for (name, rule) in filters {
        fd = fd.add_filter(*name, rule);
    }
    fd.pick_file()
}

pub fn open_dialog(initial_dir: Option<&Path>) -> Option<PathBuf> {
    open_file_dialog_ex("Open", initial_dir, OPEN_DATABASE_FILTERS)
}

pub fn open_book_dialog(initial_dir: Option<&Path>) -> Option<PathBuf> {
    open_file_dialog_ex(
        "Open opening book",
        initial_dir,
        &[
            ("Opening books", BOOK_EXTENSIONS),
            ("Polyglot books", &["bin", "BIN"]),
            ("ChessBase books (*.ctg)", &["ctg", "CTG"]),
            ("Arena books (*.abk)", &["abk", "ABK"]),
            ("Shredder books (*.bkt)", &["bkt", "BKT"]),
        ],
    )
}

pub fn open_file_dlg_single_filter(
    title: &str,
    initial: Option<&Path>,
    filter_name: &str,
    filter: &[&str],
) -> Option<PathBuf> {
    open_file_dialog_ex(title, initial, &[(filter_name, filter)])
}

pub fn open_file_dialog_any(title: &str) -> Option<PathBuf> {
    open_file_dialog_ex(title, None, &[])
}

pub fn open_folder_dialog(title: &str, initial_dir: Option<&Path>) -> Option<PathBuf> {
    let mut fd = FileDialog::new().set_title(title);
    if let Some(dir) = initial_dir.filter(|path| path.is_dir()) {
        fd = fd.set_directory(dir);
    }
    fd.pick_folder()
}

pub fn save_file_dialog(
    title: &str,
    path: Option<&Path>,
    filters: &[(&str, &[&str])],
) -> Option<PathBuf> {
    let mut fd = FileDialog::new();
    fd = fd.set_title(title);
    if let Some(path) = path {
        if let Some(filename) = path.file_name()
            && let Some(filename) = filename.to_str()
        {
            fd = fd.set_file_name(filename);
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && parent.is_dir()
        {
            fd = fd.set_directory(parent);
        }
    }
    for (fname, frule) in filters {
        fd = fd.add_filter(*fname, frule);
    }
    fd.save_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_and_reference_filters_include_all_formats_both_cases() {
        let expected = [
            "cbv", "CBV", "cbh", "CBH", "2cbh", "2CBH", "si4", "SI4", "si3", "SI3", "pgn", "PGN",
        ];
        let default_filter = OPEN_DATABASE_FILTERS[0].1;
        for ext in expected {
            assert!(
                default_filter.contains(&ext),
                "default open filter missing {ext}"
            );
            assert!(
                REFERENCE_EXTENSIONS.contains(&ext),
                "reference filter missing {ext}"
            );
        }
        let chessbase_filter = OPEN_DATABASE_FILTERS
            .iter()
            .find(|(name, _)| *name == "ChessBase databases")
            .map(|(_, exts)| *exts)
            .expect("ChessBase filter present");
        for ext in ["cbv", "CBV", "cbh", "CBH", "2cbh", "2CBH"] {
            assert!(
                chessbase_filter.contains(&ext),
                "ChessBase filter missing {ext}"
            );
        }
        for ext in ["bin", "BIN", "ctg", "CTG", "abk", "ABK", "bkt", "BKT"] {
            assert!(
                BOOK_EXTENSIONS.contains(&ext),
                "book filter missing {ext}"
            );
            assert!(
                REFERENCE_EXTENSIONS.contains(&ext),
                "reference filter missing book ext {ext}"
            );
        }
    }
}
