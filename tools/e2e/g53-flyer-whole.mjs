// A held, dragged tab shows whole and on top of everything (run 2, bug "the chip is cut off on its
// right side"): the flyer is an override-redirect window above the sidebar, the page and every
// other Rimba window, and its chip is not cut by the sidebar or by its own panel: the chip's
// background is the same at its left and right ends, and its right end is not the sidebar's colour.
// Usage: node g53-flyer-whole.mjs     (see run.sh)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, named, hoverEdge, until, startRimba, stopRimba, check, rootStack, shot, TMP } from './lib.mjs';
import { panelRect, pixelAt } from './panel-lib.mjs';

const data = mkdtempSync(join(TMP, 'rimba-g53-'));
let h;
try {
  h = startRimba({ data });
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 0 0 windowsize ${win} 1280 800`); await sleep(1200);
  const g = geometry(win);
  for (const t of ['Australia was once home to Quinkana', 'Aust two', 'Aust three']) { await bridge('tab.open', { url: `data:text/html,<title>${t}</title><body style="background:%23cfe">${t}` }); await sleep(800); }
  await hoverEdge(win, 300); await sleep(900); move(g.x + 150, g.y + 300); await sleep(400);
  const r = await cdp('#sidebar', `(() => { const r = document.querySelectorAll('.tabs [data-tab]')[1].getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
  const origin = (await cdp('#sidebar', 'window.__origin ?? 0')) || 0;
  const sx = g.x + 8 + origin + r[0], sy = g.y + 8 + r[1];
  move(sx, sy); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 6; i++) { move(sx + 4, sy + i * 8); await sleep(40); }
  // Carry it along the sidebar's right edge, where the old chip was cut, then onto the page.
  for (const [x, y] of [[sx + 60, sy + 60], [sx + 120, sy + 80], [g.x + 330, sy + 90], [g.x + 420, sy + 100]]) { move(x, y); await sleep(250);
    const fly = named('Rimba flyer');
    // (Before the tidy-panels run this skipped the points inside the sidebar, where the chip
    // was a part of the sidebar's own page and cut at its edge: the user's bug. The chip is the
    // flyer from the first move now, so every point is checked.)
    check(`the flyer is shown at ${Math.round(x - g.x)},${Math.round(y - g.y)}`, !!fly);
    if (!fly) continue;
    const fw = sh(`xwininfo -id ${fly}`);
    const rect = panelRect(fly, 'flyer');
    check('the flyer is not managed by the window manager (override-redirect)', /Override Redirect State: yes/.test(fw));
    const names = rootStack().map((w) => w.name).filter((n) => /^Rimba/.test(n));
    check('the flyer is above the sidebar and every other Rimba window', names.at(-1) === 'Rimba flyer', names.join(' < '));
    const png = join(data, `fly-${Math.round(x)}.png`); shot(png);
    const left = pixelAt(png, rect.x + 10, rect.y + 6).join(','), right = pixelAt(png, rect.x + rect.w - 10, rect.y + 6).join(',');
    const sideBg = pixelAt(png, g.x + 100, g.y + 600).join(',');
    check('the chip is whole: its background is the same at both ends, and not the sidebar\'s colour at the right', left === right && right !== sideBg, `left ${left} right ${right} sidebar ${sideBg}`);
  }
  sh('xdotool key Escape'); await sleep(300); sh('xdotool mouseup 1'); await sleep(600);
} catch (e) { check('run', false, String(e)); }
finally { if (h) await stopRimba(h); }
