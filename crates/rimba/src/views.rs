//! The page view, the two overlay views (sidebar, drop zone), and their geometry.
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

pub const HOTSPOT: i32 = 6;
pub const DROP_W: i32 = 240;
const DROP_MAX_H: i32 = 360;

/// Gap between a pinned sidebar and the page (DESIGN.md: sidebar + 24px gutter).
pub const PINNED_GUTTER: i32 = 24;

pub const CMD_PIN: i32 = 1001;

#[derive(Default)]
pub struct Ui {
    pub window: Option<Window>,
    pub page: Option<BrowserView>,
    pub sidebar: Option<BrowserView>,
    pub sidebar_ctl: Option<OverlayController>,
    pub drop: Option<BrowserView>,
    pub drop_ctl: Option<OverlayController>,
    pub expanded: bool,
    pub pinned: bool,
    pub drop_visible: bool,
    pub spacer: Option<(Panel, std::rc::Rc<std::cell::Cell<i32>>)>,
    pub slide: f32,
    pub anim: Option<Anim>,
    pub pointer_ts: f64,
    /// The sidebar has an input being edited: it must not collapse (`sidebar.hold`).
    pub hold: bool,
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

static BLOCKER: OnceLock<Arc<Blocker>> = OnceLock::new();

pub fn blocker() -> Option<&'static Arc<Blocker>> {
    BLOCKER.get()
}

/// Load EasyList / EasyPrivacy from `~/.local/share/rimba/filters/*.txt` (see
/// `tools/fetch-filterlists.sh`). No lists means no blocking, and a warning.
pub fn init_blocker() {
    let dir = crate::app::data_dir().join("filters");
    let mut lists = Vec::new();
    // RIMBA_NO_ADBLOCK=1 leaves the engine empty (benchmark runs without blocking).
    let skip = std::env::var_os("RIMBA_NO_ADBLOCK").is_some();
    if let (false, Ok(rd)) = (skip, std::fs::read_dir(&dir)) {
        for e in rd.flatten() {
            if e.path().extension().is_some_and(|x| x == "txt") {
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
    let _ = BLOCKER.set(Arc::new(b));
}

// ---------------------------------------------------------------- geometry

pub fn sidebar_width(window_w: i32) -> i32 {
    (window_w / 5).clamp(240, 320)
}

fn window_size(ui: &Ui) -> (i32, i32) {
    ui.window
        .as_ref()
        .map(|w| {
            let s = w.size();
            (s.width, s.height)
        })
        .unwrap_or((1280, 800))
}

/// Left edge of the sidebar overlay for a slide position (0 = hidden, 1 = shown).
/// Hidden still leaves `HOTSPOT` px of the view inside the window: the hover target.
fn sidebar_x(sw: i32, slide: f32) -> i32 {
    let hidden = -(sw - HOTSPOT);
    hidden + ((0 - hidden) as f32 * slide).round() as i32
}

/// Recompute and apply every view's bounds. Called on resize, pin and drop-zone changes.
pub fn layout() {
    let sidebar_event = with_ui(|ui| {
        let (w, h) = window_size(ui);
        let sw = sidebar_width(w);
        let pushed = if ui.pinned { sw + PINNED_GUTTER } else { 0 };
        if let Some((spacer, width)) = &ui.spacer {
            if width.get() != pushed {
                width.set(pushed);
                spacer.invalidate_layout();
                if let Some(win) = &ui.window {
                    win.layout();
                }
            }
        }
        if ui.pinned {
            ui.slide = 1.0;
        }
        if std::env::var_os("RIMBA_DEBUG").is_some() {
            let sp = ui.spacer.as_ref().map(|(s, _)| {
                (
                    s.bounds().width,
                    s.preferred_size().width,
                    s.is_visible(),
                    s.is_attached(),
                )
            });
            let pg = ui
                .page
                .as_ref()
                .map(|p| p.bounds())
                .map(|b| (b.x, b.y, b.width, b.height));
            eprintln!("[layout] pushed={pushed} spacer={sp:?} page={pg:?}");
        }
        if let Some(ctl) = &ui.sidebar_ctl {
            ctl.set_bounds(Some(&Rect {
                x: sidebar_x(sw, ui.slide),
                y: 0,
                width: sw,
                height: h,
            }));
            ctl.set_visible((ui.slide > 0.0 || ui.expanded || ui.pinned) as i32);
        }
        let zh = (h - 80).min(DROP_MAX_H);
        if let Some(ctl) = &ui.drop_ctl {
            ctl.set_bounds(Some(&Rect {
                x: w - DROP_W - 8,
                y: (h - zh) / 2,
                width: DROP_W,
                height: zh,
            }));
            ctl.set_visible(ui.drop_visible as i32);
        }
        ui.sidebar.clone().map(|v| {
            (
                v,
                format!(
                    "{{\"sidebarWidth\":{sw},\"pinned\":{},\"expanded\":{}}}",
                    ui.pinned, ui.expanded
                ),
            )
        })
    });
    if let Some((view, json)) = sidebar_event {
        emit(&view, "layout", &json);
    }
}

// ---- sidebar slide, animated here because an overlay view cannot be transparent:
// the view keeps one size and its position moves (compositor-only, no relayout).

const REVEAL_MS: f32 = 320.0;
const HIDE_MS: f32 = 240.0;

/// cubic-bezier(0.23, 1, 0.32, 1) (`--ease-out`), solved by bisection.
fn ease_out(t: f32) -> f32 {
    let (x1, y1, x2, y2) = (0.23f32, 1.0f32, 0.32f32, 1.0f32);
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
        let (w, h) = window_size(ui);
        let sw = sidebar_width(w);
        if let Some(ctl) = &ui.sidebar_ctl {
            ctl.set_bounds(Some(&Rect {
                x: sidebar_x(sw, ui.slide),
                y: 0,
                width: sw,
                height: h,
            }));
        }
        if let Some(ctl) = &ui.sidebar_ctl {
            ctl.set_visible(1);
        }
        if t >= 1.0 {
            ui.anim = None;
            if ui.slide <= 0.0 && !ui.pinned {
                if let Some(ctl) = &ui.sidebar_ctl {
                    ctl.set_visible(0);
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
pub fn set_sidebar_expanded(on: bool, pointer_ms: f64) {
    let started = with_ui(|ui| {
        if (ui.pinned || ui.hold) && !on {
            return false;
        }
        if ui.expanded == on && ui.anim.is_none() {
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
}

/// The sidebar holds itself open while one of its inputs has focus.
pub fn set_hold(on: bool) {
    with_ui(|ui| ui.hold = on);
    start_edge_poll();
}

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
        layout();
        if std::env::var_os("RIMBA_DEBUG").is_some() {
            if let Some(ctl) = with_ui(|ui| ui.drop_ctl.clone()) {
                let b = ctl.bounds();
                eprintln!(
                    "[drop] zone visible={on} ctl visible={} drawn={} bounds {},{} {}x{}",
                    ctl.is_visible(),
                    ctl.is_drawn(),
                    b.x,
                    b.y,
                    b.width,
                    b.height
                );
            }
        }
        if let Some(view) = with_ui(|ui| ui.drop.clone()) {
            emit(&view, if on { "drop.show" } else { "drop.hide" }, "{}");
        }
    }
}

pub fn sidebar_ready() {
    layout();
    start_edge_poll();
}

// The hidden sidebar shows nothing at the left edge (design rule). Its overlay is invisible
// while hidden and the pointer reaching the window's left 6 px is polled for.
wrap_task! {
    struct EdgePoll;

    impl Task {
        fn execute(&self) {
            let (state, bounds, sw) = with_ui(|ui| {
                let idle = ui.anim.is_none() && !ui.pinned;
                let state = if !idle { 0 } else if ui.expanded { 2 } else { 1 };
                let b = ui.window.as_ref().map(|w| w.bounds_in_screen());
                let sw = b.as_ref().map(|b| sidebar_width(b.width)).unwrap_or(0);
                (state, b, sw)
            });
            if state == 0 {
                OUTSIDE_POLLS.with(|c| c.set(0));
                POLLING.store(false, std::sync::atomic::Ordering::SeqCst);
                return; // restarted when the slide ends or the pin is released
            }
            if let (Some((x, y)), Some(b)) = (crate::platform::pointer_position(), bounds) {
                let in_rows = y >= b.y && y < b.y + b.height;
                if state == 1 && in_rows && x >= b.x && x < b.x + HOTSPOT {
                    set_sidebar_expanded(true, now_ms());
                    OUTSIDE_POLLS.with(|c| c.set(0));
                } else if state == 2 {
                    // Open: collapse once the pointer has been outside the panel for ~300 ms.
                    let held = with_ui(|ui| ui.hold);
                    let inside = held || (in_rows && x >= b.x && x < b.x + sw);
                    let n = OUTSIDE_POLLS.with(|c| {
                        c.set(if inside { 0 } else { c.get() + 1 });
                        c.get()
                    });
                    if n >= 10 {
                        OUTSIDE_POLLS.with(|c| c.set(0));
                        set_sidebar_expanded(false, 0.0);
                    }
                }
            }
            schedule_edge_poll();
        }
    }
}

thread_local! {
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

pub fn emit_sidebar(name: &str, json: &str) {
    if let Some(view) = with_ui(|ui| ui.sidebar.clone()) {
        emit(&view, name, json);
    }
}

pub fn with_page_browser(f: impl FnOnce(&mut Browser)) {
    let browser = with_ui(|ui| ui.page.as_ref().and_then(|p| p.browser()));
    if let Some(mut b) = browser {
        f(&mut b);
    }
}

pub fn with_window(f: impl FnOnce(&mut Window)) {
    let window = with_ui(|ui| ui.window.clone());
    if let Some(mut w) = window {
        f(&mut w);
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

pub fn navigate(url: &str) {
    with_page_browser(|b| {
        if let Some(frame) = b.main_frame() {
            frame.load_url(Some(&CefString::from(url)));
        }
    });
}

// ---------------------------------------------------------------- clients

fn is_ctrl_s(event: &KeyEvent) -> bool {
    // 0x53 = 'S'; modifier bit 4 = control.
    event.windows_key_code == 0x53 && (event.modifiers & 4) != 0
}

wrap_load_handler! {
    struct PageLoadHandler;

    impl LoadHandler {
        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            error_code: Errorcode,
            error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            let url = failed_url.map(|t| t.to_string()).unwrap_or_default();
            eprintln!("[load] error {:?} {:?} {url}", error_code, error_text.map(|t| t.to_string()));
        }

        fn on_load_start(&self, _b: Option<&mut Browser>, frame: Option<&mut Frame>, _t: TransitionType) {
            if let Some(f) = frame {
                f.execute_java_script(Some(&CefString::from(crate::drop::DRAG_SCRIPT)), None, 0);
            }
        }

        fn on_loading_state_change(
            &self,
            _browser: Option<&mut Browser>,
            is_loading: i32,
            can_go_back: i32,
            can_go_forward: i32,
        ) {
            emit_sidebar(
                "page.loading",
                &format!("{{\"loading\":{},\"back\":{},\"forward\":{}}}", is_loading == 1, can_go_back == 1, can_go_forward == 1),
            );
        }
    }
}

wrap_display_handler! {
    struct PageDisplayHandler;

    impl DisplayHandler {
        fn on_address_change(&self, _b: Option<&mut Browser>, _f: Option<&mut Frame>, url: Option<&CefString>) {
            let url = url.map(|u| u.to_string()).unwrap_or_default();
            emit_sidebar("page.url", &format!("{{\"url\":{}}}", json_str(&url)));
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: i32,
        ) -> i32 {
            // Drag start/end reported by the script injected into every page.
            match message.map(|m| m.to_string()).as_deref() {
                Some(crate::drop::MSG_DRAG_START) => { crate::drop::drag_started_in_page(); 1 }
                Some(crate::drop::MSG_DRAG_EXTERNAL) => { crate::drop::drag_external_entered_page(); 1 }
                Some(crate::drop::MSG_DRAG_END) => { crate::drop::drag_ended_in_page(); 1 }
                _ => 0,
            }
        }

        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            let title = title.map(|t| t.to_string()).unwrap_or_default();
            if let Some(view) = browser_view_get_for_browser(browser) {
                if let Some(window) = view.window() {
                    window.set_title(Some(&CefString::from(title.as_str())));
                }
            }
            emit_sidebar("page.title", &format!("{{\"title\":{}}}", json_str(&title)));
        }
    }
}

wrap_resource_request_handler! {
    struct AdblockResourceHandler;

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let (Some(request), Some(blocker)) = (request, blocker()) else {
                return ReturnValue::CONTINUE;
            };
            let rt = request.resource_type();
            let url = CefString::from(&request.url()).to_string();
            if url.starts_with("rimba:") || url.starts_with("chrome") || url.starts_with("data:") {
                return ReturnValue::CONTINUE;
            }
            let kind_name = rimba_adblock::kind_for(resource_type_name(rt));
            if kind_name == "document" {
                return ReturnValue::CONTINUE; // never block the page the user typed
            }
            let source = frame.map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default();
            if blocker.check(&url, &source, kind_name) == rimba_adblock::Decision::Block {
                let n = blocker.blocked();
                eprintln!("[adblock] blocked #{n} {kind_name} {url}");
                crate::bridge::post_ui(move || emit_sidebar("adblock.count", &format!("{{\"blocked\":{n}}}")));
                return ReturnValue::CANCEL;
            }
            ReturnValue::CONTINUE
        }
    }
}

wrap_request_handler! {
    struct PageRequestHandler;

    impl RequestHandler {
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
    struct PageLifeSpanHandler;

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: i32,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            // One page in phase 1: links that open a new window load in this one.
            eprintln!("[popup] on_before_popup target={:?}", target_url.map(|u| u.to_string()));
            if let Some(url) = target_url {
                navigate(&url.to_string());
            }
            1
        }
    }
}

wrap_keyboard_handler! {
    struct ShortcutKeyboardHandler;

    impl KeyboardHandler {
        fn on_pre_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: Option<&mut sys::XEvent>,
            is_keyboard_shortcut: Option<&mut i32>,
        ) -> i32 {
            let Some(event) = event else { return 0 };
            if event.type_ == KeyEventType::RAWKEYDOWN && is_ctrl_s(event) {
                toggle_pin();
                return 1;
            }
            let _ = is_keyboard_shortcut;
            0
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

wrap_client! {
    pub struct PageClient;

    impl Client {
        fn load_handler(&self) -> Option<LoadHandler> { Some(PageLoadHandler::new()) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(PageDisplayHandler::new()) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(PageRequestHandler::new()) }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(PageLifeSpanHandler::new()) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(ShortcutKeyboardHandler::new()) }
        fn drag_handler(&self) -> Option<DragHandler> { Some(PageDragHandler::new()) }
    }
}

wrap_client! {
    pub struct PlainClient;

    impl Client {
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(ShortcutKeyboardHandler::new()) }
    }
}

wrap_client! {
    pub struct BenchClient;

    impl Client {
        fn request_handler(&self) -> Option<RequestHandler> { Some(PageRequestHandler::new()) }
    }
}

/// A Chrome-style view with ad blocking only: the extra pages of a benchmark run.
pub fn create_bench_view(url: &str) -> Option<BrowserView> {
    let mut client = BenchClient::new();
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
    pub struct OverlayClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(OverlayLifeSpanHandler::new()) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(ShortcutKeyboardHandler::new()) }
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

pub fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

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

pub fn create_page_view(url: &str) -> Option<BrowserView> {
    let mut client = PageClient::new();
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

/// A Chrome-style view that does not report to the sidebar (the extension popup).
pub fn create_plain_view(url: &str) -> Option<BrowserView> {
    let mut client = PlainClient::new();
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

fn create_overlay_view(route: &str) -> Option<BrowserView> {
    // Chrome style allows one BrowserView per window (the page); overlays use Alloy style.
    let mut client = OverlayClient::new();
    let mut delegate = ChromeBrowserViewDelegate::new(RuntimeStyle::ALLOY);
    let settings = BrowserSettings {
        background_color: 0x0000_0000, // fully transparent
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

/// Add the sidebar and drop-zone overlays to the window.
pub fn install_overlays(window: &mut Window) {
    for route in ["sidebar", "dropzone"] {
        let Some(mut view) = create_overlay_view(route) else {
            continue;
        };
        let mut as_view = View::from(&view);
        as_view.set_background_color(0);
        let ctl = window.add_overlay_view(Some(&mut as_view), DockingMode::CUSTOM, 1);
        with_ui(|ui| {
            if route == "sidebar" {
                ui.sidebar = Some(view.clone());
                ui.sidebar_ctl = ctl;
            } else {
                ui.drop = Some(view.clone());
                ui.drop_ctl = ctl;
            }
        });
        let _ = &mut view;
    }
    layout();
}
