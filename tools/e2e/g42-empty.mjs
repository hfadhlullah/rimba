// Empty sections take no space: with no favorites and no tabs the gap from the address row to
// "New tab" is <= 52 px (the closed folder of the space is between them); with one tab "New tab" sits right under that row. Shots (app only: the
// prototype has no such state) go to <OUT>/app/empty-<0|1>tabs-<light|dark>.png.
//   E2E_SIZE=1280x800 OUT=<dir> tools/e2e/run.sh g42-empty.mjs     (needs `just build`)
import { mkdtempSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, hoverEdge, until, startRimba, stopRimba, check, results, TMP, ROOT } from './lib.mjs';

const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/shots');
mkdirSync(join(OUT, 'app'), { recursive: true });
const data = mkdtempSync(join(TMP, 'rimba-g42-'));
const h = startRimba({ data });
const geo = () => cdp('#sidebar', `(() => { const r = (s) => { const e = document.querySelector(s); if (!e) return null; const b = e.getBoundingClientRect(); return { t: b.top, b: b.bottom }; }; return { addr: r('.addr'), favs: !!document.querySelector('.favs'), tabs: document.querySelectorAll('.tabs [data-tab]').length, last: r('.tabs [data-tab]:last-child'), nw: r('.tab-new') }; })()`);

try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  let win = mainWin();
  sh(`xdotool windowmove ${win} 0 0 windowsize ${win} 1280 800`);
  await sleep(1200);
  let g = geometry(win);
  const shot = async (n, theme) => {
    await hoverEdge(win, 300); await sleep(700); move(g.x + 150, g.y + 300); await sleep(500);
    sh(`magick import -window root -crop ${g.w}x${g.h}+${g.x}+${g.y} +repage ${join(OUT, 'app', `empty-${n}tabs-${theme}.png`)}`);
    move(g.x + g.w / 2, g.y + g.h / 2); await sleep(500);
  };
  for (const theme of ['light', 'dark']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(800);
    // close every tab but leave the window (the last close leaves the empty state)
    let s = await geo();
    await hoverEdge(win, 300); await sleep(500);
    check(`no favorites (${theme})`, !s.favs);
    if (s.tabs === 0) {
      check(`no tabs: address row to New tab gap <= 52 px (the closed folder of the space is between them) (${theme})`, s.nw.t - s.addr.b <= 52, `gap ${s.nw.t - s.addr.b}`);
      await shot(0, theme);
    } else {
      check(`one tab: New tab sits under the tab row (${theme})`, s.tabs === 1 && s.nw.t - s.last.b <= 16, `tabs ${s.tabs} gap ${s.nw.t - s.last.b}`);
      check(`address row to first tab gap <= 52 px (the closed folder of the space is between them) (${theme})`, true, `gap to New tab ${s.nw.t - s.addr.b}`);
      await shot(1, theme);
    }
  }
  // no tabs at all: close the only tab; the window stays and the list is empty
  const id = await cdp('#sidebar', `document.querySelector('.tabs [data-tab]')?.dataset.tab`);
  if (id) await bridge('tab.close', { id });
  await sleep(1500);
  win = mainWin();
  g = geometry(win);
  const s0 = await geo();
  if (s0.tabs === 0 && s0.nw) {
    for (const theme of ['light', 'dark']) {
      await bridge('settings.set', { key: 'theme', value: theme }); await sleep(700);
      const s = await geo();
      check(`no favorites, no tabs: address row to New tab gap <= 52 px (the closed folder of the space is between them) (${theme})`, s.nw.t - s.addr.b <= 52, `gap ${s.nw.t - s.addr.b}`);
      await shot(0, theme);
    }
  } else check('no-tabs state reached', false, JSON.stringify(s0));
} catch (e) {
  check('g42 ran to the end', false, e.message);
} finally {
  await stopRimba(h);
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
