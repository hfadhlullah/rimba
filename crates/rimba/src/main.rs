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
#[cfg(windows)]
#[path = "windows/droptarget.rs"]
mod droptarget;
mod essentials;
mod extensions;
mod favorites;
mod file_chooser;
mod flyer;
mod hint;
#[cfg(windows)]
#[path = "windows/ime.rs"]
mod ime;
mod import;
mod keymap;
mod messages;
mod page_menu;
mod panel;
mod platform;
mod scheme;
mod settingsview;
mod shape;
mod split;
mod splitview;
mod surface;
mod tabs;
mod toast;
mod update;
mod vault_server;
mod views;
mod window;
#[cfg(windows)]
#[path = "windows/xsurface.rs"]
mod xsurface;
#[cfg(not(windows))]
mod xsurface;
mod youtube_ads;

use cef::*;

fn main() {
    run(std::ptr::null_mut());
}

/// The way in on Windows with Chromium's sandbox: `rimba.exe` is CEF's `bootstrap.exe`, which
/// sets the sandbox up, loads Rimba as `rimba.dll` and calls this (tools/windows/build.ps1).
/// Rimba built as a plain `.exe` starts in `main` and has no sandbox.
#[cfg(windows)]
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub extern "C" fn RunWinMain(
    _instance: sys::HINSTANCE,
    _command_line: *mut u16,
    _show: i32,
    sandbox_info: *mut std::ffi::c_void,
    _version: *mut std::ffi::c_void,
) -> i32 {
    run(sandbox_info.cast());
    0
}

/// `sandbox_info` is what CEF's Windows sandbox needs (null without it, and on Linux).
fn run(sandbox_info: *mut u8) {
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);

    let args = args::Args::new();
    let Some(cmd_line) = args.as_cmd_line() else {
        eprintln!("rimba: cannot parse the command line");
        std::process::exit(2);
    };

    let is_browser = cmd_line.has_switch(Some(&CefString::from("type"))) != 1;
    // Rimba Vault Local's certificate exists before the engine reads its command line (in
    // `execute_process`): the pin to it is passed only then.
    if is_browser {
        // Not in the others: a sandboxed renderer may not touch user32.dll.
        #[cfg(windows)]
        platform::start_process();
        vault_server::ensure_identity();
        // Which launcher entry started Rimba, read before Chromium moves the process into a
        // systemd unit of its own (see `platform::app_id`).
        #[cfg(target_os = "linux")]
        let _ = platform::app_id();
    }
    let mut app = app::RimbaApp::new();
    let ret = execute_process(Some(args.as_main_args()), Some(&mut app), sandbox_info);
    if !is_browser {
        // Renderer, GPU or utility process: CEF ran it to completion.
        std::process::exit(ret.max(0));
    }
    assert_eq!(ret, -1, "cannot execute the browser process");
    log_to_file();

    let data_dir = app::data_dir();
    let cache = data_dir.join("profile");
    // The data directory holds browsing history: owner only (an existing one is tightened).
    if let Err(e) = rimba_store::private_dir(&data_dir) {
        eprintln!("[data] cannot secure {}: {e}", data_dir.display());
    }
    let _ = std::fs::create_dir_all(&cache);
    wait_for_quit(&data_dir, &cache);
    clear_stale_lock(&cache);
    let settings = Settings {
        // Renderers run in Chromium's sandbox. Without a usable one (no user namespaces and no
        // setuid helper) the engine refuses to start, rather than running pages unprotected.
        no_sandbox: 0,
        // Beside the data, not CEF's default (a debug.log in the program's folder).
        #[cfg(windows)]
        log_file: CefString::from(data_dir.join("cef.log").to_string_lossy().as_ref()),
        root_cache_path: CefString::from(cache.to_string_lossy().as_ref()),
        cache_path: CefString::from(cache.to_string_lossy().as_ref()),
        log_severity: LogSeverity::WARNING,
        // Off-screen panels (panel.rs) are windowless browsers.
        windowless_rendering_enabled: 1,
        // A page's popup (`window.open` with features) and DevTools get a plain window of CEF's;
        // without this a page hosted in Rimba's window gets a full Chrome window with a tab strip.
        use_views_default_popup: 1,
        ..Default::default()
    };
    // 0 also when another Rimba already runs on this profile: CEF hands it the command line
    // ("Opening in existing browser session") and this launch has nothing left to do.
    if initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut app),
        sandbox_info,
    ) != 1
    {
        eprintln!("rimba: the engine did not start (another Rimba may already be running)");
        std::process::exit(1);
    }

    #[cfg(windows)]
    platform::mark_running();

    run_message_loop();
    let debug = std::env::var_os("RIMBA_DEBUG").is_some();
    if debug {
        eprintln!("[quit] the message loop ended");
    }
    shutdown();
    if debug {
        eprintln!("[quit] the engine stopped");
    }
}

/// Chromium's profile lock is a link `SingletonLock -> <hostname>-<pid>`. A Rimba that ran in the
/// toolbox (hostname "toolbx") and ended without cleaning up leaves a lock the host build reads
/// as "in use on another computer" and asks to unlock. The toolbox shares the host's process
/// ids, so a lock whose process is gone, or is no Rimba, is left over: remove it.
/// The file a quitting Rimba writes its pid to (in the data directory).
pub const QUITTING: &str = "quitting.pid";

/// Whether process `pid` holds the profile and is still there. Windows has no lock file to read: a
/// Rimba with that pid is the one that said it is quitting.
#[cfg(windows)]
fn holds(pid: u32, _profile: &std::path::Path) -> bool {
    platform::is_rimba(pid)
}

#[cfg(target_os = "linux")]
fn holds(pid: u32, profile: &std::path::Path) -> bool {
    lock_pid(profile) == Some(pid) && alive(pid)
}

#[cfg(windows)]
fn alive(pid: u32) -> bool {
    platform::is_rimba(pid)
}

#[cfg(target_os = "linux")]
fn alive(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

/// The pid holding the profile's lock (`SingletonLock` points to `<host>-<pid>`).
#[cfg(target_os = "linux")]
fn lock_pid(profile: &std::path::Path) -> Option<u32> {
    let target = std::fs::read_link(profile.join("SingletonLock")).ok()?;
    target.to_string_lossy().rsplit('-').next()?.parse().ok()
}

/// Rimba was started again just after it was closed: the closing one still holds the profile
/// for a second or two, and this start would find it taken and end without a window. When the
/// lock belongs to a Rimba that said it is quitting, wait for it to be gone (up to 10 s). A Rimba
/// that is running and not quitting keeps the lock: this start hands it the command line, as before.
fn wait_for_quit(data_dir: &std::path::Path, profile: &std::path::Path) {
    let marker = data_dir.join(QUITTING);
    let quitting: Option<u32> = std::fs::read_to_string(&marker)
        .ok()
        .and_then(|s| s.trim().parse().ok());
    let Some(pid) = quitting else { return };
    if holds(pid, profile) {
        eprintln!("[profile] the last Rimba (pid {pid}) is still closing: waiting for it");
        let start = std::time::Instant::now();
        while alive(pid) && start.elapsed() < std::time::Duration::from_secs(10) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        eprintln!("[profile] waited {} ms", start.elapsed().as_millis());
    }
    if !alive(pid) {
        let _ = std::fs::remove_file(&marker);
    }
}

fn clear_stale_lock(profile: &std::path::Path) {
    let lock = profile.join("SingletonLock");
    let Ok(target) = std::fs::read_link(&lock) else {
        return;
    };
    let target = target.to_string_lossy().into_owned();
    let Some(pid) = target
        .rsplit('-')
        .next()
        .and_then(|p| p.parse::<u32>().ok())
    else {
        return;
    };
    let live = std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|c| String::from_utf8_lossy(&c).contains("rimba"))
        .unwrap_or(false);
    if live {
        return;
    }
    eprintln!("[profile] removing a stale lock ({target})");
    for f in ["SingletonLock", "SingletonCookie", "SingletonSocket"] {
        let _ = std::fs::remove_file(profile.join(f));
    }
}

/// Started from Explorer, Rimba's messages went nowhere: keep them in `rimba.log` in the data
/// folder (a new one at every start). A caller that chose where they go keeps them.
#[cfg(windows)]
fn log_to_file() {
    use std::os::windows::io::{AsRawHandle, IntoRawHandle};
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};
    if !std::io::stderr().as_raw_handle().is_null() {
        return;
    }
    let dir = app::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(f) = std::fs::File::create(dir.join("rimba.log")) {
        unsafe { SetStdHandle(STD_ERROR_HANDLE, f.into_raw_handle()) };
    }
}

/// Started from a launcher, Rimba's messages went nowhere: keep them in
/// `~/.local/state/rimba/rimba.log`.
#[cfg(unix)]
fn log_to_file() {
    // Only when they would be lost (a launcher gives /dev/null): a terminal, a pipe or a file
    // the caller chose (the tests' logs) keeps them.
    match std::fs::read_link("/proc/self/fd/2") {
        Ok(p) if p == std::path::Path::new("/dev/null") => {}
        Err(_) => {}
        Ok(_) => return,
    }
    let Some(base) = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/state"))
        })
    else {
        return;
    };
    let dir = base.join("rimba");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    // Appended (a second start that fails must not wipe the running one's log), and kept
    // small: over 5 MB it starts again.
    let path = dir.join("rimba.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 5 * 1024 * 1024) {
        let _ = std::fs::rename(&path, dir.join("rimba.log.1"));
    }
    use std::os::unix::io::IntoRawFd;
    if let Ok(f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let fd = f.into_raw_fd();
        unsafe {
            libc::dup2(fd, 2);
            libc::close(fd);
        }
    }
}
