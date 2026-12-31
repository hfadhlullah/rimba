//! The page view, the overlay views (sidebar, drop zone, command bar, toast, Save hint, Box), and their geometry.
//!
//! Everything here runs on the CEF UI thread; the state lives in a thread-local.
//!
//! Workaround notes (see 03-impl.md):
//! - Overlays are CEF Views overlays with custom bounds. A browser view captures every
//!   pointer event inside its rectangle, so the sidebar overlay is only 6 px wide while
//!   hidden (the hover hotspot) and grows to the sidebar width while it is shown.
//! - The sidebar width is computed here, not in CSS: the overlay's own viewport is 6 px
//!   wide while hidden, so `20vw` would be wrong there.

use cef::*;
use std::cell::RefCell;
use std::sync::{Arc, OnceLock};

use rimba_adblock::Blocker;

use crate::platform::WindowId;

/// How far in from the window's left edge the pointer reveals the hidden sidebar (after the
/// "Sidebar reveal" delay). 6 px was too hard to hit (user, 2026-11-27).
pub const HOTSPOT: i32 = 16;
pub const DROP_W: i32 = 120;
const DROP_INSET: i32 = 8;
const CMD_W: i32 = 640;
const CMD_MARGIN: i32 = 24;
const CMD_MIN_H: i32 = 76;
const DROP_MAX_H: i32 = 360;
const TOAST_MAX_W: i32 = 520;
const TOAST_H: i32 = 48;
const TOAST_BOTTOM: i32 = 24;
pub const HINT_W: i32 = 52;
pub const HINT_H: i32 = 96;

/// Several windows, a tab dragged out of its window and split view: a page moves to another place
/// among the windows. Not on Windows yet (part 2 of the port): these do nothing there.
pub const MANY_WINDOWS: bool = cfg!(target_os = "linux");

/// `n` units of the interface in pixels: `n` itself, except on a scaled screen on Windows
/// (`platform::ui_scale`).
pub fn px(n: i32) -> i32 {
    scaled(n, crate::platform::ui_scale())
}

fn scaled(n: i32, scale: f32) -> i32 {
    if scale == 1.0 {
        n
    } else {
        (n as f32 * scale).round() as i32
    }
}

/// `n` pixels in units of the interface, for what a page is told: the other way round.
pub fn css(n: i32) -> i32 {
    scaled(n, 1.0 / crate::platform::ui_scale())
}

/// Gap between a pinned sidebar and the page (DESIGN.md: sidebar + 24px gutter).

#[derive(Default)]
pub struct Ui {
    /// Rimba's one window: every page and panel is a child of it (see `window.rs`).
    pub window: Option<Window>,
    /// The shown tab's page and its X window, a child of `window` (None in the new-tab state).
    pub page: Option<Browser>,
    pub page_xid: u64,
    pub page_tab: Option<u32>,
    /// Split view: the layout shown with the active tab (`page_tab` is one of its panes), and the
    /// other panes' tabs and page windows. None and empty when one page is shown.
    pub split: Option<crate::split::Node>,
    pub panes: Vec<(u32, u64)>,
    pub sidebar: Option<BrowserView>,
    pub sidebar_win: Option<Window>,
    pub drop: Option<BrowserView>,
    pub drop_win: Option<Window>,
    /// The command bar's window and page; `cmd_open` while it is shown, `cmd_h` its content height.
    pub cmd: Option<BrowserView>,
    pub cmd_win: Option<Window>,
    pub cmd_open: bool,
    /// Opened, waiting for the page's first height before the window is shown.
    pub cmd_pending: bool,
    pub cmd_h: i32,
    /// The toast's window and page; `toast_open` while it is shown.
    pub toast: Option<BrowserView>,
    pub toast_win: Option<Window>,
    pub toast_open: bool,
    /// The toast's content width, as its page reported it.
    pub toast_w: i32,
    /// The toast sits at the page's bottom right, not centred (a finished download).
    pub toast_right: bool,
    /// The flyer's window and page: the dragged tab or card, and a saved item on its way to the Shelf.
    pub flyer: Option<BrowserView>,
    pub flyer_win: Option<Window>,
    pub flyer_open: bool,
    /// The Save hint's window and page; `hint_open` while it is shown.
    pub hint: Option<BrowserView>,
    pub hint_win: Option<Window>,
    pub hint_open: bool,
    /// The Box's window and page; `box_open` while it is shown over the tab window.
    pub box_view: Option<BrowserView>,
    pub box_win: Option<Window>,
    pub box_open: bool,
    /// The Settings window and page; `settings_open` while it is shown over the tab window.
    pub settings_view: Option<BrowserView>,
    pub settings_win: Option<Window>,
    pub settings_open: bool,
    /// Where the first Shelf tile (or the grip, when collapsed) is, in the sidebar window's own
    /// coordinates: x, y, width, height. The throw flies to it.
    pub shelf_slot: Option<(i32, i32, i32, i32)>,
    /// The sidebar's tab list, in the sidebar window's coordinates (a card dropped on it opens as a tab).
    pub tabs_rect: Option<(i32, i32, i32, i32)>,
    pub expanded: bool,
    pub pinned: bool,
    pub drop_visible: bool,
    pub slide: f32,
    pub anim: Option<Anim>,
    pub pointer_ts: f64,
    /// The sidebar has an input being edited: it must not collapse (`sidebar.hold`).
    pub hold: bool,
    /// A tab drag started in the sidebar is on (Esc cancels it).
    pub drag_active: bool,
    /// The sidebar was opened to show a save landing: it stays until `peek_sidebar`'s time is up.
    pub peeking: bool,
    /// The sidebar view says the person asked for reduced motion: no flight, no slide fade.
    pub reduce_motion: bool,
    /// A page element is fullscreen: the sidebar and its edge reveal are off.
    pub fullscreen: bool,
    /// Several windows (run 2026-12-11-tab-tearout-split): the fields above from `window` to
    /// `panes`, and `fullscreen`, are the active window's (`win_id`); the other windows keep
    /// theirs here, and `switch_window` swaps them. The panels are one set that follows the
    /// active window.
    pub win_id: u32,
    pub others: Vec<WinState>,
}

/// One window's own part of `Ui`, while another window is the active one.
#[derive(Default)]
pub struct WinState {
    pub id: u32,
    pub window: Option<Window>,
    pub page: Option<Browser>,
    pub page_xid: u64,
    pub page_tab: Option<u32>,
    pub split: Option<crate::split::Node>,
    pub panes: Vec<(u32, u64)>,
    pub fullscreen: bool,
}

impl Ui {
    /// Swap the active window's own fields with `w`'s.
    fn swap_win(&mut self, w: &mut WinState) {
        std::mem::swap(&mut self.win_id, &mut w.id);
        std::mem::swap(&mut self.window, &mut w.window);
        std::mem::swap(&mut self.page, &mut w.page);
        std::mem::swap(&mut self.page_xid, &mut w.page_xid);
        std::mem::swap(&mut self.page_tab, &mut w.page_tab);
        std::mem::swap(&mut self.split, &mut w.split);
        std::mem::swap(&mut self.panes, &mut w.panes);
        std::mem::swap(&mut self.fullscreen, &mut w.fullscreen);
    }
}

/// The active window's id (0 is the first window).
pub fn active_window() -> u32 {
    with_ui(|ui| ui.win_id)
}

/// Every window's id, the active one first.
pub fn window_ids() -> Vec<u32> {
    with_ui(|ui| {
        std::iter::once(ui.win_id)
            .chain(ui.others.iter().map(|w| w.id))
            .collect()
    })
}

/// Window `id`'s CEF window.
pub fn window_of(id: u32) -> Option<Window> {
    with_ui(|ui| {
        if ui.win_id == id {
            ui.window.clone()
        } else {
            ui.others
                .iter()
                .find(|w| w.id == id)
                .and_then(|w| w.window.clone())
        }
    })
}

/// Every window's id and bounds on screen.
pub fn window_rects() -> Vec<(u32, Rect)> {
    let wins: Vec<(u32, Window)> = with_ui(|ui| {
        ui.window
            .clone()
            .map(|w| (ui.win_id, w))
            .into_iter()
            .chain(
                ui.others
                    .iter()
                    .filter_map(|o| o.window.clone().map(|w| (o.id, w))),
            )
            .collect()
    });
    wins.into_iter()
        .filter(|(_, w)| w.is_minimized() != 1 && w.is_visible() == 1)
        .map(|(id, w)| {
            (
                id,
                crate::platform::window_bounds(&w).unwrap_or_else(|| w.bounds_in_screen()),
            )
        })
        .collect()
}

/// The window whose X id is `xid`.
pub fn window_by_xid(xid: u64) -> Option<u32> {
    with_ui(|ui| {
        if host_xid(ui) == xid {
            return Some(ui.win_id);
        }
        ui.others
            .iter()
            .find(|w| w.window.as_ref().is_some_and(|x| x.xid() == xid))
            .map(|w| w.id)
    })
}

/// A second (or later) window exists: it joins the others, not active yet.
pub fn add_window(id: u32, window: &Window) {
    with_ui(|ui| {
        ui.others.push(WinState {
            id,
            window: Some(window.clone()),
            ..Default::default()
        })
    });
    crate::platform::watch_window(window);
    crate::platform::set_window_icon(window);
}

/// Window `id` went away: its state goes. False when it was the active one (the caller switches
/// to another first).
pub fn remove_window(id: u32) -> bool {
    with_ui(|ui| {
        let before = ui.others.len();
        ui.others.retain(|w| w.id != id);
        ui.others.len() != before
    })
}

/// Window `id` is now the one the person is in: its page, split and fullscreen come into `Ui`,
/// and the panels move into it at the next layout. False when it is the active one already, or
/// unknown.
pub fn switch_window(id: u32) -> bool {
    let switched = with_ui(|ui| {
        if ui.win_id == id {
            return false;
        }
        let Some(k) = ui.others.iter().position(|w| w.id == id) else {
            return false;
        };
        let mut w = ui.others.remove(k);
        ui.swap_win(&mut w);
        ui.others.push(w);
        true
    });
    if !switched {
        return false;
    }
    let (host, xid) = with_ui(|ui| (host_xid(ui), ui.page_xid));
    // What was cached about the other window's page and panes is not this one's.
    forget_page_place();
    SPLIT_PLACED.with(|p| p.borrow_mut().clear());
    crate::splitview::reset();
    crate::panel::set_parent(host);
    if crate::xsurface::open() && host != 0 {
        crate::xsurface::start_relay(host);
    }
    crate::xsurface::set_relay_page(xid);
    attach_overlays();
    true
}

#[derive(Clone, Copy)]
pub struct Anim {
    pub from: f32,
    pub to: f32,
    pub started: std::time::Instant,
}

thread_local! {
    static UI: RefCell<Ui> = RefCell::new(Ui::default());
}

pub fn with_ui<R>(f: impl FnOnce(&mut Ui) -> R) -> R {
    UI.with(|ui| f(&mut ui.borrow_mut()))
}

static BLOCKER: std::sync::RwLock<Option<Arc<Blocker>>> = std::sync::RwLock::new(None);

/// The engine is being made at start (`init_blocker`); `blocker` waits for it.
static BLOCKER_PENDING: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
static BLOCKER_READY: std::sync::Condvar = std::sync::Condvar::new();

/// The engine. At start, a request that comes before it is ready waits for it (at most 2 s), so
/// no request goes out unchecked.
/// The engine as it is now, without waiting for the start-up build: for the UI thread, which
/// must never wait (ad-box hiding skips a page that loads before the engine is ready).
fn blocker_now() -> Option<Arc<Blocker>> {
    BLOCKER.read().ok().and_then(|b| b.clone())
}

pub fn blocker() -> Option<Arc<Blocker>> {
    let mut pending = BLOCKER_PENDING.lock().unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while *pending {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            break;
        }
        pending = BLOCKER_READY.wait_timeout(pending, left).unwrap().0;
    }
    drop(pending);
    BLOCKER.read().ok().and_then(|b| b.clone())
}

/// Load the filter lists (see `filters_dir`: the bundle ships them), off the UI thread: the
/// window does not wait for it. No lists means no blocking, and a warning.
pub fn init_blocker() {
    *BLOCKER_PENDING.lock().unwrap() = true;
    let spawned = std::thread::Builder::new()
        .name("adblock-init".into())
        .spawn(|| {
            let b = build_blocker();
            if let Ok(mut slot) = BLOCKER.write() {
                *slot = Some(Arc::new(b));
            }
            *BLOCKER_PENDING.lock().unwrap() = false;
            BLOCKER_READY.notify_all();
        });
    if spawned.is_err() {
        *BLOCKER_PENDING.lock().unwrap() = false;
        let b = build_blocker();
        if let Ok(mut slot) = BLOCKER.write() {
            *slot = Some(Arc::new(b));
        }
    }
}

/// A filter list was switched on or off (Settings > Ad blocking): build the engine again, off
/// the UI thread, and swap it in.
pub fn rebuild_blocker() {
    let _ = std::thread::Builder::new()
        .name("adblock-rebuild".into())
        .spawn(|| {
            let b = Arc::new(build_blocker());
            if let Ok(mut slot) = BLOCKER.write() {
                *slot = Some(b);
            }
        });
}

/// Where the filter lists are: the data folder's own copies when it has any (newer lists put
/// there by hand), else the ones that ship next to the executable.
fn filters_dir() -> std::path::PathBuf {
    let own = crate::app::data_dir().join("filters");
    let has = |d: &std::path::Path| {
        std::fs::read_dir(d).is_ok_and(|rd| {
            rd.flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == "txt"))
        })
    };
    if has(&own) {
        return own;
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("filters")))
        .filter(|d| has(d))
        .unwrap_or(own)
}

/// The filter lists switched on in `dir`, sorted by name.
fn lists_on(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension().is_some_and(|x| x == "txt") && crate::settingsview::list_on(p)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// What the saved engine was built from: each list's path, size and change time, and the
/// versions of Rimba and of the adblock format. Any difference builds the engine again.
fn cache_key(lists: &[std::path::PathBuf]) -> String {
    let mut key = format!("rimba {} adblock 0.13.6", env!("CARGO_PKG_VERSION"));
    for p in lists {
        let m = std::fs::metadata(p).ok();
        let len = m.as_ref().map_or(0, |m| m.len());
        let mtime = m
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        key.push_str(&format!("|{}:{len}:{mtime}", p.display()));
    }
    key
}

fn cache_file() -> std::path::PathBuf {
    crate::app::data_dir().join("adblock.cache")
}

/// The engine, from `adblock.cache` when it was built from the same lists (about 50 ms saved at
/// every start: no list is read or parsed), else built from the lists and saved for next time.
/// The file is the key line, a newline, then the engine's bytes; anything that does not read
/// back (another key, a corrupt or cut file) is built again.
fn build_blocker() -> Blocker {
    // RIMBA_NO_ADBLOCK=1 leaves the engine empty (benchmark runs without blocking).
    if std::env::var_os("RIMBA_NO_ADBLOCK").is_some() {
        return build_from_lists();
    }
    let lists = lists_on(&filters_dir());
    let key = cache_key(&lists);
    let started = std::time::Instant::now();
    if let Ok(bytes) = std::fs::read(cache_file()) {
        if let Some(nl) = bytes.iter().position(|b| *b == b'\n') {
            if bytes[..nl] == *key.as_bytes() {
                if let Some(b) = Blocker::from_bytes(&bytes[nl + 1..]) {
                    eprintln!(
                        "[adblock] engine read from the cache in {} ms",
                        started.elapsed().as_millis()
                    );
                    return b;
                }
                eprintln!("[adblock] the cache does not read back: building");
            }
        }
    }
    let b = build_from_lists();
    // Saved off the UI thread: the next start reads it.
    let bytes = b.to_bytes();
    let _ = std::thread::Builder::new()
        .name("adblock-cache".into())
        .spawn(move || {
            let mut out = Vec::with_capacity(key.len() + 1 + bytes.len());
            out.extend_from_slice(key.as_bytes());
            out.push(b'\n');
            out.extend_from_slice(&bytes);
            let tmp = cache_file().with_extension("part");
            if std::fs::write(&tmp, &out).is_ok() {
                let _ = std::fs::rename(&tmp, cache_file());
            }
        });
    b
}

fn build_from_lists() -> Blocker {
    let dir = filters_dir();
    let mut lists = Vec::new();
    let skip = std::env::var_os("RIMBA_NO_ADBLOCK").is_some();
    if let (false, Ok(rd)) = (skip, std::fs::read_dir(&dir)) {
        for e in rd.flatten() {
            if e.path().extension().is_some_and(|x| x == "txt")
                && crate::settingsview::list_on(&e.path())
            {
                if let Ok(text) = std::fs::read_to_string(e.path()) {
                    eprintln!(
                        "[adblock] loaded {} ({} bytes)",
                        e.path().display(),
                        text.len()
                    );
                    lists.push(text);
                }
            }
        }
    }
    if lists.is_empty() {
        eprintln!(
            "[adblock] no filter lists in {}; run tools/fetch-filterlists.sh",
            dir.display()
        );
    }
    let started = std::time::Instant::now();
    let b = Blocker::from_lists(lists);
    eprintln!(
        "[adblock] engine built in {} ms",
        started.elapsed().as_millis()
    );
    b
}

// ---------------------------------------------------------------- geometry

pub fn sidebar_width(window_w: i32) -> i32 {
    (window_w / 5).clamp(px(240), px(320))
}

/// Screen bounds of the window's client area (inside the window manager's frame).
fn win_bounds(ui: &Ui) -> Rect {
    ui.window
        .as_ref()
        .map(|w| crate::platform::window_bounds(w).unwrap_or_else(|| w.bounds_in_screen()))
        .unwrap_or(Rect {
            x: 0,
            y: 0,
            width: 1280,
            height: 800,
        })
}

/// Make an overlay window a transient of the window (call outside `with_ui`).
pub fn attach(w: &Window) {
    if let Some(p) = with_ui(|ui| ui.window.clone()) {
        crate::platform::set_transient_for(w, &p);
    }
}

/// The overlay windows are hidden while the tab window is minimised, fullscreen or not on screen
/// (unmapped, or on another desktop).
fn overlays_allowed(ui: &Ui) -> bool {
    !ui.fullscreen
        && ui
            .window
            .as_ref()
            .is_some_and(|w| w.is_minimized() != 1 && tab_on_screen(w))
}

/// The window is minimised with its pinned sidebar beside the page. Windows itself hides the panels
/// with their window and shows them with it: hidden by Rimba as well, they came back a moment after
/// the page, and the window stood there with an empty strip.
fn windows_hides_panels(ui: &Ui) -> bool {
    cfg!(windows) && card_active(ui) && ui.window.as_ref().is_some_and(|w| w.is_minimized() == 1)
}

/// The tab window is mapped and so is its frame (a desktop switch unmaps it without any
/// minimised state).
fn tab_on_screen(w: &Window) -> bool {
    let h = w.xid();
    h == 0 || crate::xsurface::viewable(h)
}

/// The window's X id: the parent of the pages and the embedded panels.
fn host_xid(ui: &Ui) -> u64 {
    ui.window.as_ref().map_or(0, |w| w.xid())
}

/// Where the page menu goes: the window's X id (its parent) and the window's bounds, while
/// panels can be shown (not minimised, not fullscreen).
pub fn menu_host() -> Option<(u64, Rect)> {
    with_ui(|ui| {
        (overlays_allowed(ui) && host_xid(ui) != 0).then(|| (host_xid(ui), win_bounds(ui)))
    })
}

/// The X id of Rimba's window (0 before it exists).
pub fn main_xid() -> u64 {
    with_ui(|ui| host_xid(ui))
}

/// Something in the window was mapped or restacked (`Ev::HostRestack`): Chromium's own drawing
/// window goes below the pages again, and the embedded panels above them.
pub fn on_host_restack() {
    let (host, pages) = (main_xid(), crate::tabs::page_xids());
    crate::xsurface::sink_foreign(host, &pages);
    crate::panel::restack_embedded();
}

/// A held item's flyer is above everything else Rimba draws: raised again after any other
/// overlay was shown or placed (the sidebar, the drop zone, the hint).
pub fn raise_flyer() {
    if crate::panel::enabled(crate::panel::Kind::Flyer) {
        if with_ui(|ui| ui.flyer_open) {
            crate::panel::raise(crate::panel::Kind::Flyer);
        }
        return;
    }
    let w = with_ui(|ui| ui.flyer_open.then(|| ui.flyer_win.clone()).flatten());
    if let Some(w) = w {
        w.bring_to_top();
        crate::platform::raise_window(&w);
    }
}

/// The overlays' background: the sidebar surface colour of the current theme (opaque), so any
/// frame before a page has painted shows the panel's own colour, never the default light fill.
const SURFACE_DARK: u32 = 0xFF21_3625;
const SURFACE_LIGHT: u32 = 0xFFE7_F0E2;
/// Monochrome's `--sidebar-solid`, dark and light (tokens.css).
const SURFACE_DARK_MONO: u32 = 0xFF30_3030;
const SURFACE_LIGHT_MONO: u32 = 0xFFED_EDED;

thread_local! {
    /// Whether "system" resolves to dark (reported by the sidebar page).
    static SYSTEM_DARK: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// The panel colour for the chosen theme.
pub fn surface_color() -> u32 {
    let dark = match crate::settingsview::theme().as_str() {
        "dark" => true,
        "light" => false,
        _ => SYSTEM_DARK.with(|d| d.get()),
    };
    let mono = crate::settingsview::palette() == "mono";
    match (dark, mono) {
        (true, false) => SURFACE_DARK,
        (false, false) => SURFACE_LIGHT,
        (true, true) => SURFACE_DARK_MONO,
        (false, true) => SURFACE_LIGHT_MONO,
    }
}

/// The theme resolved to dark or light (the sidebar page says which); every overlay window takes
/// the new surface colour.
pub fn set_dark(on: bool) {
    let changed = SYSTEM_DARK.with(|d| d.replace(on)) != on;
    apply_surface();
    if changed {
        crate::settingsview::apply_web_theme();
    }
}

/// What "System" resolved to, as the sidebar page reported it.
pub fn system_dark() -> bool {
    SYSTEM_DARK.with(|d| d.get())
}

/// Paint every overlay window's own background with the surface colour.
pub fn apply_surface() {
    let c = surface_color();
    let wins = with_ui(|ui| {
        [
            &ui.sidebar_win,
            &ui.drop_win,
            &ui.cmd_win,
            &ui.toast_win,
            &ui.hint_win,
            &ui.box_win,
            &ui.settings_win,
            &ui.flyer_win,
        ]
        .into_iter()
        .flatten()
        .cloned()
        .collect::<Vec<_>>()
    });
    for w in wins {
        w.set_background_color(c);
    }
    // The window too: the margins around the page card are the window colour.
    if let Some(w) = with_ui(|ui| ui.window.clone()) {
        w.set_background_color(c);
    }
    crate::panel::recolor_corners(c);
}

/// Size, place and shape an overlay window while it is still unmapped, so the first frame it
/// shows is already the right size and clipped to its rounded rectangle: never the square,
/// unpainted window.
fn prepare(w: &Window, rect: &Rect, width: i32, radius: i32, corners: i32, clip_left: i32) {
    w.set_bounds(Some(rect));
    crate::platform::place_window(w, rect);
    crate::platform::set_shape(w, width, rect.height, radius, corners, clip_left);
}

/// Show an overlay window without taking the keyboard from the page.
fn show_overlay(w: &Window, active: Option<&Window>) {
    if w.is_visible() != 1 {
        crate::bridge::post_ui(raise_flyer);
        w.show();
        // Views sets its own window state when it maps the window (above, for these); say
        // again that it is left out of the taskbar and pager.
        crate::platform::set_skip_taskbar(w, true);
        if let Some(a) = active {
            // Stacked with its tab window, never above other applications.
            crate::platform::set_transient_for(w, a);
            // Only when Rimba already has the focus: a hover that maps an overlay must never
            // bring the tab window in front of the application that is active.
            if crate::platform::own_active() {
                a.activate();
            }
        }
    }
}

/// The drop zone: 120 px wide, 8 px in from the right edge, `min(360 px, 64%)` tall, centred.
pub fn zone_rect(b: &Rect) -> Rect {
    let h = px(DROP_MAX_H).min(b.height * 64 / 100);
    Rect {
        x: b.x + b.width - px(DROP_W) - px(DROP_INSET),
        y: b.y + (b.height - h) / 2,
        width: px(DROP_W),
        height: h,
    }
}

/// Screen bounds of the window's client area.
pub fn window_rect() -> Rect {
    with_ui(|ui| win_bounds(ui))
}

/// Gap between the page card and the tab window's edges (the Zen layout: the page is a rounded
/// card on a sidebar-coloured window, pinned only), and the card's corner radius (`--r-window`).
pub const CARD_INSET: i32 = 8;
pub const CARD_RADIUS: i32 = 10;

/// Whether the page is a card now: the sidebar is pinned and a page, the Box or Settings is shown
/// (these two also with no tab open), not fullscreen. The new-tab window (nothing shown) keeps its
/// floating look; unpinned the page runs edge to edge.
pub fn card_active(ui: &Ui) -> bool {
    ui.pinned && !ui.fullscreen && (ui.page.is_some() || ui.box_open || ui.settings_open)
}

/// The page card in screen coordinates: the tab window less 8 px on every side and, pinned, the
/// sidebar and a gap of 8 px on the left. The whole tab window when the page is not a card.
pub fn card_rect(ui: &Ui) -> Rect {
    let b = win_bounds(ui);
    if !card_active(ui) {
        return b;
    }
    let inset = px(CARD_INSET);
    let left = inset + sidebar_width(b.width) + inset;
    Rect {
        x: b.x + left,
        y: b.y + inset,
        width: (b.width - left - inset).max(1),
        height: (b.height - 2 * inset).max(1),
    }
}

thread_local! {
    /// Where the shown page was last put (X id and rectangle in the window), so an unchanged one
    /// is not moved again.
    static PLACED: std::cell::Cell<(u64, i32, i32, i32, i32)> = const { std::cell::Cell::new((0, 0, 0, 0, 0)) };
}

/// The page's rectangle in the window's coordinates: the card's (pinned), or the whole window.
pub fn page_rect_in_window(ui: &Ui) -> Rect {
    let (b, c) = (win_bounds(ui), card_rect(ui));
    Rect {
        x: c.x - b.x,
        y: c.y - b.y,
        width: c.width,
        height: c.height,
    }
}

thread_local! {
    /// A new tab whose page has not painted yet: its window is kept outside the visible area
    /// (mapped, so Chromium renders it) until the page reports its first paint, so the window's
    /// empty black and Chromium's blank white frame never show (`unveil`).
    static VEILED: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// What a new page's first paint reports (the observer in `PAINT_SCRIPT`).
pub const MSG_PAINT: &str = "__rimba_first_paint__";
/// Reports the page's first paint, at once if it has painted already.
pub const PAINT_SCRIPT: &str = "try{new PerformanceObserver(function(l,o){console.debug('__rimba_first_paint__');o.disconnect()}).observe({type:'paint',buffered:true})}catch(e){console.debug('__rimba_first_paint__')}";
/// The longest a new page stays out of sight when it never reports a paint.
const VEIL_MS: i64 = 1500;

/// Keep tab `tab`'s new page out of sight until it paints (or `VEIL_MS`).
pub fn veil(tab: u32) {
    VEILED.with(|v| v.set(Some(tab)));
    crate::bridge::post_ui_delayed(VEIL_MS, move || unveil(tab));
}

/// `is_veiled`, for the handlers (they run on the UI thread too).
fn is_veiled_any(tab: u32) -> bool {
    is_veiled(tab)
}

pub fn is_veiled(tab: u32) -> bool {
    VEILED.with(|v| v.get() == Some(tab))
}

/// Tab `tab`'s page painted (or waited long enough): put it in place.
pub fn unveil(tab: u32) {
    if VEILED.with(|v| v.get() == Some(tab)) {
        VEILED.with(|v| v.set(None));
        forget_page_place();
        place_page();
    }
}

thread_local! {
    /// Where each split pane was last put, so unchanged ones are not moved again.
    static SPLIT_PLACED: RefCell<Vec<(u64, i32, i32, i32, i32)>> = const { RefCell::new(Vec::new()) };
}

/// Split view: the area the panes share, in the window's coordinates, and each pane's tab, page
/// window and rectangle. None when one page is shown.
pub fn split_layout() -> Option<(Rect, Vec<(u32, u64, crate::split::R)>)> {
    with_ui(|ui| {
        let split = ui.split.as_ref()?;
        let tab = ui.page_tab?;
        if !split.contains(tab) || ui.fullscreen {
            return None;
        }
        let area = page_rect_in_window(ui);
        let r = crate::split::R {
            x: area.x,
            y: area.y,
            w: area.width,
            h: area.height,
        };
        let panes = split
            .rects(r)
            .into_iter()
            .map(|(t, rr)| {
                let xid = if t == tab {
                    ui.page_xid
                } else {
                    ui.panes.iter().find(|p| p.0 == t).map_or(0, |p| p.1)
                };
                (t, xid, rr)
            })
            .collect();
        Some((area, panes))
    })
}

/// Whether tab `tab`'s page is on screen in any window: a window's shown one, or a pane of its
/// split.
pub fn is_shown(tab: u32) -> bool {
    with_ui(|ui| {
        ui.page_tab == Some(tab)
            || ui.panes.iter().any(|p| p.0 == tab)
            || ui
                .others
                .iter()
                .any(|w| w.page_tab == Some(tab) || w.panes.iter().any(|p| p.0 == tab))
    })
}

/// Tab `tab`'s page left the windows that are not active (a favorite opened in another window):
/// none of them counts it as its shown page any more.
pub fn release_tab(tab: u32) {
    with_ui(|ui| {
        for w in ui.others.iter_mut().filter(|w| w.page_tab == Some(tab)) {
            w.page = None;
            w.page_xid = 0;
            w.page_tab = None;
        }
    });
}

/// The shown pages (tab and window), and the part of the screen they are in.
pub fn shown_pages(ui: &Ui) -> (Vec<(u32, u64)>, (i32, i32, i32, i32)) {
    let c = card_rect(ui);
    let pages = ui
        .page_tab
        .map(|t| (t, ui.page_xid))
        .into_iter()
        .chain(ui.panes.iter().copied())
        .collect();
    (pages, (c.x, c.y, c.width, c.height))
}

/// The tabs on screen now (the shown one first).
pub fn shown_tabs() -> Vec<u32> {
    with_ui(|ui| {
        ui.page_tab
            .into_iter()
            .chain(ui.panes.iter().map(|p| p.0))
            .collect()
    })
}

/// The split shown with the next `set_active` (and its other panes' page windows).
pub fn set_split(split: Option<crate::split::Node>, panes: Vec<(u32, u64)>) {
    with_ui(|ui| {
        ui.split = split;
        ui.panes = panes;
    });
    SPLIT_PLACED.with(|p| p.borrow_mut().clear());
}

/// Put the shown page's window at the card (or over the whole window); in split view, every
/// pane's page in its part of it, and the dividers between them.
pub fn place_page() {
    if let Some((area, panes)) = split_layout() {
        let veiled = panes.iter().any(|p| is_veiled(p.0));
        let now: Vec<(u64, i32, i32, i32, i32)> = panes
            .iter()
            .map(|(_, xid, r)| (*xid, if veiled { -r.w - 100 } else { r.x }, r.y, r.w, r.h))
            .collect();
        let changed = SPLIT_PLACED.with(|p| {
            let mut p = p.borrow_mut();
            let c = *p != now;
            *p = now.clone();
            c
        });
        if changed {
            for (xid, x, y, w, h) in now {
                if xid != 0 {
                    crate::xsurface::place(xid, x, y, w, h, false);
                }
            }
        }
        forget_page_place();
        crate::splitview::sync_dividers(Some(area));
        return;
    }
    crate::splitview::sync_dividers(None);
    let st = with_ui(|ui| {
        (ui.page_xid != 0).then(|| {
            let mut r = page_rect_in_window(ui);
            if ui.page_tab.is_some_and(is_veiled) {
                r.x = -r.width - 100;
            }
            (ui.page_xid, r)
        })
    });
    let Some((xid, r)) = st else { return };
    let now = (xid, r.x, r.y, r.width, r.height);
    if PLACED.with(|p| p.replace(now)) != now {
        crate::xsurface::place(xid, r.x, r.y, r.width, r.height, false);
    }
}

/// The place `place_page` remembers is forgotten (the page's window was hidden or replaced).
pub fn forget_page_place() {
    PLACED.with(|p| p.set((0, 0, 0, 0, 0)));
}

/// The corners of the page card follow it (or go away when it is not a card).
fn sync_corners() {
    if with_ui(|ui| windows_hides_panels(ui)) {
        return;
    }
    let st = with_ui(|ui| {
        (card_active(ui) && overlays_allowed(ui))
            .then(|| (card_rect(ui), ui.window.as_ref().map_or(0, |w| w.xid())))
    });
    match st {
        Some((r, parent)) => {
            let b = window_rect();
            crate::panel::show_corners(
                (r.x, r.y, r.width, r.height),
                (b.x, b.y),
                parent,
                surface_color(),
            )
        }
        None => crate::panel::hide_corners(),
    }
}

/// The page card of the shown tab window, in screen coordinates.
pub fn card_window_rect() -> Rect {
    with_ui(|ui| card_rect(ui))
}

/// In split view, how far the pane showing page window `xid` is from the page area's top left
/// (where `card_window_rect` starts); (0, 0) for anything else.
pub fn pane_offset(xid: u64) -> (i32, i32) {
    if xid == 0 {
        return (0, 0);
    }
    split_layout()
        .and_then(|(area, panes)| {
            panes
                .into_iter()
                .find(|p| p.1 == xid)
                .map(|p| (p.2.x - area.x, p.2.y - area.y))
        })
        .unwrap_or((0, 0))
}

/// Gap between the sidebar panel and the tab window's edges, and the panel's corner radius
/// (the concept's floating panel: `.side` is inset 8 px with 16 px corners).
pub const SIDE_INSET: i32 = 8;
const SIDE_RADIUS: i32 = 16;

/// Place the sidebar window: a panel of fixed size, 8 px in from the tab window's left, top and
/// bottom edges. The window never leaves the tab window: it stays at its final x, the page inside
/// it slides left with a CSS transform (`slide` event) and the window's shape keeps only the part
/// that is still in view, so the panel comes out of the window's left edge and nothing is ever
/// drawn outside the tab window. A fully slid-out panel is unmapped.
fn place_sidebar(ui: &Ui) {
    if osr(crate::panel::Kind::Sidebar) {
        return place_sidebar_panel(ui);
    }
    let Some(sb) = &ui.sidebar_win else { return };
    let b = win_bounds(ui);
    let sw = sidebar_width(b.width);
    let hidden_px = (sw as f32 * (1.0 - ui.slide)).round().clamp(0.0, sw as f32) as i32;
    let visible = sw - hidden_px;
    let rect = Rect {
        x: b.x + SIDE_INSET,
        y: b.y + SIDE_INSET,
        width: sw,
        height: (b.height - 2 * SIDE_INSET).max(1),
    };
    if std::env::var_os("RIMBA_DEBUG").is_some() {
        eprintln!(
            "[layout] sidebar to {},{} {}x{} slide={:.2} visible={visible}",
            rect.x, rect.y, rect.width, rect.height, ui.slide
        );
    }
    // Flat on the window colour, pinned beside the page card: no rounded corners.
    let radius = if card_active(ui) { 0 } else { SIDE_RADIUS };
    let shown = (visible > 0 || ui.pinned) && overlays_allowed(ui);
    // Show first, then place: mapping a window can move it (the window manager places it by its
    // own rules), so the bounds are set once it is mapped.
    let corners = if visible >= sw {
        crate::platform::ALL_CORNERS
    } else {
        crate::platform::RIGHT_CORNERS
    };
    if shown {
        // Shaped before it is mapped (the first frame of a reveal is its first slide frame).
        prepare(sb, &rect, visible.max(1), radius, corners, 0);
        show_overlay(sb, ui.window.as_ref());
    }
    sb.set_bounds(Some(&rect));
    if shown {
        crate::platform::place_window(sb, &rect);
        // Only the right corners are rounded while the left edge is still sliding out of view.
        crate::platform::set_shape(sb, visible.max(1), rect.height, radius, corners, 0);
        if let Some(v) = &ui.sidebar {
            emit(
                v,
                "slide",
                &crate::messages::to_json(&crate::messages::Slide { x: -hidden_px }),
            );
        }
    }
    if shown {
        sb.bring_to_top();
    } else {
        sb.hide();
    }
}

/// The off-screen sidebar: an X window of Rimba's own that the window manager does not manage, so
/// it can only ever be where this puts it. It stays the size of the panel; sliding moves the
/// window itself left (the tab window's edge clips it) while the frame it already drew moves
/// with it, so the page is not drawn again per step.
fn place_sidebar_panel(ui: &Ui) {
    use crate::panel::{self, Kind};
    if windows_hides_panels(ui) {
        return;
    }
    let b = win_bounds(ui);
    let sw = sidebar_width(b.width);
    let hidden_px = (sw as f32 * (1.0 - ui.slide)).round().clamp(0.0, sw as f32) as i32;
    let visible = sw - hidden_px;
    let shown = (visible > 0 || ui.pinned) && overlays_allowed(ui);
    panel::set_flat(Kind::Sidebar, card_active(ui));
    if !shown {
        panel::hide(Kind::Sidebar);
        return;
    }
    let newly = panel::rect(Kind::Sidebar).is_none();
    if newly && !ui.pinned {
        let (pages, area) = shown_pages(ui);
        crate::tabs::thumbs::take(&pages, area);
    }
    let inset = px(SIDE_INSET);
    let rect = (
        b.x + inset - hidden_px,
        b.y + inset,
        sw,
        (b.height - 2 * inset).max(1),
    );
    let parent = host_xid(ui);
    panel::present(Kind::Sidebar, rect, parent, (b.x, b.y, b.width, b.height));
    if newly {
        panel::raise(Kind::Sidebar);
        crate::bridge::post_ui(raise_flyer);
    }
}

/// The command bar's window: centred on the page card, 14% from the top, 640 px wide (less in
/// a narrow window), as tall as its content up to 60% of the window.
pub fn cmd_rect(ui: &Ui) -> Rect {
    let b = card_rect(ui);
    let width = px(CMD_W).min(b.width - 2 * px(CMD_MARGIN)).max(px(320));
    let most = (b.height * 60 / 100).max(px(CMD_MIN_H));
    // Drawn off-screen, the window keeps its greatest height while it is open and its shape
    // follows the content (`panel`): typing never resizes it, so no frame shows the page or an
    // old frame in a part that was just added.
    let height = if osr(crate::panel::Kind::Cmd) {
        most
    } else {
        ui.cmd_h.clamp(CMD_MIN_H, most)
    };
    Rect {
        x: b.x + (b.width - width) / 2,
        y: b.y + b.height * 14 / 100,
        width,
        height,
    }
}

/// Keep an open command bar on the tab window (a move, a resize, a new content height); a bar
/// whose tab window went fullscreen or minimised closes without taking the keyboard.
fn place_cmd(ui: &Ui) {
    if !ui.cmd_open || ui.cmd_pending {
        return;
    }
    if osr(crate::panel::Kind::Cmd) {
        if !overlays_allowed(ui) {
            crate::bridge::post_ui(|| crate::cmdbar::close(false));
            return;
        }
        let (r, b) = (cmd_rect(ui), win_bounds(ui));
        if crate::panel::rect(crate::panel::Kind::Cmd).is_some() {
            crate::panel::present(
                crate::panel::Kind::Cmd,
                (r.x, r.y, r.width, r.height),
                host_xid(ui),
                (b.x, b.y, b.width, b.height),
            );
        }
        return;
    }
    let Some(cw) = &ui.cmd_win else { return };
    if !overlays_allowed(ui) {
        crate::bridge::post_ui(|| crate::cmdbar::close(false));
        return;
    }
    let rect = cmd_rect(ui);
    cw.set_bounds(Some(&rect));
    crate::platform::place_window(cw, &rect);
    crate::platform::set_shape(
        cw,
        rect.width,
        rect.height,
        16,
        crate::platform::ALL_CORNERS,
        0,
    );
}

/// The Ctrl+Tab list, `height` tall if there is room: in the middle of the page card. Nothing is
/// shown while the window is fullscreen or minimised (Ctrl+Tab itself still works).
pub fn show_switcher(width: i32, height: i32) {
    let at =
        with_ui(|ui| overlays_allowed(ui).then(|| (card_rect(ui), host_xid(ui), win_bounds(ui))));
    let Some((c, parent, b)) = at else { return };
    let margin = 2 * px(CMD_MARGIN);
    let w = px(width).min(c.width - margin).max(px(240));
    let h = px(height).min(c.height - margin).max(px(56));
    crate::panel::show(
        crate::panel::Kind::Switcher,
        (c.x + (c.width - w) / 2, c.y + (c.height - h) / 2, w, h),
        parent,
        (b.x, b.y, b.width, b.height),
    );
    crate::panel::raise(crate::panel::Kind::Switcher);
}

/// The width the Ctrl+Tab list may take, in units of the interface.
pub fn switcher_room() -> i32 {
    with_ui(|ui| css(card_rect(ui).width) - 2 * CMD_MARGIN)
}

/// Place the command bar now (its content changed height).
pub fn place_cmd_now() {
    with_ui(|ui| place_cmd(ui));
}

/// Map the command bar, above the tab window, and give it the keyboard. False when it cannot
/// be shown (no window yet, or the tab window is fullscreen or minimised).
pub fn show_cmd() -> bool {
    crate::tabs::thumbs::take_shown();
    if osr(crate::panel::Kind::Cmd) {
        let shown = with_ui(|ui| {
            overlays_allowed(ui).then(|| (cmd_rect(ui), host_xid(ui), win_bounds(ui)))
        });
        let Some((r, parent, b)) = shown else {
            return false;
        };
        if !crate::panel::show(
            crate::panel::Kind::Cmd,
            (r.x, r.y, r.width, r.height),
            parent,
            (b.x, b.y, b.width, b.height),
        ) {
            return false;
        }
        crate::panel::raise(crate::panel::Kind::Cmd);
        // The window is mapped when its first frame is ready; the keyboard follows it.
        crate::panel::when_mapped(crate::panel::Kind::Cmd, || {
            crate::panel::focus(crate::panel::Kind::Cmd)
        });
        return true;
    }
    let shown = with_ui(|ui| {
        if !overlays_allowed(ui) {
            return None;
        }
        Some((ui.cmd_win.clone()?, ui.cmd.clone(), cmd_rect(ui)))
    });
    let Some((win, view, rect)) = shown else {
        return false;
    };
    prepare(&win, &rect, rect.width, 16, crate::platform::ALL_CORNERS, 0);
    win.show();
    crate::platform::set_skip_taskbar(&win, true);
    attach(&win);
    win.set_bounds(Some(&rect));
    crate::platform::place_window(&win, &rect);
    crate::platform::set_shape(
        &win,
        rect.width,
        rect.height,
        16,
        crate::platform::ALL_CORNERS,
        0,
    );
    win.bring_to_top();
    win.activate();
    if let Some(view) = view {
        view.request_focus();
        if let Some(h) = view.browser().and_then(|b| b.host()) {
            h.set_focus(1);
        }
    }
    true
}

pub fn hide_cmd() {
    if osr(crate::panel::Kind::Cmd) {
        crate::panel::hide(crate::panel::Kind::Cmd);
        return;
    }
    if let Some(w) = with_ui(|ui| ui.cmd_win.clone()) {
        w.hide();
    }
}

/// The toast's window: as wide as its content (up to a limit), centred over the page card, 24 px
/// above its bottom.
fn toast_rect(ui: &Ui) -> Rect {
    let b = card_rect(ui);
    let width = px(ui.toast_w.clamp(160, TOAST_MAX_W))
        .min(b.width - 2 * px(CMD_MARGIN))
        .max(px(160));
    let x = if ui.toast_right {
        b.x + b.width - width - px(TOAST_BOTTOM)
    } else {
        b.x + (b.width - width) / 2
    };
    Rect {
        x,
        y: b.y + b.height - px(TOAST_H) - px(TOAST_BOTTOM),
        width,
        height: px(TOAST_H),
    }
}

/// The toast page reported how wide its content is: size the window to it.
pub fn set_toast_width(w: i32) {
    let changed = with_ui(|ui| {
        let changed = ui.toast_w != w;
        ui.toast_w = w;
        changed
    });
    if changed {
        with_ui(place_toast);
    }
}

/// Keep a shown toast on the tab window; one whose tab window went fullscreen or minimised is
/// withdrawn (it is not shown again: its time is nearly up anyway).
fn place_toast(ui: &mut Ui) {
    if !ui.toast_open {
        return;
    }
    if crate::panel::enabled(crate::panel::Kind::Toast) {
        if !overlays_allowed(ui) {
            crate::panel::hide(crate::panel::Kind::Toast);
            ui.toast_open = false;
            return;
        }
        let r = toast_rect(ui);
        let b = win_bounds(ui);
        crate::panel::place(
            crate::panel::Kind::Toast,
            (r.x, r.y, r.width, r.height),
            (b.x, b.y, b.width, b.height),
        );
        return;
    }
    let Some(tw) = ui.toast_win.clone() else {
        return;
    };
    if !overlays_allowed(ui) {
        tw.hide();
        ui.toast_open = false;
        return;
    }
    let rect = toast_rect(ui);
    tw.set_bounds(Some(&rect));
    crate::platform::place_window(&tw, &rect);
    crate::platform::set_shape(
        &tw,
        rect.width,
        rect.height,
        rect.height / 2,
        crate::platform::ALL_CORNERS,
        0,
    );
}

/// Show the toast window without taking the keyboard from the page. False when it cannot be
/// shown (no window yet, or the tab window is fullscreen or minimised).
pub fn show_toast_window() -> bool {
    if crate::panel::enabled(crate::panel::Kind::Toast) {
        let shown = with_ui(|ui| {
            if !overlays_allowed(ui) {
                return None;
            }
            ui.toast_open = true;
            Some((toast_rect(ui), ui.window.clone(), win_bounds(ui)))
        });
        let Some((r, win, b)) = shown else {
            return false;
        };
        let parent = win.map_or(0, |w| w.xid());
        if !crate::panel::show(
            crate::panel::Kind::Toast,
            (r.x, r.y, r.width, r.height),
            parent,
            (b.x, b.y, b.width, b.height),
        ) {
            with_ui(|ui| ui.toast_open = false);
            return false;
        }
        crate::panel::raise(crate::panel::Kind::Toast);
        // The window takes no keyboard (it is never focusable); a window mapped around the same
        // time (the sidebar) may, so give it back to the page, now and shortly after.
        crate::tabs::refocus();
        crate::bridge::post_ui_delayed(80, crate::tabs::refocus);
        return true;
    }
    let shown = with_ui(|ui| {
        if !overlays_allowed(ui) {
            return None;
        }
        let tw = ui.toast_win.clone()?;
        ui.toast_open = true;
        Some((tw, toast_rect(ui), ui.window.clone()))
    });
    let Some((tw, rect, active)) = shown else {
        return false;
    };
    prepare(
        &tw,
        &rect,
        rect.width,
        rect.height / 2,
        crate::platform::ALL_CORNERS,
        0,
    );
    show_overlay(&tw, active.as_ref());
    crate::platform::place_window(&tw, &rect);
    crate::platform::set_shape(
        &tw,
        rect.width,
        rect.height,
        rect.height / 2,
        crate::platform::ALL_CORNERS,
        0,
    );
    tw.bring_to_top();
    // Mapping a window can move the keyboard to it: give it back to the page, now and shortly after.
    crate::tabs::refocus();
    crate::bridge::post_ui_delayed(80, crate::tabs::refocus);
    true
}

pub fn hide_toast_window() {
    if crate::panel::enabled(crate::panel::Kind::Toast) {
        with_ui(|ui| ui.toast_open = false);
        crate::panel::hide(crate::panel::Kind::Toast);
        return;
    }
    let tw = with_ui(|ui| {
        ui.toast_open = false;
        ui.toast_win.clone()
    });
    if let Some(w) = tw {
        w.hide();
    }
}

/// The hint's window: flush with the right edge of the page card, at its vertical centre
/// (fixed: it does not follow the pointer).
fn hint_rect(ui: &Ui) -> Rect {
    let b = card_rect(ui);
    let top = ((b.height - px(HINT_H)) / 2).max(0);
    Rect {
        x: b.x + b.width - px(HINT_W),
        y: b.y + top,
        width: px(HINT_W),
        height: px(HINT_H),
    }
}

/// Whether the hint may show now: not in fullscreen or minimised, not during a drag, not with the
/// command bar open.
fn hint_allowed(ui: &Ui) -> bool {
    overlays_allowed(ui)
        && !ui.drop_visible
        && !ui.cmd_open
        && !ui.box_open
        && !ui.settings_open
        && !crate::platform::foreign_active()
}

/// Keep a shown hint on the tab window; one that may not show any more is withdrawn.
fn place_hint(ui: &mut Ui) {
    if !ui.hint_open {
        return;
    }
    if crate::panel::enabled(crate::panel::Kind::Hint) {
        if !hint_allowed(ui) {
            crate::panel::hide(crate::panel::Kind::Hint);
            ui.hint_open = false;
            return;
        }
        let (r, b) = (hint_rect(ui), win_bounds(ui));
        crate::panel::place(
            crate::panel::Kind::Hint,
            (r.x, r.y, r.width, r.height),
            (b.x, b.y, b.width, b.height),
        );
        return;
    }
    let Some(hw) = ui.hint_win.clone() else {
        return;
    };
    if !hint_allowed(ui) {
        hw.hide();
        ui.hint_open = false;
        return;
    }
    let rect = hint_rect(ui);
    hw.set_bounds(Some(&rect));
    crate::platform::place_window(&hw, &rect);
    crate::platform::set_shape(
        &hw,
        rect.width,
        rect.height,
        16,
        crate::platform::LEFT_CORNERS,
        0,
    );
}

/// Show the hint at the centre of the right edge. False when it may not show.
pub fn show_hint_window() -> bool {
    if crate::panel::enabled(crate::panel::Kind::Hint) {
        let shown = with_ui(|ui| {
            if !hint_allowed(ui) {
                return None;
            }
            let newly = !ui.hint_open;
            ui.hint_open = true;
            Some((hint_rect(ui), ui.window.clone(), win_bounds(ui), newly))
        });
        let Some((r, win, b, newly)) = shown else {
            return false;
        };
        let parent = win.map_or(0, |w| w.xid());
        if !crate::panel::show(
            crate::panel::Kind::Hint,
            (r.x, r.y, r.width, r.height),
            parent,
            (b.x, b.y, b.width, b.height),
        ) {
            with_ui(|ui| ui.hint_open = false);
            return false;
        }
        crate::panel::raise(crate::panel::Kind::Hint);
        if newly {
            crate::tabs::refocus();
            crate::bridge::post_ui_delayed(80, crate::tabs::refocus);
        }
        return true;
    }
    let shown = with_ui(|ui| {
        if !hint_allowed(ui) {
            return None;
        }
        let hw = ui.hint_win.clone()?;
        let newly = !ui.hint_open;
        ui.hint_open = true;
        Some((hw, hint_rect(ui), ui.window.clone(), newly))
    });
    let Some((hw, rect, active, newly)) = shown else {
        return false;
    };
    prepare(&hw, &rect, rect.width, 16, crate::platform::LEFT_CORNERS, 0);
    show_overlay(&hw, active.as_ref());
    crate::platform::place_window(&hw, &rect);
    crate::platform::set_shape(
        &hw,
        rect.width,
        rect.height,
        16,
        crate::platform::LEFT_CORNERS,
        0,
    );
    hw.bring_to_top();
    if newly {
        // Mapping a window can move the keyboard to it: give it back to the page.
        crate::tabs::refocus();
        crate::bridge::post_ui_delayed(80, crate::tabs::refocus);
    }
    true
}

pub fn hide_hint_window() {
    if crate::panel::enabled(crate::panel::Kind::Hint) {
        with_ui(|ui| ui.hint_open = false);
        crate::panel::hide(crate::panel::Kind::Hint);
        return;
    }
    let hw = with_ui(|ui| {
        ui.hint_open = false;
        ui.hint_win.clone()
    });
    if let Some(w) = hw {
        w.hide();
    }
}

/// The Box's window: the page card.
fn box_rect(ui: &Ui) -> Rect {
    card_rect(ui)
}

/// Keep an open Settings window on the tab window; one whose tab window went fullscreen or
/// minimised closes.
fn place_settings(ui: &Ui) {
    if !ui.settings_open {
        return;
    }
    if osr(crate::panel::Kind::Settings) {
        if !overlays_allowed(ui) {
            eprintln!("[settings] dismissed by layout: overlays not allowed");
            crate::bridge::post_ui(|| {
                crate::settingsview::dismiss();
            });
            return;
        }
        let (r, b) = (box_rect(ui), win_bounds(ui));
        crate::panel::present(
            crate::panel::Kind::Settings,
            (r.x, r.y, r.width, r.height),
            host_xid(ui),
            (b.x, b.y, b.width, b.height),
        );
        return;
    }
    let Some(sw) = &ui.settings_win else { return };
    if !overlays_allowed(ui) {
        crate::bridge::post_ui(|| {
            crate::settingsview::dismiss();
        });
        return;
    }
    let rect = box_rect(ui);
    sw.set_bounds(Some(&rect));
    crate::platform::place_window(sw, &rect);
}

/// Map Settings over the tab window and give it the keyboard. False when it cannot be shown.
pub fn show_settings() -> bool {
    if osr(crate::panel::Kind::Settings) {
        use crate::panel::{self, Kind};
        // In the tab window itself, where the page card is (the whole window unpinned), under
        // the sidebar: the same window, size and sidebar as a tab.
        let shown = with_ui(|ui| {
            overlays_allowed(ui).then(|| {
                ui.settings_open = true;
                (box_rect(ui), host_xid(ui), win_bounds(ui))
            })
        });
        let Some((r, parent, b)) = shown else {
            eprintln!("[settings] not shown: fullscreen, minimised or the window is off screen");
            return false;
        };
        panel::wake(Kind::Settings);
        if !panel::show(
            Kind::Settings,
            (r.x, r.y, r.width, r.height),
            parent,
            (b.x, b.y, b.width, b.height),
        ) {
            with_ui(|ui| ui.settings_open = false);
            eprintln!("[settings] not shown: the panel has no browser or window");
            return false;
        }
        panel::raise(Kind::Settings);
        panel::when_mapped(Kind::Settings, || panel::focus(Kind::Settings));
        layout();
        crate::tabs::refresh_window_title();
        return true;
    }
    let shown = with_ui(|ui| {
        if !overlays_allowed(ui) {
            return None;
        }
        let win = ui.settings_win.clone()?;
        ui.settings_open = true;
        Some((win, ui.settings_view.clone(), box_rect(ui)))
    });
    let Some((win, view, rect)) = shown else {
        return false;
    };
    win.show();
    crate::platform::set_skip_taskbar(&win, true);
    attach(&win);
    win.set_bounds(Some(&rect));
    crate::platform::place_window(&win, &rect);
    win.bring_to_top();
    win.activate();
    if let Some(view) = view {
        view.request_focus();
        if let Some(h) = view.browser().and_then(|b| b.host()) {
            h.set_focus(1);
        }
    }
    layout();
    raise_above_box();
    true
}

pub fn hide_settings_window() {
    // The vault helper page stays open (it reports the vault's lock to the address bar's key);
    // it is closed at quit (`extensions::close_windows`).
    let sw = with_ui(|ui| {
        ui.settings_open = false;
        ui.settings_win.clone()
    });
    crate::tabs::refresh_window_title();
    if osr(crate::panel::Kind::Settings) {
        crate::panel::hide(crate::panel::Kind::Settings);
    } else if let Some(w) = sw {
        w.hide();
    }
    layout_if_empty();
}

/// Keep an open Box on the tab window; one whose tab window went fullscreen or minimised closes.
fn place_box(ui: &Ui) {
    if !ui.box_open {
        return;
    }
    if osr(crate::panel::Kind::Box) {
        if !overlays_allowed(ui) {
            crate::bridge::post_ui(|| crate::boxview::close(false));
            return;
        }
        let (r, b) = (box_rect(ui), win_bounds(ui));
        crate::panel::present(
            crate::panel::Kind::Box,
            (r.x, r.y, r.width, r.height),
            host_xid(ui),
            (b.x, b.y, b.width, b.height),
        );
        return;
    }
    let Some(bw) = &ui.box_win else { return };
    if !overlays_allowed(ui) {
        crate::bridge::post_ui(|| crate::boxview::close(false));
        return;
    }
    let rect = box_rect(ui);
    bw.set_bounds(Some(&rect));
    crate::platform::place_window(bw, &rect);
}

/// Map the Box over the tab window and give it the keyboard. False when it cannot be shown (no
/// window yet, or the tab window is fullscreen or minimised).
pub fn show_box() -> bool {
    if osr(crate::panel::Kind::Box) {
        use crate::panel::{self, Kind};
        // In the tab window itself where the page card is, under the sidebar (as Settings).
        let shown = with_ui(|ui| {
            overlays_allowed(ui).then(|| {
                ui.box_open = true;
                (box_rect(ui), host_xid(ui), win_bounds(ui))
            })
        });
        let Some((r, parent, b)) = shown else {
            return false;
        };
        panel::wake(Kind::Box);
        if !panel::show(
            Kind::Box,
            (r.x, r.y, r.width, r.height),
            parent,
            (b.x, b.y, b.width, b.height),
        ) {
            with_ui(|ui| ui.box_open = false);
            return false;
        }
        panel::raise(Kind::Box);
        panel::when_mapped(Kind::Box, || panel::focus(Kind::Box));
        layout();
        crate::tabs::refresh_window_title();
        return true;
    }
    let shown = with_ui(|ui| {
        if !overlays_allowed(ui) {
            return None;
        }
        let win = ui.box_win.clone()?;
        ui.box_open = true;
        Some((win, ui.box_view.clone(), box_rect(ui)))
    });
    let Some((win, view, rect)) = shown else {
        return false;
    };
    win.show();
    crate::platform::set_skip_taskbar(&win, true);
    attach(&win);
    win.set_bounds(Some(&rect));
    crate::platform::place_window(&win, &rect);
    win.bring_to_top();
    win.activate();
    if let Some(view) = view {
        view.request_focus();
        if let Some(h) = view.browser().and_then(|b| b.host()) {
            h.set_focus(1);
        }
    }
    layout();
    raise_above_box();
    true
}

/// What belongs above the Box: the sidebar while it is out, a toast on screen. Called whenever
/// the Box has been raised (it is shown, or given the keyboard).
pub fn raise_above_box() {
    let (sb, tw) = with_ui(|ui| {
        let sidebar_out = (ui.slide > 0.0 || ui.expanded || ui.pinned) && overlays_allowed(ui);
        (
            sidebar_out.then(|| ui.sidebar_win.clone()).flatten(),
            ui.toast_open.then(|| ui.toast_win.clone()).flatten(),
        )
    });
    if let Some(w) = sb {
        w.bring_to_top();
    }
    if let Some(w) = tw {
        w.bring_to_top();
    }
    crate::panel::raise_corners();
    if with_ui(|ui| ui.toast_open) && crate::panel::enabled(crate::panel::Kind::Toast) {
        crate::panel::raise(crate::panel::Kind::Toast);
    }
}

pub fn hide_box_window() {
    let bw = with_ui(|ui| {
        ui.box_open = false;
        ui.box_win.clone()
    });
    crate::tabs::refresh_window_title();
    if osr(crate::panel::Kind::Box) {
        crate::panel::hide(crate::panel::Kind::Box);
    } else if let Some(w) = bw {
        w.hide();
    }
    layout_if_empty();
}

/// The Box or Settings went with no tab under it: the sidebar floats again.
fn layout_if_empty() {
    if with_ui(|ui| ui.page.is_none()) {
        layout();
    }
}

/// Recompute and apply every window's bounds. Called on resize, pin and drop-zone changes.
pub fn layout() {
    let b = window_rect();
    crate::page_menu::window_changed((b.x, b.y, b.width, b.height));
    let sidebar_event = with_ui(|ui| {
        let b = win_bounds(ui);
        let w = b.width;
        let sw = sidebar_width(w);
        if ui.pinned {
            ui.slide = 1.0;
        }
        place_sidebar(ui);
        if osr(crate::panel::Kind::Zone) {
            let rect = zone_rect(&card_rect(ui));
            if ui.drop_visible && overlays_allowed(ui) {
                let parent = ui.window.as_ref().map_or(0, |w| w.xid());
                crate::panel::present(
                    crate::panel::Kind::Zone,
                    (rect.x, rect.y, rect.width, rect.height),
                    parent,
                    (b.x, b.y, b.width, b.height),
                );
                crate::panel::raise(crate::panel::Kind::Zone);
            } else {
                crate::panel::hide(crate::panel::Kind::Zone);
            }
        } else if let Some(dw) = &ui.drop_win {
            let rect = zone_rect(&card_rect(ui));
            if ui.drop_visible && overlays_allowed(ui) {
                prepare(dw, &rect, rect.width, 16, crate::platform::ALL_CORNERS, 0);
                show_overlay(dw, ui.window.as_ref());
                dw.set_bounds(Some(&rect));
                crate::platform::place_window(dw, &rect);
                crate::platform::set_shape(
                    dw,
                    rect.width,
                    rect.height,
                    16,
                    crate::platform::ALL_CORNERS,
                    0,
                );
                dw.bring_to_top();
            } else {
                dw.set_bounds(Some(&rect));
                dw.hide();
            }
        }
        place_cmd(ui);
        place_toast(ui);
        place_hint(ui);
        place_box(ui);
        place_settings(ui);
        crate::bridge::post_ui(raise_flyer);
        let json = crate::messages::to_json(&crate::messages::Layout {
            sidebar_width: css(sw),
            pinned: ui.pinned,
            expanded: ui.expanded,
            flat: card_active(ui),
        });
        (ui.sidebar.is_some() || osr(crate::panel::Kind::Sidebar)).then_some(json)
    });
    if let Some(json) = sidebar_event {
        emit_sidebar("layout", &json);
    }
    place_page();
    sync_corners();
    sync_window_frame();
}

// ---- sidebar slide, animated here because an overlay view cannot be transparent:
// the view keeps one size and its position moves (compositor-only, no relayout).

const REVEAL_MS: f32 = 320.0;
const HIDE_MS: f32 = 240.0;

/// cubic-bezier(x1, y1, x2, y2) at time `t`, solved by bisection.
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let bez = |a: f32, b: f32, u: f32| {
        3.0 * a * u * (1.0 - u).powi(2) + 3.0 * b * u * u * (1.0 - u) + u.powi(3)
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if bez(x1, x2, mid) < t {
            lo = mid
        } else {
            hi = mid
        }
    }
    bez(y1, y2, (lo + hi) / 2.0)
}

/// `--ease-out`: cubic-bezier(0.23, 1, 0.32, 1).
fn ease_out(t: f32) -> f32 {
    bezier(0.23, 1.0, 0.32, 1.0, t)
}

wrap_task! {
    struct SlideTick {
        generation: std::sync::Arc<std::sync::atomic::AtomicU32>,
        mine: u32,
    }

    impl Task {
        fn execute(&self) {
            if self.generation.load(std::sync::atomic::Ordering::SeqCst) == self.mine {
                slide_step(self.mine);
            }
        }
    }
}

static SLIDE_GEN: OnceLock<std::sync::Arc<std::sync::atomic::AtomicU32>> = OnceLock::new();

fn slide_gen() -> std::sync::Arc<std::sync::atomic::AtomicU32> {
    SLIDE_GEN.get_or_init(Default::default).clone()
}

fn schedule_tick(mine: u32) {
    let mut task = SlideTick::new(slide_gen(), mine);
    post_delayed_task(ThreadId::UI, Some(&mut task), 8);
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

fn slide_step(mine: u32) {
    let done = with_ui(|ui| {
        let Some(anim) = ui.anim else { return true };
        let dur = if anim.to > anim.from {
            REVEAL_MS
        } else {
            HIDE_MS
        };
        let t = ((anim.started.elapsed().as_secs_f32() * 1000.0) / dur).min(1.0);
        ui.slide = anim.from + (anim.to - anim.from) * ease_out(t);
        place_sidebar(ui);
        if t >= 1.0 {
            ui.anim = None;
            if ui.slide <= 0.0 && !ui.pinned {
                if let Some(sb) = &ui.sidebar_win {
                    sb.hide();
                }
            }
            return true;
        }
        false
    });
    if done {
        start_edge_poll();
        let (expanded, pointer_ms) = with_ui(|ui| (ui.expanded, ui.pointer_ts));
        if expanded && pointer_ms > 0.0 {
            eprintln!(
                "[timing] sidebar reveal: pointer detected to fully shown {:.0} ms",
                now_ms() - pointer_ms
            );
        }
    } else {
        schedule_tick(mine);
    }
}

/// Slide the sidebar in or out. `pointer_ms` is the epoch time of the pointer event that
/// asked for it (0 if unknown), used for the reveal timing log.
/// The pointer entered the sidebar's page (`sidebar.expand`): it keeps a panel that is out, or on
/// its way out or in, open. A hidden panel is revealed by the edge poll alone, which waits
/// `reveal_ms` first: the page's own event must not open it sooner.
pub fn sidebar_entered(pointer_ms: f64) {
    let out = with_ui(|ui| ui.slide > 0.0 || ui.anim.is_some());
    if out {
        set_sidebar_expanded(true, pointer_ms);
    } else if std::env::var_os("RIMBA_DEBUG").is_some() {
        eprintln!("[sidebar] entered while hidden: left to the edge poll");
    }
}

pub fn set_sidebar_expanded(on: bool, pointer_ms: f64) {
    let started = with_ui(|ui| {
        if (ui.pinned || ui.hold) && !on {
            return false;
        }
        if ui.fullscreen && on {
            return false;
        }
        // Already there, or already on its way there: leave the slide alone (a drag asks on every move).
        if ui.expanded == on && ui.anim.is_none_or(|a| (a.to > 0.5) == on) {
            return false;
        }
        ui.expanded = on;
        ui.pointer_ts = pointer_ms;
        ui.anim = Some(Anim {
            from: ui.slide,
            to: if on { 1.0 } else { 0.0 },
            started: std::time::Instant::now(),
        });
        true
    });
    if started {
        if pointer_ms > 0.0 && on {
            eprintln!(
                "[timing] sidebar reveal: pointer detected to first movement {:.0} ms (detection = the 30 ms edge poll, or the DOM event time when the pointer entered the view)",
                now_ms() - pointer_ms
            );
        }
        // Reduced motion: no slide, the panel is in place at once (a window has no fade of its own).
        if with_ui(|ui| ui.reduce_motion) {
            slide_gen().fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            with_ui(|ui| {
                ui.slide = if on { 1.0 } else { 0.0 };
                ui.anim = None;
                place_sidebar(ui);
            });
            start_edge_poll();
            return;
        }
        let mine = slide_gen().fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        slide_step(mine);
    }
}

pub fn set_pinned(on: bool) {
    eprintln!("[sidebar] pinned={on}");
    with_ui(|ui| {
        ui.pinned = on;
        if on {
            ui.expanded = true;
            ui.slide = 1.0;
            ui.anim = None;
        } else {
            ui.expanded = true; // stays open until the pointer leaves
        }
    });
    layout();
    start_edge_poll();
    crate::tabs::mark_dirty();
}

/// The sidebar holds itself open while one of its inputs has focus.
pub fn set_hold(on: bool) {
    with_ui(|ui| ui.hold = on);
    start_edge_poll();
}

/// Open the sidebar for `ms` (a save is landing in its Shelf): it closes by itself after that
/// unless the pointer is in it, or it is pinned.
pub fn peek_sidebar(ms: u64) {
    let token = PEEK_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    with_ui(|ui| ui.peeking = true);
    set_sidebar_expanded(true, 0.0);
    crate::bridge::post_ui_delayed(ms as i64, move || {
        if PEEK_GEN.load(std::sync::atomic::Ordering::SeqCst) == token {
            with_ui(|ui| ui.peeking = false);
            start_edge_poll();
        }
    });
}

static PEEK_GEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn toggle_pin() {
    let on = with_ui(|ui| !ui.pinned);
    set_pinned(on);
}

pub fn set_drop_visible(on: bool) {
    let changed = with_ui(|ui| {
        let changed = ui.drop_visible != on;
        ui.drop_visible = on;
        changed
    });
    if changed {
        if on {
            crate::hint::hide();
            crate::flyer::start_near_poll();
        }
        layout();
        emit_zone(
            if on { "drop.show" } else { "drop.hide" },
            &crate::messages::to_json(&crate::messages::Empty {}),
        );
    }
}

pub fn sidebar_ready() {
    layout();
    start_edge_poll();
    crate::tabs::sync_sidebar();
    // What the sidebar shows from the settings (Rimba Vault's key in the address bar).
    crate::settingsview::emit_state();
    // ...and whether the vault is locked (the key wears a small padlock): read now, then followed.
    crate::extensions::vault_watch();
    // This session's downloads (the footer's downloads button).
    crate::downloads::emit();
    // How an update went, once the window is there.
    crate::bridge::post_ui_delayed(1500, crate::update::started);
}

// The hidden sidebar shows nothing at the left edge (design rule). Its overlay is invisible
// while hidden and the pointer reaching the window's left HOTSPOT px is polled for.
wrap_task! {
    struct EdgePoll;

    impl Task {
        fn execute(&self) {
            let (state, bounds, sw) = with_ui(|ui| {
                let idle = ui.anim.is_none() && !ui.pinned && !ui.fullscreen;
                let state = if !idle { 0 } else if ui.expanded { 2 } else { 1 };
                // The client area: the frame's border is outside it, the reveal is just inside.
                let b = ui.window.is_some().then(|| win_bounds(ui));
                let sw = b.as_ref().map(|b| sidebar_width(b.width)).unwrap_or(0);
                (state, b, sw)
            });
            if state == 0 {
                OUTSIDE_POLLS.with(|c| c.set(0));
                // A rest at the edge that began before a slide or a pin does not count after it.
                HOT_SINCE.with(|c| c.set(None));
                POLLING.store(false, std::sync::atomic::Ordering::SeqCst);
                return; // restarted when the slide ends or the pin is released
            }
            if let (Some((x, y)), Some(b)) = (crate::platform::pointer_position(), bounds) {
                let in_rows = y >= b.y && y < b.y + b.height;
                // Another application has the focus (it may cover this window): no reveal.
                if state == 1 && in_rows && x >= b.x && x < b.x + px(HOTSPOT) && !crate::platform::foreign_active() {
                    // "Sidebar reveal" (Settings): the pointer rests at the edge this long first.
                    let since = HOT_SINCE.with(|c| match c.get() {
                        Some(t) => t,
                        None => {
                            let t = (std::time::Instant::now(), now_ms());
                            c.set(Some(t));
                            t
                        }
                    });
                    if since.0.elapsed().as_millis() as u64 >= crate::settingsview::reveal_ms() {
                        set_sidebar_expanded(true, since.1);
                        HOT_SINCE.with(|c| c.set(None));
                    }
                    OUTSIDE_POLLS.with(|c| c.set(0));
                } else if state == 2 {
                    HOT_SINCE.with(|c| c.set(None));
                    // Open: collapse once the pointer has been outside the panel for ~300 ms.
                    let held = with_ui(|ui| ui.hold);
                    let inside = held || with_ui(|ui| ui.peeking) || (in_rows && x >= b.x && x < b.x + sw + px(SIDE_INSET));
                    let n = OUTSIDE_POLLS.with(|c| {
                        c.set(if inside { 0 } else { c.get() + 1 });
                        c.get()
                    });
                    if n >= 10 {
                        OUTSIDE_POLLS.with(|c| c.set(0));
                        set_sidebar_expanded(false, 0.0);
                    }
                } else {
                    HOT_SINCE.with(|c| c.set(None));
                }
            }
            schedule_edge_poll();
        }
    }
}

thread_local! {
    /// When the pointer reached the left edge (monotonic, epoch ms), for the reveal delay.
    static HOT_SINCE: std::cell::Cell<Option<(std::time::Instant, f64)>> = const { std::cell::Cell::new(None) };
    static OUTSIDE_POLLS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

static POLLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn schedule_edge_poll() {
    POLLING.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut task = EdgePoll::new();
    post_delayed_task(ThreadId::UI, Some(&mut task), 30);
}

pub fn start_edge_poll() {
    if !POLLING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        let mut task = EdgePoll::new();
        post_delayed_task(ThreadId::UI, Some(&mut task), 30);
    }
}

pub fn drop_ready() {
    layout();
}

// ---------------------------------------------------------------- helpers

/// Run `window.rimba.emit(name, data)` in a view's main frame.
pub fn emit(view: &BrowserView, name: &str, json: &str) {
    if let Some(frame) = view.browser().and_then(|b| b.main_frame()) {
        let code = format!("window.rimba&&window.rimba.emit({:?},{json})", name);
        frame.execute_java_script(Some(&CefString::from(code.as_str())), None, 0);
    }
}

/// Whether `kind` is drawn off-screen (an X window of Rimba's own) rather than as a CEF window.
fn osr(kind: crate::panel::Kind) -> bool {
    crate::panel::enabled(kind)
}

pub fn emit_zone(name: &str, json: &str) {
    if osr(crate::panel::Kind::Zone) {
        crate::panel::wake(crate::panel::Kind::Zone);
        crate::panel::emit(crate::panel::Kind::Zone, name, json);
    } else if let Some(view) = with_ui(|ui| ui.drop.clone()) {
        emit(&view, name, json);
    }
}

pub fn emit_sidebar(name: &str, json: &str) {
    if osr(crate::panel::Kind::Sidebar) {
        crate::panel::emit(crate::panel::Kind::Sidebar, name, json);
    } else if let Some(view) = with_ui(|ui| ui.sidebar.clone()) {
        emit(&view, name, json);
    }
}

pub fn emit_cmd(name: &str, json: &str) {
    if osr(crate::panel::Kind::Cmd) {
        // A hidden page does not render: wake it, the open waits for its first height.
        if name == "cmd.open" {
            crate::panel::wake(crate::panel::Kind::Cmd);
        }
        crate::panel::emit(crate::panel::Kind::Cmd, name, json);
    } else if let Some(view) = with_ui(|ui| ui.cmd.clone()) {
        emit(&view, name, json);
    }
}

pub fn emit_box(name: &str, json: &str) {
    if osr(crate::panel::Kind::Box) {
        if name == "box.open" {
            crate::panel::wake(crate::panel::Kind::Box);
        }
        crate::panel::emit(crate::panel::Kind::Box, name, json);
        return;
    }
    if let Some(view) = with_ui(|ui| ui.box_view.clone()) {
        emit(&view, name, json);
    }
}

pub fn emit_settings(name: &str, json: &str) {
    if osr(crate::panel::Kind::Settings) {
        crate::panel::wake(crate::panel::Kind::Settings);
        crate::panel::emit(crate::panel::Kind::Settings, name, json);
        return;
    }
    if let Some(view) = with_ui(|ui| ui.settings_view.clone()) {
        emit(&view, name, json);
    }
}

/// Send an event to every one of Rimba's own views (a setting changed).
pub fn emit_overlays(name: &str, json: &str) {
    let views = with_ui(|ui| {
        [
            ui.sidebar.clone(),
            ui.drop.clone(),
            ui.cmd.clone(),
            ui.toast.clone(),
            ui.hint.clone(),
            ui.box_view.clone(),
            ui.settings_view.clone(),
            ui.flyer.clone(),
        ]
    });
    for v in views.into_iter().flatten() {
        emit(&v, name, json);
    }
    for kind in [
        crate::panel::Kind::Toast,
        crate::panel::Kind::Hint,
        crate::panel::Kind::Flyer,
        crate::panel::Kind::Zone,
        crate::panel::Kind::Cmd,
        crate::panel::Kind::Sidebar,
        crate::panel::Kind::Settings,
        crate::panel::Kind::Box,
        crate::panel::Kind::Menu,
    ] {
        if crate::panel::enabled(kind) {
            crate::panel::emit(kind, name, json);
        }
    }
}

pub fn emit_hint(name: &str, json: &str) {
    if crate::panel::enabled(crate::panel::Kind::Hint) {
        crate::panel::emit(crate::panel::Kind::Hint, name, json);
        return;
    }
    if let Some(view) = with_ui(|ui| ui.hint.clone()) {
        emit(&view, name, json);
    }
}

pub fn emit_toast(name: &str, json: &str) {
    if crate::panel::enabled(crate::panel::Kind::Toast) {
        // A hidden page does not run its animation frames: wake it before it is told to show.
        if name == "toast.show" {
            crate::panel::wake(crate::panel::Kind::Toast);
        }
        crate::panel::emit(crate::panel::Kind::Toast, name, json);
        return;
    }
    if let Some(view) = with_ui(|ui| ui.toast.clone()) {
        emit(&view, name, json);
    }
}

pub fn with_page_browser(f: impl FnOnce(&mut Browser)) {
    let browser = with_ui(|ui| ui.page.clone());
    if let Some(mut b) = browser {
        f(&mut b);
    }
}

pub fn toggle_maximize() {
    with_window(|w| {
        if w.is_maximized() == 1 {
            w.restore();
        } else {
            w.maximize();
        }
    });
}

/// The frameless window's rounded corners and resize edges: a rounded shape and the corner
/// pieces (panel.rs) while it is a normal window under a compositor; square and no edges when
/// maximised or fullscreen.
fn sync_window_frame() {
    let st = with_ui(|ui| {
        ui.window.as_ref().map(|w| {
            (
                w.clone(),
                win_bounds(ui),
                w.is_maximized() == 1 || w.is_fullscreen() == 1 || ui.fullscreen,
                w.is_minimized() == 1,
            )
        })
    });
    let Some((w, b, full, min)) = st else { return };
    let xid = w.xid();
    let round = !full && crate::xsurface::composited();
    let r = if round {
        crate::panel::WINDOW_RADIUS
    } else {
        0
    };
    crate::platform::set_shape(&w, b.width, b.height, r, crate::platform::ALL_CORNERS, 0);
    if round && !min {
        crate::panel::show_window_corners((b.x, b.y, b.width, b.height), xid, surface_color());
    } else {
        crate::panel::hide_window_corners();
    }
    crate::xsurface::set_edges(xid, b.width, b.height, !full);
}

pub fn with_window(f: impl FnOnce(&mut Window)) {
    let window = with_ui(|ui| ui.window.clone());
    if let Some(mut w) = window {
        f(&mut w);
    }
}

/// The tab whose page is in the window now.
pub fn shown_tab() -> Option<u32> {
    with_ui(|ui| ui.page_tab)
}

/// The window exists: the panels stack with it and go in it, drags from other applications are
/// passed on to the shown page.
pub fn set_window(window: &Window) {
    with_ui(|ui| ui.window = Some(window.clone()));
    let xid = window.xid();
    if crate::xsurface::open() {
        crate::xsurface::start_relay(xid);
    }
    crate::platform::watch_window(window);
    crate::platform::set_window_icon(window);
    attach_overlays();
}

/// `page` (its X window `xid`) is now the page shown in the window, None for the new-tab state.
pub fn set_active(page: Option<&Browser>, xid: u64, id: Option<u32>) {
    crate::hint::hide();
    crate::page_menu::close();
    // Another tab is shown: the Box leaves (the tab's own refocus gives the keyboard back).
    crate::boxview::dismiss();
    crate::settingsview::dismiss();
    with_ui(|ui| {
        ui.page = page.cloned();
        ui.page_xid = xid;
        ui.page_tab = id;
    });
    crate::xsurface::set_relay_page(xid);
    layout();
    start_edge_poll();
}

/// Give the keyboard to the shown page (a page's window is a child of the window: the window
/// manager gives the keyboard to the window, not to it).
pub fn focus_page() {
    let (page, xid) = with_ui(|ui| (ui.page.clone(), ui.page_xid));
    if xid != 0 {
        crate::xsurface::focus(xid);
    }
    // A page moved into another window keeps, inside Chromium, the window it was made in: its
    // own focus call would activate that window (and Rimba would follow it there). The X focus
    // above is enough for it to take the keys.
    if xid != 0 && MOVED.with(|m| m.borrow().contains(&xid)) {
        return;
    }
    if let Some(h) = page.and_then(|b| b.host()) {
        h.set_focus(1);
    }
}

thread_local! {
    /// The X windows of pages moved into another of Rimba's windows (`mark_moved`).
    static MOVED: RefCell<std::collections::HashSet<u64>> = RefCell::new(std::collections::HashSet::new());
}

/// Page window `xid` was moved into another of Rimba's windows (`tabs::move_to_window`).
pub fn mark_moved(xid: u64) {
    MOVED.with(|m| m.borrow_mut().insert(xid));
}

/// Make every overlay a transient of the window. The window manager unmaps a transient window
/// when its parent goes away while CEF still counts it as visible: such a window is hidden for
/// CEF too, and `layout` maps it again.
pub fn attach_overlays() {
    let (parent, overlays) = with_ui(|ui| {
        (
            ui.window.clone(),
            [
                ui.sidebar_win.clone(),
                ui.drop_win.clone(),
                ui.cmd_win.clone(),
                ui.toast_win.clone(),
                ui.hint_win.clone(),
                ui.box_win.clone(),
                ui.settings_win.clone(),
                ui.flyer_win.clone(),
            ],
        )
    });
    if let Some(p) = parent {
        crate::panel::set_parent(p.xid());
        for w in overlays.iter().flatten() {
            crate::platform::set_transient_for(w, &p);
            if w.is_visible() == 1 && !crate::platform::is_mapped(w) {
                w.hide();
            }
        }
    }
}

/// Another window got or lost the keyboard: when it is another application's, the revealed
/// sidebar (unless pinned or being typed in), the toast, the hint and the drop zone go away, so
/// no part of Rimba stays on screen over another application.
pub fn activation_changed() {
    crate::bridge::post_ui_delayed(150, || {
        let foreign = crate::platform::foreign_active();
        if std::env::var_os("RIMBA_DEBUG").is_some() {
            eprintln!("[focus] activation changed, another application active: {foreign}");
        }
        if !foreign {
            return;
        }
        crate::hint::hide();
        crate::toast::hide();
        set_drop_visible(false);
        set_sidebar_expanded(false, 0.0);
    });
}

/// Expand the sidebar, hold it open, give it keyboard focus and tell it what to start
/// (`find.open`).
pub fn focus_sidebar_for(event: &str) {
    set_hold(true);
    set_sidebar_expanded(true, 0.0);
    if osr(crate::panel::Kind::Sidebar) {
        // The panel is mapped when its first frame is ready (at once when it already is out).
        crate::panel::when_mapped(crate::panel::Kind::Sidebar, || {
            crate::panel::focus(crate::panel::Kind::Sidebar)
        });
        emit_sidebar(event, "{}");
        return;
    }
    if let Some(sw) = with_ui(|ui| ui.sidebar_win.clone()) {
        sw.show();
        crate::platform::set_skip_taskbar(&sw, true);
        attach(&sw);
        sw.activate();
    }
    if let Some(view) = with_ui(|ui| ui.sidebar.clone()) {
        view.request_focus();
        if let Some(h) = view.browser().and_then(|b| b.host()) {
            h.set_focus(1);
        }
    }
    emit_sidebar(event, "{}");
}

/// A page element went fullscreen or left it: the window goes fullscreen (its frame goes with it)
/// and the page fills it, the sidebar and the edge reveal are off; leaving puts the layout back.
pub fn set_fullscreen(on: bool) {
    let changed = with_ui(|ui| {
        let changed = ui.fullscreen != on;
        ui.fullscreen = on;
        changed
    });
    if !changed {
        return;
    }
    with_window(|w| {
        if (w.is_fullscreen() == 1) != on {
            w.set_fullscreen(on as i32);
        }
    });
    layout();
    if !on {
        start_edge_poll();
    }
}

pub fn navigate(url: &str) {
    with_page_browser(|b| {
        if let Some(frame) = b.main_frame() {
            frame.load_url(Some(&CefString::from(url)));
        }
    });
}

// ---------------------------------------------------------------- hiding ad boxes

/// What the page script reports: `{"c":[class names],"i":[id names]}`, new ones only.
const MSG_COSMETIC_NAMES: &str = "__rimba_cosmetic:";
/// At most this many names in one report; the rest are ignored (the script sends 500).
const COSMETIC_MAX_NAMES: usize = 1000;

/// Per tab, the page's generic-rule exceptions (`PageCosmetics::exceptions`), set at load start
/// when generic rules apply. A tab not here gets no generic answers.
static COSMETIC_PAGES: std::sync::Mutex<
    Option<std::collections::HashMap<u32, std::collections::HashSet<String>>>,
> = std::sync::Mutex::new(None);

/// The script that hides a page's ad boxes (Settings > Ad blocking > Hide ad boxes), run at
/// main-frame load start: one `<style>` with the site's rules and, when generic rules apply, a
/// watcher that reports the page's class and id names (`MSG_COSMETIC_NAMES`) so their rules
/// are added (`cosmetic_answer`). None when it is off, the site is on the allow list, or the
/// page is not http(s).
fn cosmetic_script(tab: u32, url: &str) -> Option<String> {
    let mut pages = COSMETIC_PAGES.lock().unwrap();
    let pages = pages.get_or_insert_with(std::collections::HashMap::new);
    pages.remove(&tab);
    if !(url.starts_with("http://") || url.starts_with("https://"))
        || !crate::settingsview::cosmetic()
        || crate::settingsview::adblock_skips(url)
    {
        return None;
    }
    let p = blocker_now()?.page_cosmetics(url);
    if p.generic {
        pages.insert(tab, p.exceptions);
    }
    let css = serde_json::to_string(&p.css).unwrap_or_else(|_| "\"\"".into());
    Some(
        COSMETIC_JS
            .replace("__CSS__", &css)
            .replace("__GENERIC__", if p.generic { "true" } else { "false" }),
    )
}

/// The page reported class and id names: the generic rules they match, as a script that adds
/// them to the page's style, or None. The report is the page's own text, so it is only ever
/// looked up, capped and never run.
fn cosmetic_answer(tab: u32, json: &str) -> Option<String> {
    if json.len() > 200_000 {
        return None;
    }
    let exceptions = COSMETIC_PAGES.lock().unwrap().as_ref()?.get(&tab)?.clone();
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let names = |k: &str| -> Vec<String> {
        v[k].as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .filter(|x| !x.is_empty() && x.len() <= 200)
                    .take(COSMETIC_MAX_NAMES)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let css = blocker_now()?.generic_css(&names("c"), &names("i"), &exceptions);
    if css.is_empty() {
        return None;
    }
    Some(format!(
        "window.__rimbaCosAdd&&window.__rimbaCosAdd({})",
        serde_json::to_string(&css).ok()?
    ))
}

/// Hide-ad-boxes page script: the style sheet goes on the root element at once (before the
/// page's own head exists), and new class and id names are reported in batches as the page
/// builds. `__CSS__` and `__GENERIC__` are filled in by `cosmetic_script`.
const COSMETIC_JS: &str = r#"(()=>{if(window.__rimbaCos)return;window.__rimbaCos=1;
const st=document.createElement('style');st.textContent=__CSS__;
const put=()=>{const r=document.documentElement;if(r&&st.parentNode!==r&&!(document.head&&st.parentNode===document.head))(document.head||r).appendChild(st);};
put();document.addEventListener('DOMContentLoaded',put);
window.__rimbaCosAdd=c=>{st.textContent+=c;put();};
if(!__GENERIC__)return;
const sc=new Set(),si=new Set();let pc=[],pi=[],t=0;
const add=e=>{if(e.nodeType!==1)return;const c=e.classList;if(c)for(const n of c)if(!sc.has(n)){sc.add(n);pc.push(n)}const i=e.id;if(i&&!si.has(i)){si.add(i);pi.push(i)}};
const scan=r=>{add(r);if(r.querySelectorAll)for(const e of r.querySelectorAll('[class],[id]'))add(e);};
const flush=()=>{t=0;if(!pc.length&&!pi.length)return;console.debug('__rimba_cosmetic:'+JSON.stringify({c:pc.splice(0,500),i:pi.splice(0,500)}));if(pc.length||pi.length)t=setTimeout(flush,50);};
const later=()=>{if(!t)t=setTimeout(flush,60);};
if(document.documentElement)scan(document.documentElement);later();
new MutationObserver(ms=>{for(const m of ms){if(m.type==='attributes')add(m.target);else for(const n of m.addedNodes)scan(n);}later();}).observe(document,{childList:true,subtree:true,attributes:true,attributeFilter:['class','id']});
})()"#;

// ---------------------------------------------------------------- clients

wrap_load_handler! {
    struct PageLoadHandler {
        tab: u32,
    }

    impl LoadHandler {
        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            let url = failed_url.map(|t| t.to_string()).unwrap_or_default();
            eprintln!("[load] error {:?} {:?} {url}", error_code, error_text.map(|t| t.to_string()));
            if frame.is_some_and(|f| f.is_main() == 1) {
                // Stopped before it began (a link pressed and stopped, one that turned out to be a
                // download): the page that was there stays, and it did not fail.
                let stopped = error_code == Errorcode::ABORTED;
                crate::tabs::on_load_error(self.tab, stopped);
            }
        }

        fn on_load_start(&self, _b: Option<&mut Browser>, frame: Option<&mut Frame>, transition: TransitionType) {
            if let Some(f) = frame {
                if f.is_main() == 1 {
                    crate::tabs::on_load_start(self.tab, transition.get_raw() as _);
                }
                f.execute_java_script(Some(&CefString::from(crate::drop::DRAG_SCRIPT)), None, 0);
                f.execute_java_script(Some(&CefString::from(crate::tabs::AUDIO_SCRIPT)), None, 0);
                // YouTube's ads (youtube_ads.rs): in its pages and its embeds in other sites.
                if let Some(js) = crate::youtube_ads::script_for(&CefString::from(&f.url()).to_string()) {
                    f.execute_java_script(Some(&CefString::from(js)), None, 0);
                }
                if f.is_main() == 1 {
                    let url = CefString::from(&f.url()).to_string();
                    if let Some(js) = cosmetic_script(self.tab, &url) {
                        f.execute_java_script(Some(&CefString::from(js.as_str())), None, 0);
                    }
                    f.execute_java_script(Some(&CefString::from(crate::hint::HINT_SCRIPT)), None, 0);
                    if is_veiled_any(self.tab) {
                        f.execute_java_script(Some(&CefString::from(PAINT_SCRIPT)), None, 0);
                    }
                }
            }
        }

        fn on_load_end(&self, _b: Option<&mut Browser>, frame: Option<&mut Frame>, http_status_code: i32) {
            if let Some(f) = frame {
                if f.is_main() == 1 {
                    let tab = self.tab;
                    crate::bridge::post_ui(move || unveil(tab));
                    let url = CefString::from(&f.url()).to_string();
                    crate::tabs::on_load_end(self.tab, &url, http_status_code);
                }
            }
        }

        fn on_loading_state_change(
            &self,
            _browser: Option<&mut Browser>,
            is_loading: i32,
            can_go_back: i32,
            can_go_forward: i32,
        ) {
            crate::tabs::on_loading(self.tab, is_loading == 1, can_go_back == 1, can_go_forward == 1);
        }
    }
}

wrap_display_handler! {
    struct PageDisplayHandler {
        tab: u32,
    }

    impl DisplayHandler {
        fn on_address_change(&self, _b: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            // Only the page's own address, not the frames inside it.
            if frame.is_some_and(|f| f.is_main() != 1) {
                return;
            }
            let url = url.map(|u| u.to_string()).unwrap_or_default();
            crate::tabs::on_url(self.tab, url);
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: i32,
        ) -> i32 {
            // What the scripts injected into every page report: drag start and end, what is
            // hovered, and the answer to Ctrl+D's og:image question.
            let text = message.map(|m| m.to_string()).unwrap_or_default();
            let tab = self.tab;
            if text == MSG_PAINT {
                crate::bridge::post_ui(move || unveil(tab));
                return 1;
            }
            if let Some(json) = text.strip_prefix(MSG_COSMETIC_NAMES) {
                if let Some(js) = cosmetic_answer(tab, json) {
                    if let Some(f) = _browser.and_then(|b| b.main_frame()) {
                        f.execute_java_script(Some(&CefString::from(js.as_str())), None, 0);
                    }
                }
                return 1;
            }
            if let Some(rest) = text.strip_prefix(crate::drop::MSG_DRAG_START) { crate::drop::drag_started_in_page(rest.trim()); return 1; }
            if text == crate::drop::MSG_DRAG_EXTERNAL { crate::drop::drag_external_entered_page(); return 1; }
            if text == crate::drop::MSG_DRAG_END { crate::drop::drag_ended_in_page(); return 1; }
            if let Some(json) = text.strip_prefix(crate::hint::MSG_HOVER) {
                let json = json.to_string();
                crate::bridge::post_ui(move || crate::hint::reported(tab, &json));
                return 1;
            }
            if text == crate::hint::MSG_HOVER_END {
                crate::bridge::post_ui(move || crate::hint::ended(tab));
                return 1;
            }
            if let Some(v) = text.strip_prefix(crate::tabs::MSG_AUDIO) {
                let on = v.starts_with('1');
                let key = v.get(1..).unwrap_or_default().to_string();
                crate::bridge::post_ui(move || crate::tabs::on_audio(tab, on, &key));
                return 1;
            }
            if let Some(v) = text.strip_prefix(crate::tabs::MSG_SLEEP_PROBE) {
                let busy = v != "0";
                crate::bridge::post_ui(move || crate::tabs::on_sleep_probe(tab, busy));
                return 1;
            }
            if text == crate::page_menu::MSG_WHEEL {
                crate::bridge::post_ui(move || crate::page_menu::wheel(tab));
                return 1;
            }
            if text.starts_with(crate::box_store::MSG_OG) {
                crate::bridge::post_ui(move || crate::box_store::og_reported(tab, &text));
                return 1;
            }
            0
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            let title = title.map(|t| t.to_string()).unwrap_or_default();
            crate::tabs::on_title(self.tab, title);
        }

        fn on_favicon_urlchange(&self, browser: Option<&mut Browser>, icon_urls: Option<&mut CefStringList>) {
            if let (Some(browser), Some(urls)) = (browser, icon_urls) {
                crate::tabs::fetch_favicon(self.tab, browser, urls);
            }
        }

        fn on_fullscreen_mode_change(&self, _browser: Option<&mut Browser>, fullscreen: i32) {
            let on = fullscreen == 1;
            crate::bridge::post_ui(move || set_fullscreen(on));
        }
    }
}

wrap_resource_request_handler! {
    struct AdblockResourceHandler;

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let Some(request) = request else {
                return ReturnValue::CONTINUE;
            };
            let url = CefString::from(&request.url()).to_string();
            if url.starts_with("rimba:") || url.starts_with("chrome") || url.starts_with("data:") {
                return ReturnValue::CONTINUE;
            }
            // Waits while the start-up build is pending, so no request goes out unchecked.
            let Some(blocker) = blocker() else {
                return ReturnValue::CONTINUE;
            };
            let rt = request.resource_type();
            let kind_name = rimba_adblock::kind_for(resource_type_name(rt));
            if kind_name == "document" {
                return ReturnValue::CONTINUE; // never block the page the user typed
            }
            let source = frame.map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default();
            // Settings: blocking is off, or off on this page's site (the tab's own address,
            // not that of an ad frame inside it).
            let page = browser
                .and_then(|b| b.main_frame())
                .map(|f| CefString::from(&f.url()).to_string())
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| source.clone());
            if crate::settingsview::adblock_skips(&page) {
                return ReturnValue::CONTINUE;
            }
            if blocker.check(&url, &source, kind_name) == rimba_adblock::Decision::Block {
                let n = blocker.blocked();
                eprintln!("[adblock] blocked #{n} {kind_name} {url}");
                crate::settingsview::blocked_one();
                return ReturnValue::CANCEL;
            }
            ReturnValue::CONTINUE
        }
    }
}

wrap_request_handler! {
    struct PageRequestHandler {
        tab: u32,
    }

    impl RequestHandler {
        // Middle-click and Ctrl+click on a link (the Chrome runtime has no tab strip, so it
        // asks here). Only a real user gesture, only http(s), and never more than a few a
        // second: a page cannot use this to get around the popup blocker or to reach chrome://
        // and file:// pages.
        fn on_open_urlfrom_tab(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            target_url: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: i32,
        ) -> i32 {
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            let foreground = match target_disposition {
                WindowOpenDisposition::NEW_BACKGROUND_TAB => false,
                WindowOpenDisposition::NEW_FOREGROUND_TAB | WindowOpenDisposition::NEW_WINDOW => true,
                _ => return 0,
            };
            let tab = self.tab;
            if user_gesture != 1 || !crate::tabs::linkable(&url) || !crate::tabs::page_open_allowed(tab) {
                eprintln!("[popup] refused a page's request for a tab ({target_disposition:?}, gesture {user_gesture}, {url:?})");
                return 1;
            }
            crate::bridge::post_ui(move || {
                crate::tabs::open(&url, foreground, Some(tab));
            });
            1
        }

        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: i32,
            _is_download: i32,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut i32>,
        ) -> Option<ResourceRequestHandler> {
            Some(AdblockResourceHandler::new())
        }
    }
}

wrap_life_span_handler! {
    struct PageLifeSpanHandler {
        tab: u32,
    }

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                crate::tabs::on_browser_created(self.tab, b);
            }
        }

        // DevTools for this page gets a client of its own: with the page's client, its title and
        // address became the tab's and closing it closed the tab.
        fn on_before_dev_tools_popup(
            &self,
            _browser: Option<&mut Browser>,
            _window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _use_default_window: Option<&mut i32>,
        ) {
            if let Some(c) = client {
                *c = Some(DevToolsClient::new());
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                crate::youtube_ads::forget(b.identifier());
                crate::tabs::on_browser_closed(self.tab, b.identifier());
            }
        }

        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: i32,
            popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            before_popup(self.tab, false, url, target_disposition, user_gesture, popup_features, client)
        }
    }
}

/// What a page's request for a new window turns into, for a tab's page and a popup's page alike
/// (`tab` is the tab the page belongs to, or whose page opened the popup).
fn before_popup(
    tab: u32,
    from_popup: bool,
    url: String,
    target_disposition: WindowOpenDisposition,
    user_gesture: i32,
    popup_features: Option<&PopupFeatures>,
    client: Option<&mut Option<Client>>,
) -> i32 {
    eprintln!(
        "[popup] {}on_before_popup disposition={:?} target={url:?}",
        if from_popup { "(from a popup) " } else { "" },
        target_disposition
    );
    match target_disposition {
        // window.open with features (a sign-in popup): let CEF create it so the page keeps its
        // link to the opener, and give it its own client so its events are not taken for the
        // opener tab's. One per real gesture, like a tab.
        WindowOpenDisposition::NEW_POPUP => {
            if user_gesture == 1 && !crate::tabs::page_open_allowed(tab) {
                eprintln!("[popup] refused a second popup for one gesture");
                return 1;
            }
            if let Some(f) = popup_features {
                crate::window::remember_popup_size(f.width, f.height);
            }
            if let Some(client) = client {
                *client = Some(PopupClient::new(tab));
            }
            0
        }
        // The tab opens only for a real user gesture, only for http(s) (or a blank page a script
        // fills in), once per gesture. What is refused is dropped, the way the popup blocker
        // drops it.
        _ => {
            let foreground = target_disposition != WindowOpenDisposition::NEW_BACKGROUND_TAB;
            let url = if url.is_empty() {
                "about:blank".to_string()
            } else {
                url
            };
            if user_gesture != 1
                || !(url == "about:blank" || crate::tabs::linkable(&url))
                || !crate::tabs::page_open_allowed(tab)
            {
                eprintln!(
                    "[popup] refused a page's request for a tab (gesture {user_gesture}, {url:?})"
                );
                return 1;
            }
            crate::bridge::post_ui(move || {
                crate::tabs::open(&url, foreground, Some(tab));
            });
            1
        }
    }
}

wrap_keyboard_handler! {
    pub(crate) struct ShortcutKeyboardHandler;

    impl KeyboardHandler {
        fn on_pre_key_event(
            &self,
            browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: Option<&mut crate::platform::OsEvent>,
            _is_keyboard_shortcut: Option<&mut i32>,
        ) -> i32 {
            let Some(event) = event else { return 0 };
            // While the command bar is shown with a predicted page in the making, no page acts on
            // a key: Chromium gives the new page's windows (or Rimba's window, and so the shown
            // page) the X focus for a moment while the person is typing in the bar, before the bar
            // takes it back. Each key goes on to the bar instead. A real click on a page closes
            // the bar first, and its keys go to the page as usual.
            if crate::tabs::prerender_pending()
                && crate::panel::send_key_event(crate::panel::Kind::Cmd, event)
            {
                if std::env::var_os("RIMBA_DEBUG").is_some() {
                    let from = browser.as_ref().map_or(0, |b| b.identifier());
                    eprintln!("[predict] key {:#x} from browser {from} sent to the bar", event.windows_key_code);
                }
                return 1;
            }
            if event.type_ != KeyEventType::RAWKEYDOWN {
                return 0;
            }
            if std::env::var_os("RIMBA_DEBUG_KEYS").is_some() {
                eprintln!("[key] code={:#x} modifiers={:#x}", event.windows_key_code, event.modifiers);
            }
            // Esc during a drag the sidebar started: the key goes to the page's window, so tell the
            // sidebar to put the tab back.
            if event.windows_key_code == 0x1B && with_ui(|ui| ui.drag_active) {
                crate::bridge::post_ui(|| emit_sidebar("drag.cancel", "{}"));
                return 1;
            }
            // Esc with the Ctrl+Tab list up: stay on this tab.
            if event.windows_key_code == 0x1B && crate::tabs::switcher::is_open() {
                crate::bridge::post_ui(crate::tabs::switcher::cancel);
                return 1;
            }
            if let Some(action) = crate::tabs::action_for_key(event) {
                // Not inside the key event: it may remove the view that is handling it.
                crate::bridge::post_ui(move || crate::tabs::dispatch(action));
                return 1;
            }
            0
        }
    }
}

// A popup takes only the shortcuts that make sense for it: Ctrl+Q quits Rimba, Ctrl+W closes
// the popup itself. The tab shortcuts (Ctrl+T, Ctrl+Tab, ...) are not handled here; the popup
// is not a tab.
wrap_keyboard_handler! {
    struct PopupKeyboardHandler;

    impl KeyboardHandler {
        fn on_pre_key_event(
            &self,
            browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: Option<&mut crate::platform::OsEvent>,
            _is_keyboard_shortcut: Option<&mut i32>,
        ) -> i32 {
            let Some(event) = event else { return 0 };
            if event.type_ != KeyEventType::RAWKEYDOWN {
                return 0;
            }
            match crate::tabs::action_for_key(event) {
                Some(crate::tabs::Action::Quit) => {
                    crate::bridge::post_ui(crate::tabs::quit);
                    1
                }
                Some(crate::tabs::Action::CloseTab) => {
                    // Asynchronous in CEF: the close runs after this event returns.
                    if let Some(host) = browser.and_then(|b| b.host()) {
                        host.close_browser(0);
                    }
                    1
                }
                _ => 0,
            }
        }
    }
}

wrap_drag_handler! {
    struct PageDragHandler;

    impl DragHandler {
        fn on_drag_enter(
            &self,
            _browser: Option<&mut Browser>,
            drag_data: Option<&mut DragData>,
            _mask: DragOperationsMask,
        ) -> i32 {
            crate::drop::drag_entered_page(drag_data.map(|d| &*d));
            0
        }
    }
}

// The drop zone sees a drag of desktop files enter it: that is where their real paths come from.
wrap_drag_handler! {
    struct ZoneDragHandler;

    impl DragHandler {
        fn on_drag_enter(
            &self,
            _browser: Option<&mut Browser>,
            drag_data: Option<&mut DragData>,
            _mask: DragOperationsMask,
        ) -> i32 {
            if let Some(d) = drag_data {
                crate::drop::remember_files(d);
            }
            0
        }
    }
}

wrap_client! {
    pub struct PageClient {
        tab: u32,
    }

    impl Client {
        fn load_handler(&self) -> Option<LoadHandler> { Some(PageLoadHandler::new(self.tab)) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(PageDisplayHandler::new(self.tab)) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(PageRequestHandler::new(self.tab)) }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(PageLifeSpanHandler::new(self.tab)) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(ShortcutKeyboardHandler::new()) }
        fn drag_handler(&self) -> Option<DragHandler> { Some(PageDragHandler::new()) }
        fn download_handler(&self) -> Option<DownloadHandler> { Some(crate::downloads::PageDownloadHandler::new()) }
        fn find_handler(&self) -> Option<FindHandler> { Some(crate::essentials::PageFindHandler::new(self.tab)) }
        fn command_handler(&self) -> Option<CommandHandler> { Some(PageCommandHandler::new()) }
        fn context_menu_handler(&self) -> Option<ContextMenuHandler> { Some(PageMenuHandler::new(self.tab)) }
        fn dialog_handler(&self) -> Option<DialogHandler> { Some(crate::file_chooser::PageDialogHandler::new()) }
        fn focus_handler(&self) -> Option<FocusHandler> { Some(PageFocusHandler::new(self.tab)) }
        fn permission_handler(&self) -> Option<PermissionHandler> { Some(MicPermissionHandler::new()) }
    }
}

// The command bar's predicted page (`tabs::prerender`) is made while the bar has the keyboard:
// it must not take it (the bar would close on losing focus).
wrap_focus_handler! {
    struct PageFocusHandler {
        tab: u32,
    }

    impl FocusHandler {
        fn on_set_focus(&self, _browser: Option<&mut Browser>, _source: FocusSource) -> i32 {
            i32::from(crate::tabs::is_prerender(self.tab))
        }
    }
}

// A right-click on a page opens Rimba's own menu (`page_menu.rs`) in place of Chromium's.
wrap_context_menu_handler! {
    struct PageMenuHandler {
        tab: u32,
    }

    impl ContextMenuHandler {
        fn run_context_menu(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
            callback: Option<&mut RunContextMenuCallback>,
        ) -> i32 {
            let (Some(b), Some(p), Some(m), Some(c)) = (browser, params, model, callback) else {
                return 0;
            };
            crate::page_menu::run(self.tab, b, p, m, c);
            1
        }
    }
}

// A page's browser is a Chrome browser without a window of Chrome's: Chrome's own commands that
// open a window or a tab (Ctrl+N, Ctrl+Shift+N, Ctrl+H, Ctrl+J, the bookmark manager, settings)
// would open a full Chrome window with a tab strip. They are refused; Rimba's own shortcuts
// reach `ShortcutKeyboardHandler` first. Ids from cef_command_ids.h (CEF 156).
wrap_command_handler! {
    struct PageCommandHandler;

    impl CommandHandler {
        fn on_chrome_command(&self, _browser: Option<&mut Browser>, command_id: i32, _disposition: WindowOpenDisposition) -> i32 {
            const IDC_NEW_WINDOW: i32 = 34000;
            const IDC_NEW_INCOGNITO_WINDOW: i32 = 34001;
            const IDC_NEW_TAB: i32 = 34014;
            const IDC_NEW_TAB_TO_RIGHT: i32 = 35024;
            const IDC_SHOW_HISTORY: i32 = 40010;
            const IDC_SHOW_BOOKMARK_MANAGER: i32 = 40011;
            const IDC_SHOW_DOWNLOADS: i32 = 40012;
            const IDC_OPTIONS: i32 = 40015;
            let refused = matches!(
                command_id,
                IDC_NEW_WINDOW
                    | IDC_NEW_INCOGNITO_WINDOW
                    | IDC_NEW_TAB
                    | IDC_NEW_TAB_TO_RIGHT
                    | IDC_SHOW_HISTORY
                    | IDC_SHOW_BOOKMARK_MANAGER
                    | IDC_SHOW_DOWNLOADS
                    | IDC_OPTIONS
            );
            if refused && std::env::var_os("RIMBA_DEBUG").is_some() {
                eprintln!("[page] refused Chrome command {command_id}");
            }
            refused as i32
        }
    }
}

wrap_life_span_handler! {
    struct PopupLifeSpanHandler {
        tab: u32,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: i32,
            popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            before_popup(self.tab, true, url, target_disposition, user_gesture, popup_features, client)
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                crate::tabs::on_popup_browser_created(b);
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser.as_deref() {
                crate::tabs::on_popup_browser_closed(b.identifier());
            }
            // The page called window.close(): its window goes with it.
            if let Some(view) = browser_view_get_for_browser(browser) {
                if let Some(window) = view.window() {
                    window.close();
                }
            }
        }
    }
}

// DevTools: a browser of its own, counted with the popups (closed at quit), never a tab's page.
wrap_client! {
    struct DevToolsClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(DevToolsLifeSpan::new()) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(PopupDisplayHandler::new()) }
    }
}

wrap_display_handler! {
    struct PopupDisplayHandler;

    impl DisplayHandler {
        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            if let (Some(b), Some(t)) = (browser, title) {
                crate::tabs::dress_popup(b, Some(&t.to_string()));
            }
        }
    }
}

wrap_life_span_handler! {
    struct DevToolsLifeSpan;

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                crate::tabs::on_popup_browser_created(b);
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                crate::tabs::on_popup_browser_closed(b.identifier());
            }
        }
    }
}

// A popup (a sign-in window) is handled like a tab's page for what it opens and downloads:
// popups and tabs from it, middle-clicks, downloads and ad blocking. It does not report its
// address, title or loading state to the tab list; `tab` is the tab whose page opened it.
wrap_client! {
    pub struct PopupClient {
        tab: u32,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(PopupLifeSpanHandler::new(self.tab)) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(PopupDisplayHandler::new()) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(PageRequestHandler::new(self.tab)) }
        fn download_handler(&self) -> Option<DownloadHandler> { Some(crate::downloads::PageDownloadHandler::new()) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(PopupKeyboardHandler::new()) }
        fn dialog_handler(&self) -> Option<DialogHandler> { Some(crate::file_chooser::PageDialogHandler::new()) }
        fn permission_handler(&self) -> Option<PermissionHandler> { Some(MicPermissionHandler::new()) }
    }
}

// The microphone is allowed for every page, without asking (voice chat on chatgpt.com and the
// like). Answered at Chrome's permission prompt, not in `on_request_media_access_permission`: a
// grant there bypasses Chrome's permission store, so the page got its stream but
// `permissions.query` still said "prompt" and the device names stayed blank, which a site can take
// for "no permission" (Teams). Everything else (camera, camera with microphone, other
// permissions) shows Chrome's own prompt. Stopgap until a per-site prompt exists.
wrap_permission_handler! {
    struct MicPermissionHandler;

    impl PermissionHandler {
        fn on_show_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            _prompt_id: u64,
            _requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> i32 {
            // CEF's flags are signed on Windows.
            let mic: u32 = PermissionRequestTypes::MIC_STREAM.get_raw() as _;
            match callback {
                Some(cb) if requested_permissions == mic => {
                    cb.cont(PermissionRequestResult::ACCEPT);
                    1
                }
                _ => 0,
            }
        }
    }
}

wrap_life_span_handler! {
    struct OverlayLifeSpanHandler;

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                crate::scheme::trust_browser(b.identifier());
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                crate::scheme::untrust_browser(b.identifier());
            }
        }
    }
}

wrap_client! {
    pub struct DropClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(OverlayLifeSpanHandler::new()) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(ShortcutKeyboardHandler::new()) }
        fn drag_handler(&self) -> Option<DragHandler> { Some(ZoneDragHandler::new()) }
    }
}

wrap_client! {
    pub struct OverlayClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(OverlayLifeSpanHandler::new()) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(ShortcutKeyboardHandler::new()) }
    }
}

// The command bar takes only the shortcuts that make sense inside it: Ctrl+T and Ctrl+L switch
// its mode (and clear it), Ctrl+Q quits. Ctrl+W, Ctrl+Tab and the rest are for the page.
wrap_keyboard_handler! {
    pub(crate) struct CmdKeyboardHandler;

    impl KeyboardHandler {
        fn on_pre_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: Option<&mut crate::platform::OsEvent>,
            _is_keyboard_shortcut: Option<&mut i32>,
        ) -> i32 {
            let Some(event) = event else { return 0 };
            if event.type_ != KeyEventType::RAWKEYDOWN {
                return 0;
            }
            match crate::tabs::action_for_key(event) {
                Some(a @ (crate::tabs::Action::NewTab | crate::tabs::Action::NewWindow | crate::tabs::Action::EditAddress | crate::tabs::Action::Quit | crate::tabs::Action::Settings | crate::tabs::Action::Box | crate::tabs::Action::Pin)) => {
                    crate::bridge::post_ui(move || crate::tabs::dispatch(a));
                    1
                }
                _ => 0,
            }
        }
    }
}

// The Box takes the shortcuts that make sense over a page it covers: Ctrl+B and Ctrl+W leave it,
// Ctrl+T, Ctrl+L, Ctrl+Tab and Ctrl+1..9 do what they do anywhere (the tab that is shown then
// replaces the Box), Ctrl+S pins the sidebar, Ctrl+Q quits. Ctrl+D, Ctrl+F and the zoom keys are
// for the page.
wrap_keyboard_handler! {
    pub(crate) struct BoxKeyboardHandler;

    impl KeyboardHandler {
        fn on_pre_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: Option<&mut crate::platform::OsEvent>,
            _is_keyboard_shortcut: Option<&mut i32>,
        ) -> i32 {
            let Some(event) = event else { return 0 };
            if event.type_ != KeyEventType::RAWKEYDOWN {
                return 0;
            }
            use crate::tabs::Action;
            match crate::tabs::action_for_key(event) {
                Some(Action::CloseTab | Action::Box) => {
                    crate::bridge::post_ui(|| crate::boxview::close(true));
                    1
                }
                Some(a @ (Action::NewTab | Action::NewWindow | Action::EditAddress | Action::Quit | Action::Next | Action::Prev | Action::Nth(_) | Action::Settings | Action::Pin)) => {
                    crate::bridge::post_ui(move || crate::tabs::dispatch(a));
                    1
                }
                _ => 0,
            }
        }
    }
}

wrap_client! {
    pub struct BoxClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(OverlayLifeSpanHandler::new()) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(BoxKeyboardHandler::new()) }
    }
}

// Settings takes the same few shortcuts as the Box: Ctrl+, Ctrl+W leave it, Ctrl+T, Ctrl+L,
// Ctrl+Tab, Ctrl+1..9 and Ctrl+S do what they do anywhere, Ctrl+Q quits.
wrap_keyboard_handler! {
    pub(crate) struct SettingsKeyboardHandler;

    impl KeyboardHandler {
        fn on_pre_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: Option<&mut crate::platform::OsEvent>,
            _is_keyboard_shortcut: Option<&mut i32>,
        ) -> i32 {
            let Some(event) = event else { return 0 };
            if event.type_ != KeyEventType::RAWKEYDOWN {
                return 0;
            }
            use crate::tabs::Action;
            match crate::tabs::action_for_key(event) {
                Some(Action::CloseTab | Action::Settings) => {
                    crate::bridge::post_ui(|| crate::settingsview::close(true));
                    1
                }
                Some(a @ (Action::NewTab | Action::NewWindow | Action::EditAddress | Action::Quit | Action::Next | Action::Prev | Action::Nth(_) | Action::Box | Action::Pin)) => {
                    crate::bridge::post_ui(move || crate::tabs::dispatch(a));
                    1
                }
                _ => 0,
            }
        }
    }
}

wrap_client! {
    pub struct SettingsClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(OverlayLifeSpanHandler::new()) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(SettingsKeyboardHandler::new()) }
    }
}

wrap_client! {
    pub struct CmdClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(OverlayLifeSpanHandler::new()) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(CmdKeyboardHandler::new()) }
    }
}

wrap_browser_view_delegate! {
    pub struct ChromeBrowserViewDelegate {
        style: RuntimeStyle,
    }

    impl ViewDelegate {}

    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { self.style }
        fn chrome_toolbar_type(&self, _bv: Option<&mut BrowserView>) -> ChromeToolbarType {
            ChromeToolbarType::NONE
        }
        // A popup's own view gets this delegate too, so a popup opened from a popup is hosted
        // the same way (without it CEF gives the grandchild a Chrome window with a toolbar).
        fn delegate_for_popup_browser_view(
            &self,
            _browser_view: Option<&mut BrowserView>,
            _settings: Option<&BrowserSettings>,
            _client: Option<&mut Client>,
            _is_devtools: i32,
        ) -> Option<BrowserViewDelegate> {
            Some(ChromeBrowserViewDelegate::new(self.style))
        }

        fn on_popup_browser_view_created(
            &self,
            _browser_view: Option<&mut BrowserView>,
            popup: Option<&mut BrowserView>,
            is_devtools: i32,
        ) -> i32 {
            // Pages the Chrome runtime opens by itself (an extension calling
            // chrome.tabs.create, DevTools) would otherwise get a full Chrome window with
            // tab strip and toolbar. Host them in a frameless Rimba window instead.
            eprintln!("[popup] on_popup_browser_view_created devtools={}", is_devtools == 1);
            crate::window::open_popup_window(popup.cloned(), is_devtools == 1);
            1
        }
    }
}

// ---------------------------------------------------------------- creation

/// CEF resource type to the name `rimba_adblock::kind_for` expects.
fn resource_type_name(rt: ResourceType) -> &'static str {
    let table: [(ResourceType, &str); 15] = [
        (ResourceType::MAIN_FRAME, "MAIN_FRAME"),
        (ResourceType::SUB_FRAME, "SUB_FRAME"),
        (ResourceType::STYLESHEET, "STYLESHEET"),
        (ResourceType::SCRIPT, "SCRIPT"),
        (ResourceType::IMAGE, "IMAGE"),
        (ResourceType::FONT_RESOURCE, "FONT_RESOURCE"),
        (ResourceType::OBJECT, "OBJECT"),
        (ResourceType::MEDIA, "MEDIA"),
        (ResourceType::WORKER, "WORKER"),
        (ResourceType::SHARED_WORKER, "SHARED_WORKER"),
        (ResourceType::PREFETCH, "PREFETCH"),
        (ResourceType::FAVICON, "FAVICON"),
        (ResourceType::XHR, "XHR"),
        (ResourceType::PING, "PING"),
        (ResourceType::SERVICE_WORKER, "SERVICE_WORKER"),
    ];
    table
        .iter()
        .find(|(t, _)| *t == rt)
        .map(|(_, n)| *n)
        .unwrap_or("OTHER")
}

/// WS_EX_NOACTIVATE: CEF makes such a child window without giving it the keyboard.
#[cfg(windows)]
const NO_ACTIVATE: u32 = 0x0800_0000;

/// Create a tab's page: a Chrome-style browser whose window is a child of Rimba's window (see
/// `window.rs`). `show` puts it at the card; a background page is made outside the window, so CEF
/// mapping it as it is made does not cover the shown page, and is hidden once it exists.
pub fn create_page_browser(url: &str, tab: u32, show: bool) -> bool {
    let (parent, mut r) = with_ui(|ui| (host_xid(ui), page_rect_in_window(ui)));
    if parent == 0 {
        return false;
    }
    // Made outside the visible area; a shown one comes in when it has painted (`veil`).
    r.x = -r.width - 100;
    if show {
        veil(tab);
    }
    let info = WindowInfo {
        runtime_style: RuntimeStyle::CHROME,
        // A page nobody asked to see does not take the keyboard as it is made.
        #[cfg(windows)]
        ex_style: if show { 0 } else { NO_ACTIVATE },
        ..WindowInfo::default().set_as_child(crate::platform::os_window(parent), &r)
    };
    let mut client = PageClient::new(tab);
    browser_host_create_browser(
        Some(&info),
        Some(&mut client),
        Some(&CefString::from(url)),
        Some(&BrowserSettings::default()),
        None,
        None,
    ) == 1
}

/// A Chrome-style browser at `url` in a 1 px child of Rimba's window, outside its visible area
/// (Rimba Vault's helper page: it lends its extension APIs and is never seen). Being a child of
/// the window, it goes with the window at quit like a tab's page. False when there is no window.
pub fn create_hidden_child(url: &str, client: &mut Client) -> bool {
    let parent = with_ui(|ui| host_xid(ui));
    if parent == 0 {
        return false;
    }
    let r = Rect {
        x: -200,
        y: -200,
        width: 1,
        height: 1,
    };
    let info = WindowInfo {
        runtime_style: RuntimeStyle::CHROME,
        #[cfg(windows)]
        ex_style: NO_ACTIVATE,
        ..WindowInfo::default().set_as_child(crate::platform::os_window(parent), &r)
    };
    browser_host_create_browser(
        Some(&info),
        Some(client),
        Some(&CefString::from(url)),
        Some(&BrowserSettings::default()),
        None,
        None,
    ) == 1
}

/// A Chrome-style view that does not report to the sidebar (the extension popup).
/// A Chrome-style view at `url` with its own client (an extension popup's).
pub fn create_view_with(url: &str, client: &mut Client) -> Option<BrowserView> {
    let mut client = client.clone();
    let mut delegate = ChromeBrowserViewDelegate::new(RuntimeStyle::CHROME);
    browser_view_create(
        Some(&mut client),
        Some(&CefString::from(url)),
        Some(&BrowserSettings::default()),
        None,
        None,
        Some(&mut delegate),
    )
}

pub(crate) fn create_overlay_view(kind: Overlay) -> Option<BrowserView> {
    // Chrome style allows one BrowserView per window (the page); overlays use Alloy style.
    let route = kind.route();
    let mut client = match kind {
        Overlay::Cmd => CmdClient::new(),
        Overlay::Drop => DropClient::new(),
        Overlay::Box => BoxClient::new(),
        Overlay::Settings => SettingsClient::new(),
        _ => OverlayClient::new(),
    };
    let mut delegate = ChromeBrowserViewDelegate::new(RuntimeStyle::ALLOY);
    let settings = BrowserSettings {
        background_color: surface_color(),
        ..Default::default()
    };
    let url = format!(
        "{}://{}/index.html#{route}",
        crate::scheme::SCHEME,
        crate::scheme::HOST
    );
    browser_view_create(
        Some(&mut client),
        Some(&CefString::from(url.as_str())),
        Some(&settings),
        None,
        None,
        Some(&mut delegate),
    )
}

/// An overlay window exists: remember it and its page. (Called from its delegate.)
pub fn overlay_window_ready(kind: Overlay, window: Window, view: Option<BrowserView>) {
    window.set_background_color(surface_color());
    with_ui(|ui| match kind {
        Overlay::Sidebar => {
            ui.sidebar_win = Some(window);
            ui.sidebar = view;
        }
        Overlay::Drop => {
            ui.drop_win = Some(window);
            ui.drop = view;
        }
        Overlay::Cmd => {
            ui.cmd_win = Some(window);
            ui.cmd = view;
        }
        Overlay::Toast => {
            ui.toast_win = Some(window);
            ui.toast = view;
        }
        Overlay::Hint => {
            ui.hint_win = Some(window);
            ui.hint = view;
        }
        Overlay::Box => {
            ui.box_win = Some(window);
            ui.box_view = view;
        }
        Overlay::Settings => {
            ui.settings_win = Some(window);
            ui.settings_view = view;
        }
        Overlay::Flyer => {
            ui.flyer_win = Some(window);
            ui.flyer = view;
        }
    });
}

/// The overlay windows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    Sidebar,
    Drop,
    Cmd,
    Toast,
    Hint,
    Box,
    Settings,
    Flyer,
}

impl Overlay {
    /// The off-screen panel that replaces this overlay window, when there is one.
    pub fn panel(self) -> Option<crate::panel::Kind> {
        match self {
            Overlay::Toast => Some(crate::panel::Kind::Toast),
            Overlay::Hint => Some(crate::panel::Kind::Hint),
            Overlay::Flyer => Some(crate::panel::Kind::Flyer),
            Overlay::Drop => Some(crate::panel::Kind::Zone),
            Overlay::Cmd => Some(crate::panel::Kind::Cmd),
            Overlay::Sidebar => Some(crate::panel::Kind::Sidebar),
            Overlay::Settings => Some(crate::panel::Kind::Settings),
            Overlay::Box => Some(crate::panel::Kind::Box),
        }
    }

    pub fn route(self) -> &'static str {
        match self {
            Overlay::Sidebar => "sidebar",
            Overlay::Drop => "dropzone",
            Overlay::Cmd => "cmdbar",
            Overlay::Toast => "toast",
            Overlay::Hint => "hint",
            Overlay::Box => "box",
            Overlay::Settings => "settings",
            Overlay::Flyer => "flyer",
        }
    }
}

/// Close the overlay windows (at quit).
pub fn close_overlays() {
    let (a, b, c, d, e, f, g, h) = with_ui(|ui| {
        (
            ui.sidebar_win.take(),
            ui.drop_win.take(),
            ui.cmd_win.take(),
            ui.toast_win.take(),
            ui.hint_win.take(),
            ui.box_win.take(),
            ui.settings_win.take(),
            ui.flyer_win.take(),
        )
    });
    crate::panel::close_all();
    crate::extensions::close_windows();
    for w in [a, b, c, d, e, f, g, h].into_iter().flatten() {
        w.close();
    }
}

thread_local! {
    static FOLLOW: std::cell::Cell<Option<(i32, i32, i32, i32, bool, bool)>> = const { std::cell::Cell::new(None) };
}

static FOLLOW_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The tab window moved, was resized, mapped, unmapped, minimised or maximised (the X event
/// thread says so; any thread may call this). The overlays follow, once for a burst of events
/// and once more shortly after, when CEF has caught up with the window's new state.
pub fn follow_event() {
    if !FOLLOW_PENDING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        crate::bridge::post_ui(|| {
            FOLLOW_PENDING.store(false, std::sync::atomic::Ordering::SeqCst);
            follow_now();
            crate::bridge::post_ui_delayed(100, follow_now);
        });
    }
}

/// Lay out the overlays if the shown tab window changed since the last look.
pub fn follow_now() {
    let window = with_ui(|ui| ui.window.clone());
    let rescaled = window.is_some_and(|w| crate::platform::update_scale(&w));
    let now = with_ui(|ui| {
        let b = win_bounds(ui);
        (
            b.x,
            b.y,
            b.width,
            b.height,
            ui.window.as_ref().is_some_and(|w| w.is_minimized() == 1),
            ui.window.as_ref().is_some_and(tab_on_screen),
        )
    });
    let before = FOLLOW.with(|f| f.replace(Some(now)));
    if before != Some(now) || rescaled {
        layout();
    }
    // Back from the taskbar: the page and the sidebar are placed and drawn afresh, as hiding and
    // showing the sidebar does.
    if cfg!(windows) && before.is_some_and(|b| b.4) && !now.4 {
        forget_page_place();
        place_page();
        crate::panel::redraw(crate::panel::Kind::Sidebar);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn interface_units_are_pixels_unless_the_screen_is_scaled() {
        for n in [-7, 0, 1, 8, 240, 333, 1919] {
            assert_eq!(super::scaled(n, 1.0), n);
            #[cfg(target_os = "linux")]
            assert_eq!((super::px(n), super::css(n)), (n, n));
        }
        assert_eq!(super::scaled(8, 1.5), 12);
        assert_eq!(super::scaled(640, 1.25), 800);
        assert_eq!(super::scaled(800, 1.0 / 1.25), 640);
    }
}
