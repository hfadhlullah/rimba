// Helpers for the checks of the off-screen (see-through) panels: where a panel really is when its
// window also holds a shadow margin, and the colours of the corner pixels.
import { sh, geometry } from './lib.mjs';

/** Shadow margin around a panel inside its window, in px (panel.rs `MARGIN`). */
export const MARGIN = 56;

/** The X depth of a window: 32 for a see-through (composited) panel window, 24 otherwise. */
export const depthOf = (win) => +/Depth: (\d+)/.exec(sh(`xwininfo -id ${win}`))[1];

/** The panel's own rectangle on screen: the window, less the shadow margin of a 32-bit window.
 *  The hint has no margin on its right edge (it is flush with the tab window). */
export function panelRect(win, kind = 'toast') {
  const g = geometry(win);
  if (depthOf(win) !== 32) return g;
  // The sidebar's margin reaches its tab window's edge on three sides: 8 px left, top and bottom, 56 on the right.
  if (kind === 'sidebar') return { x: g.x + 8, y: g.y + 8, w: g.w - 8 - MARGIN, h: g.h - 16 };
  const r = kind === 'hint' ? 0 : MARGIN;
  return { x: g.x + MARGIN, y: g.y + MARGIN, w: g.w - MARGIN - r, h: g.h - 2 * MARGIN };
}

/** A pixel of a screenshot file as [r, g, b]. */
export function pixelAt(path, x, y) {
  const hex = sh(`magick ${path} -crop 1x1+${x}+${y} +repage -format "%[hex:p{0,0}]" info:`).slice(0, 6);
  return [parseInt(hex.slice(0, 2), 16), parseInt(hex.slice(2, 4), 16), parseInt(hex.slice(4, 6), 16)];
}

/** All pixels of a w x h box of a screenshot file, as [r, g, b] rows (one ImageMagick call). */
export function box(path, x, y, w, h) {
  const txt = sh(`magick ${path} -crop ${w}x${h}+${x}+${y} +repage -depth 8 txt:- | tail -n +2`);
  return txt.split('\n').filter(Boolean).map((l) => {
    const m = /\((\d+),(\d+),(\d+)/.exec(l);
    return [+m[1], +m[2], +m[3]];
  });
}

/** A pixel of the flat page colour (#ff00ff), or that colour dimmed by a shadow falling on it:
 *  red and blue stay equal and high, green stays low. */
export const pageLike = ([r, g, b]) => Math.abs(r - b) <= 10 && r >= 200 && g <= 60;
/** Exactly the page colour. */
export const isPage = ([r, g, b]) => r === 255 && g === 0 && b === 255;
