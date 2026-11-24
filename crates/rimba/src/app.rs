//! The CEF `App`: custom scheme registration, command-line switches, and startup once
//! the browser context is ready.

use cef::*;
use std::cell::RefCell;
use std::path::PathBuf;

/// `~/.local/share/rimba` (honours `XDG_DATA_HOME`).
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("rimba")
}

/// The URL the first page loads: the first non-switch command-line argument, or a default.
pub fn start_url() -> String {
    std::env::args()
        .skip(1)
        .find(|a| !a.starts_with("--"))
        .unwrap_or_else(|| "https://en.wikipedia.org/wiki/Main_Page".to_string())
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
            registrar.add_custom_scheme(Some(&name), options as i32);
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
            crate::window::open_main_window(&start_url());
        }
    }
}
