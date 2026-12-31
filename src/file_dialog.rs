use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use rfd::FileDialog;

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
    use rfd::FileDialog;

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

pub fn open_dialog(initial_dir: Option<&Path>) -> Option<std::path::PathBuf> {
    open_file_dialog_ex(
        "Open",
        initial_dir,
        &[
            ("Chess databases", &["pgn", "si4", "si3", "cbh", "cbv", "2cbh"]),
            ("PGN files", &["pgn", "PGN"]),
            ("SCID databases", &["si4", "si3"]),
            ("ChessBase databases", &["cbh", "CBH", "cbv", "CBV", "2cbh", "2CBH"]),
            ("Any", &["*"]),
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
            && let Some(filename) = filename.to_str() {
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
