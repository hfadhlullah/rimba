//! The messages Rust sends to the interface. This file is the source of truth: the TypeScript
//! types in `ui/src/lib/messages.ts` are generated from it (`just types`, which runs the
//! `types_are_current` test with `UPDATE_TYPES=1`). Without that variable the same test fails
//! when the committed file is out of date, so CI catches a forgotten regeneration.
//!
//! Interface to Rust stays `rimba://ui/_bridge/<cmd>?<query>` (see `bridge.rs`). Commands:
//!
//! ```text
//! nav.back | nav.forward | nav.reload | nav.stop | nav.go?url=
//! tab.new | tab.open?url= | tab.close?id= | tab.activate?id= | tab.move?id=&to= | tab.unsplit?id= | tab.window?id= | window.new | tab.reopen
//! cmd.open?mode=new|here | cmd.query?q=&seq= | cmd.go?url=&mode=new|here&typed=0|1 | cmd.history?url=&mode=new|here
//! cmd.tab?id= | cmd.fav?id= | cmd.action?name=reopen|pin|find|zoom-in|zoom-out|zoom-reset|favorite|save|box
//! cmd.close?back=0|1 | cmd.size?h= | cmd.ready
//! fav.open?id= | fav.remove?id= | fav.move?id=&to= | fav.promote?tab=&at= | fav.add | fav.sethome?id=
//! space.new?name= | space.go?id= | space.rename?id=&name= | space.delete?id= | tab.space?id=&to= | fav.space?id=&to=
//! tab.rename?id=&name= | sidebar.edit?on=0|1 | switcher.pick?id=
//! toast.undo | toast.hide
//! find.start?text= | find.next | find.prev | find.stop
//! download.show?id= | download.open?id= | download.stop?id= | download.trash?id= | download.forget?id= | download.folder | downloads.seen
//! sidebar.expand?ts= | sidebar.collapse | sidebar.pin?on=0|1 | sidebar.hold?on=0|1 | sidebar.ready
//! drop.item?kind=&data=&title=&names= | drop.hide | drop.ready
//! box.open?id= | box.show | box.close?back=0|1 | shelf.collapse?on=0|1
//! box.query?cat=all|unsorted|<collection id>&q=&limit=&seq=&focus=
//! box.move?id=&to=<collection id>|0 | box.remove?id= | box.file?id= | box.tab?id=
//! box.newcol?name=&item= | box.rename?id=&name= | box.delcol?id= | cmd.box?id=
//! hint.save | hint.hold | hint.leave | hint.ready
//! settings.get | settings.open | settings.close?back=0|1 | settings.set?key=&value=
//! settings.allow_add?host= | settings.allow_remove?host= | settings.scan | settings.import?browser=chrome|firefox
//! settings.clear?what=history|cookies|cache
//! update.get | update.check | update.download | update.cancel | update.install | update.page
//! ext.popup | log?msg=
//! menu.pick?seq=&id=&copied=0|1 | menu.size?seq=&w=&h= | menu.close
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
    /// The sidebar sits flat on the window colour next to the page card (pinned with a page).
    pub flat: bool,
}

/// `slide`: how far the sidebar page is slid left inside its window (CSS px, 0 or less).
#[derive(Serialize, TS)]
pub struct Slide {
    pub x: i32,
}

/// `tooltip.show`: the text of the tooltip an off-screen panel's page asks for (the page draws it;
/// there is no native tooltip window).
#[derive(Serialize, TS)]
pub struct TooltipShow {
    pub text: String,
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
    /// The space it is in.
    pub space: u32,
    pub loading: bool,
    /// False for a restored tab that has not been opened yet.
    pub loaded: bool,
    /// The page is making sound now.
    pub audible: bool,
    /// Its sound is muted.
    pub muted: bool,
}

/// `tabs.list`: every tab in order and which one is active (none in the new-tab state).
#[derive(Serialize, TS)]
pub struct TabsList {
    pub active: Option<u32>,
    pub tabs: Vec<TabInfo>,
    /// Split view: the tabs shown together, adjacent in `tabs` (split.rs).
    pub groups: Vec<TabGroup>,
    /// The spaces in order, and the one the window shows. `tabs` holds every space's.
    pub spaces: Vec<SpaceInfo>,
    pub space: u32,
}

/// One space (Personal, Work): its favorites and tabs are the ones with its id.
#[derive(Serialize, TS, Clone)]
pub struct SpaceInfo {
    pub id: u32,
    pub name: String,
}

/// One row of the Ctrl+Tab list.
#[derive(Serialize, TS)]
pub struct SwitchItem {
    pub id: u32,
    pub title: String,
    pub url: String,
    pub favicon: String,
    /// It is a favorite's page.
    pub fav: bool,
    /// It is the tab shown now.
    pub current: bool,
    pub space: String,
    pub space_id: u32,
    /// The address of its page's small picture, or empty.
    pub thumb: String,
}

/// `switcher.thumb`: tab `id`'s picture is there, or is a newer one.
#[derive(Serialize, TS)]
pub struct SwitchThumb {
    pub id: u32,
    pub thumb: String,
}

/// `switcher.show`: the Ctrl+Tab list comes up, `cols` cards wide (0: plain rows), with `sel` chosen.
#[derive(Serialize, TS)]
pub struct SwitchShow {
    pub items: Vec<SwitchItem>,
    pub sel: u32,
    pub cols: u32,
}

/// `switcher.sel`: another row is chosen.
#[derive(Serialize, TS)]
pub struct SwitchSel {
    pub sel: u32,
}

/// One split in `tabs.list`: its tabs in list order, and how it is laid out.
#[derive(Serialize, TS)]
pub struct TabGroup {
    pub tabs: Vec<u32>,
    /// `row` (side by side), `column` (stacked) or `mixed` (three panes, both ways).
    pub layout: String,
}

/// One favorite in `favs.list`.
#[derive(Serialize, TS, Clone)]
pub struct FavInfo {
    pub id: u32,
    pub title: String,
    pub url: String,
    /// A `data:` URL, or empty (the tile then shows a letter).
    pub favicon: String,
    /// The space it is in.
    pub space: u32,
    /// Its page is loaded (its tab exists).
    pub loaded: bool,
    /// Its page is the one shown now.
    pub active: bool,
    /// Its page is making sound now.
    pub audible: bool,
    /// Its page's sound is muted.
    pub muted: bool,
}

/// `favs.list`: every favorite in order. Sent to the sidebar and, while it is open, the command bar.
#[derive(Serialize, TS)]
pub struct FavsList {
    pub favs: Vec<FavInfo>,
}

/// `toast.show`: the text of the toast window and whether it has a button (Undo, or `label`).
#[derive(Serialize, TS)]
pub struct ToastShow {
    pub text: String,
    pub undo: bool,
    /// The button's word when it is not Undo ("Show" for a finished download).
    pub label: Option<String>,
}

/// One search engine in Settings.
#[derive(Serialize, TS, Clone)]
pub struct EngineInfo {
    pub id: String,
    pub name: String,
}

/// `settings.changed`: every setting, sent to every Rimba view when one changes (and to the
/// Settings page when it opens). `theme` is `system`, `light` or `dark`; `site` is the host of the
/// page under the Settings window, or empty.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SettingsState {
    pub theme: String,
    /// `green` or `mono`: the colour, in the light or dark the theme gives.
    pub palette: String,
    /// `preview` or `simple`: the Ctrl+Tab list as cards with pictures, or as plain rows.
    pub switcher: String,
    /// Rimba Vault's storage: `cloud` (Bitwarden's servers) or `local` (Vaultwarden on this PC).
    pub vault_storage: String,
    /// The bundle has the local server.
    pub vault_local_available: bool,
    /// The local server is running.
    pub vault_local_running: bool,
    /// Accounts in the local vault.
    pub vault_local_users: u32,
    /// A first account may sign up now (no account yet, inside the 15-minute window).
    pub vault_signup_open: bool,
    /// Days since the last Export backup; -1: never.
    #[ts(type = "number")]
    pub vault_backup_days: i64,
    pub search: String,
    pub adblock: bool,
    pub fav_in_bar: bool,
    /// Minutes in the background before a tab sleeps; 0 is never.
    pub sleep_min: u32,
    pub allow: Vec<String>,
    pub engines: Vec<EngineInfo>,
    pub site: String,
    /// `instant`, `short` or `relaxed`: how long the pointer rests at the edge before the sidebar opens.
    pub reveal: String,
    pub start_pinned: bool,
    /// How many saves the Shelf shows: 6 or 9.
    pub shelf_count: u32,
    /// The collection new saves go to (0 is Unsorted).
    pub throw_to: u32,
    pub shelf_collapsed: bool,
    pub list_easylist: bool,
    pub list_easyprivacy: bool,
    pub list_fanboy: bool,
    /// Hide ad boxes (cosmetic filtering).
    pub cosmetic: bool,
    /// Open the command bar's likely site early.
    pub predict: bool,
    pub blocked_today: u32,
    pub collections: Vec<CollectionInfo>,
    /// Rimba Vault (the built-in Bitwarden) is loaded in this run.
    pub vault: bool,
    /// Every extension, built-in first (Settings → Extensions).
    pub extensions: Vec<ExtensionInfo>,
}

/// One installed extension.
#[derive(Serialize, TS, Clone)]
pub struct ExtensionInfo {
    /// Its folder name (what `ext.set` names).
    pub key: String,
    pub name: String,
    pub version: String,
    pub builtin: bool,
    /// Turned on (takes effect at the next start).
    pub on: bool,
}

/// One browser profile found for the bookmark import.
#[derive(Serialize, TS, Clone)]
pub struct ImportProfile {
    pub name: String,
    pub count: u32,
    /// The file could not be read.
    pub broken: bool,
}

/// One browser with bookmarks to import.
#[derive(Serialize, TS, Clone)]
pub struct ImportBrowser {
    /// `chrome` or `firefox`.
    pub id: String,
    pub name: String,
    pub profiles: Vec<ImportProfile>,
    pub total: u32,
}

/// `settings.imports`: what the import found (a scan finished).
#[derive(Serialize, TS)]
pub struct ImportScan {
    pub browsers: Vec<ImportBrowser>,
}

/// `settings.note`: a line for the Settings page. `what` is `import-chrome`, `import-firefox`,
/// `history`, `cookies` or `cache`.
#[derive(Serialize, TS)]
pub struct SettingsNote {
    pub what: String,
    pub text: String,
}

/// `update.state`: the updates in Settings, About (update.rs).
#[derive(Serialize, TS)]
pub struct UpdateState {
    /// `idle`, `checking`, `current`, `available`, `downloading`, `ready`, `installing`, `error` or
    /// `manual`.
    pub state: String,
    /// This Rimba's version, and the newer one's (empty: none is known).
    pub version: String,
    pub next: String,
    pub megabytes: u32,
    pub percent: u32,
    /// Why, for `error` and `manual`; something to do first, for `ready`.
    pub text: String,
}

/// `vault.state`: what Rimba Vault's own page answered (extensions.rs). The state carries
/// `signed_in`, `email` and `fill`; an action's answer carries only what it changed.
#[derive(Serialize, TS)]
pub struct VaultState {
    #[serde(rename = "signedIn", skip_serializing_if = "Option::is_none")]
    #[ts(rename = "signedIn", optional)]
    pub signed_in: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fill: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub locked: Option<bool>,
}

/// `vault.lock`: Rimba Vault is signed in and locked (the address bar's key wears a padlock).
/// Only this one flag reaches the sidebar: no account, key or stored value.
#[derive(Serialize, TS)]
pub struct VaultLock {
    pub locked: bool,
}

/// One saved thing, as the Shelf shows it.
#[derive(Serialize, TS, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BoxItemInfo {
    pub id: u32,
    /// `image`, `link`, `quote`, `page` or `file`.
    pub kind: String,
    pub title: String,
    pub url: String,
    /// A quote's text (the first 240 characters).
    pub text: String,
    pub host: String,
    /// Name of the stored picture, served at `rimba://ui/_box/<name>` to Rimba's own views; or empty.
    pub image: String,
    pub file_size: u32,
    /// The collection it is in; none is Unsorted.
    pub collection: Option<u32>,
    /// The stored picture's size in pixels (the Box lays cards out before they load), or 0.
    pub image_w: u32,
    pub image_h: u32,
}

/// A collection in `box.page`.
#[derive(Serialize, TS, Clone)]
pub struct CollectionInfo {
    pub id: u32,
    pub name: String,
    pub count: u32,
}

/// `box.open`: the Box window was opened; `focus` is the card to scroll to and focus.
#[derive(Serialize, TS)]
pub struct BoxOpen {
    pub focus: Option<u32>,
}

/// `box.page`: the answer to `box.query` with the same `seq`: the cards of one category (newest
/// first, a page at a time) or the search results in it, the counts and the collections.
/// `more` is true while there are cards past these. `focus` is the card asked for, if it is here.
#[derive(Serialize, TS)]
pub struct BoxPage {
    pub seq: u32,
    pub cat: String,
    pub items: Vec<BoxItemInfo>,
    pub more: bool,
    pub all: u32,
    pub unsorted: u32,
    pub collections: Vec<CollectionInfo>,
    pub focus: Option<u32>,
}

/// `cmd.box`: the Box rows the command bar shows for the text sent with the same `seq`.
#[derive(Serialize, TS)]
pub struct CmdBox {
    pub seq: u32,
    pub items: Vec<BoxItemInfo>,
}

/// `box.changed`: the Box got or lost something. `recent` is the newest saves (what the Shelf
/// shows), `added` the item that just landed, `shelf_collapsed` the Shelf's remembered state.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BoxChanged {
    pub count: u32,
    pub recent: Vec<BoxItemInfo>,
    pub added: Option<u32>,
    pub shelf_collapsed: bool,
}

/// `drop.near`: how close a dragged item is to the right-edge zone, 0 (far) to 1 (on it).
#[derive(Serialize, TS)]
pub struct DropNear {
    pub v: f32,
}

/// `drop.over`: the dragged item is over the zone (or left it).
#[derive(Serialize, TS)]
pub struct DropOver {
    pub on: bool,
}

/// `drop.target`: the collection a save will go to, shown in the zone.
#[derive(Serialize, TS)]
pub struct DropTarget {
    pub name: String,
}

/// `flyer.show`: what the flyer window shows. `kind` is `tab` (a chip with the icon and title),
/// `image` (the picture at `src`), or `chip` (a quote or link chip with `title`).
#[derive(Serialize, TS)]
pub struct FlyerShow {
    pub kind: String,
    pub title: String,
    pub src: String,
}

/// `flyer.note`: a word on the dragged tab's chip about where it would go ("New window" outside
/// every Rimba window), or empty for none.
#[derive(Serialize, TS)]
pub struct FlyerNote {
    pub text: String,
}

/// `tabs.target`: a Box card dragged from the Box is over the sidebar's tab list (`on`).
#[derive(Serialize, TS)]
pub struct TabsTarget {
    pub on: bool,
    pub over: bool,
    /// Where the sidebar's right edge is, in the Box window's coordinates (the Box keeps treating a
    /// card over the sidebar as carried out of it).
    pub edge: i32,
}

/// `hint.show`: what the Save hint offers to save, `image`, `link` or `page`.
#[derive(Serialize, TS)]
pub struct HintShow {
    pub kind: String,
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
    /// Settings: show favorites in the bar, and the name of the search engine.
    pub fav_in_bar: bool,
    pub engine: String,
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

/// One download of this session, as the footer's downloads popup lists it. `state` is
/// `running`, `done`, `failed` or `cancelled`; `total` is 0 when the size is not known.
#[derive(Serialize, TS)]
pub struct DownloadInfo {
    pub id: u32,
    pub name: String,
    pub state: String,
    pub received: f64,
    pub total: f64,
}

/// `downloads`: this session's downloads, newest first (the footer's button shows once there is
/// one). `progress` is the share received across the running ones, None when a size is unknown;
/// `unseen` counts the ones finished since the popup was last opened.
#[derive(Serialize, TS)]
pub struct Downloads {
    pub items: Vec<DownloadInfo>,
    pub running: u32,
    pub unseen: u32,
    pub progress: Option<f64>,
}

/// `find.result`: matches in the active tab.
#[derive(Serialize, TS)]
pub struct FindResult {
    pub count: i32,
    pub active: i32,
}

/// One item of the page's right-click menu: `id` is what `menu.pick` sends back, `keys` the
/// shortcut shown with it (empty: none).
#[derive(Serialize, TS)]
pub struct MenuItem {
    pub id: String,
    pub label: String,
    pub keys: String,
    pub enabled: bool,
    /// Text the menu page puts on the clipboard itself when the item is picked (Copy link
    /// address): Chromium's own copy shows a bubble Rimba's window cuts in half.
    pub copy: String,
}

/// `menu.open`: the page menu for a right-click: the icon row (back, forward, reload, Save to
/// Box) and the groups below it, in order. `seq` goes back with `menu.size` and `menu.pick`.
#[derive(Serialize, TS)]
pub struct MenuOpen {
    pub seq: u32,
    pub row: Vec<MenuItem>,
    pub groups: Vec<Vec<MenuItem>>,
}

/// Every event name and its payload type, for `on()` in the interface.
#[cfg(test)]
const EVENTS: &[(&str, &str)] = &[
    ("layout", "Layout"),
    ("slide", "Slide"),
    ("tooltip.show", "TooltipShow"),
    ("tooltip.hide", "Empty"),
    ("page.url", "PageUrl"),
    ("page.title", "PageTitle"),
    ("page.loading", "PageLoading"),
    ("tabs.list", "TabsList"),
    ("cmd.open", "CmdOpen"),
    ("cmd.results", "CmdResults"),
    ("cmd.closed", "Empty"),
    ("favs.list", "FavsList"),
    ("toast.show", "ToastShow"),
    ("drop.near", "DropNear"),
    ("drop.over", "DropOver"),
    ("drop.caught", "Empty"),
    ("drop.target", "DropTarget"),
    ("flyer.show", "FlyerShow"),
    ("flyer.note", "FlyerNote"),
    ("flyer.hide", "Empty"),
    ("tabs.target", "TabsTarget"),
    ("drag.cancel", "Empty"),
    ("toast.hide", "Empty"),
    ("box.changed", "BoxChanged"),
    ("box.open", "BoxOpen"),
    ("box.page", "BoxPage"),
    ("box.closed", "Empty"),
    ("cmd.box", "CmdBox"),
    ("hint.show", "HintShow"),
    ("find.open", "Empty"),
    ("find.result", "FindResult"),
    ("toast", "Toast"),
    ("downloads", "Downloads"),
    ("drop.show", "Empty"),
    ("drop.hide", "Empty"),
    ("settings.changed", "SettingsState"),
    ("settings.open", "Empty"),
    ("settings.imports", "ImportScan"),
    ("settings.note", "SettingsNote"),
    ("update.state", "UpdateState"),
    ("vault.state", "VaultState"),
    ("vault.lock", "VaultLock"),
    ("menu.open", "MenuOpen"),
    ("menu.closed", "Empty"),
    ("switcher.show", "SwitchShow"),
    ("switcher.sel", "SwitchSel"),
    ("switcher.thumb", "SwitchThumb"),
];

#[cfg(test)]
/// The content of `ui/src/lib/messages.ts`.
pub fn typescript() -> String {
    let mut out = String::from(
        "// Generated from crates/rimba/src/messages.rs by `just types`. Do not edit.\n\n",
    );
    for decl in [
        Layout::decl(),
        Slide::decl(),
        TooltipShow::decl(),
        PageUrl::decl(),
        PageTitle::decl(),
        PageLoading::decl(),
        TabInfo::decl(),
        TabsList::decl(),
        TabGroup::decl(),
        FavInfo::decl(),
        FavsList::decl(),
        ToastShow::decl(),
        DropNear::decl(),
        DropOver::decl(),
        DropTarget::decl(),
        FlyerShow::decl(),
        FlyerNote::decl(),
        TabsTarget::decl(),
        BoxItemInfo::decl(),
        BoxChanged::decl(),
        CollectionInfo::decl(),
        BoxOpen::decl(),
        BoxPage::decl(),
        CmdBox::decl(),
        HintShow::decl(),
        Empty::decl(),
        CmdOpen::decl(),
        CmdHit::decl(),
        CmdResults::decl(),
        Toast::decl(),
        DownloadInfo::decl(),
        Downloads::decl(),
        FindResult::decl(),
        EngineInfo::decl(),
        ExtensionInfo::decl(),
        VaultState::decl(),
        VaultLock::decl(),
        SettingsState::decl(),
        ImportProfile::decl(),
        ImportBrowser::decl(),
        ImportScan::decl(),
        SettingsNote::decl(),
        UpdateState::decl(),
        MenuItem::decl(),
        MenuOpen::decl(),
        SpaceInfo::decl(),
        SwitchItem::decl(),
        SwitchShow::decl(),
        SwitchSel::decl(),
        SwitchThumb::decl(),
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
