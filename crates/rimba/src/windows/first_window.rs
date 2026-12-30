//! The Windows port's first step: one ordinary window with one web page in it, and none of
//! Rimba's interface (its panels and child pages are not ported, see `xsurface.rs` here).
//! `RIMBA_FULL=1` starts the real interface instead, for work on the next step.

use cef::*;
use std::cell::{Cell, RefCell};

thread_local! {
    /// Browsers alive (the page and any popup it opened): the last one's end quits.
    static OPEN: Cell<u32> = const { Cell::new(0) };
}

/// The real interface was asked for.
pub fn full() -> bool {
    std::env::var_os("RIMBA_FULL").is_some()
}

/// Open the window: the address on the command line, `RIMBA_START_URL`, or example.com.
pub fn open() {
    let url = crate::app::start_arg()
        .or_else(crate::app::default_url)
        .unwrap_or_else(|| "https://example.com/".to_string());
    eprintln!("[windows] one window, one page");
    let mut client = FirstClient::new();
    let view = browser_view_create(
        Some(&mut client),
        Some(&CefString::from(url.as_str())),
        Some(&BrowserSettings::default()),
        None,
        None,
        // No delegate: Chrome style, no toolbar, and CEF hosts the popups (Rimba's own delegate
        // would hand them to the tabs, which are not started here).
        None,
    );
    if view.is_none() {
        eprintln!("[windows] the page's view was not made");
        quit_message_loop();
        return;
    }
    let mut delegate = FirstWindowDelegate::new(RefCell::new(view));
    window_create_top_level(Some(&mut delegate));
}

wrap_client! {
    struct FirstClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(FirstLife::new())
        }
    }
}

wrap_life_span_handler! {
    struct FirstLife;

    impl LifeSpanHandler {
        fn on_after_created(&self, _browser: Option<&mut Browser>) {
            OPEN.with(|n| n.set(n.get() + 1));
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            let left = OPEN.with(|n| {
                n.set(n.get().saturating_sub(1));
                n.get()
            });
            if left == 0 {
                quit_message_loop();
            }
        }
    }
}

wrap_window_delegate! {
    struct FirstWindowDelegate {
        view: RefCell<Option<BrowserView>>,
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
            window.set_to_fill_layout();
            if let Some(view) = self.view.borrow().as_ref() {
                window.add_child_view(Some(&mut View::from(view)));
            }
            window.set_title(Some(&CefString::from("Rimba")));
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

        fn can_resize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::CHROME }
    }
}
