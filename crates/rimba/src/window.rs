//! The windows: one frameless Chrome-style window per tab, the overlay windows (sidebar,
//! drop zone, command bar) that follow the active tab window, and popup windows.
//!
//! Why a window per tab: a Chrome-style `BrowserView` is welded to its own Chrome browser
//! window, and moving one between windows (or leaving it detached) crashes Chromium (spike
//! rounds 1 and 2 in 03-impl.md). So a tab's page is created in its own window and never
//! moved; a switch shows that window at the active window's geometry and withdraws the old one.

use cef::*;
use std::cell::RefCell;

use crate::views;

wrap_window_delegate! {
    struct TabWindowDelegate {
        view: RefCell<Option<BrowserView>>,
        tab: u32,
        show: bool,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 1280, height: 800 }
        }
        fn minimum_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 640, height: 480 }
        }
        // CEF puts the theme's own background back on every theme change (the page's browser
        // joining the window applies the Chrome theme; a dark desktop gives #1f1f1f): the margins
        // around the page card are the surface colour again right after.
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
            let settings = BoxLayoutSettings {
                horizontal: 1,
                cross_axis_alignment: AxisAlignment::STRETCH,
                ..Default::default()
            };
            let layout = window.set_to_box_layout(Some(&settings));
            if let Some(page) = self.view.borrow().as_ref() {
                let mut view = View::from(page);
                window.add_child_view(Some(&mut view));
                if let Some(layout) = &layout {
                    layout.set_flex_for_view(Some(&mut view), 1);
                }
            }
            // The window colour: the margins around the page card (pinned) are this colour.
            window.set_background_color(views::surface_color());
            window.set_title(Some(&CefString::from("Rimba")));
            // Left out of the taskbar and pager until it is the active window.
            crate::platform::set_skip_taskbar(window, true);
            crate::platform::install_resize_edges(window);
            crate::platform::no_background(window);
            let page = self.view.borrow().clone();
            crate::tabs::on_window_created(self.tab, window.clone(), page, self.show);
        }

        fn on_window_bounds_changed(&self, window: Option<&mut Window>, _bounds: Option<&Rect>) {
            if let Some(w) = window {
                if crate::tabs::is_active_window(w) {
                    views::layout();
                    crate::platform::update_resize_edges(w);
                }
            }
        }

        fn on_window_activation_changed(&self, _window: Option<&mut Window>, _active: i32) {
            views::activation_changed();
        }

        fn on_window_destroyed(&self, window: Option<&mut Window>) {
            if let Some(w) = window {
                crate::platform::forget_window(w.window_handle());
            }
            *self.view.borrow_mut() = None;
            crate::tabs::on_window_destroyed(self.tab);
        }

        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            // A tab closed from Rimba closes plainly. Otherwise CEF tells who asked: a page's own
            // window.close() is a mandatory close, the window manager's request is cancelable
            // and quits (save the session, close every other window).
            let host = self.view.borrow().as_ref().and_then(|p| p.browser()).and_then(|b| b.host());
            let page_initiated = host.as_ref().is_some_and(|h| h.is_ready_to_be_closed() == 1);
            crate::tabs::on_close_request(self.tab, page_initiated);
            host.map(|h| h.try_close_browser()).unwrap_or(1)
        }

        fn is_frameless(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_resize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::CHROME }
    }
}

/// Create a tab's window with its page in it. `show` makes it the active, visible window.
pub fn create_tab_window(tab: u32, url: &str, show: bool) {
    let view = views::create_page_view(url, tab);
    let mut delegate = TabWindowDelegate::new(RefCell::new(view), tab, show);
    window_create_top_level(Some(&mut delegate));
}

wrap_window_delegate! {
    struct EmptyWindowDelegate {
        _unused: (),
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 1280, height: 800 }
        }
        fn minimum_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 640, height: 480 }
        }
        // The theme's background replaces ours at a theme change: put the desk colour back.
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(v) = view {
                v.set_background_color(views::desk_color());
            }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            window.set_to_fill_layout();
            window.set_background_color(views::desk_color());
            crate::platform::set_skip_taskbar(window, true);
            crate::platform::install_resize_edges(window);
            crate::tabs::on_empty_window_created(window.clone());
        }

        fn on_window_bounds_changed(&self, window: Option<&mut Window>, _bounds: Option<&Rect>) {
            if let Some(w) = window {
                if crate::tabs::is_active_window(w) {
                    views::layout();
                    crate::platform::update_resize_edges(w);
                }
            }
        }

        fn on_window_destroyed(&self, window: Option<&mut Window>) {
            if let Some(w) = window {
                crate::platform::forget_window(w.window_handle());
            }
            crate::tabs::on_empty_window_destroyed();
        }

        // No page here to catch shortcuts: the window takes the few that make sense with no
        // tab (Ctrl+T and Ctrl+L open the command bar, Ctrl+Shift+T reopens, Ctrl+S, Ctrl+Q).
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

        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            crate::tabs::on_close_request(0, false);
            1
        }

        fn is_frameless(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_resize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::CHROME }
    }
}

/// The window of the new-tab state: no page, just the desk colour.
pub fn create_empty_window() {
    let mut delegate = EmptyWindowDelegate::new(());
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
/// first (the start page) as a background tab window, so the benchmark has ten real tabs.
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

/// Restore the session, then open the overlay windows and the active tab's window.
pub fn open_main_window() {
    crate::platform::start_input_watch();
    let startup = crate::tabs::init(
        &crate::app::data_dir().join("rimba.db"),
        crate::app::start_arg(),
        crate::app::DEFAULT_URL,
    );
    crate::box_store::init();
    crate::settingsview::load();
    // The filter lists are chosen in Settings, so the engine is built once they are read.
    views::init_blocker();
    // "Start with sidebar pinned" decides; how the sidebar was left last time does not.
    let _ = startup.pinned;
    views::with_ui(|ui| ui.pinned = crate::settingsview::start_pinned());
    create_overlay_windows();
    match &startup.active {
        Some((id, url)) => {
            create_tab_window(*id, url, true);
            // The workaround is for the extension case only; without one the first navigation is fine.
            if crate::extensions::load_extension_arg().is_some() {
                let mut task = EnsureLoaded::new(*id, url.clone());
                post_delayed_task(ThreadId::UI, Some(&mut task), 2500);
            }
        }
        None => create_empty_window(),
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
