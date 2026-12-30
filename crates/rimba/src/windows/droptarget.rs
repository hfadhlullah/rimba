//! Drags from pages and from other programs onto a panel (the Save zone): what XDND is on X11. The
//! panel's window is an OLE drop target; what the drag carries is read when it enters and sent to
//! the panel as the same events X11 sends (`Ev::DndEnter` ...).
//!
//! Windows calls the target on the UI thread, from inside the loop that carries the drag. As in the
//! window procedures, nothing here calls the panels: they get their events posted (that loop runs
//! posted tasks, Chromium asks for it), and what they answer (`status`) is what the next call
//! tells Windows.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{E_NOINTERFACE, E_POINTER, HWND, POINT, POINTL, RECT, S_OK};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_HGLOBAL,
};
use windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Ole::{
    CF_HDROP, CF_UNICODETEXT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, OleInitialize,
    RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows_sys::Win32::UI::Shell::DragQueryFileW;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows_sys::core::{GUID, HRESULT};

use crate::surface::{DndData, Ev};

/// A picture's html can carry the picture itself; more than this is not a drag worth reading.
const MOST: usize = 32 << 20;

const IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const IDROPTARGET: GUID = GUID::from_u128(0x00000122_0000_0000_c000_000000000046);
const DRAG_DROP_HELPER: GUID = GUID::from_u128(0x4657278a_411b_11d2_839a_00c04fd918d0);
const IDROPTARGETHELPER: GUID = GUID::from_u128(0x4657278b_411b_11d2_839a_00c04fd918d0);

type This = *mut c_void;

/// IDropTarget's functions, in its order.
#[repr(C)]
struct Functions {
    query: unsafe extern "system" fn(This, *const GUID, *mut This) -> HRESULT,
    add_ref: unsafe extern "system" fn(This) -> u32,
    release: unsafe extern "system" fn(This) -> u32,
    enter: unsafe extern "system" fn(This, This, u32, POINTL, *mut u32) -> HRESULT,
    over: unsafe extern "system" fn(This, u32, POINTL, *mut u32) -> HRESULT,
    leave: unsafe extern "system" fn(This) -> HRESULT,
    drop: unsafe extern "system" fn(This, This, u32, POINTL, *mut u32) -> HRESULT,
}

static FUNCTIONS: Functions = Functions {
    query,
    add_ref,
    release,
    enter,
    over,
    leave,
    drop: dropped,
};

/// The start of IDataObject's functions: all that is called of it.
#[repr(C)]
struct DataFunctions {
    _unknown: [usize; 3],
    get: unsafe extern "system" fn(This, *const FORMATETC, *mut STGMEDIUM) -> HRESULT,
}

/// IDropTargetHelper: it draws the picture under the pointer over our window too.
#[repr(C)]
struct HelperFunctions {
    _query: usize,
    _add_ref: usize,
    release: unsafe extern "system" fn(This) -> u32,
    enter: unsafe extern "system" fn(This, HWND, This, *const POINT, u32) -> HRESULT,
    leave: unsafe extern "system" fn(This) -> HRESULT,
    over: unsafe extern "system" fn(This, *const POINT, u32) -> HRESULT,
    drop: unsafe extern "system" fn(This, This, *const POINT, u32) -> HRESULT,
}

/// One window's drop target: a COM object, freed when Windows and this file let go of it.
#[repr(C)]
struct Target {
    functions: *const Functions,
    count: AtomicU32,
    xid: u64,
    /// The drag over it carries something Rimba can save.
    useful: Cell<bool>,
    helper: This,
}

thread_local! {
    /// The windows that are targets, and whether the panel takes a drop where the pointer is.
    static TARGETS: RefCell<HashMap<u64, bool>> = RefCell::new(HashMap::new());
}

/// Make window `xid` take drags.
pub fn register(xid: u64) {
    unsafe {
        // Chromium has done this for its UI thread; asking again is allowed.
        OleInitialize(std::ptr::null());
        let mut helper: This = std::ptr::null_mut();
        CoCreateInstance(
            &DRAG_DROP_HELPER,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IDROPTARGETHELPER,
            &mut helper,
        );
        let target = Box::into_raw(Box::new(Target {
            functions: &FUNCTIONS,
            count: AtomicU32::new(1),
            xid,
            useful: Cell::new(false),
            helper,
        }));
        let refused = RegisterDragDrop(xid as usize as HWND, target.cast());
        if refused == S_OK {
            TARGETS.with(|t| t.borrow_mut().insert(xid, true));
        } else {
            eprintln!("[drop] Windows refused the drop target: {refused:#x}");
        }
        release(target.cast());
    }
}

/// Before the window goes: Windows lets go of its target.
pub fn revoke(xid: u64) {
    if TARGETS.with(|t| t.borrow_mut().remove(&xid)).is_some() {
        unsafe { RevokeDragDrop(xid as usize as HWND) };
    }
}

/// The panel says whether it takes a drop where the pointer is now.
pub fn status(xid: u64, takes: bool) {
    TARGETS.with(|t| {
        if let Some(v) = t.borrow_mut().get_mut(&xid) {
            *v = takes;
        }
    });
}

fn send(ev: Ev) {
    crate::bridge::post_ui(move || crate::panel::x_event(ev));
}

impl Target {
    /// What Windows shows and does here. A copy, or a link where the source allows only that:
    /// never a move, the page would take its own away.
    fn effect(&self, allowed: u32) -> u32 {
        let takes = TARGETS.with(|t| t.borrow().get(&self.xid).copied().unwrap_or(false));
        if !takes || !self.useful.get() {
            DROPEFFECT_NONE
        } else if allowed & DROPEFFECT_COPY != 0 {
            DROPEFFECT_COPY
        } else {
            allowed & DROPEFFECT_LINK
        }
    }

    /// Tell the panel where the pointer is, in its window.
    fn at(&self, p: POINTL) {
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe { GetWindowRect(self.xid as usize as HWND, &mut r) };
        send(Ev::DndPos {
            xid: self.xid,
            src: 0,
            x: p.x - r.left,
            y: p.y - r.top,
        });
    }

    fn helper(&self) -> Option<&HelperFunctions> {
        (!self.helper.is_null())
            .then(|| unsafe { &**(self.helper as *const *const HelperFunctions) })
    }
}

/// SAFETY: every call comes from Windows with a `This` that `register` made and that is still counted.
unsafe fn of<'a>(this: This) -> &'a Target {
    unsafe { &*(this as *const Target) }
}

unsafe extern "system" fn query(this: This, iid: *const GUID, out: *mut This) -> HRESULT {
    if iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    let same = |a: &GUID, b: &GUID| {
        (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
    };
    unsafe {
        if same(&*iid, &IUNKNOWN) || same(&*iid, &IDROPTARGET) {
            add_ref(this);
            *out = this;
            S_OK
        } else {
            *out = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn add_ref(this: This) -> u32 {
    unsafe { of(this) }.count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn release(this: This) -> u32 {
    let left = unsafe { of(this) }.count.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        let target = unsafe { Box::from_raw(this as *mut Target) };
        if let Some(h) = target.helper() {
            unsafe { (h.release)(target.helper) };
        }
    }
    left
}

unsafe extern "system" fn enter(
    this: This,
    data: This,
    _keys: u32,
    p: POINTL,
    effect: *mut u32,
) -> HRESULT {
    let t = unsafe { of(this) };
    let read = unsafe { read(data) };
    t.useful.set(
        [&read.uris, &read.moz, &read.html, &read.text]
            .iter()
            .any(|s| !s.is_empty())
            || !read.files.is_empty(),
    );
    status(t.xid, true);
    send(Ev::DndEnter {
        xid: t.xid,
        src: 0,
        data: read,
    });
    t.at(p);
    unsafe {
        *effect = t.effect(*effect);
        if let Some(h) = t.helper() {
            let p = POINT { x: p.x, y: p.y };
            (h.enter)(t.helper, t.xid as usize as HWND, data, &p, *effect);
        }
    }
    S_OK
}

unsafe extern "system" fn over(this: This, _keys: u32, p: POINTL, effect: *mut u32) -> HRESULT {
    let t = unsafe { of(this) };
    t.at(p);
    unsafe {
        *effect = t.effect(*effect);
        if let Some(h) = t.helper() {
            (h.over)(t.helper, &POINT { x: p.x, y: p.y }, *effect);
        }
    }
    S_OK
}

unsafe extern "system" fn leave(this: This) -> HRESULT {
    let t = unsafe { of(this) };
    send(Ev::DndLeave { xid: t.xid });
    if let Some(h) = t.helper() {
        unsafe { (h.leave)(t.helper) };
    }
    S_OK
}

unsafe extern "system" fn dropped(
    this: This,
    data: This,
    _keys: u32,
    p: POINTL,
    effect: *mut u32,
) -> HRESULT {
    let t = unsafe { of(this) };
    t.at(p);
    send(Ev::DndDrop { xid: t.xid, src: 0 });
    unsafe {
        *effect = t.effect(*effect);
        if let Some(h) = t.helper() {
            (h.drop)(t.helper, data, &POINT { x: p.x, y: p.y }, *effect);
        }
    }
    S_OK
}

// ------------------------------------------------------------------ what a drag carries

/// The number Windows gives a named format.
fn format(name: &'static str, kept: &'static OnceLock<u16>) -> u16 {
    *kept.get_or_init(|| {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        unsafe { RegisterClipboardFormatW(name.as_ptr()) as u16 }
    })
}

/// Run `f` on the drag's data in `format`, if it has it as a block of memory.
unsafe fn with_data<R>(
    data: This,
    format: u16,
    f: impl FnOnce(*mut c_void, &[u8]) -> R,
) -> Option<R> {
    let wanted = FORMATETC {
        cfFormat: format,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL as u32,
    };
    unsafe {
        let functions = &**(data as *const *const DataFunctions);
        let mut medium: STGMEDIUM = std::mem::zeroed();
        if format == 0 || (functions.get)(data, &wanted, &mut medium) != S_OK {
            return None;
        }
        let mut out = None;
        if medium.tymed == TYMED_HGLOBAL as u32 {
            let block = medium.u.hGlobal;
            let start = GlobalLock(block);
            if !start.is_null() {
                let size = GlobalSize(block).min(MOST);
                out = Some(f(block, std::slice::from_raw_parts(start.cast(), size)));
                GlobalUnlock(block);
            }
        }
        ReleaseStgMedium(&mut medium);
        out
    }
}

/// UTF-16 text up to its end mark.
fn utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|u| *u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

/// The part of Windows' "HTML Format" that was dragged: a header gives its place in the block, in
/// bytes.
fn html_fragment(b: &[u8]) -> String {
    let head = String::from_utf8_lossy(&b[..b.len().min(1024)]).into_owned();
    let place = |name: &str| -> Option<usize> {
        let rest = head.split(name).nth(1)?;
        rest.lines().next()?.trim().parse().ok()
    };
    let part = match (place("StartFragment:"), place("EndFragment:")) {
        (Some(from), Some(to)) if from <= to && to <= b.len() => &b[from..to],
        _ => return String::new(),
    };
    String::from_utf8_lossy(part)
        .trim_end_matches('\0')
        .to_string()
}

unsafe fn read(data: This) -> DndData {
    static HTML: OnceLock<u16> = OnceLock::new();
    static URL: OnceLock<u16> = OnceLock::new();
    static MOZ: OnceLock<u16> = OnceLock::new();
    if data.is_null() {
        return DndData::default();
    }
    let text =
        |format: u16| unsafe { with_data(data, format, |_, b| utf16(b)) }.unwrap_or_default();
    let files = unsafe {
        with_data(data, CF_HDROP, |block, _| {
            let count = DragQueryFileW(block, u32::MAX, std::ptr::null_mut(), 0);
            (0..count)
                .map(|i| {
                    let len = DragQueryFileW(block, i, std::ptr::null_mut(), 0);
                    let mut name = vec![0u16; len as usize + 1];
                    DragQueryFileW(block, i, name.as_mut_ptr(), len + 1);
                    String::from_utf16_lossy(&name[..len as usize])
                })
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
        })
    }
    .unwrap_or_default();
    DndData {
        uris: text(format("UniformResourceLocatorW", &URL)),
        moz: text(format("text/x-moz-url", &MOZ)),
        html: unsafe { with_data(data, format("HTML Format", &HTML), |_, b| html_fragment(b)) }
            .unwrap_or_default(),
        text: text(CF_UNICODETEXT),
        files,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dragged_part_of_windows_html() {
        let body = "<html><body><!--StartFragment--><b>é</b><!--EndFragment--></body></html>";
        let head = |a: usize, b: usize| {
            format!(
                "Version:0.9\r\nStartHTML:0000000105\r\nEndHTML:0000000200\r\nStartFragment:{a:010}\r\nEndFragment:{b:010}\r\n"
            )
        };
        let n = head(0, 0).len();
        let from = n + body.find("<b>").unwrap();
        let to = n + body.find("<!--End").unwrap();
        let whole = head(from, to) + body;
        assert_eq!(html_fragment(whole.as_bytes()), "<b>é</b>");
        assert_eq!(html_fragment((head(5, 99999) + body).as_bytes()), "");
        assert_eq!(html_fragment(b"nothing"), "");
        assert_eq!(utf16(&[65, 0, 66, 0, 0, 0, 67, 0]), "AB");
    }
}
