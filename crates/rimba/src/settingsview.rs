//! Settings: a trusted overlay window (route `#settings`) laid over the shown tab's page, built
//! the way the Box is: created hidden at start, shown on demand (Ctrl+, the sidebar's gear, or
//! "Open settings" in the command bar), outside the tab list, the session and the taskbar. Esc,
//! Ctrl+W or Ctrl+, leave it, and it closes by itself when another tab is shown.
//!
//! The values live in the database (`rimba-store`, `settings.rs`) and in `STATE` here, which
//! any thread may read (the scheme handler paints the theme into each page it serves; the ad
//! blocker asks `adblock_skips` for every request). A change is checked, saved, stored in
//! `STATE`, applied and sent to every view of Rimba as `settings.changed`.
//!
//! Only Rimba's own views reach `settings.*` (the scheme handler checks the calling browser).
//! Values are checked here and in the store; nothing the page sends becomes a path or a command.

use std::sync::Mutex;

use crate::import::{self, Browser};
use crate::messages::{
    self, Empty, EngineInfo, ImportBrowser, ImportProfile, ImportScan, SettingsNote, SettingsState,
};
use crate::{bridge, tabs, toast, views};
use cef::*;

/// `(id, name, address that a search is appended to)`. The ids are the store's `ENGINES`.
pub const ENGINES: [(&str, &str, &str); 4] = [
    ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q="),
    ("google", "Google", "https://www.google.com/search?q="),
    (
        "brave",
        "Brave Search",
        "https://search.brave.com/search?q=",
    ),
    (
        "startpage",
        "Startpage",
        "https://www.startpage.com/do/search?q=",
    ),
];

#[derive(Clone)]
struct State {
    theme: String,
    palette: String,
    switcher: String,
    vault_storage: String,
    search: String,
    adblock: bool,
    fav_in_bar: bool,
    sleep_min: u32,
    allow: Vec<String>,
    reveal: String,
    start_pinned: bool,
    shelf_count: u32,
    throw_to: u32,
    list_easylist: bool,
    list_easyprivacy: bool,
    list_fanboy: bool,
    cosmetic: bool,
    predict: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    theme: String::new(),
    palette: String::new(),
    switcher: String::new(),
    vault_storage: String::new(),
    search: String::new(),
    adblock: true,
    fav_in_bar: true,
    sleep_min: 15,
    allow: Vec::new(),
    reveal: String::new(),
    start_pinned: false,
    shelf_count: 6,
    throw_to: 0,
    list_easylist: true,
    list_easyprivacy: true,
    list_fanboy: true,
    cosmetic: true,
    predict: true,
});

fn state() -> State {
    let mut s = STATE.lock().unwrap().clone();
    // Before `load` (and without a database) the defaults apply.
    if s.theme.is_empty() {
        s.theme = "system".into();
    }
    if s.vault_storage.is_empty() {
        s.vault_storage = "cloud".into();
    }
    if s.palette.is_empty() {
        s.palette = "green".into();
    }
    if s.switcher.is_empty() {
        s.switcher = "preview".into();
    }
    if s.search.is_empty() {
        s.search = "duckduckgo".into();
    }
    if s.reveal.is_empty() {
        s.reveal = "instant".into();
    }
    s
}

/// Read the settings from the database (once the store is open).
pub fn load() {
    let Some((all, allow)) = tabs::with_store(|s| {
        (
            s.settings_all().unwrap_or_default(),
            s.allow_list().unwrap_or_default(),
        )
    }) else {
        return;
    };
    let mut st = STATE.lock().unwrap();
    for (k, v) in all {
        match k.as_str() {
            "theme" => st.theme = v,
            "palette" => st.palette = v,
            "switcher" => st.switcher = v,
            "vault_storage" => st.vault_storage = v,
            "search" => st.search = v,
            "adblock" => st.adblock = v == "1",
            "fav_in_bar" => st.fav_in_bar = v == "1",
            "sleep_min" => st.sleep_min = v.parse().unwrap_or(15),
            "reveal" => st.reveal = v,
            "start_pinned" => st.start_pinned = v == "1",
            "shelf_count" => st.shelf_count = v.parse().unwrap_or(6),
            "throw_to" => st.throw_to = v.parse().unwrap_or(0),
            "list_easylist" => st.list_easylist = v == "1",
            "list_easyprivacy" => st.list_easyprivacy = v == "1",
            "list_fanboy" => st.list_fanboy = v == "1",
            "cosmetic" => st.cosmetic = v == "1",
            "predict" => st.predict = v == "1",
            _ => {}
        }
    }
    st.allow = allow;
    drop(st);
    load_blocked();
    let st = STATE.lock().unwrap();
    eprintln!(
        "[settings] theme={} search={} adblock={} fav_in_bar={} sleep_min={} allow={}",
        st.theme,
        st.search,
        st.adblock,
        st.fav_in_bar,
        st.sleep_min,
        st.allow.len()
    );
}

pub fn theme() -> String {
    state().theme
}

/// `green` or `mono`.
pub fn palette() -> String {
    state().palette
}

/// Rimba Vault keeps the vault on this PC (Local) rather than Bitwarden's cloud.
pub fn vault_local() -> bool {
    state().vault_storage == "local"
}

/// Storage changed: start or stop the local server and point Rimba Vault at it or at the cloud.
fn apply_vault_storage(local: bool) {
    if local {
        // A first account may sign up for the next 15 minutes (nothing once one exists).
        crate::vault_server::open_signup_window();
        crate::extensions::vault_point(crate::vault_server::base_url());
    } else {
        crate::extensions::vault_point(None);
        crate::vault_server::stop();
    }
}

/// The Ctrl+Tab list shows pictures of the pages (not only their names).
pub fn switcher_previews() -> bool {
    STATE.lock().unwrap().switcher != "simple"
}

/// Minutes a tab may stay in the background before it sleeps (0: never).
pub fn sleep_min() -> u32 {
    STATE.lock().unwrap().sleep_min
}

/// Milliseconds the pointer rests at the left edge before the sidebar opens.
pub fn reveal_ms() -> u64 {
    match state().reveal.as_str() {
        "short" => 250,
        "relaxed" => 600,
        _ => 0,
    }
}

pub fn start_pinned() -> bool {
    STATE.lock().unwrap().start_pinned
}

/// How many saves the Shelf shows: 6 or 9.
pub fn shelf_count() -> u32 {
    STATE.lock().unwrap().shelf_count.clamp(6, 9)
}

/// The collection new saves go to: None is Unsorted (also when the chosen one is gone).
pub fn throw_to() -> Option<i64> {
    let id = STATE.lock().unwrap().throw_to;
    if id == 0 {
        return None;
    }
    tabs::with_store(|s| s.collections().ok())
        .flatten()
        .and_then(|v| v.into_iter().find(|c| c.id == id as i64).map(|c| c.id))
}

/// Is the filter list in this file (`easylist.txt`, `easyprivacy.txt`, `fanboy-annoyance.txt`)
/// switched on? A list the
/// settings do not know is always on.
pub fn list_on(path: &std::path::Path) -> bool {
    let st = STATE.lock().unwrap();
    match path.file_stem().and_then(|s| s.to_str()) {
        Some("easylist") => st.list_easylist,
        Some("easyprivacy") => st.list_easyprivacy,
        Some("fanboy-annoyance") => st.list_fanboy,
        _ => true,
    }
}

/// Hide ad boxes on pages (cosmetic filtering): on, and ad blocking on.
pub fn cosmetic() -> bool {
    let st = STATE.lock().unwrap();
    st.cosmetic && st.adblock
}

/// Open the command bar's likely site early (prediction).
pub fn predict() -> bool {
    STATE.lock().unwrap().predict
}

pub fn fav_in_bar() -> bool {
    state().fav_in_bar
}

pub fn engine_name() -> String {
    let id = state().search;
    ENGINES
        .iter()
        .find(|e| e.0 == id)
        .map_or("DuckDuckGo", |e| e.1)
        .to_string()
}

/// The address of a search for `encoded` (already percent-encoded) with the chosen engine.
pub fn search_url(encoded: &str) -> String {
    let id = state().search;
    let base = ENGINES
        .iter()
        .find(|e| e.0 == id)
        .map_or(ENGINES[0].2, |e| e.2);
    format!("{base}{encoded}")
}

// ------------------------------------------------------------------ blocked today

/// `(day, count)`: requests blocked today (days since 1970, UTC), kept in the interface state
/// and written at most once a minute.
static BLOCKED: Mutex<(u64, u32)> = Mutex::new((0, 0));
static BLOCKED_SAVED: Mutex<Option<std::time::Instant>> = Mutex::new(None);

fn today() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0)
}

fn load_blocked() {
    let saved = tabs::with_store(|s| s.get_state("blocked_today")).flatten();
    if let Some((d, n)) = saved.as_deref().and_then(|v| v.split_once(':')) {
        if let (Ok(d), Ok(n)) = (d.parse::<u64>(), n.parse::<u32>()) {
            if d == today() {
                *BLOCKED.lock().unwrap() = (d, n);
            }
        }
    }
}

/// A request was blocked: count it for today.
pub fn blocked_one() {
    let (day, n) = {
        let mut b = BLOCKED.lock().unwrap();
        let t = today();
        if b.0 != t {
            *b = (t, 0);
        }
        b.1 += 1;
        *b
    };
    let mut last = BLOCKED_SAVED.lock().unwrap();
    if last.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(60)) {
        *last = Some(std::time::Instant::now());
        // Called on CEF's IO thread, where there is no store: save on the UI thread.
        crate::bridge::post_ui(move || {
            let _ = tabs::with_store(|s| s.set_state("blocked_today", &format!("{day}:{n}")));
        });
    }
}

pub fn blocked_today() -> u32 {
    let b = BLOCKED.lock().unwrap();
    if b.0 == today() { b.1 } else { 0 }
}

/// True when a request from a page at `page_url` is not to be checked: blocking is off, or the
/// page's site (or a site above it, `example.com` for `news.example.com`) is in the list.
pub fn adblock_skips(page_url: &str) -> bool {
    let st = STATE.lock().unwrap();
    if !st.adblock {
        return true;
    }
    if st.allow.is_empty() {
        return false;
    }
    let host = rimba_store::host_of(page_url);
    host_allowed(&st.allow, &host)
}

fn host_allowed(allow: &[String], host: &str) -> bool {
    !host.is_empty()
        && allow
            .iter()
            .any(|a| host == a || host.ends_with(&format!(".{a}")))
}

fn current_site() -> String {
    tabs::active_url()
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
        .map(|u| rimba_store::host_of(&u))
        .unwrap_or_default()
}

pub fn state_json() -> String {
    let st = state();
    messages::to_json(&SettingsState {
        theme: st.theme,
        palette: st.palette,
        switcher: st.switcher,
        vault_storage: st.vault_storage,
        vault_local_available: crate::vault_server::available(),
        vault_local_running: crate::vault_server::running(),
        vault_local_users: crate::vault_server::users() as u32,
        vault_signup_open: crate::vault_server::signups_open(),
        vault_backup_days: crate::vault_server::backup_age_days().map_or(-1, |d| d as i64),
        search: st.search,
        adblock: st.adblock,
        fav_in_bar: st.fav_in_bar,
        sleep_min: st.sleep_min,
        allow: st.allow,
        engines: ENGINES
            .iter()
            .map(|e| EngineInfo {
                id: e.0.into(),
                name: e.1.into(),
            })
            .collect(),
        site: current_site(),
        reveal: st.reveal,
        start_pinned: st.start_pinned,
        shelf_count: st.shelf_count,
        throw_to: throw_to().unwrap_or(0) as u32,
        shelf_collapsed: crate::box_store::shelf_collapsed(),
        list_easylist: st.list_easylist,
        list_easyprivacy: st.list_easyprivacy,
        list_fanboy: st.list_fanboy,
        cosmetic: st.cosmetic,
        predict: st.predict,
        blocked_today: blocked_today(),
        collections: crate::box_store::collection_infos(),
        vault: crate::extensions::vault_loaded(),
        extensions: crate::extensions::installed()
            .into_iter()
            .map(|e| messages::ExtensionInfo {
                key: e.key,
                name: e.name,
                version: e.version,
                builtin: e.builtin,
                on: e.on,
            })
            .collect(),
    })
}

/// Send every setting to every view of Rimba.
fn emit_all() {
    views::emit_overlays("settings.changed", &state_json());
}

/// The Box or the Shelf changed something the Settings page shows.
pub fn emit_state() {
    emit_all();
}

/// `settings.get`: the Settings page asks for the values.
pub fn get() {
    views::emit_settings("settings.changed", &state_json());
}

fn db<R>(
    what: &str,
    f: impl FnOnce(&rimba_store::Store) -> Result<R, rimba_store::Error>,
) -> Option<R> {
    match tabs::with_store(f) {
        Some(Ok(v)) => Some(v),
        Some(Err(e)) => {
            eprintln!("[settings] cannot {what}: {e}");
            None
        }
        None => {
            eprintln!("[settings] cannot {what}: no database");
            None
        }
    }
}

/// `settings.set`: one value, checked, saved and applied at once.
pub fn set(key: &str, value: &str) {
    // The Shelf's collapsed state is the Shelf's own (it is remembered with the interface state).
    if key == "shelf_collapsed" {
        return crate::box_store::set_shelf_collapsed(value == "1");
    }
    if !rimba_store::setting_valid(key, value) {
        return eprintln!("[settings] refused {key}={value:?}");
    }
    if db("save the setting", |s| s.setting_set(key, value)).is_none() {
        return toast::show("Couldn't save that setting", None);
    }
    {
        let mut st = STATE.lock().unwrap();
        match key {
            "theme" => st.theme = value.into(),
            "palette" => st.palette = value.into(),
            "switcher" => st.switcher = value.into(),
            "vault_storage" => st.vault_storage = value.into(),
            "search" => st.search = value.into(),
            "adblock" => st.adblock = value == "1",
            "fav_in_bar" => st.fav_in_bar = value == "1",
            "sleep_min" => st.sleep_min = value.parse().unwrap_or(15),
            "reveal" => st.reveal = value.into(),
            "start_pinned" => st.start_pinned = value == "1",
            "shelf_count" => st.shelf_count = value.parse().unwrap_or(6),
            "throw_to" => st.throw_to = value.parse().unwrap_or(0),
            "list_easylist" => st.list_easylist = value == "1",
            "list_easyprivacy" => st.list_easyprivacy = value == "1",
            "list_fanboy" => st.list_fanboy = value == "1",
            "cosmetic" => st.cosmetic = value == "1",
            "predict" => st.predict = value == "1",
            _ => {}
        }
    }
    eprintln!("[settings] {key}={value}");
    if key == "adblock" {
        crate::youtube_ads::refresh();
    }
    if key.starts_with("list_") {
        views::rebuild_blocker();
    }
    if key == "shelf_count" {
        crate::box_store::emit(None);
    }
    if key == "theme" {
        apply_web_theme();
    }
    if key == "vault_storage" {
        apply_vault_storage(value == "local");
    }
    if key == "palette" {
        // The windows' own background (seen before a view paints) takes the new colour.
        views::apply_surface();
    }
    emit_all();
}

/// Web pages follow Rimba's theme (their `prefers-color-scheme`, and Chromium's own dialogs and
/// scrollbars). System is what the sidebar resolved it to: Chromium's own reading of the desktop
/// can differ from it (a dark KDE gave light pages next to a dark sidebar).
pub fn apply_web_theme() {
    let dark = match theme().as_str() {
        "light" => false,
        "dark" => true,
        _ => views::system_dark(),
    };
    let variant = if dark {
        ColorVariant::DARK
    } else {
        ColorVariant::LIGHT
    };
    if let Some(ctx) = request_context_get_global_context() {
        ctx.set_chrome_color_scheme(variant, 0);
    }
}

/// `settings.allow_add`: blocking is off on this site from now on.
pub fn allow_add(host: &str) {
    let Some(h) = rimba_store::clean_host(host) else {
        return eprintln!("[settings] refused the site {host:?}");
    };
    if db("save the site", |s| s.allow_add(&h)).is_none() {
        return toast::show("Couldn't save that site", None);
    }
    {
        let mut st = STATE.lock().unwrap();
        if !st.allow.contains(&h) {
            st.allow.push(h.clone());
            st.allow.sort();
        }
    }
    eprintln!("[settings] allow {h}");
    emit_all();
    crate::youtube_ads::refresh();
}

pub fn allow_remove(host: &str) {
    let h = host.trim().to_ascii_lowercase();
    if db("remove the site", |s| s.allow_remove(&h)).is_none() {
        return;
    }
    STATE.lock().unwrap().allow.retain(|a| *a != h);
    eprintln!("[settings] unallow {h}");
    emit_all();
    crate::youtube_ads::refresh();
}

// ------------------------------------------------------------------ the window

pub fn is_open() -> bool {
    views::with_ui(|ui| ui.settings_open)
}

/// Settings' entry in the tab list (it is a tab of its own, like Chrome's chrome://settings): the
/// id the sidebar and the command bar use for it. Never a real tab's id (those count up from 1).
pub const TAB_ID: u32 = u32::MAX;

static LISTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether Settings is in the tab list: from its opening until it is closed (Ctrl+W, its x,
/// Esc or Ctrl+,). Showing another tab leaves it in the list, like any tab.
pub fn listed() -> bool {
    LISTED.load(std::sync::atomic::Ordering::SeqCst)
}

fn set_listed(on: bool) {
    if LISTED.swap(on, std::sync::atomic::Ordering::SeqCst) != on {
        tabs::emit_list();
    }
}

/// Show Settings.
pub fn open() {
    let ready = if crate::panel::enabled(crate::panel::Kind::Settings) {
        crate::panel::available(crate::panel::Kind::Settings)
    } else {
        views::with_ui(|ui| ui.settings_win.is_some() && ui.settings_view.is_some())
    };
    if !ready {
        eprintln!("[settings] open: no Settings page yet");
        return;
    }
    // The Box, the command bar and Settings do not stack.
    crate::boxview::dismiss();
    crate::cmdbar::close(false);
    // Tell the page first: it renders while the window is being mapped.
    get();
    views::emit_settings("settings.open", &messages::to_json(&Empty {}));
    if !views::show_settings() {
        eprintln!("[settings] open: cannot be shown now");
        return;
    }
    LISTED.store(true, std::sync::atomic::Ordering::SeqCst);
    tabs::emit_list();
    eprintln!("[settings] opened");
}

/// Ctrl+,: open Settings, or leave it when it is open.
pub fn toggle() {
    if is_open() {
        close(true);
    } else {
        open();
    }
}

/// Leave Settings. `return_focus` gives the keyboard back to the page.
pub fn close(return_focus: bool) {
    let was_listed = listed();
    set_listed(false);
    if !dismiss() {
        return;
    }
    let _ = was_listed;
    eprintln!("[settings] closed");
    if return_focus {
        tabs::refocus();
        bridge::post_ui_delayed(80, tabs::refocus);
    }
}

/// Hide Settings without touching the keyboard (another tab is being shown). False when it was
/// not open.
pub fn dismiss() -> bool {
    let was_open = views::with_ui(|ui| std::mem::replace(&mut ui.settings_open, false));
    if !was_open {
        return false;
    }
    views::hide_settings_window();
    // Still in the list (another tab is shown), no longer the active entry.
    tabs::emit_list();
    true
}

// ------------------------------------------------------------------ privacy

fn note(what: &str, text: &str) {
    views::emit_settings(
        "settings.note",
        &messages::to_json(&SettingsNote {
            what: what.into(),
            text: text.into(),
        }),
    );
}

/// `settings.clear`: history, cookies or cache. The page has asked the person first.
pub fn clear(what: &str) {
    match what {
        "history" => {
            crate::cmdbar::clear_history();
            note("history", "History cleared.");
        }
        "cookies" => {
            let manager = cookie_manager_get_global_manager(None);
            let ok = manager
                .as_ref()
                .is_some_and(|m| m.delete_cookies(None, None, None) == 1);
            eprintln!("[settings] cookies cleared ok={ok}");
            note(
                "cookies",
                if ok {
                    "Cookies cleared."
                } else {
                    "Couldn't clear cookies."
                },
            );
        }
        "cache" => {
            // `RequestContext::clear_http_cache` crashes the browser process a moment later in
            // this CEF build (SIGSEGV), so the cache is cleared with the DevTools command that
            // does the same, sent to the Settings page's own browser.
            let host = crate::panel::browser(crate::panel::Kind::Settings)
                .or_else(|| views::with_ui(|ui| ui.settings_view.clone()).and_then(|v| v.browser()))
                .and_then(|b| b.host());
            let ok = host.is_some_and(|h| {
                h.execute_dev_tools_method(
                    0,
                    Some(&CefString::from("Network.clearBrowserCache")),
                    None,
                ) == 1
            });
            eprintln!("[settings] cache cleared ok={ok}");
            note(
                "cache",
                if ok {
                    "Cache cleared."
                } else {
                    "Couldn't clear the cache."
                },
            );
        }
        other => eprintln!("[settings] unknown clear: {other}"),
    }
}

// ------------------------------------------------------------------ import

fn tmp_dir() -> std::path::PathBuf {
    crate::app::data_dir().join(format!("import-tmp-{}", std::process::id()))
}

/// What each profile holds, read off the UI thread.
fn scan_now() -> Vec<ImportBrowser> {
    let sources = import::find_sources(&import::home());
    let mut out: Vec<ImportBrowser> = Vec::new();
    for src in sources {
        let (count, broken) = match import::read(&src, &tmp_dir()) {
            Ok(v) => (v.len() as u32, false),
            Err(e) => {
                eprintln!("[import] cannot read {}: {e}", src.file.display());
                (0, true)
            }
        };
        let b = match out.iter_mut().find(|b| b.id == src.browser.id()) {
            Some(b) => b,
            None => {
                out.push(ImportBrowser {
                    id: src.browser.id().into(),
                    name: src.browser.name().into(),
                    profiles: Vec::new(),
                    total: 0,
                });
                out.last_mut().unwrap()
            }
        };
        b.total += count;
        b.profiles.push(ImportProfile {
            name: src.profile,
            count,
            broken,
        });
    }
    out
}

/// `settings.scan`: look for browsers to import from.
pub fn scan() {
    let _ = std::thread::Builder::new()
        .name("import-scan".into())
        .spawn(|| {
            let browsers = scan_now();
            bridge::post_ui(move || {
                views::emit_settings(
                    "settings.imports",
                    &messages::to_json(&ImportScan { browsers }),
                );
            });
        });
}

/// `settings.import`: every profile of one browser into its collection in the Box.
pub fn import(browser: &str) {
    let Some(browser) = Browser::from_id(browser) else {
        return eprintln!("[import] unknown browser {browser:?}");
    };
    let what = format!("import-{}", browser.id());
    let _ = std::thread::Builder::new()
        .name("import".into())
        .spawn(move || {
            let sources: Vec<_> = import::find_sources(&import::home())
                .into_iter()
                .filter(|s| s.browser == browser)
                .collect();
            let mut links: Vec<(String, String)> = Vec::new();
            let mut seen = std::collections::HashSet::new();
            let mut unreadable = 0;
            for src in &sources {
                match import::read(src, &tmp_dir()) {
                    // A bookmark in two profiles is imported once.
                    Ok(v) => links.extend(v.into_iter().filter(|(u, _)| seen.insert(u.clone()))),
                    Err(e) => {
                        eprintln!("[import] cannot read {}: {e}", src.file.display());
                        unreadable += 1;
                    }
                }
            }
            bridge::post_ui(move || {
                finish_import(browser, &what, links, sources.len(), unreadable)
            });
        });
}

fn finish_import(
    browser: Browser,
    what: &str,
    links: Vec<(String, String)>,
    profiles: usize,
    unreadable: usize,
) {
    let name = browser.name();
    if profiles == 0 {
        return note(what, &format!("No {name} bookmarks found."));
    }
    if links.is_empty() {
        let text = if unreadable == profiles {
            format!("Couldn't read the {name} bookmarks. Nothing was imported.")
        } else {
            format!("No bookmarks found in {name}.")
        };
        return note(what, &text);
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let Some(done) = db("import the bookmarks", |s| {
        s.import_links(&browser.collection(), &links, now)
    }) else {
        return note(what, "Couldn't save the bookmarks. Nothing was imported.");
    };
    eprintln!(
        "[import] {name}: added {} skipped {}",
        done.added, done.skipped
    );
    let mut text = if done.skipped > 0 {
        format!(
            "Imported {}, skipped {} already there.",
            done.added, done.skipped
        )
    } else {
        format!("Imported {}.", done.added)
    };
    if unreadable > 0 {
        text.push_str(&if unreadable == 1 {
            " 1 profile couldn't be read.".to_string()
        } else {
            format!(" {unreadable} profiles couldn't be read.")
        });
    }
    note(what, &text);
    crate::box_store::emit(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_ids_match_the_store() {
        let ids: Vec<&str> = ENGINES.iter().map(|e| e.0).collect();
        assert_eq!(ids, rimba_store::ENGINES);
        assert!(
            ENGINES
                .iter()
                .all(|e| e.2.starts_with("https://") && e.2.ends_with('='))
        );
    }

    #[test]
    fn a_site_and_its_subdomains_are_allowed_but_not_lookalikes() {
        let allow = vec!["example.com".to_string(), "127.0.0.1".to_string()];
        assert!(host_allowed(&allow, "example.com"));
        assert!(host_allowed(&allow, "news.example.com"));
        assert!(host_allowed(&allow, "127.0.0.1"));
        assert!(!host_allowed(&allow, "notexample.com"));
        assert!(!host_allowed(&allow, "example.com.evil.test"));
        assert!(!host_allowed(&allow, ""));
    }
}
