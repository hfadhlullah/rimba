// Generated from crates/rimba/src/messages.rs by `just types`. Do not edit.

export type Layout = { sidebarWidth: number, pinned: boolean, expanded: boolean, 
/**
 * The sidebar sits flat on the window colour next to the page card (pinned with a page).
 */
flat: boolean, };

export type Slide = { x: number, };

export type TooltipShow = { text: string, };

export type PageUrl = { url: string, };

export type PageTitle = { title: string, };

export type PageLoading = { loading: boolean, back: boolean, forward: boolean, };

export type TabInfo = { id: number, title: string, url: string, 
/**
 * A `data:` URL (the interface never loads anything from the web), or empty.
 */
favicon: string, 
/**
 * The space it is in.
 */
space: number, loading: boolean, 
/**
 * False for a restored tab that has not been opened yet.
 */
loaded: boolean, 
/**
 * The page is making sound now.
 */
audible: boolean, 
/**
 * Its sound is muted.
 */
muted: boolean, };

export type TabsList = { active: number | null, tabs: Array<TabInfo>, 
/**
 * Split view: the tabs shown together, adjacent in `tabs` (split.rs).
 */
groups: Array<TabGroup>, 
/**
 * The spaces in order, and the one the window shows. `tabs` holds every space's.
 */
spaces: Array<SpaceInfo>, space: number, };

export type TabGroup = { tabs: Array<number>, 
/**
 * `row` (side by side), `column` (stacked) or `mixed` (three panes, both ways).
 */
layout: string, };

export type FavInfo = { id: number, title: string, url: string, 
/**
 * A `data:` URL, or empty (the tile then shows a letter).
 */
favicon: string, 
/**
 * The space it is in.
 */
space: number, 
/**
 * Its page is loaded (its tab exists).
 */
loaded: boolean, 
/**
 * Its page is the one shown now.
 */
active: boolean, 
/**
 * Its page is making sound now.
 */
audible: boolean, 
/**
 * Its page's sound is muted.
 */
muted: boolean, };

export type FavsList = { favs: Array<FavInfo>, };

export type ToastShow = { text: string, undo: boolean, 
/**
 * The button's word when it is not Undo ("Show" for a finished download).
 */
label: string | null, };

export type DropNear = { v: number, };

export type DropOver = { on: boolean, };

export type DropTarget = { name: string, };

export type FlyerShow = { kind: string, title: string, src: string, };

export type FlyerNote = { text: string, };

export type TabsTarget = { on: boolean, over: boolean, 
/**
 * Where the sidebar's right edge is, in the Box window's coordinates (the Box keeps treating a
 * card over the sidebar as carried out of it).
 */
edge: number, };

export type BoxItemInfo = { id: number, 
/**
 * `image`, `link`, `quote`, `page` or `file`.
 */
kind: string, title: string, url: string, 
/**
 * A quote's text (the first 240 characters).
 */
text: string, host: string, 
/**
 * Name of the stored picture, served at `rimba://ui/_box/<name>` to Rimba's own views; or empty.
 */
image: string, fileSize: number, 
/**
 * The collection it is in; none is Unsorted.
 */
collection: number | null, 
/**
 * The stored picture's size in pixels (the Box lays cards out before they load), or 0.
 */
imageW: number, imageH: number, };

export type BoxChanged = { count: number, recent: Array<BoxItemInfo>, added: number | null, shelfCollapsed: boolean, };

export type CollectionInfo = { id: number, name: string, count: number, };

export type BoxOpen = { focus: number | null, };

export type BoxPage = { seq: number, cat: string, items: Array<BoxItemInfo>, more: boolean, all: number, unsorted: number, collections: Array<CollectionInfo>, focus: number | null, };

export type CmdBox = { seq: number, items: Array<BoxItemInfo>, };

export type HintShow = { kind: string, };

export type Empty = Record<string, never>;

export type CmdOpen = { mode: string, prefill: string, pinned: boolean, 
/**
 * The shown tab is a normal web page that can become a favorite ("Add to Favorites").
 */
canFav: boolean, 
/**
 * Settings: show favorites in the bar, and the name of the search engine.
 */
favInBar: boolean, engine: string, };

export type CmdHit = { url: string, title: string, host: string, };

export type CmdResults = { seq: number, history: Array<CmdHit>, };

export type Toast = { text: string, kind: string | null, actionId: number | null, };

export type DownloadInfo = { id: number, name: string, state: string, received: number, total: number, };

export type Downloads = { items: Array<DownloadInfo>, running: number, unseen: number, progress: number | null, };

export type FindResult = { count: number, active: number, };

export type EngineInfo = { id: string, name: string, };

export type ExtensionInfo = { 
/**
 * Its folder name (what `ext.set` names).
 */
key: string, name: string, version: string, builtin: boolean, 
/**
 * Turned on (takes effect at the next start).
 */
on: boolean, };

export type VaultState = { signedIn?: boolean, email?: string, fill?: boolean, locked?: boolean, };

export type VaultLock = { locked: boolean, };

export type SettingsState = { theme: string, 
/**
 * `green` or `mono`: the colour, in the light or dark the theme gives.
 */
palette: string, 
/**
 * `preview` or `simple`: the Ctrl+Tab list as cards with pictures, or as plain rows.
 */
switcher: string, 
/**
 * Rimba Vault's storage: `cloud` (Bitwarden's servers) or `local` (Vaultwarden on this PC).
 */
vaultStorage: string, 
/**
 * The bundle has the local server.
 */
vaultLocalAvailable: boolean, 
/**
 * The local server is running.
 */
vaultLocalRunning: boolean, 
/**
 * Accounts in the local vault.
 */
vaultLocalUsers: number, 
/**
 * A first account may sign up now (no account yet, inside the 15-minute window).
 */
vaultSignupOpen: boolean, 
/**
 * Days since the last Export backup; -1: never.
 */
vaultBackupDays: number, search: string, adblock: boolean, favInBar: boolean, 
/**
 * Minutes in the background before a tab sleeps; 0 is never.
 */
sleepMin: number, allow: Array<string>, engines: Array<EngineInfo>, site: string, 
/**
 * `instant`, `short` or `relaxed`: how long the pointer rests at the edge before the sidebar opens.
 */
reveal: string, startPinned: boolean, 
/**
 * How many saves the Shelf shows: 6 or 9.
 */
shelfCount: number, 
/**
 * The collection new saves go to (0 is Unsorted).
 */
throwTo: number, shelfCollapsed: boolean, listEasylist: boolean, listEasyprivacy: boolean, listFanboy: boolean, 
/**
 * Hide ad boxes (cosmetic filtering).
 */
cosmetic: boolean, 
/**
 * Open the command bar's likely site early.
 */
predict: boolean, blockedToday: number, collections: Array<CollectionInfo>, 
/**
 * Rimba Vault (the built-in Bitwarden) is loaded in this run.
 */
vault: boolean, 
/**
 * Every extension, built-in first (Settings → Extensions).
 */
extensions: Array<ExtensionInfo>, };

export type ImportProfile = { name: string, count: number, 
/**
 * The file could not be read.
 */
broken: boolean, };

export type ImportBrowser = { 
/**
 * `chrome` or `firefox`.
 */
id: string, name: string, profiles: Array<ImportProfile>, total: number, };

export type ImportScan = { browsers: Array<ImportBrowser>, };

export type SettingsNote = { what: string, text: string, };

export type UpdateState = { 
/**
 * `idle`, `checking`, `current`, `available`, `downloading`, `ready`, `installing`, `error` or
 * `manual`.
 */
state: string, 
/**
 * This Rimba's version, and the newer one's (empty: none is known).
 */
version: string, next: string, megabytes: number, percent: number, 
/**
 * Why, for `error` and `manual`; something to do first, for `ready`.
 */
text: string, };

export type MenuItem = { id: string, label: string, keys: string, enabled: boolean, 
/**
 * Text the menu page puts on the clipboard itself when the item is picked (Copy link
 * address): Chromium's own copy shows a bubble Rimba's window cuts in half.
 */
copy: string, };

export type MenuOpen = { seq: number, row: Array<MenuItem>, groups: Array<Array<MenuItem>>, };

export type SpaceInfo = { id: number, name: string, };

export type SwitchItem = { id: number, title: string, url: string, favicon: string, 
/**
 * It is a favorite's page.
 */
fav: boolean, 
/**
 * It is the tab shown now.
 */
current: boolean, space: string, space_id: number, 
/**
 * The address of its page's small picture, or empty.
 */
thumb: string, };

export type SwitchShow = { items: Array<SwitchItem>, sel: number, cols: number, };

export type SwitchSel = { sel: number, };

export type SwitchThumb = { id: number, thumb: string, };

/** Event name to payload type. */
export interface Events {
  'layout': Layout;
  'slide': Slide;
  'tooltip.show': TooltipShow;
  'tooltip.hide': Empty;
  'page.url': PageUrl;
  'page.title': PageTitle;
  'page.loading': PageLoading;
  'tabs.list': TabsList;
  'cmd.open': CmdOpen;
  'cmd.results': CmdResults;
  'cmd.closed': Empty;
  'favs.list': FavsList;
  'toast.show': ToastShow;
  'drop.near': DropNear;
  'drop.over': DropOver;
  'drop.caught': Empty;
  'drop.target': DropTarget;
  'flyer.show': FlyerShow;
  'flyer.note': FlyerNote;
  'flyer.hide': Empty;
  'tabs.target': TabsTarget;
  'drag.cancel': Empty;
  'toast.hide': Empty;
  'box.changed': BoxChanged;
  'box.open': BoxOpen;
  'box.page': BoxPage;
  'box.closed': Empty;
  'cmd.box': CmdBox;
  'hint.show': HintShow;
  'find.open': Empty;
  'find.result': FindResult;
  'toast': Toast;
  'downloads': Downloads;
  'drop.show': Empty;
  'drop.hide': Empty;
  'settings.changed': SettingsState;
  'settings.open': Empty;
  'settings.imports': ImportScan;
  'settings.note': SettingsNote;
  'update.state': UpdateState;
  'vault.state': VaultState;
  'vault.lock': VaultLock;
  'menu.open': MenuOpen;
  'menu.closed': Empty;
  'switcher.show': SwitchShow;
  'switcher.sel': SwitchSel;
  'switcher.thumb': SwitchThumb;
}
