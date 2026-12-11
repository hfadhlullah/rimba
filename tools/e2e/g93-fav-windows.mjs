// A favorite with two windows (kaizen run 2026-12-11-tab-tearout-split, review): a favorite's
// page is one page; shown in one window, then opened from the other window's grid, it shows in
// the window you are in, and the window it left still shows a page of its own.
// Usage: toolbox run -c rimba-dev env E2E_DISPLAY=:94 E2E_SIZE=1440x900 OUT=<dir> tools/e2e/run.sh g93-fav-windows.mjs
import { mkdtempSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, check, startRimba, stopRimba, until, serve, webPages, geometry, bridge, named, treeOf, dbRows, TMP, ROOT } from './lib.mjs';

const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/g93');
mkdirSync(OUT, { recursive: true });
const srv = serve(8193);
const data = mkdtempSync(join(TMP, 'rimba-g93-'));
const COL = { a: 'd04040', c: '4060d0', d: 'd0b040' };
const page = (n) => `http://localhost:8193/split-page.html?name=${n}&c=${COL[n]}`;
const OVERLAY = /^Rimba (command bar|sidebar|drop zone|toast|hint|Box|Settings|flyer|menu|split .*|card corner|window corner|active pane)$/;
function mainWins() {
  const out = [];
  for (const id of sh('xdotool search --onlyvisible --name . 2>/dev/null || true').split('\n').filter(Boolean)) {
    if (OVERLAY.test(sh(`xdotool getwindowname ${id} 2>/dev/null || true`))) continue;
    const g = geometry(id);
    if (g.w > 400 && g.h > 300 && treeOf(id).viewable && /rimba/i.test(sh(`xprop -id ${id} WM_CLASS 2>/dev/null || true`))) out.push(+id);
  }
  return [...new Set(out)].sort((a, b) => a - b);
}
const activate = async (id) => { sh(`xdotool windowactivate --sync ${id} 2>/dev/null || xdotool windowactivate ${id}`); await sleep(800); };
const pixel = (x, y) => sh(`magick import -window root -crop 1x1+${x}+${y} -depth 8 txt:- | tail -1`);
const is = (px, hex) => new RegExp(hex, 'i').test(px.replace(/\s/g, ''));
const pageSpot = (w) => { const g = geometry(w); return [g.x + Math.round(g.w * 0.75), g.y + Math.round(g.h * 0.75)]; };

let h = startRimba({ data, args: [page('a')] });
try {
  await until(async () => (await webPages()).length === 1, 'first page');
  await bridge('tab.open', { url: page('d') }); await sleep(1500);
  await bridge('fav.add'); await sleep(1200);
  const fav = dbRows(data, 'SELECT id FROM favorites')[0]?.[0];
  check('d is a favorite', !!fav, String(fav));
  const [w0] = mainWins();
  sh(`xdotool windowmove ${w0} 20 20 windowsize ${w0} 800 640`); await sleep(800);
  await bridge('fav.open', { id: String(fav) }); await sleep(1200);
  check('the favorite shows in the first window', is(pixel(...pageSpot(w0)), 'D0B040'), pixel(...pageSpot(w0)));

  await bridge('window.new'); await sleep(1800);
  const w1 = mainWins().find((w) => w !== w0);
  sh(`xdotool windowmove ${w1} 620 200 windowsize ${w1} 800 640`); await sleep(800);
  await activate(w1);
  if (named('Rimba command bar')) { sh('xdotool key Escape'); await sleep(400); }
  await bridge('tab.open', { url: page('c') }); await sleep(1500);
  check('the second window shows c', is(pixel(...pageSpot(w1)), '4060D0'), pixel(...pageSpot(w1)));

  await bridge('fav.open', { id: String(fav) }); await sleep(1500);
  sh(`magick import -window root ${join(OUT, 'fav-in-second-window.png')}`);
  check('opened from the second window, the favorite shows there', is(pixel(...pageSpot(w1)), 'D0B040'), pixel(...pageSpot(w1)));
  check('the same page, not a second copy', (await webPages()).filter((p) => p.url.includes('name=d')).length === 1);
  await activate(w0);
  await sleep(800);
  const [x0, y0] = [geometry(w0).x + 300, geometry(w0).y + 300];
  check('the first window shows a page of its own (a), not the favorite', is(pixel(x0, y0), 'D04040'), pixel(x0, y0));
  await activate(w1);
  check('back in the second window, the favorite is still there', is(pixel(...pageSpot(w1)), 'D0B040'), pixel(...pageSpot(w1)));
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
