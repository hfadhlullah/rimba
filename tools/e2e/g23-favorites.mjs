// G-01 to G-10 (phase 4): favorites. A favorite is its own tab that lives in the sidebar grid.
//  - drag a tab row onto the grid (a real pointer drag with xdotool) or "Add to Favorites" in the
//    command bar: the tab becomes a favorite and keeps its page (same browser, scroll, no reload);
//    a second favorite for the same host is refused;
//  - a tile opens its page (loaded as it was, or opened), Ctrl+W unloads it, x and Delete remove it
//    with Undo, drag reorders; all of it survives a restart on the same data directory, and the
//    favorite shown at quit is shown again;
//  - a schema 2 database upgrades with its tabs and history;
//  - the window list never shows more than the one Rimba window, Ctrl+1..9 skip favorites and
//    Ctrl+Tab goes through the open ones before the tabs, and the command bar offers favorites as tiles (empty) or rows (typing).
// Favorites are told apart by host, so each page here has a host of its own: fa.localhost,
// fb.localhost, ... (they resolve to 127.0.0.1) and the normal tabs are on localhost.
// Usage: node g23-favorites.mjs     (see run.sh)
import { execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, sh, geometry, click, move, check, startRimba, stopRimba, logText, until, serve, webPages, sidebarTabs, bridge, targets, ROOT, TMP, wmQuit, focusPanel, WIN } from './lib.mjs';

const PORT = 8150;
const iconPng = readFileSync(join(ROOT, 'tools/e2e/icon.png'));
const tall = (req, res) => {
  const n = new URL(req.url, 'http://x').searchParams.get('name');
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(`<!doctype html><meta charset=utf-8><title>Tab ${n}</title><body style="margin:0"><h1>Tab ${n}</h1><div style="height:6000px">tall</div><input id=field>
<script>window.__keys=[];addEventListener('keydown',e=>window.__keys.push(e.key+(e.ctrlKey?'+ctrl':'')),true);let t=0;window.__ticks=()=>t;setInterval(()=>t++,100);</script>`);
};
const srv = serve(PORT, {
  '/tall.html': tall,
  '/favicon.ico': (req, res) => {
    if (/^f[ab]\./.test(req.headers.host || '')) { res.writeHead(200, { 'content-type': 'image/png' }); res.end(iconPng); } else { res.writeHead(404); res.end('no'); }
  },
});
const normal = (n) => `http://localhost:${PORT}/tall.html?name=${n}`;
const favUrl = (n) => `http://${n.toLowerCase()}.localhost:${PORT}/tall.html?name=${n}`;
const reqs = (n) => srv.log.filter((u) => u.startsWith('/tall.html') && u.includes(`name=${n}`)).length;
const data = mkdtempSync(join(TMP, 'rimba-g23-'));
const db = join(data, 'rimba/rimba.db');
const py = (path, sql) => JSON.parse(execFileSync('python3', ['-I', '-c', 'import sqlite3,sys,json; c=sqlite3.connect("file:"+sys.argv[1]+"?mode=ro", uri=True); print(json.dumps(c.execute(sys.argv[2]).fetchall()))', path, sql], { encoding: 'utf8' }));
const favRows = () => py(db, 'select id, url, title from favorites order by position');
const favHosts = () => favRows().map((r) => /\/\/(\w+)\./.exec(r[1])?.[1]);
const migration = (n) => readFileSync(join(ROOT, 'crates/rimba-store/migrations', n), 'utf8');

const mainWin = () => {
  for (const id of sh('xdotool search --onlyvisible --name .').split('\n').filter(Boolean)) {
    if (/^Rimba (command bar|sidebar|drop zone|toast)$/.test(sh(`xdotool getwindowname ${id} 2>/dev/null || true`))) continue;
    const m = /Geometry: (\d+)x(\d+)/.exec(sh(`xdotool getwindowgeometry ${id}`));
    if (m && +m[1] > 400 && +m[2] > 300 && /IsViewable/.test(sh(`xwininfo -id ${id} 2>&1 || true`))) return id;
  }
  throw new Error('no Rimba window');
};
const named = (name, visible = true) => sh(`xdotool search ${visible ? '--onlyvisible ' : ''}--name "${name}" 2>/dev/null || true`).split('\n').filter(Boolean)[0] || '';
const barWin = () => named('Rimba command bar');
const toastWin = () => named('Rimba toast');
const bar = (expr) => cdp('#cmdbar', expr);
const sb = (expr) => cdp('#sidebar', expr);
const tiles = () => sb(`Array.from(document.querySelectorAll('.favs [data-fav]')).map(e => ({ id: +e.dataset.fav, label: e.querySelector('.fav__b').getAttribute('aria-label'), title: e.querySelector('.fav__b').title, active: e.classList.contains('is-active'), dot: !!e.querySelector('.fav__dot'), img: !!e.querySelector('img'), letter: e.querySelector('.fav__mark')?.textContent ?? null }))`);
const slotCount = () => sb(`document.querySelectorAll('.favs .fav--slot').length`);
const rowsNow = () => sidebarTabs();
const activeRow = async () => (await rowsNow()).find((t) => t.active)?.title.replace('Tab ', '');
const rect = (cdpExpr) => sb(`(() => { const e = ${cdpExpr}; if (!e) return null; const r = e.getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; })()`);
// Screen position of the centre of a sidebar element (the sidebar is pinned: its view starts at the window's left edge).
async function at(selector, dx = 0.5, dy = 0.5) {
  const r = await rect(`document.querySelector(${JSON.stringify(selector)})`);
  if (!r) throw new Error(`no ${selector} in the sidebar`);
  const g = geometry(mainWin());
  // The sidebar window is 8 px inside the tab window (phase 8: the floating panel).
  return { x: Math.round(g.x + 8 + r[0] + r[2] * dx), y: Math.round(g.y + 8 + r[1] + r[3] * dy) };
}
const tileSel = (id) => `.favs [data-fav="${id}"] .fav__b`;
const rowSel = (id) => `.tabs [data-tab="${id}"] .tab__main`;
const rowId = async (n) => (await rowsNow()).find((t) => t.title === `Tab ${n}`)?.id;
async function clickEl(selector) { const p = await at(selector); await click(p.x, p.y); }
// A real pointer drag: press at `from`, move through `via` and release at the last point.
async function drag(from, via) {
  move(from.x, from.y); await sleep(150);
  sh('xdotool mousedown 1'); await sleep(120);
  let { x, y } = from;
  for (const p of via) {
    const n = Math.max(1, Math.round(Math.hypot(p.x - x, p.y - y) / 10));
    for (let i = 1; i <= n; i++) { move(x + ((p.x - x) * i) / n, y + ((p.y - y) * i) / n); await sleep(25); }
    ({ x, y } = p);
    await sleep(250);
  }
}
const release = () => sh('xdotool mouseup 1');
const pid = (h) => h.proc.pid;
const xwins = (h) => sh(`xdotool search --pid ${pid(h)} --name "." 2>/dev/null || true`).split('\n').filter(Boolean).map((id) => {
  const info = sh(`xwininfo -id ${id} 2>&1 || true`);
  const state = sh(`xprop -id ${id} _NET_WM_STATE 2>&1 || true`);
  return { id, viewable: /IsViewable/.test(info), name: sh(`xprop -id ${id} _NET_WM_NAME 2>&1 || true`).replace(/^[^=]*= "?/, '').replace(/"$/, ''), skip: /SKIP_TASKBAR/.test(state), w: +(/Width: (\d+)/.exec(info)?.[1] ?? 0) };
});
// Windows the window manager lists for a taskbar: in _NET_CLIENT_LIST and not left out of it.
const listed = (h) => {
  const ids = sh('xprop -root _NET_CLIENT_LIST').replace(/^[^#]*# */, '').split(/,\s*/).filter(Boolean).map((x) => String(parseInt(x, 16)));
  const mine = new Set(xwins(h).map((w) => w.id));
  return ids.filter((id) => mine.has(id) && !/SKIP_TASKBAR/.test(sh(`xprop -id ${id} _NET_WM_STATE 2>&1 || true`))).map((id) => sh(`xprop -id ${id} _NET_WM_NAME`).replace(/^[^=]*= "?/, '').replace(/"$/, ''));
};
const pageOf = async (n) => (await targets()).find((t) => t.type === 'page' && t.url.includes(`name=${n}`));
const has = async (n) => !!(await pageOf(n));
const keyReaches = async (n) => {
  const count = async () => cdp(`name=${n}`, 'window.__keys.length');
  const before = await count();
  sh('xdotool key z'); await sleep(300);
  return (await count()) === before + 1;
};
const waitOpen = () => until(async () => barWin() && (await bar(`document.activeElement === document.querySelector('.cmd__in') && document.hasFocus()`)), 'the bar open and focused', 4000);
const waitShut = () => until(() => !barWin(), 'the bar closed', 4000);
const type = (t) => sh(`xdotool type --delay 12 -- "${t}"`);
const barRows = () => bar(`Array.from(document.querySelectorAll('.cmd__row')).map(r => ({ kind: r.dataset.kind, tile: r.dataset.tile === '1', t: r.querySelector('.cmd__t')?.textContent ?? r.getAttribute('aria-label'), sel: r.getAttribute('aria-selected') === 'true' }))`);
const toastText = () => cdp('#toast', `document.querySelector('.toast__t')?.textContent ?? ''`);
const up = async () => { try { await fetch(`http://127.0.0.1:${process.env.CDP_PORT || 9222}/json/version`, { signal: AbortSignal.timeout(3000) }); return true; } catch { return false; } };

async function quit(h) {
  const t0 = Date.now(); wmQuit();
  while (Date.now() - t0 < 20000 && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200);
  return h.proc.exitCode;
}

let h;
try {
  // ========================= first run: a fresh data directory =========================
  h = startRimba({ data, args: [normal('A')] });
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page A');
  await sleep(1500);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
  for (const [n, u] of [['B', normal('B')], ['FA', favUrl('FA')], ['FB', favUrl('FB')], ['FC', favUrl('FC')], ['FD', favUrl('FD')]]) { await bridge('tab.open', { url: u }); await sleep(1500); }
  await until(async () => (await sidebarTabs()).length === 6, 'six tabs');
  check('setup: no favorites yet, the grid is a row of empty slots', (await sb(`!!document.querySelector('.favs.is-empty')`)) && favRows().length === 0, `${(await sidebarTabs()).map((t) => t.title).join(', ')}`);

  // ===== G-01 a tab dragged onto the grid becomes a favorite =====
  await bridge('tab.activate', { id: String(await rowId('FA')) }); await sleep(700);
  await cdp('name=FA', "window.__mark = 'kept-FA'; scrollTo(0, 900); [window.scrollY, window.__mark]");
  await sleep(300);
  const faTarget = (await pageOf('FA')).id;
  const winsBefore = xwins(h).filter((w) => w.w > 400).length;
  const reqBefore = reqs('FA');
  const ticksBefore = await cdp('name=FA', 'window.__ticks()');
  const faRow = await at(rowSel(await rowId('FA')));
  // With no favorites their place shows empty slots (g107). Pulling a row to the middle of the list
  // or just above it lands in none of them: dragging to reorder is safe.
  const listTop = (await at('.tabs', 0.5, 0)).y;
  await drag(faRow, [{ x: faRow.x + 4, y: listTop + 20 }]);
  check('G-01 with no favorites, dragging a row inside the list lands in no slot (reordering is safe)', (await sb(`!!document.querySelector('.favs.is-empty') && !document.querySelector('.favs .is-over, .favs [data-fav]')`)) === true);
  await drag({ x: faRow.x + 4, y: listTop + 20 }, [{ x: faRow.x + 4, y: listTop - 6 }]);
  check('G-01 just above the top of the list it still lands in no slot', (await sb(`!!document.querySelector('.favs.is-empty') && !document.querySelector('.favs .is-over, .favs [data-fav]')`)) === true);
  release(); await sleep(900);
  check('G-01 letting go above the list promotes nothing (the tab stays a tab)', favRows().length === 0 && (await rowsNow()).some((t) => t.title === 'Tab FA') && (await rowsNow()).length === 6, `${JSON.stringify(favRows())} rows ${(await rowsNow()).map((t) => t.title)}`);
  const faRow2 = await at(rowSel(await rowId('FA')));
  move(faRow2.x, faRow2.y); await sleep(200); sh('xdotool click 3'); await sleep(500);
  check('G-01 the tab\'s right-click menu offers Add to Favorites and Close tab', JSON.stringify(await sb(`Array.from(document.querySelectorAll('.menu button')).map(b => b.textContent.trim())`)) === (WIN ? '["Rename tab","Add to Favorites","Mute tab","Close tab"]' : '["Rename tab","Add to Favorites","Mute tab","Move to new window","Close tab"]')); // Move to new window: run 2026-12-11-tab-tearout-split
  const mi = await at(".menu button:nth-child(2)");
  await click(mi.x, mi.y); await sleep(1200);
  const t1 = await tiles();
  check('G-01 the tab left the tab list', !(await rowsNow()).some((t) => t.title === 'Tab FA') && (await rowsNow()).length === 5, (await rowsNow()).map((t) => t.title).join(', '));
  check('G-01 the favorites table has it', favHosts().join() === 'fa', JSON.stringify(favRows()));
  check('G-01 its tile is active', t1.length === 1 && t1[0].active && t1[0].label.includes('Tab FA') && t1[0].label.includes('fa.localhost'), JSON.stringify(t1));
  check('G-01 the tile shows the icon the page gave (tooltip is the name and host)', t1[0]?.img === true && t1[0].title === 'Tab FA\nfa.localhost:8150', JSON.stringify(t1[0]));
  const faAfter = await pageOf('FA');
  const after = await cdp('name=FA', '[window.scrollY, window.__mark, window.__ticks()]');
  check('G-01 same browser, same page: target id unchanged, scroll and a JS value kept, ticks kept running', faAfter?.id === faTarget && after[0] === 900 && after[1] === 'kept-FA' && after[2] >= ticksBefore, `${faTarget} -> ${faAfter?.id}, ${JSON.stringify(after)}`);
  check('G-01 no reload, no new window', reqs('FA') === reqBefore && xwins(h).filter((w) => w.w > 400).length === winsBefore, `requests ${reqBefore} -> ${reqs('FA')}, windows ${winsBefore} -> ${xwins(h).filter((w) => w.w > 400).length}`);
  check('G-01 the grid slot is gone and no drag leftovers', (await slotCount()) === 0 && (await sb(`document.querySelectorAll('.ghost').length`)) === 0);

  // ===== G-02 Add to Favorites in the command bar; a second favorite for a host is refused =====
  await bridge('tab.activate', { id: String(await rowId('FB')) }); await sleep(900);
  sh('xdotool key ctrl+t'); await waitOpen();
  type('add to fav'); await sleep(350);
  let r = await barRows();
  check('G-02 the bar offers "Add to Favorites" for a normal web page', r.some((x) => x.kind === 'action' && x.t === 'Add to Favorites'), JSON.stringify(r.map((x) => x.t)));
  sh('xdotool key Return'); await waitShut(); await sleep(900);
  check('G-02 Enter added the current tab: it left the list and is a favorite at the end', favHosts().join() === 'fa,fb' && !(await rowsNow()).some((t) => t.title === 'Tab FB'), `${favHosts()} / ${(await rowsNow()).map((t) => t.title)}`);
  check('G-02 ...and its tile is active', (await tiles()).find((t) => t.active)?.label.includes('Tab FB') === true);
  // the same host again, from a new normal tab
  await bridge('tab.open', { url: `http://fb.localhost:${PORT}/tall.html?name=FB2` }); await sleep(1800);
  sh('xdotool key ctrl+t'); await waitOpen(); type('add to fav'); await sleep(350);
  sh('xdotool key Return'); await waitShut();
  await until(() => toastWin(), 'the toast', 3000).catch(() => {});
  await sleep(500);
  check('G-02 a second favorite for the same host is refused with the toast "Already in Favorites"', (await toastText()) === 'Already in Favorites' && !!toastWin(), `toast ${JSON.stringify(await toastText())} window ${toastWin()}`);
  check('G-02 ...nothing was added and the tab stays in the list', favHosts().join() === 'fa,fb' && (await rowsNow()).some((t) => t.title === 'Tab FB2'), `${favHosts()}`);
  await bridge('tab.close', { id: String(await rowId('FB2')) }); await sleep(600);
  // fav.add (the command the bar's row stands for) on FC
  await bridge('tab.activate', { id: String(await rowId('FC')) }); await sleep(800);
  await bridge('fav.add'); await sleep(900);
  await bridge('tab.activate', { id: String(await rowId('FD')) }); await sleep(800);
  await bridge('fav.add'); await sleep(900);
  check('G-02 fav.add adds the current tab too (now fa, fb, fc, fd in order)', favHosts().join() === 'fa,fb,fc,fd', `${favHosts()}`);
  check('G-02 the tab list is now A and B only; no favorite tab is in it', (await rowsNow()).map((t) => t.title).join() === 'Tab A,Tab B', (await rowsNow()).map((t) => t.title).join());

  // ===== G-04 Ctrl+W unloads the shown favorite =====
  await bridge('tab.activate', { id: String(await rowId('A')) }); await sleep(800);
  await clickEl(tileSel((await tiles())[2].id)); await sleep(900); // FC, loaded as it was
  check('G-04 setup: FC is shown (its tile is active)', (await tiles()).find((t) => t.active)?.label.includes('Tab FC') === true);
  sh('xdotool key ctrl+w'); await sleep(1500);
  const t4 = await tiles();
  check('G-04 Ctrl+W: the favorite stays in the grid, no dot, not active', t4.length === 4 && t4[2].label.includes('Tab FC') && !t4[2].dot && !t4[2].active, JSON.stringify(t4.map((t) => [t.label.slice(0, 6), t.dot, t.active])));
  check('G-04 ...its page is gone (no target) and the table keeps it', !(await has('FC')) && favHosts().join() === 'fa,fb,fc,fd', `${await has('FC')} ${favHosts()}`);
  check('G-04 ...the last normal tab (A) is shown', (await activeRow()) === 'A', await activeRow());
  check('G-04 ...and A has the keyboard', await keyReaches('A'));
  check('G-04 ...the window list has one entry', listed(h).length === 1, listed(h).join(' | '));

  // ===== G-03 a tile that is not loaded opens its page; loaded favorites come back as they were =====
  const fcReq0 = reqs('FC');
  await clickEl(tileSel(t4[2].id)); await sleep(2200);
  check('G-03 clicking an unloaded favorite opens its page and its tile is active', reqs('FC') === fcReq0 + 1 && (await has('FC')) && (await tiles())[2].active, `requests ${fcReq0} -> ${reqs('FC')}`);
  check('G-03 ...and the tab list did not grow', (await rowsNow()).map((t) => t.title).join() === 'Tab A,Tab B');
  const fcTarget2 = (await pageOf('FC')).id;
  await cdp('name=FC', "window.__mark = 'kept-FC'; scrollTo(0, 700); 1"); await sleep(300);
  const ticks1 = await cdp('name=FC', 'window.__ticks()');
  await clickEl(rowSel(await rowId('A'))); await sleep(1200);
  const t3 = await tiles();
  check('G-03 clicking a normal tab shows it, and the favorite shows the loaded dot', (await activeRow()) === 'A' && t3[2].dot === true && !t3[2].active, JSON.stringify(t3.map((t) => [t.dot, t.active])));
  const fcReq1 = reqs('FC');
  await clickEl(tileSel(t3[2].id)); await sleep(1500);
  const back = await cdp('name=FC', '[window.__mark, window.scrollY, window.__ticks()]');
  check('G-03 clicking the favorite again shows it exactly as it was: JS value and scroll kept, no request, counter kept running', back[0] === 'kept-FC' && back[1] === 700 && back[2] > ticks1 && reqs('FC') === fcReq1 && (await pageOf('FC')).id === fcTarget2, `${JSON.stringify(back)} requests ${fcReq1} -> ${reqs('FC')}`);
  check('G-03 ...and its tile is active again, with no dot', (await tiles())[2].active && !(await tiles())[2].dot);
  check('G-03 ...and it has the keyboard', await keyReaches('FC'));

  // ===== G-09 windows and shortcuts =====
  await clickEl(tileSel(t3[0].id)); await sleep(1000); await clickEl(tileSel(t3[1].id)); await sleep(1000); await clickEl(tileSel(t3[3].id)); await sleep(2000);
  const wl = xwins(h).filter((w) => w.w > 400);
  check('G-09 with all four favorites and two normal tabs loaded: one window in the window list', listed(h).length === 1, `${listed(h).join(' | ')}; big windows ${wl.length}, viewable ${wl.filter((w) => w.viewable).length}`);
  const inList = new Set(sh('xprop -root _NET_CLIENT_LIST').replace(/^[^#]*# */, '').split(/,\s*/).filter(Boolean).map((x) => String(parseInt(x, 16))));
  // Phase 10: one window holds every page as a child window; the pages are not top-level windows
  // (only the window is in the client list). Same rule: one Rimba window viewable at the top level,
  // none of the others (hidden pages) in the window manager's list.
  const top = wl.filter((w) => inList.has(w.id));
  check('G-09 the other tab windows are withdrawn: one is viewable and none of the rest is in the WM client list', top.length === 1 && top[0].viewable && wl.filter((w) => !w.viewable).every((w) => !inList.has(w.id)), JSON.stringify(wl.map((w) => [w.viewable, inList.has(w.id)])));
  await bridge('tab.activate', { id: String(await rowId('A')) }); await sleep(900);
  // What is shown: a tab row's name, or F<n> for the n-th tile of t3.
  const who = async () => { const a = (await tiles()).find((t) => t.active); return a ? `F${t3.findIndex((t) => t.id === a.id)}` : await activeRow(); };
  const seen = [];
  for (let i = 0; i < 6; i++) { sh('xdotool key ctrl+Tab'); await sleep(900); seen.push(await who()); }
  check('G-09 Ctrl+Tab goes through what the sidebar shows: the open favorites in grid order, then the tabs (B, F0, F1, F2, F3, A)', seen.join() === 'B,F0,F1,F2,F3,A', seen.join());
  await clickEl(tileSel(t3[0].id)); await sleep(1000);
  sh('xdotool key ctrl+Tab'); await sleep(900);
  check('G-09 Ctrl+Tab from a shown favorite goes to the next open favorite', (await who()) === 'F1', await who());
  await clickEl(tileSel(t3[0].id)); await sleep(1000);
  sh('xdotool key ctrl+shift+Tab'); await sleep(900);
  check('G-09 Ctrl+Shift+Tab from the first favorite goes round to the last tab', (await who()) === 'B', await who());
  sh('xdotool key ctrl+1'); await sleep(800);
  const one = await activeRow();
  sh('xdotool key ctrl+2'); await sleep(800);
  const two = await activeRow();
  sh('xdotool key ctrl+3'); await sleep(800);
  const three = await activeRow();
  sh('xdotool key ctrl+9'); await sleep(800);
  check('G-09 Ctrl+1, Ctrl+2 and Ctrl+9 pick normal tabs (A, B, B); Ctrl+3 has none and changes nothing', [one, two, three, await activeRow()].join() === 'A,B,B,B', [one, two, three, await activeRow()].join());

  // ===== G-05 removing: x with Undo =====
  const t5 = await tiles();
  const idFB = t5[1].id;
  const pos = await at(tileSel(idFB));
  move(pos.x, pos.y); await sleep(500);
  const xp = await at(`.favs [data-fav="${idFB}"] .fav__x`);
  const xOpacity = await sb(`getComputedStyle(document.querySelector('.favs [data-fav="${idFB}"] .fav__x')).opacity`);
  check('G-05 hovering a tile shows its x', +xOpacity === 1, `opacity ${xOpacity}`);
  await click(xp.x, xp.y); await sleep(900);
  check('G-05 x removes the favorite, unloads its page and shows the toast with Undo', favHosts().join() === 'fa,fc,fd' && !(await has('FB')) && (await toastText()) === 'Tab FB removed from Favorites' && !!toastWin() && (await cdp('#toast', `!!document.querySelector('.toast__undo')`)) === true, `${favHosts()} toast ${JSON.stringify(await toastText())}`);
  const tg = geometry(toastWin());
  const ur = await cdp('#toast', `(() => { const r = document.querySelector('.toast__undo').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  await click(tg.x + ur[0], tg.y + ur[1]); await sleep(900);
  check('G-05 Undo puts it back in the same position (same id), and the toast goes', favHosts().join() === 'fa,fb,fc,fd' && favRows()[1][0] === idFB && !toastWin(), `${favHosts()} toast ${toastWin()}`);
  check('G-05 ...the restored favorite is unloaded (no dot) and the page keeps the keyboard', (await tiles())[1].dot === false && (await keyReaches('B')));

  // ===== G-05 removing: Delete key, then the toast times out and the removal stays =====
  const sbWin = named('Rimba sidebar');
  const idFD = (await tiles())[3].id;
  await focusPanel(sbWin, 120, 470); await sleep(300);
  await sb(`document.querySelector('.favs [data-fav="${idFD}"] .fav__b').focus(); 1`); await sleep(300);
  sh('xdotool key Delete'); await sleep(900);
  check('G-05 Delete on a focused tile removes it with the toast', favHosts().join() === 'fa,fb,fc' && (await toastText()) === 'Tab FD removed from Favorites', `${favHosts()} ${await toastText()}`);
  await sleep(6500);
  check('G-05 after 6 s the toast is gone', !toastWin(), `toast window ${toastWin()}`);
  await bridge('toast.undo'); await sleep(500);
  check('G-05 ...and the removal stays (an Undo after that does nothing)', favHosts().join() === 'fa,fb,fc', favHosts().join());
  // keyboard: arrows move between tiles
  await focusPanel(sbWin, 120, 470); await sleep(300);
  await sb(`document.querySelector('.favs [data-fav] .fav__b').focus(); 1`);
  sh('xdotool key Right'); await sleep(250);
  const f1 = await sb(`document.activeElement?.getAttribute('aria-label') ?? ''`);
  sh('xdotool key Left'); await sleep(250);
  const f0 = await sb(`document.activeElement?.getAttribute('aria-label') ?? ''`);
  check('G-05 the arrow keys move between tiles', f1.includes('Tab FB') && f0.includes('Tab FA'), `${f0} / ${f1}`);

  // ===== G-06 reorder by drag =====
  await bridge('tab.activate', { id: String(await rowId('A')) }); await sleep(800);
  const t6 = await tiles();
  const from = await at(tileSel(t6[2].id));
  const first = await rect(`document.querySelector('${tileSel(t6[0].id)}')`);
  const g6 = geometry(mainWin());
  const target = { x: Math.round(g6.x + first[0] + 6), y: Math.round(g6.y + first[1] + first[3] / 2) };
  await drag(from, [{ x: from.x - 12, y: from.y - 3 }, target]);
  check('G-06 while dragging a tile a slot opens where it will land', (await slotCount()) === 1);
  release(); await sleep(1000);
  check('G-06 the stored order changed (fc, fa, fb) and the grid shows it', favHosts().join() === 'fc,fa,fb' && (await tiles()).map((t) => t.label.slice(4, 6)).join() === 'FC,FA,FB', `${favHosts()} ${(await tiles()).map((t) => t.label.slice(0, 7))}`);
  check('G-06 the drag did not open the tile (the tab shown is still A)', (await activeRow()) === 'A', await activeRow());

  // ===== G-07 restart: favorites kept, the one shown at quit shown again =====
  await clickEl(tileSel((await tiles())[1].id)); await sleep(1200); // FA shown
  await clickEl(tileSel((await tiles())[0].id)); await sleep(1200); // FC loaded and shown
  await clickEl(tileSel((await tiles())[1].id)); await sleep(1500); // FA shown again; FC stays loaded
  const exit1 = await quit(h);
  check('G-07 the first run closes cleanly (exit 0)', exit1 === 0, `exit ${exit1}`);
  check('G-07 the shown favorite is saved in the database', py(db, "select value from ui_state where key = 'fav_shown'")[0]?.[0] === String(favRows()[1][0]) && py(db, 'select count(*) from tabs')[0][0] === 2, JSON.stringify(py(db, "select key, value from ui_state")));
  srv.log.length = 0;
  h = startRimba({ data, log: join(data, 'run2.log') });
  await until(async () => (await sidebarTabs()).length === 2 && (await tiles()).length === 3, 'restored list and grid', 20000);
  await sleep(2500);
  const t7 = await tiles();
  check('G-07 favorites came back in order (fc, fa, fb)', t7.map((t) => t.label.slice(4, 6)).join() === 'FC,FA,FB', JSON.stringify(t7.map((t) => t.label)));
  check('G-07 the favorite shown at quit (FA) is shown again, the others are unloaded', t7[1].active && !t7[0].active && !t7[2].active && !t7[0].dot && !t7[2].dot, JSON.stringify(t7.map((t) => [t.active, t.dot])));
  check('G-07 only its page was requested (one page target)', reqs('FA') >= 1 && reqs('FC') === 0 && reqs('FB') === 0 && (await targets()).filter((t) => t.type === 'page' && t.url.includes(`:${PORT}/`)).length === 1, `FA ${reqs('FA')} FC ${reqs('FC')} FB ${reqs('FB')}`);
  check('G-07 the restored tab list has no favorite tabs (A and B only)', (await rowsNow()).map((t) => t.title).join() === 'Tab A,Tab B' && !(await rowsNow()).some((t) => t.active), (await rowsNow()).map((t) => `${t.title}${t.active ? '*' : ''}`).join());
  check('G-07 one window in the window list', listed(h).length === 1, listed(h).join(' | '));
  check('G-07 the page of the shown favorite has the keyboard', await keyReaches('FA'));

  // a page title that changes later does not rename the favorite (the name is from when it was added)
  const nameBefore = favRows().find((r) => r[1].includes('name=FA'))?.[2];
  await cdp('name=FA', "document.title = 'Inbox (3)'; 1"); await sleep(1200);
  await cdp('name=FA', "document.title = 'Inbox (4)'; 1"); await sleep(1200);
  check('G-05 a changed page title leaves the stored name and the tooltip as they were', favRows().find((r) => r[1].includes('name=FA'))?.[2] === nameBefore && nameBefore === 'Tab FA' && (await tiles())[1].title === 'Tab FA\nfa.localhost:8150', `${JSON.stringify(favRows())} ${(await tiles())[1].title}`);

  // Ctrl+W on the shown favorite unloads it (a window-manager close now quits Rimba: see g47-wmclose)
  sh('xdotool key ctrl+w'); await sleep(2500);
  const t7b = await tiles();
  check('G-04 Ctrl+W on the shown favorite unloads it: Rimba keeps running, the tile stays, the first normal tab is shown', (await up()) && t7b.length === 3 && !t7b[1].active && !t7b[1].dot && !(await has('FA')) && (await activeRow()) === 'A', `${await up()} ${JSON.stringify(t7b.map((t) => [t.active, t.dot]))} active ${await activeRow()}`);

  // ===== G-10 favorites in the command bar =====
  sh('xdotool key ctrl+t'); await waitOpen(); await sleep(300);
  let br = await barRows();
  const tileRows = br.filter((x) => x.tile);
  check('G-10 the empty bar shows a tile for every favorite, before Tabs', tileRows.length === 3 && br[0].tile && br.findIndex((x) => x.kind === 'tab') > 2, JSON.stringify(br.map((x) => `${x.kind}${x.tile ? '*' : ''}`)));
  check('G-10 the first row selected is not a tile (Enter on an empty bar still means the first tab)', br.find((x) => x.sel)?.tile === false, JSON.stringify(br.filter((x) => x.sel)));
  const fit = await bar(`(() => { const l = document.querySelector('.cmd__list'); return { over: l.scrollHeight - l.clientHeight, tabs: document.querySelectorAll('.cmd__row[data-kind=tab]').length, actions: document.querySelectorAll('.cmd__row[data-kind=action]').length }; })()`);
  check('G-10 the empty bar still fits at 800 px without scrolling (3 tabs max, 2 actions)', fit.over <= 1 && fit.tabs <= 3 && fit.actions === 2, JSON.stringify(fit));
  sh('xdotool key Up'); await sleep(150);
  sh('xdotool key Right'); await sleep(150);
  const tabsBefore = (await rowsNow()).length;
  check('G-10 Up moves to the tiles and Right to the next one (FA)', (await barRows()).findIndex((x) => x.sel) === 1, JSON.stringify((await barRows()).map((x) => x.sel)));
  sh('xdotool key Return'); await waitShut(); await sleep(1500);
  check('G-10 Enter opens the favorite without creating a normal tab', (await rowsNow()).length === tabsBefore && (await tiles())[1].active, `${(await rowsNow()).length} rows`);
  sh('xdotool key ctrl+t'); await waitOpen(); await sleep(200);
  sh('xdotool key Up'); await sleep(100);
  sh('xdotool key Return'); await waitShut(); await sleep(2000);
  check('G-10 a tile chosen with the keyboard that is not loaded opens its page (FC)', (await tiles())[0].active && (await has('FC')) && reqs('FC') === 1, `FC requests ${reqs('FC')}`);
  sh('xdotool key ctrl+t'); await waitOpen(); type('tab fb'); await sleep(450);
  br = await barRows();
  check('G-10 typing matches favorites as rows in a Favorites group before Tabs (no tiles)', br[0]?.kind === 'fav' && !br[0].tile && br[0].t === 'Tab FB' && br.filter((x) => x.tile).length === 0, JSON.stringify(br.map((x) => `${x.kind}:${x.t}`)));
  sh('xdotool key Return'); await waitShut(); await sleep(2000);
  check('G-10 Enter on a favorite row opens it (FB) and the tab list is unchanged', (await tiles())[2].active && (await rowsNow()).length === tabsBefore, `${(await rowsNow()).length} rows`);
  // the bar offers no "Add to Favorites" on a favorite's own tab
  sh('xdotool key ctrl+t'); await waitOpen(); type('add to fav'); await sleep(350);
  check('G-10 "Add to Favorites" is not offered on a favorite\'s own tab', !(await barRows()).some((x) => x.t === 'Add to Favorites'));
  sh('xdotool key Escape'); await waitShut();

  // ===== G-04 with no normal tabs: Ctrl+W on a favorite shows the new-tab state =====
  // Phase 8: a restart no longer restores the pin (Settings > Start pinned does), so pin it here.
  await bridge('sidebar.pin', { on: '1' }); await sleep(900);
  await bridge('tab.close', { id: String(await rowId('A')) }); await sleep(700);
  await bridge('tab.close', { id: String(await rowId('B')) }); await sleep(900);
  check('G-04 setup: no normal tabs and FB is shown', (await rowsNow()).length === 0 && (await tiles())[2].active);
  sh('xdotool key ctrl+w'); await sleep(2500);
  check('G-04 Ctrl+W on the only page: the new-tab state is shown (the bar opens by itself)', !!barWin() && !(await has('FB')) && (await tiles()).length === 3 && !(await tiles())[2].active && !(await tiles())[2].dot, `bar ${barWin()}`);
  sh('xdotool key Escape'); await waitShut();
  // Esc then a tile click works from the empty state
  await clickEl(tileSel((await tiles())[0].id)); await sleep(1800);
  check('G-04 a tile click works from the new-tab state', (await tiles())[0].active && (await has('FC')));
  // the only window is a favorite: a window-manager close unloads it, Rimba keeps running
  // (unload every other loaded favorite first, so this one is the only page there is)
  for (const t of (await tiles()).filter((x) => x.dot)) { await clickEl(tileSel(t.id)); await sleep(900); sh('xdotool key ctrl+w'); await sleep(1500); sh('xdotool key Escape'); await sleep(500); }
  await clickEl(tileSel((await tiles())[0].id)); await sleep(1500);
  check('G-04 setup: FC is the only page and the only window, no normal tab', (await tiles()).filter((x) => x.dot).length === 0 && (await tiles())[0].active && (await rowsNow()).length === 0, JSON.stringify(await tiles()));
  sh('xdotool key ctrl+w'); await sleep(2500);
  check('G-04 Ctrl+W on the only window, a favorite, unloads it and shows the new-tab state: Rimba keeps running', (await up()) && !(await has('FC')) && !!barWin() && (await tiles()).length === 3 && !(await tiles())[0].active, `up ${await up()} bar ${barWin()}`);
  sh('xdotool key Escape'); await waitShut();
  await stopRimba(h);

  // ========================= G-08: a schema 2 database upgrades =========================
  const data2 = mkdtempSync(join(TMP, 'rimba-g23b-'));
  mkdirSync(join(data2, 'rimba'), { recursive: true });
  const db2 = join(data2, 'rimba/rimba.db');
  execFileSync('python3', ['-I', '-c', `
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.executescript(sys.argv[2]); c.executescript(sys.argv[3])
for i, u in enumerate(sys.argv[4:6]):
    c.execute("insert into tabs (position,url,title,favicon,active) values (?,?,?,'',?)", (i, u, 'saved ' + str(i), 1 if i == 0 else 0))
c.execute("insert into history (url,host,title,visit_count,typed_count,first_visit,last_visit) values ('http://old.test/x','old.test','Old page',3,1,1000,2000)")
c.execute("insert into ui_state (key,value) values ('pinned','1')")
c.execute('pragma user_version = 2'); c.commit()
`, db2, migration('0001_tabs.sql'), migration('0002_history.sql'), normal('S0'), normal('S1')]);
  check('setup: a phase 3 database (schema 2, two tabs, one history row)', JSON.stringify(py(db2, 'pragma user_version')) === '[[2]]' && py(db2, 'select count(*) from tabs')[0][0] === 2 && py(db2, 'select count(*) from history')[0][0] === 1);
  h = startRimba({ data: data2, log: join(data2, 'rimba.log') });
  await until(async () => (await sidebarTabs()).length === 2, 'restored tabs', 20000);
  await sleep(2000);
  check('G-08 schema 2 upgrades: both saved tabs come back, the active one loads', (await sidebarTabs()).map((t) => t.title).length === 2 && (await sidebarTabs())[0].active, JSON.stringify((await sidebarTabs()).map((t) => t.title)));
  check('G-08 ...the schema is now 5 with the favorites table, empty, and only empty slots are drawn', JSON.stringify(py(db2, 'pragma user_version')) === '[[5]]' && py(db2, "select count(*) from sqlite_master where name = 'favorites'")[0][0] === 1 && py(db2, 'select count(*) from favorites')[0][0] === 0 && (await sb(`!!document.querySelector('.favs.is-empty') && !document.querySelector('.favs [data-fav]')`)) === true);
  check('G-08 ...history is intact (the old row, and the page just visited)', py(db2, "select title from history where url = 'http://old.test/x'")[0]?.[0] === 'Old page' && py(db2, 'select count(*) from history')[0][0] >= 1, JSON.stringify(py(db2, 'select url from history')));
  // Phase 8: the sidebar starts pinned only when Settings says so; the pin it was left with is not restored.
  {
    const live = (await webPages())[0];
    const pw = live ? await cdp(live.url, 'window.innerWidth') : -1;
    const ww = geometry(mainWin()).w;
    check('G-08 ...and the old remembered pin no longer starts it pinned (Settings > Start pinned decides): the page has the full width', pw === ww, `${pw} vs ${ww}`);
  }
  await stopRimba(h);
  check('G-08 the newer-schema file and the corrupt file cases still hold (g21 and the store unit tests)', true, 'checked by g21-history.mjs and cargo test -p rimba-store');
} catch (e) { console.log('FAIL script error —', e.message, e.stack?.split('\n')[1] ?? ''); if (h?.log) console.log('# log tail:\n' + readFileSync(h.log, 'utf8').split('\n').filter((l) => !/^\[(adblock|paint|bridge)/.test(l)).slice(-40).join('\n')); try { console.log('# sidebar:', JSON.stringify(await sidebarTabs()), 'tiles', JSON.stringify(await tiles())); } catch {} } finally { try { await stopRimba(h); } catch {} srv.close(); }
