//! The Box window: a trusted overlay (route `#box`) laid over the shown tab's page, outside the
//! tab list. It is created hidden at start with the other overlays and shown, not built, on each
//! open (Ctrl+B or the Shelf's "Box N"); Esc or Ctrl+W leaves it, back to the page. It is never
//! in the tab list, the saved session or the taskbar, and it closes by itself when another tab
//! is shown.
//!
//! The page asks for its cards with `box.query` and gets `box.page` back (a page of 60 at a time,
//! or the search results). Items and collections are changed in `box_store.rs`, which tells the
//! Box (and the Shelf and the bar) with `box.changed`; the Box then asks again.

use rimba_store::Shelf;

use crate::messages::{self, BoxOpen, BoxPage, CollectionInfo, Empty};
use crate::{box_store, tabs, views};

/// Cards in one answer; the page asks for more as it is scrolled.
pub const PAGE: usize = 60;
/// The most cards a search shows.
const SEARCH_MAX: usize = 300;
/// The most cards one answer holds, however many the page has loaded.
const LIMIT_MAX: usize = 2000;

/// Show the Box. `focus` is a card to scroll to and focus.
pub fn open(focus: Option<u32>) {
    let ready = if crate::panel::enabled(crate::panel::Kind::Box) {
        crate::panel::browser(crate::panel::Kind::Box).is_some()
    } else {
        views::with_ui(|ui| ui.box_win.is_some() && ui.box_view.is_some())
    };
    if !ready {
        return;
    }
    // Settings and the Box do not stack.
    crate::settingsview::dismiss();
    // Tell the page first: it renders while the window is being mapped.
    views::emit_box("box.open", &messages::to_json(&BoxOpen { focus }));
    if !views::show_box() {
        return;
    }
    eprintln!(
        "[box] opened{}",
        focus.map(|f| format!(" at #{f}")).unwrap_or_default()
    );
}

/// Ctrl+B: open the Box, or leave it when it is open.
pub fn toggle() {
    if is_open() {
        close(true);
    } else {
        open(None);
    }
}

pub fn is_open() -> bool {
    views::with_ui(|ui| ui.box_open)
}

/// Leave the Box. `return_focus` gives the keyboard back to the page.
pub fn close(return_focus: bool) {
    if !dismiss() {
        return;
    }
    eprintln!("[box] closed");
    if return_focus {
        tabs::refocus();
        crate::bridge::post_ui_delayed(80, tabs::refocus);
    }
}

/// Hide the Box without touching the keyboard (another tab is being shown). False when it was
/// not open.
pub fn dismiss() -> bool {
    let was_open = views::with_ui(|ui| std::mem::replace(&mut ui.box_open, false));
    if !was_open {
        return false;
    }
    views::hide_box_window();
    views::emit_box("box.closed", &messages::to_json(&Empty {}));
    true
}

fn shelf_of(cat: &str, collections: &[rimba_store::CollectionRow]) -> Shelf {
    match cat {
        "unsorted" => Shelf::Unsorted,
        other => other
            .parse::<i64>()
            .ok()
            .filter(|id| collections.iter().any(|c| c.id == *id))
            .map(Shelf::Collection)
            .unwrap_or(Shelf::All),
    }
}

/// The page asked for the cards of `cat` (`all`, `unsorted` or a collection's id): up to `limit`
/// of them, or the search results for `q`. `focus` is a card that must be among them.
pub fn query(cat: &str, q: &str, limit: usize, seq: u32, focus: Option<u32>) {
    let q = q.trim();
    let built = tabs::with_store(|s| -> Result<BoxPage, rimba_store::Error> {
        let collections = s.collections()?;
        let counts = s.box_counts()?;
        let shelf = shelf_of(cat, &collections);
        let mut limit = limit.clamp(PAGE, LIMIT_MAX);
        let (items, more) = if q.is_empty() {
            // The card to focus may be past what is loaded: load up to and including it.
            if let Some(rank) = focus.and_then(|f| s.box_rank(shelf, f as i64).ok().flatten()) {
                limit = limit.max((rank + 1).div_ceil(PAGE) * PAGE).min(LIMIT_MAX);
            }
            let mut v = s.box_list(shelf, limit + 1, 0)?;
            let more = v.len() > limit;
            v.truncate(limit);
            (v, more)
        } else {
            (s.box_search(shelf, q, SEARCH_MAX)?, false)
        };
        let count_of = |id: i64| {
            counts
                .per_collection
                .iter()
                .find(|(c, _)| *c == id)
                .map(|(_, n)| *n as u32)
                .unwrap_or(0)
        };
        Ok(BoxPage {
            seq,
            cat: match shelf {
                Shelf::All => "all".into(),
                Shelf::Unsorted => "unsorted".into(),
                Shelf::Collection(c) => c.to_string(),
            },
            focus: focus.filter(|f| items.iter().any(|i| i.id == *f as i64)),
            items: items.iter().map(box_store::info_for_box).collect(),
            more,
            all: counts.total as u32,
            unsorted: counts.unsorted as u32,
            collections: collections
                .iter()
                .map(|c| CollectionInfo {
                    id: c.id as u32,
                    name: c.name.clone(),
                    count: count_of(c.id),
                })
                .collect(),
        })
    });
    match built {
        Some(Ok(page)) => views::emit_box("box.page", &messages::to_json(&page)),
        Some(Err(e)) => eprintln!("[box] cannot read the Box: {e}"),
        None => {}
    }
}
