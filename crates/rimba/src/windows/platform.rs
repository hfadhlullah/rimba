//! The Windows side of `platform.rs`: the pointer, the keyboard, which window is active, and
//! Rimba's frameless main window (`watch_window`), from Win32.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use cef::*;
use windows_sys::Win32::Foundation::{
    CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_TIMEOUT, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, ExitProcess, GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, GetSystemMetricsForDpi,
    SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LBUTTON, VK_RBUTTON,
};
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, RemoveWindowSubclass, SetCurrentProcessExplicitAppUserModelID,
    SetWindowSubclass,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::WindowId;
pub use crate::xsurface::{input_epoch, stacking, start_input_watch};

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
    // One button on the taskbar for all of Rimba's windows, the one its shortcut makes
    // (tools/windows/installer.iss has the same name).
    let name: Vec<u16> = "Rimba.Browser\0".encode_utf16().collect();
    unsafe { SetCurrentProcessExplicitAppUserModelID(name.as_ptr()) };
}

/// Pointer position on screen, in pixels.
pub fn pointer_position() -> Option<(i32, i32)> {
    let mut p = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
}

/// Whether the left or right mouse button is down now.
pub fn button_held() -> bool {
    [VK_LBUTTON, VK_RBUTTON]
        .iter()
        .any(|b| unsafe { GetAsyncKeyState(*b as i32) } < 0)
}

/// Whether a Ctrl key is down now.
pub fn ctrl_down() -> bool {
    unsafe { GetAsyncKeyState(VK_CONTROL as i32) < 0 }
}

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

thread_local! {
    /// Where each window was last: a minimised one has no place on screen, and its page keeps the
    /// size it will come back to.
    static BOUNDS: RefCell<HashMap<u64, (i32, i32, i32, i32)>> = RefCell::new(HashMap::new());
}

/// The window's client area on screen, in pixels: what its pages and panels are placed in. (The
/// window itself is a little bigger than the screen while it is maximised.)
pub fn window_bounds(window: &Window) -> Option<Rect> {
    let w = hwnd(window);
    let rect = |r: (i32, i32, i32, i32)| Rect {
        x: r.0,
        y: r.1,
        width: r.2,
        height: r.3,
    };
    unsafe {
        if IsIconic(w) != 0 {
            return BOUNDS.with(|b| b.borrow().get(&window.xid()).copied().map(rect));
        }
        let mut c: RECT = std::mem::zeroed();
        let mut p = POINT { x: 0, y: 0 };
        if GetClientRect(w, &mut c) == 0 || ClientToScreen(w, &mut p) == 0 {
            return None;
        }
        let r = (p.x, p.y, c.right, c.bottom);
        BOUNDS.with(|b| b.borrow_mut().insert(window.xid(), r));
        Some(rect(r))
    }
}

/// The scale of the screen the main window is on, as a float's bits (`ui_scale`).
static SCALE: AtomicU32 = AtomicU32::new(1f32.to_bits());

/// How many pixels a unit of Rimba's interface is: 1.5 on a screen set to 150%.
pub fn ui_scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

/// Look again at which screen `window` is on. True when its scale is another now.
pub fn update_scale(window: &Window) -> bool {
    let scale = window_bounds(window)
        .and_then(|b| {
            let middle = Point {
                x: b.x + b.width / 2,
                y: b.y + b.height / 2,
            };
            display_get_nearest_point(Some(&middle), 1)
        })
        .map(|d| d.device_scale_factor())
        .filter(|s| *s > 0.0)
        .unwrap_or(1.0);
    let changed = SCALE.swap(scale.to_bits(), Ordering::Relaxed) != scale.to_bits();
    if changed {
        eprintln!("[window] the screen's scale is {scale}");
    }
    changed
}

/// Whether process `pid` is a running Rimba.
pub fn is_rimba(pid: u32) -> bool {
    unsafe {
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        let process = OpenProcess(access, 0, pid);
        if process.is_null() {
            return false;
        }
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        let named = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len) != 0
            && String::from_utf16_lossy(&name[..len as usize])
                .to_lowercase()
                .ends_with("rimba.exe");
        // An ended process stays nameable while anybody holds it; waiting tells.
        let running = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
        CloseHandle(process);
        named && running
    }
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

/// Move a file to the Recycle Bin; false when it stays where it is. Where there is no bin (a
/// network drive) Windows asks before it deletes for good. May take a while.
pub fn move_to_trash(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
        FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW,
    };
    // A list of full paths, ended by an empty one.
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.extend([0, 0]);
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags =
        (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING)
            as u16;
    // SAFETY: `from` outlives the call and ends in two zeros.
    let done = unsafe { SHFileOperationW(&mut op) } == 0 && op.fAnyOperationsAborted == 0;
    done && !path.exists()
}

// ------------------------------------------------------------------ the frameless main window

/// Make `window` Rimba's: no frame, but one that moves, resizes, snaps and maximises like any
/// other, with the corners Windows 11 gives its windows; and hear when it changes. Changing the
/// style calls back into Chromium at once, so this is called with no interface state borrowed.
pub fn watch_window(window: &Window) {
    let w = hwnd(window);
    unsafe {
        if SetWindowSubclass(w, Some(main_procedure), 1, 0) == 0 {
            eprintln!("[window] Windows refused the main window's subclass");
        }
        // Chromium takes these off a window without a frame; snapping and maximising need them.
        let style = GetWindowLongPtrW(w, GWL_STYLE);
        let wanted = WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU;
        SetWindowLongPtrW(w, GWL_STYLE, style | wanted as isize);
        // Windows 10 refuses this one and stays square.
        let round = DWMWCP_ROUND;
        let refused = DwmSetWindowAttribute(
            w,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const round).cast(),
            size_of_val(&round) as u32,
        );
        crate::xsurface::set_round(refused == 0);
        // Windows would fly this window alone to and from the taskbar: the panels are windows of
        // their own, so the sidebar stood in its place beside a page still on its way, with a blank
        // strip where the sidebar belongs. Without that animation they come and go together.
        let still = 1i32;
        DwmSetWindowAttribute(
            w,
            DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            (&raw const still).cast(),
            size_of_val(&still) as u32,
        );
        SetWindowPos(
            w,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    update_scale(window);
}

/// The panels follow the window: once for a burst of changes, on the UI thread (a window procedure
/// never calls the views, see `xsurface.rs`).
fn moved() {
    static PENDING: AtomicBool = AtomicBool::new(false);
    if !PENDING.swap(true, Ordering::SeqCst) {
        crate::bridge::post_ui(|| {
            PENDING.store(false, Ordering::SeqCst);
            crate::views::follow_event();
        });
    }
}

/// Seen before Chromium's own procedure for the main window. It answers what the client area is and
/// posts the rest.
unsafe extern "system" fn main_procedure(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let next = || unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
    match msg {
        // The page and the panels have the whole window: Windows' resize border gets no room. A
        // maximised window reaches past the screen by that border, so there it is the work area.
        WM_NCCALCSIZE if wp != 0 => {
            if unsafe { IsZoomed(hwnd) } != 0 {
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..unsafe { std::mem::zeroed() }
                };
                unsafe {
                    // By the place it is going to: on its way back from the taskbar the window
                    // itself is still far off every screen, and the nearest one may be another.
                    let to = &mut (*(lp as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                    let monitor = MonitorFromRect(to, MONITOR_DEFAULTTONEAREST);
                    if std::env::var_os("RIMBA_DEBUG").is_some() {
                        let mut now: RECT = std::mem::zeroed();
                        GetWindowRect(hwnd, &mut now);
                        eprintln!(
                            "[window] maximised: going to {},{}, now at {},{}",
                            to.left, to.top, now.left, now.top
                        );
                    }
                    if GetMonitorInfoW(monitor, &mut info) != 0 {
                        *to = info.rcWork;
                    }
                }
            }
            0
        }
        WM_WINDOWPOSCHANGED | WM_SHOWWINDOW | WM_SIZE | WM_DPICHANGED => {
            // The panels are windows of their own: they go with it at once, before Chromium takes its
            // time with the new size, and Rimba lays them out again after.
            crate::xsurface::follow(hwnd);
            let r = next();
            crate::xsurface::follow(hwnd);
            moved();
            r
        }
        WM_PARENTNOTIFY => {
            if wp as u32 & 0xffff == WM_CREATE {
                crate::xsurface::host_changed();
            }
            next()
        }
        WM_NCDESTROY => {
            unsafe { RemoveWindowSubclass(hwnd, Some(main_procedure), 1) };
            next()
        }
        _ => next(),
    }
}

pub fn forget_window(xid: u64) {
    BOUNDS.with(|b| b.borrow_mut().remove(&xid));
}

/// The main window is never cut to a shape: that would turn Windows' own rounding off.
pub fn set_shape(_window: &Window, _w: i32, _h: i32, _radius: i32, _corners: i32, _clip_left: i32) {
}

/// Says that a Rimba is open, until this process ends: the installer waits for that
/// (tools/windows/installer.iss).
pub fn mark_running() {
    let name: Vec<u16> = "Rimba.Running\0".encode_utf16().collect();
    unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
}

/// Rimba's icon on the window (the taskbar, Alt+Tab, a title bar if it has one). Chromium gives a
/// window its own when it is not told another, whatever icon the program has.
pub fn set_window_icon(window: &Window) {
    // Kept by Chromium, which sets them again when it shows the window.
    let icon = |sizes: [&[u8]; 2]| {
        let image = image_create()?;
        (image.add_png(1.0, Some(sizes[0])) == 1).then_some(())?;
        image.add_png(2.0, Some(sizes[1]));
        Some(image)
    };
    let png16 = include_bytes!("../../../../assets/icons/hicolor/16x16/apps/rimba.png");
    let png32 = include_bytes!("../../../../assets/icons/hicolor/32x32/apps/rimba.png");
    let png64 = include_bytes!("../../../../assets/icons/hicolor/64x64/apps/rimba.png");
    if let Some(mut small) = icon([png16, png32]) {
        window.set_window_icon(Some(&mut small));
    }
    if let Some(mut large) = icon([png32, png64]) {
        window.set_window_app_icon(Some(&mut large));
    }
    // The program's own icon has a picture for each size, and Chromium sets no small one on a
    // window without a title bar.
    let w = hwnd(window);
    unsafe {
        let program = GetModuleHandleW(std::ptr::null());
        let dpi = GetDpiForWindow(w);
        for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let size = GetSystemMetricsForDpi(metric, dpi);
            // Resource 1 (tools/windows/resources.py), shared: Windows keeps it and frees it.
            let name = std::ptr::without_provenance(1);
            let icon = LoadImageW(program, name, IMAGE_ICON, size, size, LR_SHARED);
            if icon.is_null() {
                return eprintln!("[window] the program has no icon of its own");
            }
            SendMessageW(w, WM_SETICON, kind as usize, icon as isize);
        }
    }
}

// Only for panels that are CEF windows (`RIMBA_PANELS=views`), which Windows never had.
pub fn place_window(_window: &Window, _r: &Rect) {}
pub fn raise_window(_window: &Window) {}
pub fn set_skip_taskbar(_window: &Window, _skip: bool) {}
pub fn set_transient_for(_window: &Window, _parent: &Window) {}
