//! Every file chooser Rimba shows: the desktop's own file dialog (KDE's, GNOME's) through the XDG
//! desktop portal (`org.freedesktop.portal.FileChooser`), parented to Rimba's window. Chromium
//! asks for one (Save page as, Save image as, a page's `<input type=file>`, `run_file_dialog`)
//! through `PageDialogHandler`; Rimba asks for one itself with `ask` (a screenshot to a file).
//!
//! The portal call blocks until the person answers, so it runs on a thread of its own; the answer
//! comes back to the UI thread. With no portal the dialog is cancelled at once and a toast says
//! so: a page never waits for a dialog nobody can see. `RIMBA_TEST_FILE_CHOOSER=<path>` answers
//! every dialog with that path, for the checks on a virtual display (no portal there).

use std::cell::RefCell;
use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;

use cef::*;
#[cfg(target_os = "linux")]
use zbus::zvariant::{OwnedValue, Value};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Open,
    OpenMultiple,
    Folder,
    Save,
}

/// What a dialog asks: its title, the suggested file (a name, or a full path), and the kinds of
/// file it takes (`.png`, `image/*`; empty: any).
pub struct Ask {
    pub mode: Mode,
    pub title: String,
    pub default: String,
    pub accept: Vec<String>,
}

type Done = Box<dyn FnOnce(Option<Vec<PathBuf>>)>;

thread_local! {
    /// The dialogs waiting for an answer, by number.
    static WAITING: RefCell<(u32, HashMap<u32, Done>)> = RefCell::new((0, HashMap::new()));
}

fn debug() -> bool {
    std::env::var_os("RIMBA_DEBUG").is_some()
}

/// Show a file dialog; `done` gets the chosen paths on the UI thread, or None when it was
/// cancelled or no dialog could be shown.
pub fn ask(ask: Ask, done: impl FnOnce(Option<Vec<PathBuf>>) + 'static) {
    let n = WAITING.with(|w| {
        let mut w = w.borrow_mut();
        w.0 = w.0.wrapping_add(1);
        let n = w.0;
        w.1.insert(n, Box::new(done));
        n
    });
    if debug() {
        eprintln!(
            "[chooser] {:?} {:?} default={:?} accept={:?}",
            ask.mode, ask.title, ask.default, ask.accept
        );
    }
    if let Some(answer) = std::env::var_os("RIMBA_TEST_FILE_CHOOSER") {
        let p = PathBuf::from(answer);
        eprintln!("[chooser] test answer {}", p.display());
        let paths = (!p.as_os_str().is_empty()).then(|| vec![p]);
        crate::bridge::post_ui(move || answered(n, paths, false));
        return;
    }
    let parent = format!("x11:{:x}", crate::views::main_xid());
    let spawned = std::thread::Builder::new()
        .name("file-chooser".into())
        .spawn(move || {
            let result = portal(&ask, &parent);
            if let Err(e) = &result {
                eprintln!("[chooser] no file dialog: {e}");
            }
            let failed = result.is_err();
            let paths = result.ok().flatten();
            crate::bridge::post_ui(move || answered(n, paths, failed));
        });
    if spawned.is_err() {
        answered(n, None, true);
    }
}

fn answered(n: u32, paths: Option<Vec<PathBuf>>, failed: bool) {
    if failed {
        crate::toast::show("No file dialog available", None);
    }
    if debug() {
        eprintln!("[chooser] answer {paths:?}");
    }
    if let Some(done) = WAITING.with(|w| w.borrow_mut().1.remove(&n)) {
        done(paths);
    }
}

// ------------------------------------------------------------------ the portal

#[cfg(target_os = "linux")]
const DEST: &str = "org.freedesktop.portal.Desktop";

/// Ask the portal and wait for the answer: the paths, None when the person cancelled, an error
/// when there is no portal to ask.
#[cfg(target_os = "linux")]
fn portal(ask: &Ask, parent: &str) -> zbus::Result<Option<Vec<PathBuf>>> {
    let conn = zbus::blocking::Connection::session()?;
    let sender = conn
        .unique_name()
        .map(|n| n.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let token = format!("rimba{}", std::process::id() ^ rand_u32());
    // The answer comes as a signal on a request object whose path the token decides: listen
    // before asking, so it cannot be missed.
    let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    let request =
        zbus::blocking::Proxy::new(&conn, DEST, path.as_str(), "org.freedesktop.portal.Request")?;
    let mut answers = request.receive_signal("Response")?;

    let mut opts: HashMap<&str, Value> = HashMap::new();
    opts.insert("handle_token", Value::from(token.as_str()));
    opts.insert("modal", Value::from(true));
    let patterns = filters(&ask.accept);
    if !patterns.is_empty() {
        opts.insert(
            "filters",
            Value::from(vec![("Accepted files".to_string(), patterns)]),
        );
    }
    let (folder, name) = split_default(&ask.default);
    if let Some(f) = &folder {
        let mut bytes = f.as_os_str().as_encoded_bytes().to_vec();
        bytes.push(0);
        opts.insert("current_folder", Value::from(bytes));
    }
    let method = match ask.mode {
        Mode::Save => {
            if !name.is_empty() {
                opts.insert("current_name", Value::from(name.as_str()));
            }
            "SaveFile"
        }
        Mode::Open | Mode::OpenMultiple | Mode::Folder => {
            opts.insert("multiple", Value::from(ask.mode == Mode::OpenMultiple));
            opts.insert("directory", Value::from(ask.mode == Mode::Folder));
            "OpenFile"
        }
    };
    let title = if ask.title.is_empty() {
        match ask.mode {
            Mode::Save => "Save file",
            Mode::Folder => "Choose a folder",
            _ => "Open file",
        }
    } else {
        ask.title.as_str()
    };
    conn.call_method(
        Some(DEST),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.FileChooser"),
        method,
        &(parent, title, opts),
    )?;
    let Some(msg) = answers.next() else {
        return Err(zbus::Error::Failure("the portal never answered".into()));
    };
    let (response, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize()?;
    if response != 0 {
        return Ok(None);
    }
    let uris: Vec<String> = results
        .get("uris")
        .and_then(|v| Vec::<String>::try_from(v.try_clone().ok()?).ok())
        .unwrap_or_default();
    let paths: Vec<PathBuf> = uris.iter().filter_map(|u| file_path(u)).collect();
    Ok((!paths.is_empty()).then_some(paths))
}

/// Windows has no portal. Chromium shows its own (native) dialog for a page there, see
/// `on_file_dialog`; a dialog Rimba itself asks for (`ask`) is not ported yet.
#[cfg(not(target_os = "linux"))]
fn portal(_ask: &Ask, _parent: &str) -> Result<Option<Vec<PathBuf>>, String> {
    Err("not on this system yet".into())
}

#[cfg(target_os = "linux")]
fn rand_u32() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0)
}

/// The portal's patterns for what a dialog accepts: `.png` is the glob `*.png` (0), `image/*`
/// a MIME type (1). Anything else is left out.
#[cfg(target_os = "linux")]
fn filters(accept: &[String]) -> Vec<(u32, String)> {
    accept
        .iter()
        .map(|a| a.trim())
        .filter_map(|a| {
            if let Some(ext) = a.strip_prefix('.') {
                (!ext.is_empty() && !ext.contains('/')).then(|| (0, format!("*.{ext}")))
            } else if a.contains('/') {
                Some((1, a.to_string()))
            } else {
                None
            }
        })
        .collect()
}

/// A suggested file as (folder, name): `/home/me/Downloads/page.html` gives both; `page.html`
/// only the name; an existing folder only itself. A folder is given only when it exists.
#[cfg(target_os = "linux")]
fn split_default(default: &str) -> (Option<PathBuf>, String) {
    let p = Path::new(default);
    // A folder (Rimba Vault's backup asks from the home folder): start in it.
    if p.is_absolute() && p.is_dir() {
        return (Some(p.to_path_buf()), String::new());
    }
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder = p
        .parent()
        .filter(|f| f.is_absolute() && f.is_dir())
        .map(Path::to_path_buf);
    (folder, name)
}

/// The path of a `file://` URI (percent-decoded); None for any other.
#[cfg(target_os = "linux")]
fn file_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let b = rest.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

// ------------------------------------------------------------------ Chromium's dialogs

/// The strings of a CEF list (read in place: the list is CEF's).
fn strings(list: Option<&mut CefStringList>) -> Vec<String> {
    let Some(list) = list else { return Vec::new() };
    let raw: *mut sys::_cef_string_list_t = list.into();
    if raw.is_null() {
        return Vec::new();
    }
    unsafe {
        (0..sys::cef_string_list_size(raw))
            .filter_map(|i| {
                let mut value: sys::cef_string_t = std::mem::zeroed();
                (sys::cef_string_list_value(raw, i, &mut value) != 0)
                    .then(|| CefString::from(&value as *const sys::cef_string_t).to_string())
            })
            .collect()
    }
}

// Chromium wants a file chosen (Save as, an upload, `run_file_dialog`): the desktop's dialog
// answers it.
wrap_dialog_handler! {
    pub struct PageDialogHandler;

    impl DialogHandler {
        fn on_file_dialog(
            &self,
            _browser: Option<&mut Browser>,
            mode: FileDialogMode,
            title: Option<&CefString>,
            default_file_path: Option<&CefString>,
            accept_filters: Option<&mut CefStringList>,
            _accept_extensions: Option<&mut CefStringList>,
            _accept_descriptions: Option<&mut CefStringList>,
            callback: Option<&mut FileDialogCallback>,
        ) -> i32 {
            // 0: Chromium shows the system's dialog itself.
            if cfg!(windows) {
                return 0;
            }
            let Some(callback) = callback.cloned() else { return 0 };
            let mode = if mode == FileDialogMode::SAVE {
                Mode::Save
            } else if mode == FileDialogMode::OPEN_FOLDER {
                Mode::Folder
            } else if mode == FileDialogMode::OPEN_MULTIPLE {
                Mode::OpenMultiple
            } else {
                Mode::Open
            };
            let a = Ask {
                mode,
                title: title.map(|t| t.to_string()).unwrap_or_default(),
                default: default_file_path.map(|t| t.to_string()).unwrap_or_default(),
                accept: strings(accept_filters),
            };
            ask(a, move |paths| match paths {
                Some(paths) => {
                    let mut list = CefStringList::new();
                    for p in &paths {
                        list.append(&p.to_string_lossy());
                    }
                    callback.cont(Some(&mut list));
                }
                None => callback.cancel(),
            });
            1
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::{Ask, Mode, file_path, filters, portal, split_default};
    use std::path::PathBuf;

    /// The real portal code against `tools/e2e/fakeportal.py` on a private bus (never the
    /// desktop's): `RIMBA_TEST_PORTAL_BUS=unix:path=<socket> RIMBA_TEST_PORTAL_ANSWER=<path>
    /// cargo test -p rimba portal_round_trip -- --ignored`.
    #[test]
    #[ignore = "needs tools/e2e/fakeportal.py"]
    fn portal_round_trip() {
        let (Some(bus), Ok(answer)) = (
            std::env::var_os("RIMBA_TEST_PORTAL_BUS"),
            std::env::var("RIMBA_TEST_PORTAL_ANSWER"),
        ) else {
            return;
        };
        // SAFETY: this test is the only thread here that reads the environment.
        unsafe { std::env::set_var("DBUS_SESSION_BUS_ADDRESS", bus) };
        let want = Some(vec![PathBuf::from(&answer)]);
        let ask = |mode, title: &str, default: &str, accept: &[&str]| Ask {
            mode,
            title: title.into(),
            default: default.into(),
            accept: accept.iter().map(|s| s.to_string()).collect(),
        };
        let save = ask(Mode::Save, "Save page as", "Menu page.mhtml", &[".mhtml"]);
        assert_eq!(portal(&save, "x11:2a").unwrap(), want);
        let open = ask(Mode::OpenMultiple, "", "", &["image/*"]);
        assert_eq!(portal(&open, "x11:2a").unwrap(), want);
        let folder = ask(Mode::Folder, "Save the backup in", "/tmp", &[]);
        assert_eq!(portal(&folder, "x11:2a").unwrap(), want);
        // The fake cancels a dialog whose title says "cancel".
        let cancel = ask(Mode::Save, "cancel this", "x.png", &[".png"]);
        assert_eq!(portal(&cancel, "x11:2a").unwrap(), None);
    }

    #[test]
    fn portal_answers_and_filters() {
        assert_eq!(
            file_path("file:///home/me/My%20Page.html"),
            Some(PathBuf::from("/home/me/My Page.html"))
        );
        assert_eq!(file_path("file:///a%2"), Some(PathBuf::from("/a%2")));
        assert_eq!(file_path("https://a.test/x"), None);
        assert_eq!(
            filters(&[".png".into(), "image/*".into(), "bogus".into(), ".".into()]),
            vec![(0, "*.png".to_string()), (1, "image/*".to_string())]
        );
        assert_eq!(split_default("page.html"), (None, "page.html".to_string()));
        assert_eq!(
            split_default("/tmp"),
            (Some(PathBuf::from("/tmp")), String::new())
        );
        assert_eq!(
            split_default("/tmp/page.html"),
            (Some(PathBuf::from("/tmp")), "page.html".to_string())
        );
    }
}
