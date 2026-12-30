//! The flyer: a small overlay window that carries a dragged tab or card across the page, and flies
//! a saved item from the right edge into the Shelf (the concept's one-page throw arc, done with
//! separate windows: a window cannot rotate or cast a shadow, so the flyer is a plain rounded chip
//! moved every 8 ms along the concept's curve).
//!
//! Also here: a drag that leaves the window it started in (a tab dragged out of the sidebar, a card
//! dragged out of the Box). The view keeps the pointer while the button is down, so it keeps
//! getting moves past its own edge and reports them (`drag.out`, `drag.in`, `drag.end`, screen
//! coordinates); this module shows the flyer and the drop zone and decides what the release does.

use cef::*;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use crate::messages::{self, DropNear, DropOver, DropTarget, Empty, FlyerShow};
use crate::platform::WindowId;
use crate::views::{self, px, with_ui};

/// A tab chip: icon and title.
pub const CHIP_W: i32 = 240;
pub const CHIP_H: i32 = 40;
/// A saved item in flight (the concept's start and end sizes are close to this).
pub const THROW: i32 = 64;
const ARC_MS: f32 = 640.0;
/// The concept's `--near` reaches this far (px) from the zone.
const NEAR_PX: f32 = 380.0;

// ---------------------------------------------------------------- the window

pub fn show(what: &FlyerShow, rect: &Rect) {
    if crate::panel::enabled(crate::panel::Kind::Flyer) {
        crate::panel::wake(crate::panel::Kind::Flyer);
        crate::panel::emit(
            crate::panel::Kind::Flyer,
            "flyer.show",
            &messages::to_json(what),
        );
        let newly = with_ui(|ui| !std::mem::replace(&mut ui.flyer_open, true));
        let parent = with_ui(|ui| ui.window.clone()).map_or(0, |w| w.xid());
        let (r, b) = (clamped(rect), bounds());
        crate::panel::show(
            crate::panel::Kind::Flyer,
            (r.x, r.y, r.width, r.height),
            parent,
            (b.x, b.y, b.width, b.height),
        );
        crate::panel::raise(crate::panel::Kind::Flyer);
        // No refocus here (the CEF flyer below needs one): this window is override-redirect and
        // never takes the keyboard, so there is nothing to give back, and a refocus would move
        // the keyboard out of the sidebar that holds the dragged row.
        let _ = newly;
        return;
    }
    let Some(w) = with_ui(|ui| ui.flyer_win.clone()) else {
        return;
    };
    if let Some(v) = with_ui(|ui| ui.flyer.clone()) {
        views::emit(&v, "flyer.show", &messages::to_json(what));
    }
    let newly = with_ui(|ui| !std::mem::replace(&mut ui.flyer_open, true));
    w.set_bounds(Some(rect));
    if w.is_visible() != 1 {
        w.show();
        crate::platform::set_skip_taskbar(&w, true);
        views::attach(&w);
    }
    place(rect, 8);
    if newly {
        // Mapping a window can move the keyboard to it: give it back to the page.
        crate::tabs::refocus();
        crate::bridge::post_ui_delayed(80, crate::tabs::refocus);
    }
}

thread_local! {
    /// A tab dragged outside every Rimba window (tear-out): its chip follows the pointer over
    /// the whole screen instead of staying in the window.
    static LOOSE: Cell<bool> = const { Cell::new(false) };
}

/// Where the flyer may be: the window's rect, or the screen under it while a tab is out of every
/// Rimba window.
fn bounds() -> Rect {
    let b = views::window_rect();
    if !LOOSE.with(|l| l.get()) {
        return b;
    }
    let p = crate::platform::pointer_position().unwrap_or((b.x, b.y));
    display_get_nearest_point(Some(&Point { x: p.0, y: p.1 }), 1).map_or(b, |d| d.bounds())
}

/// Whether screen point `x`, `y` is in one of Rimba's windows: its id.
fn window_at(x: i32, y: i32) -> Option<u32> {
    // With one window a tab let go anywhere is still in it, and flies back.
    if !views::MANY_WINDOWS {
        return Some(views::active_window());
    }
    // Where windows overlap, the one on top (the window manager's stacking order; the active
    // window first when it gives none).
    let stack = crate::platform::stacking();
    let rank = |id: u32| {
        views::window_of(id)
            .and_then(|w| stack.iter().position(|s| *s == w.xid()))
            .map_or(-1, |p| p as i64)
    };
    let mut under: Vec<(u32, i64)> = views::window_rects()
        .into_iter()
        .filter(|(_, r)| x >= r.x && y >= r.y && x < r.x + r.width && y < r.y + r.height)
        .map(|(id, _)| (id, rank(id)))
        .collect();
    under.sort_by_key(|(_, r)| -r);
    under.first().map(|(id, _)| *id)
}

fn set_loose(on: bool) {
    if LOOSE.with(|l| l.replace(on)) != on {
        let text = if on { "New window" } else { "" };
        if crate::panel::enabled(crate::panel::Kind::Flyer) {
            crate::panel::emit(
                crate::panel::Kind::Flyer,
                "flyer.note",
                &messages::to_json(&messages::FlyerNote { text: text.into() }),
            );
        }
    }
}

/// The flyer never leaves the tab window (or the screen, `bounds`): its position is clamped.
fn clamped(rect: &Rect) -> Rect {
    let b = bounds();
    Rect {
        x: rect.x.clamp(b.x, (b.x + b.width - rect.width).max(b.x)),
        y: rect.y.clamp(b.y, (b.y + b.height - rect.height).max(b.y)),
        ..*rect
    }
}

/// Move the flyer (and keep its rounded shape).
pub fn place(rect: &Rect, radius: i32) {
    if crate::panel::enabled(crate::panel::Kind::Flyer) {
        // Only the X window moves; the page is not drawn again (its size rarely changes).
        let (r, b) = (clamped(rect), bounds());
        crate::panel::place(
            crate::panel::Kind::Flyer,
            (r.x, r.y, r.width, r.height),
            (b.x, b.y, b.width, b.height),
        );
        crate::panel::raise(crate::panel::Kind::Flyer);
        return;
    }
    let Some(w) = with_ui(|ui| ui.flyer_win.clone()) else {
        return;
    };
    let rect = &clamped(rect);
    w.set_bounds(Some(rect));
    crate::platform::place_window(&w, rect);
    crate::platform::set_shape(
        &w,
        rect.width,
        rect.height,
        radius,
        crate::platform::ALL_CORNERS,
        0,
    );
    w.bring_to_top();
    crate::platform::raise_window(&w);
}

pub fn hide() {
    FLY_GEN.fetch_add(1, Ordering::SeqCst);
    let pending = FLY.with(|f| f.borrow_mut().take().and_then(|mut x| x.done.take()));
    let w = with_ui(|ui| {
        ui.flyer_open = false;
        ui.flyer_win.clone()
    });
    if crate::panel::enabled(crate::panel::Kind::Flyer) {
        crate::panel::hide(crate::panel::Kind::Flyer);
    }
    if let Some(w) = w {
        w.hide();
    }
    // What was in flight lands (a save is never lost to a flyer that went away).
    if let Some(d) = pending {
        d();
    }
}

fn rect_now() -> Option<Rect> {
    if crate::panel::enabled(crate::panel::Kind::Flyer) {
        return crate::panel::rect(crate::panel::Kind::Flyer).map(|r| Rect {
            x: r.0,
            y: r.1,
            width: r.2,
            height: r.3,
        });
    }
    let w = with_ui(|ui| ui.flyer_win.clone())?;
    crate::platform::window_bounds(&w)
}

// ---------------------------------------------------------------- the flight

struct Fly {
    from: Rect,
    to: Rect,
    started: Instant,
    ms: f32,
    arc: bool,
    radius: i32,
    done: Option<Box<dyn FnOnce()>>,
}

thread_local! {
    static FLY: RefCell<Option<Fly>> = const { RefCell::new(None) };
    /// Where the next throw starts (the flyer's rect, when a drag ended on the zone).
    static ORIGIN: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
}

static FLY_GEN: AtomicU32 = AtomicU32::new(0);

wrap_task! {
    struct FlyTick {
        mine: u32,
    }

    impl Task {
        fn execute(&self) {
            if FLY_GEN.load(Ordering::SeqCst) == self.mine {
                fly_step(self.mine);
            }
        }
    }
}

fn lerp(a: i32, b: i32, t: f32) -> i32 {
    (a as f32 + (b - a) as f32 * t).round() as i32
}

fn fly_step(mine: u32) {
    let now = FLY.with(|f| {
        let f = f.borrow();
        let fl = f.as_ref()?;
        let t = (fl.started.elapsed().as_secs_f32() * 1000.0 / fl.ms).min(1.0);
        // The concept's curves: x glides, y lifts first and then settles (`--ease-arc-x/y`).
        let (ex, ey) = if fl.arc {
            (
                views::bezier(0.5, 0.0, 0.3, 1.0, t),
                views::bezier(0.4, -0.45, 0.6, 1.0, t),
            )
        } else {
            let e = views::bezier(0.23, 1.0, 0.32, 1.0, t);
            (e, e)
        };
        let r = Rect {
            x: lerp(fl.from.x, fl.to.x, ex),
            y: lerp(fl.from.y, fl.to.y, ey),
            width: lerp(fl.from.width, fl.to.width, ex).max(8),
            height: lerp(fl.from.height, fl.to.height, ex).max(8),
        };
        Some((r, fl.radius, t))
    });
    let Some((r, radius, t)) = now else { return };
    place(&r, radius);
    if t >= 1.0 {
        let done = FLY.with(|f| f.borrow_mut().take().and_then(|mut x| x.done.take()));
        if let Some(d) = done {
            d();
        }
    } else {
        let mut task = FlyTick::new(mine);
        post_delayed_task(ThreadId::UI, Some(&mut task), 8);
    }
}

/// Fly the shown flyer from `from` to `to` over `ms`; `done` runs on arrival.
pub fn fly(from: Rect, to: Rect, ms: f32, arc: bool, radius: i32, done: Box<dyn FnOnce()>) {
    // A flight still going is cut short: what it was carrying lands at once (a save must never be
    // lost to the next one).
    let earlier = FLY.with(|f| f.borrow_mut().take().and_then(|mut x| x.done.take()));
    if let Some(d) = earlier {
        d();
    }
    let mine = FLY_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    FLY.with(|f| {
        *f.borrow_mut() = Some(Fly {
            from,
            to,
            started: Instant::now(),
            ms,
            arc,
            radius,
            done: Some(done),
        })
    });
    fly_step(mine);
}

// ---------------------------------------------------------------- the throw into the Shelf

/// Where the next throw starts: the centre of this point.
pub fn set_origin(x: i32, y: i32) {
    ORIGIN.with(|o| o.set(Some((x, y))));
}

/// A save reached the Box: fly it into the Shelf (the first slot, or the grip when the Shelf is
/// collapsed), opening the sidebar for a moment so the slot is on screen. `land` runs when it
/// arrives (the Shelf lights the new tile). With nowhere to fly to, or with reduced motion,
/// `land` runs at once.
pub fn throw(image: &str, title: &str, kind: &str, land: Box<dyn FnOnce()>) {
    let origin = ORIGIN.with(|o| o.take());
    let slot = with_ui(|ui| ui.shelf_slot.map(|s| (s, ui.reduce_motion)));
    let b = views::window_rect();
    let Some(slot) = slot
        .filter(|(_, reduce)| !reduce && b.width >= 100)
        .map(|(s, _)| s)
    else {
        if std::env::var_os("RIMBA_DEBUG").is_some() {
            eprintln!("[flyer] no throw: (slot, reduced motion) {slot:?}");
        }
        return land();
    };
    let (ox, oy) = origin.unwrap_or_else(|| {
        let z = views::zone_rect(&views::card_window_rect());
        (z.x + z.width / 2, z.y + z.height * 42 / 100)
    });
    // The slot, in screen coordinates: the sidebar window is 8 px inside the tab window.
    let to = Rect {
        x: b.x + px(views::SIDE_INSET) + slot.0,
        y: b.y + px(views::SIDE_INSET) + slot.1,
        width: slot.2.max(8),
        height: slot.3.max(8),
    };
    let from = Rect {
        x: ox - px(THROW) / 2,
        y: oy - px(THROW) / 2,
        width: px(THROW),
        height: px(THROW),
    };
    if std::env::var_os("RIMBA_DEBUG").is_some() {
        eprintln!("[flyer] throw from {ox},{oy}");
    }
    views::peek_sidebar(ARC_MS as u64 + 1800);
    let (k, src) = if !image.is_empty() {
        ("image", format!("rimba://ui/_box/{image}"))
    } else {
        ("chip", String::new())
    };
    let _ = kind;
    show(
        &FlyerShow {
            kind: k.into(),
            title: title.into(),
            src,
        },
        &from,
    );
    fly(
        from,
        to,
        ARC_MS,
        true,
        8,
        Box::new(move || {
            hide();
            land();
        }),
    );
}

// ---------------------------------------------------------------- a drag that left its window

struct Drag {
    kind: String,
    id: u32,
    /// Where the pointer was last (screen).
    last: (i32, i32),
    /// Where the dragged thing came from (screen), for flying back.
    src: Rect,
    shown: bool,
    over: bool,
}

thread_local! {
    static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
}

fn emit_drop(name: &str, json: &str) {
    views::emit_zone(name, json);
}

/// How near (0 to 1) and whether over the zone, for a pointer at x, y.
pub fn zone_state(x: i32, y: i32) -> (f32, bool) {
    let z = views::zone_rect(&views::card_window_rect());
    let dx = (z.x - x).max(0).max(x - (z.x + z.width)) as f32;
    let dy = (z.y - y).max(0).max(y - (z.y + z.height)) as f32;
    let near = (1.0 - dx.hypot(dy) / (NEAR_PX * crate::platform::ui_scale())).clamp(0.0, 1.0);
    let over = x >= z.x - px(16)
        && x <= z.x + z.width + px(8)
        && y >= z.y - px(16)
        && y <= z.y + z.height + px(16);
    (near, over)
}

// A drag of something from a web page (a picture, a link, text, a file): the page's own drag
// carries it, so the zone's glow (`--near`) follows the pointer through a poll of the X server,
// which keeps answering while a drag is on.
thread_local! {
    static SHOWN_AGAIN: Cell<Option<Instant>> = const { Cell::new(None) };
}

static NEAR_POLL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

wrap_task! {
    struct NearPoll;

    impl Task {
        fn execute(&self) {
            let (visible, dragging_out) = (
                with_ui(|ui| ui.drop_visible),
                DRAG.with(|d| d.borrow().is_some()),
            );
            if !visible {
                NEAR_POLL.store(false, Ordering::SeqCst);
                return;
            }
            // The zone goes by itself after 8 s without a word (a drag whose end nobody saw): a slow
            // drag is still one while the button is down.
            let due = SHOWN_AGAIN.with(|t| t.get().is_none_or(|t| t.elapsed().as_secs() >= 2));
            if due && crate::platform::button_held() {
                SHOWN_AGAIN.with(|t| t.set(Some(Instant::now())));
                emit_drop("drop.show", &messages::to_json(&Empty {}));
            }
            // A drag Rust follows itself (a tab or a card carried out) sets `--near` itself.
            if !dragging_out {
                if let Some((x, y)) = crate::platform::pointer_position() {
                    emit_near(zone_state(x, y).0);
                }
            }
            let mut task = NearPoll::new();
            post_delayed_task(ThreadId::UI, Some(&mut task), 40);
        }
    }
}

/// Start following the pointer for the zone's glow (the zone has just been shown).
pub fn start_near_poll() {
    if !NEAR_POLL.swap(true, Ordering::SeqCst) {
        let mut task = NearPoll::new();
        post_delayed_task(ThreadId::UI, Some(&mut task), 40);
    }
}

/// The zone's glow and wash follow the pointer (`--near`, `is-over`).
pub fn zone_pointer(x: i32, y: i32) -> bool {
    let (near, over) = zone_state(x, y);
    emit_near(near);
    emit_over(over);
    over
}

thread_local! {
    static LAST_NEAR: Cell<f32> = const { Cell::new(-1.0) };
    static LAST_OVER: Cell<Option<bool>> = const { Cell::new(None) };
}

pub fn emit_near(v: f32) {
    if (LAST_NEAR.with(|c| c.replace(v)) - v).abs() > 0.01 {
        emit_drop("drop.near", &messages::to_json(&DropNear { v }));
    }
}

pub fn emit_over(on: bool) {
    if LAST_OVER.with(|c| c.replace(Some(on))) != Some(on) {
        emit_drop("drop.over", &messages::to_json(&DropOver { on }));
    }
}

pub fn reset_zone() {
    LAST_NEAR.with(|c| c.set(-1.0));
    LAST_OVER.with(|c| c.set(None));
    emit_drop("drop.near", &messages::to_json(&DropNear { v: 0.0 }));
    emit_drop("drop.over", &messages::to_json(&DropOver { on: false }));
}

/// The pointer is at screen x, y with the button still down, outside the window the drag began
/// in. `sx`, `sy` is where the dragged row was (screen), for flying back.
pub fn out(kind: &str, id: u32, x: i32, y: i32, sx: i32, sy: i32) {
    if kind == "card" {
        return card_out(id, x, y, sx, sy);
    }
    let first = DRAG.with(|d| {
        let mut d = d.borrow_mut();
        let fresh = d.is_none();
        if fresh {
            *d = Some(Drag {
                kind: kind.into(),
                id,
                last: (x, y),
                src: Rect {
                    x: sx - px(CHIP_W) / 2,
                    y: sy - px(CHIP_H) / 2,
                    width: px(CHIP_W),
                    height: px(CHIP_H),
                },
                shown: false,
                over: false,
            });
        }
        fresh
    });
    if first {
        views::set_hold(true);
        views::set_drop_visible(true);
        emit_drop(
            "drop.target",
            &messages::to_json(&DropTarget {
                name: crate::box_store::throw_target_name(),
            }),
        );
    }
    let rect = chip_rect(x, y);
    let shown = DRAG.with(|d| d.borrow().as_ref().is_some_and(|d| d.shown));
    if !shown {
        show_chip(id, &rect);
        DRAG.with(|d| {
            if let Some(d) = d.borrow_mut().as_mut() {
                d.shown = true;
            }
        });
    } else {
        place(&rect, 8);
    }
    // Out of every Rimba window: it would open in a new window (the chip says so), and neither
    // the Save zone nor a split takes it.
    let outside = kind == "tab" && window_at(x, y).is_none();
    set_loose(outside);
    let over = if outside {
        emit_near(0.0);
        emit_over(false);
        false
    } else {
        zone_pointer(x, y)
    };
    // Over the page: where the tab would split it (the Save zone wins near it).
    if outside {
        crate::splitview::clear();
    } else {
        crate::splitview::track(id, x, y, over);
    }
    DRAG.with(|d| {
        if let Some(d) = d.borrow_mut().as_mut() {
            d.over = over;
        }
    });
}

/// Where a tab's chip goes for the pointer at x, y: below-right of it (the concept's +14, +12,
/// never under the pointer), or to its left where that would cover the Save zone.
fn chip_rect(x: i32, y: i32) -> Rect {
    let z = views::zone_rect(&views::card_window_rect());
    let (dx, dy, w, h) = (px(14), px(12), px(CHIP_W), px(CHIP_H));
    let right = x + dx + w < z.x - px(8) || y + dy + h < z.y || y + dy > z.y + z.height;
    Rect {
        x: if right { x + dx } else { x - w - dx },
        y: y + dy,
        width: w,
        height: h,
    }
}

thread_local! {
    /// The tab whose chip the flyer shows while the row is held in the sidebar.
    static CHIP: Cell<Option<u32>> = const { Cell::new(None) };
}

fn show_chip(id: u32, rect: &Rect) {
    let (title, src) = match crate::tabs::normal_tab(id) {
        Some((_, title, icon)) => (title, icon),
        None => (String::new(), String::new()),
    };
    show(
        &FlyerShow {
            kind: "tab".into(),
            title,
            src,
        },
        rect,
    );
}

/// A tab row is held in the sidebar and the pointer is at x, y (screen): the flyer carries its
/// chip from the first move, above the sidebar, the page and everything else, so the row is
/// never cut off at the sidebar's edge. Carried out over the page, `out` takes over.
pub fn chip(id: u32, x: i32, y: i32) {
    if DRAG.with(|d| d.borrow().is_some()) {
        // Back in the sidebar after being out: the drag goes on, the chip follows.
        place(&chip_rect(x, y), 8);
        return;
    }
    let rect = chip_rect(x, y);
    if CHIP.with(|c| c.replace(Some(id))) == Some(id) && with_ui(|ui| ui.flyer_open) {
        place(&rect, 8);
    } else {
        show_chip(id, &rect);
    }
}

/// The held row was dropped in the list or put back: the chip goes.
pub fn chip_end() {
    crate::splitview::clear();
    set_loose(false);
    let chip = CHIP.with(|c| c.take()).is_some();
    // Carried out and back in before the drop: that drag ends here too.
    if let Some(d) = DRAG.with(|d| d.borrow_mut().take()) {
        views::set_hold(false);
        reset_zone();
        views::set_drop_visible(false);
        if d.kind == "card" {
            emit_tabs_target(false, false);
        }
    } else if !chip {
        return;
    }
    hide();
}

/// The sidebar's tab list on screen (when the sidebar is out and in place), if it has said where.
fn tabs_screen_rect() -> Option<Rect> {
    let t = with_ui(|ui| ui.tabs_rect)?;
    let b = views::window_rect();
    Some(Rect {
        x: b.x + px(views::SIDE_INSET) + t.0,
        y: b.y + px(views::SIDE_INSET) + t.1,
        width: t.2,
        height: t.3,
    })
}

fn emit_tabs_target(on: bool, over: bool) {
    let b = views::window_rect();
    let sw = views::sidebar_width(b.width);
    // Where the sidebar's right edge is, from the Box's left edge (the page card when pinned).
    let box_left = views::card_window_rect().x - b.x;
    let edge = views::css(px(views::SIDE_INSET) + sw - box_left);
    let json = messages::to_json(&messages::TabsTarget { on, over, edge });
    views::emit_sidebar("tabs.target", &json);
    views::emit_box("tabs.target", &json);
}

/// A card carried out of the Box: the flyer follows the pointer; within 48 px of the window's left
/// edge the sidebar opens and its tab list shows a target ring, "Open as tab".
fn card_out(id: u32, x: i32, y: i32, sx: i32, sy: i32) {
    let b = views::window_rect();
    let first = DRAG.with(|d| {
        let mut d = d.borrow_mut();
        let fresh = d.is_none();
        if fresh {
            *d = Some(Drag {
                kind: "card".into(),
                id,
                last: (x, y),
                src: Rect {
                    x: sx - px(THROW) / 2,
                    y: sy - px(THROW) / 2,
                    width: px(THROW),
                    height: px(THROW),
                },
                shown: false,
                over: false,
            });
        }
        fresh
    });
    if first {
        views::set_hold(true);
    }
    let what = if first || !DRAG.with(|d| d.borrow().as_ref().is_some_and(|d| d.shown)) {
        Some(crate::box_store::flyer_for(id))
    } else {
        None
    };
    let (w, h) = if what.as_ref().is_some_and(|w| w.kind == "image") {
        (px(THROW), px(THROW))
    } else {
        (px(CHIP_W), px(CHIP_H))
    };
    // Just below-right of the pointer, never under it: a window that moves under the pointer makes
    // the view that holds the drag see the pointer move again, and so on.
    let rect = Rect {
        x: x + px(14),
        y: y + px(12),
        width: w,
        height: h,
    };
    if let Some(what) = what {
        show(&what, &rect);
        DRAG.with(|d| {
            if let Some(d) = d.borrow_mut().as_mut() {
                d.shown = true;
            }
        });
    } else {
        place(&rect, 8);
    }
    if x < b.x + px(48) {
        views::set_sidebar_expanded(true, 0.0);
    }
    DRAG.with(|d| {
        if let Some(d) = d.borrow_mut().as_mut() {
            d.last = (x, y);
        }
    });
    card_target();
    // The panel is still sliding in: look again when it is there (the pointer may not move meanwhile).
    if with_ui(|ui| ui.slide < 0.9 && !ui.pinned) {
        crate::bridge::post_ui_delayed(380, || {
            if DRAG.with(|d| d.borrow().as_ref().is_some_and(|d| d.kind == "card")) {
                card_target();
            }
        });
    }
}

/// Is the card over the sidebar's tab list now? Tell the sidebar (the target ring, "Open as tab").
fn card_target() {
    let Some((x, y)) = DRAG.with(|d| d.borrow().as_ref().map(|d| d.last)) else {
        return;
    };
    let sidebar_out = with_ui(|ui| ui.slide > 0.9 || ui.pinned);
    let over = sidebar_out
        && tabs_screen_rect()
            .is_some_and(|r| x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height);
    if std::env::var_os("RIMBA_DEBUG").is_some() {
        eprintln!("[drag] card at {x},{y}: sidebar out {sidebar_out}, over the tab list {over}");
    }
    emit_tabs_target(sidebar_out, over);
    DRAG.with(|d| {
        if let Some(d) = d.borrow_mut().as_mut() {
            d.over = over;
        }
    });
}

/// The pointer came back into the window the drag began in: the flyer and the zone go away.
pub fn back_in() {
    let had = DRAG.with(|d| {
        let mut d = d.borrow_mut();
        match d.as_mut() {
            Some(x) => {
                // A tab's chip stays: it follows the pointer in the sidebar too (`chip`).
                let tab = x.kind == "tab";
                if !tab {
                    x.shown = false;
                }
                x.over = false;
                Some(tab)
            }
            None => None,
        }
    });
    crate::splitview::clear();
    if let Some(tab) = had {
        if !tab {
            hide();
        }
        reset_zone();
        views::set_drop_visible(false);
        emit_tabs_target(false, false);
    }
}

/// The button went up (or Esc). Over the zone, the page of a tab is saved and thrown into the
/// Shelf; anywhere else the flyer flies back to where the tab was.
pub fn end(x: i32, y: i32, cancel: bool) {
    CHIP.with(|c| c.set(None));
    let Some(d) = DRAG.with(|d| d.borrow_mut().take()) else {
        return;
    };
    views::set_hold(false);
    if d.kind == "card" {
        emit_tabs_target(false, false);
        if !cancel && d.over {
            // The card lands on the tab list and opens as a tab (the sidebar peeks to show it).
            let to = tabs_screen_rect().map(|r| Rect {
                x: r.x + r.width / 2 - 16,
                y: r.y + r.height / 2 - 16,
                width: 32,
                height: 32,
            });
            let id = d.id;
            let go = Box::new(move || {
                hide();
                crate::box_store::open_as_tab(id);
                views::peek_sidebar(1400);
            });
            match (rect_now(), to) {
                (Some(from), Some(to)) => fly(from, to, 240.0, false, 8, go),
                _ => go(),
            }
            return;
        }
        let back = Rect { ..d.src };
        let from = rect_now().unwrap_or(Rect { ..back });
        fly(from, back, 220.0, false, 8, Box::new(hide));
        // The sidebar was only opened for the drag: it closes unless the pointer is in it.
        views::start_edge_poll();
        return;
    }
    let over = !cancel && d.shown && zone_state(x, y).1;
    set_loose(false);
    // Let go over the page, away from the Save zone: the tab splits it where the outline was.
    if !over && !cancel && d.kind == "tab" && crate::splitview::drop(d.id) {
        hide();
        reset_zone();
        views::set_drop_visible(false);
        return;
    }
    // Let go outside every Rimba window: the tab opens alone in a new window there. Over another
    // of Rimba's windows: it moves into that one.
    if !over && !cancel && d.kind == "tab" && d.shown {
        let target = window_at(x, y);
        let here = views::active_window();
        if target != Some(here) {
            crate::splitview::clear();
            hide();
            reset_zone();
            views::set_drop_visible(false);
            let id = d.id;
            crate::bridge::post_ui(move || match target {
                None => crate::tabs::tear_out(id, x, y),
                Some(w) => crate::tabs::move_to_window(id, w),
            });
            return;
        }
    }
    crate::splitview::clear();
    if over && d.kind == "tab" {
        let at = rect_now().unwrap_or(Rect {
            x,
            y,
            width: px(CHIP_W),
            height: px(CHIP_H),
        });
        set_origin(at.x + at.width / 2, at.y + at.height / 2);
        emit_drop("drop.caught", &messages::to_json(&Empty {}));
        hide();
        crate::box_store::save_tab(d.id);
        // The zone stays for its catch, then goes.
        crate::bridge::post_ui_delayed(520, || {
            reset_zone();
            views::set_drop_visible(false);
        });
        return;
    }
    if d.shown {
        let back = Rect { ..d.src };
        let from = rect_now().unwrap_or(Rect { ..back });
        fly(
            from,
            back,
            220.0,
            false,
            8,
            Box::new(|| {
                hide();
            }),
        );
    }
    reset_zone();
    views::set_drop_visible(false);
}
