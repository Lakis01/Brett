use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use rfd::FileDialog;

/// Runs a blocking native file dialog task on a background thread and returns
/// the receiver for its result. `wake` is called after the result has been sent
/// so the UI can schedule a repaint and pick the result up on its next frame.
///
/// Native dialogs (`open`, `save`, `folder`, ...) must never be shown directly
/// on the UI thread because they block the calling thread until dismissed.
pub fn spawn_dialog<T, F, W>(work: F, wake: W) -> Receiver<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    W: FnOnce() + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = work();
        let _ = tx.send(result);
        wake();
    });
    rx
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
        fd = fd.set_directory(&initial_dir);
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
            ("Chess databases", &["pgn", "si4", "si3", "cbh", "2cbh"]),
            ("PGN files", &["pgn", "PGN"]),
            ("SCID databases", &["si4", "si3"]),
            ("ChessBase databases", &["cbh", "CBH", "2cbh", "2CBH"]),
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
        if let Some(filename) = path.file_name() {
            if let Some(filename) = filename.to_str() {
                fd = fd.set_file_name(filename);
            }
        }
        if let Some(parent) = path.parent() {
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
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[test]
    fn spawn_dialog_runs_work_off_thread_and_wakes_ui() {
        let woke = Arc::new(AtomicBool::new(false));
        let woke_in_thread = Arc::clone(&woke);
        let rx = spawn_dialog(
            || Some(PathBuf::from("/tmp/brett-save.pgn")),
            move || woke_in_thread.store(true, Ordering::SeqCst),
        );
        let result = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(result, Some(PathBuf::from("/tmp/brett-save.pgn")));
        // The wake callback runs right after sending the result; allow the
        // worker thread to finish its last instruction.
        for _ in 0..100 {
            if woke.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("wake callback was not invoked");
    }
}
