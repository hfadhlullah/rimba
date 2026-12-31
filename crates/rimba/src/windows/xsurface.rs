//! The Windows side of `xsurface.rs`: Rimba's own windows (the off-screen panels, the page card's
//! corners, the resize edges) and what it does to the pages' child windows.
//!
//! A panel is a layered window: it has a picture of its own, blended by Windows over what is
//! behind it, so it shows above a page whatever Chromium draws that page with. Each is a window
//! of its own that Rimba's window owns: Windows keeps it above the window and hides it with it.
//! (As a child of the window it would be simpler, but Windows shows no layered child in a window
//! like Chromium's.) The panels inside Rimba's window ("embedded") are placed in its coordinates,
//! move with it (`follow`) and are cut to it here, as a child would be.
//!
//! A panel never becomes the active window: Alt+F4, Alt+Tab and Windows' own window keys would act
//! on it instead of Rimba's window. What takes the keyboard for it is a tiny child of Rimba's
//! window (`key_procedure`).
//!
//! The window procedures here never call the panels or the views. Windows calls a procedure from
//! inside `SetWindowPos`, `ShowWindow` or `SetFocus`, so possibly while Rimba's interface state
//! is borrowed: what happened is posted to the UI thread (`send`) and only hit tests, cursors and
//! activation are answered at once. For the same reason no borrow of this file's own state is
//! held across a call into Windows.

#![allow(clippy::too_many_arguments)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use cef::{KeyEvent, KeyEventType};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, ClientToScreen,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC,
    HALFTONE, HBITMAP, HDC, ReleaseDC, SRCCOPY, ScreenToClient, SelectObject, SetStretchBltMode,
    StretchBlt,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleHandleExW,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, GetFocus, GetKeyState, GetKeyboardLayout, ReleaseCapture,
    SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_CAPITAL, VK_CONTROL,
    VK_F4, VK_LBUTTON, VK_LSHIFT, VK_LWIN, VK_MBUTTON, VK_MENU, VK_NUMLOCK, VK_RBUTTON, VK_RMENU,
    VK_RWIN, VK_SHIFT, VkKeyScanExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::ime;
use crate::bridge;
pub use crate::surface::{DndData, Ev, Spec};

/// Panels keep their own alpha, so their corners are smooth and nothing is cut to steps.
pub const SMOOTH: bool = true;

/// A piece of a window shape (the fields of X's own type, which the panels compute with).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XRectangle {
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
}

/// A window's picture as Windows takes it: premultiplied BGRA, top row first.
struct Bitmap {
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Bitmap {
    fn new(w: i32, h: i32) -> Option<Bitmap> {
        let (w, h) = (w.max(1), h.max(1));
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                },
                ..std::mem::zeroed()
            };
            let mut bits = std::ptr::null_mut();
            let none = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, none, 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            SelectObject(dc, bitmap);
            Some(Bitmap {
                dc,
                bitmap,
                bits: bits.cast(),
                w,
                h,
            })
        }
    }

    fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

/// A window of Rimba's own.
struct Win {
    hwnd: HWND,
    /// The window it belongs to, and whether it is placed in and cut to that one.
    host: Cell<HWND>,
    embed: bool,
    /// Where it is in the host, and the part of it (left, top, right, bottom) inside the host.
    at: Cell<(i32, i32)>,
    part: Cell<(i32, i32, i32, i32)>,
    shown: Cell<bool>,
    /// The child of the host that takes the keyboard for it, if it takes the keyboard.
    keys: HWND,
    /// The way a press on it resizes the main window, for a resize edge (`wm_move_resize`).
    edge: Option<i32>,
    size: Cell<(i32, i32)>,
    /// The frame as it was put, before the shape is cut out of it.
    frame: RefCell<Vec<u32>>,
    bitmap: RefCell<Option<Bitmap>>,
    /// What is drawn and what takes the pointer (`set_shape`); None is all of it.
    shape: RefCell<Option<Vec<XRectangle>>>,
    input: RefCell<Option<Vec<XRectangle>>>,
    cursor: Cell<HCURSOR>,
    /// The pointer is over it (Windows says when it leaves).
    inside: Cell<bool>,
    /// Where the input method's list goes (`set_ime_spot`), and whether it is composing.
    spot: Cell<(i32, i32)>,
    composing: Cell<bool>,
}

thread_local! {
    static WINS: RefCell<HashMap<u64, Rc<Win>>> = RefCell::new(HashMap::new());
    /// The resize edges of the main window, and that window.
    static EDGES: RefCell<(u64, Vec<u64>)> = const { RefCell::new((0, Vec::new())) };
    /// Windows rounds the main window's corners (Windows 11): a panel that reaches them is cut
    /// the same way.
    static ROUND: Cell<bool> = const { Cell::new(false) };
}

fn h(xid: u64) -> HWND {
    xid as usize as HWND
}

fn id(hwnd: HWND) -> u64 {
    hwnd as usize as u64
}

fn win(xid: u64) -> Option<Rc<Win>> {
    WINS.with(|w| w.borrow().get(&xid).cloned())
}

/// `xid` is a window made here.
pub fn is_ours(xid: u64) -> bool {
    WINS.with(|w| w.borrow().contains_key(&xid))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// What happened in a window goes to the panels later, on the UI thread: never from inside a
/// window procedure (see the top of this file).
fn send(ev: Ev) {
    bridge::post_ui(move || crate::panel::x_event(ev));
}

const CLASS: &str = "RimbaPanel";
/// The windows that take the keyboard for the panels. The panel is in the window's user data.
const KEYS_CLASS: &str = "RimbaKeys";

/// The module this code is in (`rimba.dll`).
fn module() -> *mut std::ffi::c_void {
    static HERE: u8 = 0;
    let mut m = std::ptr::null_mut();
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            (&raw const HERE).cast(),
            &mut m,
        );
    }
    m
}

/// Register the panels' window class, once (in the browser process only: nothing else opens
/// panels).
pub fn open() -> bool {
    static MADE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MADE.get_or_init(|| {
        let register = |name: &str, procedure: WNDPROC| {
            let name = wide(name);
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: procedure,
                hInstance: module(),
                lpszClassName: name.as_ptr(),
                ..unsafe { std::mem::zeroed() }
            };
            unsafe { RegisterClassExW(&class) != 0 }
        };
        let ok = register(CLASS, Some(procedure)) && register(KEYS_CLASS, Some(key_procedure));
        if !ok {
            eprintln!("[panel] Windows refused the panels' window class");
        }
        ok
    })
}

/// Windows always composes the desktop.
pub fn composited() -> bool {
    true
}

pub fn create(spec: &Spec) -> Option<u64> {
    if !open() {
        return None;
    }
    make(spec, None)
}

fn make(spec: &Spec, edge: Option<i32>) -> Option<u64> {
    let host = h(spec.parent);
    let (x0, y0) = if spec.embed { origin(host) } else { (0, 0) };
    let (class, title) = (wide(CLASS), wide(spec.title));
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            x0 + spec.x,
            y0 + spec.y,
            spec.w.max(1),
            spec.h.max(1),
            host,
            std::ptr::null_mut(),
            module(),
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        eprintln!(
            "[panel] CreateWindowExW failed: {}",
            std::io::Error::last_os_error()
        );
        return None;
    }
    let keys = if spec.keys {
        make_keys(host, hwnd)
    } else {
        std::ptr::null_mut()
    };
    let made = Rc::new(Win {
        hwnd,
        host: Cell::new(host),
        embed: spec.embed,
        at: Cell::new((spec.x, spec.y)),
        part: Cell::new((0, 0, 0, 0)),
        shown: Cell::new(false),
        keys,
        edge,
        size: Cell::new((0, 0)),
        frame: RefCell::new(Vec::new()),
        bitmap: RefCell::new(None),
        shape: RefCell::new(None),
        input: RefCell::new(None),
        cursor: Cell::new(system_cursor("default")),
        inside: Cell::new(false),
        spot: Cell::new((0, 0)),
        composing: Cell::new(false),
    });
    WINS.with(|w| w.borrow_mut().insert(id(hwnd), made.clone()));
    if spec.dnd {
        crate::droptarget::register(id(hwnd));
    }
    resize(&made, spec.w.max(1), spec.h.max(1));
    Some(id(hwnd))
}

/// The window in `host` that takes the keyboard for `panel`: nothing to see, and under the pages.
fn make_keys(host: HWND, panel: HWND) -> HWND {
    let class = wide(KEYS_CLASS);
    unsafe {
        let keys = CreateWindowExW(
            WS_EX_NOPARENTNOTIFY,
            class.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE,
            0,
            0,
            1,
            1,
            host,
            std::ptr::null_mut(),
            module(),
            std::ptr::null(),
        );
        SetWindowLongPtrW(keys, GWLP_USERDATA, panel as isize);
        stack(id(keys), HWND_BOTTOM, 0);
        keys
    }
}

/// The panel a `KEYS_CLASS` window takes the keyboard for.
fn panel_of(keys: HWND) -> Option<Rc<Win>> {
    win(unsafe { GetWindowLongPtrW(keys, GWLP_USERDATA) } as usize as u64)
        .filter(|w| w.keys == keys)
}

/// Where a window's client area starts on screen.
fn origin(host: HWND) -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { ClientToScreen(host, &mut p) };
    (p.x, p.y)
}

fn client_size(host: HWND) -> (i32, i32) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe { GetClientRect(host, &mut r) };
    (r.right, r.bottom)
}

/// The part of the window inside its host may have changed: show that part only.
fn cut(win: &Win) {
    let (w, h) = win.size.get();
    let part = if win.embed {
        let ((x, y), (hw, hh)) = (win.at.get(), client_size(win.host.get()));
        ((-x).max(0), (-y).max(0), (hw - x).min(w), (hh - y).min(h))
    } else {
        (0, 0, w, h)
    };
    if win.part.replace(part) != part {
        show_frame(win, None);
    }
}

/// The main window rounds its corners now (`platform::watch_window`).
pub fn set_round(on: bool) {
    ROUND.with(|r| r.set(on));
}

/// The radius of the host's corners as Windows draws them: none maximised, snapped or fullscreen.
fn host_radius(win: &Win) -> i32 {
    let host = win.host.get();
    let (w, h) = client_size(host);
    let square = !win.embed
        || !ROUND.with(|r| r.get())
        || unsafe { IsZoomed(host) != 0 || IsWindowArranged(host) != 0 }
        || unsafe { (w, h) == (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    if square { 0 } else { crate::views::px(8) }
}

thread_local! {
    /// The main windows last seen minimised.
    static MINIMISED: RefCell<std::collections::HashSet<usize>> = RefCell::default();
}

/// The host moved, changed size, was minimised or came back: its panels go with it, at once. Called
/// from the main window's procedure; it touches nothing but these windows.
pub fn follow(host: HWND) {
    if unsafe { IsIconic(host) } != 0 {
        MINIMISED.with(|m| m.borrow_mut().insert(host as usize));
        return;
    }
    // Windows shows the panels again only once the main window is done with its new size, which
    // takes Chromium a while: until then it stood there without its sidebar.
    let back = unsafe { IsWindowVisible(host) } != 0
        && MINIMISED.with(|m| m.borrow_mut().remove(&(host as usize)));
    let of_host = |w: &&Rc<Win>| w.embed && w.host.get() == host;
    let wins: Vec<Rc<Win>> = WINS.with(|w| w.borrow().values().filter(of_host).cloned().collect());
    let (x0, y0) = origin(host);
    unsafe {
        let mut all = BeginDeferWindowPos(wins.len() as i32);
        for w in &wins {
            let (x, y) = w.at.get();
            let to = (x0 + x, y0 + y);
            let hidden = back && w.shown.get() && IsWindowVisible(w.hwnd) == 0;
            if !all.is_null() && (hidden || origin(w.hwnd) != to) {
                let show = if hidden { SWP_SHOWWINDOW } else { 0 };
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | show;
                let none = std::ptr::null_mut();
                all = DeferWindowPos(all, w.hwnd, none, to.0, to.1, 0, 0, flags);
            }
        }
        if !all.is_null() {
            EndDeferWindowPos(all);
        }
    }
    for w in &wins {
        cut(w);
        // Windows shows again what it hid when the window was minimised: not what Rimba hid since.
        if !w.shown.get() && unsafe { IsWindowVisible(w.hwnd) } != 0 {
            unmap(id(w.hwnd));
        }
    }
}

/// The window has a new size: its frame keeps what it had, the rest is see-through until the
/// next one is put.
fn resize(win: &Win, w: i32, h: i32) {
    let (ow, oh) = win.size.replace((w, h));
    if (ow, oh) == (w, h) {
        return;
    }
    let mut new = vec![0u32; (w * h) as usize];
    {
        let old = win.frame.borrow();
        let n = ow.min(w) as usize;
        for y in 0..oh.min(h) as usize {
            let (a, b) = (y * w as usize, y * ow as usize);
            new[a..a + n].copy_from_slice(&old[b..b + n]);
        }
    }
    *win.frame.borrow_mut() = new;
    *win.bitmap.borrow_mut() = Bitmap::new(w, h);
    win.part.set((0, 0, 0, 0));
    cut(win);
}

/// Give Windows the window's picture: the frame inside the shape, nothing outside it. `dirty`
/// (left, top, right, bottom) is the part that changed.
fn show_frame(win: &Win, dirty: Option<(i32, i32, i32, i32)>) {
    let (w, h) = win.size.get();
    let (x0, y0, x1, y1) = dirty.unwrap_or((0, 0, w, h));
    let (x0, y0, x1, y1) = (x0.max(0), y0.max(0), x1.min(w), y1.min(h));
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let dc = {
        let mut bitmap = win.bitmap.borrow_mut();
        let Some(bitmap) = bitmap.as_mut() else {
            return;
        };
        let (frame, shape) = (win.frame.borrow(), win.shape.borrow());
        unsafe { GdiFlush() };
        let out = bitmap.pixels();
        let row = |y: i32, a: i32, b: i32| (y * w + a) as usize..(y * w + b) as usize;
        for y in y0..y1 {
            out[row(y, x0, x1)].fill(0);
        }
        let part = win.part.get();
        let mut copy = |x: i32, y: i32, w: i32, h: i32| {
            let (a, b) = (x0.max(part.0).max(x), x1.min(part.2).min(x + w));
            let (t, u) = (y0.max(part.1).max(y), y1.min(part.3).min(y + h));
            for y in t..u.max(t) {
                if b > a {
                    out[row(y, a, b)].copy_from_slice(&frame[row(y, a, b)]);
                }
            }
        };
        match shape.as_ref() {
            None => copy(0, 0, w, h),
            Some(shape) => {
                for r in shape {
                    copy(r.x as i32, r.y as i32, r.width as i32, r.height as i32);
                }
            }
        }
        round(win, out);
        bitmap.dc
    };
    let size = SIZE { cx: w, cy: h };
    let from = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let part = RECT {
        left: x0,
        top: y0,
        right: x1,
        bottom: y1,
    };
    let info = UPDATELAYEREDWINDOWINFO {
        cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
        hdcDst: std::ptr::null_mut(),
        pptDst: std::ptr::null(),
        psize: &size,
        hdcSrc: dc,
        pptSrc: &from,
        crKey: 0,
        pblend: &blend,
        dwFlags: ULW_ALPHA,
        prcDirty: if dirty.is_some() {
            &part
        } else {
            std::ptr::null()
        },
    };
    if unsafe { UpdateLayeredWindowIndirect(win.hwnd, &info) } == 0 {
        eprintln!(
            "[panel] UpdateLayeredWindowIndirect failed: {}",
            std::io::Error::last_os_error()
        );
    }
}

/// Take the host's round corners off a picture that reaches them.
fn round(win: &Win, out: &mut [u32]) {
    let ((w, h), (x0, y0)) = (win.size.get(), win.at.get());
    let ((hw, hh), r) = (client_size(win.host.get()), host_radius(win));
    if r == 0 || (x0 >= r && y0 >= r && x0 + w <= hw - r && y0 + h <= hh - r) {
        return;
    }
    for (cx, cy) in [(0, 0), (hw - r, 0), (0, hh - r), (hw - r, hh - r)] {
        for y in cy.max(y0)..(cy + r).min(y0 + h) {
            for x in cx.max(x0)..(cx + r).min(x0 + w) {
                // From the arc's middle, the corner's inner end.
                let dx = (if cx == 0 { r - x } else { x + 1 - cx }) as f32 - 0.5;
                let dy = (if cy == 0 { r - y } else { y + 1 - cy }) as f32 - 0.5;
                let keep = (r as f32 - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
                let p = &mut out[((y - y0) * w + x - x0) as usize];
                *p = u32::from_le_bytes(p.to_le_bytes().map(|b| (b as f32 * keep).round() as u8));
            }
        }
    }
}

/// The window and every window above it are shown.
pub fn viewable(xid: u64) -> bool {
    unsafe { IsWindowVisible(h(xid)) != 0 && IsIconic(GetAncestor(h(xid), GA_ROOTOWNER)) == 0 }
}

/// Never: Windows keeps an owned window above its owner.
pub fn is_below(_xid: u64, _other: u64) -> bool {
    false
}

/// The window with the keyboard and those it is in, nearest first.
pub fn focus_chain() -> Vec<u64> {
    let mut out = Vec::new();
    let mut w = unsafe { GetFocus() };
    let desktop = unsafe { GetDesktopWindow() };
    // A panel, and the window it is in.
    if let Some(panel) = panel_of(w) {
        out.push(id(panel.hwnd));
        w = panel.host.get();
    }
    while !w.is_null() && w != desktop {
        out.push(id(w));
        w = unsafe { GetAncestor(w, GA_PARENT) };
    }
    out
}

/// Not needed: the corners it is for are blended by Windows (`SMOOTH`).
pub fn sample_pixel(_xid: u64, _x: i32, _y: i32) -> Option<u32> {
    None
}

/// What the page window `xid` shows now, from the screen: see the Linux one. The caller has
/// looked that no panel is over it.
pub fn picture(xid: u64, to_w: usize, to_h: usize) -> Option<(Vec<u8>, usize, usize)> {
    if !viewable(xid) || super::platform::foreign_active() {
        return None;
    }
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(h(xid), &mut r);
        let (pw, ph) = (r.right - r.left, r.bottom - r.top);
        if pw < 16 || ph < 16 {
            return None;
        }
        let (left, cw, ch) = crate::tabs::thumbs::part(pw as usize, ph as usize, to_w, to_h);
        let w = cw.min(to_w * 4);
        let hh = (ch * w / cw).max(1);
        let mut to = Bitmap::new(w as i32, hh as i32)?;
        let screen = GetDC(std::ptr::null_mut());
        SetStretchBltMode(to.dc, HALFTONE);
        let ok = StretchBlt(
            to.dc,
            0,
            0,
            w as i32,
            hh as i32,
            screen,
            r.left + left as i32,
            r.top,
            cw as i32,
            ch as i32,
            SRCCOPY,
        );
        ReleaseDC(std::ptr::null_mut(), screen);
        GdiFlush();
        (ok != 0).then(|| {
            let px = to.pixels().iter().flat_map(|p| p.to_le_bytes()).collect();
            (px, w, hh)
        })
    }
}

/// Put the `rects` (x, y, w, h) of a premultiplied BGRA frame `fw` x `fh` into the window. What the
/// frame leaves see-through stays so with `alpha`, else it is drawn over the colour `backdrop`.
pub fn put(
    xid: u64,
    alpha: bool,
    backdrop: u32,
    frame: &[u8],
    fw: i32,
    fh: i32,
    rects: &[(i32, i32, i32, i32)],
) {
    put_at(xid, alpha, backdrop, frame, fw, fh, rects, (0, 0));
}

/// The same with the frame's top left at `at` in the window.
pub fn put_at(
    xid: u64,
    alpha: bool,
    backdrop: u32,
    frame: &[u8],
    fw: i32,
    fh: i32,
    rects: &[(i32, i32, i32, i32)],
    at: (i32, i32),
) {
    let Some(win) = win(xid) else { return };
    if fw <= 0 || frame.len() < (fw * fh * 4) as usize {
        return;
    }
    let (w, h) = win.size.get();
    let mut dirty: Option<(i32, i32, i32, i32)> = None;
    {
        let mut to = win.frame.borrow_mut();
        for (x, y, rw, rh) in rects.iter().copied() {
            // In window coordinates, cut to the frame and to the window.
            let x0 = (x.max(0) + at.0).max(0);
            let y0 = (y.max(0) + at.1).max(0);
            let x1 = ((x + rw).min(fw) + at.0).min(w);
            let y1 = ((y + rh).min(fh) + at.1).min(h);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            for row in y0..y1 {
                let from = (((row - at.1) * fw + x0 - at.0) * 4) as usize;
                let line = &frame[from..from + ((x1 - x0) * 4) as usize];
                let into = &mut to[(row * w + x0) as usize..(row * w + x1) as usize];
                for (p, b) in into.iter_mut().zip(line.as_chunks::<4>().0) {
                    *p = u32::from_le_bytes(*b);
                    if !alpha && b[3] != 255 {
                        *p = over(*p, backdrop);
                    }
                }
            }
            dirty = Some(match dirty {
                None => (x0, y0, x1, y1),
                Some(d) => (d.0.min(x0), d.1.min(y0), d.2.max(x1), d.3.max(y1)),
            });
        }
    }
    if dirty.is_some() {
        show_frame(&win, dirty);
    }
}

/// The premultiplied pixel `p` drawn over the colour `under` (0xRRGGBB).
fn over(p: u32, under: u32) -> u32 {
    let left = 255 - (p >> 24);
    let part = |shift: u32| {
        let (top, bottom) = (p >> shift & 0xff, under >> shift & 0xff);
        (top + (bottom * left + 127) / 255).min(255) << shift
    };
    0xff00_0000 | part(16) | part(8) | part(0)
}

/// Fill the window with the colour `rgb` (0xRRGGBB).
pub fn fill(xid: u64, rgb: u32) {
    if let Some(win) = win(xid) {
        win.frame.borrow_mut().fill(0xff00_0000 | rgb);
        show_frame(&win, None);
    }
}

/// A page is a drop target of its own here: nothing passes drags on to it.
pub fn start_relay(_top: u64) {}
pub fn set_relay_page(_page: u64) {}

/// Whether the panel takes the drag where it is now (`droptarget.rs`).
pub fn dnd_status(xid: u64, _src: u64, accept: bool) {
    crate::droptarget::status(xid, accept);
}
/// Windows was told at the drop.
pub fn dnd_finished(_xid: u64, _src: u64, _accepted: bool) {}

/// Chromium's animation for a new download is a Linux matter (a popup of its own there).
pub fn expect_download_animation() {}

const STAY: u32 = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;

fn stack(xid: u64, after: HWND, more: u32) {
    unsafe { SetWindowPos(h(xid), after, 0, 0, 0, 0, STAY | more) };
}

/// The children of `host`, top to bottom.
fn children(host: u64) -> Vec<HWND> {
    let mut out = Vec::new();
    let mut c = unsafe { GetWindow(h(host), GW_CHILD) };
    while !c.is_null() && out.len() < 10_000 {
        out.push(c);
        c = unsafe { GetWindow(c, GW_HWNDNEXT) };
    }
    out
}

/// How long the page shown before stays in front of the next one. A page that was hidden is white
/// until Chromium has drawn it again: two to four frames.
const COVER_MS: i64 = 75;
/// When it is hidden: some time after the next one came to the front, which may turn white again
/// when a window over it goes.
const LEAVE_MS: i64 = 180;

thread_local! {
    /// The page being shown behind the one it replaces (`show_child`), until `unmap` was told.
    static COVERED: Cell<u64> = const { Cell::new(0) };
    /// The pages that go once the next one is drawn, and which `unmap` said so.
    static LEAVING: RefCell<HashMap<u64, u32>> = RefCell::new(HashMap::new());
}

/// Show a page's window above the other pages (the panels are above the whole window): behind the
/// one it replaces first, which `unmap` hides a moment later.
pub fn show_child(xid: u64) {
    LEAVING.with(|l| l.borrow_mut().remove(&xid));
    let visible = |w: HWND| unsafe { GetWindowLongPtrW(w, GWL_STYLE) } as u32 & WS_VISIBLE != 0;
    let kind = class(h(xid));
    let front = (!visible(h(xid)))
        .then(|| children(id(unsafe { GetParent(h(xid)) })))
        .and_then(|all| all.into_iter().find(|w| visible(*w) && class(*w) == kind));
    let Some(front) = front else {
        return stack(xid, HWND_TOP, SWP_SHOWWINDOW);
    };
    stack(xid, front, SWP_SHOWWINDOW);
    COVERED.with(|c| c.set(xid));
    crate::bridge::post_ui(|| COVERED.with(|c| c.set(0)));
    crate::bridge::post_ui_delayed(COVER_MS, move || {
        // Not when yet another page is shown by now.
        if visible(h(xid)) && !LEAVING.with(|l| l.borrow().contains_key(&xid)) {
            stack(xid, HWND_TOP, 0);
        }
    });
}

/// The window's class.
fn class(w: HWND) -> Vec<u16> {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(w, name.as_mut_ptr(), name.len() as i32) };
    name[..n.max(0) as usize].to_vec()
}

/// Any child of `host` that is not a page (`ours`) goes below them all: Chromium makes one to draw
/// the window's own contents in.
pub fn sink_foreign(host: u64, ours: &[u64]) {
    let all = children(host);
    let known = |c: &HWND| ours.contains(&id(*c));
    let Some(last) = all.iter().rposition(known) else {
        return;
    };
    for c in all[..last].iter().filter(|c| !known(c)) {
        stack(id(*c), HWND_BOTTOM, 0);
    }
}

pub fn destroy(xid: u64) {
    forget(xid);
    unsafe { DestroyWindow(h(xid)) };
}

/// Drop what is kept for the window (it is gone, or going).
pub fn forget(xid: u64) {
    crate::droptarget::revoke(xid);
    let gone = WINS.with(|w| w.borrow_mut().remove(&xid));
    if let Some(keys) = gone.map(|w| w.keys).filter(|k| !k.is_null()) {
        unsafe { DestroyWindow(keys) };
    }
}

/// Move and resize a window, in its parent's coordinates (the screen's for one with none).
pub fn place(xid: u64, x: i32, y: i32, w: i32, hh: i32, _hints: bool) {
    let (w, hh) = (w.max(1), hh.max(1));
    let win = win(xid);
    let (x0, y0) = match win.as_ref().filter(|w| w.embed) {
        Some(win) => {
            win.at.set((x, y));
            origin(win.host.get())
        }
        None => (0, 0),
    };
    unsafe {
        SetWindowPos(
            h(xid),
            std::ptr::null_mut(),
            x0 + x,
            y0 + y,
            w,
            hh,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )
    };
    if let Some(win) = win {
        resize(&win, w, hh);
        cut(&win);
    }
}

/// Move a page into another of Rimba's windows, hidden, at its top left.
pub fn reparent_page(xid: u64, parent: u64) {
    unmap(xid);
    reparent(xid, parent, 0, 0);
}

pub fn reparent(xid: u64, parent: u64, x: i32, y: i32) {
    if let Some(win) = win(xid) {
        win.host.set(h(parent));
        win.at.set((x, y));
        unsafe {
            SetWindowLongPtrW(win.hwnd, GWLP_HWNDPARENT, parent as isize);
            if !win.keys.is_null() {
                SetParent(win.keys, h(parent));
            }
        }
        return follow(h(parent));
    }
    unsafe {
        SetParent(h(xid), h(parent));
        SetWindowPos(
            h(xid),
            HWND_TOP,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

/// The window it belongs to (its owner) changed.
pub fn set_transient(xid: u64, parent: u64) {
    if win(xid).is_some_and(|w| !w.embed) {
        unsafe {
            if GetWindowLongPtrW(h(xid), GWLP_HWNDPARENT) != parent as isize {
                SetWindowLongPtrW(h(xid), GWLP_HWNDPARENT, parent as isize);
            }
        }
    }
}

pub fn map(xid: u64) {
    if let Some(win) = win(xid) {
        win.shown.set(true);
    }
    stack(xid, std::ptr::null_mut(), SWP_NOZORDER | SWP_SHOWWINDOW);
}

/// Hide the window. For a page's this is what tells Chromium that nobody sees it. The keyboard
/// stays where it is until Rimba moves it (`panel::hide`): `ShowWindow` would hand it to the
/// main window at once, in the middle of whatever Rimba is doing.
pub fn unmap(xid: u64) {
    if let Some(win) = win(xid) {
        win.shown.set(false);
    } else if COVERED.with(Cell::get) != 0 {
        let turn = LEAVING.with(|l| {
            let mut l = l.borrow_mut();
            let turn = l.get(&xid).map_or(0, |t| t.wrapping_add(1));
            l.insert(xid, turn);
            turn
        });
        return crate::bridge::post_ui_delayed(LEAVE_MS, move || {
            if LEAVING.with(|l| l.borrow().get(&xid) == Some(&turn)) {
                LEAVING.with(|l| l.borrow_mut().remove(&xid));
                stack(xid, std::ptr::null_mut(), SWP_NOZORDER | SWP_HIDEWINDOW);
            }
        });
    }
    stack(xid, std::ptr::null_mut(), SWP_NOZORDER | SWP_HIDEWINDOW);
}

/// Linux needs a mark besides `unmap`; Windows does not.
pub fn set_net_hidden(_xid: u64, _hidden: bool) {}

/// Above the other panels, and no higher: another program's window over Rimba stays there.
pub fn raise(xid: u64) {
    if !is_ours(xid) {
        return stack(xid, HWND_TOP, 0);
    }
    let above = |w: HWND| unsafe { GetWindow(w, GW_HWNDPREV) };
    let (mut w, mut top) = (above(h(xid)), None);
    while !w.is_null() {
        if is_ours(id(w)) {
            top = Some(w);
        }
        w = above(w);
    }
    let Some(top) = top else { return };
    let after = above(top);
    // Placed after an always-on-top window it could become one.
    let ex = unsafe { GetWindowLongPtrW(after, GWL_EXSTYLE) } as u32;
    let after = if after.is_null() || ex & WS_EX_TOPMOST != 0 {
        HWND_TOP
    } else {
        after
    };
    stack(xid, after, 0);
}

/// Windows already keeps it above `parent`, its owner; this puts it above the others it owns.
pub fn raise_above(xid: u64, _parent: u64) {
    raise(xid);
}

/// Cut the window to `rects`: `bounding` is what is drawn, otherwise what takes the pointer.
pub fn set_shape(xid: u64, bounding: bool, rects: &mut [XRectangle]) {
    let Some(win) = win(xid) else { return };
    let to = Some(rects.to_vec());
    if !bounding {
        *win.input.borrow_mut() = to;
        // A window no part of which takes the pointer lets it through to any window behind.
        unsafe {
            let ex = GetWindowLongPtrW(win.hwnd, GWL_EXSTYLE);
            let through = WS_EX_TRANSPARENT as isize;
            let new = if rects.is_empty() {
                ex | through
            } else {
                ex & !through
            };
            if new != ex {
                SetWindowLongPtrW(win.hwnd, GWL_EXSTYLE, new);
            }
        }
        return;
    }
    if *win.shape.borrow() != to {
        *win.shape.borrow_mut() = to;
        show_frame(&win, None);
    }
}

/// Whether the pointer at `x`, `y` is on the window (else on what is behind it).
fn takes(win: &Win, x: i32, y: i32) -> bool {
    let on = |rects: &Option<Vec<XRectangle>>| {
        rects.as_ref().is_none_or(|r| {
            r.iter().any(|r| {
                let (rx, ry) = (r.x as i32, r.y as i32);
                x >= rx && y >= ry && x < rx + r.width as i32 && y < ry + r.height as i32
            })
        })
    };
    let (x0, y0, x1, y1) = win.part.get();
    let inside = x >= x0 && y >= y0 && x < x1 && y < y1;
    inside && on(&win.shape.borrow()) && on(&win.input.borrow())
}

/// The system's cursor for an X cursor theme name.
fn system_cursor(name: &str) -> HCURSOR {
    let id = match name {
        "pointer" => IDC_HAND,
        "text" => IDC_IBEAM,
        "top_left_corner" | "bottom_right_corner" => IDC_SIZENWSE,
        "top_right_corner" | "bottom_left_corner" => IDC_SIZENESW,
        "left_side" | "right_side" | "col-resize" | "sb_h_double_arrow" => IDC_SIZEWE,
        "top_side" | "bottom_side" | "row-resize" | "sb_v_double_arrow" => IDC_SIZENS,
        _ => IDC_ARROW,
    };
    unsafe { LoadCursorW(std::ptr::null_mut(), id) }
}

pub fn set_cursor(xid: u64, name: &str) {
    let Some(win) = win(xid) else { return };
    let cursor = system_cursor(name);
    if win.cursor.replace(cursor) != cursor && win.inside.get() {
        unsafe { SetCursor(cursor) };
    }
}

pub fn focus(xid: u64) {
    let keys = win(xid).map(|w| w.keys).filter(|k| !k.is_null());
    unsafe { SetFocus(keys.unwrap_or(h(xid))) };
}

pub fn activate(xid: u64) {
    unsafe { SetForegroundWindow(h(xid)) };
    focus(xid);
}

/// What was being composed is dropped with the keyboard; it needs nothing when it comes.
pub fn ime_focus(xid: u64, on: bool) {
    if let Some(win) = win(xid).filter(|w| !on && w.composing.get()) {
        ime::cancel(win.keys);
    }
}

pub fn set_ime_spot(xid: u64, x: i32, y: i32) {
    let Some(win) = win(xid) else { return };
    // From the panel's corner to that of the window its keyboard is in (the host's).
    let (px, py) = win.at.get();
    win.spot.set((x + px, y + py));
    if win.composing.get() {
        ime::place(win.keys, win.spot.get());
    }
}

/// Move (`direction` 8) or resize (0-7, clockwise from the top left) `top` with the pointer, while
/// its left button is down. Posted, not sent: Windows moves a window in a loop of its own, and
/// inside a task of Chromium's no other task (the panels' drawing) would run until it ends.
pub fn wm_move_resize(top: u64, direction: i32) {
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let left = if swapped { VK_RBUTTON } else { VK_LBUTTON };
    if unsafe { GetAsyncKeyState(left as i32) } >= 0 {
        return;
    }
    let command = match direction {
        0 => SC_SIZE + WMSZ_TOPLEFT,
        1 => SC_SIZE + WMSZ_TOP,
        2 => SC_SIZE + WMSZ_TOPRIGHT,
        3 => SC_SIZE + WMSZ_RIGHT,
        4 => SC_SIZE + WMSZ_BOTTOMRIGHT,
        5 => SC_SIZE + WMSZ_BOTTOM,
        6 => SC_SIZE + WMSZ_BOTTOMLEFT,
        7 => SC_SIZE + WMSZ_LEFT,
        _ => SC_MOVE + HTCAPTION,
    };
    unsafe {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        // The loop takes the button's release, so the panel that was pressed hears of it now.
        let holder = GetCapture();
        ReleaseCapture();
        if is_ours(id(holder)) {
            let mut at = p;
            ScreenToClient(holder, &mut at);
            send(Ev::Button {
                xid: id(holder),
                x: at.x,
                y: at.y,
                button: 1,
                press: false,
                state: 256,
                time: GetMessageTime() as u32 as u64,
            });
        }
        let at = (p.y as u16 as LPARAM) << 16 | p.x as u16 as LPARAM;
        PostMessageW(h(top), WM_SYSCOMMAND, command as WPARAM, at);
    }
}

/// The resize edges of the frameless window `top` (`w` x `hh`): see the Linux one. Windows made of
/// almost nothing (alpha 1 of 255), so that they take the pointer and nobody sees them.
pub fn set_edges(top: u64, w: i32, hh: i32, on: bool) {
    const NAMES: [&str; 8] = [
        "top_left_corner",
        "top_side",
        "top_right_corner",
        "right_side",
        "bottom_right_corner",
        "bottom_side",
        "bottom_left_corner",
        "left_side",
    ];
    const EDGE: u32 = 0x0100_0000;
    if top == 0 || w <= 0 || hh <= 0 || !open() {
        return;
    }
    let (band, c) = (crate::views::px(5), crate::views::px(14));
    let parts = [
        (0, 0, c, c),
        (c, 0, w - 2 * c, band),
        (w - c, 0, c, c),
        (w - band, c, band, hh - 2 * c),
        (w - c, hh - c, c, c),
        (c, hh - band, w - 2 * c, band),
        (0, hh - c, c, c),
        (0, c, band, hh - 2 * c),
    ];
    let (of, mut edges) = EDGES.with(|e| e.borrow().clone());
    if of != top || edges.is_empty() {
        edges.into_iter().for_each(destroy);
        edges = (0..8)
            .filter_map(|k| {
                let (x, y, w, h) = parts[k];
                let spec = Spec {
                    title: "Rimba resize edge",
                    parent: top,
                    composited: false,
                    x,
                    y,
                    w,
                    h,
                    focusable: false,
                    override_redirect: false,
                    keys: false,
                    dnd: false,
                    embed: true,
                };
                let xid = make(&spec, Some(k as i32))?;
                set_cursor(xid, NAMES[k]);
                Some(xid)
            })
            .collect();
        EDGES.with(|e| *e.borrow_mut() = (top, edges.clone()));
    }
    for (xid, (x, y, w, h)) in edges.into_iter().zip(parts) {
        place(xid, x, y, w, h, false);
        if let Some(win) = win(xid).filter(|w| w.frame.borrow().first() != Some(&EDGE)) {
            win.frame.borrow_mut().fill(EDGE);
            show_frame(&win, None);
        }
        if on {
            map(xid);
            raise(xid);
        } else {
            unmap(xid);
        }
    }
}

pub fn raise_edges() {
    let edges = EDGES.with(|e| e.borrow().1.clone());
    edges.into_iter().for_each(raise);
}

// ------------------------------------------------------------------------ what happens in them

/// The keys and buttons held now, as X counts them (`panel::modifiers` reads that).
fn state() -> u32 {
    let down = |vk: u16| unsafe { GetKeyState(vk as i32) } < 0;
    let on = |vk: u16| unsafe { GetKeyState(vk as i32) } & 1 != 0;
    let mut s = 0;
    for (set, bit) in [
        (down(VK_SHIFT), 1),
        (on(VK_CAPITAL), 2),
        (down(VK_CONTROL), 4),
        (down(VK_MENU), 8),
        (on(VK_NUMLOCK), 0x10),
        (down(VK_LBUTTON), 256),
        (down(VK_MBUTTON), 512),
        (down(VK_RBUTTON), 1024),
    ] {
        if set {
            s |= bit;
        }
    }
    s
}

/// The modifiers of a key event, as CEF counts them (`cef_event_flags_t`).
fn key_modifiers(vk: u32, lp: LPARAM) -> u32 {
    let down = |vk: u16| unsafe { GetKeyState(vk as i32) } < 0;
    let mut m = 0;
    let s = state();
    for (x, flag) in [(1, 2), (2, 1), (4, 4), (8, 8), (0x10, 256)] {
        if s & x != 0 {
            m |= flag;
        }
    }
    if down(VK_LWIN) || down(VK_RWIN) {
        m |= 128; // the Windows key ("command")
    }
    let extended = lp >> 24 & 1 != 0;
    // The keypad: its digits and signs, its Enter, and its arrows without Num Lock.
    let keypad = matches!(vk, 0x60..=0x6f)
        || (vk == 0x0d && extended)
        || (matches!(vk, 0x0c | 0x21..=0x28 | 0x2d | 0x2e) && !extended);
    if keypad {
        m |= 512;
    }
    match vk as u16 {
        VK_SHIFT => m |= if down(VK_LSHIFT) { 1024 } else { 2048 },
        VK_CONTROL | VK_MENU => m |= if extended { 2048 } else { 1024 },
        _ => {}
    }
    m
}

/// CEF's event for a key message. Windows says what a key types in a message of its own
/// (WM_CHAR), dead keys and AltGr included. None for what no page should get.
fn key_event(msg: u32, wp: WPARAM, lp: LPARAM) -> Option<KeyEvent> {
    let system = matches!(msg, WM_SYSKEYDOWN | WM_SYSKEYUP | WM_SYSCHAR);
    let char = matches!(msg, WM_CHAR | WM_SYSCHAR);
    // A shortcut's control character (Ctrl+T types 0x14) is no text.
    if char && (wp < 0x20 && wp != 0x0d || wp == 0x7f) {
        return None;
    }
    let mut modifiers = key_modifiers(if char { 0 } else { wp as u32 }, lp);
    // AltGr is Ctrl+Alt to Windows: a character that needs both was typed, not commanded.
    if char && unsafe { GetKeyState(VK_RMENU as i32) } < 0 {
        let needs = unsafe { VkKeyScanExW(wp as u16, GetKeyboardLayout(0)) } >> 8;
        if needs & 6 == 6 {
            modifiers = modifiers & !(4 | 8) | 4096;
        }
    }
    let character = if char { wp as u16 } else { 0 };
    Some(KeyEvent {
        type_: match msg {
            WM_KEYDOWN | WM_SYSKEYDOWN => KeyEventType::RAWKEYDOWN,
            WM_KEYUP | WM_SYSKEYUP => KeyEventType::KEYUP,
            _ => KeyEventType::CHAR,
        },
        modifiers,
        windows_key_code: wp as i32,
        native_key_code: lp as i32,
        is_system_key: system as i32,
        character,
        unmodified_character: character,
        ..Default::default()
    })
}

fn at(lp: LPARAM) -> (i32, i32) {
    (lp as i16 as i32, (lp >> 16) as i16 as i32)
}

/// The panels' window procedure. It only posts (see the top of this file).
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xid = id(hwnd);
    let default = || unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    let Some(win) = win(xid) else {
        return default();
    };
    match msg {
        WM_NCHITTEST => {
            let (x, y) = at(lp);
            let mut p = POINT { x, y };
            unsafe { ScreenToClient(hwnd, &mut p) };
            if takes(&win, p.x, p.y) {
                HTCLIENT as LRESULT
            } else {
                HTTRANSPARENT as LRESULT
            }
        }
        WM_SETCURSOR => {
            unsafe { SetCursor(win.cursor.get()) };
            1
        }
        // A press on a panel in the window brings the window to the front, never the panel alone.
        WM_MOUSEACTIVATE => {
            let host = id(win.host.get());
            if win.embed && unsafe { GetForegroundWindow() } != h(host) {
                bridge::post_ui(move || {
                    unsafe { SetForegroundWindow(h(host)) };
                });
            }
            MA_NOACTIVATE as LRESULT
        }
        WM_MOUSEMOVE => {
            let (x, y) = at(lp);
            if !win.inside.replace(true) {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe { TrackMouseEvent(&mut track) };
                let (enter, state) = (true, state());
                send(Ev::Crossing {
                    xid,
                    x,
                    y,
                    enter,
                    state,
                });
            }
            let state = state();
            send(Ev::Motion { xid, x, y, state });
            0
        }
        WM_MOUSELEAVE => {
            win.inside.set(false);
            let mut p = POINT { x: 0, y: 0 };
            unsafe {
                GetCursorPos(&mut p);
                ScreenToClient(hwnd, &mut p);
            }
            send(Ev::Crossing {
                xid,
                x: p.x,
                y: p.y,
                enter: false,
                state: state(),
            });
            0
        }
        WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN | WM_LBUTTONUP | WM_MBUTTONUP
        | WM_RBUTTONUP => {
            let press = matches!(msg, WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN);
            if let Some(direction) = win.edge {
                if msg == WM_LBUTTONDOWN {
                    let top = id(win.host.get());
                    bridge::post_ui(move || wm_move_resize(top, direction));
                }
                return 0;
            }
            let button = match msg {
                WM_LBUTTONDOWN | WM_LBUTTONUP => 1,
                WM_MBUTTONDOWN | WM_MBUTTONUP => 2,
                _ => 3,
            };
            // X gives the state before the press or release; Windows the one after.
            let bit = 128 << button;
            let state = if press { state() & !bit } else { state() | bit };
            // The drag of a tab goes on outside the panel, as X has it by itself.
            unsafe {
                if press {
                    SetCapture(hwnd);
                } else if state & (256 | 512 | 1024) & !bit == 0 {
                    ReleaseCapture();
                }
            }
            let (x, y) = at(lp);
            send(Ev::Button {
                xid,
                x,
                y,
                button,
                press,
                state,
                time: unsafe { GetMessageTime() } as u32 as u64,
            });
            0
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let (x, y) = at(lp);
            let mut p = POINT { x, y };
            unsafe { ScreenToClient(hwnd, &mut p) };
            let turned = (wp >> 16) as i16 as i32;
            let s = state();
            // Shift and the wheel scroll sideways.
            let (dx, dy) = match msg {
                WM_MOUSEHWHEEL => (-turned, 0),
                _ if s & 1 != 0 => (turned, 0),
                _ => (0, turned),
            };
            send(Ev::Wheel {
                xid,
                x: p.x,
                y: p.y,
                dx,
                dy,
                state: s,
            });
            0
        }
        // Hidden under the pointer (its window was minimised): Windows may never say that the pointer
        // left, and the button that was pressed stayed lit.
        WM_SHOWWINDOW if wp == 0 => {
            if win.inside.replace(false) {
                send(Ev::Crossing {
                    xid,
                    x: -1,
                    y: -1,
                    enter: false,
                    state: 0,
                });
            }
            default()
        }
        // Nobody closes a panel alone.
        WM_CLOSE => 0,
        WM_NCDESTROY => {
            // Its owner went, and it with it (`destroy` has forgotten the window before this).
            forget(xid);
            send(Ev::Destroyed { xid });
            default()
        }
        _ => default(),
    }
}

/// The procedure of the windows that take the keyboard for the panels: keys, the input method and
/// the focus itself, told as the panel's.
unsafe extern "system" fn key_procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let default = || unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    let Some(win) = panel_of(hwnd) else {
        return default();
    };
    let xid = id(win.hwnd);
    match msg {
        // Alt+F4 and Alt+Space are the window's.
        WM_SYSKEYDOWN if wp == VK_F4 as WPARAM => {
            let host = win.host.get();
            unsafe { PostMessageW(host, WM_SYSCOMMAND, SC_CLOSE as WPARAM, 0) };
            0
        }
        WM_SYSCHAR if wp == 0x20 => {
            let host = win.host.get();
            unsafe { PostMessageW(host, WM_SYSCOMMAND, SC_KEYMENU as WPARAM, 0x20) };
            0
        }
        WM_KEYDOWN | WM_KEYUP | WM_CHAR | WM_SYSKEYDOWN | WM_SYSKEYUP | WM_SYSCHAR => {
            if let Some(event) = key_event(msg, wp, lp) {
                send(Ev::NativeKey { xid, event });
            }
            0
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            let focus = msg == WM_SETFOCUS;
            send(Ev::Focus { xid, focus });
            0
        }
        WM_IME_SETCONTEXT => ime::set_context(hwnd, msg, wp, lp),
        WM_IME_STARTCOMPOSITION => {
            win.composing.set(true);
            ime::start(hwnd, win.spot.get());
            0
        }
        WM_IME_COMPOSITION => {
            ime::composition(hwnd, xid, lp).into_iter().for_each(send);
            0
        }
        WM_IME_ENDCOMPOSITION => {
            win.composing.set(false);
            ime::end();
            send(Ev::Compose { xid, text: None });
            default()
        }
        _ => default(),
    }
}

// ------------------------------------------------------------------------ the person's input

/// Counts presses of keys and buttons in Rimba's windows (`platform::input_epoch`).
static EPOCH: AtomicU64 = AtomicU64::new(0);

pub fn input_epoch() -> u64 {
    EPOCH.load(Ordering::SeqCst)
}

/// See every press in this thread's windows, the pages' included: Chromium handles those itself.
pub fn start_input_watch() {
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(true, Ordering::SeqCst) {
        return;
    }
    unsafe {
        let (thread, none) = (GetCurrentThreadId(), std::ptr::null_mut());
        let mouse = SetWindowsHookExW(WH_MOUSE, Some(mouse_hook), none, thread);
        let keys = SetWindowsHookExW(WH_KEYBOARD, Some(key_hook), none, thread);
        if mouse.is_null() || keys.is_null() {
            eprintln!(
                "[input] Windows refused the input hooks: {}",
                std::io::Error::last_os_error()
            );
        }
    }
}

/// A press on a page (or on the window beside the panels): a panel gives the keyboard back.
unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && matches!(
            wp as u32,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN
        )
    {
        EPOCH.fetch_add(1, Ordering::SeqCst);
        let on = unsafe { (*(lp as *const MOUSEHOOKSTRUCT)).hwnd };
        if !is_ours(id(on)) {
            let host = unsafe { GetAncestor(on, GA_ROOT) };
            // The child of the window the press was in: a page's window.
            let mut sub = on;
            while !sub.is_null() && sub != host {
                let up = unsafe { GetAncestor(sub, GA_PARENT) };
                if up == host {
                    break;
                }
                sub = up;
            }
            let (host, sub) = (id(host), if sub == host { 0 } else { id(sub) });
            send(Ev::HostClick { host, sub });
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) }
}

unsafe extern "system" fn key_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Bit 31: the key goes up; bit 30: it was down before (it repeats).
    if code == HC_ACTION as i32 && lp >> 30 & 3 == 0 {
        EPOCH.fetch_add(1, Ordering::SeqCst);
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) }
}

/// The main window got a child it did not have: the panels go back above it.
pub fn host_changed() {
    static PENDING: AtomicBool = AtomicBool::new(false);
    if !PENDING.swap(true, Ordering::SeqCst) {
        bridge::post_ui(|| {
            PENDING.store(false, Ordering::SeqCst);
            crate::panel::x_event(Ev::HostRestack);
        });
    }
}

/// Rimba's own top-level windows that are shown, bottom to top.
pub fn stacking() -> Vec<u64> {
    unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> i32 {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == GetCurrentProcessId() && IsWindowVisible(hwnd) != 0 {
                (*(out as *mut Vec<u64>)).push(id(hwnd));
            }
        }
        1
    }
    let mut out: Vec<u64> = Vec::new();
    unsafe { EnumWindows(Some(each), &raw mut out as LPARAM) };
    out.reverse();
    out
}
