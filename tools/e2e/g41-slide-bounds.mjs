// With the Rimba window away from the screen's left edge (x=400), the sidebar's reveal and hide
// never put any Rimba overlay window outside the tab window's rect, and once hidden no overlay is
// mapped outside it. Samples every overlay's X rect through both slides.
//   E2E_SIZE=1440x900 tools/e2e/run.sh g41-slide-bounds.mjs     (needs `just build`)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, move, cdp, mainWin, geometry, hoverEdge, until, startRimba, stopRimba, check, results, bridge, TMP } from './lib.mjs';

const data = mkdtempSync(join(TMP, 'rimba-g41-'));
const h = startRimba({ data });
const NAMES = ['sidebar', 'drop zone', 'command bar', 'toast', 'hint', 'flyer', 'Box', 'Settings'];

/** Every mapped Rimba overlay window: [name, x, y, w, h] in screen coordinates. */
function overlays() {
  const out = [];
  for (const n of NAMES) {
    for (const id of sh(`xdotool search --name "^Rimba ${n}$" 2>/dev/null || true`).split('\n').filter(Boolean)) {
      const info = sh(`xwininfo -id ${id} 2>&1 || true`);
      if (!/Map State: IsViewable/.test(info)) continue;
      const v = (k) => +new RegExp(`${k}:\\s+(-?\\d+)`).exec(info)[1];
      out.push([n, v('Absolute upper-left X'), v('Absolute upper-left Y'), v('Width'), v('Height')]);
    }
  }
  return out;
}
const outside = (g) => overlays().filter(([, x, y, w, hh]) => x < g.x || y < g.y || x + w > g.x + g.w || y + hh > g.y + g.h);

try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  const win = mainWin();
  sh(`xdotool windowsize ${win} 1000 700 windowmove ${win} 400 100`);
  await sleep(1200);
  const g = geometry(win);
  check('window is away from the left edge', g.x >= 300, JSON.stringify(g));
  let bad = [], samples = 0, sawSidebar = false;
  const sample = async (ms) => {
    const end = Date.now() + ms;
    while (Date.now() < end) {
      samples++;
      const o = overlays();
      if (o.some((r) => r[0] === 'sidebar')) sawSidebar = true;
      bad.push(...outside(g));
      await sleep(10);
    }
  };
  move(g.x + g.w / 2, g.y + g.h / 2); await sleep(900);
  check('hidden at the start: no overlay outside', outside(g).length === 0, JSON.stringify(outside(g)));
  // reveal (sampled during the slide)
  const reveal = hoverEdge(win, 300);
  await Promise.all([reveal, sample(1500)]);
  check('the sidebar window was mapped during the reveal', sawSidebar);
  check('reveal: no overlay outside the tab window', bad.length === 0, JSON.stringify(bad.slice(0, 3)));
  // other overlays: a toast and the drop zone
  await bridge('toast.show', { text: 'Saved' }).catch(() => {});
  await sleep(500);
  await sample(300);
  // hide (pointer leaves) sampled during the slide and after
  move(g.x + g.w / 2, g.y + g.h / 2);
  await sample(1800);
  check('hide: no overlay outside the tab window', bad.length === 0, `${samples} samples ${JSON.stringify(bad.slice(0, 3))}`);
  const left = overlays().filter((r) => r[0] === 'sidebar');
  check('after the hide the sidebar is unmapped', left.length === 0, JSON.stringify(left));
  // pointer far outside the app, left of it: nothing shows there
  move(g.x - 100, g.y + 300); await sleep(800);
  check('pointer left of the window: nothing mapped outside', outside(g).length === 0, JSON.stringify(outside(g)));
} catch (e) {
  check('g41 ran to the end', false, e.message);
} finally {
  await stopRimba(h);
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
