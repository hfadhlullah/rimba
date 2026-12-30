//! Ctrl+Tab. A quick press goes to the next tab. With Ctrl held, a list of the open favorites and
//! tabs of every space comes up; each Tab moves on it (Shift+Tab back) and letting Ctrl go shows
//! the chosen one. Esc, or any other shortcut, leaves things as they were.
//!
//! The list takes no keyboard: the keys go on to the page's handler as always. Letting go of Ctrl
//! is read from the X server, since the key-up goes to whatever has the focus.

use super::*;
use crate::messages::{SwitchItem, SwitchSel, SwitchShow, SwitchThumb};
use crate::panel::{self, Kind};
use crate::settingsview::TAB_ID;

/// Ctrl held this long after Tab brings up the list: a quick press never flashes it.
const SHOW_AFTER_MS: i64 = 160;
const POLL_MS: i64 = 16;

struct Open {
    items: Vec<u32>,
    sel: usize,
    shown: bool,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
    static TURN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// What Ctrl+Tab goes through, as the sidebar shows it: space by space, each one's open favorites
/// in grid order, then its tabs, then Settings.
fn ring() -> Vec<u32> {
    let favs = crate::favorites::order();
    let shown = views::shown_tab();
    let settings = crate::settingsview::listed();
    with_tabs(|t| {
        let mut out = Vec::new();
        for s in &t.spaces {
            out.extend(favs.iter().filter_map(|f| {
                t.favtabs
                    .iter()
                    .find(|x| {
                        x.fav == Some(*f)
                            && x.space == s.id
                            && (x.browser.is_some() || shown == Some(x.id))
                    })
                    .map(|x| x.id)
            }));
            out.extend(
                t.list
                    .iter()
                    .filter(|x| x.window == t.win && x.space == s.id)
                    .map(|x| x.id),
            );
            // Settings, while it is open or left in the list, ends the shown space's tabs.
            if settings && s.id == t.space {
                out.push(TAB_ID);
            }
        }
        out
    })
}

/// The place `step` away from `from` in a ring of `n` (from outside it: its start or end).
fn next(from: Option<usize>, step: isize, n: usize) -> usize {
    match from {
        Some(i) => (i as isize + step).rem_euclid(n as isize) as usize,
        None if step > 0 => 0,
        None => n - 1,
    }
}

pub fn is_open() -> bool {
    OPEN.with(|o| o.borrow().is_some())
}

/// Ctrl+Tab (`step` 1) or Ctrl+Shift+Tab (-1).
pub fn step(step: isize) {
    let moved = OPEN.with(|o| {
        o.borrow_mut().as_mut().map(|o| {
            o.sel = next(Some(o.sel), step, o.items.len());
            (o.shown, o.sel)
        })
    });
    if let Some((shown, sel)) = moved {
        if shown {
            panel::emit(
                Kind::Switcher,
                "switcher.sel",
                &messages::to_json(&SwitchSel { sel: sel as u32 }),
            );
        }
        return;
    }
    let items = ring();
    if items.is_empty() {
        return;
    }
    let shown = views::shown_tab();
    let here = if crate::settingsview::is_open() {
        Some(TAB_ID)
    } else {
        active_id().filter(|a| items.contains(a)).or(shown)
    };
    let from = here.and_then(|a| items.iter().position(|x| *x == a));
    let sel = next(from, step, items.len());
    if !crate::platform::ctrl_down() {
        return go(items[sel]);
    }
    // The shown pages as they are now: on time for the list, or a moment after it.
    thumbs::take_shown();
    // Its page is made on first use: started now, so it is ready when the list should show.
    panel::prepare(Kind::Switcher);
    OPEN.with(|o| {
        *o.borrow_mut() = Some(Open {
            items,
            sel,
            shown: false,
        })
    });
    let turn = TURN.with(|t| {
        t.set(t.get().wrapping_add(1));
        t.get()
    });
    watch(turn);
    crate::bridge::post_ui_delayed(SHOW_AFTER_MS, move || {
        if TURN.with(|t| t.get()) == turn && crate::platform::ctrl_down() {
            show();
        }
    });
}

/// Look for Ctrl being let go until this turn is over.
fn watch(turn: u32) {
    crate::bridge::post_ui_delayed(POLL_MS, move || {
        if TURN.with(|t| t.get()) != turn || !is_open() {
            return;
        }
        if crate::platform::ctrl_down() {
            watch(turn);
        } else {
            commit(None);
        }
    });
}

fn show() {
    let Some((ids, sel)) = OPEN.with(|o| {
        o.borrow_mut().as_mut().map(|o| {
            o.shown = true;
            (o.items.clone(), o.sel)
        })
    }) else {
        return;
    };
    let settings_open = crate::settingsview::is_open();
    let items: Vec<SwitchItem> = with_tabs(|t| {
        let active = if settings_open {
            Some(TAB_ID)
        } else {
            t.active
        };
        let here = t.space;
        ids.iter()
            .filter_map(|id| {
                let (title, url, favicon, fav, space) = if *id == TAB_ID {
                    (
                        "Settings".to_string(),
                        "rimba://settings".to_string(),
                        String::new(),
                        false,
                        here,
                    )
                } else {
                    t.tab(*id).map(|x| {
                        (
                            x.shown_title().to_string(),
                            x.url.clone(),
                            x.favicon.clone(),
                            x.fav.is_some(),
                            x.space,
                        )
                    })?
                };
                Some(SwitchItem {
                    id: *id,
                    title,
                    url,
                    favicon,
                    fav,
                    current: active == Some(*id),
                    space: t
                        .spaces
                        .iter()
                        .find(|s| s.id == space)
                        .map(|s| s.name.clone())
                        .unwrap_or_default(),
                    space_id: space,
                    thumb: thumbs::address(*id),
                })
            })
            .collect()
    });
    let mut groups: Vec<(u32, i32)> = Vec::new();
    for i in &items {
        match groups.last_mut() {
            Some(g) if g.0 == i.space_id => g.1 += 1,
            _ => groups.push((i.space_id, 1)),
        }
    }
    let counts: Vec<i32> = groups.iter().map(|g| g.1).collect();
    let (cols, width, height) = if crate::settingsview::switcher_previews() {
        size(&counts, views::switcher_room())
    } else {
        rows_size(&counts)
    };
    panel::wake(Kind::Switcher);
    panel::emit(
        Kind::Switcher,
        "switcher.show",
        &messages::to_json(&SwitchShow {
            items,
            sel: sel as u32,
            cols: cols as u32,
        }),
    );
    views::show_switcher(width, height);
}

/// Columns, width and height for spaces with `counts` cards in `room` px. The sizes are those in
/// Switcher.svelte: cards of 182 x 146, headings of 28 (with more than one space), 6 between, 8
/// around. Spaces that fit in one row together stand side by side (`beside`); others go one under
/// the other.
fn size(counts: &[i32], room: i32) -> (i32, i32, i32) {
    let fit = ((room - 16 + 6) / (182 + 6)).clamp(1, 5);
    let width = |cols: i32| 16 + cols * 188 - 6;
    if beside(counts, fit) {
        let cols = counts.iter().sum();
        return (cols, width(cols), 16 + 28 + 6 + 146);
    }
    let cols = counts.iter().copied().max().unwrap_or(1).clamp(1, fit);
    let rows: i32 = counts.iter().map(|n| (n + cols - 1) / cols).sum();
    let heads = if counts.len() > 1 {
        counts.len() as i32
    } else {
        0
    };
    (
        cols,
        width(cols),
        16 + rows * 146 + heads * 28 + (rows + heads - 1) * 6,
    )
}

/// Whether several spaces' cards fit in one row of `fit`.
fn beside(counts: &[i32], fit: i32) -> bool {
    counts.len() > 1 && counts.iter().sum::<i32>() <= fit
}

/// The same for plain rows (0 columns): 440 wide, rows of 40, headings of 28, 2 between, 8 around.
fn rows_size(counts: &[i32]) -> (i32, i32, i32) {
    let rows: i32 = counts.iter().sum();
    let heads = if counts.len() > 1 {
        counts.len() as i32
    } else {
        0
    };
    (0, 440, 16 + rows * 40 + heads * 28 + (rows + heads - 1) * 2)
}

/// Tab `tab` has a new picture: the list, if it is up, shows it.
pub fn picture_ready(tab: u32) {
    let up = OPEN.with(|o| {
        o.borrow()
            .as_ref()
            .is_some_and(|o| o.shown && o.items.contains(&tab))
    });
    if up {
        panel::emit(
            Kind::Switcher,
            "switcher.thumb",
            &messages::to_json(&SwitchThumb {
                id: tab,
                thumb: thumbs::address(tab),
            }),
        );
    }
}

/// End the turn: show the chosen tab (`pick`: a row that was clicked).
pub fn commit(pick: Option<u32>) {
    let Some(o) = close() else { return };
    let id = pick
        .filter(|p| o.items.contains(p))
        .unwrap_or(o.items[o.sel]);
    go(id);
}

fn go(id: u32) {
    if id == TAB_ID {
        crate::settingsview::open();
    } else {
        activate(id);
    }
}

pub fn cancel() {
    close();
}

fn close() -> Option<Open> {
    let o = OPEN.with(|o| o.borrow_mut().take())?;
    TURN.with(|t| t.set(t.get().wrapping_add(1)));
    if o.shown {
        panel::hide(Kind::Switcher);
    }
    Some(o)
}

#[cfg(test)]
mod tests {
    use super::{next, rows_size, size};

    #[test]
    fn the_list_is_as_wide_as_its_fullest_space_and_the_room_allow() {
        // One space, one tab: no heading, one card.
        assert_eq!(size(&[1], 1200), (1, 198, 162));
        // Two spaces of one tab: side by side, nothing empty.
        assert_eq!(size(&[1, 1], 1200), (2, 386, 196));
        assert_eq!(size(&[2, 3], 1200), (5, 950, 196));
        // ...unless the window is too narrow for that.
        assert_eq!(size(&[1, 1], 300), (1, 198, 16 + 2 * 146 + 2 * 28 + 3 * 6));
        // Two spaces: 2 and 4 cards in 4 columns, a row and a heading each.
        assert_eq!(size(&[2, 4], 1200), (4, 762, 16 + 2 * 146 + 2 * 28 + 3 * 6));
        // Never more than five; the rest wraps.
        assert_eq!(size(&[11], 1200).0, 5);
        assert_eq!(size(&[11], 1200).2, 16 + 3 * 146 + 2 * 6);
        // Plain rows: one space, then two.
        assert_eq!(rows_size(&[3]), (0, 440, 16 + 3 * 40 + 2 * 2));
        assert_eq!(rows_size(&[2, 4]), (0, 440, 16 + 6 * 40 + 2 * 28 + 7 * 2));
        // A narrow window.
        assert_eq!(size(&[4], 400).0, 2);
        assert_eq!(size(&[4], 100).0, 1);
    }

    #[test]
    fn the_ring_wraps_both_ways_and_can_be_entered_from_outside() {
        assert_eq!(next(Some(0), 1, 3), 1);
        assert_eq!(next(Some(2), 1, 3), 0);
        assert_eq!(next(Some(0), -1, 3), 2);
        assert_eq!(next(None, 1, 3), 0);
        assert_eq!(next(None, -1, 3), 2);
        assert_eq!(next(Some(0), 1, 1), 0);
    }
}
