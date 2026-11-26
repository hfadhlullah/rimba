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

/// Pointer position and button state on screen (X11 / XWayland).
#[cfg(target_os = "linux")]
pub fn pointer_state() -> Option<(i32, i32, u32)> {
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
        Some((rx, ry, mask))
    }
}

#[cfg(not(target_os = "linux"))]
pub fn pointer_state() -> Option<(i32, i32, u32)> {
    None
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

// ---------------------------------------------------------------- resize by the window's edges
//
// Workaround (see 03-impl.md): the frameless window has no frame to grab, a browser view takes
// every pointer event inside its rectangle, and `-webkit-app-region` does not apply to resize.
// So eight thin input-only X windows (a 6 px band along each edge, 12 px squares at the corners)
// sit on top of the window, each with its own resize cursor. Their button presses are read on a
// separate X connection in a thread; the resize itself is done here on the UI thread, which
// follows the pointer while button 1 is down, the way the window move is done. X11 / XWayland
// only; native Wayland would need `xdg_toplevel.resize`.

#[cfg(target_os = "linux")]
mod edges {
    use super::pointer_state;
    use cef::rc::*;
    use cef::{
        ImplTask, ImplView, ImplWindow, Rect, Task, ThreadId, Window, WrapTask, post_delayed_task,
        wrap_task,
    };
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;
    use std::sync::{Mutex, OnceLock};
    use x11_dl::xlib::{
        ButtonPress, ButtonPressMask, ButtonReleaseMask, CWCursor, CWEventMask, ConfigureNotify,
        Display as XDisplay, InputOnly, MapNotify, PropertyChangeMask, PropertyNotify,
        StructureNotifyMask, UnmapNotify, XEvent, XSetWindowAttributes, Xlib,
    };

    pub const BAND: i32 = 6;
    pub const CORNER: i32 = 12;
    pub const MIN_W: i32 = 640;
    pub const MIN_H: i32 = 480;

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Edge {
        N,
        S,
        E,
        W,
        NE,
        NW,
        SE,
        SW,
    }

    pub const ALL: [Edge; 8] = [
        Edge::N,
        Edge::S,
        Edge::E,
        Edge::W,
        Edge::NE,
        Edge::NW,
        Edge::SE,
        Edge::SW,
    ];

    /// X11 cursor font shapes.
    fn shape(e: Edge) -> u32 {
        match e {
            Edge::N => 138,
            Edge::S => 16,
            Edge::W => 70,
            Edge::E => 96,
            Edge::NW => 134,
            Edge::NE => 136,
            Edge::SW => 12,
            Edge::SE => 14,
        }
    }

    /// The one X connection (locked: the event thread and the UI thread both use it), and the
    /// strips of each window by the window's X id.
    pub struct Conn {
        pub display: usize,
        pub strips: Vec<(u64, Vec<(Edge, u64)>)>,
    }

    pub static CONN: Mutex<Option<Conn>> = Mutex::new(None);

    pub struct Drag {
        pub edge: Edge,
        pub pointer: (i32, i32),
        pub start: Rect,
    }

    thread_local! {
        pub static DRAG: std::cell::RefCell<Option<Drag>> = const { std::cell::RefCell::new(None) };
    }

    fn rect_of(e: Edge, w: i32, h: i32) -> (i32, i32, u32, u32) {
        let (b, c) = (BAND, CORNER);
        let r = match e {
            Edge::N => (c, 0, w - 2 * c, b),
            Edge::S => (c, h - b, w - 2 * c, b),
            Edge::W => (0, c, b, h - 2 * c),
            Edge::E => (w - b, c, b, h - 2 * c),
            Edge::NW => (0, 0, c, c),
            Edge::NE => (w - c, 0, c, c),
            Edge::SW => (0, h - c, c, c),
            Edge::SE => (w - c, h - c, c, c),
        };
        (r.0, r.1, r.2.max(1) as u32, r.3.max(1) as u32)
    }

    /// Wakes the event thread (see `open_conn`).
    static KICK: OnceLock<UnixStream> = OnceLock::new();

    /// Dropped after the connection's lock is released: tell the event thread to look at the
    /// events this thread's own requests may have read into Xlib's queue.
    struct Kick;
    impl Drop for Kick {
        fn drop(&mut self) {
            if let Some(mut tx) = KICK.get() {
                let _ = std::io::Write::write(&mut tx, &[1]);
            }
        }
    }

    #[allow(non_upper_case_globals)]
    fn event_loop(fd: i32, mut wake: UnixStream) {
        let Ok(xlib) = Xlib::open() else { return };
        let (net_wm_state, wm_state) = {
            let Ok(guard) = CONN.lock() else { return };
            let Some(conn) = guard.as_ref() else { return };
            let display = conn.display as *mut XDisplay;
            unsafe {
                (
                    (xlib.XInternAtom)(display, c"_NET_WM_STATE".as_ptr(), 0),
                    (xlib.XInternAtom)(display, c"WM_STATE".as_ptr(), 0),
                )
            }
        };
        let wake_fd = wake.as_raw_fd();
        loop {
            let mut fds = [
                libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: wake_fd,
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            let r = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
            if r < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                return;
            }
            let mut sink = [0u8; 64];
            while wake.read(&mut sink).is_ok_and(|n| n > 0) {}
            let Ok(guard) = CONN.lock() else { return };
            let Some(conn) = guard.as_ref() else { return };
            let display = conn.display as *mut XDisplay;
            let mut follow = false;
            let mut reshape: Vec<u64> = Vec::new();
            unsafe {
                while (xlib.XPending)(display) > 0 {
                    let mut ev: XEvent = std::mem::zeroed();
                    (xlib.XNextEvent)(display, &mut ev);
                    match ev.get_type() {
                        ButtonPress => {
                            let b = ev.button;
                            if b.button == 1 {
                                let hit = conn
                                    .strips
                                    .iter()
                                    .flat_map(|(_, ids)| ids.iter())
                                    .find(|(_, id)| *id == b.window)
                                    .map(|(e, _)| *e);
                                if let Some(edge) = hit {
                                    crate::bridge::post_ui(move || begin(edge));
                                }
                            }
                        }
                        // A window moved, was resized, mapped, unmapped, minimised or maximised:
                        // the overlays follow the shown tab window.
                        ConfigureNotify | MapNotify | UnmapNotify => {
                            let w = ev.any.window;
                            let shaped = is_shaped(w);
                            // A shaped window (an overlay, or a tab window with rounded corners):
                            // Chromium may have cleared its shape.
                            if shaped && ev.get_type() != UnmapNotify && !reshape.contains(&w) {
                                reshape.push(w);
                            }
                            // A tab window moved: the overlays follow it.
                            if !shaped || conn.strips.iter().any(|(p, _)| *p == w) {
                                follow = true;
                            }
                        }
                        PropertyNotify => {
                            let a = ev.property.atom;
                            follow |= a == net_wm_state || a == wm_state;
                        }
                        _ => {}
                    }
                }
            }
            drop(guard);
            for w in reshape {
                reapply_now(w);
            }
            if follow {
                crate::views::follow_event();
            }
        }
    }

    fn open_conn(xlib: &Xlib) -> Option<()> {
        let mut guard = CONN.lock().ok()?;
        if guard.is_some() {
            return Some(());
        }
        let display = unsafe { (xlib.XOpenDisplay)(std::ptr::null()) };
        if display.is_null() {
            eprintln!("[resize] cannot open the X connection; no resize from the edges");
            return None;
        }
        *guard = Some(Conn {
            display: display as usize,
            strips: Vec::new(),
        });
        drop(guard);
        // Reads the strips' button presses and the windows' moves and state changes. It sleeps
        // in poll(2) on the connection until the X server sends something, or the UI thread says
        // (`kick`) that its own use of the connection may have queued events: no timer, no
        // wakeups while idle.
        let (wake_rx, wake_tx) = UnixStream::pair().ok()?;
        wake_rx.set_nonblocking(true).ok()?;
        wake_tx.set_nonblocking(true).ok()?;
        let _ = KICK.set(wake_tx);
        let fd = unsafe { (xlib.XConnectionNumber)(display) };
        let spawned = std::thread::Builder::new()
            .name("rimba-xevents".into())
            .spawn(move || event_loop(fd, wake_rx));
        if spawned.is_err() {
            eprintln!("[resize] cannot start the X event thread; no resize from the edges");
        }
        Some(())
    }

    /// Eight strips on a tab window; the window's strips are looked up by its X id later.
    pub fn install(window: &Window, edges: &[Edge]) {
        let parent = window.window_handle();
        let Ok(xlib) = Xlib::open() else { return };
        if parent == 0 || open_conn(&xlib).is_none() {
            return;
        }
        let size = window.size();
        let _kick = Kick;
        let Ok(mut guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_mut() else { return };
        let display = conn.display as *mut XDisplay;
        let mut ids: Vec<(Edge, u64)> = Vec::new();
        unsafe {
            // Moves, resizes, maps and state changes of the window itself (the overlays follow it).
            (xlib.XSelectInput)(display, parent, StructureNotifyMask | PropertyChangeMask);
            for e in edges.iter() {
                let (x, y, w, h) = rect_of(*e, size.width, size.height);
                let cursor = (xlib.XCreateFontCursor)(display, shape(*e));
                let mut attrs: XSetWindowAttributes = std::mem::zeroed();
                attrs.event_mask = ButtonPressMask | ButtonReleaseMask;
                attrs.cursor = cursor;
                let id = (xlib.XCreateWindow)(
                    display,
                    parent,
                    x,
                    y,
                    w,
                    h,
                    0,
                    0,
                    InputOnly as u32,
                    std::ptr::null_mut(),
                    CWEventMask | CWCursor,
                    &mut attrs,
                );
                (xlib.XMapRaised)(display, id);
                ids.push((*e, id));
            }
            (xlib.XFlush)(display);
        }
        conn.strips.push((parent, ids));
    }

    /// Follow the window's size and state: unmapped while maximised or fullscreen.
    pub fn update(window: &Window, force_hide: bool, size_override: Option<(i32, i32)>) {
        let parent = window.window_handle();
        let size = match size_override {
            Some((width, height)) => cef::Size { width, height },
            None => window.size(),
        };
        let hide = force_hide || window.is_maximized() == 1 || window.is_fullscreen() == 1;
        let Ok(xlib) = Xlib::open() else { return };
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_ref() else { return };
        let Some((_, ids)) = conn.strips.iter().find(|(p, _)| *p == parent) else {
            return;
        };
        let display = conn.display as *mut XDisplay;
        unsafe {
            for (e, id) in ids {
                if hide {
                    (xlib.XUnmapWindow)(display, *id);
                } else {
                    let (x, y, w, h) = rect_of(*e, size.width, size.height);
                    (xlib.XMoveResizeWindow)(display, *id, x, y, w, h);
                    (xlib.XMapRaised)(display, *id);
                }
            }
            (xlib.XFlush)(display);
        }
    }

    /// Where the window really is, asked of the X server (the position CEF reports can be stale
    /// after a window was minimised, maximised or moved by the window manager).
    pub fn x11_bounds(window: &Window) -> Option<Rect> {
        let xid = window.window_handle();
        let xlib = Xlib::open().ok()?;
        if xid == 0 || open_conn(&xlib).is_none() {
            return None;
        }
        let _kick = Kick;
        let guard = CONN.lock().ok()?;
        let conn = guard.as_ref()?;
        let display = conn.display as *mut XDisplay;
        unsafe {
            let root = (xlib.XDefaultRootWindow)(display);
            let (mut x, mut y, mut child) = (0, 0, 0);
            if (xlib.XTranslateCoordinates)(display, xid, root, 0, 0, &mut x, &mut y, &mut child)
                == 0
            {
                return None;
            }
            let (mut r, mut gx, mut gy, mut w, mut h, mut bw, mut depth) =
                (0, 0, 0, 0u32, 0u32, 0u32, 0u32);
            if (xlib.XGetGeometry)(
                display, xid, &mut r, &mut gx, &mut gy, &mut w, &mut h, &mut bw, &mut depth,
            ) == 0
            {
                return None;
            }
            Some(Rect {
                x,
                y,
                width: w as i32,
                height: h as i32,
            })
        }
    }

    /// Put a window where `r` says, by asking the X server, when it is not there already. CEF
    /// keeps its own idea of the bounds and does not move a window it thinks is in place, but the
    /// window manager may have placed the window elsewhere when it was mapped.
    pub fn place(window: &Window, r: &Rect) {
        let xid = window.window_handle();
        if xid == 0 {
            return;
        }
        if let Some(now) = x11_bounds(window) {
            if now.x == r.x && now.y == r.y && now.width == r.width && now.height == r.height {
                return;
            }
        }
        let Ok(xlib) = Xlib::open() else { return };
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_ref() else { return };
        let display = conn.display as *mut XDisplay;
        unsafe {
            (xlib.XMoveResizeWindow)(
                display,
                xid,
                r.x,
                r.y,
                r.width.max(1) as u32,
                r.height.max(1) as u32,
            );
            (xlib.XFlush)(display);
        }
    }

    /// Tell the window manager where the window must be (WM_NORMAL_HINTS with USPosition and
    /// USSize), before the window is mapped: a window manager that places new windows by its own
    /// policy (KWin: the primary or pointer monitor) keeps the position a user or program asked for.
    pub fn pin_position(window: &Window, r: &Rect) {
        let xid = window.window_handle();
        let Ok(xlib) = Xlib::open() else { return };
        if xid == 0 || open_conn(&xlib).is_none() {
            return;
        }
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_ref() else { return };
        let display = conn.display as *mut XDisplay;
        unsafe {
            let hints = (xlib.XAllocSizeHints)();
            if hints.is_null() {
                return;
            }
            (*hints).flags = x11_dl::xlib::USPosition | x11_dl::xlib::USSize;
            (*hints).x = r.x;
            (*hints).y = r.y;
            (*hints).width = r.width;
            (*hints).height = r.height;
            (xlib.XSetWMNormalHints)(display, xid, hints);
            (xlib.XFree)(hints as *mut _);
            (xlib.XFlush)(display);
        }
    }

    /// Last shape given to each window (X id, size, radius, corners, clip), so an unchanged
    /// shape is not sent again.
    /// Chromium clears a window's shape when it reacts to a move, resize or map, a moment after
    /// `set_shape` returned (seen on X11: `xwininfo -shape` says "No window shape defined" 100 ms
    /// later). So once the calls for a window stop, the shape is applied again 60 and 250 ms
    /// later. The third field counts the calls: a re-apply that finds a newer call does nothing.
    static SHAPES: Mutex<Vec<(u64, [i32; 5], u64)>> = Mutex::new(Vec::new());
    /// When re-apply timers were last queued for a window (see `set_shape`).
    static TIMED: Mutex<Vec<(u64, std::time::Instant)>> = Mutex::new(Vec::new());

    /// Row insets of a rounded rectangle: for each pixel row, how far the left and right edges
    /// are pulled in. `corners` bits: 1 top-left, 2 top-right, 4 bottom-right, 8 bottom-left.
    fn row_insets(w: i32, h: i32, r: i32, corners: i32) -> Vec<(i32, i32)> {
        let r = r.min(w / 2).min(h / 2).max(0);
        let inset = |dy: i32| -> i32 {
            // dy = rows from the nearest horizontal edge (0 = the edge row itself)
            let d = (r - dy) as f32 - 0.5;
            (r as f32 - ((r * r) as f32 - d * d).max(0.0).sqrt()).round() as i32
        };
        (0..h)
            .map(|y| {
                let (mut l, mut rr) = (0, 0);
                if y < r {
                    if corners & 1 != 0 {
                        l = inset(y);
                    }
                    if corners & 2 != 0 {
                        rr = inset(y);
                    }
                }
                if y >= h - r {
                    let dy = h - 1 - y;
                    if corners & 8 != 0 {
                        l = inset(dy);
                    }
                    if corners & 4 != 0 {
                        rr = inset(dy);
                    }
                }
                (l, rr)
            })
            .collect()
    }

    /// Clip a window to a rounded rectangle (XFixes shape region), and to `x >= clip_left` in
    /// window coordinates (a window that is slid partly outside another one). `radius` 0 with
    /// `clip_left` 0 removes the shape. A shape is one bit per pixel: the corners are stepped.
    pub fn set_shape(window: &Window, w: i32, h: i32, radius: i32, corners: i32, clip_left: i32) {
        let xid = window.window_handle();
        let Ok(xlib) = Xlib::open() else { return };
        if xid == 0 || w <= 0 || h <= 0 || open_conn(&xlib).is_none() {
            return;
        }
        let key = [w, h, radius, corners, clip_left];
        let call = SHAPES.lock().ok().and_then(|mut c| {
            let i = match c.iter().position(|(i, _, _)| *i == xid) {
                Some(i) => i,
                None => {
                    c.push((xid, key, 0));
                    c.len() - 1
                }
            };
            // The same shape again within 300 ms (every flyer frame): applied, but no new
            // re-apply timers. Later (a re-show, which Chromium may unshape) they are queued.
            if c[i].1 == key && c[i].2 > 0 {
                let recent = TIMED.lock().ok().is_some_and(|t| {
                    t.iter().any(|(x, at)| {
                        *x == xid && at.elapsed() < std::time::Duration::from_millis(300)
                    })
                });
                if recent {
                    return None;
                }
            }
            c[i].1 = key;
            c[i].2 += 1;
            Some(c[i].2)
        });
        apply_shape(&xlib, xid, key);
        if let Some(call) = call {
            if let Ok(mut t) = TIMED.lock() {
                t.retain(|(x, _)| *x != xid);
                t.push((xid, std::time::Instant::now()));
            }
            for ms in [60, 250] {
                crate::bridge::post_ui_delayed(ms, move || reapply_shape(xid, call));
            }
        }
    }

    /// Whether `xid` is a window that was given a shape (an overlay).
    fn is_shaped(xid: u64) -> bool {
        SHAPES
            .lock()
            .is_ok_and(|c| c.iter().any(|(i, _, _)| *i == xid))
    }

    /// A shaped window was moved, resized or mapped: apply its shape again now (on the event
    /// thread, no timer) and once more shortly after, in case Chromium clears the shape in
    /// reaction to the same event a moment later.
    fn reapply_now(xid: u64) {
        let call = SHAPES
            .lock()
            .ok()
            .and_then(|c| c.iter().find(|(i, _, _)| *i == xid).map(|e| e.2));
        let Some(call) = call else { return };
        reapply_shape(xid, call);
        for ms in [3, 6, 10, 15, 22, 35, 60] {
            crate::bridge::post_ui_delayed(ms, move || reapply_shape(xid, call));
        }
    }

    /// Apply the shape that was last asked for (see `SHAPES`), if the window is still known.
    fn reapply_shape(xid: u64, call: u64) {
        let key = SHAPES.lock().ok().and_then(|c| {
            c.iter()
                .find(|(i, _, n)| *i == xid && *n == call)
                .map(|e| e.1)
        });
        let Some(key) = key else { return };
        let Ok(xlib) = Xlib::open() else { return };
        if open_conn(&xlib).is_none() {
            return;
        }
        apply_shape(&xlib, xid, key);
    }

    /// The rectangles of a rounded rectangle clipped to `x >= clip_left`, one per run of rows with
    /// the same insets (the pieces of an X shape region).
    pub fn shape_rects(
        w: i32,
        h: i32,
        radius: i32,
        corners: i32,
        clip_left: i32,
    ) -> Vec<x11_dl::xlib::XRectangle> {
        let rows = row_insets(w, h, radius, corners);
        let mut rects: Vec<x11_dl::xlib::XRectangle> = Vec::new();
        let mut y0 = 0usize;
        while y0 < rows.len() {
            let mut y1 = y0 + 1;
            while y1 < rows.len() && rows[y1] == rows[y0] {
                y1 += 1;
            }
            let x0 = rows[y0].0.max(clip_left);
            let x1 = w - rows[y0].1;
            if x1 > x0 {
                rects.push(x11_dl::xlib::XRectangle {
                    x: x0 as i16,
                    y: y0 as i16,
                    width: (x1 - x0) as u16,
                    height: (y1 - y0) as u16,
                });
            }
            y0 = y1;
        }
        if rects.is_empty() {
            // Nothing of the window is inside the clip: a one pixel shape far outside.
            rects.push(x11_dl::xlib::XRectangle {
                x: (w - 1) as i16,
                y: 0,
                width: 1,
                height: 1,
            });
        }
        rects
    }

    fn apply_shape(xlib: &Xlib, xid: u64, key: [i32; 5]) {
        let [w, h, radius, corners, clip_left] = key;
        let Ok(xf) = x11_dl::xfixes::Xlib::open() else {
            return;
        };
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_ref() else { return };
        let display = conn.display as *mut XDisplay;
        unsafe {
            // A window that is gone (or not yet mapped) has nothing to shape.
            let mut attrs: x11_dl::xlib::XWindowAttributes = std::mem::zeroed();
            if (xlib.XGetWindowAttributes)(display, xid, &mut attrs) == 0 {
                return;
            }
            // Ask for the window's own moves, resizes and maps (the event thread re-applies
            // the shape the moment Chromium clears it, see `reapply_now`).
            // (A tab window also reports its state changes, see `install`.)
            let mask = if conn.strips.iter().any(|(p, _)| *p == xid) {
                StructureNotifyMask | PropertyChangeMask
            } else {
                StructureNotifyMask
            };
            (xlib.XSelectInput)(display, xid, mask);
            if radius <= 0 && clip_left <= 0 {
                (xf.XFixesSetWindowShapeRegion)(display, xid, 0, 0, 0, 0);
                (xlib.XFlush)(display);
                return;
            }
            let mut rects = shape_rects(w, h, radius, corners, clip_left);
            let region = (xf.XFixesCreateRegion)(display, rects.as_mut_ptr(), rects.len() as i32);
            (xf.XFixesSetWindowShapeRegion)(display, xid, 0, 0, 0, region);
            (xf.XFixesDestroyRegion)(display, region);
            (xlib.XFlush)(display);
        }
    }

    /// Make `window` a transient of `parent` (WM_TRANSIENT_FOR): the window manager stacks it
    /// with its parent, above it and below any other application's window, and minimises and
    /// restores it with it.
    pub fn set_transient(window: &Window, parent: &Window) {
        let (xid, pid) = (window.window_handle(), parent.window_handle());
        let Ok(xlib) = Xlib::open() else { return };
        if xid == 0 || pid == 0 || xid == pid || open_conn(&xlib).is_none() {
            return;
        }
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_ref() else { return };
        let display = conn.display as *mut XDisplay;
        unsafe {
            (xlib.XSetTransientForHint)(display, xid, pid);
            (xlib.XFlush)(display);
        }
    }

    /// Whether the X server has the window mapped. The window manager unmaps a transient window when
    /// its parent goes away, while CEF still counts it as visible.
    pub fn is_mapped(window: &Window) -> bool {
        let xid = window.window_handle();
        let Ok(xlib) = Xlib::open() else { return true };
        if xid == 0 || open_conn(&xlib).is_none() {
            return true;
        }
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else { return true };
        let Some(conn) = guard.as_ref() else {
            return true;
        };
        let display = conn.display as *mut XDisplay;
        unsafe {
            let mut attrs: x11_dl::xlib::XWindowAttributes = std::mem::zeroed();
            (xlib.XGetWindowAttributes)(display, xid, &mut attrs) == 0
                || attrs.map_state == x11_dl::xlib::IsViewable
        }
    }

    /// True when another application's window is the active one (`_NET_ACTIVE_WINDOW` names a
    /// window of a different process). False when none is active or it is one of ours.
    pub fn foreign_active() -> bool {
        active_state() == 2
    }

    /// True when one of Rimba's own windows is the active one.
    pub fn own_active() -> bool {
        active_state() == 1
    }

    /// 0 none is active, 1 a window of this process, 2 another application's window.
    fn active_state() -> u8 {
        let Ok(xlib) = Xlib::open() else { return 0 };
        if open_conn(&xlib).is_none() {
            return 0;
        }
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else { return 0 };
        let Some(conn) = guard.as_ref() else {
            return 0;
        };
        let display = conn.display as *mut XDisplay;
        unsafe {
            let root = (xlib.XDefaultRootWindow)(display);
            let atom = |n: &str| {
                let c = std::ffi::CString::new(n).unwrap();
                (xlib.XInternAtom)(display, c.as_ptr(), 0)
            };
            let prop = |win: u64, name: u64, kind: u64| -> Option<u64> {
                let (mut k, mut f, mut n, mut left) = (0u64, 0, 0u64, 0u64);
                let mut data: *mut u8 = std::ptr::null_mut();
                let rc = (xlib.XGetWindowProperty)(
                    display, win, name, 0, 1, 0, kind, &mut k, &mut f, &mut n, &mut left, &mut data,
                );
                let v = if rc == 0 && !data.is_null() && f == 32 && n >= 1 {
                    Some(*(data as *const u64))
                } else {
                    None
                };
                if !data.is_null() {
                    (xlib.XFree)(data as *mut _);
                }
                v
            };
            let Some(active) = prop(root, atom("_NET_ACTIVE_WINDOW"), x11_dl::xlib::XA_WINDOW)
            else {
                return 0;
            };
            if active == 0 {
                return 0;
            }
            match prop(active, atom("_NET_WM_PID"), x11_dl::xlib::XA_CARDINAL) {
                Some(pid) if pid as u32 == std::process::id() => 1,
                _ => 2,
            }
        }
    }

    /// Forget a destroyed window's strips.
    pub fn forget(parent: u64) {
        let _kick = Kick;
        if let Ok(mut g) = CONN.lock() {
            if let Some(c) = g.as_mut() {
                c.strips.retain(|(p, _)| *p != parent);
            }
        }
        if let Ok(mut c) = SHAPES.lock() {
            c.retain(|(i, _, _)| *i != parent);
        }
    }

    /// Mark a window as left out of the taskbar and pager (or not). Before the window is first
    /// mapped this is a property the window manager reads when it manages the window, so the
    /// window never appears in a taskbar list. The window's other state flags, such as
    /// always-on-top, are left alone.
    pub fn set_skip(window: &Window, skip: bool) {
        set_state(window, &["SKIP_TASKBAR", "SKIP_PAGER"], skip);
    }

    /// Give the window no X background: when the server exposes it (it was raised from under
    /// another window) it leaves the pixels that are on screen instead of filling the window with
    /// a colour, so no frame between two pages shows a colour that belongs to neither.
    pub fn no_background(window: &Window) {
        let xid = window.window_handle();
        let Ok(xlib) = Xlib::open() else { return };
        if xid == 0 || open_conn(&xlib).is_none() {
            return;
        }
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_ref() else { return };
        let display = conn.display as *mut XDisplay;
        unsafe {
            (xlib.XSetWindowBackgroundPixmap)(display, xid, 0);
            (xlib.XFlush)(display);
        }
    }

    /// Raise `window` to the top of the stack (XRaiseWindow). A transient-for window stays above
    /// its parent, and the flyer is raised after every other overlay so it is last among them.
    pub fn raise(window: &Window) {
        let xid = window.window_handle();
        let Ok(xlib) = Xlib::open() else { return };
        if xid == 0 || open_conn(&xlib).is_none() {
            return;
        }
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_ref() else { return };
        let display = conn.display as *mut XDisplay;
        unsafe {
            (xlib.XRaiseWindow)(display, xid);
            (xlib.XFlush)(display);
        }
    }

    /// Add or remove `_NET_WM_STATE_<name>` flags. A window that is not mapped yet (or was
    /// withdrawn) has no window manager looking at it: the flags are written to its
    /// `_NET_WM_STATE` property, which the window manager reads when it first sees the window, so
    /// it is managed with them from the start. The window manager is also asked with the
    /// message the EWMH specifies, which takes effect once it manages the window.
    pub fn set_state(window: &Window, flags: &[&str], on: bool) {
        let xid = window.window_handle();
        let Ok(xlib) = Xlib::open() else { return };
        if xid == 0 || open_conn(&xlib).is_none() {
            return;
        }
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_ref() else { return };
        let display = conn.display as *mut XDisplay;
        unsafe {
            let atom = |n: &str| {
                let c = std::ffi::CString::new(n).unwrap();
                (xlib.XInternAtom)(display, c.as_ptr(), 0)
            };
            let state = atom("_NET_WM_STATE");
            let wanted: Vec<u64> = flags
                .iter()
                .map(|f| atom(&format!("_NET_WM_STATE_{f}")))
                .collect();
            let mut attrs: x11_dl::xlib::XWindowAttributes = std::mem::zeroed();
            let mapped = (xlib.XGetWindowAttributes)(display, xid, &mut attrs) != 0
                && attrs.map_state != x11_dl::xlib::IsUnmapped;
            if !mapped {
                // Merge with what is there (other flags, such as always-on-top, stay).
                let (mut kind, mut format, mut n, mut left) = (0u64, 0, 0u64, 0u64);
                let mut data: *mut u8 = std::ptr::null_mut();
                let mut now: Vec<u64> = Vec::new();
                if (xlib.XGetWindowProperty)(
                    display,
                    xid,
                    state,
                    0,
                    64,
                    0,
                    x11_dl::xlib::XA_ATOM,
                    &mut kind,
                    &mut format,
                    &mut n,
                    &mut left,
                    &mut data,
                ) == 0
                    && !data.is_null()
                {
                    if format == 32 {
                        now = std::slice::from_raw_parts(data as *const u64, n as usize).to_vec();
                    }
                    (xlib.XFree)(data as *mut _);
                }
                for a in &wanted {
                    now.retain(|x| x != a);
                    if on {
                        now.push(*a);
                    }
                }
                (xlib.XChangeProperty)(
                    display,
                    xid,
                    state,
                    x11_dl::xlib::XA_ATOM,
                    32,
                    x11_dl::xlib::PropModeReplace,
                    now.as_ptr() as *const u8,
                    now.len() as i32,
                );
            }
            // The message too, always: a window that `show` has just asked to map is still
            // "unmapped" here, and the window manager acts on it once it manages the window.
            let root = (xlib.XDefaultRootWindow)(display);
            for a in wanted {
                let mut ev: XEvent = std::mem::zeroed();
                ev.client_message.type_ = x11_dl::xlib::ClientMessage;
                ev.client_message.window = xid;
                ev.client_message.message_type = state;
                ev.client_message.format = 32;
                ev.client_message.data.set_long(0, on as i64);
                ev.client_message.data.set_long(1, a as i64);
                ev.client_message.data.set_long(3, 1);
                (xlib.XSendEvent)(
                    display,
                    root,
                    0,
                    x11_dl::xlib::SubstructureRedirectMask | x11_dl::xlib::SubstructureNotifyMask,
                    &mut ev,
                );
            }
            (xlib.XFlush)(display);
        }
    }

    /// Give a window that is not mapped the window type `_NET_WM_WINDOW_TYPE_SPLASH` (`splash`)
    /// or `_NET_WM_WINDOW_TYPE_NORMAL`. Chromium writes `_NET_WM_STATE` itself just before it maps
    /// a window, so the skip-taskbar flags written earlier are lost; the window type it does not
    /// touch. A splash window is left out of taskbars and pagers by every window manager that
    /// follows EWMH, from the moment it is first managed. Does nothing for a mapped window.
    pub fn set_type(window: &Window, splash: bool) {
        let xid = window.window_handle();
        let Ok(xlib) = Xlib::open() else { return };
        if xid == 0 || open_conn(&xlib).is_none() {
            return;
        }
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_ref() else { return };
        let display = conn.display as *mut XDisplay;
        unsafe {
            let mut attrs: x11_dl::xlib::XWindowAttributes = std::mem::zeroed();
            if (xlib.XGetWindowAttributes)(display, xid, &mut attrs) == 0
                || attrs.map_state != x11_dl::xlib::IsUnmapped
            {
                return;
            }
            let atom = |n: &str| {
                let c = std::ffi::CString::new(n).unwrap();
                (xlib.XInternAtom)(display, c.as_ptr(), 0)
            };
            let kind = atom("_NET_WM_WINDOW_TYPE");
            let value: [u64; 1] = [atom(if splash {
                "_NET_WM_WINDOW_TYPE_SPLASH"
            } else {
                "_NET_WM_WINDOW_TYPE_NORMAL"
            })];
            (xlib.XChangeProperty)(
                display,
                xid,
                kind,
                x11_dl::xlib::XA_ATOM,
                32,
                x11_dl::xlib::PropModeReplace,
                value.as_ptr() as *const u8,
                1,
            );
            (xlib.XFlush)(display);
        }
    }

    fn begin(edge: Edge) {
        let Some((px, py, _)) = pointer_state() else {
            return;
        };
        let Some(win) = crate::views::with_ui(|ui| ui.window.clone()) else {
            return;
        };
        if win.is_maximized() == 1 || win.is_fullscreen() == 1 {
            return;
        }
        let start = win.bounds_in_screen();
        DRAG.with(|d| {
            *d.borrow_mut() = Some(Drag {
                edge,
                pointer: (px, py),
                start,
            })
        });
        eprintln!("[resize] begin {edge:?}");
        schedule();
    }

    /// New bounds for a drag at pointer (x, y): the edge moves, the opposite one stays, and the
    /// window never gets smaller than 640 x 480.
    pub fn resized(d: &Drag, x: i32, y: i32) -> Rect {
        let (dx, dy) = (x - d.pointer.0, y - d.pointer.1);
        let s = &d.start;
        let (mut left, mut top, mut right, mut bottom) = (s.x, s.y, s.x + s.width, s.y + s.height);
        match d.edge {
            Edge::W | Edge::NW | Edge::SW => left = (s.x + dx).min(right - MIN_W),
            Edge::E | Edge::NE | Edge::SE => right = (right + dx).max(left + MIN_W),
            _ => {}
        }
        match d.edge {
            Edge::N | Edge::NW | Edge::NE => top = (s.y + dy).min(bottom - MIN_H),
            Edge::S | Edge::SW | Edge::SE => bottom = (bottom + dy).max(top + MIN_H),
            _ => {}
        }
        Rect {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }

    wrap_task! {
        struct ResizeTick;

        impl Task {
            fn execute(&self) {
                let Some((x, y, mask)) = pointer_state() else {
                    DRAG.with(|d| *d.borrow_mut() = None);
                    return;
                };
                // Button1Mask = 0x100.
                if mask & 0x100 == 0 {
                    DRAG.with(|d| *d.borrow_mut() = None);
                    eprintln!("[resize] end");
                    return;
                }
                let rect = DRAG.with(|d| d.borrow().as_ref().map(|d| resized(d, x, y)));
                if let Some(rect) = rect {
                    crate::views::with_window(|w| w.set_bounds(Some(&rect)));
                    schedule();
                }
            }
        }
    }

    fn schedule() {
        let mut task = ResizeTick::new();
        post_delayed_task(ThreadId::UI, Some(&mut task), 8);
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn drag(edge: Edge) -> Drag {
            Drag {
                edge,
                pointer: (500, 400),
                start: Rect {
                    x: 100,
                    y: 100,
                    width: 1000,
                    height: 700,
                },
            }
        }

        #[test]
        fn east_and_south_grow_the_far_side() {
            let r = resized(&drag(Edge::SE), 560, 450);
            assert_eq!((r.x, r.y, r.width, r.height), (100, 100, 1060, 750));
        }

        #[test]
        fn west_and_north_move_the_near_side() {
            let r = resized(&drag(Edge::NW), 450, 380);
            assert_eq!((r.x, r.y, r.width, r.height), (50, 80, 1050, 720));
        }

        #[test]
        fn the_window_stops_at_640_by_480() {
            let r = resized(&drag(Edge::E), -5000, 400);
            assert_eq!(r.width, MIN_W);
            let r = resized(&drag(Edge::W), 9000, 400);
            assert_eq!((r.x + r.width, r.width), (1100, MIN_W));
            let r = resized(&drag(Edge::N), 500, 9000);
            assert_eq!((r.y + r.height, r.height), (800, MIN_H));
            let r = resized(&drag(Edge::S), 500, -9000);
            assert_eq!(r.height, MIN_H);
        }
    }
}

// ---------------------------------------------------------------- real user input

/// Count of real button and key presses (X input events, not anything a page can send). A page
/// may open one tab or popup per press (the way Chromium allows one popup per user gesture).
#[cfg(target_os = "linux")]
static INPUT_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[cfg(target_os = "linux")]
static INPUT_WATCH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The number of real presses so far. It changes with every press of a mouse button (1 to 3) or a
/// key. Without the X input extension it changes every 300 ms instead, so a page loop that runs
/// in one go still counts as one gesture.
#[cfg(target_os = "linux")]
pub fn input_epoch() -> u64 {
    use std::sync::atomic::Ordering::SeqCst;
    if INPUT_WATCH.load(SeqCst) {
        INPUT_EPOCH.load(SeqCst)
    } else {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64 / 300)
            .unwrap_or(0)
    }
}

#[cfg(not(target_os = "linux"))]
pub fn input_epoch() -> u64 {
    0
}

/// Start the thread that counts real presses. It has its own X connection, sleeps in
/// `XNextEvent` and wakes only for a press (XInput2 raw events on the root window, which a page
/// cannot cause).
#[cfg(target_os = "linux")]
pub fn start_input_watch() {
    use std::sync::atomic::Ordering::SeqCst;
    use x11_dl::xinput2::{
        XI_RawButtonPress, XI_RawKeyPress, XIAllMasterDevices, XIEventMask, XIRawEvent, XInput2,
    };
    let spawned = std::thread::Builder::new()
        .name("rimba-input".into())
        .spawn(|| unsafe {
            let (Ok(xlib), Ok(xi)) = (x11_dl::xlib::Xlib::open(), XInput2::open()) else {
                eprintln!("[input] the X input extension library is missing; one tab per 300 ms per page instead of one per press");
                return;
            };
            let display = (xlib.XOpenDisplay)(std::ptr::null());
            if display.is_null() {
                return;
            }
            let (mut opcode, mut first_event, mut first_error) = (0, 0, 0);
            if (xlib.XQueryExtension)(
                display,
                c"XInputExtension".as_ptr(),
                &mut opcode,
                &mut first_event,
                &mut first_error,
            ) == 0
            {
                eprintln!("[input] no X input extension; one tab per 300 ms per page instead of one per press");
                return;
            }
            let (mut major, mut minor) = (2, 0);
            if (xi.XIQueryVersion)(display, &mut major, &mut minor) != 0 {
                eprintln!("[input] X input 2 is not available; one tab per 300 ms per page instead of one per press");
                return;
            }
            let root = (xlib.XDefaultRootWindow)(display);
            let mut mask = [0u8; 4];
            for ev in [XI_RawKeyPress, XI_RawButtonPress] {
                mask[(ev / 8) as usize] |= 1 << (ev % 8);
            }
            let mut m = XIEventMask {
                deviceid: XIAllMasterDevices,
                mask_len: mask.len() as i32,
                mask: mask.as_mut_ptr(),
            };
            (xi.XISelectEvents)(display, root, &mut m, 1);
            (xlib.XFlush)(display);
            INPUT_WATCH.store(true, SeqCst);
            loop {
                let mut ev: x11_dl::xlib::XEvent = std::mem::zeroed();
                (xlib.XNextEvent)(display, &mut ev);
                if ev.get_type() != x11_dl::xlib::GenericEvent
                    || ev.generic_event_cookie.extension != opcode
                    || (xlib.XGetEventData)(display, &mut ev.generic_event_cookie) == 0
                {
                    continue;
                }
                let raw = &*(ev.generic_event_cookie.data as *const XIRawEvent);
                let press = raw.evtype == XI_RawKeyPress
                    || (raw.evtype == XI_RawButtonPress && (1..=3).contains(&raw.detail));
                if press {
                    INPUT_EPOCH.fetch_add(1, SeqCst);
                }
                (xlib.XFreeEventData)(display, &mut ev.generic_event_cookie);
            }
        });
    if spawned.is_err() {
        eprintln!("[input] cannot start the input thread");
    }
}

#[cfg(not(target_os = "linux"))]
pub fn start_input_watch() {}

#[cfg(target_os = "linux")]
pub fn install_resize_edges(window: &Window) {
    edges::install(window, &edges::ALL);
}

#[cfg(target_os = "linux")]
pub fn update_resize_edges(window: &Window) {
    edges::update(window, false, None);
}

/// Move and size a window through the X server, if it is not at `r` already.
#[cfg(target_os = "linux")]
pub fn place_window(window: &Window, r: &Rect) {
    edges::place(window, r);
}

#[cfg(not(target_os = "linux"))]
pub fn place_window(_window: &Window, _r: &Rect) {}

/// Ask the window manager to keep a window that is about to be mapped at `r`.
#[cfg(target_os = "linux")]
pub fn pin_position(window: &Window, r: &Rect) {
    edges::pin_position(window, r);
}

#[cfg(not(target_os = "linux"))]
pub fn pin_position(_window: &Window, _r: &Rect) {}

/// Clip an overlay window to a rounded rectangle (and to `x >= clip_left`); see `edges::set_shape`.
#[cfg(target_os = "linux")]
pub fn set_shape(window: &Window, w: i32, h: i32, radius: i32, corners: i32, clip_left: i32) {
    edges::set_shape(window, w, h, radius, corners, clip_left);
}

#[cfg(not(target_os = "linux"))]
pub fn set_shape(_window: &Window, _w: i32, _h: i32, _radius: i32, _corners: i32, _clip_left: i32) {
}

/// The pieces of a rounded rectangle as an X shape region (the off-screen panels use it).
#[cfg(target_os = "linux")]
pub use edges::shape_rects;

/// Raise an overlay window above every other window of the application.
#[cfg(target_os = "linux")]
pub fn raise_window(window: &Window) {
    edges::raise(window);
}

#[cfg(not(target_os = "linux"))]
pub fn raise_window(_window: &Window) {}

/// Corner bits for `set_shape`.
pub const ALL_CORNERS: i32 = 15;
pub const LEFT_CORNERS: i32 = 1 | 8;
pub const RIGHT_CORNERS: i32 = 2 | 4;

/// The window's bounds on screen as the X server has them.
#[cfg(target_os = "linux")]
pub fn window_bounds(window: &Window) -> Option<Rect> {
    edges::x11_bounds(window)
}

#[cfg(not(target_os = "linux"))]
pub fn window_bounds(_window: &Window) -> Option<Rect> {
    None
}

#[cfg(target_os = "linux")]
pub fn forget_window(xid: u64) {
    edges::forget(xid);
}

#[cfg(target_os = "linux")]
pub fn set_skip_taskbar(window: &Window, skip: bool) {
    edges::set_skip(window, skip);
}

/// A window that is about to be mapped as a background tab is a splash window until it is
/// shown for real (see `edges::set_type`).
#[cfg(target_os = "linux")]
pub fn set_background_type(window: &Window, background: bool) {
    edges::set_type(window, background);
}

#[cfg(not(target_os = "linux"))]
pub fn set_background_type(_window: &Window, _background: bool) {}

/// Stack an overlay window with its tab window (WM_TRANSIENT_FOR), not above every window on the
/// desktop.
#[cfg(target_os = "linux")]
pub fn set_transient_for(window: &Window, parent: &Window) {
    edges::set_transient(window, parent);
}

#[cfg(not(target_os = "linux"))]
pub fn set_transient_for(_window: &Window, _parent: &Window) {}

/// Whether the window is really mapped on the X server (not only shown as far as CEF knows).
#[cfg(target_os = "linux")]
pub fn is_mapped(window: &Window) -> bool {
    edges::is_mapped(window)
}

#[cfg(not(target_os = "linux"))]
pub fn is_mapped(_window: &Window) -> bool {
    true
}

/// Another application's window has the focus.
#[cfg(target_os = "linux")]
pub fn foreign_active() -> bool {
    edges::foreign_active()
}

#[cfg(not(target_os = "linux"))]
pub fn foreign_active() -> bool {
    false
}

/// One of Rimba's own windows has the focus (nothing activates Rimba unless it is already).
#[cfg(target_os = "linux")]
pub fn own_active() -> bool {
    edges::own_active()
}

#[cfg(not(target_os = "linux"))]
pub fn own_active() -> bool {
    true
}

#[cfg(not(target_os = "linux"))]
pub fn forget_window(_xid: u64) {}

#[cfg(not(target_os = "linux"))]
pub fn set_skip_taskbar(_window: &Window, _skip: bool) {}

#[cfg(target_os = "linux")]
pub fn no_background(window: &Window) {
    edges::no_background(window);
}

#[cfg(not(target_os = "linux"))]
pub fn no_background(_window: &Window) {}

#[cfg(not(target_os = "linux"))]
pub fn install_resize_edges(_window: &Window) {}

#[cfg(not(target_os = "linux"))]
pub fn update_resize_edges(_window: &Window) {}
