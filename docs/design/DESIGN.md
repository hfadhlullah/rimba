# Rimba design guide (Canopy, approved 2026-11-24)

Binding UI reference: `.preview/konsep/canopy/index.html` (+ `css/canopy.css`, `js/canopy.js`).
Tokens: `tokens/rimba-tokens.css` (extracted from the prototype; light, dark, `data-theme` overrides).
Everything inside the prototype window is sample data; none of it ships.

## The brand on one page

Rimba is a calm Linux browser where **the page is everything** and **the Box is a shelf at your hand**.
Soft green chrome that disappears when you browse, a Shelf of your last saves under your tabs,
and a right edge you can throw anything into. Light and dark are both first-class.

### Five principles
1. **Content first.** No top toolbar. Chrome appears only on demand (hover left edge, Ctrl+S, Ctrl+T). The window has the desktop's own title bar and frame (user decision 2026-11-27, phase 10: "native frame always"; this replaces the concept's "no title bar" and its window controls in the sidebar).
2. **One accent with one job.** Moss green means *saved / thrown / active*. Nothing else is coloured, except site glyphs.
3. **Quiet until touched.** Controls rest at muted ink; hover and focus bring them to full ink. No visible scrollbars; soft fade masks hint at more.
4. **Motion explains where things went.** Lift on drag, throw arc into the Shelf, catch bounce. Transform and opacity only; reduced motion = fades.
5. **Both modes designed.** Light = pale sage; dark = soft deep green (never black). Same tokens, separate values.
   **Colour** (Settings → Appearance, 2026-11-30): Green (the above) or Monochrome, the same tokens and lightness steps with the hue taken out (`data-palette="mono"`; the accent is near-black in light, near-white in dark; site glyph colours and the close dot keep theirs). Colour and theme combine: Monochrome + Dark, or System on a dark desktop, is dark grey.

## Layers
- **Chrome** (sidebar, command bar, Box, Settings, toasts): Rimba's look, Figtree + Instrument Serif.
- **Web content**: never styled by Rimba. Rimba only overlays (sidebar, drop zone, hint).
One layer per surface; Rimba chrome never imitates a web page and vice versa.

## Colour tokens (job of each)
| Token | Job | Light | Dark |
|---|---|---|---|
| `--sidebar-solid` | sidebar surface: solid, no blur or see-through (decided 2026-11-24) | oklch(94.5% .022 135) | oklch(31% .04 150) |
| `--glass` | translucent surfaces (not the sidebar) | oklch(94.5% .022 135 / .8) | oklch(31% .04 150 / .88) |
| `--glass-strong` | floating panels: Shelf peek, menus, picker | 96% .016 135 / .96 | 29% .03 150 / .97 |
| `--desk` | area behind the window / Box page tint | 88% .035 145 | 33% .045 152 |
| `--ink`, `--ink-2`, `--ink-3` | text: primary, secondary, muted/icons | 23 / 42 / 54% | 94 / 79 / 69% |
| `--line`, `--control-line` | hairlines; control borders (3:1) | 85% / 60% | 38% / 54% |
| `--well`, `--well-2` | hover and pressed fills | 89.5% / 86% | 34% / 38% |
| `--chip` | active tab / selected surface | 98.5% | 38% |
| `--moss` | the one accent: saved, thrown, active favorite ring | 50% .12 138 | 72% .13 136 |
| `--moss-tint` | accent wash behind active / drop-over | 91% .06 135 | 36% .07 140 |
| `--focus` | focus ring | 46% .13 140 | 78% .12 136 |
| `--g-*` | site glyph colours only (mail, play, code…) | per site | per site |

Contrast: all text pairs ≥ 4.5:1 and control borders ≥ 3:1 in both modes (computed by the prototype builder; see `../notes.md`). Recheck when changing any value.

## Type
| Role | Face | Size | Use |
|---|---|---|---|
| UI | Figtree 400/700 | 14px (`--text-ui`), labels 13, meta 12 | everything interactive |
| Body | Figtree | 16px | settings text, notes |
| Display | Instrument Serif 400 | Shelf 26, quotes 22, titles 44 | "Shelf", quote cards, Settings section title only |
Rules: max two faces in chrome; no Instrument Serif on controls; tabular numbers for counts; no all-caps labels.

## Shape, surface, depth
- Radii: window 10, sidebar 16 (floating), drop zone 16, command bar 16, toast pill, control 10, card 12, thumb 8, pill 999.
- **Shape (phase 8, match the concept):** every overlay window is clipped to its outline with an X11 shape region (XFixes), so the page shows around it again: the sidebar is a floating panel 8 px in from the tab window's left, top and bottom edges with 16 px corners; the drop zone, command bar, toast (pill) and flyer are shaped too, the Save hint has rounded left corners. A shape is one bit per pixel, so corners are stepped, not anti-aliased (the CSS curve and a 1 px `--glass-line` edge are drawn inside to soften it). Surfaces stay solid (`--sidebar-solid`, `--glass-strong`) with the concept's top sheen: CEF overlay views paint opaque (phase 1), so there is no blur or see-through.
- Overlays are WM_TRANSIENT_FOR the shown tab window (re-set when the active tab changes), not always-on-top: they stack with Rimba only, never over another application, and go with the window when it is minimised. When another application takes the focus, a revealed unpinned sidebar, the toast, the hint and the zone go away, and the edge does not reveal the sidebar while another application is active.
- Shadows are green-tinted, never black. Lifted items use `--lift-shadow`.
- No leaf/dapple imagery (removed at the user's request in v2). Soft green only.
- No visible scrollbars anywhere in chrome; top/bottom fade masks only when content overflows.

## Components (exact)
- **Sidebar**: width `clamp(240px, 20vw, 320px)`. Hidden by default with no visible edge mark; hover the left edge to slide it over the page (a faint edge line appears only while dragging a Box card, as a drop target) (`--t-reveal` 320ms in, 240ms out; the slide must start moving within 100 ms of the pointer reaching the edge). The panel slides in from the left (the window moves, the part outside the tab window is clipped by its shape) and the page does not move. Ctrl+S pins it: the page is pushed by sidebar + 8 + 24 px, the gutter painted in `--frame`; unpinning gives the page its full width back at once (the Views box layout keeps a zero-width child's last size, so the spacer is hidden instead). Settings > Sidebar reveal sets how long the pointer rests at the edge first (Instant, Short 250 ms, Relaxed 600 ms; Instant by default; only the edge poll reveals, so every reveal waits that long and leaving the edge before then cancels it).
- **Top row**: back, forward, reload (becomes Stop while loading) on the left; the rest is empty space. No window controls, no window drag, no double-click maximise: the title bar does those (phase 10).
- **Address row**: lock + host (bold) + path (muted); click to edit; Enter goes, Esc cancels.
- **Favorites grid**: `repeat(auto-fill, minmax(48px, 1fr))`, square tiles, glass, site glyph only, tooltip = name. Max 2 rows, then a `+N` tile. A favorite is its own tab (essentials model): clicking shows its page with **no tab row**; active tile = moss tint + ring; loaded-in-background dot; Ctrl+W unloads. Hover × in the corner (inert while hidden), Undo toast. Drag a tab onto the grid to add; with no favorites the grid is hidden and is not a drop target (as in the concept; use the tab's right-click menu, Add to Favorites). A tile or tab row without an icon shows a globe in the site's glyph colour (tab rows: `--ink-3`).
- **Tab row**: 40px tall; 12px inset · 16px icon slot · 12px gap · title (ellipsis) · 28px close · 6px inset. On hover the six-dot grip replaces the icon in the same slot. Active = `--chip` + small shadow. Reorder by drag (the ghost lifts, lags and tilts, 14 px right and 12 px below the pointer; the slot opens, neighbours slide; release lands it in the slot and the row pulses; Esc puts it back) or Alt+Shift+↑/↓. Right-click: Add to Favorites, Close tab. Dragged out of the sidebar over the page, the order snaps back and the flyer window carries the tab left of the pointer; the Save zone appears and glows as it nears; released on it the page is saved and thrown into the Shelf, released elsewhere it flies back.
- **Shelf**: last 6 (or 9, Settings) saves, 3-up thumbnails (2-up and 4 when the sidebar is under 230 px wide; one row of 3 in windows under 860 px tall). Header "Shelf ˅" (toggle) + "Box 20 ›" (opens Box). Collapsed = a slim grip line in the footer; hovering pulls the Shelf up as a glass peek (title kept); a click on the grip opens the Shelf again (Esc closes the peek). A save that lands: the new tile gets a 2 px moss ring and a check dot for 6 s, the Box count turns moss ink and bold and pulses; collapsed, the grip stretches and glows and the Shelf peeks for 1.5 s.
- **Footer**: only the settings gear (Lucide `settings`, 45° turn on hover, no fill), bottom-left, with the grip beside it when the Shelf is collapsed. The blocked count lives in Settings > Ad blocking; the extensions button is gone (extensions are deferred).
- **Right-edge Save**: hover a photo/link → quiet "Save" tab (click saves it, or the page), level with the pointer. It is a small overlay window of its own, 52 × 96, left corners rounded, solid (no blur), flush with the right edge, that never takes the keyboard. Any drag (image, link, text, tab out over page, desktop file) → the drop zone: 120 px wide, 8 px in from the right edge, `min(360px, 64%)` tall, 16 px corners, "Drop to save" and the collection saves go to. It glows as the pointer nears (an inner ring driven by `--near`, within 380 px) and washes moss only when over; released on it, it squashes once with a ring.
- **Command bar** (Ctrl+T new tab / Ctrl+L this tab, prefilled and selected): centred panel, 640px wide (less in a narrow window), 14% from the top; 52px field row with an Esc hint, 44px result rows, group labels in `--ink-2`, the selected row a `--chip` with `--sh-small`. Groups in order: "Go to …" (when the text is an address), Tabs (6 empty, 4 typing; the current one marked "This tab"), History (only while typing, 6), Actions (Reopen closed tab, Pin or Unpin sidebar, Find in page, Zoom in, Zoom out, Reset zoom; filtered by the text); "Search the web for …" always last when the text is not an address. Favorites: a row of 52px tiles when empty (before Tabs, which drops to 3 rows with it) and matching rows while typing (toggle in Settings, phase 6). Box (between Tabs and History): the newest saves while the field is empty, up to 4 whose title, text, host or collection match while typing; Enter opens one the way the Box does. Actions also has Open the Box (Ctrl+B) and Save this page (Ctrl+D), found by typing. **The empty bar must fit at 800 px tall without scrolling** (the window is capped at 60% of the tab window), so with saves it lists 2 tabs, 1 save and 1 action next to the tile row, and 3 tabs, 2 saves and 1 action without it; with no saves it is as before. Arrows, Tab, Enter, Esc. **Solid panel, no scrim:** the overlay window paints solid (as the sidebar does), so the panel is `--glass-strong` filling its window with a hairline and top highlight inside the edge; the page behind is not dimmed.
- **Box**: a trusted overlay window laid over the shown tab (Ctrl+B or "Box 20 ›"; Esc, Ctrl+W or Ctrl+B leave it), outside the tab list, the session and the taskbar; it closes when another tab is shown. A solid `--box-bg` page. One quiet header row of category text-tabs (All · Unsorted · collections) with muted counts; selected = full ink + short moss underline; search icon right. Masonry cards (photo, quote, link, note, file). Hover × removes (masonry closes the gap, Undo). M / right-click = Move to collection. There is no close button: leave with Esc, the sidebar's Back or any tab. Drag a card (pointer lift: it follows with lag and tilt, the source dims to 0.35, the collections tint, moss wash over one) to a collection, or out of the Box to the sidebar's tab list to open it as a tab: within 48 px of the left edge the sidebar opens and the list shows a target ring, and its New tab row reads "Open as tab" (a picture or a quote opens the page it came from). Click or Enter opens a card: a link or page as a tab, a picture or a quote large in the Box, a file with the system's app. The header stays at the top while the cards scroll under it, so a card can always be dropped on a category. Card widths: column count by width (2 to 5, 220px minimum), 16px gaps; quotes Instrument Serif 22; "+ New" adds a collection, a double-click or right-click on a collection tab renames or deletes it (Undo).
- **Settings** (Ctrl+, / gear / command bar): a trusted overlay window like the Box (route `#settings`; Esc, Ctrl+W, Ctrl+, or the sidebar's Back leave; closes when another tab is shown; never in the tab list, session or taskbar). The concept's page: a 200 px section list on the left (selected = `--well` and a 2 px moss bar), one section at a time on the right (620 px max; the title in Instrument Serif 36), flat 56 px rows with hairlines, 34 px segmented controls (arrow keys), 40 × 24 moss switches, `<select>` for the engine and the throw target. It opens at Appearance and remembers the section while it is open; under 72rem the list sits above. Sections: **Appearance** (theme System/Light/Dark, colour Green/Monochrome, sidebar reveal Instant/Short/Relaxed, start with the sidebar pinned, Shelf collapsed by default), **Ad blocking** (the blocker switch, blocked today, filter lists EasyList and EasyPrivacy, sites where it is off with Remove and the message "Enter a site like example.com", the current site as a one-click add), **Search and Box** (engine, new throws go to, Favorites in the command bar, import bookmarks, Shelf shows last 6 or 9), **Privacy** (History, Cookies and Cache checkboxes, one Clear… and one confirm that names what goes, the shortcuts list), **Memory** (put inactive tabs to sleep; phase 7's setting, a fifth section). **Rimba Vault** (Bitwarden's open-source extension, built in; status read from the extension, Open Rimba Vault, Generate password, Lock now when signed in, Fill suggestions in pages, where the vault is kept Cloud / Local — Local comes in the next run — and a credit line with the licence) and **Extensions** (one row per extension, built in first, an on/off switch that takes effect at the next start). **Not built:** the uBlock and Peter Lowe filter lists (Rimba ships two lists). The theme is painted into each Rimba page as the scheme handler serves it (no flash) and sent to every view as `settings.changed`.
- **Toast**: bottom, `--toast-bg`, one line + Undo; 6s (3s when there is nothing to undo). An overlay window of its own: a pill as wide as its text and Undo (the view reports its width), centred over the page area (right of a pinned sidebar), 24 px above the bottom; its content rises from the window's lower edge over 400 ms (the window itself does not move); it never takes the keyboard from the page.
- **Page menu** (right-click on a web page): Rimba's own panel at the pointer (route `#menu`, a child window of Rimba's like the command bar), opening right of and below the pointer, to its left or above it where there is no room, never outside the window. The tab menu's look, opaque (`--bar-solid`, glass edge and line, `--r-control` corners, 4 px padding). Top: an icon row, Firefox style: back, forward, reload, Save page to Box (Lucide `arrow-left`, `arrow-right`, `rotate-cw`, `inbox`, 18 px, `data-anim` hover motion, disabled ones faded). Then hairline-separated groups, Chrome style, 32 px rows with the shortcut right-aligned in `--ink-3` (only shortcuts that work in Rimba): a field (spelling suggestions when Chromium has some; Cut, Copy, Paste, Select all), a link (Open link in new tab, Copy link address, Save link to Box), a picture (Open image in new tab, Copy image, Copy image address, Save image to Box, Save image as…), selected text (Copy, Search <engine> for "…", Save text to Box), then the page (Save page as…, Print…, Screenshot to Box, Screenshot to a file…, Translate only when Chromium offers it, View page source, Inspect). Save to Box throws the thing into the Shelf from the click, as a drop does; A screenshot is what the page shows, into the Box or a PNG file. Copy link address says "Link copied" in Rimba's toast. Keyboard: arrows (left/right in the icon row), Home/End, Enter, Esc, a letter jumps to its item; `role=menu`/`menuitem`. It closes on Esc, a choice, a click outside, the wheel on the page, a tab switch, a window move. A page that handles `contextmenu` itself keeps its own menu. No Cast, Send to device, Lens, QR code.
- **File dialogs**: every file Chromium or Rimba asks for (Save page as, Save image as, a page's upload, a screenshot to a file, Rimba Vault's backup folder) is chosen in the desktop's own file dialog (KDE's, GNOME's) through the XDG desktop portal, in front of Rimba's window. With no portal, the request is cancelled and the toast says "No file dialog available".
- Every control: default, hover, focus-visible, active (scale .97), disabled, loading, error, success.

## Motion
- Curves: `--ease-out` cubic-bezier(.23,1,.32,1) for enter/exit and hover; `--ease-move` (.77,0,.175,1) for things travelling.
- Durations: hover 140ms, press 120ms, theme 200ms, zone 220ms, reveal 320/240ms, throw arc 640ms, toast 400ms.
- Drag: lift (`ui/src/lib/lift.ts`: scale ~1.04, green shadow, velocity tilt ±6°, follow lag `1 - 0.66^dt`); source dims. Inside one window (tabs, Box cards) it is the page element; across windows it is the flyer window (no tilt, no shadow). Photos and links dragged inside a web page keep Chromium's own drag picture (the page is not Rimba's to style); the zone's glow and the throw carry the motion there.
- Throw (phase 8): release on the zone → catch (squash + ring) → the item flies along the concept's curve (`--ease-arc-x/y`, 640 ms, a 64 px rounded chip moved every 8 ms) into the first Shelf slot, or onto the grip when collapsed; the sidebar peeks first if it is hidden and closes 1.8 s after the landing unless the pointer is in it; then the tile lights up. Reduced motion: no flight, the count and the toast still update. The flyer cannot tilt, spin or cast a shadow (a window cannot), and it does not shrink to 0.36 but from its start size to the slot size.
- Only transform and opacity animate; heights snap. Keyboard actions do not animate. `prefers-reduced-motion`: fades only.
- Nothing repeats except progress spinners.

## Layout
- Window (phase 10): one window with the window manager's frame; the title bar shows the shown page's title ("Settings" or "Box" while one is open, "Rimba" with no page). Every tab's page is a child window of it; a switch shows one page and hides the other, so the window manager sees no window come or go and plays no animation. Content edge to edge inside the frame while the sidebar is hidden (it floats over the page on hover). Pinned (Zen layout): the window is the sidebar colour, the page is a card inset 8 px from the window's edges and 8 px right of the sidebar, with 10 px corners (`--r-window`; four small corner windows draw the part outside the arc in the window colour: anti-aliased with a compositor, stepped without), and the sidebar sits flat on the window colour (no panel, radius, shadow or ring). Panels that centre or dock to the page (toast, Save hint, Save zone, command bar, Box, Settings) follow the card. The window's corners are the frame's (Rimba's own 8 px corner mask is gone); the card's corner pieces are child windows of the window, stepped.
- **Off-screen panels** (toast, Save hint, drag chip, Save zone, command bar, sidebar, Settings, Box): drawn off-screen by CEF into a window of Rimba's own (`panel.rs`, `xsurface.rs`). `RIMBA_PANELS=views` brings back the CEF windows; `RIMBA_PANELS=osr:toast,hint` picks panels. Rimba hands these windows the pointer, wheel, cursor, keyboard (the command bar, the sidebar's find box, Settings, the Box), the input method (candidates near the caret, XIM), `<select>` lists and drops from other windows (XDND: the Save zone); tooltips are drawn by the page (`Tooltip.svelte`).
- **In the window** (decided 2026-11-27, after KDE on Wayland; one window since phase 10): the sidebar (pinned and floating), the command bar, Settings and the Box are child windows of Rimba's window, above the pages, not windows of their own. The X server keeps them inside it, so they move, resize, minimise, maximise and change desktop with it whatever the window manager does (KWin on Wayland puts an unmanaged window above every application and on every desktop, and leaves an X window mapped on another desktop), and nothing of Rimba's stays on screen without its window. A child window is drawn into its parent without alpha: opaque, stepped 16 px corners on the floating sidebar and the command bar, no shadow; the command bar keeps its greatest height while open and its shape follows the rows, so typing never resizes a window. Settings and the Box sit where the page card is (the whole window unpinned), under the sidebar, so a tab, Settings and the Box share one window, size and sidebar.
- **Top-level panels:** the toast (pill) and the Save hint (managed transients), the Save zone and the drag chip (override-redirect, see-through with a compositor: 32-bit ARGB with a 56 px shadow margin, smooth corners and `--sh-float` / `--lift-shadow`; without one 24-bit, cut to the rounded shape). A drag started in a page finds only top-level windows as drop targets, which is why the zone is one. The drag chip carries a held tab from the first move, above the sidebar, the page and every other window.
- **Save hint:** it no longer appears on a hover. While something is dragged (a page's picture, link or text, a file from outside, a held tab) the Save zone shows at the right edge; saving without a drag is Ctrl+D or the command bar. (`RIMBA_HOVER_HINT=1` brings the hover hint back; the checks of the hint window use it.)
- Check widths: **1280×800 and 1440×900** always; also 1024×700 and 1920×1080.
- Settings: two columns, stacked when narrow. Box masonry: column count by width.

## Words and images
- English. Calm, plain, short. Buttons 1–2 words, verb first ("Save", "Undo", "Try again"). No hype words, no em dashes, no AI language anywhere.
- Headings 1–3 words. Toasts name the result: "Saved to Unsorted", "Moved to Reading".
- Numbers: tabular figures, plain ("Box 20").
- Icons: **Lucide** (ISC), 1.5px visual stroke at 20px, rounded caps. Site glyphs are original simple marks, never real brand logos.
- Images in the prototype are public domain / CC0 from Wikimedia Commons (`assets/SOURCES.md`); sample only.

## Prompts for another AI tool
- *Screen*: "Build a Rimba screen using `tokens/rimba-tokens.css`. Frameless window, solid soft-green sidebar (clamp(240px,20vw,320px), no blur) that overlays on hover, Figtree UI 14px, Instrument Serif only for the Shelf title and quotes, one moss accent meaning saved/active, Lucide icons, no scrollbars, light and dark both designed."
- *Component*: "Add a <component> to Rimba's sidebar following DESIGN.md: 12px inset, 16px icon slot, 12px gap, 40px rows, muted ink at rest, full ink on hover/focus, transform/opacity motion with --ease-out."

## Forbidden
- Title bars, top toolbars, bookmark bars, folder trees.
- Leaf/dapple/forest imagery; neon glows; black dark mode.
- Visible scrollbars in chrome; heavy outlined pills; white filled selected pills.
- More than one accent colour; colour-only meaning.
- AI features or wording in the UI.
- Copying Zen/Arc/Dia icons, logos or art.

## What CEF and X11 cannot do (phase 8)
1. See-through or blurred glass: overlay windows paint solid. Nearest: solid fill, sheen, 1 px edge.
2. Soft shadows outside a window. Nearest: a 1 px edge; shadows only inside a window (lifted rows, Box cards).
3. Anti-aliased rounded corners: a shape region is one bit per pixel; corners are stepped (16 px radius).
4. Dimming the page behind the command bar: needs a translucent window. No scrim.
5. One tilted card flying across the page into the sidebar: separate windows. Nearest: the flyer window (no tilt).
6. A lift for photos and links inside web pages: Rimba does not touch third-party pages.
7. A fade on whole windows (sidebar with reduced motion, toast): no per-window alpha without a compositor. The sidebar snaps; the toast's content rises.
8. Web page scrollbars: Chromium's overlay scrollbar feature flags are turned on (thin, no track, shown on hover or scroll); sites are not styled.

## Still missing / open
- Independent review of v3 not yet run (usage limit until 2026-11-27).
- Tab rows are 40px (desktop dense), not 44px; sidebar comes after page in DOM focus order (fix in real build).
- Reload icon slightly larger than back/forward (Lucide geometry); optional tweak.
- With 6 favorites at full width one tile sits alone on row 2; consider 3-per-row at that width.
- App icon / logo for Rimba not designed yet.

## References
- Liked: **Dia** (soft tinted sidebar, page as bright card), **Zen** (calm, URL pill, settings gear, favorites grid), **mymind** (calm mixed masonry for the Box).
- Avoided: Raindrop (structured admin feel), plain shadcn sidebar, themes harbor/trail/atelier.
- **Rimba Vault** (2026-11-30): Bitwarden's open-source browser extension (GPL-3, pinned in `justfile`) ships in the bundle with a fixed id. Its key button sits at the right end of the address pill (16 px `key-round`, `--ink-3`, hover `--ink` on `--well`) and opens its popup in a small frameless window tied to the shown page's tab. Windows an extension asks Chrome for become Rimba tabs; Bitwarden's first-run page is not opened.
- **Rimba Vault, Local** (2026-11-30): Settings → Rimba Vault → Where your vault is kept: Cloud (Bitwarden's servers) or Local (Vaultwarden 1.37.5, AGPL-3, shipped in the bundle, run by Rimba on 127.0.0.1 over HTTPS with its own certificate, which only Rimba trusts by its key pin; data in `~/.local/share/rimba/vault/`, private). Under Local: the server's state and Backup (Export backup… to a folder, last backup age; never or 30+ days with an account is shown in the close-dot red and toasted once a day at start). Switching keeps both vaults; a note says how to move logins.
