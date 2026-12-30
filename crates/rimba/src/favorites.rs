//! Favorites: the tile grid in the sidebar. A favorite is a stored address, name and icon; when
//! it is opened it gets its own tab (see `tabs.rs`, `favtabs`) that is never in the tab list.
//! Ctrl+W unloads it (the tab and its window go, the favorite stays).
//!
//! State: the ordered list here (mirrored in the `favorites` table), which favorites are loaded
//! and which one is shown come from the tabs. `favs.list` is sent to the sidebar, and to the
//! command bar while it is open, whenever any of that changes.
//!
//! Each favorite is in a space (`tabs/spaces.rs`): the grid shows one space's, and an index in the
//! grid is an index among those. The spaces are saved in `ui_state` (`fav_spaces`).
//!
//! Everything runs on the CEF UI thread. The `FAVS` borrow is never held across a call into
//! `tabs` (which calls back into `emit`).

use rimba_store::{FavoriteRow, host_of};
use std::cell::RefCell;

use crate::messages::{self, FavInfo, FavsList};
use crate::{tabs, toast, views};

#[derive(Clone)]
struct Fav {
    id: u32,
    url: String,
    title: String,
    favicon: String,
    space: u32,
}

#[derive(Default)]
struct State {
    list: Vec<Fav>,
    /// The last `favs.list` sent, so an unchanged list is not sent again.
    last: String,
}

thread_local! {
    static FAVS: RefCell<State> = RefCell::new(State::default());
}

fn with_favs<R>(f: impl FnOnce(&mut State) -> R) -> R {
    FAVS.with(|s| f(&mut s.borrow_mut()))
}

/// The favorites' ids in grid order.
pub fn order() -> Vec<u32> {
    with_favs(|s| s.list.iter().map(|f| f.id).collect())
}

impl From<FavoriteRow> for Fav {
    fn from(r: FavoriteRow) -> Fav {
        Fav {
            id: r.id as u32,
            url: r.url,
            title: r.title,
            favicon: r.favicon,
            space: 0,
        }
    }
}

impl Fav {
    fn row(&self) -> FavoriteRow {
        FavoriteRow {
            id: self.id as i64,
            url: self.url.clone(),
            title: self.title.clone(),
            favicon: self.favicon.clone(),
        }
    }
    /// What the tile and the toast call it: the page's name, else the host.
    fn name(&self) -> String {
        if self.title.trim().is_empty() {
            host_of(&self.url)
        } else {
            self.title.trim().to_string()
        }
    }
}

/// The favorites read from the database at start.
/// `saved` is `fav_spaces` and `known` the spaces there are: one in no space is in the first.
pub fn load(rows: Vec<FavoriteRow>, saved: &str, known: &[u32]) {
    let saved: Vec<(u32, u32)> = serde_json::from_str(saved).unwrap_or_default();
    with_favs(|s| {
        s.list = rows
            .into_iter()
            .map(|r| {
                let mut f = Fav::from(r);
                f.space = saved
                    .iter()
                    .find(|x| x.0 == f.id && known.contains(&x.1))
                    .map_or(known[0], |x| x.1);
                f
            })
            .collect()
    });
}

fn save_spaces() {
    let v: Vec<(u32, u32)> = with_favs(|s| s.list.iter().map(|f| (f.id, f.space)).collect());
    db("save the favorites' spaces", |s| {
        s.set_state("fav_spaces", &messages::to_json(&v))
    });
}

/// The space favorite `id` is in.
pub fn space_of(id: u32) -> u32 {
    with_favs(|s| s.list.iter().find(|f| f.id == id).map(|f| f.space))
        .unwrap_or_else(tabs::spaces::current)
}

/// Where the `at`th place of space `space`'s grid is in the whole list.
fn place(list: &[Fav], space: u32, at: usize) -> usize {
    let mine: Vec<usize> = (0..list.len())
        .filter(|i| list[*i].space == space)
        .collect();
    match mine.get(at) {
        Some(i) => *i,
        None => mine.last().map_or(list.len(), |i| i + 1),
    }
}

/// Whether space `space` has a favorite of `host` (other than `but`): one site is one tile there.
fn taken(host: &str, space: u32, but: Option<u32>) -> bool {
    with_favs(|s| {
        s.list
            .iter()
            .any(|f| f.space == space && Some(f.id) != but && host_of(&f.url) == host)
    })
}

/// Every favorite of space `from` goes to space `to` (`from` is deleted). Returns which.
pub fn move_space(from: u32, to: u32) -> Vec<u32> {
    let ids: Vec<u32> = with_favs(|s| {
        s.list
            .iter_mut()
            .filter(|f| f.space == from)
            .map(|f| {
                f.space = to;
                f.id
            })
            .collect()
    });
    if !ids.is_empty() {
        save_spaces();
        emit(false);
    }
    ids
}

/// Put favorite `id` in space `to`, whatever is there (Undo of a deleted space).
pub fn set_space(id: u32, to: u32) {
    with_favs(|s| {
        if let Some(f) = s.list.iter_mut().find(|f| f.id == id) {
            f.space = to;
        }
    });
    save_spaces();
    tabs::spaces::fav_moved(id, to);
    emit(false);
}

/// "Move to Work": favorite `id` goes to space `to`, unless that has the site already.
pub fn change_space(id: u32, to: u32) {
    let Some(url) = url_of(id) else { return };
    if !tabs::spaces::exists(to) || space_of(id) == to {
        return;
    }
    if taken(&host_of(&url), to, Some(id)) {
        return toast::show("That space already has this favorite", None);
    }
    set_space(id, to);
}

/// The address favorite `id` opens at.
pub fn url_of(id: u32) -> Option<String> {
    with_favs(|s| s.list.iter().find(|f| f.id == id).map(|f| f.url.clone()))
}

fn payload() -> String {
    let states = tabs::fav_states();
    let list = with_favs(|s| s.list.clone());
    messages::to_json(&FavsList {
        favs: list
            .iter()
            .map(|f| {
                let st = states.iter().find(|s| s.fav == f.id);
                FavInfo {
                    id: f.id,
                    title: f.name(),
                    url: f.url.clone(),
                    favicon: f.favicon.clone(),
                    space: f.space,
                    loaded: st.is_some_and(|s| s.loaded),
                    active: st.is_some_and(|s| s.active),
                    audible: st.is_some_and(|s| s.audible),
                    muted: st.is_some_and(|s| s.muted),
                }
            })
            .collect(),
    })
}

/// Send `favs.list` to the sidebar and, while it is open, the command bar: when it changed
/// since the last send, or always with `force` (a view that just loaded or opened).
pub fn emit(force: bool) {
    let json = payload();
    let changed = with_favs(|s| {
        s.last != json && {
            s.last = json.clone();
            true
        }
    });
    if changed || force {
        views::emit_sidebar("favs.list", &json);
        if views::with_ui(|ui| ui.cmd_open) {
            views::emit_cmd("favs.list", &json);
        }
    }
}

fn db<R>(
    what: &str,
    f: impl FnOnce(&rimba_store::Store) -> Result<R, rimba_store::Error>,
) -> Option<R> {
    match tabs::with_store(f) {
        Some(Ok(v)) => Some(v),
        Some(Err(e)) => {
            eprintln!("[favorites] cannot {what}: {e}");
            None
        }
        None => None,
    }
}

/// Show favorite `id`: its page as it was when it is loaded, else a new tab at its address.
pub fn open(id: u32) {
    let Some(url) = url_of(id) else { return };
    match tabs::fav_tab(id) {
        Some(tab) => tabs::activate(tab),
        None => tabs::open_fav(id, space_of(id), &url),
    }
}

/// A normal tab becomes a favorite at index `at` and keeps its page. Refused (with a toast)
/// when it is not a web page or its space has its host as a favorite already.
pub fn promote(tab: u32, at: usize) {
    let Some((url, title, favicon)) = tabs::normal_tab(tab) else {
        return;
    };
    if !tabs::linkable(&url) {
        return toast::show("Only web pages can be favorites", None);
    }
    let host = host_of(&url);
    let space = tabs::spaces::of_tab(tab);
    if taken(&host, space, None) {
        return toast::show("Already in Favorites", None);
    }
    let at = with_favs(|s| place(&s.list, space, at));
    let Some(id) = db("add the favorite", |s| {
        s.favorite_insert(at, &url, &title, &favicon)
    }) else {
        return;
    };
    with_favs(|s| {
        s.list.insert(
            at,
            Fav {
                id: id as u32,
                url: url.clone(),
                title: title.clone(),
                favicon: favicon.clone(),
                space,
            },
        )
    });
    save_spaces();
    tabs::make_fav(tab, id as u32);
    emit(false);
}

/// "Add to Favorites": the shown tab, at the end.
pub fn add_current() {
    if let Some(tab) = tabs::active_normal() {
        promote(tab, usize::MAX);
    }
}

/// Remove favorite `id` and unload its page. The toast's Undo puts it back where it was.
pub fn remove(id: u32) {
    if let Some(tab) = tabs::fav_tab(id) {
        tabs::close(tab);
    }
    let space = space_of(id);
    let Some((row, pos)) = db("remove the favorite", |s| s.favorite_remove(id as i64)).flatten()
    else {
        return;
    };
    let mut fav = Fav::from(row);
    fav.space = space;
    let name = fav.name();
    with_favs(|s| s.list.retain(|f| f.id != id));
    emit(false);
    toast::show(
        &format!("{name} removed from Favorites"),
        Some(Box::new(move || {
            restore(fav, pos);
        })),
    );
}

/// Favorite `id` goes back to the tabs, at place `at` of its space's list. An open page stays open
/// and keeps what is in it; one that is not open becomes a tab that loads when it is shown. The
/// tab is saved before the favorite goes, so a crash between leaves both and never neither. The
/// toast's Undo makes that tab the favorite again, where it was.
pub fn demote(id: u32, at: usize) {
    let Some(fav) = with_favs(|s| s.list.iter().find(|f| f.id == id).cloned()) else {
        return;
    };
    let tab = tabs::unmake_fav(id, at)
        .unwrap_or_else(|| tabs::add_unopened(&fav.url, &fav.name(), &fav.favicon, fav.space, at));
    tabs::save();
    let gone = db("move the favorite to the tabs", |s| {
        s.favorite_remove(id as i64)
    })
    .flatten();
    if gone.is_some() {
        with_favs(|s| s.list.retain(|f| f.id != id));
        save_spaces();
    }
    tabs::emit_list();
    emit(false);
    let Some((_, pos)) = gone else { return };
    toast::show(
        &format!("{} moved to tabs", fav.name()),
        Some(Box::new(move || {
            if restore(fav, pos) && tabs::make_fav(tab, id) {
                // The tab may have gone to another space meanwhile.
                tabs::spaces::fav_moved(id, space_of(id));
            }
            emit(false);
        })),
    );
}

/// Mute favorite `id`'s page, or give it its sound back. Lasts while the page is open.
pub fn set_muted(id: u32, muted: bool) {
    if let Some(tab) = tabs::fav_tab(id) {
        tabs::set_muted(tab, muted);
    }
}

/// Put a removed favorite back at `pos`. False (with a toast) when it cannot be.
fn restore(mut fav: Fav, pos: usize) -> bool {
    // Its space may be gone since.
    if !tabs::spaces::exists(fav.space) {
        fav.space = tabs::spaces::current();
    }
    // Its host may be a favorite again since (a tab was added meanwhile): never two of a host.
    if taken(&host_of(&fav.url), fav.space, None) {
        toast::show("Already in Favorites", None);
        return false;
    }
    if db("put the favorite back", |s| {
        s.favorite_restore(&fav.row(), pos)
    })
    .is_none()
    {
        return false;
    }
    with_favs(|s| {
        let at = pos.min(s.list.len());
        s.list.insert(at, fav);
    });
    save_spaces();
    emit(false);
    true
}

/// Move favorite `id` to index `to` of its space's grid.
pub fn move_to(id: u32, to: usize) {
    let moved = with_favs(|s| {
        let from = s.list.iter().position(|f| f.id == id)?;
        let fav = s.list.remove(from);
        let to = place(&s.list, fav.space, to);
        s.list.insert(to, fav);
        Some(to)
    });
    let Some(to) = moved else { return };
    db("save the order", |s| s.favorite_move(id as i64, to));
    emit(false);
}

/// A favorite's page gave it an icon: keep it. The name stays what it was when the favorite
/// was added, so a page title that changes (a counter, a load title) writes nothing.
pub fn page_icon(id: u32, favicon: &str) {
    let changed = with_favs(|s| {
        let f = s.list.iter_mut().find(|f| f.id == id)?;
        if favicon.is_empty() || favicon == f.favicon {
            return None;
        }
        f.favicon = favicon.to_string();
        Some(f.title.clone())
    });
    if let Some(title) = changed {
        db("save the icon", |s| {
            s.favorite_set_title_icon(id as i64, &title, favicon)
        });
    }
}

/// "Set as home": favorite `id` opens at the page its tab shows now. Undo puts the old one back.
pub fn set_home(id: u32) {
    let Some(url) = tabs::fav_tab_url(id) else {
        return toast::show("Open the favorite first", None);
    };
    if !tabs::linkable(&url) {
        return toast::show("Only a web page can be its home", None);
    }
    let Some(old) = url_of(id) else { return };
    if old == url {
        return toast::show("This is already its home page", None);
    }
    let host = host_of(&url);
    if taken(&host, space_of(id), Some(id)) {
        return toast::show("Another favorite has this site", None);
    }
    if !write_url(id, &url) {
        return;
    }
    toast::show(
        "Home set to this page",
        Some(Box::new(move || {
            write_url(id, &old);
        })),
    );
}

fn write_url(id: u32, url: &str) -> bool {
    if db("save the home page", |s| s.favorite_set_url(id as i64, url)).is_none() {
        return false;
    }
    with_favs(|s| {
        if let Some(f) = s.list.iter_mut().find(|f| f.id == id) {
            f.url = url.to_string();
        }
    });
    emit(false);
    true
}
