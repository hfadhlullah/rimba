//! The frameless top-level window.

use cef::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::views;

// A left spacer whose width is the pinned sidebar's width. The window lays out
// [spacer | page] in a horizontal box, so pinning pushes the page instead of covering it.
wrap_panel_delegate! {
    struct SpacerDelegate {
        width: Rc<Cell<i32>>,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: self.width.get(), height: 1 }
        }
    }

    impl PanelDelegate {}
}

wrap_window_delegate! {
    struct RimbaWindowDelegate {
        page: RefCell<Option<BrowserView>>,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 1280, height: 800 }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            let settings = BoxLayoutSettings {
                horizontal: 1,
                cross_axis_alignment: AxisAlignment::STRETCH,
                ..Default::default()
            };
            let layout = window.set_to_box_layout(Some(&settings));
            let width = Rc::new(Cell::new(0));
            let mut spacer_delegate = SpacerDelegate::new(width.clone());
            let spacer = panel_create(Some(&mut spacer_delegate));
            if let Some(spacer) = &spacer {
                window.add_child_view(Some(&mut View::from(spacer)));
            }
            if let Some(page) = self.page.borrow().as_ref() {
                let mut view = View::from(page);
                window.add_child_view(Some(&mut view));
                if let Some(layout) = &layout {
                    layout.set_flex_for_view(Some(&mut view), 1);
                }
            }
            views::with_ui(|ui| {
                ui.window = Some(window.clone());
                ui.page = self.page.borrow().clone();
                ui.spacer = spacer.map(|s| (s, width));
            });
            window.set_title(Some(&CefString::from("Rimba")));
            window.set_accelerator(views::CMD_PIN, 0x53, 0, 1, 0, 1);
            views::install_overlays(window);
            window.show();
            window.center_window(Some(&Size { width: 1280, height: 800 }));
        }

        fn on_window_bounds_changed(&self, _window: Option<&mut Window>, _bounds: Option<&Rect>) {
            views::layout();
        }

        fn on_accelerator(&self, _window: Option<&mut Window>, command_id: i32) -> i32 {
            if command_id == views::CMD_PIN {
                views::toggle_pin();
                return 1;
            }
            0
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            views::with_ui(|ui| *ui = views::Ui::default());
            *self.page.borrow_mut() = None;
            quit_message_loop();
        }

        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            match self.page.borrow().as_ref().and_then(|p| p.browser()) {
                Some(b) => b.host().map(|h| h.try_close_browser()).unwrap_or(1),
                None => 1,
            }
        }

        fn is_frameless(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_resize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::CHROME }
    }
}

wrap_task! {
    struct EnsureLoaded {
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
            views::with_page_browser(|b| {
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
/// first in its own plain window, standing in for tabs until phase 2 adds them.
fn open_bench_windows() {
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
        if let Some(view) = views::create_bench_view(url) {
            let mut delegate = PopupPageDelegate::new(RefCell::new(Some(view)), false);
            window_create_top_level(Some(&mut delegate));
        }
    }
}

/// Create the page view and the window around it.
pub fn open_main_window(url: &str) {
    open_bench_windows();
    views::init_blocker();
    let page = views::create_page_view(url);
    // The workaround is for the extension case only; without one the first navigation is fine.
    if crate::extensions::load_extension_arg().is_some() {
        let mut task = EnsureLoaded::new(url.to_string());
        post_delayed_task(ThreadId::UI, Some(&mut task), 2500);
    }
    let mut delegate = RimbaWindowDelegate::new(RefCell::new(page));
    window_create_top_level(Some(&mut delegate));
}

wrap_window_delegate! {
    struct PopupPageDelegate {
        view: RefCell<Option<BrowserView>>,
        devtools: bool,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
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
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            *self.view.borrow_mut() = None;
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
