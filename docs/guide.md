# Using Rimba

## Keys

`Ctrl+T` opens the command bar for a new tab and `Ctrl+L` for this tab (type to list
open tabs, visited pages and actions; Up, Down and Tab move, Enter opens, Esc closes). `Ctrl+S`
pins or unpins the sidebar. Move the pointer to the left edge of the window to show it. Rimba
keeps a local history of the pages you visit in `~/.local/share/rimba/rimba.db`; it never leaves
your machine.

## Favorites

Drag a tab onto the grid under the address row, or choose "Add to Favorites" in the
command bar. A favorite is its own tab that lives in the grid and never in the tab list; click a
tile to show it (a dot marks one loaded in the background), `Ctrl+W` unloads it, and the tile's
x or `Delete` removes it (Undo for 6 s). Drag tiles to reorder. The command bar shows them as
tiles when empty. They are kept in the same database and come back after a restart.

## The Box and the Shelf

Throw a picture, a link, selected text or a file from your desktop onto the
right edge, hover a picture or link and click the quiet "Save" tab at the right edge, press `Ctrl+D`
to save the page you are on, or choose "Save this page" in the command bar. Each save says "Saved to
Unsorted" with Undo (6 s) and lands in the Shelf at the bottom of the sidebar: the last six saves, a
"Shelf" toggle that folds it to a slim grip (hover the grip to peek, click to keep it open) and
"Box N" which opens the Box. `Ctrl+B` (or "Box N", or "Open the Box" in the command bar) opens the Box over the
tab you are on; Esc, `Ctrl+W` or `Ctrl+B` go back to the page. In the Box the saves are cards in
categories (All, Unsorted and your own collections: "+ New"): click a card to open it (a link or
page as a tab, a picture or quote large, a file with your system's app), `M` or a right-click moves it to
a collection (or drag it onto a collection's name), x or `Delete` removes it (Undo for 6 s), `/` searches,
and a card dragged onto the sidebar's tab list opens as a tab. The command bar finds saves too.
Pictures and copies of dropped files (up to 200 MB each) are kept in `~/.local/share/rimba/box/`, a
private folder next to the database; they work offline and web pages can never read them. Nothing is
synced or sent anywhere.

## Settings

`Ctrl+,` (or the gear in the sidebar's footer, or "Open settings" in the command bar) opens
Settings over the tab you are on; Esc, `Ctrl+W` or `Ctrl+,` go back. Appearance: System, Light or Dark for
Rimba's own windows (sites keep following the system). Ad blocking: on or off, and sites where it is off
(the page you are on is one click away). Search & Box: the search engine (DuckDuckGo, Google, Brave
Search, Startpage), "Import bookmarks" from Chrome and Firefox into the Box (a collection per browser,
read from the usual profile folders, never written to; importing twice adds nothing), and Favorites in
the command bar. Privacy: clear history, cookies or cache, each after a confirm. Every change applies
at once and is kept in the database; web pages cannot read or change any of it.
