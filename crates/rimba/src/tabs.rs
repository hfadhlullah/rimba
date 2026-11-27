//! The tab list: open, close, switch, reorder, reopen, and the session saved in SQLite.
//!
//! Everything runs on the CEF UI thread. Each tab is its own frameless Chrome-style window
//! (see `window.rs` for why); only the active one is shown, at the geometry of the one before.
//! A restored tab has no window until it is first opened (lazy loading).
//!
//! A favorite's page is a tab too (same window, park and present path), but it lives in
//! `favtabs`, not in `list`: it is never in the tab list, the saved session, Ctrl+Tab or
//! Ctrl+1..9. It exists only while the favorite is loaded; Ctrl+W removes it (see `favorites.rs`).

use cef::*;
use rimba_store::{Store, TabRow};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::messages::{self, TabInfo, TabsList};
use crate::views;

const CLOSED_LIMIT: usize = 20;
/// After a quit starts, windows that have not closed by now no longer hold the process.
const QUIT_GRACE_MS: i64 = 4000;
const SAVE_DEBOUNCE_MS: i64 = 500;
/// The old window stays under the new one this long, so no frame between them shows the
/// window manager's background.
const HIDE_OLD_MS: i64 = 60;
/// The new window is mapped below the old one and given this long to paint before it is raised.
const RAISE_MS: i64 = 25;
/// How often idle tabs are looked for when no test delay is set.
const SLEEP_TICK_MS: i64 = 30_000;
/// A page that does not answer the sleep probe by now is left awake.
const PROBE_WAIT_MS: i64 = 3000;
/// The page's answer to `SLEEP_PROBE`: `1` when it must stay awake, `0` when it may sleep.
pub const MSG_SLEEP_PROBE: &str = "__rimba:sleepprobe__";

/// Run in a background tab before it sleeps: says `1` for a page with edited form fields, a
/// beforeunload handler that wants a prompt, or a media element playing, which stays awake. (Sound from Web Audio
/// alone is not seen: CEF's audio handler would have to be on every page to hear it.)
const SLEEP_PROBE: &str = r#"(()=>{
  let busy = false;
  try {
    for (const m of document.querySelectorAll('video,audio')) if (!m.paused && !m.ended && !m.muted && m.volume > 0 && m.readyState > 2) busy = true;
    if (typeof window.onbeforeunload === 'function') busy = true;
    // Unsaved form input stays awake.
    for (const el of document.querySelectorAll('input,textarea,select')) {
      if (el.type === 'hidden' || el.type === 'password') continue;
      if (el.tagName === 'SELECT') { for (const o of el.options) if (o.selected !== o.defaultSelected) busy = true; }
      else if (el.type === 'checkbox' || el.type === 'radio') { if (el.checked !== el.defaultChecked) busy = true; }
      else if (el.value !== el.defaultValue) busy = true;
    }
    for (const el of document.querySelectorAll('[contenteditable=""],[contenteditable="true"]')) if (document.activeElement === el || el.contains(document.activeElement)) busy = true;
    // Listeners added with addEventListener can't be listed, so ask them only when nothing
    // above said busy: one that wants a prompt cancels the event or sets returnValue. This runs
    // the page's beforeunload handlers once (accepted: losing unsaved work is worse).
    if (!busy) {
      const e = new Event('beforeunload', { cancelable: true });
      Object.defineProperty(e, 'returnValue', { get() { return ''; }, set() { busy = true; } });
      window.dispatchEvent(e);
      if (e.defaultPrevented) busy = true;
    }
  } catch (_) {}
  console.debug('__rimba:sleepprobe__' + (busy ? '1' : '0'));
})();"#;

pub struct Tab {
    pub id: u32,
    pub window: Option<Window>,
    pub view: Option<BrowserView>,
    pub browser_id: Option<i32>,
    pub url: String,
    pub title: String,
    pub favicon: String,
    pub loading: bool,
    pub can_back: bool,
    pub can_forward: bool,
    /// The next page this tab finishes loading came from a typed address (the command bar's
    /// "Go to"), which weighs more in history ranking.
    pub typed: bool,
    /// The main page failed to load (an error page): not history.
    pub load_failed: bool,
    /// Restored from the last session and not loaded yet: its first load is not a new visit.
    pub restored: bool,
    /// The page being loaded is not a new visit (a restore, a reload, back or forward).
    pub skip_visit: bool,
    /// The address recorded in history for the page shown, so a later title goes to its row.
    pub visited: Option<String>,
    /// The favorite this tab is the page of (it is in `favtabs`, not in `list`).
    pub fav: Option<u32>,
    /// When the tab was last the shown one (or opened): sleeping counts from here.
    pub last_shown: Instant,
    /// Its window was closed to free the page's memory; showing it creates the window again.
    pub sleeping: bool,
    /// Asked its page whether it may sleep; the answer is awaited.
    pub probing: bool,
}

struct Closed {
    url: String,
    title: String,
    favicon: String,
    index: usize,
}

#[derive(Default)]
struct Tabs {
    list: Vec<Tab>,
    /// Pages of loaded favorites (see the module docs).
    favtabs: Vec<Tab>,
    /// The normal tab shown last: where a favorite's Ctrl+W goes back to.
    last_normal: Option<u32>,
    active: Option<u32>,
    next_id: u32,
    closed: Vec<Closed>,
    /// Browser id to tab id, for handlers that only know the browser.
    by_browser: HashMap<i32, u32>,
    activate_started: Option<Instant>,
    store: Option<Store>,
    save_scheduled: bool,
    /// Only the first save failure of a run is logged.
    save_failed: bool,
    /// Tabs being closed from the sidebar (their window closes plainly).
    closing: HashSet<u32>,
    quitting: bool,
    /// Windows alive: tab windows, the empty window and popup windows.
    alive: usize,
    /// Popup windows (sign-in popups, the extension popup, DevTools): closed at quit.
    popups: Vec<Window>,
    empty_window: Option<Window>,
    want_empty: bool,
    /// Open the command bar once the empty window is in front (showing a window takes the
    /// keyboard, which would close the bar).
    prompt_after: bool,
    /// Windows to withdraw once the new active window had time to paint.
    to_hide: Vec<Window>,
}

thread_local! {
    static TABS: RefCell<Tabs> = RefCell::new(Tabs::default());
}

fn with_tabs<R>(f: impl FnOnce(&mut Tabs) -> R) -> R {
    TABS.with(|t| f(&mut t.borrow_mut()))
}

impl Tabs {
    fn index_of(&self, id: u32) -> Option<usize> {
        self.list.iter().position(|t| t.id == id)
    }
    fn tab(&mut self, id: u32) -> Option<&mut Tab> {
        self.list
            .iter_mut()
            .chain(self.favtabs.iter_mut())
            .find(|t| t.id == id)
    }
    fn is_fav_tab(&self, id: u32) -> bool {
        self.favtabs.iter().any(|t| t.id == id)
    }
    fn new_tab(&mut self, url: &str) -> u32 {
        let tab = self.make_tab(url);
        let id = tab.id;
        self.list.push(tab);
        id
    }
    fn new_fav_tab(&mut self, fav: u32, url: &str) -> u32 {
        let mut tab = self.make_tab(url);
        tab.fav = Some(fav);
        let id = tab.id;
        self.favtabs.push(tab);
        id
    }
    fn make_tab(&mut self, url: &str) -> Tab {
        self.next_id += 1;
        let id = self.next_id;
        Tab {
            id,
            window: None,
            view: None,
            browser_id: None,
            url: url.to_string(),
            title: String::new(),
            favicon: String::new(),
            loading: false,
            can_back: false,
            can_forward: false,
            typed: false,
            load_failed: false,
            restored: false,
            skip_visit: false,
            visited: None,
            fav: None,
            last_shown: Instant::now(),
            sleeping: false,
            probing: false,
        }
    }
}

// ------------------------------------------------------------------ links from pages

/// A URL a page may open in a new tab by a click: web pages only. `chrome://`, `file://`,
/// `javascript:` and the rest are reachable only by typing them or by Rimba's own commands.
pub fn linkable(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Safety cap on top of the per-gesture rule: at most this many page-opened tabs and popups in
/// `GLOBAL_CAP_MS`, whatever the gestures.
const GLOBAL_CAP: usize = 12;
const GLOBAL_CAP_MS: u128 = 5000;

/// One tab or popup per real user gesture, per source tab (the way Chromium allows one popup per
/// user activation), and a global cap. A gesture is a real press of a mouse button or key (see
/// `platform::input_epoch`); a page that calls `window.open` ten times in one click gets one.
#[derive(Default)]
struct OpenLimiter {
    /// The press count at which each source tab last opened something.
    last: HashMap<u32, u64>,
    recent: std::collections::VecDeque<u128>,
}

impl OpenLimiter {
    fn allow(&mut self, tab: u32, epoch: u64, now_ms: u128) -> bool {
        if self.last.get(&tab) == Some(&epoch) {
            return false;
        }
        while self
            .recent
            .front()
            .is_some_and(|t| now_ms.saturating_sub(*t) > GLOBAL_CAP_MS)
        {
            self.recent.pop_front();
        }
        if self.recent.len() >= GLOBAL_CAP {
            return false;
        }
        self.last.insert(tab, epoch);
        self.recent.push_back(now_ms);
        true
    }
}

thread_local! {
    static OPEN_LIMITER: RefCell<OpenLimiter> = RefCell::new(OpenLimiter::default());
    static START: Instant = Instant::now();
}

/// The page of `tab` asks for a new tab or popup with a user gesture: allowed once per real
/// press, and not more than `GLOBAL_CAP` in a few seconds.
pub fn page_open_allowed(tab: u32) -> bool {
    let epoch = crate::platform::input_epoch();
    let now = START.with(|s| s.elapsed().as_millis());
    OPEN_LIMITER.with(|l| l.borrow_mut().allow(tab, epoch, now))
}

// ------------------------------------------------------------------ startup and session

/// What `open_main_window` needs: the tab to show first.
pub struct Startup {
    pub active: Option<(u32, String)>,
    pub pinned: bool,
}

/// Open the database, restore the saved tabs and decide the first page. `start_arg` is a URL
/// from the command line, `default_url` what an empty session shows.
pub fn init(db_path: &std::path::Path, start_arg: Option<String>, default_url: &str) -> Startup {
    let mut pinned = false;
    let mut restored: Vec<TabRow> = Vec::new();
    let mut favorites: Vec<rimba_store::FavoriteRow> = Vec::new();
    let mut fav_shown: Option<u32> = None;
    // Rows that cannot be read are moved aside with the file before the first save, so a save
    // can never overwrite them (G-06).
    let store = match Store::open_and_load(db_path) {
        Ok((store, rows, note)) => {
            if let Some(note) = note {
                eprintln!("[store] {note}");
            }
            restored = rows;
            pinned = store.get_state("pinned").as_deref() == Some("1");
            favorites = store.favorites().unwrap_or_else(|e| {
                eprintln!("[store] cannot read the favorites: {e}");
                Vec::new()
            });
            fav_shown = store.get_state("fav_shown").and_then(|v| v.parse().ok());
            crate::cmdbar::start_history(db_path);
            Some(store)
        }
        Err(e) => {
            eprintln!(
                "[store] {e}; starting without restoring tabs, and nothing will be saved this run"
            );
            None
        }
    };
    crate::favorites::load(favorites);
    with_tabs(|t| {
        t.store = store;
        let mut active_id = None;
        for row in &restored {
            let id = t.new_tab(&row.url);
            if let Some(tab) = t.tab(id) {
                tab.title = row.title.clone();
                tab.favicon = row.favicon.clone();
                tab.restored = true;
            }
            if row.active {
                active_id = Some(id);
            }
        }
        // The favorite that was shown at quit is shown again; its page is opened now.
        let shown_fav = fav_shown.and_then(crate::favorites::url_of);
        if let Some(url) = start_arg {
            // A start URL opens as a new active tab after the restored ones.
            active_id = Some(t.new_tab(&url));
        } else if let (Some(fav), Some(url)) = (fav_shown, shown_fav) {
            let id = t.new_fav_tab(fav, &url);
            if let Some(tab) = t.tab(id) {
                tab.restored = true;
            }
            active_id = Some(id);
        } else if t.list.is_empty() {
            active_id = Some(t.new_tab(default_url));
        } else if active_id.is_none() {
            active_id = t.list.first().map(|x| x.id);
        }
        t.active = active_id;
        t.last_normal = active_id.filter(|id| !t.is_fav_tab(*id));
    });
    // The first page gets its view now, before the window exists (the window adds it).
    let active = with_tabs(|t| {
        t.active
            .and_then(|id| t.tab(id).map(|x| (id, x.url.clone())))
    });
    Startup { active, pinned }
}

fn rows(t: &Tabs) -> Vec<TabRow> {
    t.list
        .iter()
        .filter(|x| !x.url.is_empty() && x.url != "about:blank")
        .map(|x| TabRow {
            url: x.url.clone(),
            title: x.title.clone(),
            favicon: x.favicon.clone(),
            active: Some(x.id) == t.active,
        })
        .collect()
}

fn save_now() {
    let pinned = views::with_ui(|ui| ui.pinned);
    with_tabs(|t| {
        let Some(store) = &t.store else { return };
        let data = rows(t);
        let shown_fav = t
            .favtabs
            .iter()
            .find(|x| Some(x.id) == t.active)
            .and_then(|x| x.fav);
        let result = store
            .save_tabs(&data)
            .and_then(|_| store.set_state("pinned", if pinned { "1" } else { "0" }))
            .and_then(|_| {
                store.set_state(
                    "fav_shown",
                    &shown_fav.map(|f| f.to_string()).unwrap_or_default(),
                )
            });
        if let Err(e) = result {
            if !t.save_failed {
                eprintln!("[store] cannot save the session: {e}");
            }
            t.save_failed = true;
        }
    });
}

wrap_task! {
    struct SaveTask;

    impl Task {
        fn execute(&self) {
            with_tabs(|t| t.save_scheduled = false);
            save_now();
        }
    }
}

/// Something worth saving changed: save at most once per 500 ms.
pub fn mark_dirty() {
    let schedule = with_tabs(|t| {
        if t.store.is_none() || t.save_scheduled || t.quitting {
            return false;
        }
        t.save_scheduled = true;
        true
    });
    if schedule {
        let mut task = SaveTask::new();
        post_delayed_task(ThreadId::UI, Some(&mut task), SAVE_DEBOUNCE_MS);
    }
}

// ------------------------------------------------------------------ queries

pub fn active_id() -> Option<u32> {
    with_tabs(|t| t.active)
}

// ------------------------------------------------------------------ favorites' side

/// Run `f` on the open database, if there is one.
pub fn with_store<R>(f: impl FnOnce(&Store) -> R) -> Option<R> {
    with_tabs(|t| t.store.as_ref().map(f))
}

/// A tab's address, title and whether its main page failed to load (an error page), for a
/// normal tab or a favorite's.
pub fn page_state(id: u32) -> Option<(String, String, bool)> {
    with_tabs(|t| {
        t.tab(id)
            .map(|x| (x.url.clone(), x.title.clone(), x.load_failed))
    })
}

/// The shown page: its tab, address, title and whether it is an error page.
pub fn shown_page() -> Option<(u32, String, String, bool)> {
    let id = views::shown_tab()?;
    let (url, title, failed) = page_state(id)?;
    Some((id, url, title, failed))
}

/// The tab that is the page of favorite `fav`, while it is loaded.
pub fn fav_tab(fav: u32) -> Option<u32> {
    with_tabs(|t| t.favtabs.iter().find(|x| x.fav == Some(fav)).map(|x| x.id))
}

/// Open favorite `fav` at `url` as its own tab (outside the list) and show it.
pub fn open_fav(fav: u32, url: &str) {
    let id = with_tabs(|t| t.new_fav_tab(fav, url));
    activate(id);
}

/// A normal tab's address, title and icon (None for a favorite's tab or an unknown id).
pub fn normal_tab(id: u32) -> Option<(String, String, String)> {
    with_tabs(|t| {
        let i = t.index_of(id)?;
        let x = &t.list[i];
        Some((x.url.clone(), x.title.clone(), x.favicon.clone()))
    })
}

/// The shown tab when it is a normal one.
pub fn active_normal() -> Option<u32> {
    with_tabs(|t| t.active.filter(|a| t.index_of(*a).is_some()))
}

/// A normal tab becomes the page of favorite `fav`: it leaves the list and keeps its window,
/// page and place on screen. False when it is not a normal tab.
pub fn make_fav(id: u32, fav: u32) -> bool {
    let moved = with_tabs(|t| {
        let Some(i) = t.index_of(id) else {
            return false;
        };
        let mut tab = t.list.remove(i);
        tab.fav = Some(fav);
        t.favtabs.push(tab);
        if t.last_normal == Some(id) {
            t.last_normal = None;
        }
        true
    });
    if moved {
        emit_list();
        mark_dirty();
    }
    moved
}

/// Every loaded favorite as (favorite, its page is the one shown). A favorite's tab exists
/// before its window does, so `loaded` means it has a window.
pub fn fav_states() -> Vec<(u32, bool, bool)> {
    with_tabs(|t| {
        t.favtabs
            .iter()
            .filter_map(|x| Some((x.fav?, x.window.is_some(), t.active == Some(x.id))))
            .collect()
    })
}

pub fn with_tab_browser(id: u32, f: impl FnOnce(&mut Browser)) {
    let browser = with_tabs(|t| {
        t.tab(id)
            .and_then(|x| x.view.as_ref().and_then(|v| v.browser()))
    });
    if let Some(mut b) = browser {
        f(&mut b);
    }
}

pub fn emit_list() {
    let payload = with_tabs(|t| TabsList {
        active: t.active,
        tabs: t
            .list
            .iter()
            .map(|x| TabInfo {
                id: x.id,
                title: x.title.clone(),
                url: x.url.clone(),
                favicon: x.favicon.clone(),
                loading: x.loading,
                loaded: x.view.is_some(),
            })
            .collect(),
    });
    if std::env::var_os("RIMBA_DEBUG").is_some() {
        let order: Vec<String> = payload.tabs.iter().map(|t| t.id.to_string()).collect();
        eprintln!(
            "[tabs] list active={:?} order={}",
            payload.active,
            order.join(",")
        );
    }
    let json = messages::to_json(&payload);
    views::emit_sidebar("tabs.list", &json);
    // The command bar matches open tabs itself; it only needs the list while it is shown.
    if views::with_ui(|ui| ui.cmd_open) {
        views::emit_cmd("tabs.list", &json);
    }
    // Which favorite is shown or loaded changes with the tabs; sent only when it did.
    crate::favorites::emit(false);
}

/// The address of the shown tab, if there is one.
pub fn active_url() -> Option<String> {
    with_tabs(|t| t.active.and_then(|id| t.tab(id)).map(|x| x.url.clone()))
        .filter(|u| !u.is_empty())
}

/// The next page `id` loads came from a typed address.
pub fn mark_typed(id: u32) {
    with_tabs(|t| {
        if let Some(x) = t.tab(id) {
            x.typed = true;
        }
    });
}

/// The sidebar just loaded: tell it everything it shows.
pub fn sync_sidebar() {
    emit_list();
    emit_active();
    crate::favorites::emit(true);
    crate::box_store::emit(None);
}

/// Push the active tab's address, title and buttons to the sidebar and the window title.
fn emit_active() {
    let snapshot = with_tabs(|t| {
        t.active.and_then(|id| t.tab(id)).map(|x| {
            (
                x.url.clone(),
                x.title.clone(),
                x.loading,
                x.can_back,
                x.can_forward,
            )
        })
    });
    let (url, title, loading, back, forward) = snapshot.unwrap_or_default();
    views::emit_sidebar("page.url", &messages::to_json(&messages::PageUrl { url }));
    views::emit_sidebar(
        "page.title",
        &messages::to_json(&messages::PageTitle {
            title: title.clone(),
        }),
    );
    views::emit_sidebar(
        "page.loading",
        &messages::to_json(&messages::PageLoading {
            loading,
            back,
            forward,
        }),
    );
    set_window_title(&title);
}

fn set_window_title(title: &str) {
    let t = if title.is_empty() { "Rimba" } else { title };
    views::with_window(|w| w.set_title(Some(&CefString::from(t))));
}

// ------------------------------------------------------------------ events from pages

pub fn on_url(tab: u32, url: String) {
    let active = with_tabs(|t| {
        if let Some(x) = t.tab(tab) {
            x.url = url.clone();
        }
        t.active == Some(tab)
    });
    if active {
        views::emit_sidebar("page.url", &messages::to_json(&messages::PageUrl { url }));
    }
    emit_list();
    mark_dirty();
}

pub fn on_title(tab: u32, title: String) {
    let (active, window, visited) = with_tabs(|t| {
        let mut visited = None;
        let w = t.tab(tab).map(|x| {
            x.title = title.clone();
            // The page was recorded as a visit already: its row gets the title that arrived.
            if x.visited.as_deref() == Some(without_fragment(&x.url)) {
                visited = x.visited.clone();
            }
            x.window.clone()
        });
        (t.active == Some(tab), w.flatten(), visited)
    });
    if let Some(url) = visited {
        crate::cmdbar::set_title(&url, &title);
    }
    // The window title is what the window list shows.
    if let Some(w) = window {
        w.set_title(Some(&CefString::from(if title.is_empty() {
            "Rimba"
        } else {
            &title
        })));
    }
    if active {
        views::emit_sidebar(
            "page.title",
            &messages::to_json(&messages::PageTitle { title }),
        );
    }
    emit_list();
    mark_dirty();
}

fn without_fragment(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

/// Whether a navigation with this CEF transition (its raw value) is a new visit. A reload and
/// back or forward show a page that was already visited.
pub fn counts_as_visit(transition: u32) -> bool {
    const RELOAD: u32 = 8;
    const SOURCE_MASK: u32 = 0xFF;
    const FORWARD_BACK: u32 = 0x0100_0000;
    transition & SOURCE_MASK != RELOAD && transition & FORWARD_BACK == 0
}

impl Tab {
    /// A main-page navigation started. A typed address is always a visit; otherwise a restored
    /// tab's first load, a reload and back or forward are not.
    fn load_started(&mut self, transition: u32) {
        self.load_failed = false;
        self.visited = None;
        self.skip_visit = !self.typed && (self.restored || !counts_as_visit(transition));
        self.restored = false;
    }

    /// The main page finished: what to record, as (title, typed). `typed` is used up here
    /// whether or not the load counts, so it never lands on a later page.
    fn load_finished(&mut self, url: &str, status: i32) -> Option<(String, bool)> {
        let typed = std::mem::take(&mut self.typed);
        let skip = std::mem::take(&mut self.skip_visit);
        if !rimba_store::recordable(url) {
            return None;
        }
        if self.load_failed || status >= 400 {
            self.visited = None;
            return None;
        }
        self.visited = Some(without_fragment(url).to_string());
        if skip {
            return None;
        }
        Some((self.title.clone(), typed))
    }
}

/// A navigation of a tab's main page started: it has not failed yet, and a title that comes
/// now belongs to the new page, not to the one recorded. `transition` is CEF's raw value.
pub fn on_load_start(tab: u32, transition: u32) {
    with_tabs(|t| {
        if let Some(x) = t.tab(tab) {
            x.load_started(transition);
        }
    });
}

/// The main page could not be loaded (the error page, and its title, are not history).
pub fn on_load_error(tab: u32) {
    with_tabs(|t| {
        if let Some(x) = t.tab(tab) {
            x.load_failed = true;
            x.visited = None;
            x.typed = false;
        }
    });
}

/// A tab's main page finished loading `url`: record the visit, unless it is not a web page, it
/// failed (a network error, or an HTTP error status) or it is not a new visit.
pub fn on_load_end(tab: u32, url: &str, status: i32) {
    let seen = with_tabs(|t| t.tab(tab).and_then(|x| x.load_finished(url, status)));
    if let Some((title, typed)) = seen {
        crate::cmdbar::record_visit(url, &title, typed);
    }
}

pub fn on_loading(tab: u32, loading: bool, back: bool, forward: bool) {
    let active = with_tabs(|t| {
        if let Some(x) = t.tab(tab) {
            x.loading = loading;
            x.can_back = back;
            x.can_forward = forward;
        }
        t.active == Some(tab)
    });
    if active {
        views::emit_sidebar(
            "page.loading",
            &messages::to_json(&messages::PageLoading {
                loading,
                back,
                forward,
            }),
        );
    }
    emit_list();
}

pub fn on_favicon(tab: u32, data_url: String) {
    let fav = with_tabs(|t| {
        t.tab(tab).and_then(|x| {
            x.favicon = data_url.clone();
            x.fav
        })
    });
    if let Some(fav) = fav {
        crate::favorites::page_icon(fav, &data_url);
    }
    emit_list();
    mark_dirty();
}

/// The browser of a tab exists now.
pub fn on_browser_created(tab: u32, browser_id: i32) {
    with_tabs(|t| {
        t.by_browser.insert(browser_id, tab);
        if let Some(x) = t.tab(tab) {
            x.browser_id = Some(browser_id);
        }
    });
}

pub fn on_browser_closed(browser_id: i32) {
    with_tabs(|t| {
        t.by_browser.remove(&browser_id);
    });
}

// ------------------------------------------------------------------ windows

fn same_window(a: &Window, b: &Window) -> bool {
    a.window_handle() == b.window_handle()
}

pub fn is_active_window(w: &Window) -> bool {
    views::with_ui(|ui| ui.window.clone()).is_some_and(|a| same_window(&a, w))
}

/// Every tab window that exists (normal tabs and loaded favorites), for what applies to all of
/// them, such as the window colour.
pub fn tab_windows() -> Vec<Window> {
    with_tabs(|t| {
        t.list
            .iter()
            .chain(t.favtabs.iter())
            .filter_map(|x| x.window.clone())
            .collect()
    })
}

/// A tab's window exists (called from its delegate). `show` makes it the active window.
pub fn on_window_created(tab: u32, window: Window, view: Option<BrowserView>, show: bool) {
    let known = with_tabs(|t| {
        t.alive += 1;
        match t.tab(tab) {
            Some(x) => {
                x.window = Some(window.clone());
                x.view = view.clone();
                x.sleeping = false;
                true
            }
            None => false,
        }
    });
    if !known {
        // Closed while its window was being created.
        with_tabs(|t| t.closing.insert(tab));
        window.close();
        return;
    }
    if show {
        present(&window, view.as_ref(), Some(tab));
    } else {
        park(&window);
    }
    emit_list();
}

/// A window that is not the active one from the start (a background tab): Chromium counts a
/// window that was never mapped as visible and runs its page at full speed (and `was_hidden`
/// does nothing for Chrome-style views). So it is mapped once, out of the taskbar and pager,
/// and withdrawn in the same turn, the way a tab hidden after being shown is; the page is
/// then told it is hidden and throttled. The window manager gets no time to paint or raise it.
fn park(window: &Window) {
    // Before the first map, as properties: the window is managed (and listed) without a
    // taskbar or pager entry from the start. Chromium rewrites `_NET_WM_STATE` as it maps the
    // window, so the window type carries it (a splash window); the message afterwards sets the
    // state flags too.
    crate::platform::set_skip_taskbar(window, true);
    crate::platform::set_background_type(window, true);
    window.show();
    crate::platform::set_skip_taskbar(window, true);
    window.hide();
    refocus();
}

/// A popup window exists (called from its delegate).
pub fn on_popup_created(window: Window) {
    let quitting = with_tabs(|t| {
        t.alive += 1;
        t.popups.push(window.clone());
        t.quitting
    });
    if quitting {
        // Opened while Rimba is shutting down: it goes too.
        window.close();
    }
}

pub fn on_popup_destroyed(window: &Window) {
    with_tabs(|t| t.popups.retain(|p| !same_window(p, window)));
    after_window_gone();
}

pub fn on_empty_window_created(window: Window) {
    let want = with_tabs(|t| {
        t.alive += 1;
        t.empty_window = Some(window.clone());
        std::mem::take(&mut t.want_empty)
    });
    if want || views::with_ui(|ui| ui.window.is_none()) {
        present(&window, None, None);
    }
}

pub fn on_empty_window_destroyed() {
    with_tabs(|t| t.empty_window = None);
    crate::bridge::post_ui_delayed(80, views::remap_overlays);
    after_window_gone();
}

pub fn on_window_destroyed(tab: u32) {
    crate::bridge::post_ui_delayed(80, views::remap_overlays);
    let mut slept = false;
    with_tabs(|t| {
        t.closing.remove(&tab);
        if let Some(x) = t.tab(tab) {
            x.window = None;
            x.view = None;
            if x.sleeping {
                x.probing = false;
                slept = true;
            }
        }
    });
    if slept {
        emit_list();
    }
    after_window_gone();
}

fn after_window_gone() {
    let finished = with_tabs(|t| {
        t.alive = t.alive.saturating_sub(1);
        t.quitting && t.alive == 0
    });
    if finished {
        eprintln!("[tabs] last window closed: quitting");
        views::close_overlays();
        quit_message_loop();
    }
}

/// What a close request on a window means. CEF says who asked: a page's own `window.close()` is
/// a mandatory close (`is_ready_to_be_closed` is 1), the window manager's request (Alt+F4, the
/// taskbar, the window menu) is cancelable (0). A page closes only its own tab; the window
/// manager's request quits, since a Rimba window is the browser. Rimba's own tab closes (Ctrl+W,
/// the sidebar's close button) are marked as closing and are never a quit.
#[derive(Debug, PartialEq, Eq)]
enum CloseRequest {
    /// A tab closed by Rimba itself, or a window closing during a quit.
    Plain,
    /// A page closed its own tab; the others stay.
    CloseTab,
    /// The window manager closed a window (or the last tab went): quit.
    Quit,
}

fn classify_close(
    quitting: bool,
    closing: bool,
    tab: u32,
    tab_count: usize,
    page_initiated: bool,
) -> CloseRequest {
    if quitting || closing {
        CloseRequest::Plain
    } else if page_initiated && tab != 0 && tab_count > 1 {
        CloseRequest::CloseTab
    } else {
        CloseRequest::Quit
    }
}

/// A window got a close request (see `CloseRequest`; `page_initiated` is CEF's mandatory-close
/// flag). Quitting saves the session first, then closes every other window, popups included.
pub fn on_close_request(tab: u32, page_initiated: bool) {
    let kind = with_tabs(|t| {
        classify_close(
            t.quitting,
            t.closing.contains(&tab),
            tab,
            t.list.len() + t.favtabs.len(),
            page_initiated,
        )
    });
    match kind {
        CloseRequest::Plain => {}
        CloseRequest::CloseTab => {
            eprintln!("[tabs] tab {tab}: its page closed it, closing that tab only");
            // Its window is already closing: take the tab out of the list and show a neighbour
            // now, while the closing window still has its geometry for the next one to take.
            close_tab(tab, false);
        }
        CloseRequest::Quit => {
            eprintln!("[tabs] tab {tab}: window manager close request, quitting");
            start_quit(tab);
        }
    }
}

/// Rimba's own quit (Ctrl+Q, the sidebar's close button): every window closes, whatever the
/// number of tabs.
pub fn quit() {
    if with_tabs(|t| t.quitting) {
        return;
    }
    start_quit(u32::MAX);
}

/// Save the session, then close every window except `requester` (which is already closing).
fn start_quit(requester: u32) {
    let others = with_tabs(|t| {
        t.quitting = true;
        let mut others: Vec<Window> = t
            .list
            .iter()
            .chain(t.favtabs.iter())
            .filter(|x| x.id != requester)
            .filter_map(|x| x.window.clone())
            .collect();
        if requester != 0 {
            others.extend(t.empty_window.clone());
        }
        others.extend(t.popups.iter().cloned());
        others
    });
    save_now();
    eprintln!(
        "[tabs] quit: session saved, closing {} other window(s)",
        others.len()
    );
    for w in others {
        w.close();
    }
    // The browser may have nothing left to wait for (an empty list and no window).
    if with_tabs(|t| t.alive == 0) {
        views::close_overlays();
        quit_message_loop();
        return;
    }
    // A window that does not close (a page held by an unload dialog) must not keep Rimba alive.
    crate::bridge::post_ui_delayed(QUIT_GRACE_MS, || {
        if with_tabs(|t| t.quitting && t.alive > 0) {
            eprintln!("[tabs] quit: windows still open after {QUIT_GRACE_MS} ms, quitting anyway");
            views::close_overlays();
            quit_message_loop();
        }
    });
}

/// Show `target` as the active window: at the previous window's geometry. It is mapped below
/// the old window and given `RAISE_MS` to paint, then raised and focused; the old one is
/// withdrawn after that. So no frame between the pages shows an unpainted window or the desktop.
fn present(target: &Window, view: Option<&BrowserView>, id: Option<u32>) {
    let prev = views::with_ui(|ui| ui.window.clone());
    if prev.as_ref().is_some_and(|p| same_window(p, target)) {
        return;
    }
    // The page is a card in a pinned window: the incoming window is laid out like that before it
    // is mapped, so its first frame is not a full-size page.
    let mut card_width = 1280;
    // Where the incoming window must be: the outgoing one's exact place, kept after the map.
    let mut keep: Option<cef::Rect> = None;
    match &prev {
        Some(p) => {
            // The old window's own bounds even when maximised: the window manager places the
            // maximised window on the monitor those bounds are on.
            let at = crate::platform::window_bounds(p).unwrap_or_else(|| p.bounds_in_screen());
            card_width = at.width;
            if p.is_maximized() == 1 {
                target.set_bounds(Some(&at));
                crate::platform::pin_position(target, &at);
                target.maximize();
            } else {
                if target.is_maximized() == 1 {
                    target.restore();
                }
                target.set_bounds(Some(&at));
                crate::platform::pin_position(target, &at);
                keep = Some(at);
            }
        }
        None => target.center_window(Some(&Size {
            width: 1280,
            height: 800,
        })),
    }
    views::apply_card_to(target, view.is_some(), card_width);
    // A window that was parked as a splash window becomes a normal one before it is mapped.
    crate::platform::set_background_type(target, false);
    crate::platform::set_skip_taskbar(target, false);
    target.show();
    crate::platform::set_skip_taskbar(target, false);
    if let Some(at) = keep {
        // The window manager may have placed it on another monitor as it mapped it: put it back,
        // right away and once more when the placement has settled.
        crate::platform::place_window(target, &at);
        for ms in [40, 150] {
            let (t, at) = (target.clone(), at.clone());
            crate::bridge::post_ui_delayed(ms, move || {
                // Not when the user maximised or minimised it in the meantime.
                if is_active_window(&t) && t.is_maximized() != 1 && t.is_minimized() != 1 {
                    crate::platform::place_window(&t, &at);
                }
            });
        }
    }
    match &prev {
        // Keep the old page in front while the new window paints.
        Some(p) => p.bring_to_top(),
        // Nothing to hide: this is the first window.
        None => {
            target.activate();
            if let Some(v) = view {
                v.request_focus();
            }
        }
    }
    views::set_active(Some(target), view, id);
    with_tabs(|t| {
        let now = Instant::now();
        let old = t.active;
        for i in [old, id].into_iter().flatten() {
            if let Some(x) = t.tab(i) {
                x.last_shown = now;
            }
        }
        t.active = id;
        if let Some(i) = id.filter(|i| !t.is_fav_tab(*i)) {
            t.last_normal = Some(i);
        }
    });
    emit_active();
    if let Some(p) = prev {
        with_tabs(|t| t.to_hide.push(p));
        crate::bridge::post_ui_delayed(RAISE_MS, raise_active);
        crate::bridge::post_ui_delayed(HIDE_OLD_MS, flush_hidden);
    } else {
        refocus();
        log_switch();
    }
    if id.is_none() && with_tabs(|t| std::mem::take(&mut t.prompt_after)) {
        // The new-tab state: the command bar, ready to type, once the window is in front.
        crate::bridge::post_ui_delayed(RAISE_MS + HIDE_OLD_MS + 60, || run(Action::NewTab));
    }
}

/// Keyboard focus for the active page, or for the sidebar while it is being edited.
pub fn refocus() {
    refocus_try(3);
}

/// `refocus`, retried a few times 100 ms apart while another application looks active: after an
/// overlay closes the window manager may not have handed the focus back yet. A real switch to
/// another app stays foreign through the retries, and Rimba does not take the focus.
fn refocus_try(left: u32) {
    if crate::platform::foreign_active() {
        if left > 0 {
            crate::bridge::post_ui_delayed(100, move || refocus_try(left - 1));
        }
        return;
    }
    // The command bar owns the keyboard while it is open (a late refocus from the last close
    // or switch must not take it away).
    if views::with_ui(|ui| ui.cmd_open) {
        return;
    }
    // Settings owns the keyboard while it is open.
    let settings = views::with_ui(|ui| {
        ui.settings_open
            .then(|| (ui.settings_win.clone(), ui.settings_view.clone()))
    });
    if let Some((sw, sv)) = settings {
        if crate::panel::enabled(crate::panel::Kind::Settings) {
            crate::panel::focus(crate::panel::Kind::Settings);
        }
        if let Some(sw) = sw {
            sw.activate();
        }
        if let Some(sv) = sv {
            sv.request_focus();
        }
        views::raise_above_box();
        for ms in [60, 200] {
            crate::bridge::post_ui_delayed(ms, views::raise_above_box);
        }
        return;
    }
    // The Box owns the keyboard while it is open.
    let boxed = views::with_ui(|ui| {
        ui.box_open
            .then(|| (ui.box_win.clone(), ui.box_view.clone()))
    });
    if let Some((bw, bv)) = boxed {
        if crate::panel::enabled(crate::panel::Kind::Box) {
            crate::panel::focus(crate::panel::Kind::Box);
        }
        if let Some(bw) = bw {
            bw.activate();
        }
        if let Some(bv) = bv {
            bv.request_focus();
        }
        // Activating the Box raises it, a moment later (the window manager answers late): the
        // sidebar and a toast go back on top of it.
        views::raise_above_box();
        for ms in [60, 200] {
            crate::bridge::post_ui_delayed(ms, views::raise_above_box);
        }
        return;
    }
    let (win, view, hold, sb, sbv) = views::with_ui(|ui| {
        (
            ui.window.clone(),
            ui.page.clone(),
            ui.hold,
            ui.sidebar_win.clone(),
            ui.sidebar.clone(),
        )
    });
    if hold && crate::panel::enabled(crate::panel::Kind::Sidebar) {
        crate::panel::focus(crate::panel::Kind::Sidebar);
        return;
    }
    if hold {
        if let Some(sb) = sb {
            sb.activate();
        }
        if let Some(v) = sbv {
            v.request_focus();
        }
        return;
    }
    if let Some(w) = win {
        w.activate();
        if let Some(v) = view {
            v.request_focus();
        }
    }
}

/// The new window has had time to paint: put it in front and give it the keyboard.
fn raise_active() {
    if let Some(w) = views::with_ui(|ui| ui.window.clone()) {
        w.bring_to_top();
    }
    // In front now: the sidebar and the other embedded panels move into it.
    views::adopt_host();
    refocus();
    log_switch();
}

fn log_switch() {
    if let Some(started) = with_tabs(|t| t.activate_started.take()) {
        eprintln!(
            "[timing] tab switch {:.1} ms (command to new window in front and focused)",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}

/// Withdraw the windows that are not the active one; the window manager moves the keyboard
/// focus when a window goes, so take it back, now and once more shortly after.
fn flush_hidden() {
    // Nothing of Rimba's own may stay in a window that is withdrawn.
    views::adopt_host();
    let hide = with_tabs(|t| std::mem::take(&mut t.to_hide));
    let active_win = views::with_ui(|ui| ui.window.clone());
    for w in hide {
        if active_win.as_ref().is_some_and(|a| same_window(a, &w)) {
            continue;
        }
        crate::platform::set_skip_taskbar(&w, true);
        w.hide();
    }
    // The window manager may have taken the overlays down with the old window.
    crate::bridge::post_ui_delayed(60, views::remap_overlays);
    refocus();
    crate::bridge::post_ui_delayed(80, refocus);
}

// ------------------------------------------------------------------ commands

/// Activate a tab. Its window is created first if the tab was restored and never opened.
pub fn activate(id: u32) {
    let target = with_tabs(|t| {
        let exists = t.index_of(id).is_some();
        let tab = t.tab(id)?;
        let _ = exists;
        Some((tab.window.clone(), tab.view.clone(), tab.url.clone()))
    });
    let Some((window, view, url)) = target else {
        return;
    };
    if window.is_some() && with_tabs(|t| t.tab(id).is_some_and(|x| x.sleeping)) {
        // Its window is closing to sleep: show it once the window is gone and made again.
        crate::bridge::post_ui_delayed(100, move || activate(id));
        return;
    }
    if active_id() == Some(id) && views::shown_tab() == Some(id) {
        // The tab is shown already: if the Box or Settings is over it, this is the way back.
        crate::settingsview::dismiss();
        crate::boxview::close(true);
        return;
    }
    crate::boxview::dismiss();
    crate::settingsview::dismiss();
    with_tabs(|t| t.activate_started = Some(Instant::now()));
    match window {
        Some(w) => present(&w, view.as_ref(), Some(id)),
        None => {
            with_tabs(|t| t.active = Some(id));
            crate::window::create_tab_window(id, &url, true);
        }
    }
    emit_list();
    mark_dirty();
}

// ------------------------------------------------------------------ sleeping

/// How long a tab may stay in the background before it sleeps: `RIMBA_SLEEP_SECS` (tests) or
/// the setting; None for Never.
fn sleep_delay() -> Option<std::time::Duration> {
    let min = crate::settingsview::sleep_min();
    if min == 0 {
        return None;
    }
    let secs = std::env::var("RIMBA_SLEEP_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(min as u64 * 60);
    Some(std::time::Duration::from_secs(secs))
}

/// Start the repeating check for idle tabs (once, when the browser is up).
pub fn start_sleep_timer() {
    let tick = std::env::var("RIMBA_SLEEP_SECS")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .map_or(SLEEP_TICK_MS, |s| (s * 250).max(500));
    sleep_tick(tick);
}

fn sleep_tick(tick: i64) {
    crate::bridge::post_ui_delayed(tick, move || {
        check_sleepers();
        sleep_tick(tick);
    });
}

/// Ask the page of every tab idle for too long whether it may sleep.
fn check_sleepers() {
    let Some(delay) = sleep_delay() else { return };
    let due: Vec<u32> = with_tabs(|t| {
        if t.quitting {
            return Vec::new();
        }
        let active = t.active;
        t.list
            .iter_mut()
            .filter(|x| {
                Some(x.id) != active
                    && x.window.is_some()
                    && x.view.is_some()
                    && !x.sleeping
                    && !x.probing
                    && !x.loading
                    && !x
                        .browser_id
                        .is_some_and(crate::downloads::browser_downloading)
                    && x.last_shown.elapsed() >= delay
            })
            .map(|x| {
                x.probing = true;
                x.id
            })
            .collect()
    });
    for id in due {
        with_tab_browser(id, |b| {
            if let Some(f) = b.main_frame() {
                f.execute_java_script(Some(&CefString::from(SLEEP_PROBE)), None, 0);
            }
        });
        // A page that never answers (a hung renderer) stays awake.
        crate::bridge::post_ui_delayed(PROBE_WAIT_MS, move || {
            with_tabs(|t| {
                if let Some(x) = t.tab(id) {
                    x.probing = false;
                }
            })
        });
    }
}

/// The page's answer to the sleep probe: `busy` keeps it awake for another delay.
pub fn on_sleep_probe(tab: u32, busy: bool) {
    let go = with_tabs(|t| {
        let active = t.active;
        let closing = t.closing.contains(&tab);
        let x = t.tab(tab)?;
        if !x.probing {
            return None;
        }
        x.probing = false;
        if busy {
            x.last_shown = Instant::now();
            return None;
        }
        let ok = Some(tab) != active && !closing && !x.loading && !x.sleeping && x.fav.is_none();
        ok.then(|| x.window.clone()).flatten()
    });
    let Some(window) = go else { return };
    eprintln!("[tabs] tab {tab}: sleeping");
    with_tabs(|t| {
        t.closing.insert(tab);
        if let Some(x) = t.tab(tab) {
            x.sleeping = true;
            // The next load is the page coming back, not a new visit.
            x.restored = true;
        }
    });
    window.close();
}

/// Open `url` in a new tab. `after` places it next to that tab, otherwise at the end.
pub fn open(url: &str, foreground: bool, after: Option<u32>) -> u32 {
    let id = with_tabs(|t| {
        let id = t.new_tab(url);
        // `new_tab` pushed at the end; move after `after` when asked.
        if let Some(pos) = after.and_then(|a| t.index_of(a)) {
            let tab = t.list.pop().unwrap();
            t.list.insert(pos + 1, tab);
        }
        id
    });
    if foreground {
        activate(id);
    } else {
        crate::window::create_tab_window(id, url, false);
        emit_list();
        mark_dirty();
    }
    id
}

/// Close a tab; the neighbour takes over, or the window shows the new-tab state.
pub fn close(id: u32) {
    close_tab(id, true);
}

/// `close_window` is false when the window is already closing (its page closed it). A
/// favorite's tab is unloaded instead: it is dropped (its window closes), the favorite stays,
/// and it is not in the reopen list.
fn close_tab(id: u32, close_window: bool) {
    let taken = with_tabs(|t| {
        let (tab, index) = if let Some(i) = t.favtabs.iter().position(|x| x.id == id) {
            (t.favtabs.remove(i), None)
        } else {
            let index = t.index_of(id)?;
            (t.list.remove(index), Some(index))
        };
        if let Some(index) = index {
            t.closed.push(Closed {
                url: tab.url.clone(),
                title: tab.title.clone(),
                favicon: tab.favicon.clone(),
                index,
            });
            if t.closed.len() > CLOSED_LIMIT {
                t.closed.remove(0);
            }
        }
        if let Some(b) = tab.browser_id {
            t.by_browser.remove(&b);
        }
        if t.last_normal == Some(id) {
            t.last_normal = None;
        }
        let was_active = t.active == Some(id);
        let next = if !was_active {
            t.active
        } else if let Some(index) = index {
            t.list.get(index).or_else(|| t.list.last()).map(|x| x.id)
        } else {
            // A favorite goes back to the last normal tab, else the first one.
            t.last_normal
                .filter(|l| t.index_of(*l).is_some())
                .or_else(|| t.list.first().map(|x| x.id))
        };
        if was_active {
            t.active = None;
        }
        t.closing.insert(id);
        Some((tab, was_active, next))
    });
    let Some((tab, was_active, next)) = taken else {
        return;
    };
    if was_active {
        match next {
            Some(n) => activate(n),
            None => show_empty(),
        }
    }
    match &tab.window {
        Some(w) if close_window => {
            views::release_host(w);
            w.close();
        }
        _ => {
            with_tabs(|t| t.closing.remove(&id));
        }
    }
    emit_list();
    mark_dirty();
}

/// Show the window of the new-tab state (created the first time).
fn show_empty() {
    let w = with_tabs(|t| {
        t.activate_started = Some(Instant::now());
        t.prompt_after = true;
        t.empty_window.clone().or_else(|| {
            t.want_empty = true;
            None
        })
    });
    match w {
        Some(w) => present(&w, None, None),
        None => crate::window::create_empty_window(),
    }
    emit_active();
}

pub fn reopen_closed() {
    let entry = with_tabs(|t| t.closed.pop());
    let Some(c) = entry else { return };
    let id = with_tabs(|t| {
        let id = t.new_tab(&c.url);
        let tab = t.list.pop().unwrap();
        let at = c.index.min(t.list.len());
        t.list.insert(at, tab);
        if let Some(x) = t.tab(id) {
            x.title = c.title.clone();
            x.favicon = c.favicon.clone();
        }
        id
    });
    activate(id);
}

pub fn move_to(id: u32, to: usize) {
    let moved = with_tabs(|t| {
        let from = t.index_of(id)?;
        let tab = t.list.remove(from);
        let to = to.min(t.list.len());
        t.list.insert(to, tab);
        Some(())
    });
    if moved.is_some() {
        emit_list();
        mark_dirty();
    }
}

fn neighbour(step: isize) {
    let target = with_tabs(|t| {
        let n = t.list.len() as isize;
        if n == 0 {
            return None;
        }
        // With no normal tab shown (a favorite, or none) the position is "before the first tab".
        let idx = match t.active.and_then(|a| t.index_of(a)) {
            Some(i) => (i as isize + step).rem_euclid(n),
            None if step > 0 => 0,
            None => n - 1,
        };
        Some(t.list[idx as usize].id)
    });
    if let Some(id) = target {
        activate(id);
    }
}

fn nth(n: usize) {
    let id = with_tabs(|t| {
        if n == usize::MAX {
            t.list.last().map(|x| x.id)
        } else {
            t.list.get(n).map(|x| x.id)
        }
    });
    if let Some(id) = id {
        activate(id);
    }
}

fn move_active(step: isize) {
    let target = with_tabs(|t| {
        let id = t.active?;
        let i = t.index_of(id)? as isize;
        let to = i + step;
        (to >= 0 && to < t.list.len() as isize).then_some((id, to as usize))
    });
    if let Some((id, to)) = target {
        move_to(id, to);
    }
}

// ------------------------------------------------------------------ actions and shortcuts

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    NewTab,
    CloseTab,
    Reopen,
    Next,
    Prev,
    Nth(usize),
    MoveUp,
    MoveDown,
    EditAddress,
    Find,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Pin,
    SavePage,
    Box,
    Settings,
    Quit,
}

thread_local! {
    static LAST_DISPATCH: std::cell::Cell<Option<(Action, Instant)>> = const { std::cell::Cell::new(None) };
}

/// A shortcut pressed: run it, once. The same key can reach both a page's key handler and a
/// window accelerator; a repeat of the same action within 30 ms is that, not a second press.
pub fn dispatch(action: Action) {
    let dup = LAST_DISPATCH.with(|l| {
        let dup = l
            .get()
            .is_some_and(|(a, t)| a == action && t.elapsed().as_millis() < 30);
        if !dup {
            l.set(Some((action, Instant::now())));
        }
        dup
    });
    eprintln!(
        "[shortcut] {action:?}{}",
        if dup { " (duplicate, ignored)" } else { "" }
    );
    if !dup {
        run(action);
    }
}

pub fn run(action: Action) {
    match action {
        Action::NewTab => crate::cmdbar::open(crate::cmdbar::Mode::New),
        Action::CloseTab => {
            if let Some(id) = active_id() {
                close(id);
            }
        }
        Action::Reopen => reopen_closed(),
        Action::Next => neighbour(1),
        Action::Prev => neighbour(-1),
        Action::Nth(n) => nth(n),
        Action::MoveUp => move_active(-1),
        Action::MoveDown => move_active(1),
        Action::EditAddress => crate::cmdbar::open(crate::cmdbar::Mode::Here),
        Action::Find => views::focus_sidebar_for("find.open"),
        Action::ZoomIn => crate::essentials::zoom(1),
        Action::ZoomOut => crate::essentials::zoom(-1),
        Action::ZoomReset => crate::essentials::zoom(0),
        Action::Pin => views::toggle_pin(),
        Action::SavePage => crate::box_store::save_page(),
        Action::Box => crate::boxview::toggle(),
        Action::Settings => crate::settingsview::toggle(),
        Action::Quit => quit(),
    }
}

const CTRL: u32 = 1 << 2;
const SHIFT: u32 = 1 << 1;
const ALT: u32 = 1 << 3;

/// Key (Windows virtual key code), shift, ctrl, alt for each shortcut. Used for the window
/// accelerators and for page focus (`action_for_key`).
pub fn shortcut_table() -> Vec<(Action, i32, bool, bool, bool)> {
    let mut v = vec![
        (Action::NewTab, 0x54, false, true, false),
        (Action::CloseTab, 0x57, false, true, false),
        (Action::Reopen, 0x54, true, true, false),
        (Action::Next, 0x09, false, true, false),
        (Action::Prev, 0x09, true, true, false),
        (Action::Next, 0x22, false, true, false),
        (Action::Prev, 0x21, false, true, false),
        (Action::MoveUp, 0x26, true, false, true),
        (Action::MoveDown, 0x28, true, false, true),
        (Action::EditAddress, 0x4C, false, true, false),
        (Action::Find, 0x46, false, true, false),
        (Action::ZoomIn, 0xBB, false, true, false),
        (Action::ZoomIn, 0xBB, true, true, false),
        (Action::ZoomOut, 0xBD, false, true, false),
        (Action::ZoomReset, 0x30, false, true, false),
        (Action::Pin, 0x53, false, true, false),
        (Action::SavePage, 0x44, false, true, false),
        (Action::Box, 0x42, false, true, false),
        (Action::Settings, 0xBC, false, true, false),
        (Action::Quit, 0x51, false, true, false),
    ];
    for n in 0..8usize {
        v.push((Action::Nth(n), 0x31 + n as i32, false, true, false));
    }
    v.push((Action::Nth(usize::MAX), 0x39, false, true, false));
    v
}

/// The action a key press in a page stands for.
pub fn action_for_key(event: &KeyEvent) -> Option<Action> {
    let shift = event.modifiers & SHIFT != 0;
    let ctrl = event.modifiers & CTRL != 0;
    let alt = event.modifiers & ALT != 0;
    shortcut_table()
        .into_iter()
        .find(|(_, k, s, c, a)| {
            *k == event.windows_key_code && *s == shift && *c == ctrl && *a == alt
        })
        .map(|(a, ..)| a)
}

// ------------------------------------------------------------------ favicon

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

wrap_download_image_callback! {
    struct FaviconCallback {
        tab: u32,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self,
            _image_url: Option<&CefString>,
            http_status_code: i32,
            image: Option<&mut Image>,
        ) {
            if std::env::var_os("RIMBA_DEBUG").is_some() {
                eprintln!("[favicon] tab {} download finished: http {} image {}", self.tab, http_status_code, image.is_some());
            }
            let Some(image) = image else { return };
            if !(200..300).contains(&http_status_code) {
                return;
            }
            let (mut w, mut h) = (0, 0);
            let Some(png) = image.as_png(1.0, 1, Some(&mut w), Some(&mut h)) else { return };
            let mut bytes = vec![0u8; png.size()];
            png.data(Some(&mut bytes), 0);
            if bytes.is_empty() || bytes.len() > 64 * 1024 {
                return;
            }
            on_favicon(self.tab, format!("data:image/png;base64,{}", base64(&bytes)));
        }
    }
}

/// The page announced its icons: download the first one at 32 px and hand it over as a
/// `data:` URL, so the sidebar never loads anything from the web.
pub fn fetch_favicon(tab: u32, browser: &mut Browser, urls: &mut CefStringList) {
    let list: *mut sys::_cef_string_list_t = urls.into();
    let first = unsafe {
        if sys::cef_string_list_size(list) == 0 {
            return;
        }
        let mut value: sys::cef_string_t = std::mem::zeroed();
        if sys::cef_string_list_value(list, 0, &mut value) == 0 {
            return;
        }
        CefString::from(&value as *const sys::cef_string_t).to_string()
    };
    if std::env::var_os("RIMBA_DEBUG").is_some() {
        eprintln!("[favicon] tab {tab} icon url {first:?}");
    }
    if first.is_empty() {
        return;
    }
    if let Some(host) = browser.host() {
        let mut cb = FaviconCallback::new(tab);
        host.download_image(
            Some(&CefString::from(first.as_str())),
            1,
            32,
            0,
            Some(&mut cb),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CloseRequest, OpenLimiter, Tabs, base64, classify_close, counts_as_visit, linkable,
    };

    const LINK: u32 = 0;
    const EXPLICIT: u32 = 1;
    const RELOAD: u32 = 8;
    const BACK: u32 = 0x0100_0000 | 1;

    fn tab() -> super::Tab {
        let mut t = Tabs::default();
        let id = t.new_tab("https://a.test/");
        t.list.pop().filter(|x| x.id == id).unwrap()
    }

    #[test]
    fn only_a_new_navigation_is_a_visit() {
        assert!(counts_as_visit(LINK));
        assert!(counts_as_visit(EXPLICIT));
        assert!(counts_as_visit(0x0200_0000 | EXPLICIT)); // a load by URL, as the bar's
        assert!(!counts_as_visit(RELOAD));
        assert!(!counts_as_visit(BACK));
        assert!(!counts_as_visit(0x0100_0000 | RELOAD));
        // A restored tab's first load is not a visit; a later link click in it is.
        let mut x = tab();
        x.restored = true;
        x.load_started(EXPLICIT);
        assert!(x.load_finished("https://a.test/", 200).is_none());
        x.load_started(LINK);
        assert!(x.load_finished("https://a.test/b", 200).is_some());
        // Reload and back are not.
        x.load_started(RELOAD);
        assert!(x.load_finished("https://a.test/b", 200).is_none());
        x.load_started(BACK);
        assert!(x.load_finished("https://a.test/", 200).is_none());
        // A typed address into a restored, unloaded tab still counts, as typed.
        let mut x = tab();
        x.restored = true;
        x.typed = true;
        x.load_started(EXPLICIT);
        assert_eq!(
            x.load_finished("https://a.test/", 200).map(|r| r.1),
            Some(true)
        );
    }

    #[test]
    fn a_failed_typed_load_does_not_make_the_next_page_typed() {
        // An HTTP error status.
        let mut x = tab();
        x.typed = true;
        x.load_started(EXPLICIT);
        assert!(x.load_finished("https://a.test/", 404).is_none());
        x.load_started(LINK);
        assert_eq!(
            x.load_finished("https://a.test/next", 200).map(|r| r.1),
            Some(false)
        );
        // A typed page that is not history (about:blank) does not leave the flag on either.
        let mut x = tab();
        x.typed = true;
        x.load_started(EXPLICIT);
        assert!(x.load_finished("about:blank", 200).is_none());
        x.load_started(LINK);
        assert_eq!(
            x.load_finished("https://a.test/next", 200).map(|r| r.1),
            Some(false)
        );
        // A network error: the load error hook runs first.
        let mut x = tab();
        x.typed = true;
        x.load_started(EXPLICIT);
        x.load_failed = true;
        x.typed = false; // what on_load_error does
        assert!(x.load_finished("https://a.test/", 0).is_none());
        x.load_started(LINK);
        assert_eq!(
            x.load_finished("https://a.test/next", 200).map(|r| r.1),
            Some(false)
        );
    }

    #[test]
    fn a_tab_may_open_one_page_per_press_and_the_cap_holds() {
        let mut l = OpenLimiter::default();
        // One press, ten calls: the first one only.
        assert!(l.allow(1, 7, 0));
        assert!((0..9).all(|i| !l.allow(1, 7, i)));
        // Another press: another one. Another tab is counted by itself.
        assert!(l.allow(1, 8, 100));
        assert!(l.allow(2, 8, 100));
        // Six quick presses on six links: six tabs.
        let mut l = OpenLimiter::default();
        assert!((0..6).all(|i| l.allow(1, 100 + i, i as u128 * 120)));
        // The cap: even with a new press each time, 12 in 5 s is the most.
        let mut l = OpenLimiter::default();
        let ok = (0..30)
            .filter(|i| l.allow(1, 1000 + *i, *i as u128 * 10))
            .count();
        assert_eq!(ok, 12);
        // ... and it frees up as time passes.
        assert!(l.allow(1, 5000, 6000));
    }

    #[test]
    fn a_window_manager_close_quits_and_only_a_pages_own_close_closes_one_tab() {
        // Not asked by the page (CEF: cancelable): the window manager's, whatever the count.
        assert_eq!(
            classify_close(false, false, 2, 3, false),
            CloseRequest::Quit
        );
        assert_eq!(
            classify_close(false, false, 2, 1, false),
            CloseRequest::Quit
        );
        assert_eq!(
            classify_close(false, false, 0, 0, false),
            CloseRequest::Quit
        );
        // A favorite's window too.
        assert_eq!(
            classify_close(false, false, 5, 4, false),
            CloseRequest::Quit
        );
        // The page's own window.close() (mandatory close) closes that tab alone, unless it is the last.
        assert_eq!(
            classify_close(false, false, 2, 3, true),
            CloseRequest::CloseTab
        );
        assert_eq!(classify_close(false, false, 2, 1, true), CloseRequest::Quit);
        // Rimba's own closes (Ctrl+W, sidebar, quit in progress) change nothing.
        assert_eq!(
            classify_close(false, true, 2, 3, false),
            CloseRequest::Plain
        );
        assert_eq!(
            classify_close(true, false, 2, 1, false),
            CloseRequest::Plain
        );
    }

    #[test]
    fn only_web_pages_can_be_opened_by_a_click() {
        assert!(linkable("http://a.test/"));
        assert!(linkable("HTTPS://a.test/x?y=1"));
        for bad in [
            "chrome://version/",
            "file:///etc/hostname",
            "javascript:alert(1)",
            "data:text/html,hi",
            "about:blank",
            "rimba://ui/index.html",
            "chrome-extension://abc/popup.html",
            "ftp://a.test/",
            "",
        ] {
            assert!(!linkable(bad), "{bad}");
        }
    }

    #[test]
    fn base64_matches_the_standard_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
