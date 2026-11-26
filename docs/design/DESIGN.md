# Rimba design guide (Canopy, approved 2026-11-24)

Binding UI reference: `.preview/konsep/canopy/index.html` (+ `css/canopy.css`, `js/canopy.js`).
Tokens: `tokens/rimba-tokens.css` (extracted from the prototype; light, dark, `data-theme` overrides).
Everything inside the prototype window is sample data; none of it ships.

## The brand on one page

Rimba is a calm Linux browser where **the page is everything** and **the Box is a shelf at your hand**.
Soft green chrome that disappears when you browse, a Shelf of your last saves under your tabs,
and a right edge you can throw anything into. Light and dark are both first-class.

### Five principles
1. **Content first.** No title bar, no top toolbar. Chrome appears only on demand (hover left edge, Ctrl+S, Ctrl+T).
2. **One accent with one job.** Moss green means *saved / thrown / active*. Nothing else is coloured, except site glyphs.
3. **Quiet until touched.** Controls rest at muted ink; hover and focus bring them to full ink. No visible scrollbars; soft fade masks hint at more.
4. **Motion explains where things went.** Lift on drag, throw arc into the Shelf, catch bounce. Transform and opacity only; reduced motion = fades.
5. **Both modes designed.** Light = pale sage; dark = soft deep green (never black). Same tokens, separate values.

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
- Radii: window 10, sidebar 0 (flush), control 10, card 12, thumb 8, pill 999.
- Sidebar: solid soft-green surface (`--sidebar-solid`), no blur or see-through, flush to the window's left edge with a 1px inner edge line. Decided 2026-11-24 after the test build: CEF overlay views paint opaque, so the earlier floating glass panel (8px inset, 16px radius, blur) is dropped for good.
- Shadows are green-tinted, never black. Lifted items use `--lift-shadow`.
- No leaf/dapple imagery (removed at the user's request in v2). Soft green only.
- No visible scrollbars anywhere in chrome; top/bottom fade masks only when content overflows.

## Components (exact)
- **Sidebar**: width `clamp(240px, 20vw, 320px)`. Hidden by default with no visible edge mark; hover the left edge to slide it over the page (a faint edge line appears only while dragging a Box card, as a drop target) (`--t-reveal` 320ms in, 240ms out; the slide must start moving within 100 ms of the pointer reaching the edge). Ctrl+S pins it (page pushed by sidebar + 24px gutter).
- **Top row**: back, forward, reload (becomes Stop while loading) on the left; window controls (minimise ˅, maximise ˄, close ×) on the right. Empty area = window drag; double-click = maximise.
- **Address row**: lock + host (bold) + path (muted); click to edit; Enter goes, Esc cancels.
- **Favorites grid**: `repeat(auto-fill, minmax(48px, 1fr))`, square tiles, glass, site glyph only, tooltip = name. Max 2 rows, then a `+N` tile. A favorite is its own tab (essentials model): clicking shows its page with **no tab row**; active tile = moss tint + ring; loaded-in-background dot; Ctrl+W unloads. Hover × in the corner (inert while hidden), Undo toast. Drag a tab onto the grid to add (with no favorites yet, a single slot appears for the length of the drag). A tile without an icon shows the first letter of the host on a `--g-*` glyph colour, the same colour for the same host.
- **Tab row**: 40px tall; 12px inset · 16px icon slot · 12px gap · title (ellipsis) · 28px close · 6px inset. On hover the six-dot grip replaces the icon in the same slot. Active = `--chip` + small shadow. Reorder by drag (slot opens, neighbours slide) or Alt+Shift+↑/↓.
- **Shelf**: last 6 saves, 3-up thumbnails (2-up when narrow). Header "Shelf ˅" (toggle) + "Box 20 ›" (opens Box). Collapsed = a slim grip line in the footer; hovering pulls the Shelf up as a glass peek (title kept); click pins open. Throw landing while collapsed = grip pulse.
- **Footer**: only the settings gear (Lucide `settings`), bottom-left.
- **Right-edge Save**: hover a photo/link → quiet "Save" tab (click saves it, or the page), level with the pointer. It is a small overlay window of its own, so it is a plain solid rectangle flush with the right edge (no blur, no rounded float) that never takes the keyboard. Any drag (image, link, text, tab out over page, desktop file, Box card) → glass drop zone (max 360px tall, centred), opens more as the pointer nears, moss wash only when over.
- **Command bar** (Ctrl+T new tab / Ctrl+L this tab, prefilled and selected): centred panel, 640px wide (less in a narrow window), 14% from the top; 52px field row with an Esc hint, 44px result rows, group labels in `--ink-2`, the selected row a `--chip` with `--sh-small`. Groups in order: "Go to …" (when the text is an address), Tabs (6 empty, 4 typing; the current one marked "This tab"), History (only while typing, 6), Actions (Reopen closed tab, Pin or Unpin sidebar, Find in page, Zoom in, Zoom out, Reset zoom; filtered by the text); "Search the web for …" always last when the text is not an address. Favorites: a row of 52px tiles when empty (before Tabs, which drops to 3 rows with it) and matching rows while typing (toggle in Settings, phase 6). Box (between Tabs and History): the newest saves while the field is empty, up to 4 whose title, text, host or collection match while typing; Enter opens one the way the Box does. Actions also has Open the Box (Ctrl+B) and Save this page (Ctrl+D), found by typing. **The empty bar must fit at 800 px tall without scrolling** (the window is capped at 60% of the tab window), so with saves it lists 2 tabs, 1 save and 1 action next to the tile row, and 3 tabs, 2 saves and 1 action without it; with no saves it is as before. Arrows, Tab, Enter, Esc. **Solid panel, no scrim:** the overlay window paints solid (as the sidebar does), so the panel is `--glass-strong` filling its window with a hairline and top highlight inside the edge; the page behind is not dimmed.
- **Box**: a trusted overlay window laid over the shown tab (Ctrl+B or "Box 20 ›"; Esc, Ctrl+W or Ctrl+B leave it), outside the tab list, the session and the taskbar; it closes when another tab is shown. A solid `--box-bg` page. One quiet header row of category text-tabs (All · Unsorted · collections) with muted counts; selected = full ink + short moss underline; search icon right. Masonry cards (photo, quote, link, note, file). Hover × removes (masonry closes the gap, Undo). M / right-click = Move to collection. Drag a card to a collection, or to the sidebar's tab list to open it as a tab (a picture or a quote opens the page it came from). Click or Enter opens a card: a link or page as a tab, a picture or a quote large in the Box, a file with the system's app. The header stays at the top while the cards scroll under it, so a card can always be dropped on a category. Card widths: column count by width (2 to 5, 220px minimum), 16px gaps; quotes Instrument Serif 22; "+ New" adds a collection, a double-click or right-click on a collection tab renames or deletes it (Undo).
- **Settings** (Ctrl+, / gear / command bar): opens as a page. Sections: Appearance (theme System/Light/Dark, sidebar reveal delay, start pinned, Shelf collapsed), Ad blocking (on/off, blocked today, filter lists, site exceptions), Search & Box (engine, new throws go to, Shelf size, Favorites in command bar, import bookmarks), Privacy (clear data with a confirm naming what is deleted, extensions incl. Bitwarden, shortcuts list).
  **Shipped in phase 6:** a trusted overlay window like the Box (route `#settings`, Ctrl+, / the sidebar gear / "Open settings"; Esc, Ctrl+W or Ctrl+, leave; closes when another tab is shown; never in the tab list, session or taskbar). A solid `--box-bg` page, title "Settings" in Instrument Serif (44), sections as small headings with a Lucide icon over one `--chip` card of hairline-separated rows; two columns from 900 px, one below. Appearance: theme System / Light / Dark (a segmented control; no accent choice, moss keeps its one job); Ad blocking: a switch and the list of sites where it is off (add field, remove x, the current site as a one-click add); Search & Box: engine as a segmented list (DuckDuckGo, Google, Brave Search, Startpage), "Import bookmarks" rows per browser with counts per profile and a result line, and the Favorites-in-the-command-bar switch; Privacy: history, cookies, cache, each an inline confirm that names what is deleted. **Cut for now:** sidebar reveal delay, start pinned, Shelf collapsed and size, where new throws go, blocked today, filter lists, extensions and Bitwarden, the shortcuts list. The theme is painted into each Rimba page as the scheme handler serves it (no flash) and sent to every view as `settings.changed`.
- **Toast**: bottom centre, `--toast-bg`, one line + Undo; 6s (3s when there is nothing to undo). **Solid window, no blur and no pill:** it is an overlay window of its own (380px, 32px above the bottom of the tab window) that paints solid, so it is a plain `--toast-bg` rectangle, and only its text and Undo rise and fade in (400ms); it never takes the keyboard from the page.
- Every control: default, hover, focus-visible, active (scale .97), disabled, loading, error, success.

## Motion
- Curves: `--ease-out` cubic-bezier(.23,1,.32,1) for enter/exit and hover; `--ease-move` (.77,0,.175,1) for things travelling.
- Durations: hover 140ms, press 120ms, theme 200ms, zone 220ms, reveal 320/240ms, throw arc 640ms, toast 400ms.
- Drag: lift (scale ~1.04, green shadow, velocity tilt ±6°, slight follow lag); source dims.
- Throw: release → catch in the zone (squash + ring pulse) → the saved item lands in the Shelf (scale-in with a moss ring that fades), or the grip pulses when the Shelf is collapsed. **The curved flight across the page is not built** (phase 5): the page, the drop zone and the sidebar are separate windows, so one element cannot travel through them; the catch and the landing say where it went. The `--t-arc` and `--ease-arc-*` tokens stay for a later look.
- Only transform and opacity animate; heights snap. Keyboard actions do not animate. `prefers-reduced-motion`: fades only.
- Nothing repeats except progress spinners.

## Layout
- Window: frameless; content edge to edge; sidebar overlays (hover) or pushes (pinned).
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

## Still missing / open
- Independent review of v3 not yet run (usage limit until 2026-11-27).
- Tab rows are 40px (desktop dense), not 44px; sidebar comes after page in DOM focus order (fix in real build).
- Reload icon slightly larger than back/forward (Lucide geometry); optional tweak.
- With 6 favorites at full width one tile sits alone on row 2; consider 3-per-row at that width.
- App icon / logo for Rimba not designed yet.

## References
- Liked: **Dia** (soft tinted sidebar, page as bright card), **Zen** (calm, URL pill, settings gear, favorites grid), **mymind** (calm mixed masonry for the Box).
- Avoided: Raindrop (structured admin feel), plain shadcn sidebar, themes harbor/trail/atelier.
