//! Off-screen panels: a Rimba overlay page drawn by CEF into memory and shown in a window of
//! Rimba's own (`xsurface.rs`), so the panel can be see-through: anti-aliased corners and a soft
//! shadow on the page behind it, which a CEF window can never have.
//!
//! The page is the same Svelte page the overlay window showed (`rimba://ui/index.html?osr#<route>`);
//! only where it is drawn changed. Rust gives it the pointer (`x_event`) and the cursor, and
//! shows the window when the first frame is ready, so nothing unpainted is ever on screen.
//!
//! `RIMBA_PANELS` picks the windows: unset or `osr` all the panels listed in `ALL`, `osr:toast,hint`
//! only those, `views` none (every panel is a CEF window again, as before this existed).
//!
//! Composited (a compositing manager owns `_NET_WM_CM_S<n>`): the window is 32-bit ARGB, the panel
//! plus a margin for its shadow, and takes the pointer only inside the panel's rounded rectangle.
//! Not composited: a 24-bit window the size of the panel, cut to the rounded shape (one bit per
//! pixel), the page drawn without margin or shadow.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use cef::*;

use crate::platform::{ALL_CORNERS, LEFT_CORNERS};
use crate::xsurface::{self, Ev};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Toast,
    Hint,
    Flyer,
    Zone,
    Cmd,
    Sidebar,
    Settings,
    Box,
    /// The page's right-click menu (`page_menu.rs`).
    Menu,
    /// The Ctrl+Tab list (`tabs/switcher.rs`).
    Switcher,
}

/// The panels that can be drawn off-screen, in the order `RIMBA_PANELS=osr` turns them on.
const ALL: [Kind; 10] = [
    Kind::Toast,
    Kind::Hint,
    Kind::Flyer,
    Kind::Zone,
    Kind::Cmd,
    Kind::Sidebar,
    Kind::Settings,
    Kind::Box,
    Kind::Menu,
    Kind::Switcher,
];

/// Space around a panel for its shadow, in CSS pixels: `--sh-float` reaches 32 px to the sides
/// and 56 px below, `--lift-shadow` 30 and 52.
const MARGIN: i32 = 56;

/// How long Settings, the Box and the page menu keep their page once hidden (run
/// 2026-12-03-lighter-faster: about 20 MB each while it lives).
const CLOSE_AFTER_MS: i64 = 60_000;

/// The most messages a panel whose page is not loaded keeps for it (oldest dropped).
const QUEUE_MAX: usize = 64;

impl Kind {
    /// The name in `RIMBA_PANELS=osr:<list>`.
    fn name(self) -> &'static str {
        match self {
            Kind::Toast => "toast",
            Kind::Hint => "hint",
            Kind::Flyer => "flyer",
            Kind::Zone => "zone",
            Kind::Cmd => "cmd",
            Kind::Sidebar => "sidebar",
            Kind::Settings => "settings",
            Kind::Box => "box",
            Kind::Menu => "menu",
            Kind::Switcher => "switcher",
        }
    }

    /// Made at start (seen in the first seconds); the others are made the first time they are
    /// shown (`show`), so a start does not pay for pages that may never open.
    pub fn eager(self) -> bool {
        matches!(self, Kind::Sidebar | Kind::Cmd | Kind::Toast)
    }

    /// Rarely open and heavy: its page is closed `CLOSE_AFTER_MS` after it was hidden, and made
    /// again at the next show.
    fn closes(self) -> bool {
        matches!(
            self,
            Kind::Settings | Kind::Box | Kind::Menu | Kind::Switcher
        )
    }

    /// The page's route (`rimba://ui/index.html#<route>`).
    fn route(self) -> &'static str {
        match self {
            Kind::Zone => "dropzone",
            Kind::Cmd => "cmdbar",
            k => k.name(),
        }
    }

    /// The window title the overlay has always had (the checks find it by name).
    fn title(self) -> &'static str {
        match self {
            Kind::Toast => "Rimba toast",
            Kind::Hint => "Rimba hint",
            Kind::Flyer => "Rimba flyer",
            Kind::Zone => "Rimba drop zone",
            Kind::Cmd => "Rimba command bar",
            Kind::Sidebar => "Rimba sidebar",
            Kind::Settings => "Rimba Settings",
            Kind::Box => "Rimba Box",
            Kind::Menu => "Rimba menu",
            Kind::Switcher => "Rimba switcher",
        }
    }

    /// Shadow margins (left, top, right, bottom): the hint is flush with the window's right edge,
    /// so it has none there. The sidebar is 8 px inside its tab window: margins that reach the
    /// tab window's edge on three sides (the shadow is cut there anyway) and room for the shadow
    /// on its right, so the page's coordinates are the tab window's.
    fn margins(self) -> (i32, i32, i32, i32) {
        match self {
            Kind::Hint => (MARGIN, MARGIN, 0, MARGIN),
            Kind::Settings | Kind::Box => (0, 0, 0, 0),
            Kind::Sidebar => (
                crate::views::SIDE_INSET,
                crate::views::SIDE_INSET,
                MARGIN,
                crate::views::SIDE_INSET,
            ),
            _ => (MARGIN, MARGIN, MARGIN, MARGIN),
        }
    }

    /// Corner radius and corners of the panel's rounded rectangle for a `w` x `h` panel.
    fn shape(self, h: i32, flat: bool) -> (i32, i32) {
        let px = crate::views::px;
        match self {
            Kind::Toast => (h / 2, ALL_CORNERS),
            Kind::Hint => (px(16), LEFT_CORNERS),
            Kind::Flyer => (px(8), ALL_CORNERS),
            Kind::Zone | Kind::Cmd | Kind::Switcher => (px(16), ALL_CORNERS),
            // `--r-control`, the tab menu's corners.
            Kind::Menu => (px(10), ALL_CORNERS),
            Kind::Sidebar => (if flat { 0 } else { px(16) }, ALL_CORNERS),
            // The page card's corners round it (the corner windows above it).
            Kind::Settings | Kind::Box => (0, ALL_CORNERS),
        }
    }

    /// Whether the panel takes the pointer. The flyer follows the pointer and lets it through.
    fn takes_pointer(self) -> bool {
        self != Kind::Flyer
    }

    /// Whether the panel takes the keyboard (and the input method).
    fn keys(self) -> bool {
        matches!(
            self,
            Kind::Cmd | Kind::Sidebar | Kind::Settings | Kind::Box | Kind::Menu
        )
    }

    /// Whether the panel is a target for drags from other windows (a child window cannot be one:
    /// a drag talks to top-level windows only).
    fn dnd(self) -> bool {
        self == Kind::Zone
    }

    /// Not managed by the window manager: it cannot move, resize, frame or restack the panel, so
    /// the panel is always exactly where Rimba puts it (the sidebar sticks to its window; the
    /// flyer is above everything; a drag started in a page finds only such windows as targets).
    /// The toast and the link hint too: as managed windows transient for Rimba's window they
    /// stuck KDE's dock (a click minimised Rimba, it came straight back and the dock could no
    /// longer minimise or restore it), as the window's corner pieces did. Both hide when another
    /// application is active (`views::activation_changed`).
    fn unmanaged(self) -> bool {
        matches!(self, Kind::Flyer | Kind::Zone | Kind::Toast | Kind::Hint)
    }

    /// A child window of the tab window it belongs to (`xsurface::Spec::embed`): it can never be
    /// anywhere else than in that window, nor shown while that window is not (KWin keeps an
    /// unmanaged top-level window above every application and on every desktop). Drawn without
    /// alpha (an X child is not blended): stepped corners, no shadow, opaque.
    fn embedded(self) -> bool {
        matches!(
            self,
            Kind::Sidebar | Kind::Cmd | Kind::Settings | Kind::Box | Kind::Menu | Kind::Switcher
        )
    }

    /// Whether the panel moves with its window drawn once (the sidebar's slide).
    fn slides(self) -> bool {
        self == Kind::Sidebar
    }

    fn index(self) -> usize {
        ALL.iter().position(|k| *k == self).unwrap_or(0)
    }
}

/// Whether `kind` is drawn off-screen (see the module comment). Always, since Rimba is one
/// window (phase 10): the panels are children of it. `RIMBA_PANELS=views` (separate CEF windows
/// for the panels) is no longer supported; its code goes in the next run.
pub fn enabled(kind: Kind) -> bool {
    thread_local! {
        static ON: Vec<bool> = {
            let v = std::env::var("RIMBA_PANELS").unwrap_or_default();
            let v = v.trim();
            if v == "views" || v.starts_with("osr:") {
                eprintln!("[panel] RIMBA_PANELS={v} is no longer supported; ignored");
            }
            ALL.iter().map(|_| true).collect()
        };
    }
    ON.with(|on| on[kind.index()])
}

struct Inner {
    kind: Kind,
    browser: RefCell<Option<Browser>>,
    xid: Cell<u64>,
    /// The window now is a 32-bit one (composited) or a 24-bit one.
    composited: Cell<bool>,
    /// The panel's rectangle on screen, without the margin.
    rect: Cell<(i32, i32, i32, i32)>,
    /// The page's size in CSS pixels, margins included.
    view: Cell<(i32, i32)>,
    /// The window's size in device pixels: what a frame must measure to be drawn.
    win: Cell<(i32, i32)>,
    scale: Cell<f32>,
    /// Wanted on screen; `mapped` once the window is.
    shown: Cell<bool>,
    mapped: Cell<bool>,
    shown_at: Cell<Option<Instant>>,
    parent: Cell<u64>,
    /// Last click (time, x, y) and how many in a row, for the click count.
    click: Cell<(u64, i32, i32, i32)>,
    generation: Cell<u32>,
    /// The shape that takes the pointer, to put on the window manager's frame once there is one.
    input: RefCell<Vec<crate::xsurface::XRectangle>>,
    /// What was last sent to the X server and the page, so a panel that only moves (the flyer,
    /// every 8 ms) costs one move request.
    last_bounding: RefCell<Vec<crate::xsurface::XRectangle>>,
    css: Cell<(bool, i32)>,
    cm: Cell<(bool, Option<Instant>)>,
    /// Flat on the window colour (the pinned sidebar): square, no shadow.
    flat: Cell<bool>,
    /// The window's top left on screen, in pixels (CEF's screen coordinates).
    origin: Cell<(i32, i32)>,
    /// The panel's own box inside its window (the window less the shadow margin), in pixels.
    inner_box: Cell<(i32, i32, i32, i32)>,
    /// What part of the window is drawn (the tab window's clip), window pixels.
    vis: Cell<(i32, i32, i32, i32)>,
    /// The last frame (premultiplied BGRA), for a panel that slides: what a newly uncovered part
    /// of the window is drawn from, without asking the page for a new frame.
    cache: RefCell<(Vec<u8>, i32, i32)>,
    /// The drag over the window: its data, whether it entered the page, where it was last, who
    /// is dragging, and whether the page takes a drop (from `update_drag_cursor`).
    dnd: RefCell<Option<DragData>>,
    dnd_entered: Cell<bool>,
    dnd_last: Cell<(i32, i32)>,
    dnd_src: Cell<u64>,
    dnd_accept: Cell<bool>,
    focused: Cell<bool>,
    /// The tab window an embedded panel's window is in now (0: none yet).
    host: Cell<u64>,
    /// The command bar: how tall (window pixels) the panel in the last frame is; the window keeps
    /// its greatest height and its shape is cut to this (0: not known yet, the whole window).
    content_h: Cell<i32>,
    /// The tab window's rectangle the panel was last placed in (`layout`'s `clip`).
    clip: Cell<(i32, i32, i32, i32)>,
    /// Where the window was put, in its parent's coordinates (the screen's for a top-level one).
    placed: Cell<(i32, i32)>,
    /// A `<select>` list open in the page: where (CSS pixels) and its last frame.
    popup: Cell<Option<(i32, i32, i32, i32)>>,
    popup_frame: RefCell<(Vec<u8>, i32, i32)>,
    /// The page has loaded (`on_load_end`): messages go straight to it.
    loaded: Cell<bool>,
    /// Its browser is being made.
    creating: Cell<bool>,
    /// Messages sent before the page loaded, sent once it has (a panel made lazily).
    queue: RefCell<std::collections::VecDeque<(String, String)>>,
    /// A `show` asked for before the page loaded: (rect, parent, clip).
    pending: Cell<Option<PendingShow>>,
}

type PendingShow = ((i32, i32, i32, i32), u64, (i32, i32, i32, i32));

thread_local! {
    static PANELS: RefCell<Vec<Rc<Inner>>> = const { RefCell::new(Vec::new()) };
}

fn inner(kind: Kind) -> Option<Rc<Inner>> {
    PANELS.with(|p| p.borrow().iter().find(|i| i.kind == kind).cloned())
}

/// `xid` is one of the panels' own windows (sidebar, command bar, menus, Settings, ...).
pub fn is_panel_xid(xid: u64) -> bool {
    xid != 0 && by_xid(xid).is_some()
}

fn by_xid(xid: u64) -> Option<Rc<Inner>> {
    PANELS.with(|p| p.borrow().iter().find(|i| i.xid.get() == xid).cloned())
}

fn debug() -> bool {
    std::env::var_os("RIMBA_DEBUG").is_some()
}

/// Register the panel. An eager one (`Kind::eager`) starts its browser now; the others the
/// first time they are shown. It is shown (drawn, mapped) by `show`.
pub fn create(kind: Kind) {
    if !xsurface::open() || inner(kind).is_some() {
        return;
    }
    PANELS.with(|p| {
        p.borrow_mut().push(Rc::new(Inner {
            kind,
            browser: RefCell::new(None),
            xid: Cell::new(0),
            composited: Cell::new(false),
            rect: Cell::new((0, 0, 0, 0)),
            view: Cell::new((1, 1)),
            win: Cell::new((1, 1)),
            scale: Cell::new(1.0),
            shown: Cell::new(false),
            mapped: Cell::new(false),
            shown_at: Cell::new(None),
            parent: Cell::new(0),
            click: Cell::new((0, 0, 0, 0)),
            generation: Cell::new(0),
            input: RefCell::new(Vec::new()),
            last_bounding: RefCell::new(Vec::new()),
            css: Cell::new((false, -1)),
            cm: Cell::new((false, None)),
            flat: Cell::new(false),
            origin: Cell::new((0, 0)),
            inner_box: Cell::new((0, 0, 0, 0)),
            vis: Cell::new((0, 0, 0, 0)),
            cache: RefCell::new((Vec::new(), 0, 0)),
            dnd: RefCell::new(None),
            dnd_entered: Cell::new(false),
            dnd_last: Cell::new((0, 0)),
            dnd_src: Cell::new(0),
            dnd_accept: Cell::new(true),
            focused: Cell::new(false),
            host: Cell::new(0),
            content_h: Cell::new(0),
            clip: Cell::new((0, 0, 0, 0)),
            placed: Cell::new((0, 0)),
            popup: Cell::new(None),
            popup_frame: RefCell::new((Vec::new(), 0, 0)),
            loaded: Cell::new(false),
            creating: Cell::new(false),
            queue: RefCell::new(std::collections::VecDeque::new()),
            pending: Cell::new(None),
        }))
    });
    if kind.eager() {
        start_browser(kind);
    }
}

/// Whether the panel can be shown (registered; its page may still have to be made).
pub fn available(kind: Kind) -> bool {
    inner(kind).is_some()
}

/// Make the panel's browser; its page loads now.
fn start_browser(kind: Kind) {
    let Some(i) = inner(kind) else { return };
    if i.creating.get() || i.browser.borrow().is_some() {
        return;
    }
    i.creating.set(true);
    i.loaded.set(false);
    let mut client = PanelClient::new(kind);
    let info = WindowInfo::default().set_as_windowless(crate::platform::os_window(0));
    let settings = BrowserSettings {
        // Transparent: what the page does not paint is see-through.
        background_color: 0,
        windowless_frame_rate: 60,
        ..Default::default()
    };
    let url = format!(
        "{}://{}/index.html?osr#{}",
        crate::scheme::SCHEME,
        crate::scheme::HOST,
        kind.route()
    );
    let ok = browser_host_create_browser(
        Some(&info),
        Some(&mut client),
        Some(&CefString::from(url.as_str())),
        Some(&settings),
        None,
        None,
    );
    if ok != 1 {
        i.creating.set(false);
        eprintln!("[panel] cannot create the {} browser", kind.name());
    }
}

/// The panel's page has loaded: give it the current settings (a lazily made page missed every
/// `settings.changed` sent before it existed), what was sent to it before, and the show asked for.
fn on_loaded(kind: Kind) {
    let Some(i) = inner(kind) else { return };
    i.creating.set(false);
    i.loaded.set(true);
    if !kind.eager() {
        let code = format!(
            "window.rimba&&window.rimba.emit({:?},{})",
            "settings.changed",
            crate::settingsview::state_json()
        );
        run_js(&i, &code);
    }
    let queued: Vec<_> = i.queue.borrow_mut().drain(..).collect();
    for (name, json) in queued {
        emit(kind, &name, &json);
    }
    if let Some((rect, parent, clip)) = i.pending.take() {
        if debug() {
            if let Some(t) = i.shown_at.get() {
                eprintln!(
                    "[panel] {} page ready {} ms after show",
                    kind.name(),
                    t.elapsed().as_millis()
                );
            }
        }
        show(kind, rect, parent, clip);
    }
}

fn run_js(i: &Inner, code: &str) -> bool {
    let Some(frame) = i.browser.borrow().as_ref().and_then(|b| b.main_frame()) else {
        return false;
    };
    frame.execute_java_script(Some(&CefString::from(code)), None, 0);
    true
}

/// Close a hidden panel's page `CLOSE_AFTER_MS` after it was hidden (`Kind::closes`), unless it
/// was shown again since.
fn close_later(i: &Rc<Inner>) {
    if !i.kind.closes() {
        return;
    }
    let (kind, gen_then) = (i.kind, i.generation.get());
    crate::bridge::post_ui_delayed(CLOSE_AFTER_MS, move || {
        let Some(i) = inner(kind) else { return };
        if i.shown.get() || i.generation.get() != gen_then || !i.loaded.get() {
            return;
        }
        if let Some(b) = i.browser.borrow_mut().take() {
            if debug() {
                eprintln!(
                    "[panel] {} closed after {} s hidden",
                    kind.name(),
                    CLOSE_AFTER_MS / 1000
                );
            }
            if let Some(host) = b.host() {
                host.close_browser(1);
            }
        }
        i.loaded.set(false);
        i.creating.set(false);
        *i.cache.borrow_mut() = (Vec::new(), 0, 0);
        i.css.set((false, -1));
    });
}

/// The panel's browser, once it exists.
pub fn browser(kind: Kind) -> Option<Browser> {
    inner(kind).and_then(|i| i.browser.borrow().clone())
}

/// Run `window.rimba.emit(name, json)` in the panel's page. False when it has no browser yet.
/// A panel made lazily whose page has not loaded keeps the message and gets it once it has.
pub fn emit(kind: Kind, name: &str, json: &str) -> bool {
    let Some(i) = inner(kind) else { return false };
    if !kind.eager() && !i.loaded.get() {
        let mut q = i.queue.borrow_mut();
        if q.len() >= QUEUE_MAX {
            q.pop_front();
        }
        q.push_back((name.to_string(), json.to_string()));
        return true;
    }
    let code = format!("window.rimba&&window.rimba.emit({:?},{json})", name);
    run_js(&i, &code)
}

/// Start making a lazily made panel's page now, before its `show` (the page menu shows only once
/// its page has measured the menu). It also cancels a pending `close_later`: the page is about to
/// be sent what to show, and must not be closed under it.
pub fn prepare(kind: Kind) {
    if let Some(i) = inner(kind) {
        i.generation.set(i.generation.get().wrapping_add(1));
    }
    start_browser(kind);
}

/// The page renders only while it is awake: wake it before sending it something to show.
pub fn wake(kind: Kind) {
    if let Some(host) = inner(kind).and_then(|i| i.browser.borrow().as_ref().and_then(|b| b.host()))
    {
        host.was_hidden(0);
    }
}

/// The device scale at a point on screen.
fn scale_at(x: i32, y: i32) -> f32 {
    display_get_nearest_point(Some(&Point { x, y }), 1)
        .map(|d| d.device_scale_factor())
        .filter(|s| *s >= 1.0)
        .unwrap_or(1.0)
}

/// Show the panel with its panel rectangle at `rect` (screen pixels), stacked with `parent`. The
/// window (shadow margin included) is cut to `clip`, the tab window: nothing is ever drawn
/// outside it.
/// False when the panel has no browser or window yet.
pub fn show(
    kind: Kind,
    rect: (i32, i32, i32, i32),
    parent: u64,
    clip: (i32, i32, i32, i32),
) -> bool {
    let Some(i) = inner(kind) else { return false };
    if !kind.eager() && !i.loaded.get() {
        // Made on first use (or again after `close_later`): shown once its page has loaded.
        if !i.shown.get() && i.pending.get().is_none() {
            i.shown_at.set(Some(Instant::now()));
        }
        i.pending.set(Some((rect, parent, clip)));
        start_browser(kind);
        return true;
    }
    if i.browser.borrow().is_none() {
        return false;
    }
    let first = !i.shown.get();
    i.shown.set(true);
    if first {
        i.shown_at.set(Some(Instant::now()));
        i.generation.set(i.generation.get().wrapping_add(1));
    }
    i.parent.set(parent);
    if !layout(&i, rect, clip) {
        i.shown.set(false);
        return false;
    }
    if let Some(host) = i.browser.borrow().as_ref().and_then(|b| b.host()) {
        host.was_hidden(0);
        host.invalidate(PaintElementType::VIEW);
    }
    if first {
        // A page that has nothing new to draw sends no frame: map anyway after a moment.
        let gen_now = i.generation.get();
        crate::bridge::post_ui_delayed(250, move || {
            if let Some(i) = inner(kind) {
                if i.generation.get() == gen_now && i.shown.get() && !i.mapped.get() {
                    map_now(&i);
                }
            }
        });
    }
    true
}

/// Ask a shown panel's page for its size and a whole new frame.
pub fn redraw(kind: Kind) {
    let Some(i) = inner(kind).filter(|i| i.shown.get()) else {
        return;
    };
    if let Some(host) = i.browser.borrow().as_ref().and_then(|b| b.host()) {
        host.was_hidden(0);
        host.notify_screen_info_changed();
        host.was_resized();
        host.invalidate(PaintElementType::VIEW);
    }
}

/// Show the panel, or just move it when it already is shown (no new frame is asked for).
pub fn present(
    kind: Kind,
    rect: (i32, i32, i32, i32),
    parent: u64,
    clip: (i32, i32, i32, i32),
) -> bool {
    match inner(kind) {
        Some(i) if i.shown.get() => {
            i.parent.set(parent);
            layout(&i, rect, clip)
        }
        _ => show(kind, rect, parent, clip),
    }
}

/// Move and resize a panel that is shown (or about to be).
pub fn place(kind: Kind, rect: (i32, i32, i32, i32), clip: (i32, i32, i32, i32)) {
    if let Some(i) = inner(kind) {
        if i.shown.get() {
            layout(&i, rect, clip);
        }
    }
}

/// Put the window where the panel's rectangle says, creating it, or making it again when the
/// compositor appeared or went away. False when no window can be made.
/// Whether a compositor is running, asked of the X server at most every 400 ms per panel (the
/// flyer is placed every 8 ms) and always when the panel is shown.
fn composited_now(i: &Rc<Inner>) -> bool {
    let (was, at) = i.cm.get();
    if let Some(at) = at {
        if i.shown_at.get().is_some_and(|s| s <= at) && at.elapsed().as_millis() < 400 {
            return was;
        }
    }
    let now = xsurface::composited();
    i.cm.set((now, Some(Instant::now())));
    now
}

/// `rects` cut to the box `vis` (x0, y0, x1, y1): what is left of each, none for what is outside.
fn clip_rects(
    rects: &[crate::xsurface::XRectangle],
    vis: (i32, i32, i32, i32),
) -> Vec<crate::xsurface::XRectangle> {
    rects
        .iter()
        .filter_map(|r| {
            let (x0, y0) = ((r.x as i32).max(vis.0), (r.y as i32).max(vis.1));
            let (x1, y1) = (
                (r.x as i32 + r.width as i32).min(vis.2),
                (r.y as i32 + r.height as i32).min(vis.3),
            );
            (x1 > x0 && y1 > y0).then_some(crate::xsurface::XRectangle {
                x: x0 as i16,
                y: y0 as i16,
                width: (x1 - x0) as u16,
                height: (y1 - y0) as u16,
            })
        })
        .collect()
}

/// The panel is flat on the window colour (the pinned sidebar) or a rounded panel again.
pub fn set_flat(kind: Kind, flat: bool) {
    if let Some(i) = inner(kind) {
        i.flat.set(flat);
    }
}

/// How far the page's coordinates are from the panel's own top left, in CSS pixels (the shadow
/// margin of a composited window), so a rectangle the page reports can be made the panel's.
pub fn page_shift(kind: Kind) -> (i32, i32) {
    match inner(kind) {
        Some(i) if i.composited.get() => {
            let m = kind.margins();
            (m.0, m.1)
        }
        _ => (0, 0),
    }
}

fn layout(i: &Rc<Inner>, rect: (i32, i32, i32, i32), clip: (i32, i32, i32, i32)) -> bool {
    // An embedded panel is a child of its tab window, which `clip` is: no tab window, no panel.
    let embed = i.kind.embedded();
    if embed && i.parent.get() == 0 {
        return false;
    }
    let composited = !embed && composited_now(i);
    let (ml, mt, mr, mb) = if composited {
        i.kind.margins()
    } else {
        (0, 0, 0, 0)
    };
    let scale = scale_at(rect.0, rect.1);
    let (ml_px, mt_px, mr_px, mb_px) = (
        (ml as f32 * scale).round() as i32,
        (mt as f32 * scale).round() as i32,
        (mr as f32 * scale).round() as i32,
        (mb as f32 * scale).round() as i32,
    );
    let (x, y, w, h) = (
        rect.0 - ml_px,
        rect.1 - mt_px,
        rect.2 + ml_px + mr_px,
        rect.3 + mt_px + mb_px,
    );
    if i.xid.get() != 0 && i.composited.get() != composited {
        // The compositor came or went: the window's visual is wrong now.
        xsurface::destroy(i.xid.get());
        i.xid.set(0);
        i.mapped.set(false);
    }
    // Where the window goes: on the screen, or (embedded) in its tab window, which is `clip`.
    let (px, py) = if embed {
        (x - clip.0, y - clip.1)
    } else {
        (x, y)
    };
    if i.xid.get() == 0 {
        let spec = xsurface::Spec {
            title: i.kind.title(),
            parent: i.parent.get(),
            composited,
            x: px,
            y: py,
            w,
            h,
            focusable: false,
            override_redirect: i.kind.unmanaged() || std::env::var_os("RIMBA_PANEL_OR").is_some(),
            keys: i.kind.keys(),
            dnd: i.kind.dnd(),
            embed,
        };
        let Some(xid) = xsurface::create(&spec) else {
            eprintln!("[panel] cannot create the {} window", i.kind.name());
            return false;
        };
        i.xid.set(xid);
        i.composited.set(composited);
        i.mapped.set(false);
        i.host.set(if embed { i.parent.get() } else { 0 });
        // The cached frame belongs to the old window.
        *i.cache.borrow_mut() = (Vec::new(), 0, 0);
        i.last_bounding.borrow_mut().clear();
    } else if embed {
        if i.host.get() != i.parent.get() {
            // Another tab window is shown: the panel moves into it (mapped as it was).
            xsurface::reparent(i.xid.get(), i.parent.get(), px, py);
            i.host.set(i.parent.get());
            restack_embedded();
        }
    } else if !i.kind.unmanaged() {
        xsurface::set_transient(i.xid.get(), i.parent.get());
    }
    let xid = i.xid.get();
    let size_changed = i.win.get() != (w, h) || i.scale.get() != scale;
    i.clip.set(clip);
    i.placed.set((px, py));
    i.rect.set(rect);
    i.scale.set(scale);
    i.win.set((w, h));
    i.origin.set((x, y));
    i.inner_box.set((ml_px, mt_px, rect.2, rect.3));
    i.view.set((
        ((w as f32 / scale).round() as i32).max(1),
        ((h as f32 / scale).round() as i32).max(1),
    ));
    xsurface::place(xid, px, py, w, h, !i.mapped.get() && !embed);
    // The part of the window inside the tab window: nothing is ever drawn outside it.
    let vis = (
        (clip.0 - x).max(0),
        (clip.1 - y).max(0),
        (clip.0 + clip.2 - x).min(w),
        (clip.1 + clip.3 - y).min(h),
    );
    // The panel's rounded rectangle, in window coordinates, cut to the visible part.
    let (radius, corners) = i.kind.shape(rect.3, i.flat.get());
    let drawn_h = match i.content_h.get() {
        c if c > 0 && i.kind == Kind::Cmd => c.min(rect.3),
        _ => rect.3,
    };
    let shape = |radius: i32| {
        let mut rects = crate::platform::shape_rects(rect.2, drawn_h, radius, corners, 0);
        for r in rects.iter_mut() {
            r.x += ml_px as i16;
            r.y += mt_px as i16;
        }
        clip_rects(&rects, vis)
    };
    let rounded = shape(radius);
    // With alpha of its own the page draws its smooth corners itself: only the pointer needs them.
    let mut rects = if xsurface::SMOOTH {
        shape(0)
    } else {
        rounded.clone()
    };
    let fresh = !i.mapped.get();
    if composited {
        // What takes the pointer: the panel's rounded rectangle only (in the shadow margin the
        // pointer reaches the page behind). What is drawn: the visible part of the window.
        let mut input = if i.kind.takes_pointer() {
            rounded
        } else {
            Vec::new()
        };
        if *i.input.borrow() != input || fresh {
            *i.input.borrow_mut() = input.clone();
            xsurface::set_shape(xid, false, &mut input);
        }
        let mut visible = vec![crate::xsurface::XRectangle {
            x: vis.0 as i16,
            y: vis.1 as i16,
            width: (vis.2 - vis.0).max(1) as u16,
            height: (vis.3 - vis.1).max(1) as u16,
        }];
        if *i.last_bounding.borrow() != visible || fresh {
            *i.last_bounding.borrow_mut() = visible.clone();
            xsurface::set_shape(xid, true, &mut visible);
        }
    } else if *i.last_bounding.borrow() != rects || fresh {
        *i.input.borrow_mut() = if i.kind.takes_pointer() {
            rects.clone()
        } else {
            Vec::new()
        };
        *i.last_bounding.borrow_mut() = rects.clone();
        xsurface::set_shape(xid, true, &mut rects);
        if !i.kind.takes_pointer() {
            xsurface::set_shape(xid, false, &mut []);
        } else if xsurface::SMOOTH {
            xsurface::set_shape(xid, false, &mut rounded.clone());
        }
    }
    // A panel that slides draws what its move uncovered from the frame it already has.
    let old = i.vis.replace(vis);
    if i.kind.slides() && old != vis && i.mapped.get() {
        let mut strips: Vec<(i32, i32, i32, i32)> = Vec::new();
        if old.1 != vis.1 || old.3 != vis.3 || old.2 <= old.0 {
            strips.push((vis.0, vis.1, vis.2 - vis.0, vis.3 - vis.1));
        } else {
            if vis.0 < old.0 {
                strips.push((vis.0, vis.1, old.0.min(vis.2) - vis.0, vis.3 - vis.1));
            }
            if vis.2 > old.2 {
                strips.push((
                    old.2.max(vis.0),
                    vis.1,
                    vis.2 - old.2.max(vis.0),
                    vis.3 - vis.1,
                ));
            }
        }
        put_cached(i, &strips);
    }
    if size_changed {
        if let Some(host) = i.browser.borrow().as_ref().and_then(|b| b.host()) {
            host.notify_screen_info_changed();
            host.was_resized();
        }
    }
    // The page learns the margins and whether it draws a shadow.
    if i.css.get() != (composited, (scale * 100.0) as i32) {
        i.css.set((composited, (scale * 100.0) as i32));
        let code = format!(
            "(()=>{{const r=document.documentElement;r.classList.toggle('glass',{composited});const s=r.style;s.setProperty('--pm-l','{ml}px');s.setProperty('--pm-t','{mt}px');s.setProperty('--pm-r','{mr}px');s.setProperty('--pm-b','{mb}px');window.__origin=-{ml}}})()"
        );
        if let Some(frame) = i.browser.borrow().as_ref().and_then(|b| b.main_frame()) {
            frame.execute_java_script(Some(&CefString::from(code.as_str())), None, 0);
        }
    }
    true
}

/// Whether what the page leaves see-through stays so in the window; else it is drawn over the
/// window colour. Settings and the Box fill the page card, whose corners are the corner pieces'.
fn keeps_alpha(i: &Inner) -> bool {
    i.composited.get() || (xsurface::SMOOTH && !matches!(i.kind, Kind::Settings | Kind::Box))
}

/// Draw `rects` (window pixels) again from the cached frame.
fn put_cached(i: &Rc<Inner>, rects: &[(i32, i32, i32, i32)]) {
    let cache = i.cache.borrow();
    if cache.0.is_empty() || rects.is_empty() || i.xid.get() == 0 {
        return;
    }
    let backdrop = crate::views::surface_color() & 0x00ff_ffff;
    xsurface::put(
        i.xid.get(),
        keeps_alpha(i),
        backdrop,
        &cache.0,
        cache.1,
        cache.2,
        rects,
    );
}

/// Draw the open `<select>` list over the page (it is a separate frame off-screen).
fn draw_popup(i: &Rc<Inner>) {
    let (Some((x, y, _, _)), xid) = (i.popup.get(), i.xid.get()) else {
        return;
    };
    let f = i.popup_frame.borrow();
    if xid == 0 || f.0.is_empty() {
        return;
    }
    let s = i.scale.get();
    let backdrop = crate::views::surface_color() & 0x00ff_ffff;
    xsurface::put_at(
        xid,
        keeps_alpha(i),
        backdrop,
        &f.0,
        f.1,
        f.2,
        &[(0, 0, f.1, f.2)],
        ((x as f32 * s).round() as i32, (y as f32 * s).round() as i32),
    );
}

thread_local! {
    /// Run when the panel's window is on screen (its first frame was drawn).
    static AFTER_MAP: RefCell<Vec<(Kind, Box<dyn FnOnce()>)>> = const { RefCell::new(Vec::new()) };
}

/// Run `f` once the panel's window is mapped (now, when it already is).
pub fn when_mapped(kind: Kind, f: impl FnOnce() + 'static) {
    if inner(kind).is_some_and(|i| i.mapped.get()) {
        f();
    } else {
        AFTER_MAP.with(|a| a.borrow_mut().push((kind, Box::new(f))));
    }
}

fn map_now(i: &Rc<Inner>) {
    if i.xid.get() != 0 && !i.mapped.get() {
        // An override-redirect window maps at the top of the screen: never while its tab window
        // is not on screen, and straight back under any other application's window.
        let stacked = i.kind.unmanaged() && i.kind != Kind::Flyer;
        if stacked && i.parent.get() != 0 && !xsurface::viewable(i.parent.get()) {
            return;
        }
        xsurface::map(i.xid.get());
        i.mapped.set(true);
        if stacked {
            xsurface::raise_above(i.xid.get(), i.parent.get());
        }
        if i.kind.embedded() {
            restack_embedded();
        }
        let ready: Vec<_> = AFTER_MAP.with(|a| {
            let mut a = a.borrow_mut();
            let (mine, rest): (Vec<_>, Vec<_>) = a.drain(..).partition(|(k, _)| *k == i.kind);
            *a = rest;
            mine
        });
        for (_, f) in ready {
            f();
        }
        if debug() {
            if let Some(t) = i.shown_at.get() {
                eprintln!(
                    "[panel] {} mapped {} ms after show",
                    i.kind.name(),
                    t.elapsed().as_millis()
                );
            }
        }
    }
}

thread_local! {
    /// When a panel was last taken off the screen.
    static UNCOVERED: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Whether a panel is over `area` (root coordinates), or one was on the screen less than `since`
/// ago: what was under it may not be drawn again yet.
pub fn covers(area: (i32, i32, i32, i32), since: std::time::Duration) -> bool {
    if UNCOVERED
        .with(|u| u.get())
        .is_some_and(|t| t.elapsed() < since)
    {
        return true;
    }
    let (x, y, w, h) = area;
    ALL.iter().any(|k| {
        inner(*k).filter(|i| i.mapped.get()).is_some_and(|i| {
            let r = i.rect.get();
            r.0 < x + w && r.0 + r.2 > x && r.1 < y + h && r.1 + r.3 > y
        })
    })
}

pub fn hide(kind: Kind) {
    let Some(i) = inner(kind) else { return };
    i.pending.set(None);
    i.shown.set(false);
    i.content_h.set(0);
    let had_keys = i.focused.replace(false);
    i.generation.set(i.generation.get().wrapping_add(1));
    if i.mapped.get() {
        xsurface::unmap(i.xid.get());
        i.mapped.set(false);
        UNCOVERED.with(|u| u.set(Some(Instant::now())));
    }
    // A hidden page stops drawing: nothing runs while no panel is on screen.
    if let Some(host) = i.browser.borrow().as_ref().and_then(|b| b.host()) {
        host.was_hidden(1);
    }
    close_later(&i);
    // The keyboard was in the panel: unmapped, it falls to the root window.
    if had_keys {
        // Later, not now: the caller may hold the UI state, which the refocus reads.
        crate::bridge::post_ui(crate::tabs::refocus);
        crate::bridge::post_ui_delayed(80, crate::tabs::refocus);
    }
}

/// The panel's rectangle (without the shadow margin) while it is shown.
pub fn rect(kind: Kind) -> Option<(i32, i32, i32, i32)> {
    inner(kind).filter(|i| i.shown.get()).map(|i| i.rect.get())
}

pub fn raise(kind: Kind) {
    if let Some(i) = inner(kind) {
        if i.mapped.get() {
            if kind.embedded() {
                restack_embedded();
            } else if kind.unmanaged() && kind != Kind::Flyer {
                xsurface::raise_above(i.xid.get(), i.parent.get());
            } else {
                // The window manager keeps a managed transient above its parent; the flyer is
                // held by the user and goes above all.
                xsurface::raise(i.xid.get());
            }
        }
    }
}

/// The window's own children above the pages, bottom to top: the Box and Settings (where the
/// page card is), the card's corners, the sidebar over them, the command bar, the page menu over
/// all.
pub fn restack_embedded() {
    let all: Vec<Rc<Inner>> = PANELS.with(|p| p.borrow().clone());
    for kind in [
        Kind::Box,
        Kind::Settings,
        Kind::Sidebar,
        Kind::Cmd,
        Kind::Menu,
        Kind::Switcher,
    ] {
        if let Some(i) = all.iter().find(|i| i.kind == kind && i.xid.get() != 0) {
            xsurface::raise(i.xid.get());
        }
        if kind == Kind::Settings {
            raise_corners_now();
        }
    }
    xsurface::raise_edges();
}

/// The shown tab window changed: panels stack with the new one. An embedded panel moves into it
/// when it is placed next (`layout`), not here: it stays in the window in front until then.
pub fn set_parent(parent: u64) {
    PANELS.with(|p| {
        for i in p.borrow().iter().filter(|i| !i.kind.embedded()) {
            i.parent.set(parent);
            if i.xid.get() != 0 && parent != 0 {
                xsurface::set_transient(i.xid.get(), parent);
            }
        }
    });
}

/// Close the browsers and windows (at quit).
pub fn close_all() {
    CORNERS.with(|c| {
        let mut c = c.borrow_mut();
        for x in c.xids.iter_mut() {
            if *x != 0 {
                xsurface::destroy(*x);
                *x = 0;
            }
        }
        c.mapped = false;
    });
    let all: Vec<Rc<Inner>> = PANELS.with(|p| p.borrow_mut().drain(..).collect());
    for i in all {
        if i.xid.get() != 0 {
            xsurface::destroy(i.xid.get());
            i.xid.set(0);
        }
        if let Some(host) = i.browser.borrow_mut().take().and_then(|b| b.host()) {
            host.close_browser(1);
        }
    }
}

// ------------------------------------------------------------------------ input

/// CEF modifier flags from an X key and button state.
fn modifiers(state: u32) -> u32 {
    let mut m = 0;
    if state & 1 != 0 {
        m |= 2; // shift
    }
    if state & 2 != 0 {
        m |= 1; // caps lock
    }
    if state & 4 != 0 {
        m |= 4; // control
    }
    if state & 8 != 0 {
        m |= 8; // alt
    }
    if state & 0x10 != 0 {
        m |= 256; // num lock
    }
    if state & 0x80 != 0 {
        m |= 4096; // altgr
    }
    if state & 256 != 0 {
        m |= 16; // left button
    }
    if state & 512 != 0 {
        m |= 32;
    }
    if state & 1024 != 0 {
        m |= 64;
    }
    m
}

fn ops() -> DragOperationsMask {
    DragOperationsMask::from(sys::cef_drag_operations_mask_t::DRAG_OPERATION_EVERY)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut k = 0;
    while k < b.len() {
        if b[k] == b'%' && k + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[k + 1..k + 3], 16) {
                out.push(v);
                k += 3;
                continue;
            }
        }
        out.push(b[k]);
        k += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// CEF's drag data from what the drag carries: files by their paths, a link, text, html.
fn build_drag(d: &xsurface::DndData) -> Option<DragData> {
    let dd = drag_data_create()?;
    let mut link: Option<String> = None;
    let mut title = String::new();
    for l in d
        .uris
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        if let Some(rest) = l.strip_prefix("file://") {
            // file://host/path or file:///path
            let path = if rest.starts_with('/') {
                rest
            } else {
                rest.find('/').map_or("", |k| &rest[k..])
            };
            let path = percent_decode(path);
            let name = path.rsplit('/').next().unwrap_or("").to_string();
            dd.add_file(
                Some(&CefString::from(path.as_str())),
                Some(&CefString::from(name.as_str())),
            );
        } else if link.is_none() {
            link = Some(l.to_string());
        }
    }
    for path in &d.files {
        let name = std::path::Path::new(path).file_name().unwrap_or_default();
        dd.add_file(
            Some(&CefString::from(path.as_str())),
            Some(&CefString::from(name.to_string_lossy().as_ref())),
        );
    }
    if link.is_none() {
        let mut lines = d.moz.lines();
        if let Some(u) = lines.next().map(str::trim).filter(|u| !u.is_empty()) {
            link = Some(u.to_string());
            title = lines.next().unwrap_or("").trim().to_string();
        }
    }
    if let Some(u) = &link {
        dd.set_link_url(Some(&CefString::from(u.as_str())));
        if !title.is_empty() {
            dd.set_link_title(Some(&CefString::from(title.as_str())));
        }
    }
    if !d.html.is_empty() {
        dd.set_fragment_html(Some(&CefString::from(d.html.as_str())));
    }
    if !d.text.is_empty() {
        dd.set_fragment_text(Some(&CefString::from(d.text.as_str())));
    }
    Some(dd)
}

/// A key went down or up in a panel: the events CEF wants (a raw key, then the characters).
fn send_key(host: &BrowserHost, keycode: u32, state: u32, press: bool, keysym: u64, text: &str) {
    let mods = modifiers(state) & !(16 | 32 | 64);
    let code = crate::keymap::windows_key_code(keysym);
    let mut ev = KeyEvent {
        type_: if press {
            KeyEventType::RAWKEYDOWN
        } else {
            KeyEventType::KEYUP
        },
        modifiers: mods,
        windows_key_code: code,
        native_key_code: keycode as i32,
        is_system_key: (mods & 8 != 0 && mods & 4096 == 0) as i32,
        ..Default::default()
    };
    if (0xffb0..=0xffb9).contains(&keysym) {
        ev.modifiers |= 512;
    }
    host.send_key_event(Some(&ev));
    // Characters for what the key types; not for a shortcut (Ctrl or Alt held, no AltGr).
    let shortcut = mods & 4 != 0 || (mods & 8 != 0 && mods & 4096 == 0);
    if press && !shortcut {
        for c in text
            .chars()
            .filter(|c| *c >= ' ' && *c != '\u{7f}' || *c == '\r')
        {
            let mut units = [0u16; 2];
            for u in c.encode_utf16(&mut units) {
                let ch = KeyEvent {
                    type_: KeyEventType::CHAR,
                    modifiers: mods,
                    windows_key_code: if c.is_ascii() { *u as i32 } else { 0 },
                    native_key_code: keycode as i32,
                    character: *u,
                    unmodified_character: *u,
                    ..Default::default()
                };
                host.send_key_event(Some(&ch));
            }
        }
    }
}

/// A window manager raises a tab window when it is clicked, over the panels it does not manage:
/// they go back above it (the flyer above all).
fn restack() {
    let all: Vec<Rc<Inner>> = PANELS.with(|p| p.borrow().clone());
    for i in all.iter().filter(|i| i.kind.unmanaged() && i.mapped.get()) {
        if i.kind != Kind::Flyer && xsurface::is_below(i.xid.get(), i.parent.get()) {
            xsurface::raise_above(i.xid.get(), i.parent.get());
        }
    }
    if let Some(f) = all.iter().find(|i| i.kind == Kind::Flyer && i.mapped.get()) {
        xsurface::raise(f.xid.get());
    }
}

/// Give the keyboard to the panel (the command bar opened, the sidebar's find box). A window
/// manager maps a window a moment after it is asked to, so the attempt is repeated until the
/// window has it.
/// Send a key event to `kind`'s page (the command bar takes the keys that reached the predicted
/// page while it was being made). False when the panel is not shown.
pub fn send_key_event(kind: Kind, event: &KeyEvent) -> bool {
    let Some(i) = inner(kind) else { return false };
    if !i.shown.get() {
        return false;
    }
    let Some(host) = i.browser.borrow().as_ref().and_then(|b| b.host()) else {
        return false;
    };
    host.send_key_event(Some(event));
    true
}

pub fn focus(kind: Kind) {
    let Some(i) = inner(kind) else { return };
    if let Some(host) = i.browser.borrow().as_ref().and_then(|b| b.host()) {
        host.set_focus(1);
    }
    try_focus(kind, 0);
}

fn try_focus(kind: Kind, n: usize) {
    let Some(i) = inner(kind) else { return };
    // Never take the keyboard from another application.
    if !i.shown.get() || i.focused.get() || crate::platform::foreign_active() {
        return;
    }
    if i.mapped.get() {
        if kind.unmanaged() || kind.embedded() {
            xsurface::focus(i.xid.get());
        } else {
            xsurface::activate(i.xid.get());
        }
    }
    if let Some(ms) = [30, 80, 200, 500].get(n) {
        crate::bridge::post_ui_delayed(*ms, move || try_focus(kind, n + 1));
    }
}

/// The pointer did something in one of the windows (called on the UI thread).
pub fn x_event(ev: Ev) {
    if matches!(ev, Ev::Restack) {
        restack();
        return;
    }
    if matches!(ev, Ev::HostRestack) {
        crate::views::on_host_restack();
        return;
    }
    if let Ev::HostClick { host, sub } = ev {
        // In split view, a press on a pane makes it the active one.
        crate::splitview::host_click(sub);
        // A click on the page (or the card's margin): the keyboard goes back to the page, so the
        // panel that had it sees it go (the command bar closes, the find box lets go).
        let holder = PANELS.with(|p| {
            p.borrow()
                .iter()
                .any(|i| i.kind.embedded() && i.focused.get() && i.host.get() == host)
        });
        if holder {
            crate::views::focus_page();
        }
        // An open page menu closes on a click anywhere outside it.
        crate::page_menu::close();
        return;
    }
    if let Ev::Destroyed { xid } = ev {
        // An embedded panel went with the tab window it was in (the window closed before the
        // panel moved out): made again in the shown window at the next layout.
        if let Some(i) = by_xid(xid) {
            xsurface::forget(xid);
            i.xid.set(0);
            i.mapped.set(false);
            i.host.set(0);
            i.focused.set(false);
            *i.cache.borrow_mut() = (Vec::new(), 0, 0);
            if i.shown.get() {
                let kind = i.kind;
                crate::bridge::post_ui(move || {
                    crate::views::layout();
                    // The new window is mapped with its first frame.
                    if let Some(host) =
                        inner(kind).and_then(|i| i.browser.borrow().as_ref().and_then(|b| b.host()))
                    {
                        host.invalidate(PaintElementType::VIEW);
                    }
                });
            }
        }
        return;
    }
    if corner_event(&ev) || crate::splitview::event(&ev) {
        return;
    }
    let xid = match &ev {
        Ev::Button { xid, .. }
        | Ev::Motion { xid, .. }
        | Ev::Crossing { xid, .. }
        | Ev::Expose { xid }
        | Ev::Reparent { xid }
        | Ev::Key { xid, .. }
        | Ev::Focus { xid, .. }
        | Ev::DndEnter { xid, .. }
        | Ev::DndPos { xid, .. }
        | Ev::DndLeave { xid }
        | Ev::DndDrop { xid, .. }
        | Ev::Configured { xid, .. } => *xid,
        #[cfg(windows)]
        Ev::NativeKey { xid, .. } | Ev::Wheel { xid, .. } | Ev::Compose { xid, .. } => *xid,
        Ev::Restack | Ev::HostRestack | Ev::HostClick { .. } | Ev::Destroyed { .. } => return,
    };
    let Some(i) = by_xid(xid) else { return };
    let Some(host) = i.browser.borrow().as_ref().and_then(|b| b.host()) else {
        return;
    };
    let scale = i.scale.get();
    let at = |x: i32, y: i32, state: u32| MouseEvent {
        x: (x as f32 / scale) as i32,
        y: (y as f32 / scale) as i32,
        modifiers: modifiers(state),
    };
    match ev {
        Ev::Expose { .. } => {
            if i.kind.slides() && !i.cache.borrow().0.is_empty() {
                // Drawn again from the frame we have (a slide exposes a lot).
                let (w, h) = i.win.get();
                put_cached(&i, &[(0, 0, w, h)]);
            } else {
                host.invalidate(PaintElementType::VIEW);
            }
        }
        Ev::Reparent { .. } => {
            // Without a compositor the pointer shape is the default (the whole window), except
            // for a panel the pointer passes through.
            if !i.composited.get() && i.kind.takes_pointer() {
                return;
            }
            let mut input = i.input.borrow().clone();
            xsurface::set_shape(xid, false, &mut input);
        }
        Ev::Motion { x, y, state, .. } => host.send_mouse_move_event(Some(&at(x, y, state)), 0),
        Ev::Crossing {
            x, y, enter, state, ..
        } => host.send_mouse_move_event(Some(&at(x, y, state)), if enter { 0 } else { 1 }),
        Ev::Button {
            x,
            y,
            button,
            press,
            state,
            time,
            ..
        } => match button {
            1..=3 => {
                // A click on a panel that takes the keyboard gives it the keyboard (an unmanaged
                // window gets no offer from the window manager).
                if press
                    && i.kind.keys()
                    && (i.kind.unmanaged() || i.kind.embedded())
                    && !i.focused.get()
                {
                    xsurface::focus(xid);
                }
                let kind = match button {
                    1 => MouseButtonType::LEFT,
                    2 => MouseButtonType::MIDDLE,
                    _ => MouseButtonType::RIGHT,
                };
                let mut count = 1;
                if press {
                    let (t, lx, ly, n) = i.click.get();
                    // A second press within 400 ms and 5 px of the last one is a double click.
                    if time.wrapping_sub(t) < 400 && (x - lx).abs() <= 5 && (y - ly).abs() <= 5 {
                        count = n + 1;
                    }
                    i.click.set((time, x, y, count));
                } else {
                    count = i.click.get().3.max(1);
                }
                let mut e = at(x, y, state);
                if press {
                    e.modifiers |= 16 << (button - 1);
                }
                host.send_mouse_click_event(Some(&e), kind, if press { 0 } else { 1 }, count);
            }
            4..=7 if press => {
                let (dx, dy) = match button {
                    4 => (0, 120),
                    5 => (0, -120),
                    6 => (120, 0),
                    _ => (-120, 0),
                };
                host.send_mouse_wheel_event(Some(&at(x, y, state)), dx, dy);
            }
            _ => {}
        },
        // The focus went into the command bar's predicted page (`tabs::prerender`): Chromium gives
        // a new page window the X focus as it is made, which is not the user leaving the bar. The
        // bar keeps the keyboard and takes the X focus back. A focus anywhere else (a click on the
        // page, another application) closes the bar as before.
        Ev::Focus { focus: false, .. }
            if i.kind == Kind::Cmd && i.shown.get() && crate::tabs::prerender_owns_focus() =>
        {
            let unmanaged = i.kind.unmanaged() || i.kind.embedded();
            crate::bridge::post_ui(move || {
                if unmanaged {
                    xsurface::focus(xid);
                } else {
                    xsurface::activate(xid);
                }
            });
        }
        Ev::Focus { focus, .. } => {
            if i.kind.keys() {
                i.focused.set(focus);
                host.set_focus(focus as i32);
                xsurface::ime_focus(xid, focus);
            }
        }
        Ev::Key {
            keycode,
            state,
            press,
            keysym,
            text,
            commit,
            ..
        } => {
            if !i.kind.keys() {
                return;
            }
            if commit {
                if !text.is_empty() {
                    let range = Range {
                        from: u32::MAX,
                        to: u32::MAX,
                    };
                    host.ime_commit_text(Some(&CefString::from(text.as_str())), Some(&range), 0);
                }
                return;
            }
            send_key(&host, keycode, state, press, keysym, &text);
        }
        #[cfg(windows)]
        Ev::NativeKey { event, .. } => {
            if i.kind.keys() {
                host.send_key_event(Some(&event));
            }
        }
        #[cfg(windows)]
        Ev::Wheel {
            x,
            y,
            dx,
            dy,
            state,
            ..
        } => host.send_mouse_wheel_event(Some(&at(x, y, state)), dx, dy),
        #[cfg(windows)]
        Ev::Compose { text, .. } => match text {
            Some((text, caret)) => {
                let units = text.encode_utf16().count() as u32;
                let line = CompositionUnderline {
                    range: Range { from: 0, to: units },
                    color: 0xff00_0000,
                    ..Default::default()
                };
                let none = Range {
                    from: u32::MAX,
                    to: u32::MAX,
                };
                let caret = Range {
                    from: caret.min(units),
                    to: caret.min(units),
                };
                let text = CefString::from(text.as_str());
                host.ime_set_composition(Some(&text), Some(&[line]), Some(&none), Some(&caret));
            }
            None => host.ime_cancel_composition(),
        },
        Ev::DndEnter { src, data, .. } => {
            if std::env::var_os("RIMBA_DEBUG_DND").is_some() {
                eprintln!("[xdnd] enter {} data {:?}", i.kind.name(), data);
            }
            if i.dnd_entered.replace(false) {
                // The data came late (at the drop): the drag enters again, with it.
                host.drag_target_drag_leave();
            }
            let dd = build_drag(&data);
            if let Some(d) = &dd {
                crate::drop::remember_files(d);
            }
            *i.dnd.borrow_mut() = dd;
            i.dnd_entered.set(false);
            i.dnd_accept.set(true);
            i.dnd_src.set(src);
        }
        Ev::DndPos { src, x, y, .. } => {
            // In the shadow margin the window is not a target: only the panel itself is.
            let (bx, by, bw, bh) = i.inner_box.get();
            let inside = x >= bx && y >= by && x < bx + bw && y < by + bh;
            if !inside {
                if i.dnd_entered.replace(false) {
                    host.drag_target_drag_leave();
                }
                xsurface::dnd_status(xid, src, false);
                return;
            }
            let e = at(x, y, 0);
            if !i.dnd_entered.replace(true) {
                if let Some(d) = i.dnd.borrow_mut().as_mut() {
                    host.drag_target_drag_enter(Some(d), Some(&e), ops());
                }
            }
            host.drag_target_drag_over(Some(&e), ops());
            i.dnd_last.set((x, y));
            xsurface::dnd_status(xid, src, i.dnd_accept.get());
        }
        Ev::Restack | Ev::HostRestack | Ev::HostClick { .. } | Ev::Destroyed { .. } => {}
        Ev::Configured { x, y, w, h, .. } => {
            // Something else moved or resized the window (a window manager's gesture, a tool):
            // a panel belongs exactly where Rimba put it.
            let (ex, ey) = i.placed.get();
            let (ew, eh) = i.win.get();
            let ours = i.kind.unmanaged() || i.kind.embedded();
            if i.mapped.get() && ours && (x, y, w, h) != (ex, ey, ew, eh) {
                xsurface::place(xid, ex, ey, ew, eh, false);
            }
        }
        Ev::DndLeave { .. } => {
            if i.dnd_entered.replace(false) {
                host.drag_target_drag_leave();
            }
            *i.dnd.borrow_mut() = None;
        }
        Ev::DndDrop { src, .. } => {
            if std::env::var_os("RIMBA_DEBUG_DND").is_some() {
                eprintln!("[xdnd] drop {}", i.kind.name());
            }
            let took = i.dnd_entered.replace(false);
            if took {
                let (x, y) = i.dnd_last.get();
                host.drag_target_drop(Some(&at(x, y, 0)));
            }
            xsurface::dnd_finished(xid, src, took);
            *i.dnd.borrow_mut() = None;
        }
    }
}

// ------------------------------------------------------------------------ CEF

wrap_client! {
    struct PanelClient {
        kind: Kind,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(PanelLifeSpan::new(self.kind)) }
        fn render_handler(&self) -> Option<RenderHandler> { Some(PanelRender::new(self.kind)) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(PanelDisplay::new(self.kind)) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(PanelLoad::new(self.kind)) }
        fn context_menu_handler(&self) -> Option<ContextMenuHandler> { Some(PanelNoMenu::new()) }
        // Settings asks for a folder (Rimba Vault's backup) with `run_file_dialog`.
        fn dialog_handler(&self) -> Option<DialogHandler> { Some(crate::file_chooser::PageDialogHandler::new()) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            match self.kind {
                Kind::Cmd => Some(crate::views::CmdKeyboardHandler::new()),
                Kind::Sidebar => Some(crate::views::ShortcutKeyboardHandler::new()),
                Kind::Settings => Some(crate::views::SettingsKeyboardHandler::new()),
                Kind::Box => Some(crate::views::BoxKeyboardHandler::new()),
                _ => None,
            }
        }
    }
}

wrap_life_span_handler! {
    struct PanelLifeSpan {
        kind: Kind,
    }

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(b) = browser else { return };
            // Only Rimba's own pages may call the bridge (see scheme.rs).
            crate::scheme::trust_browser(b.identifier());
            if let Some(i) = inner(self.kind) {
                if let Some(host) = b.host() {
                    host.set_windowless_frame_rate(60);
                    // Nothing draws until the panel is shown.
                    host.was_hidden(1);
                }
                *i.browser.borrow_mut() = Some(b.clone());
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                crate::scheme::untrust_browser(b.identifier());
            }
        }
    }
}

wrap_load_handler! {
    struct PanelLoad {
        kind: Kind,
    }

    impl LoadHandler {
        fn on_load_end(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _status: i32) {
            if frame.is_some_and(|f| f.is_main() == 1) {
                on_loaded(self.kind);
            }
        }
    }
}

wrap_context_menu_handler! {
    struct PanelNoMenu;

    impl ContextMenuHandler {
        // A right click on a panel opens nothing (the old overlay windows had no menu either).
        fn on_before_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
        ) {
            if let Some(m) = model {
                m.clear();
            }
        }
    }
}

wrap_render_handler! {
    struct PanelRender {
        kind: Kind,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            let (w, h) = inner(self.kind).map_or((1, 1), |i| i.view.get());
            if let Some(r) = rect {
                *r = Rect { x: 0, y: 0, width: w, height: h };
            }
        }

        fn screen_info(&self, _browser: Option<&mut Browser>, info: Option<&mut ScreenInfo>) -> i32 {
            let Some(info) = info else { return 0 };
            let scale = inner(self.kind).map_or(1.0, |i| i.scale.get());
            let (w, h) = inner(self.kind).map_or((1, 1), |i| i.view.get());
            *info = ScreenInfo {
                device_scale_factor: scale,
                depth: 24,
                depth_per_component: 8,
                is_monochrome: 0,
                rect: Rect { x: 0, y: 0, width: w, height: h },
                available_rect: Rect { x: 0, y: 0, width: w, height: h },
                ..Default::default()
            };
            1
        }

        fn screen_point(
            &self,
            _browser: Option<&mut Browser>,
            view_x: i32,
            view_y: i32,
            screen_x: Option<&mut i32>,
            screen_y: Option<&mut i32>,
        ) -> i32 {
            // The page's screenX/screenY (a window drag, a tab dragged out) are real screen pixels.
            let Some(i) = inner(self.kind) else { return 0 };
            let (ox, oy) = i.origin.get();
            let s = i.scale.get();
            if let (Some(x), Some(y)) = (screen_x, screen_y) {
                *x = ox + (view_x as f32 * s).round() as i32;
                *y = oy + (view_y as f32 * s).round() as i32;
                return 1;
            }
            0
        }

        fn on_ime_composition_range_changed(
            &self,
            _browser: Option<&mut Browser>,
            _selected_range: Option<&Range>,
            character_bounds: Option<&[Rect]>,
        ) {
            // The input method puts its candidates at the caret: below the last character.
            let (Some(i), Some(b)) = (inner(self.kind), character_bounds.and_then(|b| b.last())) else {
                return;
            };
            if i.xid.get() != 0 {
                let s = i.scale.get();
                xsurface::set_ime_spot(
                    i.xid.get(),
                    ((b.x + b.width) as f32 * s) as i32,
                    ((b.y + b.height) as f32 * s) as i32,
                );
            }
        }

        fn update_drag_cursor(&self, _browser: Option<&mut Browser>, operation: DragOperationsMask) {
            if let Some(i) = inner(self.kind) {
                i.dnd_accept.set(operation != DragOperationsMask::from(sys::cef_drag_operations_mask_t::DRAG_OPERATION_NONE));
            }
        }

        fn on_popup_show(&self, browser: Option<&mut Browser>, show: i32) {
            let Some(i) = inner(self.kind) else { return };
            if show == 0 {
                // The list closed: the page is drawn again where it was.
                i.popup.set(None);
                *i.popup_frame.borrow_mut() = (Vec::new(), 0, 0);
                if let Some(h) = browser.and_then(|b| b.host()) {
                    h.invalidate(PaintElementType::VIEW);
                }
            }
        }

        fn on_popup_size(&self, _browser: Option<&mut Browser>, rect: Option<&Rect>) {
            if let (Some(i), Some(r)) = (inner(self.kind), rect) {
                i.popup.set(Some((r.x, r.y, r.width, r.height)));
            }
        }

        fn on_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            dirty_rects: Option<&[Rect]>,
            buffer: *const u8,
            width: i32,
            height: i32,
        ) {
            if buffer.is_null() {
                return;
            }
            let Some(i) = inner(self.kind) else { return };
            if type_ == PaintElementType::POPUP {
                // An open `<select>` list: drawn over the page at its place.
                let frame = unsafe { std::slice::from_raw_parts(buffer, (width * height * 4) as usize) };
                *i.popup_frame.borrow_mut() = (frame.to_vec(), width, height);
                draw_popup(&i);
                return;
            }
            if type_ != PaintElementType::VIEW {
                return;
            }
            // At a fractional scale CEF's buffer can round a pixel or two off the window's size;
            // X clips the draw to the window, so only a frame of a clearly older size is dropped.
            let (ww, wh) = i.win.get();
            let stale = (ww - width).abs() > 2 || (wh - height).abs() > 2;
            if !i.shown.get() || i.xid.get() == 0 || stale {
                // Hidden, or a frame of an older size: a new one is on its way.
                return;
            }
            let started = Instant::now();
            let frame = unsafe { std::slice::from_raw_parts(buffer, (width * height * 4) as usize) };
            if self.kind.slides() {
                // Keep the frame: the slide draws newly uncovered parts from it.
                let mut c = i.cache.borrow_mut();
                if c.1 != width || c.2 != height || c.0.len() != frame.len() {
                    *c = (frame.to_vec(), width, height);
                } else if let Some(r) = dirty_rects.filter(|r| !r.is_empty()) {
                    for d in r {
                        let (x0, x1) = (d.x.max(0) as usize, ((d.x + d.width).min(width)).max(0) as usize);
                        for row in d.y.max(0)..(d.y + d.height).min(height) {
                            let o = (row * width) as usize * 4;
                            c.0[o + x0 * 4..o + x1 * 4].copy_from_slice(&frame[o + x0 * 4..o + x1 * 4]);
                        }
                    }
                } else {
                    c.0.copy_from_slice(frame);
                }
            }
            let rects: Vec<(i32, i32, i32, i32)> = match dirty_rects {
                Some(r) if !r.is_empty() => r.iter().map(|r| (r.x, r.y, r.width, r.height)).collect(),
                _ => vec![(0, 0, width, height)],
            };
            // The surface colour: what the overlay windows have always been without a compositor.
            let backdrop = crate::views::surface_color() & 0x00ff_ffff;
            xsurface::put(i.xid.get(), keeps_alpha(&i), backdrop, frame, width, height, &rects);
            if i.popup.get().is_some() {
                draw_popup(&i);
            }
            if self.kind == Kind::Cmd {
                // The panel ends where the page stops painting (below it is see-through): the
                // window's shape follows it now, with the frame that shows it.
                let x = (width / 2).max(0) as usize;
                let bottom = (0..height)
                    .rev()
                    .find(|row| frame[(*row as usize * width as usize + x) * 4 + 3] > 0)
                    .map_or(height, |row| row + 1);
                if bottom != i.content_h.get() {
                    i.content_h.set(bottom);
                    layout(&i, i.rect.get(), i.clip.get());
                }
            }
            if debug() {
                if let Some(t) = i.shown_at.get() {
                    eprintln!(
                        "[panel] {} paint at {} ms, blit {} us, {} px",
                        self.kind.name(),
                        t.elapsed().as_millis(),
                        started.elapsed().as_micros(),
                        rects.iter().map(|r| r.2 * r.3).sum::<i32>()
                    );
                }
            }
            if !i.mapped.get() {
                map_now(&i);
            }
        }
    }
}

wrap_display_handler! {
    struct PanelDisplay {
        kind: Kind,
    }

    impl DisplayHandler {
        fn on_tooltip(&self, _browser: Option<&mut Browser>, text: Option<&mut CefString>) -> i32 {
            // No native tooltip window off-screen: the page draws it (Tooltip.svelte).
            let t = text.map(|t| t.to_string()).unwrap_or_default();
            if t.is_empty() {
                emit(self.kind, "tooltip.hide", "{}");
            } else {
                emit(
                    self.kind,
                    "tooltip.show",
                    &crate::messages::to_json(&crate::messages::TooltipShow { text: t }),
                );
            }
            1
        }

        fn on_cursor_change(
            &self,
            _browser: Option<&mut Browser>,
            _cursor: crate::platform::OsCursor,
            type_: CursorType,
            _info: Option<&CursorInfo>,
        ) -> i32 {
            let name = if type_ == CursorType::HAND {
                "pointer"
            } else if type_ == CursorType::IBEAM {
                "text"
            } else {
                "default"
            };
            if let Some(i) = inner(self.kind) {
                if i.xid.get() != 0 {
                    xsurface::set_cursor(i.xid.get(), name);
                }
            }
            1
        }
    }
}

// ------------------------------------------------------------------------ card corners

/// The four corners of the page card (Zen layout): each is a small child window of Rimba's window,
/// above the page, that covers the part of the corner square outside the card's rounded arc with
/// the window colour, so the page looks rounded. They never take the pointer.
///
/// A child is drawn into its parent without alpha, so the arc's edge pixels are mixed here, from
/// the window colour and the page's own colour just inside the corner (`watch_card_corners` looks
/// at it again twice a second). They were see-through top-level windows once: those stuck KDE's
/// dock (`show_window_corners`); the window manager never sees a child.
struct Corners {
    xids: [u64; 4],
    mapped: bool,
    /// The card, in the window's coordinates.
    rect: (i32, i32, i32, i32),
    color: u32,
    /// The page's colour at each corner.
    under: [u32; 4],
    /// The window they are children of.
    parent: u64,
}

thread_local! {
    static CORNERS: RefCell<Corners> = const { RefCell::new(Corners {
        xids: [0; 4],
        mapped: false,
        rect: (0, 0, 0, 0),
        color: 0,
        under: [0; 4],
        parent: 0,
    }) };
    static CARD_WATCH: Cell<bool> = const { Cell::new(false) };
}

/// Whether coordinates (`x`, `y`) of the `r` x `r` piece of corner `corner` (0 top left, 1 top
/// right, 2 bottom right, 3 bottom left) are outside the arc, as a coverage 0..1.
fn outside(r: i32, corner: usize, x: i32, y: i32) -> f32 {
    let (px, py) = match corner {
        0 => (x, y),
        1 => (r - 1 - x, y),
        2 => (r - 1 - x, r - 1 - y),
        _ => (x, r - 1 - y),
    };
    let d = ((px as f32 + 0.5 - r as f32).powi(2) + (py as f32 + 0.5 - r as f32).powi(2)).sqrt();
    (d - r as f32 + 0.5).clamp(0.0, 1.0)
}

/// Draw the pieces: the window colour outside the arc, mixed with the page's on its edge.
fn draw_corners(c: &Corners) {
    let r = crate::views::px(crate::views::CARD_RADIUS);
    for (k, xid) in c.xids.iter().enumerate() {
        if *xid == 0 {
            continue;
        }
        let mut frame = Vec::with_capacity((r * r * 4) as usize);
        for y in 0..r {
            for x in 0..r {
                let a = outside(r, k, x, y);
                if xsurface::SMOOTH {
                    let part = |shift: u32| ((c.color >> shift & 0xff) as f32 * a).round() as u8;
                    let alpha = (a * 255.0).round() as u8;
                    frame.extend_from_slice(&[part(0), part(8), part(16), alpha]);
                    continue;
                }
                let mix = |shift: u32| {
                    let (w, p) = (c.color >> shift & 0xff, c.under[k] >> shift & 0xff);
                    (w as f32 * a + p as f32 * (1.0 - a)).round() as u8
                };
                frame.extend_from_slice(&[mix(0), mix(8), mix(16), 255]);
            }
        }
        let backdrop = c.color & 0x00ff_ffff;
        xsurface::put(
            *xid,
            xsurface::SMOOTH,
            backdrop,
            &frame,
            r,
            r,
            &[(0, 0, r, r)],
        );
    }
}

/// The shape of piece `corner`: every pixel the arc cuts, one run per row. The page shows in the
/// rest.
fn corner_shape(r: i32, corner: usize) -> Vec<crate::xsurface::XRectangle> {
    let mut rects = Vec::new();
    for y in 0..r {
        let n = (0..r).filter(|x| outside(r, corner, *x, y) > 0.0).count() as i32;
        if n == 0 {
            continue;
        }
        let x0 = if corner == 0 || corner == 3 { 0 } else { r - n };
        rects.push(crate::xsurface::XRectangle {
            x: x0 as i16,
            y: y as i16,
            width: n as u16,
            height: 1,
        });
    }
    rects
}

/// The page's colour just inside each corner of the card `rect` of window `parent`.
fn sample_card(parent: u64, rect: (i32, i32, i32, i32), was: [u32; 4]) -> [u32; 4] {
    let (x, y, w, h) = rect;
    let i = crate::views::px(crate::views::CARD_RADIUS) / 2;
    let at = [
        (x + i, y + i),
        (x + w - 1 - i, y + i),
        (x + w - 1 - i, y + h - 1 - i),
        (x + i, y + h - 1 - i),
    ];
    let mut out = was;
    for (o, (x, y)) in out.iter_mut().zip(at) {
        if let Some(p) = xsurface::sample_pixel(parent, x, y) {
            *o = p;
        }
    }
    out
}

/// Show the corners of the page card `screen` (screen pixels) of the window `parent`, whose
/// client area starts at `origin`, in the window colour `color`; `hide_corners` removes them.
pub fn show_corners(screen: (i32, i32, i32, i32), origin: (i32, i32), parent: u64, color: u32) {
    if !xsurface::open() || parent == 0 {
        return;
    }
    let rect = (screen.0 - origin.0, screen.1 - origin.1, screen.2, screen.3);
    let r = crate::views::px(crate::views::CARD_RADIUS);
    let restack = CORNERS.with(|c| {
        let mut c = c.borrow_mut();
        if c.xids[0] != 0 && c.parent != parent {
            for x in c.xids.iter_mut() {
                xsurface::destroy(*x);
                *x = 0;
            }
            c.mapped = false;
        }
        let at = [
            (rect.0, rect.1),
            (rect.0 + rect.2 - r, rect.1),
            (rect.0 + rect.2 - r, rect.1 + rect.3 - r),
            (rect.0, rect.1 + rect.3 - r),
        ];
        let fresh = c.xids[0] == 0;
        let changed = fresh || !c.mapped || c.rect != rect || c.color != color;
        if !changed {
            return false;
        }
        for (k, (x, y)) in at.into_iter().enumerate() {
            if c.xids[k] != 0 {
                xsurface::place(c.xids[k], x, y, r, r, false);
                continue;
            }
            let spec = xsurface::Spec {
                title: "Rimba card corner",
                parent,
                composited: false,
                x,
                y,
                w: r,
                h: r,
                focusable: false,
                override_redirect: false,
                keys: false,
                dnd: false,
                embed: true,
            };
            if let Some(x) = xsurface::create(&spec) {
                c.xids[k] = x;
                // What is drawn, and what takes the pointer (nothing).
                xsurface::set_shape(x, true, &mut corner_shape(r, k));
                xsurface::set_shape(x, false, &mut []);
            }
        }
        c.parent = parent;
        c.rect = rect;
        c.color = color;
        c.under = sample_card(parent, rect, c.under);
        let map = !c.mapped;
        if map {
            for x in c.xids {
                if x != 0 {
                    xsurface::map(x);
                }
            }
            c.mapped = true;
        }
        draw_corners(&c);
        map
    });
    if restack {
        restack_embedded();
    }
    if !xsurface::SMOOTH {
        watch_card_corners();
    }
}

/// While the corners are shown, mix their edges again when the page's colour there changed (it
/// scrolled, another tab is shown, the Box or Settings opened).
fn watch_card_corners() {
    if CARD_WATCH.with(|w| w.replace(true)) {
        return;
    }
    fn tick() {
        let again = CORNERS.with(|c| {
            let mut c = c.borrow_mut();
            if !c.mapped {
                return false;
            }
            let under = sample_card(c.parent, c.rect, c.under);
            if under != c.under {
                c.under = under;
                draw_corners(&c);
            }
            true
        });
        if again {
            crate::bridge::post_ui_delayed(500, tick);
        } else {
            CARD_WATCH.with(|w| w.set(false));
        }
    }
    crate::bridge::post_ui_delayed(100, tick);
}

pub fn hide_corners() {
    CORNERS.with(|c| {
        let mut c = c.borrow_mut();
        if c.mapped {
            for x in c.xids {
                if x != 0 {
                    xsurface::unmap(x);
                }
            }
            c.mapped = false;
        }
    });
}

/// Above the Box (which covers the card, corners included), below the sidebar and the command bar.
/// The window's own corner pieces are top-level: above Rimba's window, never while another
/// application is active (a raise to the top would put them over it).
pub fn raise_corners() {
    if !crate::platform::foreign_active() {
        WIN_CORNERS.with(|c| {
            let c = c.borrow();
            if c.mapped {
                for x in c.xids {
                    xsurface::raise(x);
                }
            }
        });
    }
    restack_embedded();
}

/// The card's corners in the window's stacking (`restack_embedded`).
fn raise_corners_now() {
    CORNERS.with(|c| {
        let c = c.borrow();
        if c.mapped {
            for x in c.xids {
                xsurface::raise(x);
            }
        }
    });
}

/// The window colour changed (the theme): draw the corners again.
pub fn recolor_corners(color: u32) {
    CORNERS.with(|c| {
        let mut c = c.borrow_mut();
        if c.color != color {
            c.color = color;
            if c.mapped {
                draw_corners(&c);
            }
        }
    });
}

/// Whether `xid` is one of the corner windows; an Expose draws them again.
fn corner_event(ev: &Ev) -> bool {
    let xid = match ev {
        Ev::Expose { xid } | Ev::Reparent { xid } => *xid,
        _ => return false,
    };
    if xid == 0 {
        return false;
    }
    let win = WIN_CORNERS.with(|c| {
        let c = c.borrow();
        if !c.xids.contains(&xid) {
            return false;
        }
        match ev {
            Ev::Expose { .. } => draw_win_corners(&c),
            _ => xsurface::set_shape(xid, false, &mut []),
        }
        true
    });
    if win {
        return true;
    }
    CORNERS.with(|c| {
        let c = c.borrow();
        if !c.xids.contains(&xid) {
            return false;
        }
        match ev {
            Ev::Expose { .. } => draw_corners(&c),
            _ => xsurface::set_shape(xid, false, &mut []),
        }
        true
    })
}

// ---- the window's own rounded corners (frameless, Zen/Arc style)
//
// Chromium gives Rimba's window a 24-bit visual (CEF cannot ask for a translucent one), so the
// window cannot be see-through at its corners. Instead it is cut to a rounded rectangle with a
// 1-bit shape (`platform::set_shape`), and four small 32-bit pieces of Rimba's own, transient for
// the window, draw the cut-away edge pixels in the window colour with the arc's coverage as
// alpha: the edge is anti-aliased against whatever is behind the window. Without a compositor
// there is no alpha, and the window stays square. They never take the pointer.

/// The window's corner radius (Canopy `--r-window`).
pub const WINDOW_RADIUS: i32 = 12;

struct WinCorners {
    xids: [u64; 4],
    mapped: bool,
    rect: (i32, i32, i32, i32),
    /// The colour of each corner's edge: what the window shows just inside that corner (the
    /// sidebar, the card margin, or an unpinned page that runs to the edge).
    colors: [u32; 4],
    parent: u64,
}

thread_local! {
    static WIN_CORNERS: RefCell<WinCorners> = const { RefCell::new(WinCorners {
        xids: [0; 4],
        mapped: false,
        rect: (0, 0, 0, 0),
        colors: [0; 4],
        parent: 0,
    }) };
    static CORNER_WATCH: Cell<bool> = const { Cell::new(false) };
}

/// Alpha of pixel (`x`, `y`) of the piece of corner `corner`: the arc's coverage where the
/// window's shape cut the pixel away, 0 where the window itself shows.
fn win_corner_alpha(r: i32, corner: usize, x: i32, y: i32) -> f32 {
    // Distance in from the corner's vertical edge, and rows from its horizontal edge.
    let (px, dy) = match corner {
        0 => (x, y),
        1 => (r - 1 - x, y),
        2 => (r - 1 - x, r - 1 - y),
        _ => (x, r - 1 - y),
    };
    if px >= crate::platform::corner_inset(r, dy) {
        return 0.0;
    }
    1.0 - outside(r, 0, px, dy)
}

fn draw_win_corners(c: &WinCorners) {
    let r = WINDOW_RADIUS;
    for (k, xid) in c.xids.iter().enumerate() {
        if *xid == 0 {
            continue;
        }
        let color = c.colors[k];
        let (cr, cg, cb) = (
            (color >> 16 & 0xff) as f32,
            (color >> 8 & 0xff) as f32,
            (color & 0xff) as f32,
        );
        let mut frame = Vec::with_capacity((r * r * 4) as usize);
        for y in 0..r {
            for x in 0..r {
                let a = win_corner_alpha(r, k, x, y);
                frame.extend_from_slice(&[
                    (cb * a).round() as u8,
                    (cg * a).round() as u8,
                    (cr * a).round() as u8,
                    (a * 255.0).round() as u8,
                ]);
            }
        }
        xsurface::put(
            *xid,
            true,
            color & 0x00ff_ffff,
            &frame,
            r,
            r,
            &[(0, 0, r, r)],
        );
    }
}

/// Show the window's corner pieces for the window `parent` at `screen` (screen pixels).
pub fn show_window_corners(screen: (i32, i32, i32, i32), parent: u64, color: u32) {
    // Off: with these pieces (top-level windows transient for Rimba's window) on screen, a click
    // on Rimba's dock icon in KDE minimised the window and it came straight back, after which the
    // dock could no longer minimise or restore it. Without them the window keeps its rounded
    // shape (stepped, not anti-aliased). `RIMBA_CORNERS=1` turns them back on, to work on a way
    // to have both.
    if std::env::var_os("RIMBA_CORNERS").is_none() {
        return hide_window_corners();
    }
    if !xsurface::open() || parent == 0 || !xsurface::composited() {
        return hide_window_corners();
    }
    let r = WINDOW_RADIUS;
    WIN_CORNERS.with(|c| {
        let mut c = c.borrow_mut();
        if c.xids[0] != 0 && c.parent != parent {
            for x in c.xids.iter_mut() {
                xsurface::destroy(*x);
                *x = 0;
            }
            c.mapped = false;
        }
        let rect = screen;
        let at = [
            (rect.0, rect.1),
            (rect.0 + rect.2 - r, rect.1),
            (rect.0 + rect.2 - r, rect.1 + rect.3 - r),
            (rect.0, rect.1 + rect.3 - r),
        ];
        let fresh = c.xids[0] == 0;
        let moved = c.rect != rect;
        let colors = sample_corner_colors(parent, rect.2, rect.3, color);
        let recolor = c.colors != colors;
        for k in 0..4 {
            if c.xids[k] == 0 {
                let spec = xsurface::Spec {
                    title: "Rimba window corner",
                    parent,
                    composited: true,
                    x: at[k].0,
                    y: at[k].1,
                    w: r,
                    h: r,
                    focusable: false,
                    override_redirect: false,
                    keys: false,
                    dnd: false,
                    embed: false,
                };
                if let Some(x) = xsurface::create(&spec) {
                    c.xids[k] = x;
                    xsurface::set_shape(x, false, &mut []);
                    xsurface::set_transient(x, parent);
                }
            } else if moved {
                xsurface::place(c.xids[k], at[k].0, at[k].1, r, r, !c.mapped);
            }
        }
        c.parent = parent;
        c.rect = rect;
        c.colors = colors;
        if fresh || recolor {
            draw_win_corners(&c);
        }
        if !c.mapped {
            for x in c.xids {
                if x != 0 {
                    xsurface::map(x);
                }
            }
            c.mapped = true;
            draw_win_corners(&c);
        }
        // Directly above Rimba's window, not a plain raise: with another application active,
        // KWin refuses a plain raise and marks each corner as demanding attention, which keeps
        // every auto-hide panel on screen.
        for x in c.xids {
            if x != 0 {
                xsurface::raise_above(x, parent);
            }
        }
    });
    watch_corner_colors();
}

/// What the window shows just inside each corner (inside the rounded arc), or `fallback`.
fn sample_corner_colors(parent: u64, w: i32, h: i32, fallback: u32) -> [u32; 4] {
    let i = 5;
    let at = [
        (i, i),
        (w - 1 - i, i),
        (w - 1 - i, h - 1 - i),
        (i, h - 1 - i),
    ];
    at.map(|(x, y)| xsurface::sample_pixel(parent, x, y).unwrap_or(fallback & 0x00ff_ffff))
}

/// While the corner pieces are shown, look at the window's corners twice a second and repaint a
/// piece whose colour changed (a page loaded, the sidebar was revealed, the theme changed).
fn watch_corner_colors() {
    if CORNER_WATCH.with(|w| w.replace(true)) {
        return;
    }
    fn tick() {
        let again = WIN_CORNERS.with(|c| {
            let mut c = c.borrow_mut();
            if !c.mapped || c.parent == 0 {
                return false;
            }
            let colors = sample_corner_colors(c.parent, c.rect.2, c.rect.3, c.colors[0]);
            if colors != c.colors {
                c.colors = colors;
                draw_win_corners(&c);
            }
            true
        });
        if again {
            crate::bridge::post_ui_delayed(500, tick);
        } else {
            CORNER_WATCH.with(|w| w.set(false));
        }
    }
    crate::bridge::post_ui_delayed(500, tick);
}

pub fn hide_window_corners() {
    WIN_CORNERS.with(|c| {
        let mut c = c.borrow_mut();
        if c.mapped {
            for x in c.xids {
                if x != 0 {
                    xsurface::unmap(x);
                }
            }
            c.mapped = false;
        }
    });
}
