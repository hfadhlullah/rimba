//! A window of Rimba's own that shows the frames of an off-screen CEF browser (see `panel.rs`).
//!
//! CEF's own windows can never be see-through: Chromium keeps them on the screen's 24-bit visual
//! and clears X shapes. A window made here can: with a compositor running it is a 32-bit ARGB
//! window, so the panel's rounded corners are anti-aliased and its shadow falls on the page.
//! Without a compositor it is an ordinary 24-bit window cut to the rounded shape with one bit
//! per pixel (what the overlays have always been).
//!
//! An embedded window (`Spec::embed`) is a child of a tab window instead: the X server keeps it
//! inside that window, so it moves, hides, minimises and changes desktop with it whatever the
//! window manager does (KWin on Wayland stacks unmanaged top-level windows above every
//! application and keeps them on every desktop). A child is drawn into its parent without alpha:
//! it is always the 24-bit kind, cut to its shape.
//!
//! It has its own X connection, like the resize strips in `platform.rs`. The UI thread draws and
//! places windows through it (locked); a thread that sleeps in poll(2) on the connection reads
//! the pointer events and posts them to the UI thread, so nothing wakes while idle.

use std::collections::HashMap;
use std::ffi::CString;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::raw::{c_char, c_int, c_long, c_uchar, c_uint, c_ulong};
use std::os::unix::net::UnixStream;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use x11_dl::xlib::{
    self, AllocNone, ButtonPress, ButtonPressMask, ButtonRelease, ButtonReleaseMask, CWBackPixel,
    CWBackPixmap, CWBorderPixel, CWColormap, CWEventMask, CWOverrideRedirect, ClientMessage,
    EnterNotify, EnterWindowMask, Expose, ExposureMask, FocusChangeMask, FocusIn, FocusOut,
    InputHint, InputOutput, KeyPress, KeyPressMask, KeyRelease, KeyReleaseMask, LeaveNotify,
    LeaveWindowMask, MotionNotify, PPosition, PointerMotionMask, PropModeReplace, ReparentNotify,
    SelectionNotify, StructureNotifyMask, SubstructureNotifyMask, SubstructureRedirectMask,
    TrueColor, USPosition, USSize, XEvent, XImage, XRectangle, XSetWindowAttributes, XVisualInfo,
    Xlib, ZPixmap,
};

/// The X libraries, opened once for the process (they used to be opened again at every call).
struct Libs {
    xlib: Xlib,
    xfixes: Option<x11_dl::xfixes::Xlib>,
    xcursor: Option<x11_dl::xcursor::Xcursor>,
    xrender: Option<x11_dl::xrender::Xrender>,
}

fn libs() -> Option<&'static Libs> {
    static LIBS: OnceLock<Option<Libs>> = OnceLock::new();
    LIBS.get_or_init(|| {
        Some(Libs {
            xlib: Xlib::open().ok()?,
            xfixes: x11_dl::xfixes::Xlib::open().ok(),
            xcursor: x11_dl::xcursor::Xcursor::open().ok(),
            xrender: x11_dl::xrender::Xrender::open().ok(),
        })
    })
    .as_ref()
}

struct Conn {
    display: usize,
    /// The 32-bit TrueColor visual and a colormap for it; none when the server has no such visual.
    vis32: usize,
    cmap32: u64,
    root: u64,
    screen: i32,
    gcs: HashMap<u64, usize>,
    cursors: HashMap<String, u64>,
    /// The input method and one input context per window that takes the keyboard (0 = none).
    im: usize,
    im_tried: bool,
    ics: HashMap<u64, usize>,
    /// The windows made as children of a tab window (`Spec::embed`), with the depth and visual
    /// they took from it.
    embedded: HashMap<u64, (c_uint, usize)>,
    /// Tab windows an embedded window was put in: their own children are watched (Chromium
    /// raises its drawing window over ours when the window is resized).
    hosts: std::collections::HashSet<u64>,
    /// The drag relay (`start_relay`): Rimba's window, the main window it stands in for, and the
    /// shown page's window drags go to.
    relay: (u64, u64, u64),
    /// The frameless window's resize edges (`set_edges`): input-only children of it, each with
    /// its `_NET_WM_MOVERESIZE` direction.
    edges: Vec<(u64, c_long)>,
}

static CONN: Mutex<Option<Conn>> = Mutex::new(None);
static KICK: OnceLock<UnixStream> = OnceLock::new();

/// What the pointer, the keyboard or a drag did in a window of ours (window coordinates in pixels).
#[derive(Clone, Debug)]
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
    Expose {
        xid: u64,
    },
    /// A window manager put the window in a frame of its own.
    Reparent {
        xid: u64,
    },
    /// A key went down or up. `text` is what it types (empty for a key that types nothing);
    /// `commit` marks text the input method committed (no key behind it).
    Key {
        xid: u64,
        keycode: u32,
        state: u32,
        press: bool,
        keysym: u64,
        text: String,
        commit: bool,
    },
    /// The window got or lost the keyboard focus.
    Focus {
        xid: u64,
        focus: bool,
    },
    /// A drag entered the window: what it carries (all the data is already read).
    DndEnter {
        xid: u64,
        src: u64,
        data: DndData,
    },
    DndPos {
        xid: u64,
        src: u64,
        x: i32,
        y: i32,
    },
    DndLeave {
        xid: u64,
    },
    DndDrop {
        xid: u64,
        src: u64,
    },
    /// Some top-level window was restacked, moved or resized: a window that is not managed
    /// (the sidebar) may now be under its tab window.
    Restack,
    /// Another child of a tab window an embedded panel is in was mapped, moved or restacked
    /// (Chromium's drawing window): the panels go back on top.
    HostRestack,
    /// A button went down in a tab window outside its embedded panels (on the page, the card's
    /// margin): a panel that has the keyboard gives it back to that window.
    HostClick {
        host: u64,
        /// The child of `host` the press was in (a page's window), or 0.
        sub: u64,
    },
    /// A window of ours went away (an embedded one goes with the tab window it is in).
    Destroyed {
        xid: u64,
    },
    /// A window of ours was moved or resized (by anyone: its owner checks it is where it
    /// should be).
    Configured {
        xid: u64,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
}

/// What a drag from another application (or a page) carries, as text.
#[derive(Clone, Debug, Default)]
pub struct DndData {
    pub uris: String,
    pub moz: String,
    pub html: String,
    pub text: String,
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
    let Some(libs) = libs() else {
        return false;
    };
    let xlib = &libs.xlib;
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
        im: 0,
        im_tried: false,
        ics: HashMap::new(),
        embedded: HashMap::new(),
        hosts: std::collections::HashSet::new(),
        relay: (0, 0, 0),
        edges: Vec::new(),
    });
    unsafe {
        // An embedded window can be destroyed by the X server with its tab window between two of
        // our requests: such an error must not end the process (Xlib's default handler exits).
        OUR_DISPLAY.store(display as usize, std::sync::atomic::Ordering::Relaxed);
        let prev = (xlib.XSetErrorHandler)(Some(on_x_error));
        let _ = PREV_HANDLER.set(prev.map_or(0, |f| f as usize));
        // Restacking of top-level windows (an unmanaged panel must stay above its tab window).
        (xlib.XSelectInput)(display, root, SubstructureNotifyMask);
    }
    if let Some(conn) = guard.as_mut() {
        conn.im = unsafe { open_im(xlib, display) };
        conn.im_tried = true;
    }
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

static PREV_HANDLER: OnceLock<usize> = OnceLock::new();
static OUR_DISPLAY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Errors on our own connection are logged and dropped (a window that went away with its parent);
/// any other connection's go to the handler that was there before.
unsafe extern "C" fn on_x_error(display: *mut xlib::Display, ev: *mut xlib::XErrorEvent) -> c_int {
    let ours = OUR_DISPLAY.load(std::sync::atomic::Ordering::Relaxed) == display as usize;
    if ours {
        if std::env::var_os("RIMBA_DEBUG").is_some() && !ev.is_null() {
            let e = unsafe { &*ev };
            eprintln!(
                "[panel] X error {} (request {}) on {:#x}",
                e.error_code, e.request_code, e.resourceid
            );
        }
        return 0;
    }
    match PREV_HANDLER.get().copied().filter(|p| *p != 0) {
        Some(p) => {
            let f: unsafe extern "C" fn(*mut xlib::Display, *mut xlib::XErrorEvent) -> c_int =
                unsafe { std::mem::transmute(p) };
            unsafe { f(display, ev) }
        }
        None => 0,
    }
}

/// The input method of the user's session (XMODIFIERS), or 0 when there is none.
unsafe fn open_im(xlib: &Xlib, display: *mut xlib::Display) -> usize {
    unsafe {
        (xlib.XSetLocaleModifiers)(c"".as_ptr());
        let im = (xlib.XOpenIM)(
            display,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        if std::env::var_os("RIMBA_DEBUG").is_some() {
            eprintln!(
                "[panel] input method: {}",
                if im.is_null() { "none" } else { "open" }
            );
        }
        im as usize
    }
}

/// An input context for the window: the candidates appear at the caret (XIMPreeditPosition,
/// moved by `set_ime_spot`), or, when the method cannot, in its own window.
unsafe fn create_ic(xlib: &Xlib, im: usize, xid: u64, w: i32, h: i32) -> usize {
    unsafe {
        let im = im as xlib::XIM;
        let mut area = XRectangle {
            x: 0,
            y: 0,
            width: w.max(1) as u16,
            height: h.max(1) as u16,
        };
        let mut spot = xlib::XPoint { x: 10, y: 20 };
        let nested = (xlib.XVaCreateNestedList)(
            0,
            c"area".as_ptr(),
            &mut area as *mut XRectangle,
            c"spotLocation".as_ptr(),
            &mut spot as *mut xlib::XPoint,
            std::ptr::null::<c_char>(),
        );
        let mut ic = (xlib.XCreateIC)(
            im,
            c"inputStyle".as_ptr(),
            xlib::XIMPreeditPosition | xlib::XIMStatusNothing,
            c"clientWindow".as_ptr(),
            xid,
            c"focusWindow".as_ptr(),
            xid,
            c"preeditAttributes".as_ptr(),
            nested,
            std::ptr::null::<c_char>(),
        );
        if !nested.is_null() {
            (xlib.XFree)(nested);
        }
        if ic.is_null() {
            ic = (xlib.XCreateIC)(
                im,
                c"inputStyle".as_ptr(),
                xlib::XIMPreeditNothing | xlib::XIMStatusNothing,
                c"clientWindow".as_ptr(),
                xid,
                c"focusWindow".as_ptr(),
                xid,
                std::ptr::null::<c_char>(),
            );
        }
        ic as usize
    }
}

/// The atoms the drag-and-drop protocol (XDND) and the focus protocol use.
struct Atoms {
    enter: u64,
    position: u64,
    status: u64,
    leave: u64,
    drop: u64,
    finished: u64,
    selection: u64,
    type_list: u64,
    aware: u64,
    prop: u64,
    copy: u64,
    wm_protocols: u64,
    take_focus: u64,
    incr: u64,
}

fn xatoms(xlib: &Xlib, display: *mut xlib::Display) -> &'static Atoms {
    static A: OnceLock<Atoms> = OnceLock::new();
    A.get_or_init(|| Atoms {
        enter: atom(xlib, display, "XdndEnter"),
        position: atom(xlib, display, "XdndPosition"),
        status: atom(xlib, display, "XdndStatus"),
        leave: atom(xlib, display, "XdndLeave"),
        drop: atom(xlib, display, "XdndDrop"),
        finished: atom(xlib, display, "XdndFinished"),
        selection: atom(xlib, display, "XdndSelection"),
        type_list: atom(xlib, display, "XdndTypeList"),
        aware: atom(xlib, display, "XdndAware"),
        prop: atom(xlib, display, "RIMBA_XDND_DATA"),
        copy: atom(xlib, display, "XdndActionCopy"),
        wm_protocols: atom(xlib, display, "WM_PROTOCOLS"),
        take_focus: atom(xlib, display, "WM_TAKE_FOCUS"),
        incr: atom(xlib, display, "INCR"),
    })
}

/// A drag that is entering a window of ours: its data is read one type at a time.
struct Dnd {
    target: u64,
    src: u64,
    /// (type atom, which part of `DndData` it fills): 0 uris, 1 moz url, 2 html, 3 text.
    wanted: Vec<(u64, u8)>,
    next: usize,
    data: DndData,
    entered: bool,
    started: Instant,
    last_pos: Option<(i32, i32)>,
    drop: bool,
    /// The source's timestamp (from its first position or the drop): a selection is asked for
    /// with it, a source answers an older request with nothing.
    time: Option<u64>,
    /// Where the drag last was, and whether the data was asked for again at the drop (some
    /// sources answer only once the drop has happened).
    last_xy: (i32, i32),
    refetched: bool,
}

/// How long a drag's data may take before the drag goes on with what has arrived.
const DND_WAIT: Duration = Duration::from_millis(600);

/// The key's character: what a key types on its own (the keysym tells; no input method).
fn keysym_char(sym: u64) -> Option<char> {
    match sym {
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(sym as u32),
        0x0100_0000..=0x0110_ffff => char::from_u32((sym - 0x0100_0000) as u32),
        0xff0d | 0xff8d => Some('\r'),
        0xff80 => Some(' '),
        0xffaa => Some('*'),
        0xffab => Some('+'),
        0xffad => Some('-'),
        0xffae => Some('.'),
        0xffaf => Some('/'),
        0xffb0..=0xffb9 => char::from_u32('0' as u32 + (sym - 0xffb0) as u32),
        _ => None,
    }
}

/// Text from a selection: UTF-16 (with or without a byte-order mark) or UTF-8.
fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |le: bool, b: &[u8]| -> String {
        let units: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(true, rest),
        [0xfe, 0xff, rest @ ..] => utf16(false, rest),
        // No mark, but every other byte is zero: UTF-16 little endian (Firefox's x-moz-url).
        b if b.len() >= 4 && b.len() % 2 == 0 && b.iter().skip(1).step_by(2).all(|x| *x == 0) => {
            utf16(true, b)
        }
        b => String::from_utf8_lossy(b)
            .trim_end_matches('\0')
            .to_string(),
    }
}

/// Ask for the next type a drag carries (or, with none left, hand the drag on).
unsafe fn dnd_next(
    xlib: &Xlib,
    display: *mut xlib::Display,
    a: &Atoms,
    d: &mut Dnd,
    events: &mut Vec<Ev>,
) {
    unsafe {
        if let Some((t, _)) = d.wanted.get(d.next) {
            (xlib.XConvertSelection)(
                display,
                a.selection,
                *t,
                a.prop,
                d.target,
                d.time.unwrap_or(0),
            );
            (xlib.XFlush)(display);
        } else {
            dnd_ready(d, events);
        }
    }
}

/// All the data (or all that came in time) is here: the drag enters, then goes on where it was.
fn dnd_ready(d: &mut Dnd, events: &mut Vec<Ev>) {
    d.next = d.wanted.len();
    if !d.entered {
        d.entered = true;
        events.push(Ev::DndEnter {
            xid: d.target,
            src: d.src,
            data: d.data.clone(),
        });
    }
    if let Some((x, y)) = d.last_pos.take() {
        events.push(Ev::DndPos {
            xid: d.target,
            src: d.src,
            x,
            y,
        });
    }
    if d.drop {
        events.push(Ev::DndDrop {
            xid: d.target,
            src: d.src,
        });
    }
}

/// The text properties of the window `win` named `prop`, deleted after reading. None for a type
/// that came in pieces (INCR) or not at all.
unsafe fn read_property(
    xlib: &Xlib,
    display: *mut xlib::Display,
    a: &Atoms,
    win: u64,
    prop: u64,
) -> Option<Vec<u8>> {
    unsafe {
        let (mut ty, mut fmt, mut n, mut after) = (0u64, 0i32, 0u64, 0u64);
        let mut data: *mut c_uchar = std::ptr::null_mut();
        let r = (xlib.XGetWindowProperty)(
            display,
            win,
            prop,
            0,
            0x00ff_ffff,
            1,
            0,
            &mut ty,
            &mut fmt,
            &mut n,
            &mut after,
            &mut data,
        );
        if r != 0 || data.is_null() {
            return None;
        }
        let bytes = if ty == a.incr || fmt != 8 {
            None
        } else {
            Some(std::slice::from_raw_parts(data, n as usize).to_vec())
        };
        (xlib.XFree)(data as *mut _);
        bytes
    }
}

#[allow(non_upper_case_globals)]
fn event_loop(fd: i32, mut wake: UnixStream) {
    let Some(libs) = libs() else { return };
    let xlib = &libs.xlib;
    let wake_fd = wake.as_raw_fd();
    let mut dnd: Option<Dnd> = None;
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
        // Asleep until something comes, except while a drag's data is being read.
        let timeout = if dnd.as_ref().is_some_and(|d| d.next < d.wanted.len()) {
            50
        } else {
            -1
        };
        let r = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) };
        if r < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return;
        }
        let mut sink = [0u8; 64];
        while wake.read(&mut sink).is_ok_and(|n| n > 0) {}
        let Ok(guard) = CONN.lock() else { return };
        let Some(conn) = guard.as_ref() else { return };
        let display = conn.display as *mut xlib::Display;
        let root = conn.root;
        let a = xatoms(xlib, display);
        let mut events: Vec<Ev> = Vec::new();
        unsafe {
            while (xlib.XPending)(display) > 0 {
                let mut ev: XEvent = std::mem::zeroed();
                (xlib.XNextEvent)(display, &mut ev);
                // The input method sees every event first (a key it composes is not ours).
                if (xlib.XFilterEvent)(&mut ev, 0) != 0 {
                    continue;
                }
                match ev.get_type() {
                    ButtonPress
                        if ev.button.button == 1
                            && conn.edges.iter().any(|(x, _)| *x == ev.button.window) =>
                    {
                        // A press on a resize edge: the window manager resizes the window.
                        let b = ev.button;
                        let dir = conn
                            .edges
                            .iter()
                            .find(|(x, _)| *x == b.window)
                            .map_or(8, |e| e.1);
                        let top = parent_of(xlib, display, b.window);
                        send_move_resize(xlib, display, conn.root, top, b.x_root, b.y_root, dir);
                    }
                    ButtonPress if conn.hosts.contains(&ev.button.window) => {
                        // Our passive grab on a tab window (`watch_host`): pass the press on at
                        // once, and say whether it was outside the panels in that window.
                        let b = ev.button;
                        (xlib.XAllowEvents)(display, xlib::ReplayPointer, b.time);
                        (xlib.XFlush)(display);
                        if !conn.embedded.contains_key(&b.subwindow) {
                            events.push(Ev::HostClick {
                                host: b.window,
                                sub: b.subwindow,
                            });
                        }
                    }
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
                        // Our own move of an embedded window into another tab window is not news.
                        if !conn.embedded.contains_key(&ev.reparent.window) {
                            events.push(Ev::Reparent {
                                xid: ev.reparent.window,
                            });
                        }
                    }
                    xlib::MapNotify => {
                        let m = ev.map;
                        if m.event == root
                            && m.override_redirect != 0
                            && is_download_animation(xlib, display, m.window)
                        {
                            // It maps at 1x1 and gets its size next: judged then (ConfigureNotify).
                            ANIM_CANDIDATES.with(|c| c.borrow_mut().push(m.window));
                            continue;
                        }
                        if m.event != m.window
                            && conn.hosts.contains(&m.event)
                            && !conn.gcs.contains_key(&m.window)
                            && !conn.edges.iter().any(|(x, _)| *x == m.window)
                            && !events.iter().any(|e| matches!(e, Ev::HostRestack))
                        {
                            events.push(Ev::HostRestack);
                        }
                    }
                    xlib::DestroyNotify => {
                        let d = ev.destroy_window;
                        if d.event == d.window && conn.gcs.contains_key(&d.window) {
                            events.push(Ev::Destroyed { xid: d.window });
                        }
                    }
                    xlib::ConfigureNotify => {
                        let c = ev.configure;
                        if c.event == root
                            && ANIM_CANDIDATES.with(|v| v.borrow().contains(&c.window))
                            && c.width > 1
                        {
                            ANIM_CANDIDATES.with(|v| v.borrow_mut().retain(|w| *w != c.window));
                            if c.width == c.height && c.width >= 32 && c.width <= 256 {
                                (xlib.XUnmapWindow)(display, c.window);
                                (xlib.XFlush)(display);
                            }
                            continue;
                        }
                        if c.event == c.window && conn.gcs.contains_key(&c.window) {
                            events.push(Ev::Configured {
                                xid: c.window,
                                x: c.x,
                                y: c.y,
                                w: c.width,
                                h: c.height,
                            });
                        }
                        if c.event != root
                            && c.event != c.window
                            && conn.hosts.contains(&c.event)
                            && !conn.gcs.contains_key(&c.window)
                            && !conn.edges.iter().any(|(x, _)| *x == c.window)
                            && !events.iter().any(|e| matches!(e, Ev::HostRestack))
                        {
                            events.push(Ev::HostRestack);
                        }
                        // A top-level window of anyone but a panel of ours changed place.
                        if c.event == root
                            && !conn.gcs.contains_key(&c.window)
                            && !events.iter().any(|e| matches!(e, Ev::Restack))
                        {
                            events.push(Ev::Restack);
                        }
                    }
                    Expose => {
                        let e = ev.expose;
                        if e.count == 0 {
                            events.push(Ev::Expose { xid: e.window });
                        }
                    }
                    FocusIn | FocusOut => {
                        let f = ev.focus_change;
                        // Only the focus the window really got or lost (not a grab, not a child).
                        if (f.mode == 0 || f.mode == 3) && f.detail != 2 && f.detail != 5 {
                            events.push(Ev::Focus {
                                xid: f.window,
                                focus: f.type_ == FocusIn,
                            });
                        }
                    }
                    KeyPress | KeyRelease => {
                        let mut k = ev.key;
                        let press = k.type_ == KeyPress;
                        let ic = conn.ics.get(&k.window).copied();
                        let mut keysym: c_ulong = 0;
                        let mut buf = [0 as c_char; 128];
                        let (mut text, mut commit) = (String::new(), false);
                        match ic {
                            Some(ic) if press => {
                                let mut status: c_int = 0;
                                let n = (xlib.Xutf8LookupString)(
                                    ic as xlib::XIC,
                                    &mut k,
                                    buf.as_mut_ptr(),
                                    127,
                                    &mut keysym,
                                    &mut status,
                                );
                                // XLookupChars 2, XLookupBoth 4: there is text. Only text, no key
                                // behind it: what the input method committed.
                                if (status == 2 || status == 4) && n > 0 {
                                    let bytes: Vec<u8> =
                                        buf[..n as usize].iter().map(|c| *c as u8).collect();
                                    text = String::from_utf8_lossy(&bytes).to_string();
                                }
                                commit = status == 2;
                                if status == 3 || (status == 4 && text.chars().all(|c| c < ' ')) {
                                    text =
                                        keysym_char(keysym).map(String::from).unwrap_or_default();
                                }
                            }
                            _ => {
                                (xlib.XLookupString)(
                                    &mut k,
                                    buf.as_mut_ptr(),
                                    127,
                                    &mut keysym,
                                    std::ptr::null_mut(),
                                );
                                if press {
                                    text =
                                        keysym_char(keysym).map(String::from).unwrap_or_default();
                                }
                            }
                        }
                        events.push(Ev::Key {
                            xid: k.window,
                            keycode: k.keycode,
                            state: k.state,
                            press,
                            keysym,
                            text,
                            commit,
                        });
                    }
                    ClientMessage => {
                        let c = ev.client_message;
                        let l = c.data.as_longs();
                        if std::env::var_os("RIMBA_DEBUG_DND").is_some() {
                            eprintln!(
                                "[xdnd] message {} to {:#x} data {:x?}",
                                atom_name(xlib, display, c.message_type),
                                c.window,
                                l
                            );
                        }
                        let (relay, relay_top, relay_page) = conn.relay;
                        let xdnd = [a.enter, a.position, a.leave, a.drop, a.status, a.finished];
                        if relay != 0
                            && (c.window == relay || c.window == relay_top)
                            && xdnd.contains(&c.message_type)
                        {
                            relay_message(xlib, display, a, &c, (relay, relay_top, relay_page));
                            continue;
                        }
                        if c.message_type == a.wm_protocols && l[0] as u64 == a.take_focus {
                            // The window manager offers the keyboard (a click, an activation):
                            // take it. Only a window that is on screen can.
                            let mut at: xlib::XWindowAttributes = std::mem::zeroed();
                            if (xlib.XGetWindowAttributes)(display, c.window, &mut at) != 0
                                && at.map_state == xlib::IsViewable
                            {
                                (xlib.XSetInputFocus)(display, c.window, 2, l[1] as u64);
                            }
                        } else if c.message_type == a.enter {
                            let src = l[0] as u64;
                            let more = l[1] & 1 != 0;
                            let mut types: Vec<u64> = Vec::new();
                            if more {
                                // More than three types: they are in the source's XdndTypeList.
                                let (mut ty, mut fmt, mut n, mut after) = (0u64, 0i32, 0u64, 0u64);
                                let mut data: *mut c_uchar = std::ptr::null_mut();
                                if (xlib.XGetWindowProperty)(
                                    display,
                                    src,
                                    a.type_list,
                                    0,
                                    1024,
                                    0,
                                    xlib::XA_ATOM,
                                    &mut ty,
                                    &mut fmt,
                                    &mut n,
                                    &mut after,
                                    &mut data,
                                ) == 0
                                    && !data.is_null()
                                {
                                    if fmt == 32 {
                                        let p = data as *const c_ulong;
                                        for i in 0..n as usize {
                                            types.push(*p.add(i));
                                        }
                                    }
                                    (xlib.XFree)(data as *mut _);
                                }
                            } else {
                                types.extend(l[2..5].iter().map(|t| *t as u64).filter(|t| *t != 0));
                            }
                            // The parts of a drag Rimba understands, the best text type once.
                            let mut wanted: Vec<(u64, u8)> = Vec::new();
                            let mut have_text = false;
                            for t in types {
                                let name = atom_name(xlib, display, t);
                                let kind = match name.as_str() {
                                    "text/uri-list" => 0,
                                    "text/x-moz-url" => 1,
                                    "text/html" => 2,
                                    "text/plain;charset=utf-8" | "UTF8_STRING" | "text/plain" => 3,
                                    _ => continue,
                                };
                                if kind == 3 {
                                    if have_text {
                                        continue;
                                    }
                                    have_text = true;
                                }
                                wanted.push((t, kind));
                            }
                            if std::env::var_os("RIMBA_DEBUG_DND").is_some() {
                                eprintln!("[xdnd] wanted {:?} more={more}", wanted);
                            }
                            let mut d = Dnd {
                                target: c.window,
                                src,
                                wanted,
                                next: 0,
                                data: DndData::default(),
                                entered: false,
                                started: Instant::now(),
                                last_pos: None,
                                drop: false,
                                time: None,
                                last_xy: (0, 0),
                                refetched: false,
                            };
                            // The data is asked for with the first position's timestamp.
                            if d.wanted.is_empty() {
                                dnd_ready(&mut d, &mut events);
                            }
                            dnd = Some(d);
                        } else if c.message_type == a.position {
                            if let Some(d) = dnd.as_mut().filter(|d| d.target == c.window) {
                                let (rx, ry) = ((l[2] >> 16) as i32 & 0xffff, l[2] as i32 & 0xffff);
                                let (mut x, mut y, mut child) = (0, 0, 0u64);
                                (xlib.XTranslateCoordinates)(
                                    display, root, c.window, rx, ry, &mut x, &mut y, &mut child,
                                );
                                d.last_xy = (x, y);
                                if d.entered {
                                    events.push(Ev::DndPos {
                                        xid: d.target,
                                        src: d.src,
                                        x,
                                        y,
                                    });
                                } else {
                                    d.last_pos = Some((x, y));
                                    if d.time.is_none() {
                                        d.time = Some(l[3] as u64);
                                        dnd_next(xlib, display, a, d, &mut events);
                                    }
                                }
                            }
                        } else if c.message_type == a.leave {
                            if let Some(d) = dnd.take().filter(|d| d.target == c.window) {
                                if d.entered {
                                    events.push(Ev::DndLeave { xid: d.target });
                                }
                            }
                        } else if c.message_type == a.drop {
                            if let Some(d) = dnd.as_mut().filter(|d| d.target == c.window) {
                                d.drop = true;
                                let empty = d.data.uris.is_empty()
                                    && d.data.text.is_empty()
                                    && d.data.html.is_empty()
                                    && d.data.moz.is_empty();
                                if d.time.is_none()
                                    || (empty && !d.refetched && !d.wanted.is_empty())
                                {
                                    // Nothing came yet: ask (again) with the drop's timestamp,
                                    // and hand the drag on, entered, when it is here.
                                    d.refetched = true;
                                    d.time = Some(l[2] as u64);
                                    d.entered = false;
                                    d.last_pos = Some(d.last_xy);
                                    d.next = 0;
                                    dnd_next(xlib, display, a, d, &mut events);
                                } else if d.entered {
                                    events.push(Ev::DndDrop {
                                        xid: d.target,
                                        src: d.src,
                                    });
                                }
                            }
                        }
                    }
                    SelectionNotify => {
                        let s = ev.selection;
                        if std::env::var_os("RIMBA_DEBUG_DND").is_some() {
                            eprintln!(
                                "[xdnd] selection notify property {} target {}",
                                s.property,
                                atom_name(xlib, display, s.target)
                            );
                        }
                        if let Some(d) = dnd.as_mut().filter(|d| d.target == s.requestor) {
                            if s.property != 0 {
                                if let Some(bytes) =
                                    read_property(xlib, display, a, s.requestor, s.property)
                                {
                                    let text = decode_text(&bytes);
                                    match d.wanted.get(d.next).map(|w| w.1) {
                                        Some(0) => d.data.uris = text,
                                        Some(1) => d.data.moz = text,
                                        Some(2) => d.data.html = text,
                                        Some(3) => d.data.text = text,
                                        _ => {}
                                    }
                                }
                            }
                            d.next += 1;
                            dnd_next(xlib, display, a, d, &mut events);
                        }
                    }
                    _ => {}
                }
            }
            // A drag whose data is slow goes on with what it has.
            if let Some(d) = dnd.as_mut() {
                if d.next < d.wanted.len() && d.started.elapsed() > DND_WAIT {
                    dnd_ready(d, &mut events);
                }
                if d.drop && d.entered && d.next >= d.wanted.len() && !events.is_empty() {
                    // The drop went out with the events above; the drag is over.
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

/// The source of the drag the relay is passing on.
static RELAY_SRC: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A drag from another application, addressed to the main window (its XdndProxy is the relay):
/// passed on to the shown page's window with the relay as its source, and the page's answers go
/// back to the real source as the main window's. The data goes from the source to the page
/// directly (XdndSelection). With no page shown the drag is refused. (Called on the event thread,
/// which holds the connection.)
unsafe fn relay_message(
    xlib: &Xlib,
    display: *mut xlib::Display,
    a: &Atoms,
    c: &xlib::XClientMessageEvent,
    (relay, top, page): (u64, u64, u64),
) {
    use std::sync::atomic::Ordering::Relaxed;
    let mut data: [c_long; 5] = [0; 5];
    for (i, v) in data.iter_mut().enumerate() {
        *v = c.data.get_long(i);
    }
    let send = |to: u64, kind: u64, data: [c_long; 5]| unsafe {
        let mut ev: XEvent = std::mem::zeroed();
        ev.client_message = xlib::XClientMessageEvent {
            type_: ClientMessage,
            serial: 0,
            send_event: 1,
            display,
            window: to,
            message_type: kind,
            format: 32,
            data: xlib::ClientMessageData::from(data),
        };
        (xlib.XSendEvent)(display, to, 0, 0, &mut ev);
    };
    let kind = c.message_type;
    if kind == a.status || kind == a.finished {
        // The page's answer: to the source, as the main window's.
        let src = RELAY_SRC.load(Relaxed);
        if src != 0 {
            data[0] = top as c_long;
            send(src, kind, data);
        }
    } else {
        let src = data[0] as u64;
        RELAY_SRC.store(src, Relaxed);
        if page == 0 {
            // Nothing to drop on: refuse at each position, finish a drop as not accepted.
            if kind == a.position {
                send(src, a.status, [top as c_long, 0, 0, 0, 0]);
            } else if kind == a.drop {
                send(src, a.finished, [top as c_long, 0, 0, 0, 0]);
            }
        } else {
            if kind == a.enter {
                // More than three types (or actions to ask about): the page reads them from the
                // window named as the source.
                for prop in [a.type_list, atom(xlib, display, "XdndActionList")] {
                    let (mut ty, mut fmt, mut n, mut after) = (0u64, 0i32, 0u64, 0u64);
                    let mut p: *mut c_uchar = std::ptr::null_mut();
                    if unsafe {
                        (xlib.XGetWindowProperty)(
                            display, src, prop, 0, 1024, 0, 0, &mut ty, &mut fmt, &mut n,
                            &mut after, &mut p,
                        )
                    } == 0
                        && !p.is_null()
                    {
                        unsafe {
                            (xlib.XChangeProperty)(
                                display,
                                relay,
                                prop,
                                ty,
                                fmt,
                                PropModeReplace,
                                p,
                                n as c_int,
                            );
                            (xlib.XFree)(p as *mut _);
                        }
                    }
                }
            }
            data[0] = relay as c_long;
            send(page, kind, data);
        }
        if kind == a.leave || kind == a.drop && page == 0 {
            RELAY_SRC.store(0, Relaxed);
        }
    }
    unsafe { (xlib.XFlush)(display) };
}

/// Take drags from other applications for the main window `top` (a window of Chromium's own with
/// no page in it): a window of ours becomes its XdndProxy (see `relay_message`).
pub fn start_relay(top: u64) {
    with(|xlib, conn, display| unsafe {
        if conn.relay.0 == 0 {
            let mut at: XSetWindowAttributes = std::mem::zeroed();
            let w = (xlib.XCreateWindow)(
                display,
                conn.root,
                -10,
                -10,
                1,
                1,
                0,
                0,
                xlib::InputOnly as c_uint,
                std::ptr::null_mut(),
                0,
                &mut at,
            );
            let version: [c_long; 1] = [5];
            (xlib.XChangeProperty)(
                display,
                w,
                xatoms(xlib, display).aware,
                xlib::XA_ATOM,
                32,
                PropModeReplace,
                version.as_ptr() as *const c_uchar,
                1,
            );
            conn.relay.0 = w;
        }
        let w = conn.relay.0;
        let proxy = atom(xlib, display, "XdndProxy");
        let v: [c_long; 1] = [w as c_long];
        for t in [top, w] {
            (xlib.XChangeProperty)(
                display,
                t,
                proxy,
                xlib::XA_WINDOW,
                32,
                PropModeReplace,
                v.as_ptr() as *const c_uchar,
                1,
            );
        }
        conn.relay.1 = top;
        // Its own children are watched from the start (pages, Chromium's drawing window).
        watch_host(xlib, conn, display, top);
    });
}

/// The page drags from other applications go to now (0: none shown).
pub fn set_relay_page(page: u64) {
    with(|_, conn, _| conn.relay.2 = page);
}

/// Show a page's window (a child of the main window) on top of its siblings.
pub fn show_child(xid: u64) {
    set_net_hidden(xid, false);
    with(|xlib, _, display| unsafe {
        (xlib.XMapRaised)(display, xid);
        (xlib.XFlush)(display);
    });
}

/// Chromium draws the main window's own contents (its fill colour) in a child window its GPU
/// process makes, and may map or restack it above the pages at any time: put any child of `host`
/// that is not one of `ours` (the pages) or an embedded panel below the pages. Only when one
/// is above a page, so this does not feed the restack events it answers.
pub fn sink_foreign(host: u64, ours: &[u64]) {
    if host == 0 || ours.is_empty() {
        return;
    }
    with(|xlib, conn, display| unsafe {
        let (mut root, mut parent, mut kids, mut n) = (0u64, 0u64, std::ptr::null_mut(), 0u32);
        if (xlib.XQueryTree)(display, host, &mut root, &mut parent, &mut kids, &mut n) == 0
            || kids.is_null()
        {
            return;
        }
        let list = std::slice::from_raw_parts(kids, n as usize).to_vec();
        (xlib.XFree)(kids as *mut _);
        // Bottom to top: a foreign window with a page below it.
        let mut page_below = false;
        for w in list {
            if ours.contains(&w) {
                page_below = true;
            } else if page_below
                && !conn.gcs.contains_key(&w)
                && w != conn.relay.0
                && !conn.edges.iter().any(|(x, _)| *x == w)
            {
                (xlib.XLowerWindow)(display, w);
            }
        }
        (xlib.XFlush)(display);
    });
}

/// Run `f` with the connection locked; the event thread is woken afterwards.
fn with<R>(f: impl FnOnce(&Xlib, &mut Conn, *mut xlib::Display) -> R) -> Option<R> {
    let xlib = &libs()?.xlib;
    let _kick = Kick;
    let mut guard = CONN.lock().ok()?;
    let conn = guard.as_mut()?;
    let display = conn.display as *mut xlib::Display;
    Some(f(xlib, conn, display))
}

/// Until when (ms since the epoch) a new download may bring Chromium's "download started"
/// animation: an icon in a popup of its own that flies to the toolbar's download button. Rimba has
/// no toolbar, so it was a blank box at the window's top left; it is unmapped as it appears.
static DOWNLOAD_ANIM_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

thread_local! {
    /// Windows that look like the animation and have not had their size yet.
    static ANIM_CANDIDATES: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A download started: for the next 3 s, Chromium's animation popup is hidden as it maps.
pub fn expect_download_animation() {
    DOWNLOAD_ANIM_UNTIL.store(now_ms() + 3000, std::sync::atomic::Ordering::Relaxed);
}

/// Chromium's download animation: shortly after a download starts, an override-redirect window of
/// this process with no name, of the popup type (`_NET_WM_WINDOW_TYPE_NOTIFICATION`); it maps at
/// 1x1, and the size it gets next is square (64 px at 1x). A `<select>` list or an autofill popup
/// has the same type but is not square, and the time limit keeps the rule away from the rest.
fn is_download_animation(xlib: &Xlib, display: *mut xlib::Display, win: u64) -> bool {
    if now_ms() > DOWNLOAD_ANIM_UNTIL.load(std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    let longs = |prop: &str| -> Vec<u64> {
        unsafe {
            let (mut ty, mut fmt, mut n, mut after) = (0u64, 0i32, 0u64, 0u64);
            let mut data: *mut c_uchar = std::ptr::null_mut();
            let r = (xlib.XGetWindowProperty)(
                display,
                win,
                atom(xlib, display, prop),
                0,
                64,
                0,
                0,
                &mut ty,
                &mut fmt,
                &mut n,
                &mut after,
                &mut data,
            );
            if r != 0 || data.is_null() {
                return Vec::new();
            }
            let v = if fmt == 32 {
                std::slice::from_raw_parts(data as *const std::os::raw::c_ulong, n as usize)
                    .to_vec()
            } else {
                Vec::new()
            };
            (xlib.XFree)(data as *mut _);
            v
        }
    };
    if longs("_NET_WM_PID").first() != Some(&(std::process::id() as u64)) {
        return false;
    }
    let notification = atom(xlib, display, "_NET_WM_WINDOW_TYPE_NOTIFICATION");
    if !longs("_NET_WM_WINDOW_TYPE").contains(&notification) {
        return false;
    }
    let mut name: *mut std::os::raw::c_char = std::ptr::null_mut();
    let named = unsafe {
        let ok = (xlib.XFetchName)(display, win, &mut name) != 0 && !name.is_null();
        let named = ok && *name != 0;
        if !name.is_null() {
            (xlib.XFree)(name as *mut _);
        }
        named
    };
    !named
}

fn atom(xlib: &Xlib, display: *mut xlib::Display, name: &str) -> u64 {
    let c = CString::new(name).unwrap_or_default();
    unsafe { (xlib.XInternAtom)(display, c.as_ptr(), 0) }
}

fn atom_name(xlib: &Xlib, display: *mut xlib::Display, a: u64) -> String {
    unsafe {
        let p = (xlib.XGetAtomName)(display, a);
        if p.is_null() {
            return String::new();
        }
        let s = std::ffi::CStr::from_ptr(p).to_string_lossy().to_string();
        (xlib.XFree)(p as *mut _);
        s
    }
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
    /// Not managed by the window manager at all: it cannot be moved, resized, framed or
    /// restacked by it (the sidebar and the flyer; Rimba places and raises them itself).
    pub override_redirect: bool,
    /// Takes the keyboard (key and focus events, an input context, WM_TAKE_FOCUS).
    pub keys: bool,
    /// A target for drags from other windows and applications (XDND).
    pub dnd: bool,
    /// A child of `parent` (a tab window) at `x`, `y` in its coordinates, not a top-level window:
    /// the window manager never sees it. Always 24-bit (`composited` is ignored).
    pub embed: bool,
}

/// Create a window, not mapped. A composited one is 32-bit ARGB, transparent until drawn.
pub fn create(spec: &Spec) -> Option<u64> {
    with(|xlib, conn, display| unsafe {
        let embed = spec.embed && spec.parent != 0;
        let composited = spec.composited && conn.vis32 != 0 && !embed;
        let mut attrs: XSetWindowAttributes = std::mem::zeroed();
        attrs.event_mask = ExposureMask
            | ButtonPressMask
            | ButtonReleaseMask
            | PointerMotionMask
            | EnterWindowMask
            | LeaveWindowMask
            | StructureNotifyMask;
        if spec.keys {
            attrs.event_mask |= KeyPressMask | KeyReleaseMask | FocusChangeMask;
        }
        attrs.override_redirect = (spec.override_redirect && !embed) as c_int;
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
            if embed { spec.parent } else { conn.root },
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
        if embed {
            watch_host(xlib, conn, display, spec.parent);
            let mut at: xlib::XWindowAttributes = std::mem::zeroed();
            (xlib.XGetWindowAttributes)(display, xid, &mut at);
            conn.embedded
                .insert(xid, (at.depth as c_uint, at.visual as usize));
            if spec.keys && conn.im != 0 {
                let ic = create_ic(xlib, conn.im, xid, spec.w, spec.h);
                if ic != 0 {
                    conn.ics.insert(xid, ic);
                }
            }
            let gc = (xlib.XCreateGC)(display, xid, 0, std::ptr::null_mut());
            conn.gcs.insert(xid, gc as usize);
            return Some(xid);
        }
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
        if spec.dnd {
            let a = xatoms(xlib, display);
            let version: [c_long; 1] = [5];
            (xlib.XChangeProperty)(
                display,
                xid,
                a.aware,
                xlib::XA_ATOM,
                32,
                PropModeReplace,
                version.as_ptr() as *const c_uchar,
                1,
            );
        }
        if spec.keys {
            // Globally active: the window manager never gives it the keyboard on its own, it
            // offers it (WM_TAKE_FOCUS) when the person clicks it or it is activated.
            let mut protocols = [xatoms(xlib, display).take_focus];
            (xlib.XSetWMProtocols)(display, xid, protocols.as_mut_ptr(), 1);
            if conn.im != 0 {
                let ic = create_ic(xlib, conn.im, xid, spec.w, spec.h);
                if ic != 0 {
                    conn.ics.insert(xid, ic);
                }
            }
        }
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
        conn.embedded.remove(&xid);
        if let Some(gc) = conn.gcs.remove(&xid) {
            (xlib.XFreeGC)(display, gc as xlib::GC);
        }
        if let Some(ic) = conn.ics.remove(&xid) {
            (xlib.XDestroyIC)(ic as xlib::XIC);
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

/// Hear about the tab window's own children (see `Conn::hosts`), and about a press of a button in
/// it: a window manager does not move the keyboard within a window it already gave it to, so a
/// click on the page would leave the keyboard in a panel. A synchronous passive grab hands the
/// press to us first and it is replayed to where it was going straight away (as a window manager's
/// click-to-focus grab does).
unsafe fn watch_host(xlib: &Xlib, conn: &mut Conn, display: *mut xlib::Display, host: u64) {
    if conn.hosts.insert(host) {
        unsafe {
            (xlib.XSelectInput)(display, host, SubstructureNotifyMask);
            // Buttons 1-3 only: the wheel (4-7) is never grabbed. Under XWayland a replayed grab
            // of a wheel button reaches Chromium (XInput2) without its scroll, so pages did not
            // scroll on KDE (kwin/page_input.py).
            for button in [xlib::Button1, xlib::Button2, xlib::Button3] {
                (xlib.XGrabButton)(
                    display,
                    button as c_uint,
                    xlib::AnyModifier,
                    host,
                    0,
                    ButtonPressMask as c_uint,
                    xlib::GrabModeSync,
                    xlib::GrabModeAsync,
                    0,
                    0,
                );
            }
        }
    }
}

/// The X server destroyed the window (an embedded one, with its tab window): drop what we kept
/// for it.
pub fn forget(xid: u64) {
    with(|xlib, conn, display| unsafe {
        conn.embedded.remove(&xid);
        if let Some(gc) = conn.gcs.remove(&xid) {
            (xlib.XFreeGC)(display, gc as xlib::GC);
        }
        if let Some(ic) = conn.ics.remove(&xid) {
            (xlib.XDestroyIC)(ic as xlib::XIC);
        }
    });
}

/// Move a page's window into another of Rimba's windows (a tab moved to another window), unmapped,
/// at its top left; `views::place_page` puts it in place when it is shown there.
pub fn reparent_page(xid: u64, parent: u64) {
    with(|xlib, conn, display| unsafe {
        watch_host(xlib, conn, display, parent);
        (xlib.XUnmapWindow)(display, xid);
        (xlib.XReparentWindow)(display, xid, parent, 0, 0);
        (xlib.XFlush)(display);
    });
}

/// Move an embedded window into another tab window, at `x`, `y` in that window.
pub fn reparent(xid: u64, parent: u64, x: i32, y: i32) {
    with(|xlib, conn, display| unsafe {
        watch_host(xlib, conn, display, parent);
        (xlib.XReparentWindow)(display, xid, parent, x, y);
        (xlib.XRaiseWindow)(display, xid);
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

/// Mark a page window `_NET_WM_STATE_HIDDEN` (or clear it). CEF's own X window turns that state
/// into a hidden browser widget: the page is hidden for Chromium (`visibilityState`, throttled
/// timers, no frames) and its compositor lets go of its drawing buffers. Unmapping alone does
/// none of this for a child window (g31). Rimba's pages are children, so no window manager reads it.
pub fn set_net_hidden(xid: u64, hidden: bool) {
    with(|xlib, _, display| unsafe {
        let state: [c_long; 1] = [atom(xlib, display, "_NET_WM_STATE_HIDDEN") as c_long];
        (xlib.XChangeProperty)(
            display,
            xid,
            atom(xlib, display, "_NET_WM_STATE"),
            xlib::XA_ATOM,
            32,
            PropModeReplace,
            state.as_ptr() as *const c_uchar,
            if hidden { 1 } else { 0 },
        );
        (xlib.XFlush)(display);
    });
}

pub fn unmap(xid: u64) {
    with(|xlib, _, display| unsafe {
        (xlib.XUnmapWindow)(display, xid);
        (xlib.XFlush)(display);
    });
}

/// Fill window `xid` with the colour `rgb` (0xRRGGBB): its X background, so the X server keeps
/// it drawn (split view's rings).
pub fn fill(xid: u64, rgb: u32) {
    with(|xlib, _, display| unsafe {
        (xlib.XSetWindowBackground)(display, xid, rgb as std::os::raw::c_ulong);
        (xlib.XClearWindow)(display, xid);
        (xlib.XFlush)(display);
    });
}

/// To the top of the whole screen: only for the flyer a held item is dragged with.
pub fn raise(xid: u64) {
    with(|xlib, _, display| unsafe {
        (xlib.XRaiseWindow)(display, xid);
        (xlib.XFlush)(display);
    });
}

/// The top-level window (the window manager's frame, or the window itself) that holds `w`.
fn top_of(xlib: &Xlib, display: *mut xlib::Display, mut w: u64) -> u64 {
    unsafe {
        for _ in 0..8 {
            let (mut root, mut parent, mut kids, mut n) = (0u64, 0u64, std::ptr::null_mut(), 0u32);
            if (xlib.XQueryTree)(display, w, &mut root, &mut parent, &mut kids, &mut n) == 0 {
                return w;
            }
            if !kids.is_null() {
                (xlib.XFree)(kids as *mut _);
            }
            if parent == 0 || parent == root {
                return w;
            }
            w = parent;
        }
        w
    }
}

/// Whether `xid` is on screen (it and every window above it are mapped). True when there is
/// no X connection to ask (the overlays are then ordinary windows the window manager hides).
pub fn viewable(xid: u64) -> bool {
    with(|xlib, _, display| unsafe {
        let mut attrs: xlib::XWindowAttributes = std::mem::zeroed();
        (xlib.XGetWindowAttributes)(display, xid, &mut attrs) != 0
            && attrs.map_state == xlib::IsViewable
    })
    .unwrap_or(true)
}

/// Directly above the top-level window that holds `parent`, never above other applications'
/// windows. Does nothing while `parent` is not on screen.
pub fn raise_above(xid: u64, parent: u64) {
    if parent == 0 {
        return;
    }
    with(|xlib, _, display| unsafe {
        let mut attrs: xlib::XWindowAttributes = std::mem::zeroed();
        if (xlib.XGetWindowAttributes)(display, parent, &mut attrs) == 0
            || attrs.map_state != xlib::IsViewable
        {
            return;
        }
        let mut ch: xlib::XWindowChanges = std::mem::zeroed();
        ch.sibling = top_of(xlib, display, parent);
        ch.stack_mode = xlib::Above;
        (xlib.XConfigureWindow)(
            display,
            xid,
            (xlib::CWSibling | xlib::CWStackMode) as u32,
            &mut ch,
        );
        (xlib.XFlush)(display);
    });
}

/// Cut the window to `rects` (window coordinates): `bounding` is what is drawn (the 1-bit
/// fallback without a compositor), otherwise what takes the pointer. An empty list means no
/// part of the window takes it.
pub fn set_shape(xid: u64, bounding: bool, rects: &mut [XRectangle]) {
    let Some(xf) = libs().and_then(|l| l.xfixes.as_ref()) else {
        return;
    };
    with(|xlib, conn, display| unsafe {
        let region = (xf.XFixesCreateRegion)(display, rects.as_mut_ptr(), rects.len() as c_int);
        // ShapeBounding 0, ShapeInput 2.
        (xf.XFixesSetWindowShapeRegion)(display, xid, if bounding { 0 } else { 2 }, 0, 0, region);
        (xf.XFixesDestroyRegion)(display, region);
        if !bounding && !conn.embedded.contains_key(&xid) {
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
    let Some(xc) = libs().and_then(|l| l.xcursor.as_ref()) else {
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
    put_at(xid, composited, backdrop, frame, fw, fh, rects, (0, 0));
}

/// `put`, with the frame's top left at `at` in the window (a `<select>` list over its page).
#[allow(clippy::too_many_arguments)]
pub fn put_at(
    xid: u64,
    composited: bool,
    backdrop: u32,
    frame: &[u8],
    fw: i32,
    fh: i32,
    rects: &[(i32, i32, i32, i32)],
    at: (i32, i32),
) {
    with(|xlib, conn, display| unsafe {
        let Some(&gc) = conn.gcs.get(&xid) else {
            return;
        };
        let gc = gc as xlib::GC;
        let (depth, visual) = if let Some(&(d, v)) = conn.embedded.get(&xid) {
            (d, v as *mut xlib::Visual)
        } else if composited && conn.vis32 != 0 {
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
                let back = [bb as u8, bg as u8, br as u8, 255];
                for row in y..y + h {
                    let line = &frame[((row * fw + x) * 4) as usize..][..(w * 4) as usize];
                    for px in line.as_chunks::<4>().0 {
                        // Most of a panel is opaque or empty: those pixels need no arithmetic.
                        match px[3] {
                            255 => blended.extend_from_slice(&[px[0], px[1], px[2], 255]),
                            0 => blended.extend_from_slice(&back),
                            a => {
                                let inv = 255 - a as u32;
                                blended.extend_from_slice(&[
                                    (px[0] as u32 + (bb * inv + 127) / 255).min(255) as u8,
                                    (px[1] as u32 + (bg * inv + 127) / 255).min(255) as u8,
                                    (px[2] as u32 + (br * inv + 127) / 255).min(255) as u8,
                                    255,
                                ]);
                            }
                        }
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
                x + at.0,
                y + at.1,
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

/// Give the keyboard to the window now (it must be on screen).
pub fn focus(xid: u64) {
    with(|xlib, _, display| unsafe {
        let mut at: xlib::XWindowAttributes = std::mem::zeroed();
        if (xlib.XGetWindowAttributes)(display, xid, &mut at) != 0
            && at.map_state == xlib::IsViewable
        {
            (xlib.XSetInputFocus)(display, xid, 2, 0);
            (xlib.XFlush)(display);
        }
    });
}

/// Ask the window manager to activate the window (a managed one), and take the keyboard too.
pub fn activate(xid: u64) {
    with(|xlib, conn, display| unsafe {
        let mut ev: XEvent = std::mem::zeroed();
        ev.client_message = xlib::XClientMessageEvent {
            type_: ClientMessage,
            serial: 0,
            send_event: 1,
            display,
            window: xid,
            message_type: atom(xlib, display, "_NET_ACTIVE_WINDOW"),
            format: 32,
            data: xlib::ClientMessageData::from([1 as c_long, 0, 0, 0, 0]),
        };
        (xlib.XSendEvent)(
            display,
            conn.root,
            0,
            SubstructureRedirectMask | SubstructureNotifyMask,
            &mut ev,
        );
        let mut at: xlib::XWindowAttributes = std::mem::zeroed();
        if (xlib.XGetWindowAttributes)(display, xid, &mut at) != 0
            && at.map_state == xlib::IsViewable
        {
            (xlib.XSetInputFocus)(display, xid, 2, 0);
        }
        (xlib.XFlush)(display);
    });
}

/// The input method's focus follows the window's.
pub fn ime_focus(xid: u64, on: bool) {
    with(|xlib, conn, _| unsafe {
        if let Some(ic) = conn.ics.get(&xid) {
            if on {
                (xlib.XSetICFocus)(*ic as xlib::XIC);
            } else {
                (xlib.XUnsetICFocus)(*ic as xlib::XIC);
            }
        }
    });
}

/// Where the caret is (window pixels): the input method puts its candidates there.
pub fn set_ime_spot(xid: u64, x: i32, y: i32) {
    with(|xlib, conn, _| unsafe {
        if let Some(ic) = conn.ics.get(&xid) {
            let mut spot = xlib::XPoint {
                x: x as i16,
                y: y as i16,
            };
            let nested = (xlib.XVaCreateNestedList)(
                0,
                c"spotLocation".as_ptr(),
                &mut spot as *mut xlib::XPoint,
                std::ptr::null::<c_char>(),
            );
            (xlib.XSetICValues)(
                *ic as xlib::XIC,
                c"preeditAttributes".as_ptr(),
                nested,
                std::ptr::null::<c_char>(),
            );
            if !nested.is_null() {
                (xlib.XFree)(nested);
            }
        }
    });
}

fn dnd_message(xid: u64, src: u64, kind: fn(&Atoms) -> u64, data: [c_long; 5]) {
    with(|xlib, _, display| unsafe {
        let a = xatoms(xlib, display);
        let mut ev: XEvent = std::mem::zeroed();
        ev.client_message = xlib::XClientMessageEvent {
            type_: ClientMessage,
            serial: 0,
            send_event: 1,
            display,
            window: src,
            message_type: kind(a),
            format: 32,
            data: xlib::ClientMessageData::from(data),
        };
        let _ = xid;
        (xlib.XSendEvent)(display, src, 0, 0, &mut ev);
        (xlib.XFlush)(display);
    });
}

/// Answer the source's position: whether the window takes a drop here (copy).
pub fn dnd_status(xid: u64, src: u64, accept: bool) {
    let copy = with(|xlib, _, display| xatoms(xlib, display).copy).unwrap_or(0) as c_long;
    dnd_message(
        xid,
        src,
        |a| a.status,
        [
            xid as c_long,
            accept as c_long,
            0,
            0,
            if accept { copy } else { 0 },
        ],
    );
}

/// The drop was handled.
pub fn dnd_finished(xid: u64, src: u64, accepted: bool) {
    let copy = with(|xlib, _, display| xatoms(xlib, display).copy).unwrap_or(0) as c_long;
    dnd_message(
        xid,
        src,
        |a| a.finished,
        [
            xid as c_long,
            accepted as c_long,
            if accepted { copy } else { 0 },
            0,
            0,
        ],
    );
}

/// Whether `xid` is below the top-level window that holds `other` in the stacking order.
pub fn is_below(xid: u64, other: u64) -> bool {
    with(|xlib, conn, display| unsafe {
        let other_top = top_of(xlib, display, other);
        let (mut root, mut parent, mut kids, mut n) = (0u64, 0u64, std::ptr::null_mut(), 0u32);
        if (xlib.XQueryTree)(
            display,
            conn.root,
            &mut root,
            &mut parent,
            &mut kids,
            &mut n,
        ) == 0
        {
            return false;
        }
        let mut below = false;
        if !kids.is_null() {
            let list = std::slice::from_raw_parts(kids, n as usize);
            let (a, b) = (
                list.iter().position(|w| *w == xid),
                list.iter().position(|w| *w == other_top),
            );
            below = matches!((a, b), (Some(a), Some(b)) if a < b);
            (xlib.XFree)(kids as *mut _);
        }
        below
    })
    .unwrap_or(false)
}

/// The window with the keyboard focus and its ancestors up to (not including) the root, nearest
/// first. Empty when no window has it.
pub fn focus_chain() -> Vec<u64> {
    with(|xlib, conn, display| unsafe {
        let (mut f, mut revert) = (0u64, 0i32);
        (xlib.XGetInputFocus)(display, &mut f, &mut revert);
        let mut out = Vec::new();
        // 0 None, 1 PointerRoot.
        while f > 1 && f != conn.root && out.len() < 32 {
            out.push(f);
            f = parent_of(xlib, display, f);
        }
        out
    })
    .unwrap_or_default()
}

/// The parent of `xid` (its window, for a child of ours).
unsafe fn parent_of(xlib: &Xlib, display: *mut xlib::Display, xid: u64) -> u64 {
    let (mut root, mut parent, mut kids, mut n) = (0u64, 0u64, std::ptr::null_mut(), 0u32);
    unsafe {
        if (xlib.XQueryTree)(display, xid, &mut root, &mut parent, &mut kids, &mut n) != 0
            && !kids.is_null()
        {
            (xlib.XFree)(kids as *mut _);
        }
    }
    parent
}

/// `_NET_WM_MOVERESIZE` for `top` with button 1, from the pointer at (`x`, `y`) on the screen:
/// the press that starts it was ours, so our pointer grab is let go first (EWMH).
unsafe fn send_move_resize(
    xlib: &Xlib,
    display: *mut xlib::Display,
    root: u64,
    top: u64,
    x: c_int,
    y: c_int,
    direction: c_long,
) {
    if top == 0 {
        return;
    }
    unsafe {
        (xlib.XUngrabPointer)(display, 0);
        let mut ev: XEvent = std::mem::zeroed();
        ev.client_message = xlib::XClientMessageEvent {
            type_: ClientMessage,
            serial: 0,
            send_event: 1,
            display,
            window: top,
            message_type: atom(xlib, display, "_NET_WM_MOVERESIZE"),
            format: 32,
            data: xlib::ClientMessageData::from([x as c_long, y as c_long, direction, 1, 1]),
        };
        (xlib.XSendEvent)(
            display,
            root,
            0,
            SubstructureRedirectMask | SubstructureNotifyMask,
            &mut ev,
        );
        (xlib.XFlush)(display);
    }
}

/// Ask the window manager to move (`direction` 8) or resize (0-7) `top`, if button 1 is still
/// down (a drag that began on one of our windows, the sidebar's empty top row).
pub fn wm_move_resize(top: u64, direction: c_long) {
    with(|xlib, conn, display| unsafe {
        let (mut r, mut c) = (0u64, 0u64);
        let (mut rx, mut ry, mut wx, mut wy, mut mask) = (0, 0, 0, 0, 0u32);
        (xlib.XQueryPointer)(
            display, conn.root, &mut r, &mut c, &mut rx, &mut ry, &mut wx, &mut wy, &mut mask,
        );
        if mask & xlib::Button1Mask != 0 {
            send_move_resize(xlib, display, conn.root, top, rx, ry, direction);
        }
    });
}

/// Resize edges of the frameless window `top` (`w` x `h`): a 5 px band along each side and
/// 14 px squares at the corners, input-only, above the pages and the panels, each with its
/// resize cursor. `on` false (maximised, fullscreen) unmaps them.
pub fn set_edges(top: u64, w: i32, h: i32, on: bool) {
    const BAND: i32 = 5;
    const CORNER: i32 = 14;
    if top == 0 || w <= 0 || h <= 0 {
        return;
    }
    // (direction, cursor, x, y, width, height)
    let parts: [(c_long, &str, i32, i32, i32, i32); 8] = [
        (0, "top_left_corner", 0, 0, CORNER, CORNER),
        (1, "top_side", CORNER, 0, w - 2 * CORNER, BAND),
        (2, "top_right_corner", w - CORNER, 0, CORNER, CORNER),
        (3, "right_side", w - BAND, CORNER, BAND, h - 2 * CORNER),
        (
            4,
            "bottom_right_corner",
            w - CORNER,
            h - CORNER,
            CORNER,
            CORNER,
        ),
        (5, "bottom_side", CORNER, h - BAND, w - 2 * CORNER, BAND),
        (6, "bottom_left_corner", 0, h - CORNER, CORNER, CORNER),
        (7, "left_side", 0, CORNER, BAND, h - 2 * CORNER),
    ];
    let made = with(|xlib, conn, display| unsafe {
        if conn.edges.is_empty() || parent_of(xlib, display, conn.edges[0].0) != top {
            for (x, _) in conn.edges.drain(..) {
                (xlib.XDestroyWindow)(display, x);
            }
            for p in parts.iter() {
                let mut at: XSetWindowAttributes = std::mem::zeroed();
                at.event_mask = ButtonPressMask;
                let x = (xlib.XCreateWindow)(
                    display,
                    top,
                    p.2,
                    p.3,
                    p.4.max(1) as c_uint,
                    p.5.max(1) as c_uint,
                    0,
                    0,
                    xlib::InputOnly as c_uint,
                    std::ptr::null_mut(),
                    CWEventMask,
                    &mut at,
                );
                conn.edges.push((x, p.0));
            }
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    let edges = with(|_, conn, _| conn.edges.clone()).unwrap_or_default();
    if made {
        for (k, (x, _)) in edges.iter().enumerate() {
            set_cursor(*x, parts[k].1);
        }
    }
    with(|xlib, _, display| unsafe {
        for (k, (x, _)) in edges.iter().enumerate() {
            let p = parts[k];
            (xlib.XMoveResizeWindow)(
                display,
                *x,
                p.2,
                p.3,
                p.4.max(1) as c_uint,
                p.5.max(1) as c_uint,
            );
            if on {
                (xlib.XMapRaised)(display, *x);
            } else {
                (xlib.XUnmapWindow)(display, *x);
            }
        }
        (xlib.XFlush)(display);
    });
}

/// Keep the resize edges above everything else in the window (after a restack).
pub fn raise_edges() {
    with(|xlib, _conn, display| unsafe {
        for (x, _) in _conn.edges.iter() {
            (xlib.XRaiseWindow)(display, *x);
        }
        (xlib.XFlush)(display);
    });
}

/// The colour (0xRRGGBB) of pixel (`x`, `y`) of the window `xid` as it is drawn now, its child
/// windows (the pages) included; None when it cannot be read (unmapped, outside).
pub fn sample_pixel(xid: u64, x: i32, y: i32) -> Option<u32> {
    with(|xlib, _, display| unsafe {
        // XGetImage of a window that is not viewable, or outside it, is an error.
        let mut at: xlib::XWindowAttributes = std::mem::zeroed();
        if (xlib.XGetWindowAttributes)(display, xid, &mut at) == 0
            || at.map_state != xlib::IsViewable
            || x < 0
            || y < 0
            || x >= at.width
            || y >= at.height
        {
            return None;
        }
        let img = (xlib.XGetImage)(display, xid, x, y, 1, 1, !0, ZPixmap);
        if img.is_null() {
            return None;
        }
        let p = (xlib.XGetPixel)(img, 0, 0) as u32;
        (xlib.XDestroyImage)(img);
        Some(p & 0x00ff_ffff)
    })
    .flatten()
}

/// What the page window `xid` shows now, its child windows included, as 4 bytes a pixel (blue
/// first) with a width and height: the part a picture of `to_w` x `to_h` needs
/// (`tabs::thumbs::part`), at most 4 times that size. The X server makes it that small, so a big
/// window costs no more than a small one. None when the window cannot be read.
pub fn picture(xid: u64, to_w: usize, to_h: usize) -> Option<(Vec<u8>, usize, usize)> {
    use x11_dl::xrender::{XRenderPictureAttributes, XTransform};
    const CP_SUBWINDOW_MODE: c_ulong = 1 << 8;
    const PICT_OP_SRC: c_int = 1;
    let xrender = libs()?.xrender.as_ref()?;
    with(|xlib, _, display| unsafe {
        let mut at: xlib::XWindowAttributes = std::mem::zeroed();
        if (xlib.XGetWindowAttributes)(display, xid, &mut at) == 0
            || at.map_state != xlib::IsViewable
            || at.width < 16
            || at.height < 16
        {
            return None;
        }
        let (left, cw, ch) =
            crate::tabs::thumbs::part(at.width as usize, at.height as usize, to_w, to_h);
        let w = cw.min(to_w * 4);
        let h = (ch * w / cw).max(1);
        let format = (xrender.XRenderFindVisualFormat)(display, at.visual);
        if format.is_null() {
            return None;
        }
        let pixmap =
            (xlib.XCreatePixmap)(display, xid, w as c_uint, h as c_uint, at.depth as c_uint);
        let mut attrs: XRenderPictureAttributes = std::mem::zeroed();
        attrs.subwindow_mode = xlib::IncludeInferiors;
        let from = (xrender.XRenderCreatePicture)(display, xid, format, CP_SUBWINDOW_MODE, &attrs);
        let to = (xrender.XRenderCreatePicture)(display, pixmap, format, 0, &attrs);
        let fixed = |v: f64| (v * 65536.0) as c_int;
        let mut t = XTransform {
            matrix: [
                [fixed(cw as f64 / w as f64), 0, fixed(left as f64)],
                [0, fixed(ch as f64 / h as f64), 0],
                [0, 0, fixed(1.0)],
            ],
        };
        (xrender.XRenderSetPictureTransform)(display, from, &mut t);
        (xrender.XRenderComposite)(
            display,
            PICT_OP_SRC,
            from,
            0,
            to,
            0,
            0,
            0,
            0,
            0,
            0,
            w as c_uint,
            h as c_uint,
        );
        let img = (xlib.XGetImage)(display, pixmap, 0, 0, w as c_uint, h as c_uint, !0, ZPixmap);
        (xrender.XRenderFreePicture)(display, from);
        (xrender.XRenderFreePicture)(display, to);
        (xlib.XFreePixmap)(display, pixmap);
        if img.is_null() {
            return None;
        }
        let i = &*img;
        let line = i.bytes_per_line as usize;
        // Every server Rimba runs on has this layout; another one gives no picture.
        let known = i.bits_per_pixel == 32
            && i.byte_order == xlib::LSBFirst
            // (An image of a pixmap has no masks of its own.)
            && (*at.visual).red_mask == 0x00ff_0000
            && line >= w * 4;
        let px = known.then(|| {
            let data = std::slice::from_raw_parts(i.data as *const u8, line * h);
            let mut out = Vec::with_capacity(w * h * 4);
            for row in data.chunks_exact(line) {
                out.extend_from_slice(&row[..w * 4]);
            }
            out
        });
        (xlib.XDestroyImage)(img);
        px.map(|p| (p, w, h))
    })
    .flatten()
}
