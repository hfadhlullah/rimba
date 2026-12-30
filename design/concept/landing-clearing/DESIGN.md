# Clearing: Rimba's landing page

Kit: plain HTML and CSS with one small script. English. Works from any static host.

**In one line:** Rimba means jungle in Indonesian. The page starts as jungle and, as you scroll, clears until only a web page is left, which is what the browser does.

## Five principles
1. The real browser is the proof. Every picture of Rimba is a capture of the app, with sample pages.
2. Each section shows one thing working, and says it in one heading.
3. Green is the place: forest for the page, new leaf for the name and the main action, pale green for Rimba itself.
4. Few words. A heading says what happens, not how good it is.
5. Without the script, or with reduced motion, everything can still be read and downloaded.

## Colour (`tokens/tokens.css`)
| Token | Job |
|---|---|
| `--forest` | The page |
| `--forest-deep` | Footer, pressed and hover states, shadows |
| `--word`, `--word-press`, `--on-word` | The name, the main button, and text on it |
| `--ink`, `--ink-2`, `--line` | Text, quieter text and lines on forest |
| `--pale`, `--pale-ink`, `--pale-ink-2` | Rimba's own surface: download cards, the Box section |

Text keeps at least 4.5:1 contrast.

## Type
Instrument Serif for headings, the name and quotes; Figtree 400 and 700 for the rest. Both are Rimba's own fonts and are served with the page. Body 17 px, lead 20 px, h2 40 to 64 px, h1 40 to 60 px.

## Shape and components
- Controls: 12 px corners, 52 px high (44 px small), pressed at 97% size. Windows and shots: 12 px corners with one deep shadow. Download cards: 20 px corners.
- Buttons: filled for the visitor's own system, outlined for the other.
- Working Rimba window (`.rim`): real sizes, 1280 x 800, times `--u`. Its sidebar is a capture; page, drop edge, Shelf, Box and toast are live.

## Motion
One curve, `cubic-bezier(0.23, 1, 0.32, 1)`, 200 to 360 ms. The opening scene follows the scroll: `--p` leaves, `--q` sidebar, `--g` window. Nothing loops.

## Layout
Widest content 1360 px. Changes at 60rem and 40rem. Always check 1440 and 390 px wide.

## Pictures
Captures at twice their shown size, so they stay sharp; leaves at 2475 x 3025. Photos are public domain or CC0, listed in `SOURCES.md`.

## Not allowed
Drawn look-alikes of Rimba, "Coming soon", hype words, gradients on text, scenes that move by themselves, tracking or outside requests.

## References
Liked: Dia (the name fills the first screen, the real window in front, a story told by scrolling). Avoided: Zen Browser, Helium, mymind, Vivaldi, Ghostty.
