//! Spaces: named groups (Personal, Work) that each have their own favorites and their own tabs.
//! The sidebar shows one space at a time; showing a tab of another space switches to it
//! (`enter_space`, called by `activate`), and going to a space shows the tab it had last.
//!
//! There is always at least one space. A tab's space is `Tab::space`, a favorite's is kept in
//! `favorites.rs`. All of it is saved in `ui_state` (JSON), not in new columns, so an older Rimba
//! still opens the database.

use super::*;
use crate::messages::SpaceInfo;

/// The space everything is in until the person makes another.
const FIRST: &str = "Personal";
/// Longest name kept, in characters.
const NAME_MAX: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Space {
    pub id: u32,
    pub name: String,
}

/// A name as typed, on one line and not too long.
pub(super) fn clean_name(name: &str) -> String {
    let flat: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    flat.trim().chars().take(NAME_MAX).collect()
}

fn parse<T: serde::de::DeserializeOwned + Default>(text: &str) -> T {
    serde_json::from_str(text).unwrap_or_default()
}

/// The saved spaces, or the first one for a profile that has none.
pub(super) fn decode(text: &str) -> Vec<Space> {
    let mut out: Vec<Space> = Vec::new();
    for (id, name) in parse::<Vec<(u32, String)>>(text) {
        let name = clean_name(&name);
        if id != 0 && !name.is_empty() && !out.iter().any(|s| s.id == id) {
            out.push(Space { id, name });
        }
    }
    if out.is_empty() {
        out.push(Space {
            id: 1,
            name: FIRST.into(),
        });
    }
    out
}

fn encode(spaces: &[Space]) -> String {
    messages::to_json(
        &spaces
            .iter()
            .map(|s| (s.id, s.name.clone()))
            .collect::<Vec<_>>(),
    )
}

/// The normal tabs a save keeps, in its order (`rows`).
fn saved(t: &Tabs) -> impl Iterator<Item = &Tab> {
    t.list
        .iter()
        .filter(|x| !x.url.is_empty() && x.url != "about:blank")
}

/// What a save writes about the spaces: (key, value) in `ui_state`.
pub(super) fn state(t: &Tabs) -> [(&'static str, String); 5] {
    let last: Vec<usize> = saved(t)
        .enumerate()
        .filter(|(_, x)| t.last_in.get(&(x.window, x.space)) == Some(&x.id))
        .map(|(i, _)| i)
        .collect();
    [
        ("spaces", encode(&t.spaces)),
        ("space_now", t.space.to_string()),
        (
            "tab_spaces",
            messages::to_json(&saved(t).map(|x| x.space).collect::<Vec<_>>()),
        ),
        (
            "tab_names",
            messages::to_json(&saved(t).map(|x| x.name.clone()).collect::<Vec<_>>()),
        ),
        ("space_last", messages::to_json(&last)),
    ]
}

/// Put the restored tabs `ids` back in their spaces, with the names the person gave them. A list
/// that does not match the tabs (an older Rimba saved them since) is ignored.
pub(super) fn restore(t: &mut Tabs, tab_spaces: &str, tab_names: &str, ids: &[u32]) {
    let spaces: Vec<u32> = parse(tab_spaces);
    let names: Vec<String> = parse(tab_names);
    let known: Vec<u32> = t.spaces.iter().map(|s| s.id).collect();
    for (i, id) in ids.iter().enumerate() {
        let Some(x) = t.tab(*id) else { continue };
        x.space = spaces
            .get(i)
            .filter(|s| spaces.len() == ids.len() && known.contains(s))
            .copied()
            .unwrap_or(known[0]);
        if names.len() == ids.len() {
            x.name = clean_name(&names[i]);
        }
    }
}

/// The tab each space had last (positions in the saved list), once the tabs are in their windows.
pub(super) fn restore_last(t: &mut Tabs, text: &str, ids: &[u32]) {
    for p in parse::<Vec<usize>>(text) {
        let key = ids
            .get(p)
            .and_then(|id| t.tab(*id))
            .map(|x| ((x.window, x.space), x.id));
        if let Some((k, id)) = key {
            t.last_in.insert(k, id);
        }
    }
}

impl Tabs {
    pub(super) fn has_space(&self, id: u32) -> bool {
        self.spaces.iter().any(|s| s.id == id)
    }
    /// The tab to show when the active window goes to space `space`: the one it had last there,
    /// else its first.
    fn landing(&self, space: u32) -> Option<u32> {
        self.last_in
            .get(&(self.win, space))
            .copied()
            .filter(|id| {
                self.list
                    .iter()
                    .chain(self.favtabs.iter())
                    .any(|x| x.id == *id && x.space == space && x.window == self.win)
            })
            .or_else(|| {
                self.list
                    .iter()
                    .find(|x| x.window == self.win && x.space == space)
                    .map(|x| x.id)
            })
    }
    /// The shown tab's space is the one the sidebar shows.
    pub(super) fn enter_space(&mut self, tab: u32) {
        let Some((window, space)) = self.tab(tab).map(|x| (x.window, x.space)) else {
            return;
        };
        self.last_in.insert((window, space), tab);
        if window == self.win {
            self.space = space;
        }
    }
}

// ------------------------------------------------------------------ queries

/// The space the active window shows.
pub fn current() -> u32 {
    with_tabs(|t| t.space)
}

/// The space tab `id` is in.
pub fn of_tab(id: u32) -> u32 {
    with_tabs(|t| t.tab(id).map(|x| x.space).unwrap_or(0))
}

pub fn exists(id: u32) -> bool {
    with_tabs(|t| t.has_space(id))
}

pub(super) fn infos(t: &Tabs) -> Vec<SpaceInfo> {
    t.spaces
        .iter()
        .map(|s| SpaceInfo {
            id: s.id,
            name: s.name.clone(),
        })
        .collect()
}

// ------------------------------------------------------------------ commands

/// Go to space `id`: the tab it had last is shown, or the new-tab state when it has none.
pub fn go(id: u32) {
    let next = with_tabs(|t| {
        if !t.has_space(id) || t.space == id {
            return None;
        }
        t.space = id;
        Some(t.landing(id))
    });
    match next {
        Some(Some(tab)) => activate(tab),
        Some(None) => {
            crate::boxview::dismiss();
            crate::settingsview::dismiss();
            show_empty();
            emit_list();
            mark_dirty();
        }
        None => {}
    }
}

/// Make a space called `name` and go to it.
pub fn create(name: &str) {
    let name = clean_name(name);
    if name.is_empty() {
        return;
    }
    let id = with_tabs(|t| {
        let id = t.spaces.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        t.spaces.push(Space { id, name });
        id
    });
    go(id);
}

pub fn rename(id: u32, name: &str) {
    let name = clean_name(name);
    if name.is_empty() {
        return;
    }
    with_tabs(|t| {
        if let Some(s) = t.spaces.iter_mut().find(|s| s.id == id) {
            s.name = name;
        }
    });
    emit_list();
    mark_dirty();
}

/// Delete space `id`. Nothing in it is lost: its tabs and favorites go to the space beside it,
/// and Undo puts the space back with them. The only space stays.
pub fn delete(id: u32) {
    let done = with_tabs(|t| {
        let at = t.spaces.iter().position(|s| s.id == id)?;
        if t.spaces.len() < 2 {
            return None;
        }
        let gone = t.spaces.remove(at);
        let to = t.spaces[at.saturating_sub(1)].clone();
        let mut moved = Vec::new();
        for x in t.list.iter_mut().chain(t.favtabs.iter_mut()) {
            if x.space == id {
                x.space = to.id;
                if x.fav.is_none() {
                    moved.push(x.id);
                }
            }
        }
        for c in t.closed.iter_mut().filter(|c| c.space == id) {
            c.space = to.id;
        }
        for w in t.wins.iter_mut().filter(|w| w.space == id) {
            w.space = to.id;
        }
        t.last_in.retain(|k, _| k.1 != id);
        let was_here = t.space == id;
        if was_here {
            t.space = to.id;
        }
        // Its new-tab state was shown: the space it goes to shows its tab.
        let land = (was_here && t.active.is_none())
            .then(|| t.landing(to.id))
            .flatten();
        Some((gone, at, to, moved, land))
    });
    let Some((gone, at, to, moved, land)) = done else {
        return;
    };
    let favs = crate::favorites::move_space(id, to.id);
    if let Some(tab) = land {
        crate::cmdbar::close(false);
        activate(tab);
    }
    emit_list();
    mark_dirty();
    let text = if moved.is_empty() && favs.is_empty() {
        format!("{} deleted", gone.name)
    } else {
        format!("{} deleted, its tabs are in {}", gone.name, to.name)
    };
    crate::toast::show(
        &text,
        Some(Box::new(move || {
            with_tabs(|t| {
                let at = at.min(t.spaces.len());
                t.spaces.insert(at, gone.clone());
                for id in &moved {
                    if let Some(x) = t.tab(*id) {
                        x.space = gone.id;
                    }
                }
            });
            for f in &favs {
                crate::favorites::set_space(*f, gone.id);
            }
            follow_active();
        })),
    );
}

/// Move tab `id` to space `to`. The shown tab takes the sidebar with it; any other goes quietly.
pub fn move_tab(id: u32, to: u32) {
    if !with_tabs(|t| t.has_space(to) && t.index_of(id).is_some_and(|i| t.list[i].space != to)) {
        return;
    }
    if with_tabs(|t| t.split_of(id).is_some()) {
        unsplit(id);
    }
    with_tabs(|t| {
        if let Some(i) = t.index_of(id) {
            let mut x = t.list.remove(i);
            x.space = to;
            t.list.push(x);
        }
    });
    follow_active();
}

/// Favorite `fav` is in space `to` now: its open page goes with it.
pub fn fav_moved(fav: u32, to: u32) {
    with_tabs(|t| {
        for x in t.favtabs.iter_mut().filter(|x| x.fav == Some(fav)) {
            x.space = to;
        }
    });
    follow_active();
}

fn follow_active() {
    with_tabs(|t| {
        if let Some(a) = t.active {
            t.enter_space(a);
        }
    });
    emit_list();
    mark_dirty();
}

/// Name tab `id`; an empty name gives it its page's title again.
pub fn rename_tab(id: u32, name: &str) {
    let name = clean_name(name);
    with_tabs(|t| {
        if let Some(i) = t.index_of(id) {
            // Typing the title it already shows is no name of its own.
            let same = name == t.list[i].title.trim();
            t.list[i].name = if same { String::new() } else { name };
        }
    });
    emit_list();
    mark_dirty();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(urls: &[&str]) -> (Tabs, Vec<u32>) {
        let mut t = Tabs {
            spaces: decode(""),
            space: 1,
            ..Default::default()
        };
        let ids = urls.iter().map(|u| t.new_tab(u)).collect();
        (t, ids)
    }

    #[test]
    fn an_old_profile_is_one_space() {
        let (mut t, ids) = session(&["https://a.test/", "https://b.test/"]);
        restore(&mut t, "", "", &ids);
        restore_last(&mut t, "", &ids);
        assert_eq!(t.spaces.len(), 1);
        assert_eq!(t.spaces[0].name, FIRST);
        assert_eq!(t.here(), ids);
    }

    #[test]
    fn spaces_names_and_last_tabs_come_back() {
        let urls = ["https://a.test/", "https://b.test/", "https://c.test/"];
        let (mut t, ids) = session(&urls);
        t.spaces.push(Space {
            id: 2,
            name: "Work".into(),
        });
        t.list[1].space = 2;
        t.list[2].space = 2;
        t.list[2].name = "Invoices".into();
        t.enter_space(ids[2]);
        assert_eq!(t.space, 2);
        t.enter_space(ids[0]);
        assert_eq!((t.space, t.here()), (1, vec![ids[0]]));
        let s = state(&t);
        let get = |k: &str| s.iter().find(|x| x.0 == k).unwrap().1.clone();

        let (mut r, rids) = session(&urls);
        r.spaces = decode(&get("spaces"));
        restore(&mut r, &get("tab_spaces"), &get("tab_names"), &rids);
        restore_last(&mut r, &get("space_last"), &rids);
        assert_eq!(r.spaces, t.spaces);
        assert_eq!(r.list[2].name, "Invoices");
        assert_eq!(r.landing(2), Some(rids[2]));
        assert_eq!(r.landing(1), Some(rids[0]));
    }

    #[test]
    fn a_list_that_does_not_match_or_names_no_space_goes_to_the_first() {
        let (mut t, ids) = session(&["https://a.test/", "https://b.test/"]);
        restore(&mut t, "[2]", r#"["x"]"#, &ids);
        assert!(t.list.iter().all(|x| x.space == 1 && x.name.is_empty()));
        restore(&mut t, "[1,9]", "nonsense", &ids);
        assert!(t.list.iter().all(|x| x.space == 1));
    }

    #[test]
    fn names_are_one_line_and_short() {
        assert_eq!(clean_name("  a\nb "), "a b");
        assert_eq!(clean_name(&"x".repeat(500)).chars().count(), NAME_MAX);
    }
}
