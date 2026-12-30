//! The windows: Rimba's one window, with the window manager's frame, that holds every tab's page
//! and the panels (sidebar, command bar, Settings, Box) as child windows; the overlay windows of
//! the old `RIMBA_PANELS=views` fallback; and popup windows.
//!
//! Why the pages are native child windows: a CEF Views window holds at most one Chrome-style
//! `BrowserView` ("Cannot add multiple Chrome style BrowserViews"), and moving one between
//! windows crashed Chromium (phase 2, spike rounds 1 and 2), so phase 2 gave every tab its own
//! window and a switch showed one and hid the other, which a window manager animates (KWin's
//! open/close effect on every switch). A Chrome-style browser can also be made with a window of
//! the application's as its parent (`WindowInfo::set_as_child`): each tab's page is such a child
//! of this window, a switch maps one child and unmaps the other, and the window manager sees
//! nothing. The spike of kaizen run 2026-11-27-one-window checked switching, closing (one page's
//! close never closes the window), typing, popups, fullscreen, drops and throttling of hidden
//! pages (an unmapped page reports `hidden` and is throttled).

use cef::*;
use std::cell::RefCell;

use crate::platform::WindowId;
use crate::views;

// A Rimba window: `id` 0 is the first, the others are opened by Ctrl+N, a tab torn out or the
// last session (run 2026-12-11-tab-tearout-split). `at` is where it goes (a point, with width 0,
// for a torn-out tab; a whole rectangle for a restored one), `max` maximised.
wrap_window_delegate! {
    struct MainWindowDelegate {
        id: u32,
        at: Option<Rect>,
        max: bool,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 1280, height: 800 }
        }
        fn minimum_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 640, height: 480 }
        }
        // CEF puts the theme's own background back on every theme change (a dark desktop gives
        // #1f1f1f): the margins around the page card are the surface colour again right after.
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(v) = view {
                v.set_background_color(views::surface_color());
            }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_theme_colors_changed(&self, window: Option<&mut Window>, _chrome_theme: i32) {
            if let Some(w) = window {
                w.set_background_color(views::surface_color());
            }
        }

        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            window.set_to_fill_layout();
            // The window colour: the margins around the page card (pinned) are this colour.
            window.set_background_color(views::surface_color());
            window.set_title(Some(&CefString::from("Rimba")));
            if self.id != 0 {
                place_new(window, self.at.clone());
                if self.max {
                    window.maximize();
                }
                window.show();
                crate::tabs::on_window_created(self.id, window.clone());
                return;
            }
            // On the screen the pointer is on (where the person launched it from), not the
            // screen the new window happens to overlap: CEF's `center_window` centres it on the
            // display holding its initial bounds, (0, 0), whatever screen that is.
            // The last session had several windows: the first comes back where it was.
            if let Some((r, max)) = crate::tabs::take_restore_main() {
                place_new(window, Some(r));
                if max {
                    window.maximize();
                }
                window.show();
                crate::tabs::on_main_window_created(window.clone());
                return;
            }
            let size = Size { width: 1280, height: 800 };
            let screen = crate::platform::pointer_position().and_then(|(x, y)| {
                display_get_nearest_point(Some(&Point { x, y }), 1)
            });
            match screen {
                Some(d) => {
                    let a = d.work_area();
                    let (w, h) = (size.width.min(a.width), size.height.min(a.height));
                    window.set_bounds(Some(&Rect {
                        x: a.x + (a.width - w) / 2,
                        y: a.y + (a.height - h) / 2,
                        width: w,
                        height: h,
                    }));
                }
                None => window.center_window(Some(&size)),
            }
            window.show();
            crate::tabs::on_main_window_created(window.clone());
        }

        fn on_window_bounds_changed(&self, _window: Option<&mut Window>, _bounds: Option<&Rect>) {
            // Windows calls this from inside anything that moves the window, perhaps while the
            // interface's state is borrowed; there `platform::watch_window` has the layout follow.
            if cfg!(windows) {
                return;
            }
            // Only the active window holds the panels and a layout; another lays out when it is.
            if views::active_window() == self.id {
                views::layout();
            }
            // Where each window is goes with the session (saved at most every 500 ms).
            if views::window_ids().len() > 1 {
                crate::tabs::mark_dirty();
            }
        }

        fn on_window_activation_changed(&self, _window: Option<&mut Window>, active: i32) {
            if std::env::var_os("RIMBA_DEBUG").is_some() {
                eprintln!("[window] CEF: window {} activation {active}", self.id);
            }
            let id = self.id;
            let told = move || {
                if active == 1 {
                    crate::tabs::on_cef_activation(id);
                }
                views::activation_changed();
                // The window manager gives the keyboard to the window; the page is a child of it.
                if active == 1 {
                    crate::tabs::refocus();
                }
            };
            // Later on Windows, for the reason above.
            if cfg!(windows) {
                crate::bridge::post_ui(told);
            } else {
                told();
            }
        }

        fn on_window_destroyed(&self, window: Option<&mut Window>) {
            if let Some(w) = window {
                crate::platform::forget_window(w.xid());
            }
            crate::tabs::on_window_destroyed(self.id);
        }

        // Only the window manager (the title bar's close button, Alt+F4, the taskbar) and Rimba's
        // own quit close the window: both quit. The pages close first (their unload handlers
        // run); the window closes once they have.
        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            crate::tabs::on_window_close_request_for(self.id) as i32
        }

        // With no page shown nothing else catches shortcuts: the window takes the few that make
        // sense with no tab (Ctrl+T and Ctrl+L open the command bar, Ctrl+Shift+T reopens,
        // Ctrl+S, Ctrl+Q).
        fn on_key_event(&self, _window: Option<&mut Window>, event: Option<&KeyEvent>) -> i32 {
            let Some(event) = event else { return 0 };
            if event.type_ != KeyEventType::RAWKEYDOWN {
                return 0;
            }
            use crate::tabs::Action;
            match crate::tabs::action_for_key(event) {
                Some(a @ (Action::NewTab | Action::NewWindow | Action::EditAddress | Action::Reopen | Action::Pin | Action::Settings | Action::Quit)) => {
                    crate::bridge::post_ui(move || crate::tabs::dispatch(a));
                    1
                }
                _ => 0,
            }
        }

        fn is_frameless(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_resize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::CHROME }
    }
}

/// Create Rimba's window (once); the first page is made in it when it exists.
fn create_main_window() {
    let mut delegate = MainWindowDelegate::new(0, None, false);
    window_create_top_level(Some(&mut delegate));
}

/// Open window `id` (not the first): at `at` (see `MainWindowDelegate`), maximised or not.
pub fn open_window(id: u32, at: Option<Rect>, max: bool) {
    let mut delegate = MainWindowDelegate::new(id, at, max);
    window_create_top_level(Some(&mut delegate));
}

/// A new window's place: a restored one where it was (kept on a screen), a torn-out tab's with
/// its top left a little up-left of the point it was let go at (so the tab lands under the
/// pointer), 1000 x 700 and inside that screen's work area; else beside the active window.
fn place_new(window: &Window, at: Option<Rect>) {
    let (px, py) = match &at {
        Some(r) => (r.x, r.y),
        None => {
            let b = views::window_rect();
            (b.x + 48, b.y + 48)
        }
    };
    let Some(d) = display_get_nearest_point(Some(&Point { x: px, y: py }), 1) else {
        window.center_window(Some(&Size {
            width: 1000,
            height: 700,
        }));
        return;
    };
    let a = d.work_area();
    let (w, h) = match &at {
        Some(r) if r.width > 0 => (r.width.min(a.width), r.height.min(a.height)),
        _ => (1000.min(a.width), 700.min(a.height)),
    };
    let (x, y) = match &at {
        Some(r) if r.width > 0 => (r.x, r.y),
        Some(r) => (r.x - 140, r.y - 24),
        None => (px, py),
    };
    window.set_bounds(Some(&Rect {
        x: x.clamp(a.x, a.x + a.width - w),
        y: y.clamp(a.y, a.y + a.height - h),
        width: w,
        height: h,
    }));
}

wrap_window_delegate! {
    struct OverlayWindowDelegate {
        view: RefCell<Option<BrowserView>>,
        kind: views::Overlay,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            match self.kind {
                views::Overlay::Sidebar => Size { width: 280, height: 800 },
                views::Overlay::Drop => Size { width: views::DROP_W, height: 360 },
                views::Overlay::Cmd => Size { width: 640, height: 120 },
                views::Overlay::Toast => Size { width: 380, height: 48 },
                views::Overlay::Hint => Size { width: views::HINT_W, height: views::HINT_H },
                views::Overlay::Box | views::Overlay::Settings => Size { width: 1280, height: 800 },
                views::Overlay::Flyer => Size { width: 240, height: 40 },
            }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            window.set_to_fill_layout();
            if let Some(v) = self.view.borrow().as_ref() {
                window.add_child_view(Some(&mut View::from(v)));
            }
            window.set_title(Some(&CefString::from(match self.kind {
                views::Overlay::Sidebar => "Rimba sidebar",
                views::Overlay::Drop => "Rimba drop zone",
                views::Overlay::Cmd => "Rimba command bar",
                views::Overlay::Toast => "Rimba toast",
                views::Overlay::Hint => "Rimba hint",
                views::Overlay::Box => "Rimba Box",
                views::Overlay::Settings => "Rimba Settings",
                views::Overlay::Flyer => "Rimba flyer",
            })));
            // Never listed: not in the taskbar, not in the pager.
            crate::platform::set_skip_taskbar(window, true);
            let view = self.view.borrow().clone();
            views::overlay_window_ready(self.kind, window.clone(), view);
            // Hidden until the pointer reaches the active window's left edge, or pinned.
        }

        fn on_window_activation_changed(&self, _window: Option<&mut Window>, _active: i32) {
            views::activation_changed();
        }

        fn on_window_destroyed(&self, window: Option<&mut Window>) {
            if let Some(w) = window {
                crate::platform::forget_window(w.xid());
            }
            *self.view.borrow_mut() = None;
        }

        fn is_frameless(&self, _window: Option<&mut Window>) -> i32 { 1 }
        // Rust sets the size (a wipe-in slide for the sidebar); a window that cannot resize
        // ignores set_bounds. There is no frame to grab, so the user cannot resize it anyway.
        fn can_resize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::CHROME }
    }
}

/// Register the panels (not shown). Only the sidebar, command bar and toast make their page now;
/// the others make it the first time they are shown (`panel::create`).
pub fn create_overlay_windows() {
    for kind in [
        views::Overlay::Sidebar,
        views::Overlay::Drop,
        views::Overlay::Cmd,
        views::Overlay::Toast,
        views::Overlay::Hint,
        views::Overlay::Box,
        views::Overlay::Settings,
        views::Overlay::Flyer,
    ] {
        // Drawn off-screen into a window of Rimba's own (see panel.rs).
        if let Some(k) = kind.panel() {
            if crate::panel::enabled(k) {
                crate::panel::create(k);
                continue;
            }
        }
        let Some(view) = views::create_overlay_view(kind) else {
            continue;
        };
        let mut d = OverlayWindowDelegate::new(RefCell::new(Some(view)), kind);
        window_create_top_level(Some(&mut d));
    }
    // The page's right-click menu exists only as a panel.
    crate::panel::create(crate::panel::Kind::Menu);
    crate::panel::create(crate::panel::Kind::Switcher);
}

/// Benchmark support: `--bench-sites=<file>` (one URL per line) opens every site after the
/// first (the start page) as a background tab, so the benchmark has ten real tabs.
fn open_bench_tabs() {
    let Some(cl) = command_line_get_global() else {
        return;
    };
    let path = CefString::from(&cl.switch_value(Some(&CefString::from("bench-sites")))).to_string();
    if path.is_empty() {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    for url in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .skip(1)
    {
        crate::tabs::open(url, false, None);
    }
}

/// Restore the session, then open the overlay windows and Rimba's window (the active tab's page
/// is made in it, `tabs::on_main_window_created`).
pub fn open_main_window() {
    crate::platform::start_input_watch();
    let startup = crate::tabs::init(
        &crate::app::data_dir().join("rimba.db"),
        crate::app::start_arg(),
        crate::app::default_url(),
    );
    crate::box_store::init();
    crate::settingsview::load();
    // Rimba Vault Local: its server runs while Rimba does.
    if crate::settingsview::vault_local() {
        crate::vault_server::start();
        crate::vault_server::remind_backup();
    }
    // Pages follow Rimba's theme from the first one on.
    crate::settingsview::apply_web_theme();
    // The filter lists are chosen in Settings, so the engine is built once they are read.
    views::init_blocker();
    // "Start with sidebar pinned" decides; how the sidebar was left last time does not.
    let _ = startup.pinned;
    views::with_ui(|ui| ui.pinned = crate::settingsview::start_pinned());
    create_overlay_windows();
    create_main_window();
}

/// The window exists and its first page is on its way: the benchmark's tabs.
pub fn first_page() {
    open_bench_tabs();
}

thread_local! {
    /// Size a page asked for with `window.open(url, name, "width=..,height=..")`.
    static POPUP_SIZE: std::cell::Cell<(i32, i32)> = const { std::cell::Cell::new((0, 0)) };
}

pub fn remember_popup_size(width: i32, height: i32) {
    POPUP_SIZE.with(|s| s.set((width, height)));
}

wrap_window_delegate! {
    struct PopupPageDelegate {
        view: RefCell<Option<BrowserView>>,
        devtools: bool,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            let (w, h) = POPUP_SIZE.with(|s| s.replace((0, 0)));
            if w >= 200 && h >= 150 {
                return Size { width: w.min(1600), height: h.min(1200) };
            }
            Size { width: if self.devtools { 1000 } else { 900 }, height: 700 }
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
            crate::platform::set_window_icon(window);
            window.show();
            crate::tabs::on_popup_created(window.clone());
        }

        fn on_window_destroyed(&self, window: Option<&mut Window>) {
            *self.view.borrow_mut() = None;
            if let Some(w) = window {
                crate::tabs::on_popup_destroyed(w);
            }
        }

        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            match self.view.borrow().as_ref().and_then(|v| v.browser()) {
                Some(b) => b.host().map(|h| h.try_close_browser()).unwrap_or(1),
                None => 1,
            }
        }

        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::CHROME }
    }
}

/// A page the Chrome runtime opened on its own, shown in a plain window (with the window
/// manager's frame, since the sidebar's controls belong to the main window only).
pub fn open_popup_window(view: Option<BrowserView>, devtools: bool) {
    let mut delegate = PopupPageDelegate::new(RefCell::new(view), devtools);
    window_create_top_level(Some(&mut delegate));
}
