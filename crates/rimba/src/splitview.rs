//! Split view's windows (kaizen run 2026-12-11-tab-tearout-split): the dividers between panes,
//! the outline that shows where a dragged tab would land, and the ring round the active pane.
//! All are plain X children of Rimba's window, like the pages: 24-bit, drawn with a fill colour
//! and shaped with a 1-bit region (an X child is not blended, so no wash and no shadow).
//! The layout itself is `split.rs`; which tabs are split is `tabs.rs`.

use crate::split::{self, Divider, Edge, R};
use crate::views::{self, with_ui};
use crate::xsurface::{self, Ev};
use std::cell::RefCell;

/// The drop outline: 2 px, 16 px corners, 8 px inside the half it shows (DESIGN.md, Split view).
const OUTLINE_W: i32 = 2;
const OUTLINE_R: i32 = 16;
const OUTLINE_INSET: i32 = 8;
/// The divider's grip: 4 x 36, 6 x 48 while the pointer is on it.
const GRIP: (i32, i32) = (4, 36);
const GRIP_HOT: (i32, i32) = (4, 48);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    /// Beside pane `tab`, on its `edge`.
    Edge(u32, Edge),
    /// In pane `tab`'s place.
    Replace(u32),
}

#[derive(Default)]
struct Ring {
    xid: u64,
    rect: (i32, i32, i32, i32),
    color: u32,
    mapped: bool,
}

struct Div {
    xid: u64,
    d: Divider,
    hot: bool,
}

#[derive(Default)]
struct State {
    dividers: Vec<Div>,
    /// The divider being dragged (its index), and the pointer's offset from its start.
    dragging: Option<usize>,
    outline: Ring,
    active: Ring,
    target: Option<Target>,
}

thread_local! {
    static ST: RefCell<State> = RefCell::new(State::default());
}

// ---------------------------------------------------------------- colours

fn dark_mono() -> (bool, bool) {
    let dark = views::surface_color() == 0xFF21_3625 || views::surface_color() == 0xFF30_3030;
    (dark, crate::settingsview::palette() == "mono")
}

/// `--moss` of the current theme (tokens.css), as 0xRRGGBB.
fn moss() -> u32 {
    match dark_mono() {
        (false, false) => 0x3E_7329,
        (true, false) => 0x7E_B762,
        (false, true) => 0x23_2323,
        (true, true) => 0xDF_DFDF,
    }
}

/// `--control-line` of the current theme.
fn control_line() -> u32 {
    match dark_mono() {
        (false, false) => 0x7A_8378,
        (true, false) => 0x68_7268,
        (false, true) => 0x80_8080,
        (true, true) => 0x6F_6F6F,
    }
}

// ---------------------------------------------------------------- shapes

fn rect(x: i32, y: i32, w: i32, h: i32) -> crate::xsurface::XRectangle {
    crate::xsurface::XRectangle {
        x: x as i16,
        y: y as i16,
        width: w.max(0) as u16,
        height: h.max(0) as u16,
    }
}

/// How far in from the side a rounded rectangle `h` tall with corner radius `r` is at row `y`.
fn inset(h: i32, r: i32, y: i32) -> i32 {
    let r = r.max(0);
    let dy = if y < r {
        r - y
    } else if y >= h - r {
        y - (h - r) + 1
    } else {
        return 0;
    };
    let dy = dy as f32 - 0.5;
    (r as f32 - ((r * r) as f32 - dy * dy).max(0.0).sqrt()).round() as i32
}

/// The pixels of a `t` wide ring round a `w` x `h` rounded rectangle (radius `r`), one or two
/// runs per row: the 1-bit shape the outline and the active ring are cut to.
pub fn ring_rects(w: i32, h: i32, r: i32, t: i32) -> Vec<crate::xsurface::XRectangle> {
    let mut out = Vec::new();
    let (iw, ih, ir) = (w - 2 * t, h - 2 * t, (r - t).max(0));
    for y in 0..h {
        let o = inset(h, r, y);
        let iy = y - t;
        if iy < 0 || iy >= ih || iw <= 0 {
            out.push(rect(o, y, w - 2 * o, 1));
            continue;
        }
        let i = t + inset(ih, ir, iy);
        out.push(rect(o, y, (i - o).max(1), 1));
        out.push(rect(w - i, y, (i - o).max(1), 1));
    }
    // Rows that are the same are one rectangle.
    let mut merged: Vec<crate::xsurface::XRectangle> = Vec::new();
    for r in out {
        if let Some(m) = merged.iter_mut().rev().take(2).find(|m| {
            m.x == r.x && m.width == r.width && m.y as i32 + m.height as i32 == r.y as i32
        }) {
            m.height += 1;
        } else {
            merged.push(r);
        }
    }
    merged
}

// ---------------------------------------------------------------- windows

fn host() -> u64 {
    views::main_xid()
}

fn child(title: &str, r: (i32, i32, i32, i32)) -> Option<u64> {
    let host = host();
    if host == 0 || !xsurface::open() {
        return None;
    }
    xsurface::create(&xsurface::Spec {
        title,
        parent: host,
        composited: false,
        x: r.0,
        y: r.1,
        w: r.2.max(1),
        h: r.3.max(1),
        focusable: false,
        override_redirect: false,
        keys: false,
        dnd: false,
        embed: true,
    })
}

/// Put the ring `g` at `r` (window coordinates), `t` wide with corners `radius`, in `color`.
fn show_ring(g: &mut Ring, title: &str, r: (i32, i32, i32, i32), t: i32, radius: i32, color: u32) {
    if g.xid == 0 {
        let Some(x) = child(title, r) else { return };
        g.xid = x;
        xsurface::set_shape(x, false, &mut []);
        g.rect = (0, 0, 0, 0);
    }
    if g.rect != r {
        xsurface::place(g.xid, r.0, r.1, r.2, r.3, false);
        xsurface::set_shape(g.xid, true, &mut ring_rects(r.2, r.3, radius, t));
        g.rect = r;
    }
    if g.color != color {
        xsurface::fill(g.xid, color);
        g.color = color;
    }
    if !g.mapped {
        xsurface::map(g.xid);
        g.mapped = true;
    }
    xsurface::raise(g.xid);
}

fn hide_ring(g: &mut Ring) {
    if g.mapped {
        xsurface::unmap(g.xid);
        g.mapped = false;
    }
}

fn draw_divider(d: &Div) {
    let (w, h) = (d.d.rect.w, d.d.rect.h);
    if w <= 0 || h <= 0 {
        return;
    }
    let bg = views::surface_color() & 0x00ff_ffff;
    let grip = if d.hot { moss() } else { control_line() };
    let (gw, gl) = if d.hot { GRIP_HOT } else { GRIP };
    let (gx, gy, gww, ghh) = match d.d.dir {
        split::Dir::Row => ((w - gw) / 2, (h - gl) / 2, gw, gl),
        split::Dir::Column => ((w - gl) / 2, (h - gw) / 2, gl, gw),
    };
    let mut frame = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let on = x >= gx && x < gx + gww && y >= gy && y < gy + ghh;
            // Round ends: the grip's corner pixels stay the background.
            let corner = (x == gx || x == gx + gww - 1) && (y == gy || y == gy + ghh - 1);
            let c = if on && !corner { grip } else { bg };
            frame.extend_from_slice(&[
                (c & 0xff) as u8,
                (c >> 8 & 0xff) as u8,
                (c >> 16 & 0xff) as u8,
                0xff,
            ]);
        }
    }
    xsurface::put(d.xid, false, bg, &frame, w, h, &[(0, 0, w, h)]);
}

/// The dividers follow the split shown (`area` in window coordinates), or go when none is.
pub fn sync_dividers(area: Option<cef::Rect>) {
    let want: Vec<Divider> = area
        .and_then(|a| {
            let tab = views::shown_tab()?;
            let r = R {
                x: a.x,
                y: a.y,
                w: a.width,
                h: a.height,
            };
            with_ui(|ui| {
                ui.split
                    .as_ref()
                    .filter(|s| s.contains(tab))
                    .map(|s| s.dividers(r))
            })
        })
        .unwrap_or_default();
    let mut raised = false;
    ST.with(|st| {
        let mut st = st.borrow_mut();
        // Fewer: the extra ones go (never the one being dragged: it is first in its split).
        while st.dividers.len() > want.len() {
            if let Some(d) = st.dividers.pop() {
                xsurface::destroy(d.xid);
            }
        }
        if st.dragging.is_some_and(|i| i >= st.dividers.len()) {
            st.dragging = None;
        }
        for (k, d) in want.into_iter().enumerate() {
            let rr = (d.rect.x, d.rect.y, d.rect.w, d.rect.h);
            if k >= st.dividers.len() {
                let Some(x) = child("Rimba split divider", rr) else {
                    return;
                };
                let cursor = if d.dir == split::Dir::Row {
                    ["sb_h_double_arrow", "col-resize"]
                } else {
                    ["sb_v_double_arrow", "row-resize"]
                };
                for c in cursor {
                    xsurface::set_cursor(x, c);
                }
                let div = Div {
                    xid: x,
                    d,
                    hot: false,
                };
                draw_divider(&div);
                xsurface::map(x);
                xsurface::raise(x);
                st.dividers.push(div);
                raised = true;
                continue;
            }
            let cur = &mut st.dividers[k];
            if cur.d != d {
                let resized =
                    cur.d.rect.w != d.rect.w || cur.d.rect.h != d.rect.h || cur.d.dir != d.dir;
                xsurface::place(cur.xid, rr.0, rr.1, rr.2, rr.3, false);
                cur.d = d;
                if resized {
                    draw_divider(cur);
                }
            }
        }
    });
    sync_active_ring();
    if raised {
        crate::panel::restack_embedded();
    }
}

/// The 1 px ring round the active pane, only while a split is shown.
fn sync_active_ring() {
    let r = views::split_layout().and_then(|(_, panes)| {
        let tab = views::shown_tab()?;
        panes.into_iter().find(|p| p.0 == tab).map(|p| p.2)
    });
    let color = moss();
    ST.with(|st| {
        let mut st = st.borrow_mut();
        match r {
            Some(r) => show_ring(
                &mut st.active,
                "Rimba active pane",
                (r.x, r.y, r.w, r.h),
                1,
                0,
                color,
            ),
            None => hide_ring(&mut st.active),
        }
    });
}

/// Another window became the active one: the dividers and rings (children of the window that
/// was) go, and are made again in the new one at its next layout.
pub fn reset() {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        for d in st.dividers.drain(..) {
            xsurface::destroy(d.xid);
        }
        let st = &mut *st;
        for g in [&mut st.outline, &mut st.active] {
            if g.xid != 0 {
                xsurface::destroy(g.xid);
            }
            *g = Ring::default();
        }
        st.dragging = None;
        st.target = None;
    });
}

// ---------------------------------------------------------------- dropping a tab on the page

/// The panes on screen (screen coordinates) with their tabs: the split's, or the one page.
fn panes_on_screen() -> Vec<(u32, R)> {
    let b = views::window_rect();
    let panes: Vec<(u32, R)> = match views::split_layout() {
        Some((_, p)) => p.into_iter().map(|(t, _, r)| (t, r)).collect(),
        None => {
            let st = with_ui(|ui| ui.page_tab.map(|t| (t, views::page_rect_in_window(ui))));
            st.map(|(t, r)| {
                vec![(
                    t,
                    R {
                        x: r.x,
                        y: r.y,
                        w: r.width,
                        h: r.height,
                    },
                )]
            })
            .unwrap_or_default()
        }
    };
    panes
        .into_iter()
        .map(|(t, r)| {
            (
                t,
                R {
                    x: r.x + b.x,
                    y: r.y + b.y,
                    ..r
                },
            )
        })
        .collect()
}

/// What dropping tab `tab` at screen `x`, `y` would do, if anything.
pub fn target_at(tab: u32, x: i32, y: i32) -> Option<(Target, R)> {
    crate::tabs::normal_tab(tab)?;
    let panes = panes_on_screen();
    let (pane, r) = panes.iter().copied().find(|(_, r)| r.contains(x, y))?;
    let group = crate::tabs::split_tabs(pane);
    let full = group.len() >= split::MAX_PANES && !group.contains(&tab);
    match split::edge_at(r, x, y) {
        Some(_) if pane == tab => None,
        Some(_) if full => None,
        // Its own split of two: dropped beside the other pane, it only changes sides.
        Some(edge) => Some((Target::Edge(pane, edge), split::half(r, edge))),
        // The middle swaps the pane's tab, only in a split and for a tab not in one.
        None if group.len() > 1 && pane != tab && crate::tabs::split_tabs(tab).is_empty() => {
            Some((Target::Replace(pane), r))
        }
        None => None,
    }
}

/// A tab is dragged over the window at screen `x`, `y`: the outline shows where it would land.
/// `zone` is whether the pointer is over the Save zone (which wins). Returns whether there is a
/// target.
pub fn track(tab: u32, x: i32, y: i32, zone: bool) -> bool {
    let t = if zone || !views::MANY_WINDOWS {
        None
    } else {
        target_at(tab, x, y)
    };
    let b = views::window_rect();
    let color = moss();
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.target = t.map(|t| t.0);
        match t {
            Some((_, r)) => {
                let o = OUTLINE_INSET;
                let rr = (r.x - b.x + o, r.y - b.y + o, r.w - 2 * o, r.h - 2 * o);
                show_ring(
                    &mut st.outline,
                    "Rimba split outline",
                    rr,
                    OUTLINE_W,
                    OUTLINE_R,
                    color,
                );
            }
            None => hide_ring(&mut st.outline),
        }
    });
    if t.is_some() {
        crate::panel::restack_embedded();
        views::raise_flyer();
    }
    t.is_some()
}

/// The drag left the page or ended: no outline.
pub fn clear() {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.target = None;
        hide_ring(&mut st.outline);
    });
}

/// The dragged tab `tab` was let go: split (or swap) where the outline was. False when there was
/// no target or it could not be done.
pub fn drop(tab: u32) -> bool {
    let t = ST.with(|st| st.borrow().target);
    clear();
    match t {
        Some(Target::Edge(pane, edge)) => crate::tabs::split_with(pane, edge, tab),
        Some(Target::Replace(pane)) => crate::tabs::replace_pane(pane, tab),
        None => false,
    }
}

// ---------------------------------------------------------------- events

/// A press in Rimba's window outside its panels landed on window `sub` (a page): in split view,
/// that pane becomes the active one.
pub fn host_click(sub: u64) {
    if sub == 0 {
        return;
    }
    let tab = with_ui(|ui| ui.panes.iter().find(|p| p.1 == sub).map(|p| p.0));
    if let Some(tab) = tab {
        crate::tabs::activate(tab);
    }
}

/// The dividers' own events: hover, press and drag. True when `ev` was one of them.
pub fn event(ev: &Ev) -> bool {
    let xid = match ev {
        Ev::Button { xid, .. }
        | Ev::Motion { xid, .. }
        | Ev::Crossing { xid, .. }
        | Ev::Expose { xid } => *xid,
        _ => return false,
    };
    let Some(k) = ST.with(|st| st.borrow().dividers.iter().position(|d| d.xid == xid)) else {
        return false;
    };
    match *ev {
        Ev::Expose { .. } => ST.with(|st| draw_divider(&st.borrow().dividers[k])),
        Ev::Crossing { enter, .. } => ST.with(|st| {
            let mut st = st.borrow_mut();
            if st.dragging.is_none() {
                st.dividers[k].hot = enter;
                draw_divider(&st.dividers[k]);
            }
        }),
        Ev::Button {
            button: 1, press, ..
        } => {
            ST.with(|st| {
                let mut st = st.borrow_mut();
                st.dragging = press.then_some(k);
                if !press {
                    st.dividers[k].hot = false;
                    draw_divider(&st.dividers[k]);
                }
            });
            // Let go: where the divider ended is applied at once.
            if !press {
                apply_pending();
            }
        }
        Ev::Motion { x, y, .. } => {
            let go = ST.with(|st| {
                let st = st.borrow();
                (st.dragging == Some(k)).then(|| st.dividers[k].d.clone())
            });
            if let Some(d) = go {
                // The pointer in the window's coordinates, then as a share of the split.
                let (px, py) = (d.rect.x + x, d.rect.y + y);
                let frac = match d.dir {
                    split::Dir::Row => {
                        (px - d.area.x - split::GAP / 2) as f32
                            / (d.area.w - split::GAP).max(1) as f32
                    }
                    split::Dir::Column => {
                        (py - d.area.y - split::GAP / 2) as f32
                            / (d.area.h - split::GAP).max(1) as f32
                    }
                };
                PENDING.with(|p| *p.borrow_mut() = Some((d.path.clone(), frac)));
                resize_soon();
            }
        }
        _ => {}
    }
    true
}

/// The pages of a split get at most one new size per `FRAME` while the divider is dragged: each
/// size is a whole relayout of each page, and a page like a video grid takes longer than the
/// pointer's events come, so a size per event left the pages behind the divider.
const FRAME: std::time::Duration = std::time::Duration::from_millis(16);

thread_local! {
    static PENDING: RefCell<Option<(Vec<u8>, f32)>> = const { RefCell::new(None) };
    static LAST: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
    static SOON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn resize_soon() {
    let since = LAST.with(|l| l.get()).map(|t| t.elapsed());
    match since {
        Some(e) if e < FRAME => {
            if !SOON.with(|s| s.replace(true)) {
                let wait = (FRAME - e).as_millis() as i64 + 1;
                crate::bridge::post_ui_delayed(wait, || {
                    SOON.with(|s| s.set(false));
                    resize_soon();
                });
            }
        }
        _ => apply_pending(),
    }
}

fn apply_pending() {
    if let Some((path, frac)) = PENDING.with(|p| p.borrow_mut().take()) {
        LAST.with(|l| l.set(Some(std::time::Instant::now())));
        crate::tabs::set_split_frac(&path, frac);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_has_a_hole() {
        let r = ring_rects(100, 80, 16, 2);
        let covers = |x: i16, y: i16| {
            r.iter().any(|q| {
                x >= q.x && x < q.x + q.width as i16 && y >= q.y && y < q.y + q.height as i16
            })
        };
        assert!(
            covers(50, 0) && covers(50, 1) && !covers(50, 2),
            "top edge, 2 px"
        );
        assert!(covers(0, 40) && covers(99, 40), "both sides");
        assert!(!covers(50, 40), "the middle is open");
        assert!(!covers(0, 0), "the corner is round");
    }
}
