//! X11 helpers for Rimba's windows: the pointer, the X server's view of a window (bounds, shape,
//! stacking, taskbar state), whether another application is active, and real user input.
//! X11 and XWayland only.

use cef::*;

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

/// Whether a Ctrl key is down now.
#[cfg(target_os = "linux")]
pub fn ctrl_down() -> bool {
    use x11_dl::xlib::*;
    let display = get_xdisplay();
    if display.is_null() {
        return false;
    }
    let Ok(xlib) = Xlib::open() else { return false };
    let display = display as *mut Display;
    unsafe {
        let root = (xlib.XDefaultRootWindow)(display);
        let (mut r, mut c) = (0, 0);
        let (mut rx, mut ry, mut wx, mut wy, mut mask) = (0, 0, 0, 0, 0);
        (xlib.XQueryPointer)(
            display, root, &mut r, &mut c, &mut rx, &mut ry, &mut wx, &mut wy, &mut mask,
        );
        mask & ControlMask != 0
    }
}

#[cfg(not(target_os = "linux"))]
pub fn ctrl_down() -> bool {
    false
}

// ---------------------------------------------------------------- the window's X state
//
// One X connection of its own, read in a thread: the window's moves, resizes, maps and state
// changes (the overlays follow it), and Chromium clearing the shape of a shaped overlay. The
// window manager's frame resizes and moves the window (it had resize strips of Rimba's own while
// it was frameless, until phase 10).

#[cfg(target_os = "linux")]
mod edges {
    use cef::{ImplWindow, Rect, Window};
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;
    use std::sync::{Mutex, OnceLock};
    use x11_dl::xlib::{
        ConfigureNotify, Display as XDisplay, MapNotify, PropertyChangeMask, PropertyNotify,
        StructureNotifyMask, UnmapNotify, XEvent, Xlib,
    };

    /// The one X connection (locked: the event thread and the UI thread both use it), and the
    /// windows whose moves and state are watched.
    pub struct Conn {
        pub display: usize,
        pub watched: Vec<u64>,
    }

    pub static CONN: Mutex<Option<Conn>> = Mutex::new(None);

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
                            // The window moved: the overlays follow it.
                            if !shaped || conn.watched.contains(&w) {
                                follow = true;
                            }
                        }
                        PropertyNotify => {
                            let a = ev.property.atom;
                            follow |= a == net_wm_state || a == wm_state;
                            // The window was activated or deactivated (KWin sets
                            // _NET_WM_STATE_FOCUSED): Chromium clears a frameless window's shape
                            // then, so the rounded corners went square while another app had
                            // the focus. Apply the shape again.
                            let w = ev.property.window;
                            if a == net_wm_state && is_shaped(w) && !reshape.contains(&w) {
                                reshape.push(w);
                            }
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
            eprintln!("[x11] cannot open the X connection");
            return None;
        }
        *guard = Some(Conn {
            display: display as usize,
            watched: Vec::new(),
        });
        drop(guard);
        // Reads the windows' moves and state changes. It sleeps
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
            eprintln!("[x11] cannot start the X event thread");
        }
        Some(())
    }

    /// Watch the window's moves, resizes, maps and state changes (the overlays follow it).
    pub fn watch(window: &Window) {
        let xid = window.window_handle();
        let Ok(xlib) = Xlib::open() else { return };
        if xid == 0 || open_conn(&xlib).is_none() {
            return;
        }
        let _kick = Kick;
        let Ok(mut guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_mut() else { return };
        let display = conn.display as *mut XDisplay;
        unsafe {
            (xlib.XSelectInput)(display, xid, StructureNotifyMask | PropertyChangeMask);
            (xlib.XFlush)(display);
        }
        conn.watched.push(xid);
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

    /// Last shape given to each window (X id, size, radius, corners, clip), so an unchanged
    /// shape is not sent again.
    /// Chromium clears a window's shape when it reacts to a move, resize or map, a moment after
    /// `set_shape` returned (seen on X11: `xwininfo -shape` says "No window shape defined" 100 ms
    /// later). So once the calls for a window stop, the shape is applied again 60 and 250 ms
    /// later. The third field counts the calls: a re-apply that finds a newer call does nothing.
    static SHAPES: Mutex<Vec<(u64, [i32; 5], u64)>> = Mutex::new(Vec::new());
    /// When re-apply timers were last queued for a window (see `set_shape`).
    static TIMED: Mutex<Vec<(u64, std::time::Instant)>> = Mutex::new(Vec::new());

    /// How far row `dy` (rows from the nearest horizontal edge, 0 = the edge row) of a rounded
    /// corner of radius `r` is pulled in.
    pub fn corner_inset(r: i32, dy: i32) -> i32 {
        let d = (r - dy) as f32 - 0.5;
        (r as f32 - ((r * r) as f32 - d * d).max(0.0).sqrt()).round() as i32
    }

    /// Row insets of a rounded rectangle: for each pixel row, how far the left and right edges
    /// are pulled in. `corners` bits: 1 top-left, 2 top-right, 4 bottom-right, 8 bottom-left.
    fn row_insets(w: i32, h: i32, r: i32, corners: i32) -> Vec<(i32, i32)> {
        let r = r.min(w / 2).min(h / 2).max(0);
        let inset = |dy: i32| corner_inset(r, dy);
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
            // (The window also reports its state changes, see `watch`.)
            let mask = if conn.watched.contains(&xid) {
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
        active_window().0
    }

    /// `active_state`, and the active window's X id.
    pub fn active_window() -> (u8, u64) {
        let Ok(xlib) = Xlib::open() else {
            return (0, 0);
        };
        if open_conn(&xlib).is_none() {
            return (0, 0);
        }
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else {
            return (0, 0);
        };
        let Some(conn) = guard.as_ref() else {
            return (0, 0);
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
                return (0, 0);
            };
            if active == 0 {
                return (0, 0);
            }
            match prop(active, atom("_NET_WM_PID"), x11_dl::xlib::XA_CARDINAL) {
                Some(pid) if pid as u32 == std::process::id() => (1, active),
                _ => (2, active),
            }
        }
    }

    /// The window manager's managed windows, bottom to top (`_NET_CLIENT_LIST_STACKING`).
    pub fn stacking() -> Vec<u64> {
        let Ok(xlib) = Xlib::open() else {
            return Vec::new();
        };
        if open_conn(&xlib).is_none() {
            return Vec::new();
        }
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else {
            return Vec::new();
        };
        let Some(conn) = guard.as_ref() else {
            return Vec::new();
        };
        let display = conn.display as *mut XDisplay;
        unsafe {
            let root = (xlib.XDefaultRootWindow)(display);
            let c = std::ffi::CString::new("_NET_CLIENT_LIST_STACKING").unwrap();
            let name = (xlib.XInternAtom)(display, c.as_ptr(), 0);
            let (mut k, mut f, mut n, mut left) = (0u64, 0, 0u64, 0u64);
            let mut data: *mut u8 = std::ptr::null_mut();
            let rc = (xlib.XGetWindowProperty)(
                display,
                root,
                name,
                0,
                4096,
                0,
                x11_dl::xlib::XA_WINDOW,
                &mut k,
                &mut f,
                &mut n,
                &mut left,
                &mut data,
            );
            let out = if rc == 0 && !data.is_null() && f == 32 {
                std::slice::from_raw_parts(data as *const u64, n as usize).to_vec()
            } else {
                Vec::new()
            };
            if !data.is_null() {
                (xlib.XFree)(data as *mut _);
            }
            out
        }
    }

    /// Forget a destroyed window.
    pub fn forget(parent: u64) {
        let _kick = Kick;
        if let Ok(mut g) = CONN.lock() {
            if let Some(c) = g.as_mut() {
                c.watched.retain(|p| *p != parent);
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

    /// The window's icon (`_NET_WM_ICON`, the taskbar and Alt+Tab when no launcher entry
    /// matches): Rimba's mark at 16 to 128 px, made by `assets/icons` (width, height, ARGB).
    pub fn set_icon(window: &Window) {
        static ICON: &[u8] = include_bytes!("../../../assets/icons/wm-icon.bin");
        let xid = window.window_handle();
        let Ok(xlib) = Xlib::open() else { return };
        if xid == 0 || open_conn(&xlib).is_none() {
            return;
        }
        // Format 32 property data is an array of C longs.
        let data: Vec<std::os::raw::c_ulong> = ICON
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c) as std::os::raw::c_ulong)
            .collect();
        let _kick = Kick;
        let Ok(guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_ref() else { return };
        let display = conn.display as *mut XDisplay;
        unsafe {
            let name = std::ffi::CString::new("_NET_WM_ICON").unwrap();
            let cardinal = std::ffi::CString::new("CARDINAL").unwrap();
            let prop = (xlib.XInternAtom)(display, name.as_ptr(), 0);
            let ty = (xlib.XInternAtom)(display, cardinal.as_ptr(), 0);
            (xlib.XChangeProperty)(
                display,
                xid,
                prop,
                ty,
                32,
                0, // PropModeReplace
                data.as_ptr() as *const u8,
                data.len() as i32,
            );
            // WM_CLASS "rimba", "Rimba": the launcher entry (StartupWMClass=Rimba) is matched
            // by it, so the taskbar groups the window under Rimba's entry and icon.
            let wm_class = std::ffi::CString::new("WM_CLASS").unwrap();
            let string = std::ffi::CString::new("STRING").unwrap();
            let class = b"rimba\0Rimba\0";
            (xlib.XChangeProperty)(
                display,
                xid,
                (xlib.XInternAtom)(display, wm_class.as_ptr(), 0),
                (xlib.XInternAtom)(display, string.as_ptr(), 0),
                8,
                0,
                class.as_ptr(),
                class.len() as i32,
            );
            // The launcher entry, named outright: KDE ties a window to its dock or taskbar entry
            // by it, and only guesses from WM_CLASS or the process's systemd unit without it.
            // Chromium moves the process into a unit of its own (app-org.chromium.Chromium-<pid>),
            // so the guess named no entry: the dock's Rimba icon was not tied to the window, and
            // clicking it neither minimised nor restored Rimba.
            let utf8 = (xlib.XInternAtom)(display, c"UTF8_STRING".as_ptr(), 0);
            let id = crate::platform::app_id();
            for name in [c"_KDE_NET_WM_DESKTOP_FILE", c"_GTK_APPLICATION_ID"] {
                (xlib.XChangeProperty)(
                    display,
                    xid,
                    (xlib.XInternAtom)(display, name.as_ptr(), 0),
                    utf8,
                    8,
                    0,
                    id.as_ptr(),
                    id.len() as i32,
                );
            }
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

/// Move and size a window through the X server, if it is not at `r` already.
#[cfg(target_os = "linux")]
pub fn place_window(window: &Window, r: &Rect) {
    edges::place(window, r);
}

#[cfg(not(target_os = "linux"))]
pub fn place_window(_window: &Window, _r: &Rect) {}

/// Clip an overlay window to a rounded rectangle (and to `x >= clip_left`); see `edges::set_shape`.
#[cfg(target_os = "linux")]
pub fn set_shape(window: &Window, w: i32, h: i32, radius: i32, corners: i32, clip_left: i32) {
    edges::set_shape(window, w, h, radius, corners, clip_left);
}

#[cfg(not(target_os = "linux"))]
pub fn set_shape(_window: &Window, _w: i32, _h: i32, _radius: i32, _corners: i32, _clip_left: i32) {
}

#[cfg(target_os = "linux")]
pub use edges::corner_inset;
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

/// Rimba's icon on the window (taskbar, Alt+Tab).
#[cfg(target_os = "linux")]
pub fn set_window_icon(window: &Window) {
    edges::set_icon(window);
}

#[cfg(not(target_os = "linux"))]
pub fn set_window_icon(_window: &Window) {}

#[cfg(target_os = "linux")]
pub fn set_skip_taskbar(window: &Window, skip: bool) {
    edges::set_skip(window, skip);
}

/// Rimba's launcher entry (the desktop file's name without `.desktop`), what the windows tell the
/// desktop they belong to. `RIMBA_APP_ID` when set; else the systemd unit the desktop launched
/// Rimba in (`app-rimba\x2ddev@<id>.service` is `rimba-dev`), when such an entry exists; else
/// `rimba-dev`. Read at start (`main`), before Chromium moves the process into a unit of its own.
pub fn app_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        if let Ok(id) = std::env::var("RIMBA_APP_ID") {
            if !id.is_empty() {
                return id;
            }
        }
        let cgroup = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
        unit_app_id(&cgroup)
            .filter(|id| desktop_entry_exists(id))
            .unwrap_or_else(|| "rimba-dev".to_string())
    })
}

/// The application id in a systemd app unit (`app[-<launcher>]-<id>[@<random>].service` or
/// `app[-<launcher>]-<id>[-<random>].scope`), with systemd's `\xNN` escapes undone.
fn unit_app_id(cgroup: &str) -> Option<String> {
    let unit = cgroup.lines().last()?.rsplit('/').next()?;
    let rest = unit.strip_prefix("app-")?;
    let id = if let Some((id, _)) = rest.split_once('@') {
        id
    } else if let Some(scope) = rest.strip_suffix(".scope") {
        scope.rsplit_once('-').map_or(scope, |(id, _)| id)
    } else {
        rest.strip_suffix(".service")?
    };
    let mut out = String::new();
    let mut chars = id.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let rest: String = chars.by_ref().take(3).collect();
            let b = rest
                .strip_prefix('x')
                .and_then(|h| u8::from_str_radix(h, 16).ok())?;
            out.push(b as char);
        } else {
            out.push(c);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Whether `<id>.desktop` is installed in one of the XDG application folders.
fn desktop_entry_exists(id: &str) -> bool {
    let home = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| format!("{h}/.local/share"))
        });
    let dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
    home.into_iter()
        .chain(dirs.split(':').map(str::to_string))
        .any(|d| {
            std::path::Path::new(&d)
                .join("applications")
                .join(format!("{id}.desktop"))
                .exists()
        })
}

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

/// The window manager's windows, bottom to top.
#[cfg(target_os = "linux")]
pub fn stacking() -> Vec<u64> {
    edges::stacking()
}

#[cfg(not(target_os = "linux"))]
pub fn stacking() -> Vec<u64> {
    Vec::new()
}

/// The X id of the active window when it is one of Rimba's (0 otherwise).
#[cfg(target_os = "linux")]
pub fn own_active_xid() -> u64 {
    match edges::active_window() {
        (1, x) => x,
        _ => 0,
    }
}

#[cfg(not(target_os = "linux"))]
pub fn own_active_xid() -> u64 {
    0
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

/// Follow the window's moves, resizes, maps and state changes (`views::follow_event`).
#[cfg(target_os = "linux")]
pub fn watch_window(window: &Window) {
    edges::watch(window)
}

#[cfg(not(target_os = "linux"))]
pub fn watch_window(_window: &Window) {}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::unit_app_id;

    #[test]
    fn app_id_from_the_launch_unit() {
        let u = |s: &str| {
            unit_app_id(&format!(
                "0::/user.slice/user-1000.slice/user@1000.service/app.slice/{s}"
            ))
        };
        assert_eq!(
            u(r"app-rimba\x2ddev@1516af7b3f1d45d69fec895a7236b50a.service").as_deref(),
            Some("rimba-dev")
        );
        assert_eq!(
            u("app-org.kde.dolphin-4242.scope").as_deref(),
            Some("org.kde.dolphin")
        );
        assert_eq!(u("app-rimba.service").as_deref(), Some("rimba"));
        assert_eq!(u("session-2.scope"), None);
        assert_eq!(u(r"app-bad\zz@1.service"), None);
    }
}
