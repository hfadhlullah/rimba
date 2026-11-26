//! Rimba entry point. One executable: CEF re-launches it for its renderer, GPU and
//! utility processes, so `execute_process` runs first in every process.

#![allow(clippy::collapsible_if, clippy::type_complexity)]

mod app;
mod box_store;
mod boxview;
mod bridge;
mod cmdbar;
mod downloads;
mod drop;
mod essentials;
mod extensions;
mod favorites;
mod hint;
mod import;
mod messages;
mod platform;
mod scheme;
mod settingsview;
mod tabs;
mod toast;
mod views;
mod window;

use cef::*;

fn main() {
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);

    let args = args::Args::new();
    let Some(cmd_line) = args.as_cmd_line() else {
        eprintln!("rimba: cannot parse the command line");
        std::process::exit(2);
    };

    let is_browser = cmd_line.has_switch(Some(&CefString::from("type"))) != 1;
    let mut app = app::RimbaApp::new();
    let ret = execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    if !is_browser {
        // Renderer, GPU or utility process: CEF ran it to completion.
        std::process::exit(ret.max(0));
    }
    assert_eq!(ret, -1, "cannot execute the browser process");

    let data_dir = app::data_dir();
    let cache = data_dir.join("profile");
    // The data directory holds browsing history: owner only (an existing one is tightened).
    if let Err(e) = rimba_store::private_dir(&data_dir) {
        eprintln!("[data] cannot secure {}: {e}", data_dir.display());
    }
    let _ = std::fs::create_dir_all(&cache);
    let settings = Settings {
        no_sandbox: 1,
        root_cache_path: CefString::from(cache.to_string_lossy().as_ref()),
        cache_path: CefString::from(cache.to_string_lossy().as_ref()),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };
    assert_eq!(
        initialize(
            Some(args.as_main_args()),
            Some(&settings),
            Some(&mut app),
            std::ptr::null_mut()
        ),
        1,
        "CEF failed to initialize"
    );

    run_message_loop();
    shutdown();
}
