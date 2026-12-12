// Split view divider timing (heavy pages, as a video grid): during a fast divider drag each pane's
// page follows the divider closely, and both have their final size soon after the release.
// Prints the numbers; the checks are the bounds below.
// Usage: toolbox run -c rimba-dev env E2E_DISPLAY=:94 E2E_SIZE=1440x900 OUT=<dir> tools/e2e/run.sh g94-split-resize.mjs
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, mainWin, geometry, move, hoverEdge, named, bridge, TMP } from './lib.mjs';

const srv = serve(8194);
const data = mkdtempSync(join(TMP, 'rimba-g94-'));
const page = (n, c) => `http://localhost:8194/split-page.html?name=${n}&c=${c}&heavy=1`;
let win, g;
async function dragTab(id, x, y) {
  await hoverEdge(win, 300); await sleep(700);
  const r0 = await cdp('#sidebar', `(() => { const r = document.querySelector('.tabs [data-tab="${id}"]').getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
  const r = { x: g.x + r0[0], y: g.y + r0[1] };
  move(r.x, r.y); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 6; i++) { move(r.x + i * 4, r.y + i * 3); await sleep(35); }
  for (let i = 1; i <= 14; i++) { move(r.x + 24 + (x - r.x - 24) * i / 14, r.y + 18 + (y - r.y - 18) * i / 14); await sleep(40); }
  move(x + 1, y); await sleep(120); move(x, y); await sleep(400);
  sh('xdotool mouseup 1'); await sleep(2000);
}
const divider = () => sh(`xdotool search --onlyvisible --name "Rimba split divider" 2>/dev/null || true`).split('\n').filter(Boolean).map((id) => geometry(id)).find((d) => d.h > d.w);

const h = startRimba({ data, args: [page('a', 'd04040')] });
try {
  await until(async () => (await webPages()).length === 1, 'first page');
  await bridge('tab.open', { url: page('b', '40a040') }); await sleep(1500);
  win = mainWin(); sh(`xdotool windowmove ${win} 0 0 windowsize ${win} 1440 900`); await sleep(900); g = geometry(win);
  const t = await sidebarTabs();
  await bridge('tab.activate', { id: String(t[0].id) }); await sleep(1200);
  await dragTab(t[1].id, g.x + g.w - 300, g.y + g.h * 0.3);
  const d = divider();
  check('two heavy panes, a divider', !!d && (await webPages()).length === 2, JSON.stringify(d));
  const dy = d.y + d.h / 2;
  await cdp(page('a', 'd04040'), 'window.__rs = 0; addEventListener("resize", () => window.__rs++); 1');
  let worst = 0, total = 0, n = 0;
  const tStart = Date.now();
  for (let round = 0; round < 2; round++) {
    const x0 = divider().x + 3;
    move(x0, dy); await sleep(200); sh('xdotool mousedown 1'); await sleep(100);
    // 40 steps of 8 px right, 40 back, ~4 ms apart; the panes' widths sampled as it goes.
    for (let i = 1; i <= 80; i++) {
      const x = i <= 40 ? x0 + 8 * i : x0 + 320 - 8 * (i - 40);
      move(x, dy);
      if (i % 8 === 0) {
        const aw = await cdp(page('a', 'd04040'), 'innerWidth');
        const lag = Math.abs(aw - (x - g.x - 3));
        worst = Math.max(worst, lag); total += lag; n++;
      }
    }
    sh('xdotool mouseup 1');
    const t0 = Date.now();
    let settled = -1;
    for (let k = 0; k < 200; k++) {
      const dv = divider();
      const aw = await cdp(page('a', 'd04040'), 'innerWidth'), bw = await cdp(page('b', '40a040'), 'innerWidth');
      if (dv && Math.abs(aw - (dv.x - g.x)) <= 3 && Math.abs(aw + bw + 6 - g.w) <= 3) { settled = Date.now() - t0; break; }
      await sleep(10);
    }
    console.log(`# round ${round}: settled ${settled} ms after release`);
    check(`round ${round}: both panes at their final size within 300 ms of the release`, settled >= 0 && settled <= 300, `${settled} ms`);
    await sleep(800);
  }
  const rs = await cdp(page('a', 'd04040'), 'window.__rs');
  console.log(`# page a got ${rs} resizes for 160 pointer moves over ${Date.now() - tStart} ms`);
  console.log(`# during the drag: page a lagged the divider by ${Math.round(total / n)} px on average, ${worst} px at worst`);
  check('during a fast drag the page stays within 120 px of the divider on average', total / n <= 120, `${Math.round(total / n)} px`);
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
