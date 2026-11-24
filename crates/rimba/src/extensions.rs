//! Unpacked extensions (Bitwarden) from `~/.local/share/rimba/extensions/`.
//!
//! Chrome-style CEF loads them with `--load-extension`. Chrome shows an extension's action
//! popup from its toolbar, which Rimba does not have, so the popup page is hosted in a small
//! frameless Rimba window instead (see `open_popup`); the extension APIs work in it because
//! it is an ordinary Chrome-style browser view.

use cef::*;
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::path::PathBuf;

fn extensions_dir() -> PathBuf {
    crate::app::data_dir().join("extensions")
}

fn extension_dirs() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(extensions_dir())
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.join("manifest.json").exists())
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

/// Comma-separated extension directories for `--load-extension`, if any exist.
pub fn load_extension_arg() -> Option<String> {
    let dirs = extension_dirs();
    (!dirs.is_empty()).then(|| {
        dirs.iter()
            .map(|p| p.to_string_lossy())
            .collect::<Vec<_>>()
            .join(",")
    })
}

/// Chrome derives an unpacked extension's id from its path: SHA-256, first 32 hex digits,
/// each mapped onto `a`..`p`.
fn extension_id(dir: &std::path::Path) -> String {
    let digest = Sha256::digest(dir.to_string_lossy().as_bytes());
    digest[..16]
        .iter()
        .flat_map(|b| [b >> 4, b & 0x0f])
        .map(|n| (b'a' + n) as char)
        .collect()
}

#[derive(Default)]
struct Popup {
    window: Option<Window>,
}

thread_local! {
    static POPUP: RefCell<Popup> = RefCell::new(Popup::default());
}

wrap_window_delegate! {
    struct PopupWindowDelegate {
        view: RefCell<Option<BrowserView>>,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 400, height: 620 }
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
            window.set_title(Some(&CefString::from("Extensions")));
            POPUP.with(|p| p.borrow_mut().window = Some(window.clone()));
            window.show();
            window.center_window(Some(&Size { width: 400, height: 620 }));
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            POPUP.with(|p| p.borrow_mut().window = None);
            *self.view.borrow_mut() = None;
        }

        fn on_window_activation_changed(&self, window: Option<&mut Window>, active: i32) {
            // Behaves like a popup bubble: focus leaves, it closes.
            if active == 0 {
                if let Some(w) = window {
                    w.close();
                }
            }
        }

        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            match self.view.borrow().as_ref().and_then(|v| v.browser()) {
                Some(b) => b.host().map(|h| h.try_close_browser()).unwrap_or(1),
                None => 1,
            }
        }

        fn is_frameless(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_resize(&self, _window: Option<&mut Window>) -> i32 { 0 }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::CHROME }
    }
}

/// Open the first loaded extension's action popup in its own frameless window.
pub fn open_popup() {
    if POPUP.with(|p| p.borrow().window.is_some()) {
        return;
    }
    let Some(dir) = extension_dirs().into_iter().next() else {
        eprintln!("[ext] no extension in {}", extensions_dir().display());
        return;
    };
    let manifest: serde_json::Value = std::fs::read_to_string(dir.join("manifest.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let popup = manifest["action"]["default_popup"]
        .as_str()
        .unwrap_or("popup/index.html");
    let url = format!(
        "chrome-extension://{}/{popup}?uilocation=popout",
        extension_id(&dir)
    );
    eprintln!("[ext] opening popup {url}");
    let Some(view) = crate::views::create_plain_view(&url) else {
        return;
    };
    let mut delegate = PopupWindowDelegate::new(RefCell::new(Some(view)));
    window_create_top_level(Some(&mut delegate));
}
