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

use crate::views;

wrap_window_delegate! {
    struct MainWindowDelegate {
        _unused: (),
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
            window.center_window(Some(&Size { width: 1280, height: 800 }));
            window.show();
            crate::tabs::on_main_window_created(window.clone());
        }

        fn on_window_bounds_changed(&self, _window: Option<&mut Window>, _bounds: Option<&Rect>) {
            views::layout();
        }

        fn on_window_activation_changed(&self, _window: Option<&mut Window>, active: i32) {
            views::activation_changed();
            // The window manager gives the keyboard to the window; the page is a child of it.
            if active == 1 {
                crate::tabs::refocus();
            }
        }

        fn on_window_destroyed(&self, window: Option<&mut Window>) {
            if let Some(w) = window {
                crate::platform::forget_window(w.window_handle());
            }
            crate::tabs::on_main_window_destroyed();
        }

        // Only the window manager (the title bar's close button, Alt+F4, the taskbar) and Rimba's
        // own quit close the window: both quit. The pages close first (their unload handlers
        // run); the window closes once they have.
        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            crate::tabs::on_window_close_request() as i32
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
                Some(a @ (Action::NewTab | Action::EditAddress | Action::Reopen | Action::Pin | Action::Settings | Action::Quit)) => {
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
    let mut delegate = MainWindowDelegate::new(());
    window_create_top_level(Some(&mut delegate));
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
                crate::platform::forget_window(w.window_handle());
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

/// Create the sidebar, drop-zone, command-bar, toast, hint and Box windows (not shown).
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
}

wrap_task! {
    struct EnsureLoaded {
        tab: u32,
        url: String,
    }

    impl Task {
        fn execute(&self) {
            // Workaround: with an extension loaded at startup the page view's first
            // navigation stays pending (blank page; Chromium reports it loading and hands the request
            // on, but it never reaches the network) until something else navigates. Load it again
            // once the extension system has settled. Nothing in CEF tells this apart from a page
            // whose server is slow to answer, so such a page is requested twice; only with an
            // extension installed (see `open_main_window`).
            crate::tabs::with_tab_browser(self.tab, |b| {
                let current = b.main_frame().map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default();
                if current.is_empty() || current == "about:blank" {
                    eprintln!("[window] first navigation did not start; loading {}", self.url);
                    if let Some(f) = b.main_frame() {
                        f.load_url(Some(&CefString::from(self.url.as_str())));
                    }
                }
            });
        }
    }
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

/// The window exists: the first page (the active tab), then the benchmark's tabs.
pub fn first_page(active: Option<(u32, String)>) {
    if let Some((id, url)) = &active {
        // The workaround is for the extension case only; without one the first navigation is fine.
        if crate::extensions::load_extension_arg().is_some() {
            let mut task = EnsureLoaded::new(*id, url.clone());
            post_delayed_task(ThreadId::UI, Some(&mut task), 2500);
        }
    }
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
