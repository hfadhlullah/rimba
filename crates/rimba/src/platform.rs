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
        window.set_position(Some(&Point { x: wx + pointer_x - px, y: wy + pointer_y - py }));
    }
}

pub fn end_window_drag() {
    DRAG.set(None);
}
