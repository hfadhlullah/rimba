//! A window of Rimba's own that shows the frames of an off-screen CEF browser (see `panel.rs`).
//!
//! CEF's own windows can never be see-through: Chromium keeps them on the screen's 24-bit visual
//! and clears X shapes. A window made here can: with a compositor running it is a 32-bit ARGB
//! window, so the panel's rounded corners are anti-aliased and its shadow falls on the page.
//! Without a compositor it is an ordinary 24-bit window cut to the rounded shape with one bit
//! per pixel (what the overlays have always been).
//!
//! It has its own X connection, like the resize strips in `platform.rs`. The UI thread draws and
//! places windows through it (locked); a thread that sleeps in poll(2) on the connection reads
//! the pointer events and posts them to the UI thread, so nothing wakes while idle.

use std::collections::HashMap;
use std::ffi::CString;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::raw::{c_int, c_long, c_uchar, c_uint};
use std::os::unix::net::UnixStream;
use std::sync::{Mutex, OnceLock};

use x11_dl::xlib::{
    self, AllocNone, ButtonPress, ButtonPressMask, ButtonRelease, ButtonReleaseMask, CWBackPixel,
    CWBackPixmap, CWBorderPixel, CWColormap, CWEventMask, CWOverrideRedirect, EnterNotify,
    EnterWindowMask, Expose, ExposureMask, InputHint, InputOutput, LeaveNotify, LeaveWindowMask,
    MotionNotify, PPosition, PointerMotionMask, PropModeReplace, ReparentNotify,
    StructureNotifyMask, TrueColor, USPosition, USSize, XEvent, XImage, XRectangle,
    XSetWindowAttributes, XVisualInfo, Xlib, ZPixmap,
};

struct Conn {
    display: usize,
    /// The 32-bit TrueColor visual and a colormap for it; none when the server has no such visual.
    vis32: usize,
    cmap32: u64,
    root: u64,
    screen: i32,
    gcs: HashMap<u64, usize>,
    cursors: HashMap<String, u64>,
}

static CONN: Mutex<Option<Conn>> = Mutex::new(None);
static KICK: OnceLock<UnixStream> = OnceLock::new();

/// What the pointer did in a window of ours (window coordinates in pixels).
#[derive(Clone, Copy, Debug)]
pub enum Ev {
    Button {
        xid: u64,
        x: i32,
        y: i32,
        button: u32,
        press: bool,
        state: u32,
        time: u64,
    },
    Motion {
        xid: u64,
        x: i32,
        y: i32,
        state: u32,
    },
    Crossing {
        xid: u64,
        x: i32,
        y: i32,
        enter: bool,
        state: u32,
    },
    /// Part of the window was uncovered and must be drawn again.
    Expose { xid: u64 },
    /// A window manager put the window in a frame of its own.
    Reparent { xid: u64 },
}

/// Dropped after the connection's lock is released: the thread that reads events is told to look
/// at what this thread's own requests may have read into Xlib's queue.
struct Kick;
impl Drop for Kick {
    fn drop(&mut self) {
        if let Some(mut tx) = KICK.get() {
            let _ = std::io::Write::write(&mut tx, &[1]);
        }
    }
}

/// Open the connection and start the event thread. False when there is no X display.
pub fn open() -> bool {
    let Ok(mut guard) = CONN.lock() else {
        return false;
    };
    if guard.is_some() {
        return true;
    }
    let Ok(xlib) = Xlib::open() else {
        return false;
    };
    let display = unsafe { (xlib.XOpenDisplay)(std::ptr::null()) };
    if display.is_null() {
        eprintln!("[panel] cannot open the X connection; no off-screen panels");
        return false;
    }
    let (screen, root) = unsafe {
        let s = (xlib.XDefaultScreen)(display);
        (s, (xlib.XRootWindow)(display, s))
    };
    let (mut vis32, mut cmap32) = (0usize, 0u64);
    unsafe {
        let mut info: XVisualInfo = std::mem::zeroed();
        if (xlib.XMatchVisualInfo)(display, screen, 32, TrueColor, &mut info) != 0 {
            vis32 = info.visual as usize;
            cmap32 = (xlib.XCreateColormap)(display, root, info.visual, AllocNone);
        }
    }
    *guard = Some(Conn {
        display: display as usize,
        vis32,
        cmap32,
        root,
        screen,
        gcs: HashMap::new(),
        cursors: HashMap::new(),
    });
    drop(guard);
    let Ok((wake_rx, wake_tx)) = UnixStream::pair() else {
        return false;
    };
    let _ = wake_rx.set_nonblocking(true);
    let _ = wake_tx.set_nonblocking(true);
    let _ = KICK.set(wake_tx);
    let fd = unsafe { (xlib.XConnectionNumber)(display) };
    std::thread::Builder::new()
        .name("rimba-panels".into())
        .spawn(move || event_loop(fd, wake_rx))
        .is_ok()
}

#[allow(non_upper_case_globals)]
fn event_loop(fd: i32, mut wake: UnixStream) {
    let Ok(xlib) = Xlib::open() else { return };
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
        let display = conn.display as *mut xlib::Display;
        let mut events: Vec<Ev> = Vec::new();
        unsafe {
            while (xlib.XPending)(display) > 0 {
                let mut ev: XEvent = std::mem::zeroed();
                (xlib.XNextEvent)(display, &mut ev);
                match ev.get_type() {
                    ButtonPress | ButtonRelease => {
                        let b = ev.button;
                        events.push(Ev::Button {
                            xid: b.window,
                            x: b.x,
                            y: b.y,
                            button: b.button,
                            press: b.type_ == ButtonPress,
                            state: b.state,
                            time: b.time,
                        });
                    }
                    MotionNotify => {
                        let m = ev.motion;
                        events.push(Ev::Motion {
                            xid: m.window,
                            x: m.x,
                            y: m.y,
                            state: m.state,
                        });
                    }
                    EnterNotify | LeaveNotify => {
                        let c = ev.crossing;
                        events.push(Ev::Crossing {
                            xid: c.window,
                            x: c.x,
                            y: c.y,
                            enter: c.type_ == EnterNotify,
                            state: c.state,
                        });
                    }
                    ReparentNotify => {
                        events.push(Ev::Reparent {
                            xid: ev.reparent.window,
                        });
                    }
                    Expose => {
                        let e = ev.expose;
                        if e.count == 0 {
                            events.push(Ev::Expose { xid: e.window });
                        }
                    }
                    _ => {}
                }
            }
        }
        drop(guard);
        if !events.is_empty() {
            crate::bridge::post_ui(move || {
                for e in events {
                    crate::panel::x_event(e);
                }
            });
        }
    }
}

/// Run `f` with the connection locked; the event thread is woken afterwards.
fn with<R>(f: impl FnOnce(&Xlib, &mut Conn, *mut xlib::Display) -> R) -> Option<R> {
    let xlib = Xlib::open().ok()?;
    let _kick = Kick;
    let mut guard = CONN.lock().ok()?;
    let conn = guard.as_mut()?;
    let display = conn.display as *mut xlib::Display;
    Some(f(&xlib, conn, display))
}

fn atom(xlib: &Xlib, display: *mut xlib::Display, name: &str) -> u64 {
    let c = CString::new(name).unwrap_or_default();
    unsafe { (xlib.XInternAtom)(display, c.as_ptr(), 0) }
}

/// Whether a compositing manager owns `_NET_WM_CM_S<screen>`: 32-bit windows are then see-through.
pub fn composited() -> bool {
    with(|xlib, conn, display| unsafe {
        conn.vis32 != 0
            && (xlib.XGetSelectionOwner)(
                display,
                atom(xlib, display, &format!("_NET_WM_CM_S{}", conn.screen)),
            ) != 0
    })
    .unwrap_or(false)
}

/// How a panel window is made.
pub struct Spec<'a> {
    pub title: &'a str,
    /// The window it stacks with (WM_TRANSIENT_FOR); 0 for none.
    pub parent: u64,
    pub composited: bool,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// May the window manager give it the keyboard when it is mapped? No for the mouse-only
    /// panels: hovering one must never take the keyboard from the page.
    pub focusable: bool,
    /// Not managed by the window manager at all (the spike compares it with a managed window).
    pub override_redirect: bool,
}

/// Create a window, not mapped. A composited one is 32-bit ARGB, transparent until drawn.
pub fn create(spec: &Spec) -> Option<u64> {
    with(|xlib, conn, display| unsafe {
        let composited = spec.composited && conn.vis32 != 0;
        let mut attrs: XSetWindowAttributes = std::mem::zeroed();
        attrs.event_mask = ExposureMask
            | ButtonPressMask
            | ButtonReleaseMask
            | PointerMotionMask
            | EnterWindowMask
            | LeaveWindowMask
            | StructureNotifyMask;
        attrs.override_redirect = spec.override_redirect as c_int;
        let (depth, visual, mask) = if composited {
            attrs.colormap = conn.cmap32;
            attrs.border_pixel = 0;
            attrs.background_pixel = 0;
            (
                32,
                conn.vis32 as *mut xlib::Visual,
                CWColormap | CWBorderPixel | CWBackPixel | CWEventMask | CWOverrideRedirect,
            )
        } else {
            // No X background: an exposed window keeps what is on the screen until it is drawn.
            attrs.background_pixmap = 0;
            (
                0,
                std::ptr::null_mut(),
                CWBackPixmap | CWEventMask | CWOverrideRedirect,
            )
        };
        let xid = (xlib.XCreateWindow)(
            display,
            conn.root,
            spec.x,
            spec.y,
            spec.w.max(1) as u32,
            spec.h.max(1) as u32,
            0,
            depth,
            InputOutput as u32,
            visual,
            mask,
            &mut attrs,
        );
        if xid == 0 {
            return None;
        }
        // The title is how the checks find the window (`named(...)` in tools/e2e/lib.mjs).
        let title = CString::new(spec.title).unwrap_or_default();
        (xlib.XStoreName)(display, xid, title.as_ptr());
        let utf8 = atom(xlib, display, "UTF8_STRING");
        (xlib.XChangeProperty)(
            display,
            xid,
            atom(xlib, display, "_NET_WM_NAME"),
            utf8,
            8,
            PropModeReplace,
            title.as_ptr() as *const c_uchar,
            spec.title.len() as c_int,
        );
        let mut class = xlib::XClassHint {
            res_name: c"rimba".as_ptr() as *mut _,
            res_class: c"rimba".as_ptr() as *mut _,
        };
        (xlib.XSetClassHint)(display, xid, &mut class);
        let cardinal = |xlib: &Xlib, name: &str, values: &[c_long]| {
            (xlib.XChangeProperty)(
                display,
                xid,
                atom(xlib, display, name),
                xlib::XA_CARDINAL,
                32,
                PropModeReplace,
                values.as_ptr() as *const c_uchar,
                values.len() as c_int,
            );
        };
        // No window manager frame (MWM_HINTS_DECORATIONS, none).
        let motif = atom(xlib, display, "_MOTIF_WM_HINTS");
        let hints: [c_long; 5] = [2, 0, 0, 0, 0];
        (xlib.XChangeProperty)(
            display,
            xid,
            motif,
            motif,
            32,
            PropModeReplace,
            hints.as_ptr() as *const c_uchar,
            5,
        );
        // _NET_WM_PID: `platform::own_active` tells Rimba's windows from other applications' by it.
        cardinal(xlib, "_NET_WM_PID", &[std::process::id() as c_long]);
        let atoms = |xlib: &Xlib, names: &[&str]| -> Vec<c_long> {
            names
                .iter()
                .map(|n| atom(xlib, display, n) as c_long)
                .collect()
        };
        let set_atoms = |xlib: &Xlib, name: &str, values: &[c_long]| {
            (xlib.XChangeProperty)(
                display,
                xid,
                atom(xlib, display, name),
                xlib::XA_ATOM,
                32,
                PropModeReplace,
                values.as_ptr() as *const c_uchar,
                values.len() as c_int,
            );
        };
        // Never in the taskbar or pager, and a utility window: no fade-in or animation of its own.
        set_atoms(
            xlib,
            "_NET_WM_STATE",
            &atoms(
                xlib,
                &["_NET_WM_STATE_SKIP_TASKBAR", "_NET_WM_STATE_SKIP_PAGER"],
            ),
        );
        set_atoms(
            xlib,
            "_NET_WM_WINDOW_TYPE",
            &atoms(xlib, &["_NET_WM_WINDOW_TYPE_UTILITY"]),
        );
        let mut wm: xlib::XWMHints = std::mem::zeroed();
        wm.flags = InputHint;
        wm.input = spec.focusable as c_int;
        (xlib.XSetWMHints)(display, xid, &mut wm);
        if spec.parent != 0 {
            (xlib.XSetTransientForHint)(display, xid, spec.parent);
        }
        size_hints(xlib, display, xid, spec.x, spec.y, spec.w, spec.h);
        let gc = (xlib.XCreateGC)(display, xid, 0, std::ptr::null_mut());
        conn.gcs.insert(xid, gc as usize);
        Some(xid)
    })
    .flatten()
}

/// WM_NORMAL_HINTS with the position and size asked for: a window manager that places new
/// windows by its own policy (KWin) keeps them where Rimba says.
unsafe fn size_hints(
    xlib: &Xlib,
    display: *mut xlib::Display,
    xid: u64,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) {
    unsafe {
        let hints = (xlib.XAllocSizeHints)();
        if hints.is_null() {
            return;
        }
        (*hints).flags = USPosition | PPosition | USSize;
        (*hints).x = x;
        (*hints).y = y;
        (*hints).width = w;
        (*hints).height = h;
        (xlib.XSetWMNormalHints)(display, xid, hints);
        (xlib.XFree)(hints as *mut _);
    }
}

pub fn destroy(xid: u64) {
    with(|xlib, conn, display| unsafe {
        if let Some(gc) = conn.gcs.remove(&xid) {
            (xlib.XFreeGC)(display, gc as xlib::GC);
        }
        (xlib.XDestroyWindow)(display, xid);
        (xlib.XFlush)(display);
    });
}

/// Move and resize. `hints` (a window not mapped yet) also tells the window manager where the
/// window belongs.
pub fn place(xid: u64, x: i32, y: i32, w: i32, h: i32, hints: bool) {
    with(|xlib, _, display| unsafe {
        if hints {
            size_hints(xlib, display, xid, x, y, w, h);
        }
        (xlib.XMoveResizeWindow)(display, xid, x, y, w.max(1) as u32, h.max(1) as u32);
        (xlib.XFlush)(display);
    });
}

/// The window it stacks with changed (another tab window is shown).
pub fn set_transient(xid: u64, parent: u64) {
    with(|xlib, _, display| unsafe {
        (xlib.XSetTransientForHint)(display, xid, parent);
        (xlib.XFlush)(display);
    });
}

pub fn map(xid: u64) {
    with(|xlib, _, display| unsafe {
        // A window manager removes _NET_WM_STATE when a window is withdrawn: say again, before
        // every map, that it is left out of the taskbar and pager.
        let state: [c_long; 2] = [
            atom(xlib, display, "_NET_WM_STATE_SKIP_TASKBAR") as c_long,
            atom(xlib, display, "_NET_WM_STATE_SKIP_PAGER") as c_long,
        ];
        (xlib.XChangeProperty)(
            display,
            xid,
            atom(xlib, display, "_NET_WM_STATE"),
            xlib::XA_ATOM,
            32,
            PropModeReplace,
            state.as_ptr() as *const c_uchar,
            2,
        );
        (xlib.XMapWindow)(display, xid);
        (xlib.XFlush)(display);
    });
}

pub fn unmap(xid: u64) {
    with(|xlib, _, display| unsafe {
        (xlib.XUnmapWindow)(display, xid);
        (xlib.XFlush)(display);
    });
}

pub fn raise(xid: u64) {
    with(|xlib, _, display| unsafe {
        (xlib.XRaiseWindow)(display, xid);
        (xlib.XFlush)(display);
    });
}

/// Cut the window to `rects` (window coordinates): `bounding` is what is drawn (the 1-bit
/// fallback without a compositor), otherwise what takes the pointer. An empty list means no
/// part of the window takes it.
pub fn set_shape(xid: u64, bounding: bool, rects: &mut [XRectangle]) {
    let Ok(xf) = x11_dl::xfixes::Xlib::open() else {
        return;
    };
    with(|xlib, _, display| unsafe {
        let region = (xf.XFixesCreateRegion)(display, rects.as_mut_ptr(), rects.len() as c_int);
        // ShapeBounding 0, ShapeInput 2.
        (xf.XFixesSetWindowShapeRegion)(display, xid, if bounding { 0 } else { 2 }, 0, 0, region);
        (xf.XFixesDestroyRegion)(display, region);
        if !bounding {
            // A window manager that frames the window (openbox) does not pass the window's input
            // shape on, and the frame would take the pointer in the margin: give it the same one.
            // (KWin passes it on itself.)
            let (mut root, mut parent, mut kids, mut n) = (0u64, 0u64, std::ptr::null_mut(), 0u32);
            if (xlib.XQueryTree)(display, xid, &mut root, &mut parent, &mut kids, &mut n) != 0 {
                if !kids.is_null() {
                    (xlib.XFree)(kids as *mut _);
                }
                let mut attrs: xlib::XWindowAttributes = std::mem::zeroed();
                if parent != 0
                    && parent != root
                    && (xlib.XGetWindowAttributes)(display, xid, &mut attrs) != 0
                {
                    let mut moved: Vec<XRectangle> = rects.to_vec();
                    for r in moved.iter_mut() {
                        r.x += attrs.x as i16;
                        r.y += attrs.y as i16;
                    }
                    let region =
                        (xf.XFixesCreateRegion)(display, moved.as_mut_ptr(), moved.len() as c_int);
                    (xf.XFixesSetWindowShapeRegion)(display, parent, 2, 0, 0, region);
                    (xf.XFixesDestroyRegion)(display, region);
                }
            }
        }
        (xlib.XFlush)(display);
    });
}

/// Show `name` (an X cursor theme name) over the window.
pub fn set_cursor(xid: u64, name: &str) {
    let Ok(xc) = x11_dl::xcursor::Xcursor::open() else {
        return;
    };
    with(|xlib, conn, display| unsafe {
        let cursor = match conn.cursors.get(name) {
            Some(c) => *c,
            None => {
                let c = CString::new(name).unwrap_or_default();
                let id = (xc.XcursorLibraryLoadCursor)(display, c.as_ptr());
                conn.cursors.insert(name.to_string(), id);
                id
            }
        };
        if cursor != 0 {
            (xlib.XDefineCursor)(display, xid, cursor);
            (xlib.XFlush)(display);
        }
    });
}

/// Put the `rects` (x, y, w, h in pixels) of a BGRA frame `fw` x `fh` into the window.
///
/// Composited: the frame is put as it is (CEF's pixels are premultiplied, which is what a
/// compositor wants of an ARGB window). Not composited: the window is 24-bit, so the frame is
/// blended over `backdrop` (0xRRGGBB) first; what the page left see-through shows the colour the
/// overlay windows have always had.
pub fn put(
    xid: u64,
    composited: bool,
    backdrop: u32,
    frame: &[u8],
    fw: i32,
    fh: i32,
    rects: &[(i32, i32, i32, i32)],
) {
    with(|xlib, conn, display| unsafe {
        let Some(&gc) = conn.gcs.get(&xid) else {
            return;
        };
        let gc = gc as xlib::GC;
        let (depth, visual) = if composited && conn.vis32 != 0 {
            (32, conn.vis32 as *mut xlib::Visual)
        } else {
            let screen = conn.screen;
            (
                (xlib.XDefaultDepth)(display, screen) as c_uint,
                (xlib.XDefaultVisual)(display, screen),
            )
        };
        for &(x, y, w, h) in rects {
            let (x, y) = (x.clamp(0, fw), y.clamp(0, fh));
            let (w, h) = (w.min(fw - x), h.min(fh - y));
            if w <= 0 || h <= 0 || frame.len() < (fw * fh * 4) as usize {
                continue;
            }
            let mut blended: Vec<u8>;
            let (data, stride, sx, sy, iw, ih) = if composited {
                (frame.as_ptr(), fw, x, y, fw, fh)
            } else {
                blended = Vec::with_capacity((w * h * 4) as usize);
                let (br, bg, bb) = (backdrop >> 16 & 0xff, backdrop >> 8 & 0xff, backdrop & 0xff);
                for row in y..y + h {
                    let line = &frame[((row * fw + x) * 4) as usize..][..(w * 4) as usize];
                    for i in 0..w as usize {
                        let px = &line[i * 4..i * 4 + 4];
                        let inv = 255 - px[3] as u32;
                        blended.push((px[0] as u32 + (bb * inv + 127) / 255).min(255) as u8);
                        blended.push((px[1] as u32 + (bg * inv + 127) / 255).min(255) as u8);
                        blended.push((px[2] as u32 + (br * inv + 127) / 255).min(255) as u8);
                        blended.push(255);
                    }
                }
                (blended.as_ptr(), w, 0, 0, w, h)
            };
            let image: *mut XImage = (xlib.XCreateImage)(
                display,
                visual,
                depth,
                ZPixmap,
                0,
                data as *mut _,
                iw as c_uint,
                ih as c_uint,
                32,
                stride * 4,
            );
            if image.is_null() {
                continue;
            }
            (xlib.XPutImage)(
                display,
                xid,
                gc,
                image,
                sx,
                sy,
                x,
                y,
                w as c_uint,
                h as c_uint,
            );
            // The pixels belong to the caller: free the XImage structure only.
            (*image).data = std::ptr::null_mut();
            (xlib.XDestroyImage)(image);
        }
        (xlib.XFlush)(display);
    });
}
