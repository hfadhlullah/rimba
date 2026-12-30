//! The Windows side of `platform.rs`: the pointer, the keyboard and which window is active, from
//! Win32. Nothing here has run on Windows yet. What needs Rimba's own child windows and panels
//! (placing, shaping, stacking, watching a window) does nothing until those are ported.

use std::path::Path;
use std::process::Command;

use cef::*;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::System::Threading::{ExitProcess, GetCurrentProcessId};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
};

use super::WindowId;

pub type OsEvent = sys::MSG;
pub type OsCursor = sys::HCURSOR;

impl WindowId for Window {
    fn xid(&self) -> u64 {
        self.window_handle().0 as usize as u64
    }
}

impl WindowId for BrowserHost {
    fn xid(&self) -> u64 {
        self.window_handle().0 as usize as u64
    }
}

/// The handle CEF wants for the window `xid`.
pub fn os_window(xid: u64) -> sys::cef_window_handle_t {
    sys::HWND(xid as usize as *mut _)
}

fn hwnd(window: &Window) -> HWND {
    window.xid() as usize as HWND
}

/// Pages are drawn at the screen's own resolution, not scaled up by Windows. Called before CEF
/// starts, in the browser process.
pub fn start_process() {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Pointer position on screen, in pixels.
pub fn pointer_position() -> Option<(i32, i32)> {
    let mut p = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
}

/// Whether a Ctrl key is down now.
pub fn ctrl_down() -> bool {
    unsafe { GetAsyncKeyState(VK_CONTROL as i32) < 0 }
}

/// A number that changes with the person's input. Real presses are not counted here yet: it
/// changes every 300 ms (what Linux does without the X input extension).
pub fn input_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64 / 300)
        .unwrap_or(0)
}

pub fn start_input_watch() {}

/// The active window, when it is one of this process's own (0 otherwise).
pub fn own_active_xid() -> u64 {
    unsafe {
        let w = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(w, &mut pid);
        if pid == GetCurrentProcessId() {
            w as usize as u64
        } else {
            0
        }
    }
}

pub fn own_active() -> bool {
    own_active_xid() != 0
}

/// Another application's window has the focus (none at all, while the focus moves, is not that).
pub fn foreign_active() -> bool {
    !unsafe { GetForegroundWindow() }.is_null() && !own_active()
}

pub fn is_mapped(window: &Window) -> bool {
    unsafe { IsWindowVisible(hwnd(window)) != 0 }
}

/// The window's bounds on screen, in pixels.
pub fn window_bounds(window: &Window) -> Option<Rect> {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    (unsafe { GetWindowRect(hwnd(window), &mut r) } != 0).then(|| Rect {
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
    })
}

/// End the process at once, with no clean-up.
pub fn exit_now() -> ! {
    unsafe { ExitProcess(0) }
}

/// What opens `path` outside Rimba. Only its folder, with the file selected: the lists of file
/// types that would run code (downloads.rs, box_store.rs) do not know Windows' yet.
pub fn open_command(path: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = Command::new("explorer.exe");
    c.raw_arg(format!("/select,\"{}\"", path.display()));
    c
}

// ---------------------------------------------------------------- not on Windows yet

pub fn place_window(_window: &Window, _r: &Rect) {}

pub fn set_shape(_window: &Window, _w: i32, _h: i32, _radius: i32, _corners: i32, _clip_left: i32) {
}

pub fn raise_window(_window: &Window) {}

pub fn forget_window(_xid: u64) {}

pub fn set_window_icon(_window: &Window) {}

pub fn set_skip_taskbar(_window: &Window, _skip: bool) {}

pub fn set_transient_for(_window: &Window, _parent: &Window) {}

pub fn stacking() -> Vec<u64> {
    Vec::new()
}

pub fn watch_window(_window: &Window) {}
