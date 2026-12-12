//! Favorites: the tile grid in the sidebar. A favorite is a stored address, name and icon; when
//! it is opened it gets its own tab (see `tabs.rs`, `favtabs`) that is never in the tab list.
//! Ctrl+W unloads it (the tab and its window go, the favorite stays).
//!
//! State: the ordered list here (mirrored in the `favorites` table), which favorites are loaded
//! and which one is shown come from the tabs. `favs.list` is sent to the sidebar, and to the
//! command bar while it is open, whenever any of that changes.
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
pub fn load(rows: Vec<FavoriteRow>) {
    with_favs(|s| s.list = rows.into_iter().map(Fav::from).collect());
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
                let st = states.iter().find(|(id, ..)| *id == f.id);
                FavInfo {
                    id: f.id,
                    title: f.name(),
                    url: f.url.clone(),
                    favicon: f.favicon.clone(),
                    loaded: st.is_some_and(|s| s.1),
                    active: st.is_some_and(|s| s.2),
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
        None => tabs::open_fav(id, &url),
    }
}

/// A normal tab becomes a favorite at index `at` and keeps its page. Refused (with a toast)
/// when it is not a web page or its host is a favorite already.
pub fn promote(tab: u32, at: usize) {
    let Some((url, title, favicon)) = tabs::normal_tab(tab) else {
        return;
    };
    if !tabs::linkable(&url) {
        return toast::show("Only web pages can be favorites", None);
    }
    let host = host_of(&url);
    if with_favs(|s| s.list.iter().any(|f| host_of(&f.url) == host)) {
        return toast::show("Already in Favorites", None);
    }
    let at = at.min(with_favs(|s| s.list.len()));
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
            },
        )
    });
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
    let Some((row, pos)) = db("remove the favorite", |s| s.favorite_remove(id as i64)).flatten()
    else {
        return;
    };
    let fav = Fav::from(row);
    let name = fav.name();
    with_favs(|s| s.list.retain(|f| f.id != id));
    emit(false);
    toast::show(
        &format!("{name} removed from Favorites"),
        Some(Box::new(move || restore(fav, pos))),
    );
}

fn restore(fav: Fav, pos: usize) {
    // Its host may be a favorite again since (a tab was added meanwhile): never two of a host.
    let host = host_of(&fav.url);
    if with_favs(|s| s.list.iter().any(|f| host_of(&f.url) == host)) {
        return toast::show("Already in Favorites", None);
    }
    if db("put the favorite back", |s| {
        s.favorite_restore(&fav.row(), pos)
    })
    .is_none()
    {
        return;
    }
    with_favs(|s| {
        let at = pos.min(s.list.len());
        s.list.insert(at, fav);
    });
    emit(false);
}

/// Move favorite `id` to index `to`.
pub fn move_to(id: u32, to: usize) {
    let moved = with_favs(|s| {
        let from = s.list.iter().position(|f| f.id == id)?;
        let fav = s.list.remove(from);
        let to = to.min(s.list.len());
        s.list.insert(to, fav);
        Some(())
    });
    if moved.is_none() {
        return;
    }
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
    if with_favs(|s| s.list.iter().any(|f| f.id != id && host_of(&f.url) == host)) {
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
