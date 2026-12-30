//! The Windows side of `xsurface.rs`: Rimba's own windows (the off-screen panels) and what it does
//! to the pages' child windows. All of it is still to be written (layered windows for the panels,
//! `SetWindowPos` for the pages, OLE drag and drop): no window is made and nothing moves, so the
//! panels stay off. Phase 1 (`first_window.rs`) needs none of it.

#![allow(clippy::too_many_arguments)]

pub use crate::surface::{DndData, Ev, Spec};

/// A piece of a window shape (the fields of X's own type, which the panels compute with).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XRectangle {
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
}

pub fn open() -> bool {
    false
}

pub fn composited() -> bool {
    false
}

pub fn create(_spec: &Spec) -> Option<u64> {
    None
}

pub fn viewable(_xid: u64) -> bool {
    false
}

pub fn is_below(_xid: u64, _other: u64) -> bool {
    false
}

pub fn focus_chain() -> Vec<u64> {
    Vec::new()
}

pub fn sample_pixel(_xid: u64, _x: i32, _y: i32) -> Option<u32> {
    None
}

pub fn picture(_xid: u64, _to_w: usize, _to_h: usize) -> Option<(Vec<u8>, usize, usize)> {
    None
}

pub fn put(
    _xid: u64,
    _composited: bool,
    _backdrop: u32,
    _frame: &[u8],
    _fw: i32,
    _fh: i32,
    _rects: &[(i32, i32, i32, i32)],
) {
}

pub fn put_at(
    _xid: u64,
    _composited: bool,
    _backdrop: u32,
    _frame: &[u8],
    _fw: i32,
    _fh: i32,
    _rects: &[(i32, i32, i32, i32)],
    _at: (i32, i32),
) {
}

pub fn start_relay(_top: u64) {}
pub fn set_relay_page(_page: u64) {}
pub fn show_child(_xid: u64) {}
pub fn sink_foreign(_host: u64, _ours: &[u64]) {}
pub fn expect_download_animation() {}
pub fn destroy(_xid: u64) {}
pub fn place(_xid: u64, _x: i32, _y: i32, _w: i32, _h: i32, _hints: bool) {}
pub fn forget(_xid: u64) {}
pub fn reparent_page(_xid: u64, _parent: u64) {}
pub fn reparent(_xid: u64, _parent: u64, _x: i32, _y: i32) {}
pub fn set_transient(_xid: u64, _parent: u64) {}
pub fn map(_xid: u64) {}
pub fn set_net_hidden(_xid: u64, _hidden: bool) {}
pub fn unmap(_xid: u64) {}
pub fn fill(_xid: u64, _rgb: u32) {}
pub fn raise(_xid: u64) {}
pub fn raise_above(_xid: u64, _parent: u64) {}
pub fn set_shape(_xid: u64, _bounding: bool, _rects: &mut [XRectangle]) {}
pub fn set_cursor(_xid: u64, _name: &str) {}
pub fn focus(_xid: u64) {}
pub fn activate(_xid: u64) {}
pub fn ime_focus(_xid: u64, _on: bool) {}
pub fn set_ime_spot(_xid: u64, _x: i32, _y: i32) {}
pub fn dnd_status(_xid: u64, _src: u64, _accept: bool) {}
pub fn dnd_finished(_xid: u64, _src: u64, _accepted: bool) {}
pub fn wm_move_resize(_top: u64, _direction: i32) {}
pub fn set_edges(_top: u64, _w: i32, _h: i32, _on: bool) {}
pub fn raise_edges() {}
