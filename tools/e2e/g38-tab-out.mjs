// G-08 / plan gap D2: a tab dragged out of the sidebar. The held tab follows the pointer out over
// the page, carried by the flyer window; the right-edge Save zone appears and glows when near;
// released on the zone the tab's page is saved and thrown into the Shelf; released anywhere else it
// flies back and nothing is saved. Writes a screenshot pair (prototype left, app right) of the
// out-of-sidebar state to $OUT (default target/e2e-tmp/g38).
// Usage: node g38-tab-out.mjs   (see run.sh; needs `just build`)
import { mkdtempSync, mkdirSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { sleep, sh, cdp, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, mainWin, geometry, move, hoverEdge, bridge, named, dbRows, TMP, ROOT } from './lib.mjs';
import { panelRect } from './panel-lib.mjs';

const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/g38');
mkdirSync(OUT, { recursive: true });
const srv = serve(8138);
const data = mkdtempSync(join(TMP, 'rimba-g38-'));
const h = startRimba({ data, args: ['http://localhost:8138/demo.html'] });
const geo = (w) => (w ? panelRect(w) : null);
const boxCount = () => dbRows(data, "SELECT COUNT(*) FROM box_items")[0][0];
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  for (const n of ['b', 'c', 'd']) { await bridge('tab.open', { url: `http://localhost:8138/demo.html?name=${n}` }); await sleep(700); }
  await until(async () => (await sidebarTabs()).length === 4, 'four tabs');
  await sleep(1500);
  const win = mainWin(); let g = geometry(win);
  sh(`xdotool windowmove ${win} 0 0 windowsize ${win} 1280 800`); await sleep(900); g = geometry(win);
  const idsBefore = (await sidebarTabs()).map((t) => t.id);
  await hoverEdge(win, 300); await sleep(800);
  const row = await cdp('#sidebar', `(() => { const r = document.querySelectorAll('.tabs [data-tab]')[1].getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
  const rx = g.x + row[0], ry = g.y + row[1];
  const countBefore = boxCount();

  // ---- drag out and carry it over the page toward the zone
  move(rx, ry); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 8; i++) { move(rx + i * 4, ry + i * 6); await sleep(40); }
  for (let i = 1; i <= 8; i++) { move(rx + 32 + i * 60, ry + 48 + i * 10); await sleep(45); }
  await sleep(500);
  const f1 = named('Rimba flyer'); const fg1 = geo(f1);
  move(g.x + 700, g.y + 450); await sleep(300);
  const f2 = named('Rimba flyer'); const fg2 = geo(f2);
  check('the flyer window is visible while the tab is carried over the page', !!f1 && !!f2);
  check('the flyer follows the pointer (two geometry samples differ)', !!fg1 && !!fg2 && (fg1.x !== fg2.x || fg1.y !== fg2.y), JSON.stringify([fg1, fg2]));
  check('the flyer sits left of the pointer and is a tab chip (240 x 40)', !!fg2 && fg2.w === 240 && fg2.h === 40 && fg2.x + fg2.w <= g.x + 700, JSON.stringify(fg2));
  const zone = named('Rimba drop zone'); const zg = geo(zone);
  check('the Save zone is shown', !!zone);
  check('the zone is 120 wide, 8 px in from the right edge', !!zg && zg.w === 120 && zg.x + zg.w === g.x + g.w - 8, JSON.stringify(zg));
  check('the sidebar stays open while its drag is out', !!named('Rimba sidebar'));
  const near = async () => +(await cdp('#dropzone', "getComputedStyle(document.querySelector('.drop')).getPropertyValue('--near')"));
  const nFar = await near();
  for (let i = 1; i <= 10; i++) { move(g.x + 700 + (g.w - 700 - 70) * i / 10, g.y + 450 - 20 * i / 10); await sleep(45); }
  await sleep(500);
  const nNear = await near();
  const over = await cdp('#dropzone', "document.querySelector('.drop').classList.contains('is-over')");
  check('the zone glows as the tab nears it (--near rises) and washes when over it', nNear > 0.9 && nFar < nNear && over, `far ${nFar}, near ${nNear}, over ${over}`);
  // the pair: the out-of-sidebar state
  const shotOut = join(OUT, 'tab-out-light-1280.png');
  g = geometry(win);
  sh(`magick import -window root -crop ${g.w}x${g.h}+${g.x}+${g.y} +repage ${shotOut}`);
  execFileSync('magick', [join(ROOT, '.preview/konsep/canopy/review/state-tab-out-save-1280-light.png'), shotOut, '-background', '#333', '-gravity', 'north', '+append', join(OUT, 'pair-tab-out-light-1280.png')]);

  // ---- release on the zone: saved, thrown into the Shelf
  const flightX = [];
  sh('xdotool mouseup 1');
  for (let i = 0; i < 14; i++) { await sleep(60); const f = named('Rimba flyer'); if (f) flightX.push(geometry(f).x); }
  await sleep(1500);
  const rows = dbRows(data, "SELECT kind, url FROM box_items ORDER BY id DESC LIMIT 1");
  check('released on the zone: the tab\'s page is saved (Box +1)', boxCount() === countBefore + 1 && /demo\.html\?name=/.test(rows[0]?.[1] || ''), JSON.stringify(rows));
  const moving = flightX.filter((x, i) => i > 0 && x < flightX[i - 1]).length;
  check('the save flies toward the Shelf (the flyer moves left over three or more samples)', moving >= 3, flightX.join(','));
  check('the zone is gone after the catch', !named('Rimba drop zone'));
  check('the tab list is unchanged by the save', JSON.stringify((await sidebarTabs()).map((t) => t.id)) === JSON.stringify(idsBefore));
  check('the sidebar closes again once the landing is done (pointer away)', await (async () => { for (let i = 0; i < 20; i++) { if (!named('Rimba sidebar')) return true; await sleep(300); } return false; })());

  // ---- released elsewhere over the page: it flies back, nothing saved
  await hoverEdge(win, 300); await sleep(800);
  const countMid = boxCount();
  move(rx, ry); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 8; i++) { move(rx + i * 4, ry + i * 6); await sleep(40); }
  for (let i = 1; i <= 10; i++) { move(rx + 32 + i * 40, ry + 300); await sleep(45); }
  await sleep(300);
  check('the flyer is shown for the second drag', !!named('Rimba flyer'));
  sh('xdotool mouseup 1'); await sleep(900);
  check('released elsewhere: nothing is saved', boxCount() === countMid);
  check('released elsewhere: the flyer is gone and the order is unchanged', !named('Rimba flyer') && JSON.stringify((await sidebarTabs()).map((t) => t.id)) === JSON.stringify(idsBefore));
  check('released elsewhere: the zone is gone', !named('Rimba drop zone'));
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
