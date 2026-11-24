//! Window moves for the frameless window.
//!
//! Workaround (see 03-impl.md): the sidebar is an overlay view, and `-webkit-app-region`
//! drag regions are not honoured for overlays. The interface reports pointer-down and
//! pointer-move over its empty areas and Rust moves the window itself. This works on X11
//! and XWayland; native Wayland will need `xdg_toplevel.move` instead.

use cef::*;
use std::cell::Cell;

thread_local! {
    /// Pointer and window position at the start of a drag.
    static DRAG: Cell<Option<((i32, i32), (i32, i32))>> = const { Cell::new(None) };
}

pub fn begin_window_drag(window: &Window, pointer_x: i32, pointer_y: i32) {
    let b = window.bounds_in_screen();
    DRAG.set(Some(((pointer_x, pointer_y), (b.x, b.y))));
}

pub fn drag_window_to(window: &Window, pointer_x: i32, pointer_y: i32) {
    if let Some(((px, py), (wx, wy))) = DRAG.get() {
        window.set_position(Some(&Point {
            x: wx + pointer_x - px,
            y: wy + pointer_y - py,
        }));
    }
}

pub fn end_window_drag() {
    DRAG.set(None);
}

/// Pointer position on screen (X11 / XWayland), for the hidden sidebar's hover strip: an
/// overlay view cannot be transparent, so the strip is detected by polling, not by a view.
#[cfg(target_os = "linux")]
pub fn pointer_position() -> Option<(i32, i32)> {
    use x11_dl::xlib::*;
    let display = get_xdisplay();
    if display.is_null() {
        return None;
    }
    let xlib = Xlib::open().ok()?;
    let display = display as *mut Display;
    unsafe {
        let root = (xlib.XDefaultRootWindow)(display);
        let (mut r, mut c) = (0, 0);
        let (mut rx, mut ry, mut wx, mut wy, mut mask) = (0, 0, 0, 0, 0);
        (xlib.XQueryPointer)(
            display, root, &mut r, &mut c, &mut rx, &mut ry, &mut wx, &mut wy, &mut mask,
        );
        Some((rx, ry))
    }
}

#[cfg(not(target_os = "linux"))]
pub fn pointer_position() -> Option<(i32, i32)> {
    None
}
