// A tab held and carried over the page: the flyer chip is the topmost of Rimba's windows
// (last in _NET_CLIENT_LIST_STACKING among them), above the sidebar and the Save zone, and a
// screenshot over the page shows the chip.
//   E2E_SIZE=1280x800 OUT=<dir> tools/e2e/run.sh g44-flyer-stack.mjs     (needs `just build`)
import { mkdtempSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, named, hoverEdge, rootStack, until, startRimba, stopRimba, check, results, TMP, ROOT } from './lib.mjs';

const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/shots');
mkdirSync(join(OUT, 'app'), { recursive: true });
const data = mkdtempSync(join(TMP, 'rimba-g44-'));
const h = startRimba({ data });
// The stacking order of the top-level windows, the unmanaged panels (sidebar, zone, flyer) included.
const rimbaNames = () => rootStack().map((w) => w.name).filter((n) => /^Rimba|^Aust/.test(n));
try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 0 0 windowsize ${win} 1280 800`);
  await sleep(1200);
  const g = geometry(win);
  for (const t of ['Aust one', 'Aust two', 'Aust three']) { await bridge('tab.open', { url: `data:text/html,<title>${t}</title><body style="background:%23cfe">${t}` }); await sleep(800); }
  await hoverEdge(win, 300); await sleep(700); move(g.x + 150, g.y + 300); await sleep(400);
  const r = await cdp('#sidebar', `(() => { const r = document.querySelectorAll('.tabs [data-tab]')[1].getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
  const sx = g.x + 8 + r[0], sy = g.y + 8 + r[1];
  move(sx, sy); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 6; i++) { move(sx + 4, sy + i * 8); await sleep(40); }
  for (let i = 1; i <= 16; i++) { move(sx + i * 40, sy + 48 + i * 6); await sleep(40); }
  const px = g.x + g.w - 69, py = g.y + g.h / 2;
  move(px, py); await sleep(150); move(px + 1, py); await sleep(800);
  const fly = named('Rimba flyer');
  check('the flyer window is shown while the tab is carried over the page', !!fly);
  const names = rimbaNames();
  check('the flyer is last (topmost) among Rimba windows in the stacking order', names.at(-1) === 'Rimba flyer', names.join(' < '));
  // The Save zone mapped after the flyer (or the sidebar re-placed): raise again, still topmost
  await bridge('drop.hide').catch(() => {});
  move(px - 40, py + 20); await sleep(400); move(px, py); await sleep(500);
  const names2 = rimbaNames();
  check('still topmost after the Save zone and the sidebar were placed again', names2.at(-1) === 'Rimba flyer', names2.join(' < '));
  sh(`magick import -window root -crop ${g.w}x${g.h}+${g.x}+${g.y} +repage ${join(OUT, 'app', 'tab-out-flyer.png')}`);
  sh('xdotool key Escape'); await sleep(300); sh('xdotool mouseup 1'); await sleep(600);
} catch (e) {
  check('g44 ran to the end', false, e.message);
} finally {
  await stopRimba(h);
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
