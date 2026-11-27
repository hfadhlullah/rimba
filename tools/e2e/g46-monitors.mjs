// Two monitors (Xvfb 3840x1080 split into A 0..1919 and B 1920..3839 with xrandr --setmonitor):
// Rimba on B, ten tab switches; the window's root x stays >= 1920 and does not change. Since
// phase 10 there is one window for every tab (a switch changes a child window): it must also be the
// same window, with the same rectangle, through every switch.
//   E2E_SIZE=3840x1080 tools/e2e/run.sh g46-monitors.mjs     (needs `just build`)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, bridge, mainWin, geometry, until, startRimba, stopRimba, check, results, TMP } from './lib.mjs';

try { sh('xrandr --setmonitor A 1920/508x1080/286+0+0 default; xrandr --setmonitor B 1920/508x1080/286+1920+0 none'); } catch { console.log('no xrandr in the toolbox: one 3840x1080 screen, no RandR monitors (the x >= 1920 check still holds)'); }
const data = mkdtempSync(join(TMP, 'rimba-g46-'));
const h = startRimba({ data });
const xs = new Set();
try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 2200 100 windowsize ${win} 1100 700`);
  await sleep(1200);
  for (const t of ['One', 'Two', 'Three']) { await bridge('tab.open', { url: `data:text/html,<title>${t}</title><body>${t}` }); await sleep(900); }
  const ids = (await cdp('#sidebar', `[...document.querySelectorAll('.tabs [data-tab]')].map((e) => e.dataset.tab)`)) || [];
  check('tabs found', ids.length >= 3, JSON.stringify(ids));
  const visible = () => sh('xdotool search --onlyvisible --name .').split('\n').filter(Boolean)
    .filter((id) => !/^Rimba (command bar|sidebar|drop zone|toast|hint|Box|Settings|flyer)$/.test(sh(`xdotool getwindowname ${id} 2>/dev/null || true`)))
    .map((id) => ({ id, ...geometry(id) })).filter((g) => g.w > 400 && g.h > 300);
  let bad = 0, samples = 0;
  const ws = new Set();
  for (let i = 0; i < 10; i++) {
    await bridge('tab.activate', { id: ids[i % ids.length] });
    for (let k = 0; k < 8; k++) {
      for (const g of visible()) { samples++; xs.add(g.x); ws.add(`${g.id} ${g.x},${g.y} ${g.w}x${g.h}`); if (g.x < 1920) bad++; }
      await sleep(60);
    }
    await sleep(300);
  }
  check('every sample of a tab window had root x >= 1920 across 10 switches', bad === 0 && samples > 20, `${samples} samples, ${bad} on monitor A, x values ${[...xs].join(',')}`);
  check('the x never changed', xs.size === 1, [...xs].join(','));
  check('one window, the same rectangle, through every switch (phase 10)', ws.size === 1, [...ws].join(' | '));
} catch (e) {
  check('g46 ran to the end', false, e.message);
} finally {
  await stopRimba(h);
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
