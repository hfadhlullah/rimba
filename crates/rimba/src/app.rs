//! The CEF `App`: custom scheme registration, command-line switches, and startup once
//! the browser context is ready.

use cef::*;
use std::cell::RefCell;
use std::path::PathBuf;

/// The home folder.
pub fn home_dir() -> Option<PathBuf> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(name).map(PathBuf::from)
}

/// `%LOCALAPPDATA%\Rimba` (`RIMBA_DATA_DIR` names another folder, for checks).
#[cfg(windows)]
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("RIMBA_DATA_DIR") {
        return PathBuf::from(dir);
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join("AppData").join("Local")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Rimba")
}

/// `~/.local/share/rimba` (honours `XDG_DATA_HOME`).
#[cfg(not(windows))]
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("rimba")
}

/// What an empty session opens: nothing (the new-tab state, with the command bar), unless
/// `RIMBA_START_URL` names a page (the checks in tools/e2e use it).
pub fn default_url() -> Option<String> {
    std::env::var("RIMBA_START_URL")
        .ok()
        .filter(|u| !u.trim().is_empty())
}

/// A URL given on the command line: the first non-switch argument.
pub fn start_arg() -> Option<String> {
    std::env::args().skip(1).find(|a| !a.starts_with("--"))
}

wrap_app! {
    pub struct RimbaApp;

    impl App {
        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            let Some(registrar) = registrar else { return };
            let name = CefString::from(crate::scheme::SCHEME);
            let options = SchemeOptions::STANDARD.get_raw()
                | SchemeOptions::SECURE.get_raw()
                | SchemeOptions::CORS_ENABLED.get_raw()
                | SchemeOptions::FETCH_ENABLED.get_raw();
            registrar.add_custom_scheme(Some(&name), options as _);
        }

        fn on_before_command_line_processing(
            &self,
            _process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            let Some(cl) = command_line else { return };
            // The Chrome runtime asks for a keychain / wallet on startup; Rimba has none.
            cl.append_switch(Some(&CefString::from("use-mock-keychain")));
            cl.append_switch(Some(&CefString::from("password-store=basic")));
            // Video is decoded in software: hardware decode (VA-API) crashed the GPU process
            // under XWayland on the first H.264 frame (gbm_bo_import failed), so the video hung.
            // RIMBA_VIDEO=hw tries hardware decode with a copy (no zero-copy), =hw-zerocopy the
            // path that crashed, to find which part fails on a machine.
            let video = std::env::var("RIMBA_VIDEO").unwrap_or_default();
            let mut extra: Vec<&str> = Vec::new();
            match video.as_str() {
                "hw" => {
                    extra.push("AcceleratedVideoDecodeLinuxGL");
                    cl.append_switch_with_value(
                        Some(&CefString::from("disable-features")),
                        Some(&CefString::from("AcceleratedVideoDecodeLinuxZeroCopyGL")),
                    );
                }
                "hw-zerocopy" => {
                    extra.push("AcceleratedVideoDecodeLinuxGL");
                    extra.push("AcceleratedVideoDecodeLinuxZeroCopyGL");
                }
                _ => cl.append_switch(Some(&CefString::from("disable-accelerated-video-decode"))),
            }
            let features = CefString::from("enable-features");
            let mut list = CefString::from(&cl.switch_value(Some(&features))).to_string();
            for f in extra.into_iter().chain([
                // Thin page scrollbars without a track that show on hover or scroll (the
                // concept's page bar); sites are not styled.
                "OverlayScrollbar",
                "FluentOverlayScrollbar",
                // Middle click on a page scrolls as the pointer moves (off on Linux by default).
                "MiddleClickAutoscroll",
                // A page's `unload` handler no longer runs in the main frame, so such pages can go
                // into the back-forward cache and Back restores them at once (run
                // 2026-12-03-feel-faster, G-05: paulgraham.com). The trade-off: whatever a site
                // does in `unload` (usually an analytics beacon or a last state save) does not run
                // in the main frame; `pagehide` and `visibilitychange` still do. Chrome is rolling
                // the same change out to its users through Google's field trials, which CEF does
                // not get; the user chose to keep it (2026-12-04).
                "DeprecateUnload",
            ]) {
                if !list.is_empty() {
                    list.push(',');
                }
                list.push_str(f);
            }
            cl.append_switch_with_value(Some(&features), Some(&CefString::from(list.as_str())));
            cl.append_switch(Some(&CefString::from("ignore-gpu-blocklist")));
            // Rimba Vault Local: trust the local server's own certificate, by its key, in this
            // process only (vault_server.rs). Nothing else is trusted and nothing system-wide changes.
            if let Some(c) = crate::vault_server::conf().filter(|c| !c.spki.is_empty()) {
                eprintln!("[vault] trusting the local server's key");
                cl.append_switch_with_value(
                    Some(&CefString::from("ignore-certificate-errors-spki-list")),
                    Some(&CefString::from(c.spki.as_str())),
                );
            }
            // Unpacked extension directory (Bitwarden), see extensions.rs.
            if let Some(dirs) = crate::extensions::load_extension_arg() {
                cl.append_switch_with_value(
                    Some(&CefString::from("load-extension")),
                    Some(&CefString::from(dirs.as_str())),
                );
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(RimbaBrowserProcessHandler::new(RefCell::new(())))
        }
    }
}

wrap_browser_process_handler! {
    struct RimbaBrowserProcessHandler {
        _unused: RefCell<()>,
    }

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            crate::scheme::register();
            // Only the Rimba that owns the profile gets here (see extensions::prune_slim).
            crate::extensions::prune_slim();
            crate::extensions::allow_reload();
            #[cfg(windows)]
            if !crate::first_window::full() {
                crate::first_window::open();
                return;
            }
            crate::window::open_main_window();
            crate::tabs::start_sleep_timer();
        }

        // A browser window Chrome makes by itself (an extension's `chrome.tabs.create` or
        // `chrome.windows.create`, Bitwarden's "Getting started" page) gets this client: its
        // page opens as a Rimba tab and the Chrome window, with its tab strip and toolbar, goes.
        fn default_client(&self) -> Option<Client> {
            Some(crate::extensions::chrome_window_client())
        }
    }
}
