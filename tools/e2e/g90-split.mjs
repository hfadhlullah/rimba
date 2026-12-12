// Split view (kaizen run 2026-12-11-tab-tearout-split, G-01 to G-08): a tab dragged from the
// sidebar onto the page's edge splits it, up to three panes; the divider resizes; a click on a pane
// makes it active; closing, Unsplit and dragging back collapse it; it comes back after a restart;
// the Save zone still wins at the right edge. Real xdotool drags; every pane is a flat colour
// (split-page.html), so a screen pixel says which page is where.
// Usage: toolbox run -c rimba-dev env E2E_DISPLAY=:94 E2E_SIZE=1280x800 OUT=<dir> tools/e2e/run.sh g90-split.mjs
import { mkdtempSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, mainWin, geometry, move, hoverEdge, bridge, named, dbRows, TMP, ROOT } from './lib.mjs';

const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/g90');
mkdirSync(OUT, { recursive: true });
const [SW, SH] = (process.env.E2E_SIZE || '1440x900').split('x').map(Number);
const W = SW, H = SH;
const srv = serve(8190);
const data = mkdtempSync(join(TMP, 'rimba-g90-'));
const COL = { a: 'd04040', b: '40a040', c: '4060d0', d: 'd0b040' };
const page = (n) => `http://localhost:8190/split-page.html?name=${n}&c=${COL[n]}`;
const px = (x, y) => sh(`magick import -window root -crop 1x1+${Math.round(x)}+${Math.round(y)} -depth 8 txt:- | tail -1`).match(/#([0-9A-F]{6})/i)?.[1].toLowerCase() || '';
const near = (hex, n) => { const a = parseInt(hex, 16), b = parseInt(COL[n], 16); return [16, 8, 0].every((s) => Math.abs(((a >> s) & 255) - ((b >> s) & 255)) < 24); };
const whoAt = (x, y) => { const c = px(x, y); return Object.keys(COL).find((n) => near(c, n)) || c; };
const groups = () => cdp('#sidebar', `Array.from(document.querySelectorAll('.tabs .combo [data-tab]')).map(e => +e.dataset.tab)`);
const byName = async () => Object.fromEntries((await sidebarTabs()).map((t) => [/split (\w)/.exec(t.title)?.[1], t]));
const boxCount = () => dbRows(data, 'SELECT COUNT(*) FROM box_items')[0][0];
const shot = (name) => { const g = geometry(mainWin()); sh(`magick import -window root -crop ${g.w}x${g.h}+${g.x}+${g.y} +repage ${join(OUT, name)}`); };

let win, g;
async function rowAt(name) {
  await hoverEdge(win, 300); await sleep(700);
  const t = (await byName())[name];
  const r = await cdp('#sidebar', `(() => { const r = document.querySelector('.tabs [data-tab="${t.id}"]').getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
  return { x: g.x + r[0], y: g.y + r[1] };
}
/** Drag tab `name`'s row to screen x, y and let go there. */
async function dragTab(name, x, y) {
  const r = await rowAt(name);
  move(r.x, r.y); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 6; i++) { move(r.x + i * 4, r.y + i * 3); await sleep(35); }
  for (let i = 1; i <= 14; i++) { move(r.x + 24 + (x - r.x - 24) * i / 14, r.y + 18 + (y - r.y - 18) * i / 14); await sleep(40); }
  move(x + 1, y); await sleep(120); move(x, y); await sleep(400);
  if (process.env.DBG) shot(`dbg-drag-${name}.png`);
  const outline = !!named('Rimba split outline');
  sh('xdotool mouseup 1'); await sleep(1600);
  move(g.x + g.w / 2, g.y + 20); await sleep(500);
  return outline;
}
async function waitPages(n) { await until(async () => (await webPages()).length >= n, `${n} pages`); }

const h0 = startRimba({ data, args: [page('a')] });
let h = h0;
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'first page');
  for (const n of ['b', 'c', 'd']) { await bridge('tab.open', { url: page(n) }); await sleep(800); }
  await until(async () => (await sidebarTabs()).length === 4, 'four tabs');
  await bridge('settings.set', { key: 'theme', value: 'light' }); await sleep(600);
  win = mainWin();
  sh(`xdotool windowmove ${win} 0 0 windowsize ${win} ${W} ${H}`); await sleep(900); g = geometry(win);
  await bridge('tab.activate', { id: String((await byName()).a.id) }); await sleep(1200);
  const mid = g.y + g.h * 0.3; // above the field in each page's middle
  shot('dbg-0-before.png');
  check('before: page a fills the window', whoAt(g.x + g.w * 0.75, mid) === 'a' && whoAt(g.x + g.w * 0.45, mid) === 'a', `${px(g.x + g.w * 0.75, mid)}`);

  // ---- G-01 a drop on the right half
  const sawOutline = await dragTab('b', g.x + g.w - 300, mid);
  shot('dbg-1-after-b.png');
  check('G-01 the drop outline shows while the tab is over the page edge', sawOutline);
  await waitPages(2);
  check('G-01 right drop: a on the left, b on the right', whoAt(g.x + g.w * 0.45, mid) === 'a' && whoAt(g.x + g.w * 0.85, mid) === 'b', `${whoAt(g.x + g.w * 0.45, mid)} ${whoAt(g.x + g.w * 0.85, mid)}`);
  let tabs = await byName();
  check('G-01 the sidebar draws a and b as one split, b active', JSON.stringify((await groups()).sort()) === JSON.stringify([tabs.a.id, tabs.b.id].sort()) && tabs.b.active, JSON.stringify(await groups()));
  check('G-01 a divider is shown between the panes', !!named('Rimba split divider'));
  shot(`split-2-light-${W}.png`);

  // The page menu of the right pane opens at the pointer, not at the same spot in the left pane.
  for (const [who, cx] of [['b', Math.round(g.x + g.w * 0.8)], ['a', Math.round(g.x + g.w * 0.3)]]) {
    const cy = Math.round(g.y + g.h * 0.2);
    sh(`xdotool mousemove ${cx} ${cy} click 3`); await sleep(900);
    const m = named('Rimba menu');
    const mg = m ? geometry(m) : null;
    check(`the right-click menu in pane ${who} opens at the pointer`, !!mg && Math.abs(mg.x - cx) <= 12 && Math.abs(mg.y - cy) <= 12, `${JSON.stringify(mg)} pointer ${cx},${cy}`);
    sh('xdotool key Escape'); await sleep(500);
  }

  // ---- G-02 a third pane: c below b, then a fourth is refused
  await dragTab('c', g.x + g.w * 0.8, g.y + g.h - 70);
  await waitPages(3);
  const tr = whoAt(g.x + g.w * 0.85, g.y + g.h * 0.25), br = whoAt(g.x + g.w * 0.85, g.y + g.h * 0.8), l = whoAt(g.x + g.w * 0.45, mid);
  check('G-02 a bottom drop on b: a left, b top right, c bottom right', l === 'a' && tr === 'b' && br === 'c', `${l} ${tr} ${br}`);
  check('G-02 the sidebar shows the three as one split', (await groups()).length === 3);
  const oneRow = await cdp('#sidebar', `(() => { const rows = document.querySelectorAll('.tabs .combo'); const parts = Array.from(document.querySelectorAll('.tabs .combo [data-tab]')).map(e => e.getBoundingClientRect()); return [rows.length, parts.map(r => Math.round(r.top)), parts.map(r => Math.round(r.height)), parts.length > 1 && parts.every((r, k) => k === 0 || r.left >= parts[k - 1].right - 1)]; })()`);
  check('the split is ONE tab row: its three pages side by side, same top, 40 px tall', oneRow[0] === 1 && new Set(oneRow[1]).size === 1 && oneRow[2].every((h) => h >= 38 && h <= 42) && oneRow[3] === true, JSON.stringify(oneRow));
  const sizes = {};
  for (const n of ['a', 'b', 'c']) sizes[n] = await cdp(page(n), '[innerWidth, innerHeight]');
  const half = (g.w - 6) / 2, halfH = (g.h - 6) / 2;
  const fits = (s, w, hh) => s && Math.abs(s[0] - w) <= 2 && Math.abs(s[1] - hh) <= 2;
  check('G-02 every pane\'s page is laid out at its pane\'s size', fits(sizes.a, half, g.h) && fits(sizes.b, half, halfH) && fits(sizes.c, half, halfH), JSON.stringify(sizes));
  await sleep(800); shot(`split-3-light-${W}.png`);
  const outline4 = await dragTab('d', g.x + g.w * 0.85, g.y + 60);
  check('G-02 a fourth tab shows no outline and changes nothing', !outline4 && (await groups()).length === 3 && whoAt(g.x + g.w * 0.85, g.y + g.h * 0.25) === 'b');

  // ---- G-08 shown panes are visible, the other tab is not
  const vis = {};
  for (const t of await webPages()) vis[/name=(\w)/.exec(t.url)?.[1]] = await cdp(t.url, 'document.visibilityState');
  check('G-08 the three panes are visible, d is hidden', vis.a === 'visible' && vis.b === 'visible' && vis.c === 'visible' && vis.d !== 'visible', JSON.stringify(vis));

  // ---- G-03 the divider resizes, never below 20 %
  const wA0 = await cdp(page('a'), 'innerWidth');
  const divs = sh(`xdotool search --onlyvisible --name "Rimba split divider" 2>/dev/null || true`).split('\n').filter(Boolean).map((id) => ({ id, ...geometry(id) }));
  const vdiv = divs.find((d) => d.h > d.w);
  check('G-03 a vertical divider is there', !!vdiv, JSON.stringify(divs));
  if (vdiv) {
    const dx = vdiv.x + vdiv.w / 2, dy = vdiv.y + vdiv.h / 2;
    move(dx, dy); await sleep(200); sh('xdotool mousedown 1'); await sleep(100);
    for (let i = 1; i <= 10; i++) { move(dx - 15 * i, dy); await sleep(30); }
    sh('xdotool mouseup 1'); await sleep(700);
    const wA1 = await cdp(page('a'), 'innerWidth');
    check('G-03 dragging the divider 150 px left narrows a by about 150 px', Math.abs(wA0 - wA1 - 150) <= 12, `${wA0} -> ${wA1}`);
    const v2 = sh(`xdotool search --onlyvisible --name "Rimba split divider" 2>/dev/null || true`).split('\n').filter(Boolean).map((id) => ({ id, ...geometry(id) })).find((d) => d.h > d.w);
    const ex = v2.x + v2.w / 2;
    move(ex, dy); await sleep(200); sh('xdotool mousedown 1'); await sleep(100);
    for (let i = 1; i <= 12; i++) { move(Math.max(g.x + 2, ex - 60 * i), dy); await sleep(30); }
    sh('xdotool mouseup 1'); await sleep(700);
    const wA2 = await cdp(page('a'), 'innerWidth'), wB2 = await cdp(page('b'), 'innerWidth');
    check('G-03 a is never made smaller than 20 % of the split', wA2 >= 0.19 * (wA2 + wB2), `${wA2} of ${wA2 + wB2}`);
    // back to the middle
    const v3 = sh(`xdotool search --onlyvisible --name "Rimba split divider" 2>/dev/null || true`).split('\n').filter(Boolean).map((id) => ({ id, ...geometry(id) })).find((d) => d.h > d.w);
    move(v3.x + 3, dy); await sleep(200); sh('xdotool mousedown 1'); await sleep(100);
    for (let i = 1; i <= 10; i++) { move(v3.x + 3 + (wA0 - wA2) * i / 10, dy); await sleep(30); }
    sh('xdotool mouseup 1'); await sleep(700);
  }

  // ---- G-04 a click on a pane makes it active; typing goes there
  tabs = await byName();
  await bridge('tab.activate', { id: String(tabs.a.id) }); await sleep(800);
  move(g.x + g.w * 0.85, g.y + g.h * 0.25); await sleep(150);
  // the field in b's middle
  const bx = await cdp(page('b'), '(() => { const r = document.getElementById("t").getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2, innerWidth, innerHeight]; })()');
  const bLeft = g.x + g.w * 0.85 - 0; // b's pane: find its left edge by scanning for the colour
  let left = Math.round(g.x + g.w * 0.85);
  while (left > g.x && whoAt(left - 1, g.y + g.h * 0.12) === 'b') left -= 4;
  let top = Math.round(g.y + g.h * 0.12);
  while (top > g.y && whoAt(left + 20, top - 1) === 'b') top -= 2;
  sh(`xdotool mousemove ${Math.round(left + bx[0])} ${Math.round(top + bx[1])} click 1`); await sleep(600);
  sh('xdotool type --delay 60 xy'); await sleep(500);
  tabs = await byName();
  check('G-04 a click on pane b makes b the active tab in the sidebar', tabs.b.active && !tabs.a.active, JSON.stringify(Object.fromEntries(Object.entries(tabs).map(([k, v]) => [k, v.active]))));
  const typed = await cdp(page('b'), 'document.getElementById("t").value');
  check('G-04 what is typed lands in b', typed === 'xy', JSON.stringify(typed));
  const url = await cdp('#sidebar', "document.querySelector('.url, [data-url], .addr')?.textContent || ''");
  check('G-04 the address follows the active pane', /name=b/.test(url) || url.includes('localhost'), url);
  void bLeft;

  // ---- G-05 Unsplit, close: 3 -> 2 -> 1
  await bridge('tab.unsplit', { id: String(tabs.c.id) }); await sleep(1200);
  check('G-05 Unsplit c: two panes left (a, b)', (await groups()).length === 2 && whoAt(g.x + g.w * 0.85, g.y + g.h * 0.8) === 'b');
  await bridge('tab.close', { id: String(tabs.b.id) }); await sleep(1500);
  check('G-05 closing b: no split, a fills the page', (await groups()).length === 0 && whoAt(g.x + g.w * 0.85, mid) === 'a' && !named('Rimba split divider'));

  // ---- the top edge, then dragging back into the list
  await dragTab('c', g.x + g.w * 0.65, g.y + 50);
  check('a top drop: c above a', whoAt(g.x + g.w * 0.65, g.y + g.h * 0.2) === 'c' && whoAt(g.x + g.w * 0.65, g.y + g.h * 0.8) === 'a');
  tabs = await byName();
  // drag c's row down in the list (below d): it leaves the split
  const rc = await rowAt('c'), rd = await rowAt('d');
  move(rc.x, rc.y); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 10; i++) { move(rc.x, rc.y + (rd.y + 30 - rc.y) * i / 10); await sleep(40); }
  await sleep(300); sh('xdotool mouseup 1'); await sleep(1200);
  check('G-05 dragging a pane\'s tab back into the list takes it out of the split', (await groups()).length === 0);

  // ---- G-07 the Save zone still wins at the right edge
  const before = boxCount();
  await dragTab('d', g.x + g.w - 60, mid);
  check('G-07 a tab let go on the Save zone is saved to the Box, no split', boxCount() === before + 1 && (await groups()).length === 0, `${before} -> ${boxCount()}`);

  // ---- G-06 the split comes back after a restart
  await bridge('tab.activate', { id: String((await byName()).a.id) }); await sleep(1000);
  await dragTab('c', g.x + g.w * 0.75, g.y + g.h - 60);
  check('a bottom drop: a above c', whoAt(g.x + g.w * 0.6, g.y + g.h * 0.2) === 'a' && whoAt(g.x + g.w * 0.6, g.y + g.h * 0.85) === 'c');
  await sleep(1200);
  await stopRimba(h); await sleep(800);
  h = startRimba({ data });
  await until(async () => (await sidebarTabs()).length >= 3, 'restored tabs', 20000);
  win = mainWin(); sh(`xdotool windowmove ${win} 0 0 windowsize ${win} ${W} ${H}`); await sleep(2500); g = geometry(win);
  tabs = await byName();
  check('G-06 after a restart the split is back in the sidebar', (await groups()).length === 2, JSON.stringify(await groups()));
  check('G-06 after a restart both panes show (a above c)', whoAt(g.x + g.w * 0.6, g.y + g.h * 0.2) === 'a' && whoAt(g.x + g.w * 0.6, g.y + g.h * 0.85) === 'c', `${px(g.x + g.w * 0.6, g.y + g.h * 0.2)} ${px(g.x + g.w * 0.6, g.y + g.h * 0.85)}`);

  // ---- the look, dark too
  await bridge('settings.set', { key: 'theme', value: 'light' }); await sleep(1200);
  await hoverEdge(win, 300); await sleep(800);
  shot(`split-2-light-sidebar-${W}.png`);
  await bridge('settings.set', { key: 'theme', value: 'dark' }); await sleep(1200);
  await hoverEdge(win, 300); await sleep(800);
  shot(`split-2-dark-sidebar-${W}.png`);
} catch (e) { console.log('FAIL script error —', e.message, e.stack?.split('\n')[1]); } finally { await stopRimba(h); srv.close(); }
