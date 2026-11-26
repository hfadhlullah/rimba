//! The messages Rust sends to the interface. This file is the source of truth: the TypeScript
//! types in `ui/src/lib/messages.ts` are generated from it (`just types`, which runs the
//! `types_are_current` test with `UPDATE_TYPES=1`). Without that variable the same test fails
//! when the committed file is out of date, so CI catches a forgotten regeneration.
//!
//! Interface to Rust stays `rimba://ui/_bridge/<cmd>?<query>` (see `bridge.rs`). Commands:
//!
//! ```text
//! nav.back | nav.forward | nav.reload | nav.stop | nav.go?url=
//! tab.new | tab.open?url= | tab.close?id= | tab.activate?id= | tab.move?id=&to= | tab.reopen
//! cmd.open?mode=new|here | cmd.query?q=&seq= | cmd.go?url=&mode=new|here&typed=0|1 | cmd.history?url=&mode=new|here
//! cmd.tab?id= | cmd.fav?id= | cmd.action?name=reopen|pin|find|zoom-in|zoom-out|zoom-reset|favorite
//! cmd.close?back=0|1 | cmd.size?h= | cmd.ready
//! fav.open?id= | fav.remove?id= | fav.move?id=&to= | fav.promote?tab=&at= | fav.add
//! toast.undo | toast.hide
//! find.start?text= | find.next | find.prev | find.stop
//! download.show?id=
//! window.min | window.max | window.close | window.drag | window.dragmove | window.dragend (?x=&y=)
//! sidebar.expand?ts= | sidebar.collapse | sidebar.pin?on=0|1 | sidebar.hold?on=0|1 | sidebar.ready
//! drop.item?kind=&data= | drop.hide | drop.ready
//! ext.popup | log?msg=
//! ```

use serde::Serialize;
use ts_rs::TS;

/// `layout`: sidebar geometry and state.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub sidebar_width: i32,
    pub pinned: bool,
    pub expanded: bool,
}

/// `page.url`: the active tab's address changed.
#[derive(Serialize, TS)]
pub struct PageUrl {
    pub url: String,
}

/// `page.title`: the active tab's title changed.
#[derive(Serialize, TS)]
pub struct PageTitle {
    pub title: String,
}

/// `page.loading`: the active tab's loading state and history buttons.
#[derive(Serialize, TS)]
pub struct PageLoading {
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
}

/// One row of the tab list.
#[derive(Serialize, TS, Clone)]
pub struct TabInfo {
    pub id: u32,
    pub title: String,
    pub url: String,
    /// A `data:` URL (the interface never loads anything from the web), or empty.
    pub favicon: String,
    pub loading: bool,
    /// False for a restored tab that has not been opened yet.
    pub loaded: bool,
}

/// `tabs.list`: every tab in order and which one is active (none in the new-tab state).
#[derive(Serialize, TS)]
pub struct TabsList {
    pub active: Option<u32>,
    pub tabs: Vec<TabInfo>,
}

/// One favorite in `favs.list`.
#[derive(Serialize, TS, Clone)]
pub struct FavInfo {
    pub id: u32,
    pub title: String,
    pub url: String,
    /// A `data:` URL, or empty (the tile then shows a letter).
    pub favicon: String,
    /// Its page is loaded (its tab exists).
    pub loaded: bool,
    /// Its page is the one shown now.
    pub active: bool,
}

/// `favs.list`: every favorite in order. Sent to the sidebar and, while it is open, the command bar.
#[derive(Serialize, TS)]
pub struct FavsList {
    pub favs: Vec<FavInfo>,
}

/// `toast.show`: the text of the toast window and whether it has an Undo button.
#[derive(Serialize, TS)]
pub struct ToastShow {
    pub text: String,
    pub undo: bool,
}

/// An event with no data.
#[derive(Serialize, TS)]
pub struct Empty {}

/// `cmd.open`: the command bar was opened. `mode` is `new` (Ctrl+T, the choice opens in a new
/// tab) or `here` (Ctrl+L, `prefill` is this tab's address and the choice loads in this tab).
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CmdOpen {
    pub mode: String,
    pub prefill: String,
    pub pinned: bool,
    /// The shown tab is a normal web page that can become a favorite ("Add to Favorites").
    pub can_fav: bool,
}

/// One visited page in `cmd.results`.
#[derive(Serialize, TS)]
pub struct CmdHit {
    pub url: String,
    pub title: String,
    pub host: String,
}

/// `cmd.results`: the history rows for the text sent with the same `seq`. The bar shows only
/// the newest `seq` it has asked for. Open tabs are matched in the bar itself from `tabs.list`.
#[derive(Serialize, TS)]
pub struct CmdResults {
    pub seq: u32,
    pub history: Vec<CmdHit>,
}

/// `toast`: a short message; `action_id` set means a "Show" button (downloads).
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Toast {
    pub text: String,
    pub kind: Option<String>,
    pub action_id: Option<u32>,
}

/// `adblock.count`: requests blocked so far.
#[derive(Serialize, TS)]
pub struct AdblockCount {
    pub blocked: u32,
}

/// `find.result`: matches in the active tab.
#[derive(Serialize, TS)]
pub struct FindResult {
    pub count: i32,
    pub active: i32,
}

/// Every event name and its payload type, for `on()` in the interface.
#[cfg(test)]
const EVENTS: &[(&str, &str)] = &[
    ("layout", "Layout"),
    ("page.url", "PageUrl"),
    ("page.title", "PageTitle"),
    ("page.loading", "PageLoading"),
    ("tabs.list", "TabsList"),
    ("cmd.open", "CmdOpen"),
    ("cmd.results", "CmdResults"),
    ("cmd.closed", "Empty"),
    ("favs.list", "FavsList"),
    ("toast.show", "ToastShow"),
    ("toast.hide", "Empty"),
    ("find.open", "Empty"),
    ("find.result", "FindResult"),
    ("toast", "Toast"),
    ("adblock.count", "AdblockCount"),
    ("drop.show", "Empty"),
    ("drop.hide", "Empty"),
];

#[cfg(test)]
/// The content of `ui/src/lib/messages.ts`.
pub fn typescript() -> String {
    let mut out = String::from(
        "// Generated from crates/rimba/src/messages.rs by `just types`. Do not edit.\n\n",
    );
    for decl in [
        Layout::decl(),
        PageUrl::decl(),
        PageTitle::decl(),
        PageLoading::decl(),
        TabInfo::decl(),
        TabsList::decl(),
        FavInfo::decl(),
        FavsList::decl(),
        ToastShow::decl(),
        Empty::decl(),
        CmdOpen::decl(),
        CmdHit::decl(),
        CmdResults::decl(),
        Toast::decl(),
        AdblockCount::decl(),
        FindResult::decl(),
    ] {
        out.push_str("export ");
        out.push_str(&decl);
        out.push_str("\n\n");
    }
    out.push_str("/** Event name to payload type. */\nexport interface Events {\n");
    for (name, ty) in EVENTS {
        out.push_str(&format!("  '{name}': {ty};\n"));
    }
    out.push_str("}\n");
    out
}

/// Send `value` as event `name` to a view's `window.rimba.emit`.
pub fn to_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "{}".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_are_current() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/messages.ts");
        let want = typescript();
        if std::env::var_os("UPDATE_TYPES").is_some() {
            std::fs::write(&path, &want).unwrap();
            return;
        }
        let have = std::fs::read_to_string(&path).unwrap_or_default();
        assert_eq!(
            have, want,
            "ui/src/lib/messages.ts is out of date: run `just types`"
        );
    }
}
