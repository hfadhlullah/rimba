//! The contract between the Svelte interface and Rust.
//!
//! Only Rimba's own views (sidebar, drop zone) may call it: the scheme handler refuses
//! any other browser (see `scheme.rs`).
//!
//! Interface to Rust: `fetch("rimba://ui/_bridge/<cmd>?<query>", { method: "POST" })`.
//! The scheme handler runs on a CEF IO thread, so the command is posted to the UI thread
//! before it touches any view.
//!
//! Rust to interface: `window.rimba.emit(name, data)` run in the target view's main frame
//! (see `views::emit`).
//!
//! Commands (query values are percent-encoded):
//!   nav.back | nav.forward | nav.reload | nav.stop | nav.go?url=
//!   window.min | window.max | window.close | window.drag | window.dragmove | window.dragend (?x=&y= screen coordinates of the pointer)
//!   sidebar.expand?ts=<epoch ms of the pointer event> | sidebar.collapse | sidebar.pin?on=0|1 | sidebar.hold?on=0|1 | sidebar.ready
//!   drop.item?kind=&data= | drop.hide | drop.ready
//!   ext.popup | log?msg=
//! Events: page.url, page.title, page.loading, layout, pin, drop.show, drop.hide, toast,
//!   adblock.count.

use cef::*;
use std::sync::{Arc, Mutex};

wrap_task! {
    struct UiTask {
        job: Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>,
    }

    impl Task {
        fn execute(&self) {
            if let Some(job) = self.job.lock().unwrap().take() {
                job();
            }
        }
    }
}

/// Run `job` on the CEF UI thread.
pub fn post_ui(job: impl FnOnce() + Send + 'static) {
    let mut task = UiTask::new(Arc::new(Mutex::new(Some(Box::new(job)))));
    post_task(ThreadId::UI, Some(&mut task));
}

/// Run `job` on the CEF UI thread after `delay_ms`.
pub fn post_ui_delayed(delay_ms: i64, job: impl FnOnce() + Send + 'static) {
    let mut task = UiTask::new(Arc::new(Mutex::new(Some(Box::new(job)))));
    post_delayed_task(ThreadId::UI, Some(&mut task), delay_ms);
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => match u8::from_str_radix(&s[i + 1..i + 3], 16) {
                Ok(v) => {
                    out.push(v);
                    i += 2;
                }
                Err(_) => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| decode(v))
    })
}

/// Entry from the scheme handler (any thread).
pub fn handle(cmd: &str, query: &str) {
    let cmd = cmd.to_string();
    let query = query.to_string();
    post_ui(move || dispatch(&cmd, &query));
}

fn dispatch(cmd: &str, query: &str) {
    use crate::views;
    match cmd {
        "nav.back" => views::with_page_browser(|b| {
            b.go_back();
        }),
        "nav.forward" => views::with_page_browser(|b| {
            b.go_forward();
        }),
        "nav.reload" => views::with_page_browser(|b| b.reload()),
        "nav.stop" => views::with_page_browser(|b| b.stop_load()),
        "nav.go" => {
            if let Some(url) = param(query, "url") {
                views::navigate(&normalize_url(&url));
            }
        }
        "window.min" => views::with_window(|w| w.minimize()),
        "window.max" => views::toggle_maximize(),
        "window.drag" | "window.dragmove" | "window.dragend" => {
            let n = |k: &str| {
                param(query, k)
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(0.0) as i32
            };
            let (x, y) = (n("x"), n("y"));
            match cmd {
                "window.drag" => {
                    views::with_window(|w| crate::platform::begin_window_drag(w, x, y))
                }
                "window.dragmove" => {
                    views::with_window(|w| crate::platform::drag_window_to(w, x, y))
                }
                _ => crate::platform::end_window_drag(),
            }
        }
        "window.close" => views::with_window(|w| w.close()),
        "sidebar.expand" => views::set_sidebar_expanded(
            true,
            param(query, "ts")
                .and_then(|t| t.parse().ok())
                .unwrap_or(0.0),
        ),
        "sidebar.collapse" => views::set_sidebar_expanded(false, 0.0),
        "sidebar.pin" => views::set_pinned(param(query, "on").as_deref() == Some("1")),
        "sidebar.hold" => views::set_hold(param(query, "on").as_deref() == Some("1")),
        "sidebar.ready" => views::sidebar_ready(),
        "drop.ready" => views::drop_ready(),
        "drop.hide" => views::set_drop_visible(false),
        "drop.item" => crate::drop::received(
            &param(query, "kind").unwrap_or_default(),
            &param(query, "data").unwrap_or_default(),
        ),
        "ext.popup" => crate::extensions::open_popup(),
        "log" => eprintln!("[ui] {}", param(query, "msg").unwrap_or_default()),
        other => eprintln!("[bridge] unknown command: {other}"),
    }
}

/// Turn what the user typed into a URL: keep schemes, add https for hosts, else search.
pub fn normalize_url(input: &str) -> String {
    let t = input.trim();
    if t.contains("://") || t.starts_with("about:") || t.starts_with("data:") {
        t.to_string()
    } else if !t.contains(' ') && (t.contains('.') || t.starts_with("localhost")) {
        format!("https://{t}")
    } else {
        let q = CefString::from(&uriencode(Some(&CefString::from(t)), 0)).to_string();
        format!("https://duckduckgo.com/?q={q}")
    }
}
