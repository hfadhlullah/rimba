//! Extensions: the ones built in (Rimba Vault, Bitwarden's open-source extension, in the
//! bundle's `extensions/`) and the ones a user adds to `~/.local/share/rimba/extensions/`.
//!
//! Chrome-style CEF loads them with `--load-extension` at start, so turning one off (Settings →
//! Extensions) writes `extensions-off` in the data directory and takes effect at the next start.
//! Chrome shows an extension's action popup from its toolbar, which Rimba does not have, so the
//! popup page is hosted in a small frameless Rimba window instead (see `open_popup`); the
//! extension APIs work in it because it is an ordinary Chrome-style browser view.

use cef::*;
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::path::PathBuf;

use crate::platform::WindowId;

/// Rimba Vault's extension id: fixed by the public key the bundle puts in its manifest
/// (`assets/extensions/rimba-vault.pubkey`), so its data survives a reinstall or a move.
pub const VAULT_ID: &str = "gagabdjcheiaogihddpjjkcgdkhnkegp";
/// Its folder name in the bundle's `extensions/`.
pub const VAULT_DIR: &str = "rimba-vault";

fn extensions_dir() -> PathBuf {
    crate::app::data_dir().join("extensions")
}

/// The bundle's own extensions, next to the binary.
fn builtin_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("extensions")))
}

fn off_file() -> PathBuf {
    crate::app::data_dir().join("extensions-off")
}

/// Rimba Vault takes some 90 MB for as long as Rimba runs. On Windows, where it came later, it is
/// off until the person turns it on; a line `+rimba-vault` in `extensions-off` says that they did.
const VAULT_STARTS_OFF: bool = cfg!(windows);

/// Folder names turned off in Settings → Extensions.
fn turned_off() -> Vec<String> {
    let text = std::fs::read_to_string(off_file()).unwrap_or_default();
    off_in(&text, VAULT_STARTS_OFF)
}

fn off_in(text: &str, vault_starts_off: bool) -> Vec<String> {
    let lines = || text.lines().map(str::trim).filter(|l| !l.is_empty());
    let mut off: Vec<String> = lines()
        .filter(|l| !l.starts_with('+'))
        .map(str::to_string)
        .collect();
    let turned_on = lines().any(|l| l.strip_prefix('+') == Some(VAULT_DIR));
    if vault_starts_off && !turned_on && !off.iter().any(|k| k == VAULT_DIR) {
        off.push(VAULT_DIR.to_string());
    }
    off
}

/// What `extensions-off` holds for these.
fn off_text(off: &[String], vault_starts_off: bool) -> String {
    let mut text: String = off.iter().map(|k| format!("{k}\n")).collect();
    if vault_starts_off && !off.iter().any(|k| k == VAULT_DIR) {
        text.push_str(&format!("+{VAULT_DIR}\n"));
    }
    text
}

/// One installed extension, as Settings lists it.
#[derive(Clone, Debug)]
pub struct Installed {
    /// Its folder name (what `extensions-off` names).
    pub key: String,
    pub name: String,
    pub version: String,
    pub dir: PathBuf,
    pub builtin: bool,
    pub on: bool,
}

fn manifest(dir: &std::path::Path) -> serde_json::Value {
    std::fs::read_to_string(dir.join("manifest.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// A manifest's name; `__MSG_x__` is looked up in its default locale.
fn display_name(dir: &std::path::Path, m: &serde_json::Value) -> String {
    let raw = m["name"].as_str().unwrap_or("").to_string();
    let Some(msg) = raw
        .strip_prefix("__MSG_")
        .and_then(|r| r.strip_suffix("__"))
    else {
        return raw;
    };
    let locale = m["default_locale"].as_str().unwrap_or("en");
    let messages: serde_json::Value =
        std::fs::read_to_string(dir.join("_locales").join(locale).join("messages.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
    messages[msg]["message"]
        .as_str()
        .map(str::to_string)
        .unwrap_or(raw)
}

/// Every extension Rimba knows: built-in first, then the user's, each with its on/off state.
/// A user folder with the same name as a built-in one is left out (the built-in one wins).
pub fn installed() -> Vec<Installed> {
    let off = turned_off();
    let mut out: Vec<Installed> = Vec::new();
    let mut scan = |root: Option<PathBuf>, builtin: bool| {
        let Some(root) = root else { return };
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.join("manifest.json").exists())
                    .collect()
            })
            .unwrap_or_default();
        dirs.sort();
        for dir in dirs {
            let key = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if out.iter().any(|e| e.key == key) {
                continue;
            }
            let m = manifest(&dir);
            out.push(Installed {
                name: if builtin && key == VAULT_DIR {
                    "Rimba Vault".into()
                } else {
                    display_name(&dir, &m)
                },
                version: m["version"].as_str().unwrap_or("").to_string(),
                on: !off.contains(&key),
                key,
                dir,
                builtin,
            });
        }
    };
    scan(builtin_dir(), true);
    scan(Some(extensions_dir()), false);
    out
}

fn extension_dirs() -> Vec<PathBuf> {
    installed()
        .into_iter()
        .filter(|e| e.on)
        .map(|e| e.dir)
        .collect()
}

/// Turn an extension on or off (from the next start).
pub fn set_on(key: &str, on: bool) {
    if !installed().iter().any(|e| e.key == key) {
        return;
    }
    let mut off = turned_off();
    off.retain(|k| k != key);
    if !on {
        off.push(key.to_string());
    }
    let body = off_text(&off, VAULT_STARTS_OFF);
    if let Err(e) = std::fs::write(off_file(), body) {
        eprintln!("[ext] cannot save extensions-off: {e}");
    }
}

/// Whether Rimba Vault is loaded in this run.
pub fn vault_loaded() -> bool {
    LOADED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Set where the command line is made (before CEF starts, on the main thread).
static LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Comma-separated extension directories for `--load-extension`, if any exist.
pub fn load_extension_arg() -> Option<String> {
    let dirs = extension_dirs();
    let builtin = builtin_dir().unwrap_or_default();
    LOADED.store(
        dirs.iter()
            .any(|d| d.starts_with(&builtin) && d.file_name().is_some_and(|n| n == VAULT_DIR)),
        std::sync::atomic::Ordering::Relaxed,
    );
    (!dirs.is_empty()).then(|| {
        dirs.iter()
            .map(|d| {
                if d.starts_with(&builtin) && d.file_name().is_some_and(|n| n == VAULT_DIR) {
                    slim_vault(d).unwrap_or_else(|| d.clone())
                } else {
                    d.clone()
                }
            })
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(",")
    })
}

/// The system language (`id` of `id_ID.UTF-8`), as Chromium picks its own: `LANGUAGE`'s first
/// entry, then `LC_ALL`, `LC_MESSAGES`, `LANG`. None for C / POSIX or unset.
#[cfg(not(windows))]
fn system_language() -> Option<String> {
    ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .map(|v| v.split(':').next().unwrap_or("").to_string())
        .find(|v| !v.is_empty())
        .map(|v| {
            v.split(['_', '.', '@', '-'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
        })
        .filter(|l| !l.is_empty() && l != "c" && l != "posix")
}

/// The person's language in Windows (`id` of `id-ID`).
#[cfg(windows)]
fn system_language() -> Option<String> {
    let mut name = [0u16; 85]; // LOCALE_NAME_MAX_LENGTH
    let n = unsafe {
        windows_sys::Win32::Globalization::GetUserDefaultLocaleName(name.as_mut_ptr(), 85)
    };
    let name = String::from_utf16_lossy(&name[..(n - 1).max(0) as usize]);
    let lang = name.split('-').next().unwrap_or("").to_ascii_lowercase();
    (!lang.is_empty()).then_some(lang)
}

/// Whether a `_locales` folder is kept: English (the manifest's `default_locale`) and every
/// folder of the system language (`pt` keeps `pt_BR` and `pt_PT`).
fn keep_locale(folder: &str, lang: Option<&str>) -> bool {
    let base = folder.split('_').next().unwrap_or("").to_ascii_lowercase();
    base == "en" || lang.is_some_and(|l| l == base)
}

/// Rimba Vault without the languages nobody here reads. Chromium checks an unpacked extension
/// given with `--load-extension` before the profile (and so the window) exists, reading every
/// `_locales/*/messages.json`: Bitwarden's 64 (20 MB) held the first window back by about 420 ms.
/// So Rimba loads a copy (hard links where it can) in `data_dir/extensions-slim/` with English
/// and the system language only, made once per version and language set; older copies are
/// removed by `prune_slim` (the profile owner only). The extension id comes from the manifest's
/// key, not the path, so its data stays.
/// None (load the bundle's folder) when the copy cannot be made.
fn slim_vault(src: &std::path::Path) -> Option<PathBuf> {
    let lang = system_language();
    let version = manifest(src)["version"].as_str().unwrap_or("0").to_string();
    let parent = crate::app::data_dir().join("extensions-slim");
    let name = format!(
        "{VAULT_DIR}-{version}-en-{}",
        lang.as_deref().unwrap_or("en")
    );
    let dest = parent.join(&name);
    let _ = SLIM_IN_USE.set(name.clone());
    if dest.join("manifest.json").is_file() {
        return Some(dest);
    }
    // Per process: a second launch (which hands its URL to the running Rimba) may make one too.
    let tmp = parent.join(format!(".{name}.{}.part", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let made =
        copy_slim(src, &tmp, lang.as_deref(), true).and_then(|()| std::fs::rename(&tmp, &dest));
    if let Err(e) = made {
        eprintln!("[ext] cannot make the slim copy of Rimba Vault: {e}; loading the bundle's");
        let _ = std::fs::remove_dir_all(&tmp);
        return None;
    }
    eprintln!(
        "[ext] Rimba Vault: made a copy with English and {}",
        lang.as_deref().unwrap_or("no other language")
    );
    Some(dest)
}

/// The slim copy this process loads (its folder name), for `prune_slim`.
static SLIM_IN_USE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Remove the slim copies this Rimba does not load. Only from `on_context_initialized`, in the
/// Rimba that owns the profile: a second launch runs `load_extension_arg` too (before it hands its
/// URL over) and must never delete the copy the running Rimba has loaded.
pub fn prune_slim() {
    let Some(keep) = SLIM_IN_USE.get() else {
        return;
    };
    let parent = crate::app::data_dir().join("extensions-slim");
    if let Ok(rd) = std::fs::read_dir(&parent) {
        for e in rd.flatten() {
            if e.file_name() != keep.as_str() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

/// Bitwarden reloads itself when the vault locks (it wipes its memory that way). Chromium turns an
/// extension given with `--load-extension` off at a reload unless the profile is in developer mode
/// (disable reason 1 << 24), and the vault was then gone until the next start.
pub fn allow_reload() {
    if extension_dirs().is_empty() {
        return;
    }
    let Some(c) = request_context_get_global_context() else {
        return eprintln!("[ext] no profile to turn developer mode on in");
    };
    let Some(mut on) = value_create() else { return };
    on.set_bool(1);
    let name = CefString::from("extensions.ui.developer_mode");
    // Not `default()`: that is a null pointer to CEF, which then refuses the call.
    let mut why = CefString::from(" ");
    if c.set_preference(Some(&name), Some(&mut on), Some(&mut why)) != 1 {
        eprintln!(
            "[ext] cannot turn on developer mode ({why}; known {}, may be set {}): a locked vault needs a restart",
            c.has_preference(Some(&name)),
            c.can_set_preference(Some(&name))
        );
    }
}

/// Copy `src` to `dst` (hard links, else copies), leaving out the `_locales` folders
/// `keep_locale` does not keep. `top` is true for the extension's own folder.
fn copy_slim(
    src: &std::path::Path,
    dst: &std::path::Path,
    lang: Option<&str>,
    top: bool,
) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let name = e.file_name();
        let (from, to) = (e.path(), dst.join(&name));
        if e.file_type()?.is_dir() {
            if top && name == "_locales" {
                std::fs::create_dir_all(&to)?;
                for l in std::fs::read_dir(&from)? {
                    let l = l?;
                    if keep_locale(&l.file_name().to_string_lossy(), lang) {
                        copy_slim(&l.path(), &to.join(l.file_name()), lang, false)?;
                    }
                }
            } else {
                copy_slim(&from, &to, lang, false)?;
            }
        } else if std::fs::hard_link(&from, &to).is_err() {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// Chrome derives an unpacked extension's id from its path: SHA-256, first 32 hex digits,
/// each mapped onto `a`..`p`.
fn extension_id(dir: &std::path::Path) -> String {
    // A manifest with a "key" (Rimba Vault's, from the bundle) has the id of that key.
    if dir.file_name().is_some_and(|n| n == VAULT_DIR) && manifest(dir)["key"].is_string() {
        return VAULT_ID.to_string();
    }
    let digest = Sha256::digest(dir.to_string_lossy().as_bytes());
    digest[..16]
        .iter()
        .flat_map(|b| [b >> 4, b & 0x0f])
        .map(|n| (b'a' + n) as char)
        .collect()
}

#[derive(Default)]
struct Popup {
    window: Option<Window>,
    /// It is there to unlock the vault: it closes once that is done.
    unlock: bool,
    /// It took the keyboard back after the start (once).
    retaken: bool,
}

thread_local! {
    static POPUP: RefCell<Popup> = RefCell::new(Popup::default());
}

wrap_window_delegate! {
    struct PopupWindowDelegate {
        view: RefCell<Option<BrowserView>>,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 400, height: 620 }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            window.set_to_fill_layout();
            if let Some(view) = self.view.borrow().as_ref() {
                window.add_child_view(Some(&mut View::from(view)));
            }
            window.set_title(Some(&CefString::from("Rimba Vault")));
            crate::platform::set_window_icon(window);
            POPUP.with(|p| p.borrow_mut().window = Some(window.clone()));
            window.show();
            window.center_window(Some(&Size { width: 400, height: 620 }));
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            POPUP.with(|p| *p.borrow_mut() = Popup::default());
            *self.view.borrow_mut() = None;
        }

        fn on_window_activation_changed(&self, window: Option<&mut Window>, active: i32) {
            // Behaves like a popup bubble: focus leaves, it closes.
            if active == 0 {
                if POPUP.with(|p| p.borrow().unlock) {
                    crate::bridge::post_ui_delayed(80, unlock_left);
                } else if let Some(w) = window {
                    w.close();
                }
            }
        }

        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            match self.view.borrow().as_ref().and_then(|v| v.browser()) {
                Some(b) => b.host().map(|h| h.try_close_browser()).unwrap_or(1),
                None => 1,
            }
        }

        fn is_frameless(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_resize(&self, _window: Option<&mut Window>) -> i32 { 0 }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::CHROME }
    }
}

/// The key in the address of the window Bitwarden opens to have the vault unlocked.
const UNLOCK_ACTION: &str = "singleActionPopout=auth_unlockExtension";

/// The unlock window lost the keyboard. To another application: it stays (a password may be
/// copied there). To Rimba's own window: it closes, like any popup, but not while Rimba is still
/// starting (the first page takes the focus when it loads).
fn unlock_left() {
    let Some(w) = POPUP.with(|p| p.borrow().window.clone()) else {
        return;
    };
    let now = crate::platform::own_active_xid();
    if now == 0 || now == w.xid() {
        return;
    }
    let starting = STARTING
        .with(|s| s.get())
        .is_some_and(|t| t.elapsed() < START);
    if starting && !POPUP.with(|p| std::mem::replace(&mut p.borrow_mut().retaken, true)) {
        w.activate();
    } else {
        w.close();
    }
}

/// How long after the unlock window came up at the start Rimba counts as still starting.
const START: std::time::Duration = std::time::Duration::from_secs(3);
/// Bitwarden gets this long to finish an unlock before its window goes.
const UNLOCKED_MS: i64 = 500;

thread_local! {
    /// When the unlock window came up at the start.
    static STARTING: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
    static WAS_LOCKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The vault's state was read once in this run.
    static STATE_SEEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The vault's state is known, or changed. The first time in a run: a locked vault asks for the
/// password. Unlocked: the window that asked goes.
fn follow_lock(signed_in: bool, locked: bool) {
    let first = !STATE_SEEN.with(|s| s.replace(true));
    let was = WAS_LOCKED.with(|w| w.replace(locked));
    if signed_in && locked && !was && !first {
        check_helper_soon();
    }
    if first && signed_in && locked {
        STARTING.with(|s| s.set(Some(std::time::Instant::now())));
        crate::bridge::post_ui(open_unlock);
    }
    if signed_in && !locked && POPUP.with(|p| p.borrow().unlock) {
        crate::bridge::post_ui_delayed(UNLOCKED_MS, || {
            let w = POPUP.with(|p| {
                let p = p.borrow();
                p.unlock.then(|| p.window.clone()).flatten()
            });
            if let Some(w) = w {
                w.close();
            }
        });
    }
}

/// Bitwarden's unlock screen in the popup window: at the start, and when Bitwarden asks for it (a
/// locked vault's suggestion in a page). It closes when the vault is unlocked.
fn open_unlock() {
    if WINDOWS_CLOSED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Some(w) = POPUP.with(|p| p.borrow().window.clone()) {
        return w.activate();
    }
    let url =
        format!("chrome-extension://{VAULT_ID}/popup/index.html?uilocation=popout&{UNLOCK_ACTION}");
    eprintln!("[ext] asking to unlock Rimba Vault");
    // No page to act on: its address stays as Bitwarden knows it.
    let mut client = PopupPageClient::new(String::new(), String::new());
    let Some(view) = crate::views::create_view_with(&url, &mut client) else {
        return;
    };
    POPUP.with(|p| p.borrow_mut().unlock = true);
    let mut delegate = PopupWindowDelegate::new(RefCell::new(Some(view)));
    window_create_top_level(Some(&mut delegate));
}

/// The popup window's X window, or 0.
pub fn popup_xid() -> u64 {
    POPUP.with(|p| p.borrow().window.as_ref().map_or(0, |w| w.xid()))
}

/// Open the first loaded extension's action popup in its own frameless window.
pub fn open_popup() {
    if POPUP.with(|p| p.borrow().window.is_some()) {
        return;
    }
    // Rimba Vault's popup (the address bar's key); another extension's only when it is alone.
    let dirs = extension_dirs();
    let vault = dirs
        .iter()
        .find(|d| d.file_name().is_some_and(|n| n == VAULT_DIR))
        .cloned();
    let Some(dir) = vault.or_else(|| dirs.into_iter().next()) else {
        eprintln!("[ext] no extension in {}", extensions_dir().display());
        return;
    };
    let manifest: serde_json::Value = std::fs::read_to_string(dir.join("manifest.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let popup = manifest["action"]["default_popup"]
        .as_str()
        .unwrap_or("popup/index.html");
    let route = take_popup_route();
    let url = format!(
        "chrome-extension://{}/{popup}?uilocation=popout{}",
        extension_id(&dir),
        if route.is_empty() {
            String::new()
        } else {
            format!("#/{route}")
        }
    );
    eprintln!("[ext] opening popup {url}");
    // The popup acts on the page shown now (fill, add a login for it).
    let (page_url, page_title) = crate::tabs::shown_page()
        .map(|(_, u, t, _)| (u, t))
        .unwrap_or_default();
    let mut client = PopupPageClient::new(page_url, page_title);
    let Some(view) = crate::views::create_view_with(&url, &mut client) else {
        return;
    };
    let mut delegate = PopupWindowDelegate::new(RefCell::new(Some(view)));
    window_create_top_level(Some(&mut delegate));
}

// The popup in its own window has no tab of its own to act on; Chrome's toolbar would open it
// for the page's tab. Bitwarden's popup takes that tab from `senderTabId` in its address, so
// once it has loaded it asks `chrome.tabs` which tab is the page Rimba shows (by address, then
// title) and reloads with that id. Rimba's pages are tabs to the extension (each in a window of
// its own, all active), so the address is what tells them apart.
wrap_load_handler! {
    struct PopupPageLoad {
        url: String,
        title: String,
    }

    impl LoadHandler {
        fn on_load_end(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _status: i32) {
            let Some(f) = frame else { return };
            if f.is_main() != 1 || self.url.is_empty() {
                return;
            }
            let lit = |s: &str| serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into());
            let code = format!(
                "(()=>{{if(new URLSearchParams(location.search).has('senderTabId')||!chrome.tabs)return;\
const u={},ti={};chrome.tabs.query({{}},ts=>{{const c=ts.filter(x=>x.url===u);\
const t=c.find(x=>x.title===ti)||c[0];if(t)location.replace(location.pathname+\
'?uilocation=popout&senderTabId='+t.id+location.hash);}});}})()",
                lit(&self.url),
                lit(&self.title)
            );
            f.execute_java_script(Some(&CefString::from(code.as_str())), None, 0);
        }
    }
}

wrap_life_span_handler! {
    struct PopupPageLife;

    impl LifeSpanHandler {
        fn on_after_created(&self, _browser: Option<&mut Browser>) {
            guest_opened();
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            guest_closed("the popup");
        }
    }
}

wrap_client! {
    struct PopupPageClient {
        url: String,
        title: String,
    }

    impl Client {
        fn load_handler(&self) -> Option<LoadHandler> {
            Some(PopupPageLoad::new(self.url.clone(), self.title.clone()))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(PopupPageLife::new())
        }
    }
}

/// The client of a browser window Chrome opened by itself (see `app.rs`, `default_client`).
pub fn chrome_window_client() -> Client {
    ChromeWindowClient::new()
}

wrap_life_span_handler! {
    struct ChromeWindowLife;

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(b) = browser else { return };
            // Off the screen at once: its page is taken over below.
            if let Some(h) = b.host() {
                let xid = h.xid();
                if xid != 0 {
                    crate::xsurface::unmap(xid);
                }
            }
            guest_opened();
            eprintln!("[ext] a Chrome window was opened: its page becomes a Rimba tab");
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            guest_closed("a Chrome window");
        }
    }
}

wrap_request_handler! {
    struct ChromeWindowRequests;

    impl RequestHandler {
        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: i32,
            _is_redirect: i32,
        ) -> i32 {
            let (Some(b), Some(f), Some(r)) = (browser, frame, request) else { return 0 };
            if f.is_main() != 1 {
                return 0;
            }
            let url = CefString::from(&r.url()).to_string();
            let host = b.host();
            crate::bridge::post_ui(move || {
                // Bitwarden's first-run page is onboarding for its own extension: Rimba Vault
                // is introduced in Settings instead, so it is not opened.
                let onboarding = url.starts_with("https://bitwarden.com/browser-start");
                let unlock = url.starts_with(&format!("chrome-extension://{VAULT_ID}/"))
                    && url.contains(UNLOCK_ACTION);
                if unlock {
                    open_unlock();
                } else if !onboarding && (crate::tabs::linkable(&url) || url.starts_with("chrome-extension://")) {
                    crate::tabs::open(&url, true, None);
                }
                if let Some(h) = host {
                    h.close_browser(1);
                }
            });
            // Nothing loads in the Chrome window.
            1
        }
    }
}

wrap_client! {
    struct ChromeWindowClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(ChromeWindowLife::new())
        }
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(ChromeWindowRequests::new())
        }
    }
}

// ------------------------------------------------------------------ Rimba Vault from Settings

// Settings → Rimba Vault reads and changes the vault through a hidden page of the extension
// itself: its empty side-panel page (`sidepanel-disabled.html`, no scripts of its own) has the
// extension's APIs. It lives in a window that is never shown, made when Settings asks and closed
// with Settings. Answers come back as console messages (`MSG_VAULT` + JSON), which a page cannot
// send in the extension's name: only the extension's own page is listened to.

/// Prefix of the helper page's answers.
const MSG_VAULT: &str = "__rimba:vault:";

/// Bitwarden 2026.11.0's storage keys (chrome.storage.local), checked against the pinned build.
const KEY_ACTIVE: &str = "global_account_activeAccountId";
const KEY_ACCOUNTS: &str = "global_account_accounts";
const KEY_INLINE: &str = "global_autofillSettingsLocal_inlineMenuVisibility";

/// Bitwarden stores every value in `chrome.storage.local` wrapped as
/// `{"__json__":true,"value":"<JSON text>"}`: these JS helpers read (`U`) and wrap (`W`) one.
const JS_WRAP: &str = "const U=v=>(v&&v.__json__)?JSON.parse(v.value):v;const W=v=>({__json__:true,value:JSON.stringify(v)});";

#[derive(Default)]
struct Helper {
    /// The helper page was asked for (its browser comes in `on_after_created`).
    made: bool,
    window: Option<Window>,
    browser: Option<Browser>,
    loaded: bool,
    queue: Vec<String>,
}

thread_local! {
    static HELPER: RefCell<Helper> = RefCell::new(Helper::default());
}

/// The vault's own pages (the helper, its popup, a Chrome window on its way to a tab) that are open.
/// The engine must not stop before they have closed (`tabs::finish_quit`).
static GUESTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn guests() -> usize {
    GUESTS.load(std::sync::atomic::Ordering::Relaxed)
}

fn guest_opened() {
    GUESTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn guest_closed(what: &str) {
    let left = GUESTS.fetch_sub(1, std::sync::atomic::Ordering::Relaxed) - 1;
    if WINDOWS_CLOSED.load(std::sync::atomic::Ordering::Relaxed) {
        eprintln!("[vault] {what} closed, {left} left");
        if left == 0 {
            crate::bridge::post_ui(crate::tabs::guests_gone);
        }
    }
}

/// Rimba is quitting: the helper page is not made again.
static WINDOWS_CLOSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Run `code` in the helper page (made first if needed; queued until it has loaded).
fn in_vault(code: String) {
    if !vault_loaded() || WINDOWS_CLOSED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    // Each snippet in its own block: the page keeps top-level `const`s between snippets, so a
    // second snippet declaring the same helper would fail.
    let code = format!("{{\n{code}\n}}");
    let ready = HELPER.with(|h| {
        let h = h.borrow();
        h.loaded.then(|| h.browser.clone()).flatten()
    });
    if let Some(b) = ready {
        if let Some(f) = b.main_frame() {
            f.execute_java_script(Some(&CefString::from(code.as_str())), None, 0);
        }
        return;
    }
    let make = HELPER.with(|h| {
        let mut h = h.borrow_mut();
        h.queue.push(code);
        !h.made
    });
    if make {
        let url = format!("chrome-extension://{VAULT_ID}/sidepanel-disabled.html");
        let mut client = HelperClient::new();
        // A hidden child of Rimba's window (not a window of its own: a never-shown top-level
        // window could not be closed, and the engine waited for it at quit).
        if crate::views::create_hidden_child(&url, &mut client) {
            HELPER.with(|h| h.borrow_mut().made = true);
        }
    }
}

/// Rimba quits: the vault's popup window and the hidden helper window go too (the engine waits
/// for every window before it ends, and these are not tabs or panels).
pub fn close_windows() {
    // Nothing makes the helper again after this (a late `vault_watch` would hold the quit).
    WINDOWS_CLOSED.store(true, std::sync::atomic::Ordering::Relaxed);
    close_helper();
    let popup = POPUP.with(|p| p.borrow_mut().window.take());
    if let Some(w) = popup {
        w.close();
    }
}

/// Rimba quits: the helper goes (`close_windows`).
pub fn close_helper() {
    let h = HELPER.with(|h| std::mem::take(&mut *h.borrow_mut()));
    // Its window was never shown: closing only the window leaves the page's browser open (and
    // the engine then waits for it at quit). Close the browser itself first, then the window.
    if let Some(host) = h.browser.and_then(|b| b.host()) {
        host.close_browser(1);
    }
    if let Some(w) = h.window {
        w.close();
    }
}

/// `vault.state`: what Settings shows: signed out, locked or unlocked, the account, fill
/// suggestions. Bitwarden 2026.11.0 counts a vault unlocked while the user key is in its memory
/// state (`UserKeyDefinition` crypto/memory "userKey", cleared on lock and logout). In MV3 its
/// memory state is `chrome.storage.session` itself, so the key is there as
/// `user_<id>_crypto_userKey` (gone at lock and when the browser quits). Only the large-object
/// memory states go to `chrome.storage.local` encrypted, as `session_user_...`; the user key is
/// not one of them. Present: unlocked.
fn state_code() -> String {
    format!(
        "{JS_WRAP}chrome.storage.local.get([{KEY_ACTIVE:?},{KEY_ACCOUNTS:?},{KEY_INLINE:?}],s=>{{\
const id=U(s[{KEY_ACTIVE:?}]);const a=(U(s[{KEY_ACCOUNTS:?}])||{{}})[id]||null;\
const iv=U(s[{KEY_INLINE:?}]);const fill=iv===undefined||iv===null?true:iv!==0;\
const say=o=>console.debug({MSG_VAULT:?}+JSON.stringify(o));\
if(!(id&&a))return say({{signedIn:false,email:'',fill,locked:false}});\
const uk='user_'+id+'_crypto_userKey';\
chrome.storage.session.get(uk,k=>say({{signedIn:true,email:a.email||'',fill,locked:!k[uk]}}));}})"
    )
}

pub fn vault_state() {
    in_vault(state_code());
}

/// Read the state now, then again whenever Bitwarden locks or unlocks, signs in or out (the
/// keys `state_code` reads change; a short debounce folds a burst of writes into one read, but a
/// key that goes is a lock, told at once: Bitwarden reloads itself right after it).
/// The listener is added once per helper page; no timer runs between changes. Each answer
/// also goes to the sidebar as `vault.lock` (the address bar's key wears a small padlock).
fn watch_code() -> String {
    let state = state_code();
    format!(
        "{state}\nif(!window.__rimbaVaultWatch){{window.__rimbaVaultWatch=1;let t=0;\
chrome.storage.onChanged.addListener((c,area)=>{{\
if(!Object.keys(c).some(k=>area==='session'?k.startsWith('user_')&&k.endsWith('_crypto_userKey'):\
area==='local'&&(k==={KEY_ACTIVE:?}||k==={KEY_ACCOUNTS:?})))return;\
clearTimeout(t);t=setTimeout(()=>{{{state}}},Object.values(c).some(x=>x.newValue===undefined)?0:150);}});}}"
    )
}

/// Keep the address bar's key in step with the vault's lock: the helper page stays open while
/// Rimba runs (from the sidebar's first load until quit) and reports every lock and unlock.
pub fn vault_watch() {
    in_vault(watch_code());
}

thread_local! {
    /// Counts the helper's answers to `check_helper`.
    static ALIVE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The vault locked: Bitwarden reloads itself (it wipes its memory that way) and the helper page
/// goes with it, with no word from CEF. Ask it a few times over the next while; no answer: it is
/// made again.
fn check_helper_soon() {
    for ms in [2500, 8000, 20000] {
        crate::bridge::post_ui_delayed(ms, || {
            let before = ALIVE.with(|a| a.get());
            in_vault(format!(
                "console.debug({MSG_VAULT:?}+JSON.stringify({{alive:true}}))"
            ));
            crate::bridge::post_ui_delayed(1000, move || {
                if ALIVE.with(|a| a.get()) == before {
                    eprintln!("[vault] the helper page is gone: making it again");
                    close_helper();
                    vault_watch();
                }
            });
        });
    }
}

/// A sidebar that loads again gets the state from `vault_watch` (`views::sidebar_ready`).
fn emit_lock(locked: bool) {
    let msg = crate::messages::VaultLock { locked };
    crate::views::emit_sidebar("vault.lock", &crate::messages::to_json(&msg));
}

/// `vault.lock`: lock the vault now (Bitwarden's own "lock all"), then read the state again so
/// Settings shows what really happened.
pub fn vault_lock() {
    in_vault(format!(
        "chrome.runtime.sendMessage({{command:'lockAll',source:'manual'}}).catch(()=>{{}})\
.finally(()=>setTimeout(()=>{{{}}},800))",
        state_code()
    ));
    check_helper_soon();
}

/// Point Rimba Vault at a server: `Some(base)` is the local one (Bitwarden's "self-hosted"),
/// `None` Bitwarden's cloud. Bitwarden 2026.11.0 keeps it in `global_environment_environment`
/// (`setEnvironment`) and follows a change to it at once (its storage service watches
/// `chrome.storage.onChanged`; its login screen then reads "Accessing: self-hosted"). No reload:
/// `chrome.runtime.reload()` unloads an extension loaded with `--load-extension` until the next
/// start. Your account on the other server is not touched: you sign in again on this one.
pub fn vault_point(base: Option<String>) {
    let env = match &base {
        Some(b) => serde_json::json!({ "region": "Self-hosted", "urls": {
            "base": b, "api": null, "identity": null, "webVault": null, "icons": null,
            "notifications": null, "events": null, "keyConnector": null, "send": null } }),
        None => serde_json::json!({ "region": "US", "urls": null }),
    };
    eprintln!(
        "[vault] pointing Rimba Vault at {}",
        base.as_deref().unwrap_or("Bitwarden's cloud")
    );
    in_vault(format!(
        "{JS_WRAP}chrome.storage.local.set({{'global_environment_environment':W({env})}},()=>{{\
console.debug({MSG_VAULT:?}+JSON.stringify({{pointed:true}}));}})"
    ));
}

/// `vault.fill`: Bitwarden's fill suggestions in pages on (shown when a login field is
/// focused) or off.
pub fn vault_fill(on: bool) {
    let v = if on { 2 } else { 0 };
    in_vault(format!(
        "{JS_WRAP}chrome.storage.local.set({{{KEY_INLINE:?}:W({v})}},()=>console.debug({MSG_VAULT:?}+JSON.stringify({{fill:{on}}})))"
    ));
}

/// The vault popup at one of its views (`generator`, `vault`), for the page shown.
pub fn open_popup_at(view: &str) {
    POPUP_ROUTE.with(|r| *r.borrow_mut() = view.to_string());
    open_popup();
}

thread_local! {
    /// The view the next popup opens at (empty: its own start).
    static POPUP_ROUTE: RefCell<String> = const { RefCell::new(String::new()) };
}

fn take_popup_route() -> String {
    POPUP_ROUTE.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

wrap_life_span_handler! {
    struct HelperLife;

    impl LifeSpanHandler {

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                guest_opened();
                HELPER.with(|h| h.borrow_mut().browser = Some(b.clone()));
                crate::tabs::keep_focus_from(b.host().map_or(0, |h| h.xid()));
            }
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            guest_closed("the helper page");
        }
    }
}

wrap_load_handler! {
    struct HelperLoad;

    impl LoadHandler {
        fn on_load_end(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _status: i32) {
            let Some(f) = frame else { return };
            if f.is_main() != 1 {
                return;
            }
            let queue = HELPER.with(|h| {
                let mut h = h.borrow_mut();
                h.loaded = true;
                std::mem::take(&mut h.queue)
            });
            for code in queue {
                f.execute_java_script(Some(&CefString::from(code.as_str())), None, 0);
            }
        }
    }
}

wrap_display_handler! {
    struct HelperDisplay;

    impl DisplayHandler {
        fn on_console_message(
            &self,
            browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: i32,
        ) -> i32 {
            let Some(text) = message.map(|m| m.to_string()) else { return 0 };
            let Some(json) = text.strip_prefix(MSG_VAULT) else { return 0 };
            // Only the helper page speaks for the vault.
            let ours = browser.and_then(|b| b.main_frame()).is_some_and(|f| {
                CefString::from(&f.url())
                    .to_string()
                    .starts_with(&format!("chrome-extension://{VAULT_ID}/"))
            });
            if !ours {
                return 1;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return 1 };
            if v["alive"].as_bool() == Some(true) {
                ALIVE.with(|a| a.set(a.get().wrapping_add(1)));
                return 1;
            }
            if v["pointed"].as_bool() == Some(true) {
                eprintln!("[vault] Rimba Vault now uses the chosen server");
                return 1;
            }
            let state = crate::messages::VaultState {
                signed_in: v["signedIn"].as_bool(),
                email: v["email"].as_str().map(|e| e.chars().take(320).collect()),
                fill: v["fill"].as_bool(),
                locked: v["locked"].as_bool(),
            };
            // A full state read (not an action's partial answer): the sidebar's key follows it.
            if let (Some(signed_in), Some(locked)) = (state.signed_in, state.locked) {
                emit_lock(signed_in && locked);
                follow_lock(signed_in, locked);
            }
            crate::views::emit_settings("vault.state", &crate::messages::to_json(&state));
            1
        }
    }
}

wrap_client! {
    struct HelperClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(HelperLife::new()) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(HelperLoad::new()) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(HelperDisplay::new()) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(HelperRequests::new()) }
    }
}

/// How long after the helper's page process died it is made again (Bitwarden's extension
/// process starts again with its service worker).
const HELPER_RESTART_MS: i64 = 2000;

wrap_request_handler! {
    struct HelperRequests;

    impl RequestHandler {
        // The helper's page process died (it is Bitwarden's extension process): its lock
        // listener is gone with it. Close what is left and make it again, listening again, so
        // the address bar's key does not keep a stale state.
        fn on_render_process_terminated(
            &self,
            _browser: Option<&mut Browser>,
            _status: TerminationStatus,
            _error_code: std::os::raw::c_int,
            _error_string: Option<&CefString>,
        ) {
            eprintln!("[vault] the helper page's process ended: making it again");
            crate::bridge::post_ui(|| {
                close_helper();
                crate::bridge::post_ui_delayed(HELPER_RESTART_MS, vault_watch);
            });
        }
    }
}

#[cfg(test)]
mod slim_tests {
    use super::keep_locale;

    #[test]
    fn keeps_english_and_the_system_language() {
        assert!(keep_locale("en", Some("id")));
        assert!(keep_locale("en_GB", Some("id")));
        assert!(keep_locale("id", Some("id")));
        assert!(keep_locale("pt_BR", Some("pt")));
        assert!(keep_locale("pt_PT", Some("pt")));
        assert!(!keep_locale("de", Some("id")));
        assert!(!keep_locale("de", None));
        assert!(keep_locale("en", None));
    }
}

#[cfg(test)]
mod off_tests {
    use super::{VAULT_DIR, off_in, off_text};

    #[test]
    fn the_vault_starts_off_where_it_should_and_stays_as_it_was_put() {
        let v = VAULT_DIR.to_string();
        let off = std::slice::from_ref(&v);
        assert_eq!(off_in("", true), off);
        assert!(off_in("", false).is_empty());
        // Turned on, then another one off, then the vault off again.
        assert!(off_in(&off_text(&[], true), true).is_empty());
        assert_eq!(off_in(&off_text(&["other".into()], true), true), ["other"]);
        assert_eq!(off_in(&off_text(off, true), true), off);
        // Where it starts on, the file is as it always was.
        assert_eq!(off_text(off, false), format!("{v}\n"));
        assert_eq!(off_text(&[], false), "");
    }
}
