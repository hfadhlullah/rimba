//! Downloads: files go to the user's download folder without a dialog, and the sidebar shows
//! a toast "Downloaded <name>" with a Show button that opens the folder. This session's
//! downloads are listed too (`downloads` event): the footer's downloads button and its popup,
//! where a finished one opens (`open`) and the folder opens (`open_folder`).

use cef::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::messages::{self, DownloadInfo, Downloads};

/// The most downloads the list keeps (newest first); the popup shows the first few.
const KEEP: usize = 50;
/// Progress updates reach the sidebar at most this often (ms); a state change goes at once.
const PROGRESS_MS: i64 = 250;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Status {
    Running,
    Done,
    Failed,
    Cancelled,
}

struct Entry {
    id: u32,
    name: String,
    path: PathBuf,
    status: Status,
    received: i64,
    total: i64,
}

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
    /// Download id to CEF's handle on it, while it runs (`stop`).
    handles: HashMap<u32, DownloadItemCallback>,
    /// Stopped before CEF gave its handle: stopped at its first update.
    stop_asap: HashSet<u32>,
    /// This session's downloads, newest first, at most `KEEP`.
    list: Vec<Entry>,
    /// Finished since the popup was last opened (the button's dot).
    unseen: u32,
    /// A progress send is waiting for its `PROGRESS_MS` turn.
    progress_pending: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// `XDG_DOWNLOAD_DIR` (environment, then `~/.config/user-dirs.dirs`), else `~/Downloads`.
pub fn download_dir() -> PathBuf {
    let home = crate::app::home_dir().unwrap_or_default();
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

/// How many downloads are running.
pub fn running() -> usize {
    STATE.with(|s| s.borrow().running.len())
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

/// Chromium's own list of downloads opens over the page when one ends (seen on Windows); the
/// sidebar has Rimba's.
pub fn no_chromium_list() {
    let (Some(c), Some(mut off)) = (request_context_get_global_context(), value_create()) else {
        return eprintln!("[download] no profile to turn Chromium's list off in");
    };
    off.set_bool(0);
    let name = CefString::from("download_bubble.partial_view_enabled");
    // Not `default()`: see `extensions::allow_reload`.
    let mut why = CefString::from(" ");
    if c.set_preference(Some(&name), Some(&mut off), Some(&mut why)) != 1 {
        eprintln!("[download] cannot turn Chromium's list off ({why})");
    }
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
            track_start(id, &path);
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
            callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = item else { return };
            let id = item.id();
            if item.is_in_progress() == 1 {
                let stop = STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    if let Some(c) = &callback {
                        s.handles.insert(id, (*c).clone());
                    }
                    callback.is_some() && s.stop_asap.remove(&id)
                });
                if stop {
                    return stop_now(id);
                }
            }
            if item.is_in_progress() != 1 {
                // Finished, cancelled or failed: its path is free for the next one.
                release(id);
                STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    s.running.remove(&id);
                    s.handles.remove(&id);
                    s.stop_asap.remove(&id);
                });
            }
            let status = if item.is_complete() == 1 {
                Status::Done
            } else if item.is_canceled() == 1 {
                Status::Cancelled
            } else if item.is_interrupted() == 1 || item.is_in_progress() != 1 {
                Status::Failed
            } else {
                Status::Running
            };
            let full = CefString::from(&item.full_path()).to_string();
            track_update(id, status, item.received_bytes(), item.total_bytes(), (!full.is_empty()).then(|| PathBuf::from(&full)));
            if item.is_complete() != 1 {
                return;
            }
            let path = PathBuf::from(full);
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
                // Rimba's toast window, at the page's bottom right: the sidebar is too narrow for
                // a file name and is often hidden.
                crate::toast::show_action(&format!("Downloaded {name}"), "Show", Box::new(move || show(id)));
            }
        }
    }
}

/// A new download: first in the list (the oldest past `KEEP` drop off).
fn track_start(id: u32, path: &Path) {
    crate::xsurface::expect_download_animation();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.list.retain(|e| e.id != id);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        s.list.insert(
            0,
            Entry {
                id,
                name,
                path: path.to_path_buf(),
                status: Status::Running,
                received: 0,
                total: 0,
            },
        );
        s.list.truncate(KEEP);
    });
    emit();
}

/// A download moved on: a change of state goes to the sidebar at once, progress at most every
/// `PROGRESS_MS`.
fn track_update(id: u32, status: Status, received: i64, total: i64, path: Option<PathBuf>) {
    let changed = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let e = s.list.iter_mut().find(|e| e.id == id)?;
        let changed = e.status != status;
        e.status = status;
        e.received = received.max(0);
        e.total = total.max(0);
        if let Some(p) = path {
            // The file dialog (Save image as) may have put it somewhere else.
            e.name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| e.name.clone());
            e.path = p;
        }
        if changed && status == Status::Done {
            s.unseen += 1;
        }
        Some(changed)
    });
    match changed {
        Some(true) => emit(),
        Some(false) => {
            let wait =
                STATE.with(|s| !std::mem::replace(&mut s.borrow_mut().progress_pending, true));
            if wait {
                crate::bridge::post_ui_delayed(PROGRESS_MS, || {
                    STATE.with(|s| s.borrow_mut().progress_pending = false);
                    emit();
                });
            }
        }
        None => {}
    }
}

fn snapshot() -> Downloads {
    STATE.with(|s| {
        let s = s.borrow();
        let running: Vec<&Entry> = s
            .list
            .iter()
            .filter(|e| e.status == Status::Running)
            .collect();
        let progress = (!running.is_empty() && running.iter().all(|e| e.total > 0)).then(|| {
            let got: i64 = running.iter().map(|e| e.received).sum();
            let all: i64 = running.iter().map(|e| e.total).sum();
            (got as f64 / all as f64).clamp(0.0, 1.0)
        });
        Downloads {
            items: s
                .list
                .iter()
                .map(|e| DownloadInfo {
                    id: e.id,
                    name: e.name.clone(),
                    state: match e.status {
                        Status::Running => "running",
                        Status::Done => "done",
                        Status::Failed => "failed",
                        Status::Cancelled => "cancelled",
                    }
                    .into(),
                    received: e.received as f64,
                    total: e.total as f64,
                })
                .collect(),
            running: running.len() as u32,
            unseen: s.unseen,
            progress,
        }
    })
}

/// Send this session's downloads to the sidebar (also when it has just loaded).
pub fn emit() {
    crate::views::emit_sidebar("downloads", &messages::to_json(&snapshot()));
}

/// The popup was opened: what finished so far has been seen.
pub fn seen() {
    let had = STATE.with(|s| std::mem::take(&mut s.borrow_mut().unseen));
    if had > 0 {
        emit();
    }
}

/// Hand a path to the desktop's opener.
fn launch(path: &Path) {
    let _ = crate::platform::open_command(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// A file that would run code when the desktop "opens" it (a launcher, a script, a program):
/// such a file is shown in its folder instead.
fn may_run(path: &Path) -> bool {
    const RISKY: &[&str] = &[
        "desktop",
        "sh",
        "bash",
        "zsh",
        "csh",
        "fish",
        "py",
        "pl",
        "rb",
        "appimage",
        "run",
        "bin",
        "exe",
        "msi",
        "bat",
        "cmd",
        "com",
        "jar",
        "deb",
        "rpm",
        "flatpakref",
        "flatpakrepo",
        "kwinscript",
        "plasmoid",
    ];
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if RISKY.contains(&ext.as_str()) {
        return true;
    }
    executable(path)
}

#[cfg(unix)]
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

/// Windows has no such bit; the file is only ever shown in its folder there
/// (`platform::open_command`).
#[cfg(not(unix))]
fn executable(_path: &Path) -> bool {
    false
}

fn path_of(id: u32, done_only: bool) -> Option<PathBuf> {
    STATE.with(|s| {
        let s = s.borrow();
        s.list
            .iter()
            .find(|e| e.id == id && (!done_only || e.status == Status::Done))
            .map(|e| e.path.clone())
            .or_else(|| s.done.get(&id).cloned())
    })
}

/// Open a finished download with the desktop's app for it. Only a path from this session's own
/// list is ever opened (the interface sends an id); one that would run code is shown instead.
pub fn open(id: u32) {
    let Some(path) = path_of(id, true) else {
        return;
    };
    if !path.is_file() {
        eprintln!("[download] open: {} is gone", path.display());
        return show(id);
    }
    if may_run(&path) {
        eprintln!(
            "[download] open: {} may run code, showing its folder",
            path.display()
        );
        return show(id);
    }
    eprintln!("[download] open {}", path.display());
    launch(&path);
}

/// Stop a running download; CEF deletes the part it had written.
pub fn stop(id: u32) {
    let known = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let running = s
            .list
            .iter()
            .any(|e| e.id == id && e.status == Status::Running);
        if running && !s.handles.contains_key(&id) {
            s.stop_asap.insert(id);
        }
        running
    });
    if known {
        stop_now(id);
    }
}

fn stop_now(id: u32) {
    // Taken out first: `cancel` may call `on_download_updated` before it returns.
    if let Some(handle) = STATE.with(|s| s.borrow_mut().handles.remove(&id)) {
        eprintln!("[download] stop {id}");
        handle.cancel();
    }
}

/// Take a download that has ended off the list; its file stays.
pub fn forget(id: u32) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.list.retain(|e| e.id != id || e.status == Status::Running);
        if !s.list.iter().any(|e| e.id == id) {
            s.done.remove(&id);
        }
    });
    emit();
}

/// Move a finished download's file to the desktop's trash and take it off the list. Like `open`,
/// only a path from this session's own list. The file stays where it is when that fails.
pub fn trash(id: u32) {
    let Some(path) = path_of(id, true) else {
        return;
    };
    if !path.is_file() {
        return forget(id);
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // On a thread: a slow disk must not hold the interface.
    std::thread::spawn(move || {
        let ok = crate::platform::move_to_trash(&path);
        crate::bridge::post_ui(move || {
            let bin = if cfg!(windows) {
                "Recycle Bin"
            } else {
                "trash"
            };
            eprintln!("[download] trash {}: {ok}", path.display());
            if ok {
                forget(id);
                crate::toast::show(&format!("Moved {name} to the {bin}"), None);
            } else {
                crate::toast::show(&format!("Could not move {name} to the {bin}"), None);
            }
        });
    });
}

/// The popup's "Open Downloads folder".
pub fn open_folder() {
    let dir = download_dir();
    eprintln!("[download] folder {}", dir.display());
    launch(&dir);
}

/// The Show button (and a row's folder button): open the folder that holds a download.
pub fn show(id: u32) {
    let Some(path) = path_of(id, false) else {
        return;
    };
    let folder = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(download_dir);
    eprintln!("[download] show {}", folder.display());
    launch(&folder);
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

    #[test]
    fn files_that_may_run_code_are_not_opened() {
        let dir = std::env::temp_dir().join(format!("rimba-dl-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, risky) in [
            ("a.desktop", true),
            ("b.SH", true),
            ("c.AppImage", true),
            ("d.pdf", false),
            ("e.png", false),
        ] {
            let p = dir.join(name);
            std::fs::write(&p, b"x").unwrap();
            assert_eq!(may_run(&p), risky, "{name}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let p = dir.join("tool");
            std::fs::write(&p, b"x").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(may_run(&p));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_list_is_newest_first_and_capped() {
        for id in 0..(KEEP as u32 + 5) {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.list.insert(
                    0,
                    Entry {
                        id,
                        name: format!("{id}"),
                        path: PathBuf::from(format!("/x/{id}")),
                        status: Status::Done,
                        received: 1,
                        total: 1,
                    },
                );
                s.list.truncate(KEEP);
            });
        }
        let snap = snapshot();
        assert_eq!(snap.items.len(), KEEP);
        assert_eq!(snap.items[0].id, KEEP as u32 + 4);
        assert_eq!(snap.running, 0);
        assert!(snap.progress.is_none());
        // An unknown or running id is never opened.
        assert!(path_of(9999, true).is_none());
        STATE.with(|s| s.borrow_mut().list[0].status = Status::Running);
        assert!(path_of(KEEP as u32 + 4, true).is_none());
    }
}
