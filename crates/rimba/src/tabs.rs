//! The tab list: open, close, switch, reorder, reopen, and the session saved in SQLite.
//!
//! Everything runs on the CEF UI thread. Each tab's page is a Chrome-style browser whose window
//! is a child of Rimba's one window (see `window.rs` for why); a switch maps the new page's
//! window and unmaps the old one, so the window manager sees no window come or go. The old page's
//! window is also marked `_NET_WM_STATE_HIDDEN` (`xsurface::set_net_hidden`): that, not the unmap,
//! makes it hidden for Chromium (`visibilityState` hidden, timers throttled, no frames drawn). A restored tab has
//! no browser until it is first opened (lazy loading).
//!
//! A favorite's page is a tab too (same park and present path), but it lives in
//! `favtabs`, not in `list`: it is never in the tab list, the saved session or
//! Ctrl+1..9. It exists only while the favorite is loaded; Ctrl+W removes it (see `favorites.rs`).
//!
//! Every tab is in a space (`spaces.rs`); the sidebar lists one space of the window at a time.

use cef::*;
use rimba_store::{Store, TabRow};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::messages::{self, TabInfo, TabsList};
use crate::platform::WindowId;
use crate::views;

pub mod spaces;
pub mod switcher;
pub mod thumbs;

const CLOSED_LIMIT: usize = 20;
/// After a quit starts, windows that have not closed by now no longer hold the process.
const QUIT_GRACE_MS: i64 = 4000;
const SAVE_DEBOUNCE_MS: i64 = 500;
/// How often idle tabs are looked for when no test delay is set.
const SLEEP_TICK_MS: i64 = 30_000;
/// A page that does not answer the sleep probe by now is left awake.
const PROBE_WAIT_MS: i64 = 3000;
/// The page's answer to `SLEEP_PROBE`: `1` when it must stay awake, `0` when it may sleep.
pub const MSG_SLEEP_PROBE: &str = "__rimba:sleepprobe__";
/// A frame's report from `AUDIO_SCRIPT`: `1` or `0`, then the frame's key.
pub const MSG_AUDIO: &str = "__rimba:audio__";

/// Run in every frame of a page: reports when a media element starts or stops making sound, so
/// the tab row can show a speaker. Media events do not bubble, but they reach a capturing
/// listener on the document. (Sound from Web Audio, or from an element never added to the page,
/// is not seen.)
pub const AUDIO_SCRIPT: &str = r#"(()=>{
  if (window.__rimbaAudio) return; window.__rimbaAudio = 1;
  const key = Math.random().toString(36).slice(2, 10); let was = false;
  const say = (on) => { if (on !== was) { was = on; console.debug('__rimba:audio__' + (on ? '1' : '0') + key); } };
  const check = () => { let on = false; try { for (const m of document.querySelectorAll('video,audio')) if (!m.paused && !m.ended && !m.muted && m.volume > 0) on = true; } catch (_) {} say(on); };
  for (const e of ['play', 'playing', 'pause', 'ended', 'volumechange', 'emptied', 'abort']) document.addEventListener(e, () => setTimeout(check, 0), true);
  window.addEventListener('pagehide', () => say(false));
})();"#;

/// Run in a background tab before it sleeps: says `1` for a page with edited form fields, a
/// beforeunload handler that wants a prompt, or a media element playing, which stays awake. (Sound from Web Audio
/// alone is not seen: CEF's audio handler would have to be on every page to hear it.) A call stays
/// awake too: a live stream on the page, or a site allowed to use the microphone or the camera. The
/// permission is what tells a muted call with the camera off, which holds neither device; CEF's
/// `on_media_access_change` is not called for these browsers.
const SLEEP_PROBE: &str = r#"(()=>{
  let busy = false;
  try {
    for (const m of document.querySelectorAll('video,audio')) if (!m.paused && !m.ended && !m.muted && m.volume > 0 && m.readyState > 2) busy = true;
    for (const m of document.querySelectorAll('video,audio')) if (m.srcObject && m.srcObject.active) busy = true;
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
  const say = () => console.debug('__rimba:sleepprobe__' + (busy ? '1' : '0'));
  if (busy || !navigator.permissions) return say();
  Promise.all(['microphone', 'camera'].map((name) => navigator.permissions.query({ name }).then((p) => { if (p.state === 'granted') busy = true; }, () => {}))).then(say);
})();"#;

pub struct Tab {
    pub id: u32,
    /// The page's browser, once it exists, and its X window (a child of Rimba's window).
    pub browser: Option<Browser>,
    pub xid: u64,
    /// Its browser is being made (asked for, `on_browser_created` not called yet).
    pub creating: bool,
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
    /// The page's frames that are playing sound now (`AUDIO_SCRIPT`), by the key each reports.
    pub audible: HashSet<String>,
    /// Its sound is muted (the speaker on its row, or its right-click menu). Kept while the tab
    /// sleeps and put back on its next browser.
    pub muted: bool,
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
    /// Its browser was closed to free the page's memory; showing it creates the browser again.
    pub sleeping: bool,
    /// Asked its page whether it may sleep; the answer is awaited.
    pub probing: bool,
    /// The window it is in (several windows: run 2026-12-11-tab-tearout-split; 0 is the first).
    pub window: u32,
    /// The window its browser was made in. CEF keeps a page with that window even after its X
    /// window moved to another: closing the window it was made in would close the page too
    /// (`retire_window`).
    pub origin: u32,
    /// The space it is in (`spaces.rs`).
    pub space: u32,
    /// The name the person gave it, shown instead of the page's title; empty for none.
    pub name: String,
}

impl Tab {
    /// What its row says: the person's name for it, else the page's title.
    fn shown_title(&self) -> &str {
        if self.name.is_empty() {
            &self.title
        } else {
            &self.name
        }
    }
}

struct Closed {
    url: String,
    title: String,
    favicon: String,
    index: usize,
    space: u32,
    name: String,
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
    /// Tabs being closed by Rimba (Ctrl+W, the sidebar, sleeping): their browser closes plainly.
    closing: HashSet<u32>,
    quitting: bool,
    /// Browsers and windows alive: the pages, popup browsers and popup windows. A quit ends when
    /// none is left.
    alive: usize,
    /// Popup windows Rimba made (the extension popup, pages Chrome opened by itself): closed at quit.
    popups: Vec<Window>,
    /// Popup browsers (a page's `window.open` with features, DevTools): closed at quit.
    popup_browsers: Vec<Browser>,
    /// Rimba's window and the first page to make in it once it exists (`init`).
    window: Option<Window>,
    first: Option<(u32, String)>,
    /// The command bar's prediction (`prerender`): at most one page, made hidden and in no list,
    /// that becomes a new tab if the bar opens its address (`adopt_prerender`).
    pre: Vec<Tab>,
    /// Its main page finished loading: (address, status), recorded as a visit only on adopt.
    pre_done: Option<(String, i32)>,
    /// The address it was asked for (its `url` follows redirects).
    pre_url: String,
    /// Split view: groups of two or three normal tabs shown side by side (`split.rs`). A tab is
    /// in one group at most; showing any of a group's tabs shows the whole group.
    splits: Vec<crate::split::Node>,
    /// The active window (`views::active_window`), and the other windows' active tabs.
    win: u32,
    wins: Vec<WinTabs>,
    next_win: u32,
    /// Windows closing (their tabs close first; the window goes once it has none).
    closing_wins: HashSet<u32>,
    /// What a window being made is for: a tab to move into it, or none (the new-tab state).
    pending_win: HashMap<u32, Option<u32>>,
    /// Windows of the last session to make once the first exists: id, bounds, maximised.
    restore_wins: Vec<(u32, Rect, bool)>,
    /// The window that had the keyboard at the last save.
    focused_win: u32,
    /// Windows that are gone for the person (hidden) but still hold, inside CEF, pages that were
    /// moved out of them: closed once those pages are (`retire_window`).
    zombies: Vec<(u32, Window)>,
    /// Where the first window was at the last quit, maximised or not: only when the session had
    /// several windows (one window opens on the pointer's screen, as it always has).
    restore_main: Option<(Rect, bool)>,
    /// The spaces in order, the one the active window shows, and the tab each window had last in
    /// each space (window, space).
    spaces: Vec<spaces::Space>,
    space: u32,
    last_in: HashMap<(u32, u32), u32>,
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
            .chain(self.pre.iter_mut())
            .find(|t| t.id == id)
    }
    fn is_pre(&self, id: u32) -> bool {
        self.pre.iter().any(|t| t.id == id)
    }
    fn is_fav_tab(&self, id: u32) -> bool {
        self.favtabs.iter().any(|t| t.id == id)
    }
    fn split_of(&self, id: u32) -> Option<&crate::split::Node> {
        self.splits.iter().find(|n| n.contains(id))
    }
    /// Take tab `id` out of its split; a split left with one tab is no split.
    fn unsplit(&mut self, id: u32) -> bool {
        let Some(i) = self.splits.iter().position(|n| n.contains(id)) else {
            return false;
        };
        let n = self.splits.remove(i);
        if let Some(rest) = n.remove(id) {
            if rest.is_split() {
                self.splits.insert(i, rest);
            }
        }
        true
    }
    fn new_tab(&mut self, url: &str) -> u32 {
        let tab = self.make_tab(url);
        let id = tab.id;
        self.list.push(tab);
        id
    }
    fn new_fav_tab(&mut self, fav: u32, space: u32, url: &str) -> u32 {
        let mut tab = self.make_tab(url);
        tab.fav = Some(fav);
        tab.space = space;
        let id = tab.id;
        self.favtabs.push(tab);
        id
    }
    fn make_tab(&mut self, url: &str) -> Tab {
        self.next_id += 1;
        let id = self.next_id;
        Tab {
            id,
            browser: None,
            xid: 0,
            creating: false,
            browser_id: None,
            url: url.to_string(),
            title: String::new(),
            favicon: String::new(),
            loading: false,
            can_back: false,
            can_forward: false,
            typed: false,
            load_failed: false,
            audible: Default::default(),
            muted: false,
            restored: false,
            skip_visit: false,
            visited: None,
            fav: None,
            last_shown: Instant::now(),
            sleeping: false,
            probing: false,
            window: self.win,
            origin: self.win,
            space: self.space,
            name: String::new(),
        }
    }
    /// Put `tab` in the list at place `at` among the tabs of its own window and space: before the
    /// one there now, or after their last.
    fn insert_at(&mut self, tab: Tab, at: usize) {
        let mine: Vec<usize> = (0..self.list.len())
            .filter(|i| self.list[*i].window == tab.window && self.list[*i].space == tab.space)
            .collect();
        let i = match mine.get(at) {
            Some(i) => *i,
            None => mine.last().map_or(self.list.len(), |i| i + 1),
        };
        self.list.insert(i, tab);
    }
    /// The normal tabs of the active window's space, in order (what its sidebar lists).
    fn here(&self) -> Vec<u32> {
        self.list
            .iter()
            .filter(|x| x.window == self.win && x.space == self.space)
            .map(|x| x.id)
            .collect()
    }
}

/// Another window's own part of `Tabs`, while it is not the active one.
#[derive(Default)]
struct WinTabs {
    id: u32,
    active: Option<u32>,
    last_normal: Option<u32>,
    space: u32,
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
    pub pinned: bool,
}

/// Open the database, restore the saved tabs and decide the first page. `start_arg` is a URL
/// from the command line, `default_url` what an empty session shows (None: the new-tab state).
pub fn init(
    db_path: &std::path::Path,
    start_arg: Option<String>,
    default_url: Option<String>,
) -> Startup {
    let mut pinned = false;
    let mut restored: Vec<TabRow> = Vec::new();
    let mut favorites: Vec<rimba_store::FavoriteRow> = Vec::new();
    let mut fav_shown: Option<u32> = None;
    let mut saved_splits = String::new();
    let mut saved_tab_windows = String::new();
    let mut saved_windows = String::new();
    let mut saved: HashMap<&str, String> = HashMap::new();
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
            saved_splits = store.get_state("splits").unwrap_or_default();
            saved_tab_windows = store.get_state("tab_windows").unwrap_or_default();
            saved_windows = store.get_state("windows").unwrap_or_default();
            for k in [
                "spaces",
                "space_now",
                "tab_spaces",
                "tab_names",
                "space_last",
                "fav_spaces",
            ] {
                saved.insert(k, store.get_state(k).unwrap_or_default());
            }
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
    let saved = |k: &str| saved.get(k).map_or("", |v| v.as_str());
    let all_spaces = spaces::decode(saved("spaces"));
    let known: Vec<u32> = all_spaces.iter().map(|s| s.id).collect();
    crate::favorites::load(favorites, saved("fav_spaces"), &known);
    with_tabs(|t| {
        t.store = store;
        t.space = saved("space_now")
            .parse()
            .ok()
            .filter(|s| known.contains(s))
            .unwrap_or(known[0]);
        t.spaces = all_spaces;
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
        let ids: Vec<u32> = t.list.iter().map(|x| x.id).collect();
        spaces::restore(t, saved("tab_spaces"), saved("tab_names"), &ids);
        // The favorite that was shown at quit is shown again; its page is opened now.
        let shown_fav = fav_shown.and_then(crate::favorites::url_of);
        if let Some(url) = start_arg {
            // A start URL opens as a new active tab after the restored ones.
            active_id = Some(t.new_tab(&url));
        } else if let (Some(fav), Some(url)) = (fav_shown, shown_fav) {
            let id = t.new_fav_tab(fav, crate::favorites::space_of(fav), &url);
            if let Some(tab) = t.tab(id) {
                tab.restored = true;
            }
            active_id = Some(id);
        } else if let (true, Some(url)) = (t.list.is_empty(), &default_url) {
            active_id = Some(t.new_tab(url));
        } else if active_id.is_none() {
            active_id = t.here().first().copied();
            active_id = active_id.or_else(|| t.list.first().map(|x| x.id));
        }
        t.active = active_id;
        t.last_normal = active_id.filter(|id| !t.is_fav_tab(*id));
        // Saved with the tabs' positions in the saved list; now with their ids.
        t.splits = decode_splits(&saved_splits, &ids);
        restore_windows(t, &saved_tab_windows, &saved_windows, &ids);
        spaces::restore_last(t, saved("space_last"), &ids);
        if let Some(a) = t.active {
            t.enter_space(a);
        }
    });
    // The first page is made once the window exists (`on_main_window_created`).
    with_tabs(|t| {
        t.first = t
            .active
            .and_then(|id| t.tab(id).map(|x| (id, x.url.clone())));
    });
    Startup { pinned }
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

/// Which window each saved tab is in, in the order of `rows`: "0,0,1". Kept in `ui_state`, not in
/// the tabs table, so an older Rimba still opens the database (a new column would need a schema
/// version it refuses).
fn encode_tab_windows(t: &Tabs) -> String {
    t.list
        .iter()
        .filter(|x| !x.url.is_empty() && x.url != "about:blank")
        .map(|x| x.window.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// Every window but the first, one per line: "id x y width height maximised active-tab-position",
/// and a first line "focused <id>".
fn encode_windows(t: &Tabs) -> String {
    let saved: Vec<(u32, u32)> = t
        .list
        .iter()
        .filter(|x| !x.url.is_empty() && x.url != "about:blank")
        .map(|x| (x.id, x.window))
        .collect();
    let pos = |id: Option<u32>| {
        id.and_then(|i| saved.iter().position(|s| s.0 == i))
            .map_or(-1, |p| p as i64)
    };
    let mut lines = vec![format!("focused {}", t.win)];
    for id in views::window_ids() {
        let Some(w) = views::window_of(id) else {
            continue;
        };
        let b = crate::platform::window_bounds(&w).unwrap_or_else(|| w.bounds_in_screen());
        let active = if id == t.win {
            t.active
        } else {
            t.wins.iter().find(|x| x.id == id).and_then(|x| x.active)
        };
        lines.push(format!(
            "{id} {} {} {} {} {} {}",
            b.x,
            b.y,
            b.width,
            b.height,
            (w.is_maximized() == 1) as u8,
            pos(active)
        ));
    }
    lines.join("\n")
}

/// Swap every tab in `n` through `map` (old id to new id), in one pass.
fn renumber(
    n: &crate::split::Node,
    map: &dyn Fn(u32) -> Option<u32>,
) -> Option<crate::split::Node> {
    use crate::split::Node;
    Some(match n {
        Node::Tab(t) => Node::Tab(map(*t)?),
        Node::Split { dir, frac, a, b } => Node::Split {
            dir: *dir,
            frac: *frac,
            a: Box::new(renumber(a, map)?),
            b: Box::new(renumber(b, map)?),
        },
    })
}

/// The splits as text for the session: one line per split, each tab as its position among the
/// saved tabs (`rows`).
fn encode_splits(t: &Tabs) -> String {
    let saved: Vec<u32> = t
        .list
        .iter()
        .filter(|x| !x.url.is_empty() && x.url != "about:blank")
        .map(|x| x.id)
        .collect();
    let pos = |id: u32| saved.iter().position(|s| *s == id).map(|p| p as u32);
    t.splits
        .iter()
        .filter_map(|n| renumber(n, &pos))
        .map(|n| n.encode())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The last session's windows: each restored tab back in its window, and the windows other than
/// the first made once it exists (`on_main_window_created`). A start URL, or anything that does
/// not read back, leaves everything in the first window.
fn restore_windows(t: &mut Tabs, tab_windows: &str, windows: &str, ids: &[u32]) {
    let wins: Vec<u32> = tab_windows
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap_or(0))
        .collect();
    if wins.is_empty() || wins.len() != ids.len() || !views::MANY_WINDOWS {
        return;
    }
    let mut known: Vec<(u32, Rect, bool, i64)> = Vec::new();
    let mut focused = 0u32;
    for line in windows.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.first() == Some(&"focused") {
            focused = f.get(1).and_then(|v| v.parse().ok()).unwrap_or(0);
            continue;
        }
        let n: Vec<i64> = f.iter().filter_map(|v| v.parse().ok()).collect();
        if n.len() == 7 {
            let r = Rect {
                x: n[1] as i32,
                y: n[2] as i32,
                width: n[3] as i32,
                height: n[4] as i32,
            };
            known.push((n[0] as u32, r, n[5] == 1, n[6]));
        }
    }
    let mut wins: Vec<u32> = wins
        .into_iter()
        .map(|w| if known.iter().any(|x| x.0 == w) { w } else { 0 })
        .collect();
    // The first window was closed before the quit (or its last tab moved out): the window that
    // had the keyboard (else the first tab's) takes its place, or the start would open an empty
    // window beside the person's own.
    if !wins.contains(&0) {
        let take = if wins.contains(&focused) {
            focused
        } else {
            wins[0]
        };
        for w in wins.iter_mut().filter(|w| **w == take) {
            *w = 0;
        }
        for k in known.iter_mut().filter(|k| k.0 == 0) {
            k.0 = u32::MAX; // a stale line for the old first window
        }
        for k in known.iter_mut().filter(|k| k.0 == take) {
            k.0 = 0;
        }
        if focused == take {
            focused = 0;
        }
    }
    for (k, id) in ids.iter().enumerate() {
        if let Some(x) = t.tab(*id) {
            x.window = wins[k];
        }
    }
    let main = known.iter().find(|k| k.0 == 0).cloned();
    // The first window's active tab must be one of its own: the one it had, else its first.
    if t.active
        .is_some_and(|a| t.tab(a).is_some_and(|x| x.window != 0))
    {
        let saved = main
            .as_ref()
            .and_then(|m| usize::try_from(m.3).ok())
            .and_then(|p| ids.get(p).copied())
            .filter(|a| t.list.iter().any(|x| x.id == *a && x.window == 0));
        t.active = saved.or_else(|| t.list.iter().find(|x| x.window == 0).map(|x| x.id));
    }
    // Its place, when there are other windows to come back with it.
    if wins.iter().any(|w| *w != 0) {
        t.restore_main = main.map(|m| (m.1, m.2));
    }
    for (id, r, max, active) in known.into_iter().filter(|k| k.0 != 0 && k.0 != u32::MAX) {
        if !t.list.iter().any(|x| x.window == id) {
            continue;
        }
        let active = usize::try_from(active)
            .ok()
            .and_then(|p| ids.get(p).copied())
            .filter(|a| t.list.iter().any(|x| x.id == *a && x.window == id));
        t.wins.push(WinTabs {
            id,
            active,
            last_normal: active,
            space: 0,
        });
        let there = active.or_else(|| t.list.iter().find(|x| x.window == id).map(|x| x.id));
        let now = t.space;
        let space = there.and_then(|a| t.tab(a)).map_or(now, |x| x.space);
        if let Some(w) = t.wins.last_mut() {
            w.space = space;
        }
        t.restore_wins.push((id, r, max));
        t.next_win = t.next_win.max(id + 1);
    }
    t.focused_win = if t.restore_wins.iter().any(|w| w.0 == focused) {
        focused
    } else {
        0
    };
}

/// `encode_splits` read back, positions turned into the restored tabs' `ids`; a split naming a
/// tab that is not there, or one already in another split, is dropped.
fn decode_splits(text: &str, ids: &[u32]) -> Vec<crate::split::Node> {
    let id = |p: u32| ids.get(p as usize).copied();
    let mut out: Vec<crate::split::Node> = Vec::new();
    for n in text.lines().filter_map(crate::split::Node::decode) {
        let Some(n) = renumber(&n, &id).filter(|n| n.is_split()) else {
            continue;
        };
        if !n.tabs().iter().any(|t| out.iter().any(|a| a.contains(*t))) {
            out.push(n);
        }
    }
    out
}

pub fn save_now() {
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
            .and_then(|_| store.set_state("splits", &encode_splits(t)))
            .and_then(|_| store.set_state("tab_windows", &encode_tab_windows(t)))
            .and_then(|_| store.set_state("windows", &encode_windows(t)))
            .and_then(|_| {
                store.set_state(
                    "fav_shown",
                    &shown_fav.map(|f| f.to_string()).unwrap_or_default(),
                )
            })
            .and_then(|_| {
                spaces::state(t)
                    .iter()
                    .try_for_each(|(k, v)| store.set_state(k, v))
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

/// The address favorite `fav`'s loaded page is at now.
pub fn fav_tab_url(fav: u32) -> Option<String> {
    with_tabs(|t| {
        t.favtabs
            .iter()
            .find(|x| x.fav == Some(fav))
            .map(|x| x.url.clone())
    })
}

/// Open favorite `fav` at `url` as its own tab (outside the list) and show it.
pub fn open_fav(fav: u32, space: u32, url: &str) {
    let id = with_tabs(|t| t.new_fav_tab(fav, space, url));
    activate(id);
}

/// A normal tab's address, title (or its own name) and icon (None for a favorite's tab or an unknown id).
pub fn normal_tab(id: u32) -> Option<(String, String, String)> {
    with_tabs(|t| {
        let i = t.index_of(id)?;
        let x = &t.list[i];
        Some((
            x.url.clone(),
            x.shown_title().to_string(),
            x.favicon.clone(),
        ))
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

/// The page of favorite `fav` becomes a normal tab at place `at` of its space's list: it keeps its
/// window, page, mute and place on screen. Returns the tab, or None when the favorite has no tab.
pub fn unmake_fav(fav: u32, at: usize) -> Option<u32> {
    with_tabs(|t| {
        let i = t.favtabs.iter().position(|x| x.fav == Some(fav))?;
        let mut tab = t.favtabs.remove(i);
        tab.fav = None;
        let id = tab.id;
        t.insert_at(tab, at);
        if t.active == Some(id) {
            t.last_normal = Some(id);
        }
        Some(id)
    })
}

/// A normal tab at `url` that is not opened yet (its page loads when it is shown), at place `at`
/// of space `space`'s list.
pub fn add_unopened(url: &str, title: &str, favicon: &str, space: u32, at: usize) -> u32 {
    with_tabs(|t| {
        let mut tab = t.make_tab(url);
        tab.title = title.to_string();
        tab.favicon = favicon.to_string();
        tab.space = space;
        let id = tab.id;
        t.insert_at(tab, at);
        id
    })
}

/// Write the tab list to the database now, not after the usual moment.
pub fn save() {
    save_now();
}

/// What a favorite's tile shows of its page.
pub struct FavState {
    pub fav: u32,
    /// It has a window (a favorite's tab exists before its window does).
    pub loaded: bool,
    /// It is the page shown.
    pub active: bool,
    pub audible: bool,
    pub muted: bool,
}

/// Every favorite that has a tab.
pub fn fav_states() -> Vec<FavState> {
    with_tabs(|t| {
        t.favtabs
            .iter()
            .filter_map(|x| {
                Some(FavState {
                    fav: x.fav?,
                    loaded: x.browser.is_some(),
                    active: t.active == Some(x.id),
                    audible: !x.audible.is_empty(),
                    muted: x.muted,
                })
            })
            .collect()
    })
}

/// Send the list tab `id` is in: its row, or its favorite's tile.
fn emit_of(id: u32) {
    if with_tabs(|t| t.is_fav_tab(id)) {
        crate::favorites::emit(false);
    } else {
        emit_list();
    }
}

/// Every tab's browser (favorites' too), for a change that reaches all pages.
pub fn all_browsers() -> Vec<Browser> {
    with_tabs(|t| {
        t.list
            .iter()
            .chain(t.favtabs.iter())
            .filter_map(|x| x.browser.clone())
            .collect()
    })
}

pub fn with_tab_browser(id: u32, f: impl FnOnce(&mut Browser)) {
    let browser = with_tabs(|t| t.tab(id).and_then(|x| x.browser.clone()));
    if let Some(mut b) = browser {
        f(&mut b);
    }
}

pub fn emit_list() {
    let mut payload = with_tabs(|t| TabsList {
        groups: t
            .splits
            .iter()
            .filter(|n| {
                n.tabs()
                    .iter()
                    .any(|id| t.list.iter().any(|x| x.id == *id && x.window == t.win))
            })
            .map(|n| {
                use crate::split::{Dir, Node};
                let mut tabs = n.tabs();
                tabs.sort_by_key(|x| t.index_of(*x).unwrap_or(usize::MAX));
                let layout = match n {
                    Node::Split { dir, a, b, .. } if !a.is_split() && !b.is_split() => {
                        if *dir == Dir::Row { "row" } else { "column" }
                    }
                    _ => "mixed",
                };
                messages::TabGroup {
                    tabs,
                    layout: layout.into(),
                }
            })
            .collect(),
        active: t.active,
        spaces: spaces::infos(t),
        space: t.space,
        tabs: t
            .list
            .iter()
            .filter(|x| x.window == t.win)
            .map(|x| TabInfo {
                id: x.id,
                title: x.shown_title().to_string(),
                url: x.url.clone(),
                favicon: x.favicon.clone(),
                space: x.space,
                loading: x.loading,
                loaded: x.browser.is_some(),
                audible: !x.audible.is_empty(),
                muted: x.muted,
            })
            .collect(),
    });
    // Settings is a tab of its own while it is open or left in the list.
    if crate::settingsview::listed() {
        payload.tabs.push(TabInfo {
            id: crate::settingsview::TAB_ID,
            title: "Settings".into(),
            url: "rimba://settings".into(),
            favicon: String::new(),
            space: payload.space,
            loading: false,
            loaded: true,
            audible: false,
            muted: false,
        });
        if crate::settingsview::is_open() {
            payload.active = Some(crate::settingsview::TAB_ID);
        }
    }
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

/// The window's title (the title bar, the taskbar): the shown page's title, "Settings" or "Box"
/// while one of those is open, "Rimba" with no page.
pub fn set_window_title(title: &str) {
    let open = views::with_ui(|ui| {
        if ui.settings_open {
            Some("Settings")
        } else if ui.box_open {
            Some("Box")
        } else {
            None
        }
    });
    let t = match open {
        Some(t) => t,
        None if title.is_empty() || views::shown_tab().is_none() => "Rimba",
        None => title,
    };
    views::with_window(|w| w.set_title(Some(&CefString::from(t))));
}

/// The window's title again for the state it is in now (Settings or the Box opened or closed).
pub fn refresh_window_title() {
    let title = with_tabs(|t| t.active.and_then(|id| t.tab(id)).map(|x| x.title.clone()));
    set_window_title(&title.unwrap_or_default());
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
    let (active, visited) = with_tabs(|t| {
        let mut visited = None;
        if let Some(x) = t.tab(tab) {
            x.title = title.clone();
            // The page was recorded as a visit already: its row gets the title that arrived.
            if x.visited.as_deref() == Some(without_fragment(&x.url)) {
                visited = x.visited.clone();
            }
        }
        (t.active == Some(tab), visited)
    });
    if let Some(url) = visited {
        crate::cmdbar::set_title(&url, &title);
    }
    if active {
        // The title bar shows the shown page's title.
        set_window_title(&title);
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
        self.audible.clear();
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
    let was_audible = with_tabs(|t| {
        t.tab(tab).is_some_and(|x| {
            let was = !x.audible.is_empty();
            x.load_started(transition);
            was
        })
    });
    if was_audible {
        emit_of(tab);
    }
}

/// A frame of the tab's page started (`on`) or stopped making sound.
pub fn on_audio(tab: u32, on: bool, key: &str) {
    let changed = with_tabs(|t| {
        t.tab(tab).is_some_and(|x| {
            let was = !x.audible.is_empty();
            if on {
                x.audible.insert(key.to_string());
            } else {
                x.audible.remove(key);
            }
            was != !x.audible.is_empty()
        })
    });
    if changed {
        emit_of(tab);
    }
}

/// Mutes the tab's sound, or turns it back on.
pub fn set_muted(tab: u32, muted: bool) {
    let browser = with_tabs(|t| {
        t.tab(tab).map(|x| {
            x.muted = muted;
            x.browser.clone()
        })
    });
    let Some(browser) = browser else { return };
    if let Some(h) = browser.and_then(|b| b.host()) {
        h.set_audio_muted(muted as i32);
    }
    emit_of(tab);
}

/// The main page could not be loaded (the error page, and its title, are not history).
/// `stopped`: the load ended before it began and the page before it is still there.
pub fn on_load_error(tab: u32, stopped: bool) {
    with_tabs(|t| {
        if let Some(x) = t.tab(tab) {
            x.typed = false;
            if stopped {
                return;
            }
            x.load_failed = true;
            x.visited = None;
        }
    });
}

/// A tab's main page finished loading `url`: record the visit, unless it is not a web page, it
/// failed (a network error, or an HTTP error status) or it is not a new visit.
pub fn on_load_end(tab: u32, url: &str, status: i32) {
    // A predicted page is not a visit until it is opened (`adopt_prerender`).
    if with_tabs(|t| {
        let pre = t.is_pre(tab);
        if pre {
            t.pre_done = Some((url.to_string(), status));
        }
        pre
    }) {
        return;
    }
    if views::shown_tabs().contains(&tab) {
        thumbs::soon();
    }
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

/// A tab's page browser exists now (`on_after_created`): its window is a child of Rimba's
/// window. The active tab's is shown; any other one is hidden.
pub fn on_browser_created(tab: u32, browser: &Browser) {
    let xid = browser.host().map_or(0, |h| h.xid());
    let id = browser.identifier();
    // A browser made with the page's client while the tab already has its page: an extra one
    // (DevTools, should `on_before_dev_tools_popup` not have given it a client of its own), kept
    // like a popup's and closed at quit, never the tab's page, or closing it would close the tab.
    let extra = with_tabs(|t| {
        t.tab(tab)
            .is_some_and(|x| !x.creating && x.browser_id.is_some_and(|b| b != id))
    });
    if extra {
        eprintln!("[tabs] tab {tab}: browser {id} is not its page (DevTools), kept apart");
        return on_popup_browser_created(browser);
    }
    let known = with_tabs(|t| {
        t.alive += 1;
        t.by_browser.insert(id, tab);
        let active = t.active == Some(tab);
        match t.tab(tab) {
            Some(x) => {
                x.browser = Some(browser.clone());
                x.xid = xid;
                x.origin = x.window;
                x.creating = false;
                x.browser_id = Some(id);
                x.sleeping = false;
                x.audible.clear();
                crate::youtube_ads::attach(browser);
                if x.muted {
                    if let Some(h) = browser.host() {
                        h.set_audio_muted(1);
                    }
                }
                Some(active)
            }
            None => None,
        }
    });
    match known {
        // Closed while its browser was being made.
        None => {
            with_tabs(|t| t.closing.insert(tab));
            if let Some(h) = browser.host() {
                h.close_browser(1);
            }
        }
        Some(true) => present(Some(tab)),
        // A pane of the split shown now: shown with it.
        Some(false) if views::shown_tabs().contains(&tab) => present(active_id()),
        Some(false) => park(tab),
    }
    emit_list();
}

/// A tab's page browser is gone (`on_before_close`). Rimba closed it (a tab closed, a tab put
/// to sleep, a quit), or the page closed itself (`window.close()`), which closes that tab only.
pub fn on_browser_closed(tab: u32, browser_id: i32) {
    // An extra browser made with the page's client (DevTools, `on_browser_created`).
    if with_tabs(|t| {
        t.popup_browsers
            .iter()
            .any(|b| b.identifier() == browser_id)
    }) {
        return on_popup_browser_closed(browser_id);
    }
    // The predicted page closed itself (`window.close()`) while hidden: it just goes.
    if with_tabs(|t| {
        let i = t
            .pre
            .iter()
            .position(|x| x.id == tab && x.browser_id == Some(browser_id))?;
        t.pre.remove(i);
        t.pre_done = None;
        t.by_browser.remove(&browser_id);
        Some(())
    })
    .is_some()
    {
        return after_browser_gone();
    }
    let (kind, slept, closed_tab) = with_tabs(|t| {
        t.by_browser.remove(&browser_id);
        let count = t.list.len() + t.favtabs.len();
        let closing = t.closing.remove(&tab);
        let mut slept = false;
        let mut ours = false;
        if let Some(x) = t.tab(tab) {
            if x.browser_id == Some(browser_id) {
                ours = true;
                x.browser = None;
                x.xid = 0;
                x.browser_id = None;
                x.probing = false;
                slept = x.sleeping;
            }
        }
        // A tab that is not in the list any more was closed by Rimba.
        let page_close = ours && !slept;
        (
            classify_close(t.quitting, closing || !page_close, count, page_close),
            slept,
            // Rimba closed it (`close_tab`): its page is gone, the tab goes now.
            closing && ours && !slept && !t.quitting,
        )
    });
    if views::shown_tab() == Some(tab) && !matches!(kind, CloseRequest::CloseTab) && !closed_tab {
        // Its page was the one shown (a quit): nothing is shown now.
        views::set_active(None, 0, None);
    }
    match kind {
        CloseRequest::Plain if closed_tab => close_tab(tab, false),
        CloseRequest::Plain => {}
        CloseRequest::CloseTab => {
            eprintln!("[tabs] tab {tab}: its page closed it, closing that tab only");
            close_tab(tab, false);
        }
        CloseRequest::Quit => {
            eprintln!("[tabs] tab {tab}: its page closed the last tab, quitting");
            quit();
        }
    }
    if slept {
        emit_list();
    }
    after_browser_gone();
}

/// The X windows of every page that exists (children of Rimba's window).
pub fn page_xids() -> Vec<u64> {
    with_tabs(|t| {
        t.list
            .iter()
            .chain(t.favtabs.iter())
            .map(|x| x.xid)
            .filter(|x| *x != 0)
            .collect()
    })
}

/// A page that is not the shown one: its window is marked hidden and unmapped, so Chromium counts
/// it hidden and throttles it. CEF maps a new page's window after `on_after_created`, so the hide is repeated
/// once that has happened (the window was made outside the visible area, it never covers the
/// shown page).
fn park(tab: u32) {
    hide_page(tab);
    for ms in [0, 100, 400] {
        crate::bridge::post_ui_delayed(ms, move || {
            if !views::is_shown(tab) {
                hide_page(tab);
            }
        });
    }
    refocus();
}

fn hide_page(tab: u32) {
    let xid = with_tabs(|t| t.tab(tab).map_or(0, |x| x.xid));
    if xid != 0 {
        crate::xsurface::set_net_hidden(xid, true);
        crate::xsurface::unmap(xid);
    }
}

/// Where the first window goes at the start, when the last session had several windows.
pub fn take_restore_main() -> Option<(Rect, bool)> {
    with_tabs(|t| t.restore_main.take())
}

/// Rimba's window exists: the panels go in it, then the first page (or the new-tab state).
pub fn on_main_window_created(window: Window) {
    with_tabs(|t| t.window = Some(window.clone()));
    views::set_window(&window);
    match with_tabs(|t| t.first.take()) {
        Some((id, url)) => {
            with_tabs(|t| {
                if let Some(x) = t.tab(id) {
                    x.creating = true;
                }
            });
            create_page(&url, id, true);
        }
        None => show_empty(),
    }
    crate::window::first_page();
    // The last session's other windows, then the one that had the keyboard.
    let wins = with_tabs(|t| std::mem::take(&mut t.restore_wins));
    let focused = with_tabs(|t| t.focused_win);
    for (id, r, max) in wins {
        crate::window::open_window(id, Some(r), max);
    }
    if focused != 0 {
        crate::bridge::post_ui_delayed(1500, move || {
            if let Some(w) = views::window_of(focused) {
                w.activate();
            }
        });
    }
}

pub fn on_main_window_destroyed() {
    eprintln!("[tabs] window closed: quitting");
    crate::vault_server::stop();
    // The window is gone and the session saved: a Rimba with no window must never stay (it holds
    // the profile, so the next start could not open). Anything still open after 8 s is cut short.
    let _ = std::thread::Builder::new()
        .name("quit-guard".into())
        .spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(8));
            eprintln!("[tabs] still running 8 s after the window closed: exiting");
            crate::platform::exit_now()
        });
    with_tabs(|t| t.window = None);
    views::close_overlays();
    quit_message_loop();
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
    with_tabs(|t| t.popups.retain(|p| p.xid() != window.xid()));
    after_browser_gone();
}

/// Whether the window manager's active window is a popup's or DevTools' window (Rimba's process,
/// but not one of Rimba's own windows).
fn popup_active() -> bool {
    let xid = crate::platform::own_active_xid();
    if xid == 0 {
        return false;
    }
    if xid == crate::extensions::popup_xid() {
        return true;
    }
    with_tabs(|t| {
        t.popups.iter().any(|w| w.xid() == xid)
            || t.popup_browsers
                .iter()
                .any(|b| b.host().is_some_and(|h| h.xid() == xid))
    })
}

/// The window CEF made for a popup or DevTools gets Rimba's icon, and `title` when there is one.
pub fn dress_popup(browser: &Browser, title: Option<&str>) {
    let mut browser = browser.clone();
    let Some(window) = browser_view_get_for_browser(Some(&mut browser)).and_then(|v| v.window())
    else {
        return;
    };
    match title {
        Some(t) => window.set_title(Some(&CefString::from(t))),
        None => crate::platform::set_window_icon(&window),
    }
}

/// A popup browser exists (a page's `window.open` with features, in a window CEF made).
pub fn on_popup_browser_created(browser: &Browser) {
    // Its window is there once CEF is done with this call.
    let id = browser.identifier();
    crate::bridge::post_ui(move || {
        let made = with_tabs(|t| {
            t.popup_browsers
                .iter()
                .find(|b| b.identifier() == id)
                .cloned()
        });
        if let Some(b) = made {
            dress_popup(&b, None);
        }
    });
    let quitting = with_tabs(|t| {
        t.alive += 1;
        t.popup_browsers.push(browser.clone());
        t.quitting
    });
    if quitting {
        if let Some(h) = browser.host() {
            h.close_browser(1);
        }
    }
}

pub fn on_popup_browser_closed(browser_id: i32) {
    with_tabs(|t| t.popup_browsers.retain(|b| b.identifier() != browser_id));
    after_browser_gone();
}

fn after_browser_gone() {
    // A hidden window that held only moved pages: when none is left, it closes for real.
    let done: Vec<Window> = with_tabs(|t| {
        let alive: Vec<u32> = t
            .list
            .iter()
            .chain(t.favtabs.iter())
            .filter(|x| x.browser.is_some() || x.creating)
            .map(|x| x.origin)
            .collect();
        let (gone, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut t.zombies)
            .into_iter()
            .partition(|(id, _)| !alive.contains(id));
        t.zombies = keep;
        gone.into_iter().map(|(_, w)| w).collect()
    });
    for w in done {
        w.close();
    }
    let finished = with_tabs(|t| {
        t.alive = t.alive.saturating_sub(1);
        t.quitting && t.alive == 0
    });
    if finished {
        finish_quit();
    }
}

/// Everything closed during a quit: the window closes, and with it the message loop.
fn finish_quit() {
    eprintln!("[tabs] last page closed: quitting");
    views::close_overlays();
    let guests = crate::extensions::guests();
    if guests == 0 {
        return close_all_windows();
    }
    // The vault's pages go first: they live in Rimba's window.
    eprintln!("[tabs] quit: waiting for {guests} page(s) of the vault");
    WAITS_FOR_GUESTS.set(true);
    crate::bridge::post_ui_delayed(GUEST_GRACE_MS, || {
        if WAITS_FOR_GUESTS.get() {
            eprintln!("[tabs] quit: the vault's pages are still open, quitting anyway");
            guests_gone();
        }
    });
}

/// How long a quit waits for the vault's pages.
const GUEST_GRACE_MS: i64 = 2000;

thread_local! {
    static WAITS_FOR_GUESTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The last of the vault's pages has closed.
pub fn guests_gone() {
    if WAITS_FOR_GUESTS.replace(false) {
        close_all_windows();
    }
}

fn close_all_windows() {
    let mut windows: Vec<Window> = views::window_ids()
        .into_iter()
        .filter_map(views::window_of)
        .collect();
    windows.extend(
        with_tabs(|t| std::mem::take(&mut t.zombies))
            .into_iter()
            .map(|(_, w)| w),
    );
    if windows.is_empty() {
        return quit_message_loop();
    }
    for w in windows {
        w.close();
    }
}

/// What a close means. A page's own `window.close()` closes only its tab, unless it is the last
/// tab (then Rimba quits, as closing the last window always has); the window's own close (the
/// window manager: the title bar, Alt+F4, the taskbar) quits. Rimba's own closes (Ctrl+W, the
/// sidebar's close button, sleeping, a quit in progress) are plain.
#[derive(Debug, PartialEq, Eq)]
enum CloseRequest {
    /// A tab closed by Rimba itself, or a page closing during a quit.
    Plain,
    /// A page closed its own tab; the others stay.
    CloseTab,
    /// The window manager closed the window, or a page closed the last tab: quit.
    Quit,
}

fn classify_close(
    quitting: bool,
    closing: bool,
    tab_count: usize,
    page_initiated: bool,
) -> CloseRequest {
    if quitting || closing {
        CloseRequest::Plain
    } else if page_initiated && tab_count > 1 {
        CloseRequest::CloseTab
    } else {
        CloseRequest::Quit
    }
}

/// The window got a close request (`can_close`): the window manager's, or Rimba's own once every
/// page has closed. True when the window may close now.
pub fn on_window_close_request() -> bool {
    let (quitting, alive) = with_tabs(|t| (t.quitting, t.alive));
    if quitting && WAITS_FOR_GUESTS.get() {
        return false;
    }
    if quitting && alive == 0 {
        return true;
    }
    match classify_close(quitting, false, 0, false) {
        CloseRequest::Quit => {
            eprintln!("[tabs] window manager close request, quitting");
            start_quit();
        }
        CloseRequest::Plain | CloseRequest::CloseTab => {}
    }
    with_tabs(|t| t.quitting && t.alive == 0)
}

/// Rimba's own quit (Ctrl+Q, the sidebar's close button).
pub fn quit() {
    if with_tabs(|t| t.quitting) {
        return;
    }
    start_quit();
}

/// Save the session, then close every page and popup; the window closes when they have.
fn start_quit() {
    // A Rimba started while this one is still closing waits for it (see `main::wait_for_quit`).
    let _ = std::fs::write(
        crate::app::data_dir().join(crate::QUITTING),
        std::process::id().to_string(),
    );
    drop_prerender();
    let (pages, popups, popup_browsers) = with_tabs(|t| {
        t.quitting = true;
        let pages: Vec<Browser> = t
            .list
            .iter()
            .chain(t.favtabs.iter())
            .filter_map(|x| x.browser.clone())
            .collect();
        (pages, t.popups.clone(), t.popup_browsers.clone())
    });
    save_now();
    eprintln!(
        "[tabs] quit: session saved, closing {} page(s) and {} popup(s)",
        pages.len(),
        popups.len() + popup_browsers.len()
    );
    for b in pages.iter().chain(popup_browsers.iter()) {
        if let Some(h) = b.host() {
            h.close_browser(0);
        }
    }
    for w in popups {
        w.close();
    }
    // Nothing left to wait for (no page and no popup).
    if with_tabs(|t| t.alive == 0) {
        crate::bridge::post_ui(finish_quit);
        return;
    }
    // A page that does not close (one held by an unload dialog) must not keep Rimba alive.
    crate::bridge::post_ui_delayed(QUIT_GRACE_MS, || {
        if with_tabs(|t| t.quitting && t.alive > 0) {
            eprintln!("[tabs] quit: pages still open after {QUIT_GRACE_MS} ms, quitting anyway");
            views::close_overlays();
            quit_message_loop();
        }
    });
}

/// Show tab `id`'s page in the window (None: the new-tab state, no page). Its window is put at
/// the card, mapped on top of the other pages (the panels stay above it), and the page shown
/// before is unmapped. No top-level window is mapped, moved or hidden.
fn present(id: Option<u32>) {
    let old_shown = views::shown_tabs();
    // The pages as they are left, while they still show.
    if id.is_none_or(|i| !old_shown.contains(&i)) {
        thumbs::take_shown();
    }
    let (xid, browser) = id
        .and_then(|i| with_tabs(|t| t.tab(i).map(|x| (x.xid, x.browser.clone()))))
        .unwrap_or((0, None));
    // Split view: the other panes of the tab's split are shown with it (made first if they have
    // no page yet; `on_browser_created` shows them once they do).
    let split = id.and_then(|i| with_tabs(|t| t.split_of(i).cloned()));
    let mut panes: Vec<(u32, u64)> = Vec::new();
    if let (Some(n), Some(i)) = (&split, id) {
        for p in n.tabs().into_iter().filter(|p| *p != i) {
            let (pxid, make) = with_tabs(|t| match t.tab(p) {
                Some(x) if x.browser.is_some() && !x.sleeping => (x.xid, None),
                Some(x) if !x.creating && !x.sleeping => {
                    x.creating = true;
                    (0, Some(x.url.clone()))
                }
                _ => (0, None),
            });
            if let Some(url) = make {
                create_page(&url, p, false);
            }
            panes.push((p, pxid));
        }
    }
    views::set_split(split.filter(|_| xid != 0), panes.clone());
    views::forget_page_place();
    views::set_active(browser.as_ref(), xid, id.filter(|_| xid != 0));
    let now_shown: Vec<u64> = std::iter::once(xid)
        .chain(panes.iter().map(|p| p.1))
        .filter(|x| *x != 0)
        .collect();
    for (p, pxid) in &panes {
        if *pxid != 0 {
            crate::xsurface::show_child(*pxid);
        }
        with_tabs(|t| {
            if let Some(x) = t.tab(*p) {
                x.last_shown = Instant::now();
            }
        });
    }
    if xid != 0 {
        // `set_active` placed it (the layout); now on top of the other pages.
        crate::xsurface::show_child(xid);
        views::on_host_restack();
    }
    for o in old_shown {
        let old_xid = with_tabs(|t| t.tab(o).map_or(0, |x| x.xid));
        if old_xid != 0 && !now_shown.contains(&old_xid) {
            crate::xsurface::set_net_hidden(old_xid, true);
            crate::xsurface::unmap(old_xid);
        }
    }
    with_tabs(|t| {
        let now = Instant::now();
        let prev = t.active;
        for i in [prev, id].into_iter().flatten() {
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
    refocus();
    log_switch();
    thumbs::soon();
}

/// Keyboard focus for the active page, or for the sidebar while it is being edited.
pub fn refocus() {
    refocus_try(3);
}

/// A hidden page (`xid`) was just made: Chromium gives a new page the keyboard, and with it on a
/// page nobody sees no key did anything until the shown page was clicked. Whenever `xid` has it in
/// the next seconds, it goes back to where it belongs.
pub fn keep_focus_from(xid: u64) {
    for ms in [0, 50, 150, 400, 1000, 2500, 5000] {
        crate::bridge::post_ui_delayed(ms, move || {
            if xid != 0 && crate::xsurface::focus_chain().contains(&xid) {
                eprintln!("[focus] a hidden page had the keyboard: taken back");
                refocus();
            }
        });
    }
}

/// `refocus`, retried a few times 100 ms apart while another application looks active: after an
/// overlay closes the window manager may not have handed the focus back yet. A real switch to
/// another app stays foreign through the retries, and Rimba does not take the focus.
fn refocus_try(left: u32) {
    // A window of Rimba's own that is not one of its windows (DevTools, a sign-in popup) has the
    // keyboard: it keeps it. Taking it back for the page made KWin activate Rimba's window, the
    // DevTools window took the activation back, and each activation of Rimba's window refocused
    // again: tens of thousands of times, Rimba froze (tools/e2e/kwin/devtools_focus.py).
    if popup_active() {
        return;
    }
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
    let (hold, sb, sbv) =
        views::with_ui(|ui| (ui.hold, ui.sidebar_win.clone(), ui.sidebar.clone()));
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
    views::focus_page();
}

fn log_switch() {
    if let Some(started) = with_tabs(|t| t.activate_started.take()) {
        eprintln!(
            "[timing] tab switch {:.1} ms (command to new page shown and focused)",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}

// ------------------------------------------------------------------ commands

/// Make tab `id`'s page browser. When it cannot be made the tab is not left `creating`, so a
/// later `activate` tries again.
fn create_page(url: &str, id: u32, show: bool) {
    if !views::create_page_browser(url, id, show) {
        eprintln!("[tabs] tab {id}: cannot create its page");
        with_tabs(|t| {
            if let Some(x) = t.tab(id) {
                x.creating = false;
            }
        });
    }
}

/// Activate a tab. Its browser is created first if the tab was restored and never opened, or
/// is sleeping.
pub fn activate(id: u32) {
    // A tab of another window: a favorite (one page, shown in whichever window opens it) comes
    // into this one; another window's own tab is shown there, in its window.
    let here = views::active_window();
    if let Some((win, fav)) = with_tabs(|t| t.tab(id).map(|x| (x.window, x.fav.is_some()))) {
        if win != here && views::window_ids().contains(&win) {
            if fav {
                adopt_tab(id, here);
            } else {
                if let Some(w) = views::window_of(win) {
                    w.activate();
                }
                window_activated(win);
            }
        }
    }
    // A tab of another space: the sidebar goes to that space with it.
    with_tabs(|t| t.enter_space(id));
    let target = with_tabs(|t| {
        let tab = t.tab(id)?;
        Some((tab.browser.is_some(), tab.creating, tab.url.clone()))
    });
    let Some((loaded, creating, url)) = target else {
        return;
    };
    if loaded && with_tabs(|t| t.tab(id).is_some_and(|x| x.sleeping)) {
        // Its browser is closing to sleep: show it once it is gone and made again.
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
    if loaded {
        present(Some(id));
    } else {
        // Shown when its browser exists (`on_browser_created`).
        with_tabs(|t| {
            t.active = Some(id);
            if let Some(x) = t.tab(id) {
                x.creating = true;
            }
        });
        if !creating {
            create_page(&url, id, true);
        }
    }
    emit_list();
    mark_dirty();
}

// ------------------------------------------------------------------ sleeping

/// Sites for meetings and calls, with everything below them. Their tabs never sleep, whatever the
/// page is doing: waiting for the host or listening without a microphone is being in a meeting too.
const MEETING_SITES: &[&str] = &[
    "meet.google.com",
    "zoom.us",
    "zoom.com",
    "teams.microsoft.com",
    "teams.live.com",
    "teams.cloud.microsoft",
    "webex.com",
    "app.goto.com",
    "gotomeeting.com",
    "whereby.com",
    "meet.jit.si",
    "8x8.vc",
    "app.gather.town",
    "app.livestorm.co",
    "streamyard.com",
    "riverside.fm",
    "app.slack.com",
    "discord.com",
    "web.whatsapp.com",
    "messenger.com",
];

fn is_meeting(url: &str) -> bool {
    let host = rimba_store::host_of(url).to_ascii_lowercase();
    MEETING_SITES.iter().any(|s| {
        host.strip_suffix(s)
            .is_some_and(|sub| sub.is_empty() || sub.ends_with('.'))
    })
}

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
                    && !views::is_shown(x.id)
                    && x.browser.is_some()
                    && !x.sleeping
                    && !x.probing
                    && !x.loading
                    && !is_meeting(&x.url)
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
        ok.then(|| x.browser.clone()).flatten()
    });
    let Some(browser) = go else { return };
    eprintln!("[tabs] tab {tab}: sleeping");
    with_tabs(|t| {
        t.closing.insert(tab);
        if let Some(x) = t.tab(tab) {
            x.sleeping = true;
            // The next load is the page coming back, not a new visit.
            x.restored = true;
        }
    });
    // The probe said it may: no unload prompt.
    if let Some(h) = browser.host() {
        h.close_browser(1);
    }
}

/// Open `url` in a new tab. `after` places it next to that tab, otherwise at the end.
pub fn open(url: &str, foreground: bool, after: Option<u32>) -> u32 {
    let id = with_tabs(|t| {
        let id = t.new_tab(url);
        // A link opens in the space of the tab it is in.
        let space = after.and_then(|a| t.tab(a)).map(|x| x.space);
        if let (Some(s), Some(x)) = (space, t.tab(id)) {
            x.space = s;
        }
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
        with_tabs(|t| {
            if let Some(x) = t.tab(id) {
                x.creating = true;
            }
        });
        create_page(url, id, false);
        emit_list();
        mark_dirty();
    }
    id
}

// ------------------------------------------------------------------ prediction

/// An unused predicted page is closed after this long.
const PRERENDER_MS: i64 = 10_000;

/// Load `url` in a hidden page, made like a background tab but in no list, so that opening it
/// from the command bar shows it at once (`adopt_prerender`). One at a time: another address
/// replaces it; the same one leaves it.
pub fn prerender(url: &str) {
    if with_tabs(|t| t.quitting || (!t.pre.is_empty() && t.pre_url == url)) {
        return;
    }
    drop_prerender();
    let id = with_tabs(|t| {
        let mut tab = t.make_tab(url);
        tab.creating = true;
        let id = tab.id;
        t.pre.push(tab);
        t.pre_done = None;
        t.pre_url = url.to_string();
        id
    });
    eprintln!("[predict] tab {id}: loading {url} hidden");
    create_page(url, id, false);
    crate::bridge::post_ui_delayed(PRERENDER_MS, move || {
        if with_tabs(|t| t.is_pre(id)) {
            eprintln!("[predict] tab {id}: not opened, closed");
            drop_prerender();
        }
    });
}

/// The keyboard focus left the command bar for the predicted page as Chromium made it (`panel`
/// then gives it back to the bar). Chromium hands a new page's windows the X focus as they are
/// made: the page's own window, a short-lived top-level of its own, or Rimba's main window. So
/// with a predicted page in the making, a focus that is still in one of Rimba's windows and in
/// none of the listed pages or the panels counts as its. False with no predicted page, or with
/// the focus anywhere a person can put it (another application, a shown page, a panel).
pub fn prerender_owns_focus() -> bool {
    // Not `platform::foreign_active`: Chromium's short-lived window has no _NET_WM_PID, so it
    // looks like another application's once the window manager makes it active. The client
    // check below tells them apart.
    if with_tabs(|t| t.pre.is_empty()) {
        return false;
    }
    let chain = crate::xsurface::focus_chain();
    if std::env::var_os("RIMBA_DEBUG").is_some() {
        eprintln!(
            "[predict] the bar lost the focus to {chain:?} (main {}, pages {:?})",
            views::main_xid(),
            page_xids()
        );
    }
    if chain.is_empty() {
        return false;
    }
    // X window ids carry the resource base of the client that made them (the low 21 bits are
    // the client's own count): a window of another application has another base, even before
    // the window manager marks it active.
    const CLIENT_MASK: u64 = !0x1F_FFFF;
    let main = views::main_xid();
    // Windows only ever tells a program about the focus in its own windows.
    let own = |w: &u64| cfg!(windows) || w & CLIENT_MASK == main & CLIENT_MASK;
    if main == 0 || !chain.iter().any(own) {
        return false;
    }
    let pages = page_xids();
    !chain
        .iter()
        .any(|w| pages.contains(w) || crate::panel::is_panel_xid(*w))
}

/// There is a predicted page (hidden, in no list).
pub fn prerender_pending() -> bool {
    with_tabs(|t| !t.pre.is_empty())
}

/// Tab `id` is the predicted page (hidden, in no list).
pub fn is_prerender(id: u32) -> bool {
    with_tabs(|t| t.is_pre(id))
}

/// Close the predicted page, if there is one (the bar chose something else, closed, or quit).
pub fn drop_prerender() {
    let gone = with_tabs(|t| {
        let tab = t.pre.pop()?;
        t.pre_done = None;
        if let Some(b) = tab.browser_id {
            t.by_browser.remove(&b);
        }
        // A browser still being made is closed when it arrives (`on_browser_created`).
        t.closing.insert(tab.id);
        Some(tab)
    });
    if let Some(h) = gone.and_then(|x| x.browser).and_then(|b| b.host()) {
        h.close_browser(1);
    }
}

/// The bar opens `url` in a new tab: if it is the predicted page, that page becomes the tab
/// (at the end of the list, shown, saved, and its finished load recorded as a visit). None when
/// there is no such page; the caller opens a tab as usual.
pub fn adopt_prerender(url: &str) -> Option<u32> {
    let (id, done) = with_tabs(|t| {
        if t.pre.is_empty() || t.pre_url != url {
            return None;
        }
        let mut tab = t.pre.pop()?;
        tab.space = t.space;
        let id = tab.id;
        t.list.push(tab);
        Some((id, t.pre_done.take()))
    })?;
    eprintln!("[predict] tab {id}: opened");
    activate(id);
    if let Some((url, status)) = done {
        on_load_end(id, &url, status);
    }
    Some(id)
}

/// Close a tab; the neighbour takes over, or the window shows the new-tab state.
pub fn close(id: u32) {
    close_tab(id, true);
}

/// `close_browser` is false when the browser is already gone (its page closed it). A favorite's
/// tab is unloaded instead: it is dropped (its browser closes), the favorite stays, and it is not
/// in the reopen list.
fn close_tab(id: u32, close_browser: bool) {
    // A tab with a page closes its page first and stays in the list, shown if it was, until the
    // page is gone (`on_browser_closed` then takes it out): its unload handlers run, and a
    // "Leave site?" prompt shows in the page, where it can be answered. Staying keeps the tab.
    // A page closing to sleep is going anyway: its tab goes now.
    if close_browser {
        let host = with_tabs(|t| {
            let h = t
                .tab(id)
                .filter(|x| !x.sleeping)
                .and_then(|x| x.browser.as_ref())
                .and_then(|b| b.host());
            if h.is_some() {
                t.closing.insert(id);
            }
            h
        });
        if let Some(h) = host {
            h.close_browser(0);
            return;
        }
    }
    thumbs::forget(id);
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
                space: tab.space,
                name: tab.name.clone(),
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
        // A pane of a split: the split goes on without it, and its next pane is shown.
        let sibling = t
            .split_of(id)
            .and_then(|n| n.tabs().into_iter().find(|x| *x != id));
        let in_split = t.unsplit(id);
        let next = if !was_active {
            t.active
        } else if let Some(s) = sibling {
            Some(s)
        } else if let Some(index) = index {
            // The next tab of the same window and space, else their last.
            let (win, space) = (tab.window, tab.space);
            t.list[index.min(t.list.len())..]
                .iter()
                .find(|x| x.window == win && x.space == space)
                .or_else(|| {
                    t.list
                        .iter()
                        .rev()
                        .find(|x| x.window == win && x.space == space)
                })
                .map(|x| x.id)
        } else {
            // A favorite goes back to its space's last normal tab, else the first one.
            let here = t.here();
            t.last_normal
                .filter(|l| here.contains(l))
                .or(here.first().copied())
        };
        if was_active {
            t.active = None;
        }
        t.closing.remove(&id);
        Some((tab, was_active, next, in_split))
    });
    let Some((tab, was_active, next, in_split)) = taken else {
        return;
    };
    if in_split && !was_active {
        // A pane closed beside the shown one: the split is drawn again without it.
        if tab.xid != 0 {
            crate::xsurface::unmap(tab.xid);
        }
        present(active_id());
    }
    // A window that is not the active one: its own active tab moves on.
    with_tabs(|t| {
        let win = tab.window;
        let next_there = t
            .list
            .iter()
            .find(|x| x.window == win && x.space == tab.space)
            .or_else(|| t.list.iter().find(|x| x.window == win))
            .map(|x| x.id);
        for w in t.wins.iter_mut().filter(|w| w.id == win) {
            if w.active == Some(id) {
                w.active = next_there;
            }
            if w.last_normal == Some(id) {
                w.last_normal = None;
            }
        }
    });
    let empty_win = with_tabs(|t| {
        !t.list.iter().any(|x| x.window == tab.window)
            && t.favtabs.iter().all(|x| x.window != tab.window)
    });
    let several = views::window_ids().len() > 1;
    let win_closing = with_tabs(|t| t.closing_wins.contains(&tab.window));
    if win_closing {
        // A window closing: when it has no tab left, it goes.
        if empty_win {
            retire_window(tab.window);
        }
        if tab.xid != 0 {
            crate::xsurface::unmap(tab.xid);
        }
    } else if was_active {
        match next {
            Some(n) => activate(n),
            // The last tab of one of several windows: that window closes (as other browsers do).
            None if several && empty_win => close_window(tab.window),
            None => show_empty(),
        }
        // `present` no longer finds the closed tab: nothing of its page stays in the window, under
        // the next page or the command bar.
        if tab.xid != 0 {
            crate::xsurface::unmap(tab.xid);
        }
    }
    emit_list();
    mark_dirty();
}

// ------------------------------------------------------------------ several windows

/// Window `id` became the one the person is in (its activation): the panels, the sidebar's list
/// and the keyboard follow it.
pub fn window_activated(id: u32) {
    if with_tabs(|t| t.quitting) || !views::switch_window(id) {
        return;
    }
    with_tabs(|t| {
        let Some(k) = t.wins.iter().position(|w| w.id == id) else {
            // A window this side has not met yet: nothing of its own.
            let old = WinTabs {
                id: t.win,
                active: t.active.take(),
                last_normal: t.last_normal.take(),
                space: t.space,
            };
            t.wins.push(old);
            t.win = id;
            return;
        };
        let w = t.wins.remove(k);
        let old = WinTabs {
            id: t.win,
            active: t.active,
            last_normal: t.last_normal,
            space: t.space,
        };
        t.wins.push(old);
        t.win = w.id;
        t.active = w.active;
        t.last_normal = w.last_normal;
        if t.has_space(w.space) {
            t.space = w.space;
        }
    });
    switcher::cancel();
    crate::hint::hide();
    crate::page_menu::close();
    crate::boxview::dismiss();
    crate::settingsview::dismiss();
    if views::with_ui(|ui| ui.cmd_open) {
        crate::cmdbar::close(false);
    }
    if std::env::var_os("RIMBA_DEBUG").is_some() {
        eprintln!("[window] window {id} active, its tab {:?}", active_id());
    }
    views::layout();
    // Its active tab sleeping or never made: made now.
    let shown = views::shown_tab();
    match active_id() {
        Some(a) if shown != Some(a) => activate(a),
        None if shown.is_none() && with_tabs(|t| t.here().is_empty()) => show_empty(),
        _ => {}
    }
    emit_list();
    emit_active();
    refocus();
}

/// CEF says window `id` became active. Chromium decides that from where the keyboard is, and a
/// page moved into another window still counts, inside Chromium, as part of the window it was
/// made in: the keyboard going into it would "activate" that one. The window manager knows
/// which window the person is in; Rimba follows it, and CEF only when it agrees (or when the
/// window manager names no window of Rimba's).
pub fn on_cef_activation(id: u32) {
    let wm = crate::platform::own_active_xid();
    match (wm != 0).then(|| views::window_by_xid(wm)).flatten() {
        Some(w) if w != id => {
            if std::env::var_os("RIMBA_DEBUG").is_some() {
                eprintln!(
                    "[window] CEF says window {id}, the window manager says {w}: following it"
                );
            }
            window_activated(w);
            // The window manager's word may be a moment late.
            follow_wm_active();
        }
        _ => window_activated(id),
    }
}

/// Rimba switched windows on its own (one closed, a tab moved): the window manager may have given
/// the keyboard to another of Rimba's windows without any activation change reaching it. Follow
/// the window manager, a moment later.
fn follow_wm_active() {
    for ms in [150, 600] {
        crate::bridge::post_ui_delayed(ms, || {
            let xid = crate::platform::own_active_xid();
            if let Some(id) = (xid != 0).then(|| views::window_by_xid(xid)).flatten() {
                if std::env::var_os("RIMBA_DEBUG").is_some() && id != views::active_window() {
                    eprintln!("[window] following the window manager to window {id}");
                }
                window_activated(id);
            }
        });
    }
}

/// Open a new window: at `at` (screen pixels, top left), or where windows open; with tab `tab`
/// moved into it, or the new-tab state. Returns its id.
pub fn new_window(at: Option<(i32, i32)>, tab: Option<u32>) -> u32 {
    if !views::MANY_WINDOWS {
        return views::active_window();
    }
    let id = with_tabs(|t| {
        t.next_win = t
            .next_win
            .max(t.win + 1)
            .max(t.wins.iter().map(|w| w.id + 1).max().unwrap_or(0));
        let id = t.next_win;
        t.next_win += 1;
        t.pending_win.insert(id, tab);
        id
    });
    eprintln!(
        "[window] opening window {id}{}",
        tab.map_or(String::new(), |t| format!(" for tab {t}"))
    );
    crate::window::open_window(
        id,
        at.map(|(x, y)| Rect {
            x,
            y,
            width: 0,
            height: 0,
        }),
        false,
    );
    id
}

/// A window `new_window` asked for (or one of the last session's) exists: it becomes the active
/// one, then gets its tab or the new-tab state.
pub fn on_window_created(id: u32, window: Window) {
    views::add_window(id, &window);
    let pending = with_tabs(|t| t.pending_win.remove(&id));
    // A window made for a tab (tear-out, Move to new window) is switched to by the move, with its
    // tab already in it: switched to first, empty, it would show the new-tab command bar.
    if !matches!(pending, Some(Some(_))) {
        window_activated(id);
    }
    match pending {
        Some(Some(tab)) => move_to_window(tab, id),
        Some(None) => show_empty(),
        // The last session's: its tabs are there already.
        None => {
            let first = with_tabs(|t| {
                let here = t.here();
                t.active
                    .filter(|a| here.contains(a))
                    .or(here.first().copied())
            });
            match first {
                Some(a) => {
                    with_tabs(|t| t.active = None);
                    activate(a);
                }
                None => show_empty(),
            }
        }
    }
    follow_wm_active();
    emit_list();
    mark_dirty();
}

/// Move tab `tab` into window `win` (that window becomes the active one): its page goes with it,
/// live (its X window changes parent; nothing reloads). The window it left shows its next tab, or
/// closes when it has none left.
pub fn move_to_window(tab: u32, win: u32) {
    let Some(from) = with_tabs(|t| t.tab(tab).map(|x| x.window)) else {
        return;
    };
    if from == win {
        return activate(tab);
    }
    // Out of any split (a split is one window's).
    if with_tabs(|t| t.split_of(tab).is_some()) {
        unsplit(tab);
    }
    let was_shown = views::is_shown(tab) && views::active_window() == from;
    let xid = with_tabs(|t| t.tab(tab).map_or(0, |x| x.xid));
    // The window it leaves: its next tab (or nothing), before the page goes. Rimba's side only:
    // asking the window manager to activate it would come back later as that window's
    // activation, after the one the tab goes to.
    if views::active_window() != from {
        window_activated(from);
    }
    let next = with_tabs(|t| {
        let here = t.here();
        let i = here.iter().position(|x| *x == tab)?;
        here.iter()
            .skip(i + 1)
            .chain(here[..i].iter().rev())
            .find(|x| **x != tab)
            .copied()
    });
    if was_shown || active_id() == Some(tab) {
        match next {
            Some(n) => activate(n),
            None => present(None),
        }
    }
    if xid != 0 {
        crate::xsurface::set_net_hidden(xid, true);
        crate::xsurface::unmap(xid);
    }
    let left_empty = with_tabs(|t| {
        if let Some(x) = t.tab(tab) {
            x.window = win;
        }
        // Moved to the end of the list: last in the window it joins.
        if let Some(i) = t.index_of(tab) {
            let x = t.list.remove(i);
            t.list.push(x);
        }
        if t.last_normal == Some(tab) {
            t.last_normal = None;
        }
        !t.list.iter().any(|x| x.window == from)
    });
    // Into the other window: its page window changes parent, then it is shown there.
    let host = views::window_of(win).map_or(0, |w| w.xid());
    if xid != 0 && host != 0 {
        crate::xsurface::reparent_page(xid, host);
        views::mark_moved(xid);
    }
    if let Some(w) = views::window_of(win) {
        w.activate();
    }
    window_activated(win);
    with_tabs(|t| t.active = None);
    activate(tab);
    if left_empty {
        close_window(from);
    }
    follow_wm_active();
    emit_list();
    mark_dirty();
}

/// Tab `tab` (a favorite's page) comes into window `win` from the window it is in, which is not
/// the active one: its page window changes parent, and the window it left shows its own tab when
/// it is next activated.
fn adopt_tab(tab: u32, win: u32) {
    let Some((from, xid)) = with_tabs(|t| t.tab(tab).map(|x| (x.window, x.xid))) else {
        return;
    };
    with_tabs(|t| {
        let first = t.list.iter().find(|x| x.window == from).map(|x| x.id);
        if let Some(w) = t.wins.iter_mut().find(|w| w.id == from) {
            if w.active == Some(tab) {
                w.active = w.last_normal.filter(|l| *l != tab).or(first);
            }
        }
        if let Some(x) = t.tab(tab) {
            x.window = win;
        }
    });
    views::release_tab(tab);
    let host = views::window_of(win).map_or(0, |w| w.xid());
    if xid != 0 && host != 0 {
        crate::xsurface::set_net_hidden(xid, true);
        crate::xsurface::unmap(xid);
        crate::xsurface::reparent_page(xid, host);
        views::mark_moved(xid);
    }
}

/// Close window `id` (one of several): its tabs close (reopenable with Ctrl+Shift+T) and the
/// window goes once they have. The last window quits instead, as it always has.
pub fn close_window(id: u32) {
    if views::window_ids().len() <= 1 {
        return quit();
    }
    if !with_tabs(|t| t.closing_wins.insert(id)) {
        return;
    }
    eprintln!("[window] closing window {id}");
    // Another window becomes the active one first, so the panels leave this one.
    if views::active_window() == id {
        if let Some(other) = views::window_ids().into_iter().find(|w| *w != id) {
            if let Some(w) = views::window_of(other) {
                w.activate();
            }
            window_activated(other);
        }
    }
    let mine: Vec<u32> = with_tabs(|t| {
        t.list
            .iter()
            .chain(t.favtabs.iter())
            .filter(|x| x.window == id)
            .map(|x| x.id)
            .collect()
    });
    with_tabs(|t| {
        t.splits
            .retain(|n| !n.tabs().iter().any(|x| mine.contains(x)))
    });
    if mine.is_empty() {
        retire_window(id);
        return;
    }
    for tab in mine {
        close_tab(tab, true);
    }
}

/// Window `id`, empty, goes: closed, or only hidden while pages that were moved out of it are
/// open (CEF would close them with it), and closed once they are (`after_browser_gone`).
fn retire_window(id: u32) {
    let Some(w) = views::window_of(id) else {
        return;
    };
    let holds = with_tabs(|t| {
        t.list
            .iter()
            .chain(t.favtabs.iter())
            .any(|x| x.origin == id && x.window != id && (x.browser.is_some() || x.creating))
    });
    if !holds {
        w.close();
        return;
    }
    eprintln!("[window] window {id} hidden: pages moved out of it are still open");
    if views::active_window() == id {
        if let Some(other) = views::window_ids().into_iter().find(|x| *x != id) {
            window_activated(other);
        }
    }
    w.hide();
    with_tabs(|t| t.zombies.push((id, w.clone())));
    forget_window(id);
}

/// What Rimba keeps about window `id` goes (it closed, or is hidden for good).
fn forget_window(id: u32) {
    views::remove_window(id);
    follow_wm_active();
    with_tabs(|t| {
        t.closing_wins.remove(&id);
        t.wins.retain(|w| w.id != id);
        let win = t.win;
        for x in t
            .list
            .iter_mut()
            .chain(t.favtabs.iter_mut())
            .filter(|x| x.window == id)
        {
            x.window = win;
        }
    });
    emit_list();
    mark_dirty();
}

/// Window `id` is gone. The first window and the others alike: Rimba quits when none is left.
pub fn on_window_destroyed(id: u32) {
    // A hidden one (`retire_window`) closing at last: nothing else to do.
    if with_tabs(|t| {
        let had = t.zombies.iter().any(|z| z.0 == id);
        t.zombies.retain(|z| z.0 != id);
        had
    }) || (!views::window_ids().contains(&id)
        && !views::window_ids().is_empty()
        && with_tabs(|t| !t.quitting))
    {
        return;
    }
    let last = views::window_ids().len() <= 1;
    if last {
        return on_main_window_destroyed();
    }
    if views::active_window() == id {
        if let Some(other) = views::window_ids().into_iter().find(|w| *w != id) {
            window_activated(other);
        }
    }
    views::remove_window(id);
    follow_wm_active();
    with_tabs(|t| {
        t.closing_wins.remove(&id);
        t.wins.retain(|w| w.id != id);
        // Anything still said to be in it (a favorite's page) joins the active window.
        let win = t.win;
        for x in t
            .list
            .iter_mut()
            .chain(t.favtabs.iter_mut())
            .filter(|x| x.window == id)
        {
            x.window = win;
        }
        if t.window
            .as_ref()
            .is_some_and(|w| views::window_by_xid(w.xid()).is_none())
        {
            t.window = views::window_of(win);
        }
    });
    eprintln!("[window] window {id} closed");
    emit_list();
    mark_dirty();
}

/// The window manager asked window `id` to close (its close button, Alt+F4). One of several
/// closes alone; the last one quits. True when it may close now.
pub fn on_window_close_request_for(id: u32) -> bool {
    let quitting = with_tabs(|t| t.quitting);
    if quitting || views::window_ids().len() <= 1 {
        return on_window_close_request();
    }
    if with_tabs(|t| t.zombies.iter().any(|z| z.0 == id)) {
        return true;
    }
    let has_tabs = with_tabs(|t| {
        t.list
            .iter()
            .chain(t.favtabs.iter())
            .any(|x| x.window == id)
    });
    if !has_tabs {
        let holds = with_tabs(|t| {
            t.list
                .iter()
                .chain(t.favtabs.iter())
                .any(|x| x.origin == id && x.browser.is_some())
        });
        if holds {
            retire_window(id);
            return false;
        }
        return true;
    }
    close_window(id);
    false
}

/// Tab `tab` was dropped at screen `x`, `y` outside every Rimba window: it opens alone in a new
/// window there.
pub fn tear_out(tab: u32, x: i32, y: i32) {
    if normal_tab(tab).is_none() {
        return;
    }
    new_window(Some((x, y)), Some(tab));
}

/// The new-tab state: no page in the window, the command bar open and ready to type.
fn show_empty() {
    with_tabs(|t| t.activate_started = Some(Instant::now()));
    present(None);
    crate::bridge::post_ui_delayed(60, || run(Action::NewTab));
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
            x.name = c.name.clone();
        }
        if t.has_space(c.space) {
            if let Some(x) = t.tab(id) {
                x.space = c.space;
            }
        }
        id
    });
    activate(id);
}

pub fn move_to(id: u32, to: usize) {
    // A pane's tab dragged back into the list leaves its split.
    if with_tabs(|t| t.split_of(id).is_some()) {
        unsplit(id);
    }
    let moved = with_tabs(|t| {
        let from = t.index_of(id)?;
        let tab = t.list.remove(from);
        // `to` is a place among this window's tabs: before the one there now, or after its last.
        let here = t.here();
        let at = match here.get(to) {
            Some(before) => t.index_of(*before).unwrap_or(t.list.len()),
            None => here
                .last()
                .and_then(|l| t.index_of(*l))
                .map_or(t.list.len(), |i| i + 1),
        };
        t.list.insert(at.min(t.list.len()), tab);
        Some(())
    });
    if moved.is_some() {
        emit_list();
        mark_dirty();
    }
}

// ------------------------------------------------------------------ split view

/// Keep a split's tabs next to each other in the list, in its order, where its first tab is, so
/// the sidebar can draw them as one block.
fn gather(t: &mut Tabs, n: &crate::split::Node) {
    let ids = n.tabs();
    let Some(at) = ids.iter().filter_map(|i| t.index_of(*i)).min() else {
        return;
    };
    let mut taken: Vec<Tab> = Vec::new();
    for i in &ids {
        if let Some(k) = t.index_of(*i) {
            taken.push(t.list.remove(k));
        }
    }
    let at = at.min(t.list.len());
    for (k, tab) in taken.into_iter().enumerate() {
        t.list.insert(at + k, tab);
    }
}

/// A tab dropped on the `edge` of the shown pane `target` (split view): it joins the split there
/// (leaving any split it was in), and becomes the active pane. False when that cannot be: a
/// favorite, the same tab, or a full split. A tab dropped on a favorite's page splits with a
/// new tab of that page: the favorite itself stays a favorite (and stays loaded).
pub fn split_with(target: u32, edge: crate::split::Edge, tab: u32) -> bool {
    if target == tab {
        return false;
    }
    let fav_url = with_tabs(|t| {
        if !t.is_fav_tab(target) || t.index_of(tab).is_none() {
            return None;
        }
        let x = t.tab(target)?;
        Some(x.url.clone())
    });
    if let Some(url) = fav_url {
        if url.is_empty() {
            return false;
        }
        eprintln!("[split] tab {tab} dropped on favorite {target}: a new tab of its page joins it");
        let page = open(&url, false, Some(tab));
        return split_with(page, edge, tab);
    }
    let done = with_tabs(|t| {
        if t.index_of(tab).is_none() || t.index_of(target).is_none() {
            return false;
        }
        let same = t.split_of(target).is_some_and(|n| n.contains(tab));
        let mut node = t
            .split_of(target)
            .cloned()
            .unwrap_or(crate::split::Node::Tab(target));
        if same {
            // Moved within its own split: out, then in at its new place.
            match node.remove(tab) {
                Some(n) => node = n,
                None => return false,
            }
        } else if node.tabs().len() >= crate::split::MAX_PANES {
            return false;
        }
        if !node.insert(target, edge, tab) {
            return false;
        }
        if !same {
            t.unsplit(tab);
        }
        t.splits.retain(|n| !n.contains(target));
        gather(t, &node);
        t.splits.push(node);
        true
    });
    if done {
        activate_or_present(tab);
        emit_list();
        mark_dirty();
    }
    done
}

/// A tab dropped in the middle of the shown pane `target`: it takes that pane's place, and the
/// tab that was there leaves the split.
pub fn replace_pane(target: u32, tab: u32) -> bool {
    if target == tab {
        return false;
    }
    let done = with_tabs(|t| {
        if t.index_of(tab).is_none() || t.split_of(tab).is_some() {
            return false;
        }
        let Some(i) = t.splits.iter().position(|n| n.contains(target)) else {
            return false;
        };
        let mut node = t.splits[i].clone();
        if !node.replace(target, tab) {
            return false;
        }
        t.splits[i] = node.clone();
        gather(t, &node);
        true
    });
    if done {
        activate_or_present(tab);
        emit_list();
        mark_dirty();
    }
    done
}

/// Show `tab` (with its split), whether or not it is the active tab already.
fn activate_or_present(tab: u32) {
    if active_id() == Some(tab) && views::shown_tab() == Some(tab) {
        present(Some(tab));
    } else {
        activate(tab);
    }
}

/// "Unsplit": tab `tab` leaves its split and the rest stays split (or one page when one is left).
pub fn unsplit(tab: u32) {
    let shown = views::is_shown(tab);
    let changed = with_tabs(|t| t.unsplit(tab));
    if !changed {
        return;
    }
    if shown {
        present(active_id());
    }
    emit_list();
    mark_dirty();
}

/// The tabs of the split `tab` is in (empty when none).
pub fn split_tabs(tab: u32) -> Vec<u32> {
    with_tabs(|t| t.split_of(tab).map(|n| n.tabs()).unwrap_or_default())
}

/// A divider of the shown split was dragged: the share of the split at `path` is now `frac`.
pub fn set_split_frac(path: &[u8], frac: f32) {
    let Some(tab) = active_id() else { return };
    let node = with_tabs(|t| {
        let n = t.splits.iter_mut().find(|n| n.contains(tab))?;
        n.set_frac(path, frac).then(|| n.clone())
    });
    if let Some(n) = node {
        let panes = views::with_ui(|ui| ui.panes.clone());
        views::set_split(Some(n), panes);
        views::place_page();
        mark_dirty();
    }
}

fn nth(n: usize) {
    let id = with_tabs(|t| {
        let here = t.here();
        if n == usize::MAX {
            here.last().copied()
        } else {
            here.get(n).copied()
        }
    });
    if let Some(id) = id {
        activate(id);
    }
}

fn move_active(step: isize) {
    let target = with_tabs(|t| {
        let id = t.active?;
        let here = t.here();
        let i = here.iter().position(|x| *x == id)? as isize;
        let to = i + step;
        (to >= 0 && to < here.len() as isize).then_some((id, to as usize))
    });
    if let Some((id, to)) = target {
        move_to(id, to);
    }
}

// ------------------------------------------------------------------ actions and shortcuts

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    NewTab,
    NewWindow,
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
        if !matches!(action, Action::Next | Action::Prev) {
            switcher::cancel();
        }
        run(action);
    }
}

pub fn run(action: Action) {
    match action {
        Action::NewTab => crate::cmdbar::open(crate::cmdbar::Mode::New),
        Action::NewWindow => {
            new_window(None, None);
        }
        Action::CloseTab => {
            if let Some(id) = active_id() {
                close(id);
            }
        }
        Action::Reopen => reopen_closed(),
        Action::Next => switcher::step(1),
        Action::Prev => switcher::step(-1),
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
        (Action::NewWindow, 0x4E, false, true, false),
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
    #[test]
    fn meeting_sites_are_told_by_their_whole_host() {
        for u in [
            "https://meet.google.com/abc-defg-hij",
            "https://us05web.zoom.us/wc/1/join",
            "https://teams.microsoft.com/v2/",
            "https://acme.webex.com/meet/a",
        ] {
            assert!(super::is_meeting(u), "{u}");
        }
        for u in [
            "https://www.google.com/search?q=meet.google.com",
            "https://notzoom.us/",
            "https://zoom.us.example.com/",
            "about:blank",
            "",
        ] {
            assert!(!super::is_meeting(u), "{u}");
        }
    }

    use super::{
        CloseRequest, OpenLimiter, Tabs, base64, classify_close, counts_as_visit, decode_splits,
        encode_splits, encode_tab_windows, linkable, restore_windows,
    };

    fn tabs_of(urls: &[&str]) -> (Tabs, Vec<u32>) {
        let mut t = Tabs::default();
        let ids = urls.iter().map(|u| t.new_tab(u)).collect();
        (t, ids)
    }

    #[test]
    fn splits_are_saved_by_position_and_come_back_with_new_ids() {
        use crate::split::{Edge, Node};
        // A blank tab is not saved, so positions skip it.
        let (mut t, ids) = tabs_of(&[
            "https://a.test/",
            "about:blank",
            "https://b.test/",
            "https://c.test/",
        ]);
        let mut n = Node::Tab(ids[3]);
        assert!(n.insert(ids[3], Edge::Left, ids[0]));
        t.splits.push(n);
        let text = encode_splits(&t);
        assert_eq!(text, "R0.500(0,2)");
        // Restored as other ids: positions 0..3 are tabs 41, 42, 43.
        let back = decode_splits(&text, &[41, 42, 43]);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].tabs(), vec![41, 43]);
        // A position past the list, or a tab in two splits, is dropped.
        assert!(decode_splits("R0.5(0,7)", &[1, 2]).is_empty());
        assert_eq!(decode_splits("R0.5(0,1)\nC0.5(1,2)", &[1, 2, 3]).len(), 1);
    }

    #[test]
    fn windows_come_back_and_an_old_profile_is_one_window() {
        let (mut t, ids) = tabs_of(&["https://a.test/", "https://b.test/", "https://c.test/"]);
        t.list[2].window = 1;
        assert_eq!(encode_tab_windows(&t), "0,0,1");
        // Read back into a fresh session.
        let (mut r, rids) = tabs_of(&["https://a.test/", "https://b.test/", "https://c.test/"]);
        r.active = Some(rids[2]);
        restore_windows(
            &mut r,
            "0,0,1",
            "focused 1\n0 0 0 900 700 0 0\n1 700 120 700 600 0 2",
            &rids,
        );
        assert_eq!(
            r.list.iter().map(|x| x.window).collect::<Vec<_>>(),
            vec![0, 0, 1]
        );
        assert_eq!(r.restore_wins.len(), 1);
        assert_eq!(r.restore_wins[0].0, 1);
        assert_eq!(
            (r.restore_wins[0].1.x, r.restore_wins[0].1.width),
            (700, 700)
        );
        assert_eq!(r.focused_win, 1);
        // The first window's active tab is one of its own.
        assert!(r.active.is_some_and(|a| a != rids[2]));
        // The second window remembers its active tab.
        assert_eq!(r.wins[0].active, Some(rids[2]));
        // An old profile (no windows saved), or one that does not match, stays one window.
        let (mut o, oids) = tabs_of(&["https://a.test/", "https://b.test/"]);
        restore_windows(&mut o, "", "", &oids);
        assert!(o.list.iter().all(|x| x.window == 0) && o.restore_wins.is_empty());
        restore_windows(&mut o, "0,1,1", "1 0 0 10 10 0 0", &oids);
        assert!(o.list.iter().all(|x| x.window == 0) && o.restore_wins.is_empty());
        let _ = ids;
    }

    #[test]
    fn a_session_whose_first_window_closed_comes_back_in_the_first_window() {
        // Window 0 closed (or its last tab torn out) before the quit: every tab is in window 2.
        let (mut r, rids) = tabs_of(&["https://a.test/", "https://b.test/", "https://c.test/"]);
        r.active = Some(rids[1]);
        restore_windows(
            &mut r,
            "2,2,3",
            "focused 2\n2 100 50 900 700 0 1\n3 700 120 700 600 0 2",
            &rids,
        );
        // Window 2 becomes the first window (no empty window at the start), window 3 stays.
        assert_eq!(
            r.list.iter().map(|x| x.window).collect::<Vec<_>>(),
            vec![0, 0, 3]
        );
        assert_eq!(r.active, Some(rids[1]));
        assert_eq!(
            r.restore_wins.iter().map(|w| w.0).collect::<Vec<_>>(),
            vec![3]
        );
        assert_eq!(r.focused_win, 0);
        // It opens where window 2 was.
        assert_eq!(
            r.restore_main.as_ref().map(|m| (m.0.x, m.0.y, m.0.width)),
            Some((100, 50, 900))
        );
    }

    #[test]
    fn the_first_window_keeps_its_place_and_tab_with_others() {
        let (mut r, rids) = tabs_of(&["https://a.test/", "https://b.test/", "https://c.test/"]);
        // Saved while window 1 had the keyboard: the active row is c, window 1's.
        r.active = Some(rids[2]);
        restore_windows(
            &mut r,
            "0,0,1",
            "focused 1\n0 20 20 900 700 0 1\n1 700 120 700 600 0 2",
            &rids,
        );
        // Window 0's own active tab (b, position 1), not its first.
        assert_eq!(r.active, Some(rids[1]));
        assert_eq!(
            r.restore_main.as_ref().map(|m| (m.0.x, m.0.width)),
            Some((20, 900))
        );
        // One window only: the first window opens as it always has (no saved place).
        let (mut o, oids) = tabs_of(&["https://a.test/"]);
        restore_windows(&mut o, "0", "focused 0\n0 20 20 900 700 0 0", &oids);
        assert!(o.restore_main.is_none());
        // A fresh profile: nothing saved, no tabs.
        let mut f = Tabs::default();
        restore_windows(&mut f, "", "", &[]);
        assert!(f.restore_wins.is_empty() && f.restore_main.is_none());
    }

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
        // The window's own close (the window manager; the only other caller of can_close is
        // Rimba's quit, which is already quitting): quit, whatever the count. Phase 10: there is
        // one window, so no tab id is involved any more.
        assert_eq!(classify_close(false, false, 3, false), CloseRequest::Quit);
        assert_eq!(classify_close(false, false, 1, false), CloseRequest::Quit);
        assert_eq!(classify_close(false, false, 0, false), CloseRequest::Quit);
        // A page's own window.close() (its browser closed without Rimba asking) closes that tab
        // alone, unless it is the last.
        assert_eq!(
            classify_close(false, false, 3, true),
            CloseRequest::CloseTab
        );
        assert_eq!(classify_close(false, false, 1, true), CloseRequest::Quit);
        // Rimba's own closes (Ctrl+W, sidebar, sleeping, quit in progress) change nothing.
        assert_eq!(classify_close(false, true, 3, false), CloseRequest::Plain);
        assert_eq!(classify_close(false, true, 3, true), CloseRequest::Plain);
        assert_eq!(classify_close(true, false, 1, false), CloseRequest::Plain);
        assert_eq!(classify_close(true, false, 3, true), CloseRequest::Plain);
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
