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
}

/// The panels that can be drawn off-screen, in the order `RIMBA_PANELS=osr` turns them on.
const ALL: [Kind; 3] = [Kind::Toast, Kind::Hint, Kind::Flyer];

/// Space around a panel for its shadow, in CSS pixels: `--sh-float` reaches 32 px to the sides
/// and 56 px below, `--lift-shadow` 30 and 52.
const MARGIN: i32 = 56;

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Toast => "toast",
            Kind::Hint => "hint",
            Kind::Flyer => "flyer",
        }
    }

    /// The window title the overlay has always had (the checks find it by name).
    fn title(self) -> &'static str {
        match self {
            Kind::Toast => "Rimba toast",
            Kind::Hint => "Rimba hint",
            Kind::Flyer => "Rimba flyer",
        }
    }

    /// Shadow margins (left, top, right, bottom): the hint is flush with the window's right edge,
    /// so it has none there.
    fn margins(self) -> (i32, i32, i32, i32) {
        match self {
            Kind::Hint => (MARGIN, MARGIN, 0, MARGIN),
            _ => (MARGIN, MARGIN, MARGIN, MARGIN),
        }
    }

    /// Corner radius and corners of the panel's rounded rectangle for a `w` x `h` panel.
    fn shape(self, h: i32) -> (i32, i32) {
        match self {
            Kind::Toast => (h / 2, ALL_CORNERS),
            Kind::Hint => (16, LEFT_CORNERS),
            Kind::Flyer => (8, ALL_CORNERS),
        }
    }

    /// Whether the panel takes the pointer. The flyer follows the pointer and lets it through.
    fn takes_pointer(self) -> bool {
        self != Kind::Flyer
    }

    fn index(self) -> usize {
        ALL.iter().position(|k| *k == self).unwrap_or(0)
    }
}

/// Whether `kind` is drawn off-screen (see the module comment).
pub fn enabled(kind: Kind) -> bool {
    thread_local! {
        static ON: Vec<bool> = {
            let v = std::env::var("RIMBA_PANELS").unwrap_or_default();
            let v = v.trim();
            ALL.iter()
                .map(|k| match v {
                    "" | "osr" => true,
                    "views" => false,
                    _ => v
                        .strip_prefix("osr:")
                        .is_some_and(|l| l.split(',').any(|n| n.trim() == k.name())),
                })
                .collect()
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
    input: RefCell<Vec<x11_dl::xlib::XRectangle>>,
    /// What was last sent to the X server and the page, so a panel that only moves (the flyer,
    /// every 8 ms) costs one move request.
    last_bounding: RefCell<Vec<x11_dl::xlib::XRectangle>>,
    css: Cell<(bool, i32)>,
    cm: Cell<(bool, Option<Instant>)>,
}

thread_local! {
    static PANELS: RefCell<Vec<Rc<Inner>>> = const { RefCell::new(Vec::new()) };
}

fn inner(kind: Kind) -> Option<Rc<Inner>> {
    PANELS.with(|p| p.borrow().iter().find(|i| i.kind == kind).cloned())
}

fn by_xid(xid: u64) -> Option<Rc<Inner>> {
    PANELS.with(|p| p.borrow().iter().find(|i| i.xid.get() == xid).cloned())
}

fn debug() -> bool {
    std::env::var_os("RIMBA_DEBUG").is_some()
}

/// Start the panel's browser. Its page loads now; it is shown (drawn, mapped) by `show`.
pub fn create(kind: Kind) {
    if !xsurface::open() {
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
        }))
    });
    let mut client = PanelClient::new(kind);
    let info = WindowInfo::default().set_as_windowless(0);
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
        kind.name()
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
        eprintln!("[panel] cannot create the {} browser", kind.name());
    }
}

/// Run `window.rimba.emit(name, json)` in the panel's page. False when it has no browser yet.
pub fn emit(kind: Kind, name: &str, json: &str) -> bool {
    let Some(i) = inner(kind) else { return false };
    let Some(frame) = i.browser.borrow().as_ref().and_then(|b| b.main_frame()) else {
        return false;
    };
    let code = format!("window.rimba&&window.rimba.emit({:?},{json})", name);
    frame.execute_java_script(Some(&CefString::from(code.as_str())), None, 0);
    true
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

fn layout(i: &Rc<Inner>, rect: (i32, i32, i32, i32), clip: (i32, i32, i32, i32)) -> bool {
    let composited = composited_now(i);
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
    if i.xid.get() == 0 {
        let spec = xsurface::Spec {
            title: i.kind.title(),
            parent: i.parent.get(),
            composited,
            x,
            y,
            w,
            h,
            focusable: false,
            override_redirect: std::env::var_os("RIMBA_PANEL_OR").is_some(),
        };
        let Some(xid) = xsurface::create(&spec) else {
            eprintln!("[panel] cannot create the {} window", i.kind.name());
            return false;
        };
        i.xid.set(xid);
        i.composited.set(composited);
        i.mapped.set(false);
    } else {
        xsurface::set_transient(i.xid.get(), i.parent.get());
    }
    let xid = i.xid.get();
    let size_changed = i.win.get() != (w, h) || i.scale.get() != scale;
    i.rect.set(rect);
    i.scale.set(scale);
    i.win.set((w, h));
    i.view.set((
        ((w as f32 / scale).round() as i32).max(1),
        ((h as f32 / scale).round() as i32).max(1),
    ));
    xsurface::place(xid, x, y, w, h, !i.mapped.get());
    // What takes the pointer (composited) or what is drawn at all (not): the panel's rounded
    // rectangle. In the shadow margin the pointer reaches the page behind.
    let (radius, corners) = i.kind.shape(rect.3);
    let mut rects = crate::platform::shape_rects(rect.2, rect.3, radius, corners, 0);
    if composited {
        for r in rects.iter_mut() {
            r.x += ml_px as i16;
            r.y += mt_px as i16;
        }
        if !i.kind.takes_pointer() {
            rects.clear();
        }
        let changed = *i.input.borrow() != rects;
        if changed || !i.mapped.get() {
            *i.input.borrow_mut() = rects.clone();
            xsurface::set_shape(xid, false, &mut rects);
        }
        // What is drawn: the window, less what lies outside the tab window.
        let (cx0, cy0) = ((clip.0 - x).max(0), (clip.1 - y).max(0));
        let (cx1, cy1) = ((clip.0 + clip.2 - x).min(w), (clip.1 + clip.3 - y).min(h));
        let mut visible = vec![x11_dl::xlib::XRectangle {
            x: cx0 as i16,
            y: cy0 as i16,
            width: (cx1 - cx0).max(1) as u16,
            height: (cy1 - cy0).max(1) as u16,
        }];
        if *i.last_bounding.borrow() != visible || !i.mapped.get() {
            *i.last_bounding.borrow_mut() = visible.clone();
            xsurface::set_shape(xid, true, &mut visible);
        }
    } else if *i.last_bounding.borrow() != rects || !i.mapped.get() {
        *i.last_bounding.borrow_mut() = rects.clone();
        xsurface::set_shape(xid, true, &mut rects);
        if !i.kind.takes_pointer() {
            xsurface::set_shape(xid, false, &mut []);
        }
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
            "(()=>{{const r=document.documentElement;r.classList.toggle('glass',{composited});const s=r.style;s.setProperty('--pm-l','{ml}px');s.setProperty('--pm-t','{mt}px');s.setProperty('--pm-r','{mr}px');s.setProperty('--pm-b','{mb}px')}})()"
        );
        if let Some(frame) = i.browser.borrow().as_ref().and_then(|b| b.main_frame()) {
            frame.execute_java_script(Some(&CefString::from(code.as_str())), None, 0);
        }
    }
    true
}

fn map_now(i: &Rc<Inner>) {
    if i.xid.get() != 0 && !i.mapped.get() {
        xsurface::map(i.xid.get());
        i.mapped.set(true);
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

pub fn hide(kind: Kind) {
    let Some(i) = inner(kind) else { return };
    i.shown.set(false);
    i.generation.set(i.generation.get().wrapping_add(1));
    if i.mapped.get() {
        xsurface::unmap(i.xid.get());
        i.mapped.set(false);
    }
    // A hidden page stops drawing: nothing runs while no panel is on screen.
    if let Some(host) = i.browser.borrow().as_ref().and_then(|b| b.host()) {
        host.was_hidden(1);
    }
}

/// The panel's rectangle (without the shadow margin) while it is shown.
pub fn rect(kind: Kind) -> Option<(i32, i32, i32, i32)> {
    inner(kind).filter(|i| i.shown.get()).map(|i| i.rect.get())
}

pub fn raise(kind: Kind) {
    if let Some(i) = inner(kind) {
        if i.mapped.get() {
            xsurface::raise(i.xid.get());
        }
    }
}

/// The shown tab window changed: panels stack with the new one.
pub fn set_parent(parent: u64) {
    PANELS.with(|p| {
        for i in p.borrow().iter() {
            i.parent.set(parent);
            if i.xid.get() != 0 && parent != 0 {
                xsurface::set_transient(i.xid.get(), parent);
            }
        }
    });
}

/// Close the browsers and windows (at quit).
pub fn close_all() {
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

/// The pointer did something in one of the windows (called on the UI thread).
pub fn x_event(ev: Ev) {
    if corner_event(&ev) {
        return;
    }
    let xid = match ev {
        Ev::Button { xid, .. }
        | Ev::Motion { xid, .. }
        | Ev::Crossing { xid, .. }
        | Ev::Expose { xid }
        | Ev::Reparent { xid } => xid,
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
        Ev::Expose { .. } => host.invalidate(PaintElementType::VIEW),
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
        fn context_menu_handler(&self) -> Option<ContextMenuHandler> { Some(PanelNoMenu::new()) }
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

        fn on_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            dirty_rects: Option<&[Rect]>,
            buffer: *const u8,
            width: i32,
            height: i32,
        ) {
            if type_ != PaintElementType::VIEW || buffer.is_null() {
                return;
            }
            let Some(i) = inner(self.kind) else { return };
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
            let rects: Vec<(i32, i32, i32, i32)> = match dirty_rects {
                Some(r) if !r.is_empty() => r.iter().map(|r| (r.x, r.y, r.width, r.height)).collect(),
                _ => vec![(0, 0, width, height)],
            };
            // The surface colour: what the overlay windows have always been without a compositor.
            let backdrop = crate::views::surface_color() & 0x00ff_ffff;
            xsurface::put(i.xid.get(), i.composited.get(), backdrop, frame, width, height, &rects);
            if debug() {
                if let Some(t) = i.shown_at.get() {
                    eprintln!(
                        "[panel] {} paint at {} ms, blit {} us",
                        self.kind.name(),
                        t.elapsed().as_millis(),
                        started.elapsed().as_micros()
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
        fn on_cursor_change(
            &self,
            _browser: Option<&mut Browser>,
            _cursor: std::os::raw::c_ulong,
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

/// The four corners of the page card (Zen layout): each is a small window of Rimba's own that
/// draws the part of the corner square outside the card's rounded arc in the window colour, so
/// the page looks rounded. Composited: anti-aliased (32-bit, alpha at the arc's edge). Not
/// composited: cut to the arc with a 1-bit shape, stepped. They never take the pointer.
struct Corners {
    xids: [u64; 4],
    composited: bool,
    mapped: bool,
    rect: (i32, i32, i32, i32),
    color: u32,
}

thread_local! {
    static CORNERS: RefCell<Corners> = const { RefCell::new(Corners {
        xids: [0; 4],
        composited: false,
        mapped: false,
        rect: (0, 0, 0, 0),
        color: 0,
    }) };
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

/// Draw the pieces in the window colour `color` (0xAARRGGBB).
fn draw_corners(c: &Corners) {
    let r = crate::views::CARD_RADIUS;
    let (cr, cg, cb) = (
        (c.color >> 16 & 0xff) as f32,
        (c.color >> 8 & 0xff) as f32,
        (c.color & 0xff) as f32,
    );
    for (k, xid) in c.xids.iter().enumerate() {
        if *xid == 0 {
            continue;
        }
        let mut frame = Vec::with_capacity((r * r * 4) as usize);
        for y in 0..r {
            for x in 0..r {
                let a = outside(r, k, x, y);
                // Premultiplied BGRA, as the compositor wants an ARGB window.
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
            c.composited,
            c.color & 0x00ff_ffff,
            &frame,
            r,
            r,
            &[(0, 0, r, r)],
        );
    }
}

/// The 1-bit shape of piece `corner`: the pixels outside the arc, one run per row.
fn corner_shape(r: i32, corner: usize) -> Vec<x11_dl::xlib::XRectangle> {
    let mut rects = Vec::new();
    for y in 0..r {
        let n = (0..r).filter(|x| outside(r, corner, *x, y) >= 0.5).count() as i32;
        if n == 0 {
            continue;
        }
        let x0 = if corner == 0 || corner == 3 { 0 } else { r - n };
        rects.push(x11_dl::xlib::XRectangle {
            x: x0 as i16,
            y: y as i16,
            width: n as u16,
            height: 1,
        });
    }
    if rects.is_empty() {
        rects.push(x11_dl::xlib::XRectangle {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        });
    }
    rects
}

/// Show the corners of the page card `rect` (screen pixels) over the tab window `parent`, in
/// the window colour `color`; `hide_corners` removes them.
pub fn show_corners(rect: (i32, i32, i32, i32), parent: u64, color: u32) {
    if !xsurface::open() {
        return;
    }
    let composited = xsurface::composited();
    let r = crate::views::CARD_RADIUS;
    CORNERS.with(|c| {
        let mut c = c.borrow_mut();
        if c.xids[0] != 0 && c.composited != composited {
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
        let moved = c.rect != rect || c.color != color;
        for k in 0..4 {
            if c.xids[k] == 0 {
                let spec = xsurface::Spec {
                    title: "Rimba card corner",
                    parent,
                    composited,
                    x: at[k].0,
                    y: at[k].1,
                    w: r,
                    h: r,
                    focusable: false,
                    override_redirect: false,
                };
                if let Some(x) = xsurface::create(&spec) {
                    c.xids[k] = x;
                    // What is drawn (not composited) and what takes the pointer (nothing).
                    if !composited {
                        xsurface::set_shape(x, true, &mut corner_shape(r, k));
                    }
                    xsurface::set_shape(x, false, &mut []);
                }
            } else if moved {
                xsurface::place(c.xids[k], at[k].0, at[k].1, r, r, !c.mapped);
            }
            if c.xids[k] != 0 && !fresh {
                xsurface::set_transient(c.xids[k], parent);
            }
        }
        c.composited = composited;
        c.rect = rect;
        c.color = color;
        if fresh || moved {
            draw_corners(&c);
        }
        if !c.mapped {
            for x in c.xids {
                if x != 0 {
                    xsurface::map(x);
                }
            }
            c.mapped = true;
            draw_corners(&c);
        }
    });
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

/// Above every other window of Rimba (the Box covers the card, corners included).
pub fn raise_corners() {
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
    CORNERS.with(|c| {
        let c = c.borrow();
        if !c.xids.contains(&xid) || xid == 0 {
            return false;
        }
        match ev {
            Ev::Expose { .. } => draw_corners(&c),
            _ => xsurface::set_shape(xid, false, &mut []),
        }
        true
    })
}
