// A tab dropped on the edge of a favorite's page: the favorite stays a favorite, and a new tab of
// its page splits with the dropped tab (a favorite is not in the tab list, so it cannot be a pane).
// Usage: toolbox run -c rimba-dev env E2E_DISPLAY=:94 E2E_SIZE=1440x900 OUT=<dir> tools/e2e/run.sh g97-split-fav.mjs
import { mkdtempSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, mainWin, geometry, move, hoverEdge, bridge, named, dbRows, TMP, ROOT } from './lib.mjs';

const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/g97');
mkdirSync(OUT, { recursive: true });
const [W, H] = (process.env.E2E_SIZE || '1440x900').split('x').map(Number);
const srv = serve(8197);
const data = mkdtempSync(join(TMP, 'rimba-g97-'));
const COL = { a: 'd04040', b: '40a040' };
const page = (n) => `http://localhost:8197/split-page.html?name=${n}&c=${COL[n]}`;
const px = (x, y) => sh(`magick import -window root -crop 1x1+${Math.round(x)}+${Math.round(y)} -depth 8 txt:- | tail -1`).match(/#([0-9A-F]{6})/i)?.[1].toLowerCase() || '';
const near = (hex, n) => { const a = parseInt(hex, 16), b = parseInt(COL[n], 16); return [16, 8, 0].every((s) => Math.abs(((a >> s) & 255) - ((b >> s) & 255)) < 24); };
const whoAt = (x, y) => { const c = px(x, y); return Object.keys(COL).find((n) => near(c, n)) || c; };
const groups = () => cdp('#sidebar', `Array.from(document.querySelectorAll('.tabs .combo [data-tab]')).map(e => +e.dataset.tab)`);
const shot = (name) => { const g = geometry(mainWin()); sh(`magick import -window root -crop ${g.w}x${g.h}+${g.x}+${g.y} +repage ${join(OUT, name)}`); };
const favCount = () => dbRows(data, 'SELECT COUNT(*) FROM favorites')[0][0];

let win, g;
async function dragRow(id, x, y) {
  await hoverEdge(win, 300); await sleep(700);
  const r0 = await cdp('#sidebar', `(() => { const r = document.querySelector('.tabs [data-tab="${id}"]').getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
  const r = { x: g.x + r0[0], y: g.y + r0[1] };
  move(r.x, r.y); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 6; i++) { move(r.x + i * 4, r.y + i * 3); await sleep(35); }
  for (let i = 1; i <= 14; i++) { move(r.x + 24 + (x - r.x - 24) * i / 14, r.y + 18 + (y - r.y - 18) * i / 14); await sleep(40); }
  move(x + 1, y); await sleep(120); move(x, y); await sleep(400);
  const outline = !!named('Rimba split outline');
  sh('xdotool mouseup 1'); await sleep(1800);
  move(g.x + g.w / 2, g.y + 20); await sleep(500);
  return outline;
}

const h = startRimba({ data, args: [page('a')] });
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'first page');
  await bridge('settings.set', { key: 'theme', value: 'light' }); await sleep(500);
  await bridge('fav.add'); await sleep(1200); // page a is now a favorite, and shown
  await bridge('tab.open', { url: page('b') }); await sleep(1200);
  await until(async () => (await sidebarTabs()).length === 1, 'tab b');
  const bId = (await sidebarTabs())[0].id;
  const favId = await cdp('#sidebar', `+document.querySelector('[data-fav]').dataset.fav`);
  await bridge('fav.open', { id: String(favId) }); await sleep(1500);
  win = mainWin();
  sh(`xdotool windowmove ${win} 0 0 windowsize ${win} ${W} ${H}`); await sleep(900); g = geometry(win);
  const mid = g.y + g.h * 0.3;
  check('setup: the favorite (a) fills the window, b is the one tab', whoAt(g.x + g.w * 0.75, mid) === 'a' && favCount() === 1, `${px(g.x + g.w * 0.75, mid)} favs ${favCount()}`);
  const saw = await dragRow(bId, g.x + g.w - 300, mid);
  await until(async () => (await webPages()).length >= 3, 'the new page of a').catch(() => {});
  await sleep(1500);
  shot('split-fav.png');
  check('the drop outline shows over the favorite\'s page', saw);
  check('the split shows: a on the left, b on the right', whoAt(g.x + g.w * 0.45, mid) === 'a' && whoAt(g.x + g.w * 0.85, mid) === 'b', `${whoAt(g.x + g.w * 0.45, mid)} ${whoAt(g.x + g.w * 0.85, mid)}`);
  const rows = await sidebarTabs();
  const gs = await groups();
  check('a new tab of the favorite\'s page joined b as one split row', rows.length === 2 && gs.length === 2 && gs.includes(bId) && rows.some((t) => t.id !== bId && /split a/.test(t.title)), JSON.stringify(rows.map((t) => [t.id, t.title])) + ' ' + JSON.stringify(gs));
  check('the favorite is still a favorite (kept in the grid and the database)', favCount() === 1 && (await cdp('#sidebar', `document.querySelectorAll('[data-fav]').length`)) === 1);
} catch (e) { console.log('FAIL script error —', e.message); } finally {
  await stopRimba(h);
  srv.close();
}
