// Generated from crates/rimba/src/messages.rs by `just types`. Do not edit.

export type Layout = { sidebarWidth: number, pinned: boolean, expanded: boolean, };

export type PageUrl = { url: string, };

export type PageTitle = { title: string, };

export type PageLoading = { loading: boolean, back: boolean, forward: boolean, };

export type TabInfo = { id: number, title: string, url: string, 
/**
 * A `data:` URL (the interface never loads anything from the web), or empty.
 */
favicon: string, loading: boolean, 
/**
 * False for a restored tab that has not been opened yet.
 */
loaded: boolean, };

export type TabsList = { active: number | null, tabs: Array<TabInfo>, };

export type FavInfo = { id: number, title: string, url: string, 
/**
 * A `data:` URL, or empty (the tile then shows a letter).
 */
favicon: string, 
/**
 * Its page is loaded (its tab exists).
 */
loaded: boolean, 
/**
 * Its page is the one shown now.
 */
active: boolean, };

export type FavsList = { favs: Array<FavInfo>, };

export type ToastShow = { text: string, undo: boolean, };

export type Empty = Record<string, never>;

export type CmdOpen = { mode: string, prefill: string, pinned: boolean, 
/**
 * The shown tab is a normal web page that can become a favorite ("Add to Favorites").
 */
canFav: boolean, };

export type CmdHit = { url: string, title: string, host: string, };

export type CmdResults = { seq: number, history: Array<CmdHit>, };

export type Toast = { text: string, kind: string | null, actionId: number | null, };

export type AdblockCount = { blocked: number, };

export type FindResult = { count: number, active: number, };

/** Event name to payload type. */
export interface Events {
  'layout': Layout;
  'page.url': PageUrl;
  'page.title': PageTitle;
  'page.loading': PageLoading;
  'tabs.list': TabsList;
  'cmd.open': CmdOpen;
  'cmd.results': CmdResults;
  'cmd.closed': Empty;
  'favs.list': FavsList;
  'toast.show': ToastShow;
  'toast.hide': Empty;
  'find.open': Empty;
  'find.result': FindResult;
  'toast': Toast;
  'adblock.count': AdblockCount;
  'drop.show': Empty;
  'drop.hide': Empty;
}
