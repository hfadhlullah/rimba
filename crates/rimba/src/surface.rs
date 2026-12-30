//! What a panel's window is made from and what happens in it: the types both backends of
//! `xsurface` (X11, and `windows/xsurface.rs`) share.

/// What the pointer, the keyboard or a drag did in a window of ours (window coordinates in pixels).
// Some events are the X server's alone.
#[cfg_attr(windows, allow(dead_code))]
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
    /// The same, on Windows, where the system says what a key types: the event for CEF as it is.
    #[cfg(windows)]
    NativeKey {
        xid: u64,
        event: cef::KeyEvent,
    },
    /// The wheel turned by `dx`, `dy` (120 is one notch; a touchpad sends less).
    #[cfg(windows)]
    Wheel {
        xid: u64,
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
        state: u32,
    },
    /// What the input method is composing, and where its caret is in it (UTF-16 units). None:
    /// the composition ended without text.
    #[cfg(windows)]
    Compose {
        xid: u64,
        text: Option<(String, u32)>,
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
    /// Files by their full paths (Windows; on X11 they are in `uris`).
    pub files: Vec<String>,
}

/// How a panel window is made.
#[cfg_attr(windows, allow(dead_code))]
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
