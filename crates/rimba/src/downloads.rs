//! Downloads: files go to the user's download folder without a dialog, and the sidebar shows
//! a toast "Downloaded <name>" with a Show button that opens the folder.

use cef::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::messages::{self, Toast};

#[derive(Default)]
struct State {
    /// Finished downloads by CEF's download id, for the Show button.
    done: HashMap<u32, PathBuf>,
    notified: Vec<u32>,
    /// Paths promised to downloads that have not ended: a second download of the same name
    /// that starts before the first file exists must not be given the same path.
    reserved: HashSet<PathBuf>,
    /// Download id to the path reserved for it, released when it ends.
    by_id: HashMap<u32, PathBuf>,
    /// Download id to the browser that started it, while it runs (such a tab never sleeps).
    running: HashMap<u32, i32>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// `XDG_DOWNLOAD_DIR` (environment, then `~/.config/user-dirs.dirs`), else `~/Downloads`.
pub fn download_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    if let Some(dir) = std::env::var_os("XDG_DOWNLOAD_DIR") {
        return PathBuf::from(dir);
    }
    let conf = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("user-dirs.dirs");
    if let Ok(text) = std::fs::read_to_string(conf) {
        for line in text.lines() {
            if let Some(v) = line.trim().strip_prefix("XDG_DOWNLOAD_DIR=") {
                let v = v
                    .trim()
                    .trim_matches('"')
                    .replace("$HOME", &home.to_string_lossy());
                if !v.is_empty() {
                    return PathBuf::from(v);
                }
            }
        }
    }
    home.join("Downloads")
}

/// `name`, or `name (1)`, `name (2)`... when a file of that name exists already or the path
/// is reserved for a download in progress.
fn unique_path(dir: &Path, name: &str, reserved: &HashSet<PathBuf>) -> PathBuf {
    let name = Path::new(name)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "download".to_string());
    let taken = |p: &PathBuf| p.exists() || reserved.contains(p);
    let first = dir.join(&name);
    if !taken(&first) {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    (1..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !taken(p))
        .unwrap()
}

/// Choose a path for a download and reserve it in one step (everything runs on the UI thread, so
/// nothing can choose it in between). `id` is released by `release` when the download ends.
fn reserve(dir: &Path, name: &str, id: u32) -> PathBuf {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let path = unique_path(dir, name, &s.reserved);
        s.reserved.insert(path.clone());
        s.by_id.insert(id, path.clone());
        path
    })
}

/// Whether a download started by this browser is still running.
pub fn browser_downloading(browser_id: i32) -> bool {
    STATE.with(|s| s.borrow().running.values().any(|&b| b == browser_id))
}

fn release(id: u32) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(p) = s.by_id.remove(&id) {
            s.reserved.remove(&p);
        }
    });
}

thread_local! {
    /// "Save image as…" was picked: the download it starts asks where to save (until then).
    static ASK_NEXT: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// The next download (within a few seconds) asks where to save, in the desktop's file dialog.
pub fn ask_next() {
    ASK_NEXT.with(|a| a.set(Some(std::time::Instant::now())));
}

fn take_ask() -> bool {
    ASK_NEXT
        .with(|a| a.take())
        .is_some_and(|t| t.elapsed().as_secs() < 10)
}

wrap_download_handler! {
    pub struct PageDownloadHandler;

    impl DownloadHandler {
        fn can_download(&self, _b: Option<&mut Browser>, _url: Option<&CefString>, _method: Option<&CefString>) -> i32 {
            1
        }

        fn on_before_download(
            &self,
            browser: Option<&mut Browser>,
            item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> i32 {
            let (Some(callback), Some(name)) = (callback, suggested_name) else { return 0 };
            let dir = download_dir();
            let _ = std::fs::create_dir_all(&dir);
            let id = item.map(|i| i.id()).unwrap_or(0);
            let path = reserve(&dir, &name.to_string(), id);
            if let Some(b) = browser {
                let bid = b.identifier();
                STATE.with(|s| s.borrow_mut().running.insert(id, bid));
            }
            // Save image as: the suggested path, in the file dialog (`file_chooser.rs`).
            let ask = take_ask();
            eprintln!("[download] saving to {}{}", path.display(), if ask { " (asking)" } else { "" });
            callback.cont(Some(&CefString::from(path.to_string_lossy().as_ref())), ask as i32);
            1
        }

        fn on_download_updated(
            &self,
            _browser: Option<&mut Browser>,
            item: Option<&mut DownloadItem>,
            _callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = item else { return };
            let id = item.id();
            if item.is_in_progress() != 1 {
                // Finished, cancelled or failed: its path is free for the next one.
                release(id);
                STATE.with(|s| s.borrow_mut().running.remove(&id));
            }
            if item.is_complete() != 1 {
                return;
            }
            let path = PathBuf::from(CefString::from(&item.full_path()).to_string());
            let first = STATE.with(|s| {
                let mut s = s.borrow_mut();
                if s.notified.contains(&id) {
                    return false;
                }
                s.notified.push(id);
                s.done.insert(id, path.clone());
                true
            });
            if first {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                eprintln!("[download] complete {}", path.display());
                crate::views::emit_sidebar(
                    "toast",
                    &messages::to_json(&Toast {
                        text: format!("Downloaded {name}"),
                        kind: Some("download".into()),
                        action_id: Some(id),
                    }),
                );
            }
        }
    }
}

/// The Show button: open the folder that holds a finished download.
pub fn show(id: u32) {
    let path = STATE.with(|s| s.borrow().done.get(&id).cloned());
    let Some(path) = path else { return };
    let folder = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(download_dir);
    eprintln!("[download] show {}", folder.display());
    let _ = std::process::Command::new("xdg-open")
        .arg(folder)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_files_get_a_number() {
        let dir = std::env::temp_dir().join(format!("rimba-dl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        let none = HashSet::new();
        assert_eq!(unique_path(&dir, "b.txt", &none), dir.join("b.txt"));
        assert_eq!(unique_path(&dir, "a.txt", &none), dir.join("a (1).txt"));
        std::fs::write(dir.join("a (1).txt"), b"x").unwrap();
        assert_eq!(unique_path(&dir, "a.txt", &none), dir.join("a (2).txt"));
        assert_eq!(
            unique_path(&dir, "../../etc/passwd", &none),
            dir.join("passwd")
        );
    }

    #[test]
    fn downloads_that_start_before_any_file_exists_get_different_paths() {
        let dir = std::env::temp_dir().join(format!("rimba-dl-res-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = reserve(&dir, "same.bin", 1);
        let second = reserve(&dir, "same.bin", 2);
        let third = reserve(&dir, "same.bin", 3);
        assert_eq!(first, dir.join("same.bin"));
        assert_eq!(second, dir.join("same (1).bin"));
        assert_eq!(third, dir.join("same (2).bin"));
        // Download 2 ends without a file: its name can be used again.
        release(2);
        assert_eq!(reserve(&dir, "same.bin", 4), dir.join("same (1).bin"));
    }
}
