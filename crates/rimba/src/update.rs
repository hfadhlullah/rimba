//! "Check for updates" and "Update now" in Settings, About.
//!
//! A release holds `update.json` (its version, and each system's file with its size and SHA-256)
//! and `update.json.sig`, an Ed25519 signature of it made with a key that is not in this repository
//! (tools/release.sh). Rimba believes nothing before that signature is checked, offers only a newer
//! version, and checks the file's size and hash as it comes in and again as it is put in place. What
//! does not match is deleted, and Rimba stays as it is.
//!
//! Nothing is asked of the network until the person asks for it.
//!
//! - Linux: the new AppImage is written beside the running one and takes its name in one step.
//! - Windows: the installer (tools/windows/installer.iss) runs without questions, waits for Rimba to
//!   close, and starts it again.
//!
//! The data folder is not touched, except that `rimba.db` is copied to `before-update` first.

use std::cell::RefCell;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use cef::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::messages::UpdateState;

/// Where the releases are, the key they are signed with, and what this Rimba is. A separate build
/// for the checks (`--features update-test`) has its own; the one people get has no way to change
/// them.
#[cfg(not(feature = "update-test"))]
mod source {
    pub const RELEASES: &str = "https://github.com/hfadhlullah/rimba/releases";
    pub const KEY: &str = "7d5b2ad30c7b56eade50319dcc13edf8126492869183470cf76e281ccfa5df79";
    pub const VERSION: &str = env!("CARGO_PKG_VERSION");
}
#[cfg(feature = "update-test")]
mod source {
    pub const RELEASES: &str = env!("RIMBA_TEST_RELEASES");
    pub const KEY: &str = env!("RIMBA_TEST_KEY");
    pub const VERSION: &str = env!("RIMBA_TEST_VERSION");
}

const SYSTEM: &str = if cfg!(windows) {
    "windows-x86_64"
} else {
    "linux-x86_64"
};
/// The list and its signature are small; a release file is some 200 MB.
const LIST_MAX: usize = 64 * 1024;
const FILE_MAX: u64 = 1 << 30;
const LIST_WAIT_MS: i64 = 20_000;
/// A download that brings nothing for this long is given up.
const STALL: Duration = Duration::from_secs(45);
/// How many copies of the database from before an update are kept.
const COPIES: usize = 2;

#[derive(Deserialize)]
struct List {
    version: String,
    files: std::collections::HashMap<String, File>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct File {
    name: String,
    size: u64,
    sha256: String,
}

/// A newer version, from a list whose signature was right.
#[derive(Clone, Debug, PartialEq)]
struct Offer {
    version: String,
    file: File,
}

/// `1.2.3` as numbers; anything else is no version.
fn version(v: &str) -> Option<[u32; 3]> {
    let mut parts = v.split('.');
    let mut next = || {
        let p = parts.next()?;
        (p.len() <= 6 && !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse().ok())?
    };
    let out = [next()?, next()?, next()?];
    parts.next().is_none().then_some(out)
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    (s.len().is_multiple_of(2) && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| {
        (0..s.len())
            .step_by(2)
            .filter_map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
            .collect()
    })
}

/// What `list` offers a Rimba of version `current` on `system`: `None` when it is not newer.
fn offer(
    list: &[u8],
    signature: &str,
    key: &str,
    current: &str,
    system: &str,
) -> Result<Option<Offer>, String> {
    let wrong = "The update list is not signed by Rimba. Nothing was downloaded.";
    let (key, signature) = unhex(key).zip(unhex(signature)).ok_or(wrong)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(list, &signature)
        .map_err(|_| wrong)?;
    let unread = "The update list cannot be read.";
    let list: List = serde_json::from_slice(list).map_err(|_| unread)?;
    let (new, now) = version(&list.version).zip(version(current)).ok_or(unread)?;
    if new <= now {
        return Ok(None);
    }
    let file = list
        .files
        .get(system)
        .ok_or("The new version is not out for this system yet.")?;
    let plain = !file.name.is_empty()
        && !file.name.starts_with('.')
        && file
            .name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    if !plain
        || file.size == 0
        || file.size > FILE_MAX
        || unhex(&file.sha256).is_none_or(|h| h.len() != 32)
    {
        return Err(unread.into());
    }
    Ok(Some(Offer {
        version: list.version,
        file: file.clone(),
    }))
}

/// Copy `from` to `to`, and say whether what went through is `file`.
fn pass(mut from: impl Read, mut to: impl Write, file: &File) -> Result<(), String> {
    let mut hash = Sha256::new();
    let (mut buf, mut size) = (vec![0u8; 1 << 20], 0u64);
    loop {
        let n = from.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        size += n as u64;
        hash.update(&buf[..n]);
        to.write_all(&buf[..n]).map_err(|e| e.to_string())?;
    }
    is_file(size, hash, file)
}

const DAMAGED: &str = "The download is damaged or was changed. It was deleted.";

fn is_file(size: u64, hash: Sha256, file: &File) -> Result<(), String> {
    let same = size == file.size && Some(hash.finalize().to_vec()) == unhex(&file.sha256);
    same.then_some(()).ok_or_else(|| DAMAGED.into())
}

// ------------------------------------------------------------------ what About shows

#[derive(Default)]
struct Update {
    /// `idle`, `checking`, `current`, `available`, `downloading`, `ready`, `installing`, `error` or
    /// `manual` (a newer version is out, but this copy cannot replace itself).
    state: &'static str,
    offer: Option<Offer>,
    percent: u32,
    text: String,
    /// The request under way, and its number: what an older one still brings is dropped.
    request: Option<Urlrequest>,
    run: u32,
}

thread_local! {
    static UPDATE: RefCell<Update> = RefCell::new(Update { state: "idle", ..Default::default() });
}

fn with<R>(f: impl FnOnce(&mut Update) -> R) -> R {
    UPDATE.with(|u| f(&mut u.borrow_mut()))
}

/// `update.get`, and after every change.
pub fn emit() {
    let json = with(|u| {
        crate::messages::to_json(&UpdateState {
            state: u.state.into(),
            version: source::VERSION.into(),
            next: u
                .offer
                .as_ref()
                .map(|o| o.version.clone())
                .unwrap_or_default(),
            megabytes: u
                .offer
                .as_ref()
                .map_or(0, |o| o.file.size.div_ceil(1_000_000) as u32),
            percent: u.percent,
            text: u.text.clone(),
        })
    });
    crate::views::emit_settings("update.state", &json);
}

fn show(state: &'static str, text: &str) {
    with(|u| {
        u.state = state;
        u.text = text.into();
    });
    if state != "downloading" {
        eprintln!("[update] {state} {text}");
    }
    emit();
}

/// End what is under way; gives the number of what comes next.
fn begin() -> u32 {
    let (old, run) = with(|u| {
        u.run = u.run.wrapping_add(1);
        (u.request.take(), u.run)
    });
    if let Some(r) = old {
        r.cancel();
    }
    run
}

fn is_now(run: u32) -> bool {
    with(|u| u.run == run)
}

// ------------------------------------------------------------------------ fetching

/// The server answered that it has no such file.
const MISSING: &str = "The update is not on the server. Try again later.";

/// Gets each piece; false: enough, stop.
type Take = Box<dyn FnMut(&[u8]) -> bool>;
type Done = Box<dyn FnOnce(Result<(), String>)>;

wrap_urlrequest_client! {
    struct FetchClient {
        take: std::rc::Rc<RefCell<Option<Take>>>,
        done: std::rc::Rc<RefCell<Option<Done>>>,
    }

    impl UrlrequestClient {
        fn on_download_data(&self, request: Option<&mut Urlrequest>, data: *const u8, data_length: usize) {
            if data.is_null() || data_length == 0 {
                return;
            }
            let bytes = unsafe { std::slice::from_raw_parts(data, data_length) };
            // An error page is not the file.
            let ok = request.as_ref().and_then(|r| r.response()).is_none_or(|r| r.status() == 200);
            let more = ok && self.take.borrow_mut().as_mut().is_some_and(|take| take(bytes));
            if let (false, Some(r)) = (more, request) {
                r.cancel();
            }
        }

        fn on_request_complete(&self, request: Option<&mut Urlrequest>) {
            let status = request.as_ref().and_then(|r| r.response()).map_or(0, |r| r.status());
            let came = request.is_some_and(|r| r.request_status() == UrlrequestStatus::SUCCESS);
            let result = match (came, status) {
                (true, 200) => Ok(()),
                (_, 404) => Err(MISSING.to_string()),
                // Its page was not read to the end, so `came` is false: it did answer.
                (_, s) if s != 0 && s != 200 => {
                    Err(format!("The update server has a problem ({s}). Try again later."))
                }
                _ => Err("The update server cannot be reached. Check your connection.".to_string()),
            };
            // Whoever writes the pieces down sees that there are no more.
            drop(self.take.borrow_mut().take());
            let done = self.done.borrow_mut().take();
            if let Some(done) = done {
                done(result);
            }
        }
    }
}

fn fetch(url: &str, take: Take, done: Done) {
    let done = std::rc::Rc::new(RefCell::new(Some(done)));
    let made = request_create().and_then(|mut request| {
        request.set_url(Some(&CefString::from(url)));
        request.set_method(Some(&CefString::from("GET")));
        // Never from the cache, and not kept there.
        request.set_flags(4);
        let mut client = FetchClient::new(std::rc::Rc::new(RefCell::new(Some(take))), done.clone());
        let mut context = request_context_get_global_context();
        urlrequest_create(Some(&mut request), Some(&mut client), context.as_mut())
    });
    match made {
        Some(r) => with(|u| u.request = Some(r)),
        None => {
            if let Some(done) = done.borrow_mut().take() {
                done(Err("The update server cannot be asked.".into()));
            }
        }
    }
}

/// A small text of the newest release.
fn fetch_text(name: &str, run: u32, then: impl FnOnce(Vec<u8>) + 'static) {
    let body = std::rc::Rc::new(RefCell::new(Vec::new()));
    let got = body.clone();
    // No list at all: no release that can be updated to is out yet.
    let list = name == "update.json";
    fetch(
        &format!("{}/latest/download/{name}", source::RELEASES),
        Box::new(move |bytes| {
            let mut b = body.borrow_mut();
            b.extend_from_slice(bytes);
            b.len() <= LIST_MAX
        }),
        Box::new(move |result| {
            if !is_now(run) {
                return;
            }
            match result {
                Ok(()) => then(got.take()),
                Err(e) if list && e == MISSING => show("none", ""),
                Err(e) => show("error", &e),
            }
        }),
    );
}

/// `update.check`
pub fn check() {
    if with(|u| matches!(u.state, "checking" | "downloading" | "installing")) {
        return;
    }
    let run = begin();
    with(|u| u.offer = None);
    show("checking", "");
    crate::bridge::post_ui_delayed(LIST_WAIT_MS, move || {
        if is_now(run) && with(|u| u.state == "checking") {
            begin();
            show(
                "error",
                "The update server does not answer. Try again later.",
            );
        }
    });
    fetch_text("update.json", run, move |list| {
        fetch_text("update.json.sig", run, move |signature| {
            let signature = String::from_utf8_lossy(&signature).into_owned();
            match offer(&list, &signature, source::KEY, source::VERSION, SYSTEM) {
                Ok(None) => show("current", ""),
                Ok(Some(o)) => {
                    with(|u| u.offer = Some(o));
                    match place() {
                        Ok(_) => show("available", ""),
                        Err(why) => show("manual", &why),
                    }
                }
                Err(e) => show("error", &e),
            }
        });
    });
}

fn folder() -> PathBuf {
    crate::app::data_dir().join("updates")
}

/// `update.download` ("Update now"): the file, into a folder of the person's own.
pub fn download() {
    let Some(o) = with(|u| (u.state == "available").then(|| u.offer.clone()).flatten()) else {
        return;
    };
    let run = begin();
    with(|u| u.percent = 0);
    show("downloading", "");
    let path = folder().join(&o.file.name);
    let (to, pieces) = mpsc::channel::<Vec<u8>>();
    // Whether the download came to its end; dropped without a word, it did not.
    let (end, ended) = mpsc::channel::<()>();
    let want = o.file.clone();
    std::thread::spawn(move || {
        let result = keep(&path, &pieces, &ended, &want);
        drop(pieces); // the next piece is refused: the request stops
        if result.is_err() {
            let _ = std::fs::remove_file(&path);
        }
        crate::bridge::post_ui(move || {
            if !is_now(run) {
                return;
            }
            match result {
                Ok(()) => show("ready", ""),
                Err(Some(e)) => show("error", &e),
                Err(None) => {} // the request says what went wrong
            }
        });
    });
    let last = std::rc::Rc::new(std::cell::Cell::new(Instant::now()));
    LAST_PIECE.with(|l| *l.borrow_mut() = Some(last.clone()));
    let (mut got, size) = (0u64, o.file.size);
    let over = std::rc::Rc::new(std::cell::Cell::new(false));
    let too_long = over.clone();
    watch(run);
    fetch(
        &format!(
            "{}/download/v{}/{}",
            source::RELEASES,
            o.version,
            o.file.name
        ),
        Box::new(move |bytes| {
            got += bytes.len() as u64;
            over.set(got > size);
            last.set(Instant::now());
            let percent = (got * 100 / size).min(100) as u32;
            if is_now(run) && with(|u| std::mem::replace(&mut u.percent, percent) != percent) {
                emit();
            }
            // More than it should be is not it.
            is_now(run) && got <= size && to.send(bytes.to_vec()).is_ok()
        }),
        Box::new(move |result| {
            let got_some = || with(|u| u.percent > 0);
            match result {
                Ok(()) => drop(end.send(())),
                Err(e) => {
                    let e = if too_long.get() {
                        DAMAGED.to_string()
                    } else if got_some() {
                        "The download broke off. Check your connection.".to_string()
                    } else {
                        e
                    };
                    // The writer may have said why it stopped (a full disk).
                    crate::bridge::post_ui_delayed(300, move || {
                        if is_now(run) && with(|u| u.state == "downloading") {
                            show("error", &e);
                        }
                    });
                }
            }
        }),
    );
}

thread_local! {
    static LAST_PIECE: RefCell<Option<std::rc::Rc<std::cell::Cell<Instant>>>> = const { RefCell::new(None) };
}

/// Give up a download that has stopped coming.
fn watch(run: u32) {
    crate::bridge::post_ui_delayed(3000, move || {
        if !is_now(run) || with(|u| u.state != "downloading") {
            return;
        }
        let quiet = LAST_PIECE.with(|l| l.borrow().as_ref().map(|t| t.get().elapsed()));
        if quiet.is_some_and(|q| q > STALL) {
            begin();
            show("error", "The download stopped. Check your connection.");
        } else {
            watch(run);
        }
    });
}

/// Write the pieces to `path` as they come. `Err(None)`: the download did not end well.
fn keep(
    path: &Path,
    pieces: &mpsc::Receiver<Vec<u8>>,
    ended: &mpsc::Receiver<()>,
    want: &File,
) -> Result<(), Option<String>> {
    let failed = |e: std::io::Error| Some(format!("The update cannot be saved: {e}"));
    let dir = path.parent().unwrap_or(path);
    let _ = std::fs::remove_dir_all(dir);
    rimba_store::private_dir(dir).map_err(failed)?;
    let mut f = std::fs::File::create(path).map_err(failed)?;
    let (mut hash, mut size) = (Sha256::new(), 0u64);
    for p in pieces {
        f.write_all(&p).map_err(failed)?;
        hash.update(&p);
        size += p.len() as u64;
    }
    ended.recv().map_err(|_| None)?;
    f.sync_all().map_err(failed)?;
    is_file(size, hash, want).map_err(Some)
}

/// `update.cancel`: stop the download.
pub fn cancel() {
    if with(|u| u.state == "downloading") {
        begin();
        show("available", "");
    }
}

/// `update.page`: where a copy that cannot replace itself gets the new one.
pub fn page() {
    crate::settingsview::close(false);
    crate::tabs::open(&format!("{}/latest", source::RELEASES), true, None);
}

// ---------------------------------------------------------------------- installing

/// `update.install`: put it in place and start again.
pub fn install() {
    let Some(o) = with(|u| (u.state == "ready").then(|| u.offer.clone()).flatten()) else {
        return;
    };
    if crate::downloads::running() > 0 {
        return show(
            "ready",
            "Files are still downloading: let them finish, or stop them.",
        );
    }
    let run = begin();
    show("installing", "");
    crate::tabs::save_now();
    let data = crate::app::data_dir();
    std::thread::spawn(move || {
        let file = folder().join(&o.file.name);
        let ready = copy_database(&data)
            .map_err(|e| format!("Your data could not be copied first: {e}"))
            .and_then(|()| put(&file, &o));
        crate::bridge::post_ui(move || {
            if !is_now(run) {
                return;
            }
            let started = ready.and_then(|r| {
                let _ = std::fs::write(data.join(PENDING), &o.version);
                r.start()
            });
            match started {
                Ok(()) => crate::tabs::quit(),
                Err(e) => {
                    let _ = std::fs::remove_file(data.join(PENDING));
                    let _ = std::fs::remove_dir_all(folder());
                    show("error", &e);
                }
            }
        });
    });
}

/// Names the version an update was to bring, until the next start.
const PENDING: &str = "update.pending";

/// Once Rimba has started: say how an update went, and tidy up after it.
pub fn started() {
    let marker = crate::app::data_dir().join(PENDING);
    let Ok(wanted) = std::fs::read_to_string(&marker) else {
        return;
    };
    let _ = std::fs::remove_file(&marker);
    let _ = std::fs::remove_dir_all(folder());
    let done = version(source::VERSION) >= version(&wanted);
    eprintln!("[update] wanted {wanted}, this is {}", source::VERSION);
    let text = if done {
        format!("Rimba is now {}", source::VERSION)
    } else {
        "The update was not installed. Try again in Settings, About.".into()
    };
    crate::toast::show(&text, None);
}

/// Copy the database aside: the way back if a new version cannot read it.
fn copy_database(data: &Path) -> Result<(), String> {
    let db = data.join("rimba.db");
    if !db.exists() {
        return Ok(());
    }
    let dir = data.join("before-update");
    rimba_store::private_dir(&dir).map_err(|e| e.to_string())?;
    let to = dir.join(format!("rimba-{}.db", source::VERSION));
    let part = to.with_extension("part");
    let _ = std::fs::remove_file(&part);
    let copied = rimba_store::vault_db::copy(&db, &part)
        .and_then(|()| std::fs::rename(&part, &to).map_err(|e| e.to_string()));
    if copied.is_err() {
        let _ = std::fs::remove_file(&part);
        return copied;
    }
    let mut all: Vec<_> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            n.starts_with("rimba-") && n.ends_with(".db")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    all.sort();
    let extra = all.len().saturating_sub(COPIES);
    for (_, old) in all.into_iter().take(extra) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// What is started once Rimba may close.
struct Ready {
    command: std::process::Command,
    /// Keeps the checked file as it is until Windows has started it.
    _held: Option<std::fs::File>,
}

impl Ready {
    fn start(mut self) -> Result<(), String> {
        self.command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("The new version could not be started: {e}"))
    }
}

/// The AppImage this Rimba runs from.
#[cfg(target_os = "linux")]
fn place() -> Result<PathBuf, String> {
    let env = |n: &str| {
        std::env::var_os(n)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let inside = env("APPDIR").zip(std::env::current_exe().ok());
    // Set by another AppImage that started Rimba, they are not about this one.
    let ours = inside.is_some_and(|(dir, exe)| exe.starts_with(dir));
    let file = env("APPIMAGE")
        .filter(|_| ours)
        .and_then(|p| p.canonicalize().ok())
        .ok_or("This copy is not the AppImage, so it cannot replace itself.")?;
    let dir = file.parent().unwrap_or(Path::new("/"));
    let probe = dir.join(format!(".rimba-update-{}", std::process::id()));
    std::fs::File::create(&probe)
        .map_err(|_| format!("Rimba may not write to {}.", dir.display()))?;
    let _ = std::fs::remove_file(probe);
    Ok(file)
}

#[cfg(target_os = "linux")]
fn put(file: &Path, o: &Offer) -> Result<Ready, String> {
    use std::os::unix::process::CommandExt;
    let target = place()?;
    replace(file, &target, &o.file)?;
    let mut command = std::process::Command::new(&target);
    // Switches Rimba was started with; an address it was given is not opened again.
    command.args(std::env::args().skip(1).filter(|a| a.starts_with("--")));
    if let (Some(dir), Some(libs)) = (
        std::env::var_os("APPDIR"),
        std::env::var_os("LD_LIBRARY_PATH"),
    ) {
        // What this AppImage added goes away with it.
        let left: Vec<_> = std::env::split_paths(&libs)
            .filter(|p| !p.starts_with(&dir))
            .collect();
        match std::env::join_paths(left) {
            Ok(v) if !v.is_empty() => command.env("LD_LIBRARY_PATH", v),
            _ => command.env_remove("LD_LIBRARY_PATH"),
        };
    }
    for name in ["APPDIR", "APPIMAGE", "ARGV0", "OWD"] {
        command.env_remove(name);
    }
    command.process_group(0);
    // Chromium's files and sockets are not marked to stay behind: the new Rimba would hold this
    // one's open.
    // SAFETY: one system call, which is allowed between fork and exec.
    unsafe {
        command.pre_exec(|| {
            libc::syscall(
                libc::SYS_close_range,
                3u32,
                u32::MAX,
                libc::CLOSE_RANGE_CLOEXEC,
            );
            Ok(())
        });
    }
    Ok(Ready {
        command,
        _held: None,
    })
}

/// Put `file` at `target` in one step: whatever happens, there is a whole program there.
#[cfg(target_os = "linux")]
fn replace(file: &Path, target: &Path, want: &File) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let failed = |e: std::io::Error| format!("The new version could not be put in place: {e}");
    let dir = target.parent().unwrap_or(Path::new("/"));
    let beside = dir.join(format!(".{}.new", want.name));
    let _ = std::fs::remove_file(&beside);
    let write = || {
        let from = std::fs::File::open(file).map_err(failed)?;
        let to = std::fs::File::create_new(&beside).map_err(failed)?;
        // Checked as it is written: what takes the place is what was checked.
        pass(from, &to, want)?;
        let mode = std::fs::metadata(target)
            .map_err(failed)?
            .permissions()
            .mode();
        to.set_permissions(std::fs::Permissions::from_mode(mode | 0o700))
            .map_err(failed)?;
        to.sync_all().map_err(failed)?;
        drop(to);
        std::fs::rename(&beside, target).map_err(failed)?;
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
        Ok(())
    };
    let done = write();
    if done.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    done
}

/// The folder the installer put Rimba in.
#[cfg(windows)]
fn place() -> Result<PathBuf, String> {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
        .filter(|d| d.join("unins000.exe").exists())
        .ok_or_else(|| "This copy was unzipped by hand. Install Rimba once with its installer: your data stays.".into())
}

#[cfg(windows)]
fn put(file: &Path, o: &Offer) -> Result<Ready, String> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::process::CommandExt;
    place()?;
    // Others may read it (Windows, to start it) but not change it, from the check to its start.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(file)
        .map_err(|e| format!("The update cannot be read: {e}"))?;
    pass(&held, std::io::sink(), &o.file)?;
    let mut command = std::process::Command::new(file);
    command.raw_arg("/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /UPDATE=1");
    Ok(Ready {
        command,
        _held: Some(held),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::KeyPair;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn signed(list: &str) -> (String, String) {
        let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        (
            hex(pair.public_key().as_ref()),
            hex(pair.sign(list.as_bytes()).as_ref()),
        )
    }

    fn list(version: &str, name: &str, size: u64) -> String {
        format!(
            r#"{{"version":"{version}","files":{{"linux-x86_64":{{"name":"{name}","size":{size},"sha256":"{}"}}}}}}"#,
            "ab".repeat(32)
        )
    }

    fn ask(list: &str) -> Result<Option<Offer>, String> {
        let (key, sig) = signed(list);
        offer(list.as_bytes(), &sig, &key, "0.2.0", "linux-x86_64")
    }

    #[test]
    fn only_a_newer_version_is_offered() {
        for (v, newer) in [
            ("0.2.0", false),
            ("0.1.9", false),
            ("0.2.1", true),
            ("0.10.0", true),
            ("1.0.0", true),
        ] {
            assert_eq!(
                ask(&list(v, "Rimba.AppImage", 5)).unwrap().is_some(),
                newer,
                "{v}"
            );
        }
        for v in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "v1.2.3",
            "1.2.-3",
            "1.2.3-beta",
            "1.2.99999999999",
        ] {
            assert!(ask(&list(v, "Rimba.AppImage", 5)).is_err(), "{v}");
        }
    }

    #[test]
    fn a_list_that_is_not_rimbas_is_refused() {
        let l = list("9.0.0", "Rimba.AppImage", 5);
        let (key, sig) = signed(&l);
        let ask =
            |l: &str, sig: &str, key: &str| offer(l.as_bytes(), sig, key, "0.2.0", "linux-x86_64");
        assert!(ask(&l, &sig, &key).unwrap().is_some());
        assert!(ask(&l, &format!("{sig}\n"), &key).unwrap().is_some());
        assert!(ask(&l.replace("9.0.0", "9.0.1"), &sig, &key).is_err());
        assert!(ask(&l, &sig.replace(&sig[..2], "00"), &key).is_err());
        assert!(ask(&l, "", &key).is_err());
        assert!(ask(&l, "é€", &key).is_err());
        // The key people's copies carry did not sign it.
        assert!(ask(&l, &sig, source::KEY).is_err());
        assert_eq!(unhex(source::KEY).unwrap().len(), 32);
    }

    #[test]
    fn a_name_cannot_lead_elsewhere_and_a_size_is_sane() {
        for n in ["../x", "a/b", "a\\b", "C:x", "", ".x", "a b", "a\u{e9}"] {
            assert!(
                ask(&list("9.0.0", &n.replace('\\', "\\\\"), 5)).is_err(),
                "{n}"
            );
        }
        assert!(ask(&list("9.0.0", "ok.exe", 0)).is_err());
        assert!(ask(&list("9.0.0", "ok.exe", FILE_MAX + 1)).is_err());
        let l = list("9.0.0", "ok.exe", 5);
        let (key, sig) = signed(&l);
        assert!(offer(l.as_bytes(), &sig, &key, "0.2.0", "windows-x86_64").is_err());
    }

    fn file(body: &[u8]) -> File {
        File {
            name: "new.AppImage".into(),
            size: body.len() as u64,
            sha256: hex(&Sha256::digest(body)),
        }
    }

    #[test]
    fn what_is_kept_is_what_was_listed() {
        let dir = std::env::temp_dir().join(format!("rimba-update-keep-{}", std::process::id()));
        let path = dir.join("f");
        let run = |pieces: &[&[u8]], finished: bool| {
            let (to, from) = mpsc::channel();
            let (end, ended) = mpsc::channel();
            pieces.iter().for_each(|p| to.send(p.to_vec()).unwrap());
            if finished {
                end.send(()).unwrap();
            }
            drop((to, end));
            keep(&path, &from, &ended, &file(b"hello world"))
        };
        assert_eq!(run(&[b"hello ", b"world"], true), Ok(()));
        assert_eq!(std::fs::read(&path).unwrap(), b"hello world");
        assert_eq!(run(&[b"hello "], false), Err(None));
        assert!(matches!(run(&[b"hello "], true), Err(Some(_))));
        assert!(matches!(run(&[b"hello w0rld"], true), Err(Some(_))));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    /// `unshare -rm bash -c 'mount -t tmpfs -o size=1m none <dir>; RIMBA_SMALL_DISK=<dir> <this test>'`
    #[test]
    #[ignore = "needs a disk of 1 MB in RIMBA_SMALL_DISK"]
    fn a_full_disk_is_told() {
        let dir = PathBuf::from(std::env::var("RIMBA_SMALL_DISK").unwrap()).join("updates");
        let whole = vec![7u8; 4 << 20];
        let (to, pieces) = mpsc::channel();
        let (end, ended) = mpsc::channel();
        whole
            .chunks(64 << 10)
            .for_each(|p| to.send(p.to_vec()).unwrap());
        drop(to);
        end.send(()).unwrap();
        let told = keep(&dir.join("Rimba"), &pieces, &ended, &file(&whole));
        let why = told.unwrap_err().unwrap();
        assert!(
            why.starts_with("The update cannot be saved: No space left"),
            "{why}"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_program_is_replaced_whole_or_not_at_all() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rimba-update-put-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (new, app) = (dir.join("new"), dir.join("Rimba.AppImage"));
        std::fs::write(&new, b"new one").unwrap();
        std::fs::write(&app, b"old one").unwrap();
        assert!(replace(&new, &app, &file(b"another")).is_err());
        assert_eq!(std::fs::read(&app).unwrap(), b"old one");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        replace(&new, &app, &file(b"new one")).unwrap();
        assert_eq!(std::fs::read(&app).unwrap(), b"new one");
        assert_eq!(app.metadata().unwrap().permissions().mode() & 0o700, 0o700);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
