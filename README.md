# Rimba

A calm Linux browser: the page is everything, and the Box is a shelf at your hand.
Rust and Chromium (CEF), with the interface written in Svelte. Linux first (developed on
Fedora Kinoite with KDE on Wayland, running through XWayland).

Status: **phase 1, the test build.** It proves the risky parts of the engine choice and
measures memory. It has tabs (each tab is its own frameless window, see `docs`/`03-impl` notes), session restore, find, zoom and downloads, a command bar with history, a Favorites grid, and the Box (saved pictures, links, quotes, pages and files) with the Shelf.

The design is in `docs/design/DESIGN.md` and `docs/design/tokens.css`.

## Build and run

The host stays clean: everything builds inside a Fedora toolbox.

```sh
tools/toolbox-setup.sh                      # once: creates the rimba-dev toolbox
toolbox run -c rimba-dev just setup         # once: CEF binary into third_party/cef, JS packages
toolbox run -c rimba-dev just run           # build, bundle, start
toolbox run -c rimba-dev just run https://example.com
toolbox run -c rimba-dev just check         # fmt, clippy, tests, ui check
```

### One file for any Linux

`toolbox run -c rimba-dev just appimage` builds a release and packs it as
`target/dist/Rimba-x86_64.AppImage` (needs `sudo dnf install squashfs-tools zstd desktop-file-utils`
in the toolbox). It runs on x86-64 systems with glibc 2.35 or newer (Ubuntu 22.04, Debian 12, current
Fedora and Arch) and needs `fusermount3` or `fusermount` (package `fuse3`); without it, start it with
`--appimage-extract-and-run`. Libraries some desktops lack (NSS, ATK, CUPS, OpenSSL 3...) come with it and
are used only where the system has none (`tools/appimage/fallback-libs.txt`).

Pages run in Chromium's sandbox, which needs unprivileged user namespaces. Ubuntu 23.10 and newer
allow them only to programs with an AppArmor profile: Rimba then says so at the start and prints the
command that adds one. It never starts without the sandbox by itself.

`tools/appimage/check.sh fedora|arch|ubuntu24|ubuntu22|debian12` tests the file in a clean container.

Optional pieces:

- Ad blocking: `tools/fetch-filterlists.sh` downloads EasyList and EasyPrivacy into
  `~/.local/share/rimba/filters/`. Without them nothing is blocked (a warning is logged).
- Bitwarden: unzip the Chrome build (MV3) into `~/.local/share/rimba/extensions/bitwarden/`.
  See `tools/extensions/README.md`.
- Benchmark: see `bench/README.md`.

Keys: `Ctrl+T` opens the command bar for a new tab and `Ctrl+L` for this tab (type to list
open tabs, visited pages and actions; Up, Down and Tab move, Enter opens, Esc closes). `Ctrl+S`
pins or unpins the sidebar. Move the pointer to the left edge of the window to show it. Rimba
keeps a local history of the pages you visit in `~/.local/share/rimba/rimba.db`; it never leaves
your machine.

Favorites: drag a tab onto the grid under the address row, or choose "Add to Favorites" in the
command bar. A favorite is its own tab that lives in the grid and never in the tab list; click a
tile to show it (a dot marks one loaded in the background), `Ctrl+W` unloads it, and the tile's
x or `Delete` removes it (Undo for 6 s). Drag tiles to reorder. The command bar shows them as
tiles when empty. They are kept in the same database and come back after a restart.

The Box and the Shelf: throw a picture, a link, selected text or a file from your desktop onto the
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

Settings: `Ctrl+,` (or the gear in the sidebar's footer, or "Open settings" in the command bar) opens
Settings over the tab you are on; Esc, `Ctrl+W` or `Ctrl+,` go back. Appearance: System, Light or Dark for
Rimba's own windows (sites keep following the system). Ad blocking: on or off, and sites where it is off
(the page you are on is one click away). Search & Box: the search engine (DuckDuckGo, Google, Brave
Search, Startpage), "Import bookmarks" from Chrome and Firefox into the Box (a collection per browser,
read from the usual profile folders, never written to; importing twice adds nothing), and Favorites in
the command bar. Privacy: clear history, cookies or cache, each after a confirm. Every change applies
at once and is kept in the database; web pages cannot read or change any of it.

## Layout

| Path | What |
|---|---|
| `crates/rimba` | the app: tab windows, overlay windows (sidebar, drop zone, command bar, toast, Save hint, Box, Settings), `rimba://` scheme, bridge, drop zone, saving into the Box, extensions |
| `crates/rimba-store` | SQLite storage (tabs, interface state, favorites, history with a full-text index, the Box's items and collections, settings) |
| `crates/rimba-adblock` | network ad blocking on Brave's adblock engine, with tests |
| `crates/rimba-bench` | the benchmark harness |
| `ui/` | Svelte interface (sidebar with the Shelf, drop zone, command bar, toast, Save hint, Box, Settings), built to `ui/dist` and served from `rimba://ui/` |
| `docs/design/` | the approved design guide and tokens |
| `tools/` | toolbox setup, bundling, filter lists, scripted checks (`tools/e2e`) |
| `bench/` | sites, results, how the numbers are measured |

## Dependencies

Every dependency and why it is here. Licenses are the crate or package licenses.

| Dependency | Version | License | Why |
|---|---|---|---|
| cef (tauri-apps/cef-rs) and CEF 156.0.31 / Chromium 156 | 156.7.0 | MIT or Apache-2.0 (bindings); BSD-3-Clause (CEF, Chromium) | the engine; Chrome style gives Chrome's extension system |
| adblock (Brave) | 0.13.6 | MPL-2.0 | EasyList-compatible request matching |
| serde_json | 1.0.154 (lockfile) | MIT or Apache-2.0 | bridge messages, extension manifest |
| sha2 | 0.10.8 | MIT or Apache-2.0 | Chrome's extension id from the folder path |
| x11-dl | 2.21.0 | MIT | the pointer position for the hidden sidebar's edge, resize strips on the window edges, taskbar and pager flags, window moves and state changes for the overlays to follow, and real button and key presses (XInput2) so a page opens one tab per click |
| libc | 0.2.191 | MIT or Apache-2.0 | `poll(2)`: the X event thread sleeps until the server or the UI thread wakes it, instead of a timer |
| rusqlite (bundled SQLite) | 0.37 | MIT (SQLite: public domain) | local storage: tabs and the pinned sidebar (`crates/rimba-store`), numbered migrations |
| ts-rs | 11 | MIT | the interface message types are written once in Rust (`messages.rs`) and generated as TypeScript (`just types`); CI fails when `ui/src/lib/messages.ts` is stale |
| tungstenite (benchmark only) | 0.24.0 | MIT or Apache-2.0 | DevTools websocket for load times |
| svelte | 5.59.1 | MIT | interface framework |
| vite, @sveltejs/vite-plugin-svelte | 8.3.8, 7.3.1 | MIT | build the interface |
| typescript, svelte-check, @tsconfig/svelte | 6.0.3, 4.7.8, 5.0.9 | Apache-2.0, MIT, MIT | type checks |
| @lucide/svelte | 1.78.0 | ISC | icons (per the design guide) |
| @fontsource/figtree, @fontsource/instrument-serif | 5.3.0 | SIL OFL 1.1 | fonts, bundled locally (texts in `ui/src/fonts/`); no web font requests |

Not shipped, used only to test: Bitwarden (extension), Vaultwarden (a local test server),
Chrome and Firefox (benchmark).
