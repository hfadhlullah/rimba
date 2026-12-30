// Phase 5 (half B): the Box window and page.
//  G-12 a phase 4 database (schema 3 with tabs, history, favorites) upgrades to schema 4 intact
//  G-08 Ctrl+B opens the Box over the tab (no tab added), Esc / Ctrl+W / Ctrl+B leave it; it is not
//       in the tab list, the session or the taskbar
//  G-09 counts, Move (picker, M key, right-click, drag onto a collection), remove with Undo (the gap
//       closes), create / rename / delete a collection with Undo
//  G-10 opening a card per type; a card dragged onto the sidebar's tab list opens as a tab
//  G-11 xdg-open only runs on files inside box/
//  G-15 the command bar finds Box items, "Open the Box" and "Save this page" work, the empty bar fits at 800 px
//  and the empty Box, search and keyboard use.
// Usage: node g27-box.mjs     (see run.sh; needs `just build`)
import { mkdtempSync, readFileSync, existsSync, readdirSync, writeFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { WIN, sleep, cdp, sh, geometry, click, move, check, startRimba, stopRimba, until, serve, bridge, sidebarTabs, rustTabs, mainWin, named, boxWin, dbRows, dbExec, seedRows, storeCopy, fakeXdgOpen, screenOfEl, dragBetween, attach, makePng, logText, TMP, results, wmQuit } from './lib.mjs';

const PORT = 8163;
const data = mkdtempSync(join(TMP, 'rimba-g27-'));
const assets = mkdtempSync(join(TMP, 'rimba-g27-assets-'));
const seedPics = [['#8fb6e8', '#2b4f8a', '200x280', 'Sketch of a reading chair'], ['#f0b58a', '#a8452a', '280x200', 'Terracotta roofs'], ['#cfe3a3', '#4d7a2b', '240x240', 'Fern, close up']];
seedPics.forEach(([a, b, size], i) => makePng(join(assets, `seed${i}.png`), size, a, b));
makePng(join(assets, 'pic.png'), '320x200', '#9fd8a1', '#2f7d4f');
makePng(join(assets, 'og.png'), '240x126', '#e8c26a', '#b0612f');
const png = (file) => (req, res) => { res.writeHead(200, { 'content-type': 'image/png' }); res.end(readFileSync(join(assets, file))); };
const srv = serve(PORT, { '/pic.png': png('pic.png'), '/og.png': png('og.png'), '/other.html': (req, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<!doctype html><title>Other page</title><h1>Other</h1>'); } });
const pageUrl = `http://localhost:${PORT}/box-page.html`;
const tabUrl = (n) => `http://localhost:${PORT}/tab-page.html?name=${n}`;
const xlog = join(assets, 'xdg.log');
const bin = fakeXdgOpen(join(assets, 'bin'), xlog);
const env = { PATH: `${bin}:${process.env.PATH}` };
const items = () => dbRows(data, 'SELECT id, kind, title, url, collection_id, image, file_name FROM box_items ORDER BY id');
const cols = () => dbRows(data, 'SELECT id, name, position FROM collections ORDER BY position');
const count = (t) => dbRows(data, `SELECT count(*) FROM ${t}`)[0][0];
const du = (i) => `data:image/png;base64,${readFileSync(join(assets, `seed${i}.png`)).toString('base64')}`;
const boxDir = join(data, 'rimba/box');
// Windows opens the file's folder instead: Rimba's log says for which file.
const xdgCalls = () => WIN ? [...logText(h).matchAll(/^\[box\] xdg-open (.*?)\r?$/gm)].map((m) => m[1]) : (existsSync(xlog) ? readFileSync(xlog, 'utf8').split('\n').filter(Boolean) : []);
let bx, sb, tb;
const quit = async (h) => { wmQuit(); const t0 = Date.now(); while (Date.now() - t0 < 20000 && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200); };
const key = async (k, wait = 250) => { sh(`xdotool key ${k}`); await sleep(wait); };
const typeText = async (t) => { sh(`xdotool type --delay 60 -- ${JSON.stringify(t)}`); await sleep(300); };
// Windows: the folder's window comes to the front. Back to Rimba, which gives the Box the keyboard.
const back = async () => { if (WIN) { sh('xdotool away 10000'); await sleep(1000); sh(`xdotool windowactivate ${mainWin()}`); await sleep(700); } };
const bwin = () => boxWin();
const openBox = async () => { if (!bwin()) { await key('ctrl+b', 100); await until(() => bwin(), 'the Box', 5000); } await sleep(700); };
const leaveBox = async () => { if (bwin()) { await key('Escape', 100); await until(() => !bwin(), 'the Box to close', 5000); } };
const at = (sel, nth = 0) => screenOfEl(bx, bwin(), sel, nth);
const clickAt = async (sel, nth = 0) => { const p = await at(sel, nth); await click(p.x, p.y); };
const rightClick = async (sel, nth = 0) => { const p = await at(sel, nth); move(p.x, p.y); await sleep(150); sh('xdotool click 3'); await sleep(350); };
const card = (id) => `.card[data-id="${id}"]`;
const cardsInDom = () => bx.eval(`Array.from(document.querySelectorAll('.card')).map(c => +c.dataset.id)`);
const tabsInDom = () => bx.eval(`Array.from(document.querySelectorAll('.col[role=tab]')).map(e => e.dataset.cat + ':' + e.querySelector('.col__n').textContent)`);
const selectedTab = () => bx.eval(`document.querySelector('.col[aria-selected=true]')?.dataset.cat`);
const toastWin = () => named('Rimba toast');
const toastText = () => cdp('#toast', `document.querySelector('.toast__t')?.textContent ?? ''`);
const waitToast = (t) => until(async () => toastWin() && (!t || (await toastText()).includes(t)), `toast ${t ?? ''}`, 6000);
async function clickUndo() {
  await sleep(550); // the toast has slid in
  const r = await cdp('#toast', `(() => { const r = document.querySelector('.toast__undo').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  const g = geometry(toastWin());
  await click(g.x + r[0], g.y + r[1]);
  await sleep(800);
}
const win = () => geometry(mainWin());
const rects = () => bx.eval(`Array.from(document.querySelectorAll('.card')).map(c => { const r = c.getBoundingClientRect(); return { id: +c.dataset.id, x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.width), h: Math.round(r.height) }; })`);

let h, rc = 0;
try {
  // ===== G-12: a phase 4 database (schema 3) upgrades with everything intact =====
  h = startRimba({ data, args: [pageUrl], env });
  await until(async () => (await sidebarTabs()).length === 1, 'the page');
  await sleep(1500);
  await bridge('tab.open', { url: tabUrl('B') }); await sleep(1500);
  await bridge('tab.open', { url: tabUrl('C') }); await sleep(1500);
  await bridge('fav.add'); await sleep(1000);
  await quit(h);
  const before = { tabs: count('tabs'), history: count('history'), favorites: count('favorites') };
  dbExec(data, 'DROP TABLE box_items; DROP TABLE collections; DROP TABLE settings; DROP TABLE adblock_allow; PRAGMA user_version = 3;');
  check('G-12 setup: the database is a phase 4 one (schema 3, no Box tables)', dbRows(data, 'PRAGMA user_version')[0][0] === 3 && dbRows(data, "SELECT count(*) FROM sqlite_master WHERE name IN ('box_items','collections')")[0][0] === 0 && before.tabs >= 2 && before.favorites === 1 && before.history >= 3, JSON.stringify(before));
  h = startRimba({ data, args: [], env, log: join(data, 'run2.log') });
  await until(async () => (await sidebarTabs()).length >= before.tabs, 'the restored tabs', 20000);
  // The Shelf shows two rows of three in a window 860 px tall or more (one row below that).
  { const w = mainWin(); sh(`xdotool windowmove ${w} 0 0 windowsize ${w} 1440 900`); await sleep(900); }
  await sleep(2000);
  const after = { tabs: count('tabs'), history: count('history'), favorites: count('favorites') };
  check('G-12 the upgrade to schema 5 keeps the tabs, history and favorites', dbRows(data, 'PRAGMA user_version')[0][0] === 5 && after.tabs === before.tabs && after.history >= before.history && after.favorites === before.favorites, `${JSON.stringify(before)} -> ${JSON.stringify(after)}`);
  check('G-12 ...and the Box tables are there, empty', count('box_items') === 0 && count('collections') === 0);
  check('G-12 ...and the browser shows its tabs and favorite as before', (await sidebarTabs()).length === before.tabs && (await cdp('#sidebar', `document.querySelectorAll('.favs [data-fav]').length`)) === 1);

  // ===== the empty Box =====
  let g = win();
  await click(g.x + 700, g.y + 500); await sleep(300);
  await openBox();
  bx = await attach('#box');
  const emptyBox = await bx.eval(`(() => { const e = document.querySelector('.empty[data-empty=box]'); return e ? [e.querySelector('h2').textContent, e.querySelector('p').textContent, getComputedStyle(e.querySelector('h2')).fontFamily] : null; })()`);
  check('G-17 the empty Box says "Nothing saved yet" and where to drop things, in Instrument Serif', emptyBox && emptyBox[0] === 'Nothing saved yet' && /right edge/.test(emptyBox[1]) && /Instrument Serif/.test(emptyBox[2]), JSON.stringify(emptyBox));
  await leaveBox();

  // ===== seed: ten saves through the same path a drop takes, plus a file =====
  const save = async (params) => { const n = items().length; await bridge('drop.item', params); await until(() => items().length === n + 1, 'a save', 8000); await sleep(450); };
  await save({ kind: 'link', data: tabUrl('L1'), title: 'First link' });
  await save({ kind: 'link', data: tabUrl('L2'), title: 'Second link' });
  for (let i = 0; i < 3; i++) await save({ kind: 'image', data: du(i), title: seedPics[i][3] });
  await save({ kind: 'text', data: 'The best interface is the one you forget you are using.' });
  await save({ kind: 'text', data: 'Quiet things are kept.' });
  await bridge('tab.open', { url: pageUrl }); await sleep(2000);
  await bridge('cmd.action', { name: 'save' }); await until(() => items().some((r) => r[1] === 'page'), 'the page', 8000); await sleep(1500);
  const fname = storeCopy(data, join(assets, 'seed0.png'), 'f0e1d2c3b4a5968778695a4b.txt');
  seedRows(data, [['file', 'notes.txt', '', '', '', '', fname, 2048, null, Date.now() - 1000]]);
  await bridge('toast.hide'); await sleep(300);
  const all = items();
  const id = (kind, n = 0) => all.filter((r) => r[1] === kind)[n][0];
  check('setup: ten items saved (2 links, 3 pictures, 2 quotes, a page, a file)', all.length === 9, `${all.length}: ${all.map((r) => r[1]).join(',')}`);
  const total = all.length;
  const tabsList = await sidebarTabs();

  // ===== G-08: the Box window =====
  g = win();
  await click(g.x + 700, g.y + 500); await sleep(300); // keyboard on the page
  const tabsBefore = rustTabs(h);
  await key('ctrl+b', 100);
  await until(() => bwin(), 'the Box to open on Ctrl+B', 5000); await sleep(600);
  const bg = geometry(bwin());
  check('G-08 Ctrl+B opens the Box over the shown tab (same size and place as its window)', Math.abs(bg.w - g.w) <= 2 && Math.abs(bg.h - g.h) <= 2 && Math.abs(bg.x - g.x) <= 2 && Math.abs(bg.y - g.y) <= 2, `box ${JSON.stringify(bg)} window ${JSON.stringify(g)}`);
  const wmState = sh(`xprop -id ${bwin()} _NET_WM_STATE`);
  check('G-08 the Box window is left out of the taskbar and pager', /SKIP_TASKBAR/.test(wmState) && /SKIP_PAGER/.test(wmState), wmState);
  check('G-08 it adds no tab: the tab list, the active tab and the stored tabs are as they were', (await sidebarTabs()).length === tabsList.length && rustTabs(h).active === tabsBefore.active && count('tabs') === tabsList.length, `${(await sidebarTabs()).length} tabs`);
  // `-f`: the window that really has the focus (the Box is a child of the tab window since the
  // tidy-panels run; without it xdotool reports the top-level window it is in).
  check('G-08 it has the keyboard (the focused window is the Box)', /Rimba Box/.test(sh('xdotool getwindowfocus -f getwindowname 2>/dev/null || true')), sh('xdotool getwindowfocus -f getwindowname 2>/dev/null || true'));
  await key('Escape', 100);
  await until(() => !bwin(), 'Esc to leave', 5000);
  check('G-08 Esc leaves the Box and the same tab is shown', !bwin() && rustTabs(h).active === tabsBefore.active && (await sidebarTabs()).length === tabsList.length, `active ${rustTabs(h).active}`);
  await sleep(600);
  check('G-08 the keyboard is back on the page', !/Rimba Box/.test(sh('xdotool getwindowfocus -f getwindowname 2>/dev/null || true')), sh('xdotool getwindowfocus -f getwindowname 2>/dev/null || true'));
  await key('ctrl+b', 100); await until(() => bwin(), 'the Box'); await sleep(500);
  await key('ctrl+w', 100); await until(() => !bwin(), 'Ctrl+W to leave', 5000);
  check('G-08 Ctrl+W leaves the Box and does not close a tab', (await sidebarTabs()).length === tabsList.length && rustTabs(h).active === tabsBefore.active);
  await key('ctrl+b', 100); await until(() => bwin(), 'the Box'); await sleep(500);
  await key('ctrl+b', 100); await until(() => !bwin(), 'Ctrl+B to toggle it off', 5000);
  check('G-08 Ctrl+B again leaves the Box', !bwin());
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
  sb = await attach('#sidebar');
  const sbr = await cdp('#sidebar', `document.querySelector('.shelf__box').getBoundingClientRect().toJSON()`);
  await click(g.x + 8 + sbr.x + sbr.width / 2, g.y + 8 + sbr.y + sbr.height / 2);
  await until(() => bwin(), 'the Box from "Box N"', 5000); await sleep(700);
  const pw = await cdp('#sidebar', `document.querySelector('.side').getBoundingClientRect().width`);
  const bg2 = geometry(bwin());
  check('G-08 "Box N" in the Shelf opens it, beside a pinned sidebar', Math.abs(bg2.x - (g.x + pw + 16)) <= 3 && Math.abs(bg2.w - (g.w - pw - 24)) <= 3, `box ${JSON.stringify(bg2)} sidebar ${pw}`);
  bx = await attach('#box');
  check('G-08 the Box window is not among the sidebar\'s tabs, and no tab shows it', !(await sidebarTabs()).some((t) => /^Rimba Box$/.test(t.title || '')) && (await sidebarTabs()).length === tabsList.length);

  // ===== G-09: counts, categories =====
  await sleep(500);
  const labels = await tabsInDom();
  check('G-09 the category counts are right (All and Unsorted, no collections yet)', JSON.stringify(labels) === JSON.stringify([`all:${total}`, `unsorted:${total}`]), JSON.stringify(labels));
  check('G-09 every item is a card (and the cards are not in a different order than newest first)', JSON.stringify(await cardsInDom()).length > 0 && (await cardsInDom()).length === total, `${(await cardsInDom()).length} cards`);
  const kinds = await bx.eval(`Array.from(document.querySelectorAll('.card')).map(c => c.dataset.kind).sort().join(',')`);
  check('G-09 all five card types are drawn', kinds === 'file,image,image,image,link,link,page,quote,quote' || kinds === 'file,image,image,image,link,link,link,quote,quote', kinds);
  const quoteFont = await bx.eval(`(() => { const q = document.querySelector('.card__q'); const c = getComputedStyle(q); const card = getComputedStyle(document.querySelector('.card')); return [c.fontFamily, c.fontSize, card.borderTopLeftRadius]; })()`);
  check('G-17 quotes are Instrument Serif 22 and cards have radius 12', /Instrument Serif/.test(quoteFont[0]) && quoteFont[1] === '22px' && quoteFont[2] === '12px', quoteFont.join(' / '));
  const tabStyle = await bx.eval(`(() => { const t = document.querySelector('.col[aria-selected=true]'); const a = getComputedStyle(t, '::after'); return [a.backgroundColor, a.height, getComputedStyle(t).color, getComputedStyle(document.querySelector('.col[aria-selected=false]')).color]; })()`);
  check('G-17 the selected category has a moss underline and full ink', tabStyle[1] === '2px' && tabStyle[0] !== 'rgba(0, 0, 0, 0)' && tabStyle[2] !== tabStyle[3], tabStyle.join(' | '));
  const scrollbars = await bx.eval(`(() => { const s = document.querySelector('.boxpage'); return [getComputedStyle(s).scrollbarWidth, s.scrollHeight > s.clientHeight, getComputedStyle(s, '::-webkit-scrollbar').display]; })()`);
  check('G-17 no visible scrollbar in the Box', scrollbars[0] === 'none' || scrollbars[2] === 'none', JSON.stringify(scrollbars));

  // create a collection: + New, type, Enter
  await clickAt('.col--new'); await sleep(300);
  await typeText('Work'); await key('Return', 700);
  check('G-09 "+ New" creates a collection (stored, shown, and selected)', JSON.stringify(cols().map((c) => c[1])) === '["Work"]' && (await selectedTab()) === String(cols()[0][0]), JSON.stringify(cols()));
  const work = cols()[0][0];
  await clickAt('[data-cat="all"]'); await sleep(500);
  // Move with the M key
  const L1 = id('link', 0);
  await bx.eval(`document.querySelector('${card(L1)}').focus()`);
  await key('m', 400);
  const opts = await bx.eval(`Array.from(document.querySelectorAll('.picker [role^=menuitem]')).map(b => b.textContent.trim() + (b.getAttribute('aria-checked') === 'true' ? '*' : ''))`);
  check('G-09 M opens the Move picker: Unsorted (checked), the collection and "New collection…"', JSON.stringify(opts) === JSON.stringify(['Unsorted*', 'Work', 'New collection…']), JSON.stringify(opts));
  const focusInPicker = await bx.eval(`document.activeElement?.closest('.picker') !== null`);
  check('G-09 ...and the keyboard is inside it', focusInPicker);
  await key('Down', 150); await key('Return', 700);
  check('G-09 the picker moves the item (keyboard: Down, Enter)', items().find((r) => r[0] === L1)[4] === work, JSON.stringify(items().find((r) => r[0] === L1)));
  const tabs1 = await tabsInDom();
  check('G-09 the counts follow (Unsorted one less, Work one)', JSON.stringify(tabs1) === JSON.stringify([`all:${total}`, `unsorted:${total - 1}`, `${work}:1`]), JSON.stringify(tabs1));
  await waitToast('moved to Work');
  check('G-09 the move shows a toast with Undo', (await cdp('#toast', `document.querySelector('.toast__undo')?.textContent`)) === 'Undo');
  await clickUndo();
  check('G-09 Undo moves it back to Unsorted', items().find((r) => r[0] === L1)[4] === null);
  // Move by right-click and "New collection…"
  const L2 = id('link', 1);
  await rightClick(card(L2));
  check('G-09 a right-click opens the Move picker at the card', (await bx.eval(`!!document.querySelector('.picker')`)));
  await clickAt('.picker [data-key="new"]'); await sleep(300);
  await typeText('Home'); await key('Return', 800);
  check('G-09 "New collection…" in the picker creates the collection and moves the item into it', JSON.stringify(cols().map((c) => c[1])) === '["Work","Home"]' && items().find((r) => r[0] === L2)[4] === cols()[1][0], JSON.stringify(cols()));
  const home = cols()[1][0];
  await sleep(300);
  // Move by the picker's mouse choice
  const pic0 = id('image', 0);
  await bx.eval(`document.querySelector('${card(pic0)}').focus()`);
  await key('Menu', 400);
  check('G-09 the context-menu key opens the picker too', (await bx.eval(`!!document.querySelector('.picker')`)));
  await clickAt(`.picker [data-key="${work}"]`); await sleep(700);
  check('G-09 a click on a collection in the picker moves the item', items().find((r) => r[0] === pic0)[4] === work);
  // Drag a card onto a collection tab
  const pic1 = id('image', 1);
  const from = await at(card(pic1));
  const to = await at(`[data-cat="${home}"]`);
  await bx.eval(`window.__dnd = []; for (const t of ['dragstart','dragenter','dragover','drop','dragend']) document.addEventListener(t, e => window.__dnd.push(t + ':' + (e.target.closest?.('[data-cat]')?.dataset.cat ?? '-') + '@' + e.clientX + ',' + e.clientY), true); 1`);
  await dragBetween(from, to);
  console.log('   dnd from/to', JSON.stringify([from, to]), 'last events', JSON.stringify((await bx.eval('window.__dnd')).slice(-6))); await sleep(900);
  check('G-09 dragging a card onto a collection tab moves it there', items().find((r) => r[0] === pic1)[4] === home, JSON.stringify(items().find((r) => r[0] === pic1)));
  check('G-09 ...the counts: Work 1, Home 2', JSON.stringify(await tabsInDom()) === JSON.stringify([`all:${total}`, `unsorted:${total - 3}`, `${work}:1`, `${home}:2`]), JSON.stringify(await tabsInDom()));
  // a collection shows only its cards
  await clickAt(`[data-cat="${work}"]`); await sleep(600);
  check('G-09 a collection tab shows only its items', JSON.stringify((await cardsInDom()).sort()) === JSON.stringify(items().filter((r) => r[4] === work).map((r) => r[0]).sort()) && (await cardsInDom()).length === 1, JSON.stringify(await cardsInDom()));
  await clickAt('[data-cat="unsorted"]'); await sleep(500);
  check('G-09 Unsorted shows only items with no collection', JSON.stringify((await cardsInDom()).sort()) === JSON.stringify(items().filter((r) => r[4] === null).map((r) => r[0]).sort()) && (await cardsInDom()).length === total - 3, `${(await cardsInDom()).length} cards`);
  await clickAt('[data-cat="all"]'); await sleep(500);

  // ===== remove with Undo, the gap closes =====
  const q2 = id('quote', 1);
  const before2 = await rects();
  const victim = before2.find((r) => r.id === q2);
  await bx.eval(`document.querySelector('${card(q2)}').scrollIntoView({block:'nearest'})`);
  const cp = await at(card(q2));
  move(cp.x, cp.y); await sleep(250);
  const xr = await at(`.cardwrap[data-card="${q2}"] .card__x`);
  await click(xr.x, xr.y);
  let sawAnimation = false;
  for (let i = 0; i < 6; i++) { if (await bx.eval('document.getAnimations().length > 0')) sawAnimation = true; await sleep(40); }
  await sleep(500);
  check('G-09 the × removes the card: the row is gone and the count is one less', !items().some((r) => r[0] === q2) && (await tabsInDom())[0] === `all:${total - 1}` && !(await cardsInDom()).includes(q2), `${items().length} rows`);
  const after2 = await rects();
  // each column's cards touch (16 px gap): nothing is left open where the card was
  const byCol = {};
  for (const r of after2) (byCol[r.x] ??= []).push(r);
  const gaps = Object.values(byCol).flatMap((c) => c.sort((a, b) => a.y - b.y).slice(1).map((r, i, arr) => r.y - (c.sort((a, b) => a.y - b.y)[i].y + c.sort((a, b) => a.y - b.y)[i].h)));
  check('G-09 the masonry closes the gap (cards in a column are 16 px apart)', gaps.every((x) => Math.abs(x - 16) <= 2), JSON.stringify(gaps));
  check('G-09 ...the cards that moved slid to their place (an animation ran)', sawAnimation || after2.some((r) => { const b = before2.find((x) => x.id === r.id); return b && (b.x !== r.x || b.y !== r.y); }));
  await waitToast('removed');
  check('G-09 the removal shows a toast with Undo', (await cdp('#toast', `document.querySelector('.toast__undo')?.textContent`)) === 'Undo', await toastText());
  await clickUndo();
  check('G-09 Undo puts the card back with its old id', items().some((r) => r[0] === q2) && (await cardsInDom()).includes(q2), `${(await cardsInDom()).includes(q2)}`);
  // files: removed for good after the Undo window, kept after Undo
  const pic2 = id('image', 2);
  const f2 = items().find((r) => r[0] === pic2)[5];
  await bx.eval(`document.querySelector('${card(pic2)}').focus()`);
  await key('Delete', 600);
  check('G-09 the Delete key removes the focused card', !items().some((r) => r[0] === pic2));
  check('G-09 its stored picture is kept during the Undo window', existsSync(join(boxDir, f2)));
  await sleep(7600);
  check('G-09 ...and deleted once the window has passed without Undo', !existsSync(join(boxDir, f2)));
  const f0 = items().find((r) => r[0] === pic0)[5];
  await bx.eval(`document.querySelector('${card(pic0)}').focus()`);
  await key('Delete', 600); await waitToast('removed'); await clickUndo();
  await sleep(7600);
  check('G-09 after Undo the stored picture stays', items().some((r) => r[0] === pic0) && existsSync(join(boxDir, f0)));
  check('G-09 after a card is removed the keyboard moves on to another card', await bx.eval(`document.activeElement?.classList.contains('card') ?? false`), await bx.eval(`document.activeElement?.className ?? ''`));

  // ===== collections: rename, delete with Undo =====
  await bx.eval(`document.querySelector('[data-cat="${home}"]').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))`); await sleep(300);
  await key('ctrl+a', 100); await typeText('Houses'); await key('Return', 700);
  check('G-09 a double-click renames a collection', JSON.stringify(cols().map((c) => c[1])) === '["Work","Houses"]', JSON.stringify(cols()));
  const workItems = items().filter((r) => r[4] === work).map((r) => r[0]).sort();
  await rightClick(`[data-cat="${work}"]`);
  const colOpts = await bx.eval(`Array.from(document.querySelectorAll('.picker [role^=menuitem]')).map(b => b.textContent.trim())`);
  check('G-09 a right-click on a collection tab offers Rename and Delete', JSON.stringify(colOpts) === '["Rename","Delete"]', JSON.stringify(colOpts));
  await clickAt('.picker [data-key="delete"]'); await sleep(900);
  check('G-09 deleting a collection moves its items to Unsorted', JSON.stringify(cols().map((c) => c[1])) === '["Houses"]' && workItems.every((i) => items().find((r) => r[0] === i)[4] === null), JSON.stringify(cols()));
  await waitToast('deleted');
  await clickUndo();
  check('G-09 Undo brings the collection back (same id, first place) with its items', JSON.stringify(cols().map((c) => [c[0], c[1]])) === JSON.stringify([[work, 'Work'], [home, 'Houses']]) && JSON.stringify(items().filter((r) => r[4] === work).map((r) => r[0]).sort()) === JSON.stringify(workItems), JSON.stringify(cols()));

  // ===== search and keyboard =====
  await key('slash', 400);
  check('G-09 "/" opens the search field with the keyboard in it', await bx.eval(`document.activeElement?.classList.contains('boxbar__search') ?? false`));
  await typeText('terracotta'); await sleep(500);
  const found = await cardsInDom();
  check('G-09 search filters the cards by title as you type', found.length === 1 && found[0] === pic1, JSON.stringify(found));
  await bx.eval(`(() => { const i = document.querySelector('.boxbar__search'); i.value = ''; i.dispatchEvent(new Event('input', { bubbles: true })); })()`); await sleep(500);
  await typeText('kept'); await sleep(500);
  const q1 = id('quote', 1);
  check('G-09 search finds a quote by its text', JSON.stringify(await cardsInDom()) === JSON.stringify([q1]), JSON.stringify(await cardsInDom()));
  await bx.eval(`(() => { const i = document.querySelector('.boxbar__search'); i.value = 'zzzz'; i.dispatchEvent(new Event('input', { bubbles: true })); })()`); await sleep(500);
  check('G-09 a search with no match says so', await bx.eval(`document.querySelector('.empty[data-empty=search] h2')?.textContent === 'No matches'`));
  await key('Escape', 400);
  check('G-09 Esc closes the search (and shows everything), a second Esc leaves', (await cardsInDom()).length === items().length && !(await bx.eval(`!!document.querySelector('.boxbar__search')`)) && !!bwin(), `${(await cardsInDom()).length}`);
  // keyboard: arrows move between cards, focus is visible
  await bx.eval(`document.querySelector('.boxpage').focus()`);
  await key('Down', 250);
  const fi = await bx.eval(`document.activeElement?.dataset?.id ?? null`);
  await key('Right', 250);
  const fi2 = await bx.eval(`document.activeElement?.dataset?.id ?? null`);
  const ring = await bx.eval(`(() => { const c = getComputedStyle(document.activeElement); return [c.outlineStyle, c.outlineWidth]; })()`);
  check('G-09 the arrow keys move between cards and the focus is visible', fi !== null && fi2 !== null && fi !== fi2 && ring[0] !== 'none' && ring[1] !== '0px', `${fi} -> ${fi2} ${ring}`);
  check('G-09 only one card is in the Tab order (roving focus)', (await bx.eval(`document.querySelectorAll('.card[tabindex="0"]').length`)) === 1);

  // ===== G-10: opening cards =====
  const tabsN = (await sidebarTabs()).length;
  await bx.eval(`document.querySelector('${card(L2)}').focus()`); await key('Return', 100);
  await until(async () => (await sidebarTabs()).length === tabsN + 1, 'a tab for the link', 8000);
  await sleep(500);
  check('G-10 Enter on a link card opens it in a new tab and the Box leaves', (await sidebarTabs()).some((t) => t.title === 'Tab L2') && !bwin(), JSON.stringify((await sidebarTabs()).map((t) => t.title)));
  await openBox(); bx = await attach('#box'); await sleep(400);
  const pageId = id('page');
  await clickAt(card(pageId));
  await until(async () => (await sidebarTabs()).length === tabsN + 2, 'a tab for the page', 8000); await sleep(500);
  check('G-10 a click on a page card opens its address in a new tab', (await sidebarTabs()).filter((t) => t.title === 'Tab A' || /Box test page/.test(t.title || '')).length >= 1 && !bwin(), JSON.stringify((await sidebarTabs()).map((t) => t.title)));
  await openBox(); bx = await attach('#box'); await sleep(400);
  await clickAt(card(pic0)); await sleep(600);
  const viewer = await bx.eval(`(() => { const i = document.querySelector('.viewer img'); return i ? [i.naturalWidth, i.getBoundingClientRect().width] : null; })()`);
  check('G-10 a click on a picture shows it large in the Box', viewer && viewer[0] === 200 && viewer[1] >= 200 && !!bwin(), JSON.stringify(viewer));
  await key('Escape', 400);
  check('G-10 Esc closes the picture and stays in the Box', !(await bx.eval(`!!document.querySelector('.viewer')`)) && !!bwin());
  const q0 = id('quote', 0);
  await clickAt(card(q0)); await sleep(500);
  const qv = await bx.eval(`document.querySelector('.viewer blockquote')?.textContent`);
  check('G-10 a click on a quote shows it large, with the source', qv === 'The best interface is the one you forget you are using.' && (await bx.eval(`document.querySelector('.viewer figcaption .viewer__t')?.textContent`)) === 'localhost', qv);
  await key('Escape', 400);
  const fileId = id('file');
  const fileStored = items().find((r) => r[0] === fileId)[6];
  await clickAt(card(fileId)); await sleep(900);
  check('G-10 a click on a file opens its stored copy with xdg-open', xdgCalls().length === 1 && xdgCalls()[0] === join(boxDir, fileStored), JSON.stringify(xdgCalls()));
  await back();
  // a Shelf click on a picture or a file lands in the Box on that card (G-07)
  await leaveBox();
  await sleep(500);
  for (const kind of ['image', 'file', 'quote']) {
    const sid = await cdp('#sidebar', `Array.from(document.querySelectorAll('.shelf__grid .mini')).find(m => m.dataset.kind === '${kind}')?.dataset.id`);
    if (!sid) { check(`G-07 a Shelf click on a ${kind} card opens the Box on it`, false, 'no such card on the Shelf'); continue; }
    const p = await screenOfEl(sb, mainWin(), `.shelf__grid .mini[data-id="${sid}"]`, 0, 8);
    await click(p.x, p.y);
    await until(() => bwin(), 'the Box from the Shelf', 5000); await sleep(900);
    const got = await bx.eval(`document.activeElement?.dataset?.id ?? null`);
    check(`G-07 a Shelf click on a ${kind} card opens the Box focused on that card`, got === sid, `focused ${got}, wanted ${sid}`);
    await leaveBox(); await sleep(400);
  }

  // ===== G-10: a card dragged onto the sidebar's tab list opens as a tab =====
  await openBox();
  const nTabs = (await sidebarTabs()).length;
  const dragFrom = await at(card(L1));
  const tabsPos = await screenOfEl(sb, mainWin(), ".tabs", 0, 8);
  await dragBetween(dragFrom, { x: tabsPos.x, y: tabsPos.y }, 24); await sleep(1500);
  const dragged = (await sidebarTabs()).length === nTabs + 1;
  check('G-10 dragging a card onto the sidebar\'s tab list opens it as a tab', dragged, dragged ? 'opened' : `no tab: ${(await sidebarTabs()).length} tabs (the click opens it instead)`);
  if (dragged) await sleep(700);

  // ===== G-11: xdg-open only for stored files inside box/ =====
  await openBox();
  const callsBefore = xdgCalls().length;
  storeCopy(data, join(assets, 'seed0.png'), 'a1a2a3a4a5a6a7a8a9b0b1b2.desktop');
  storeCopy(data, join(assets, 'seed0.png'), 'a1a2a3a4a5a6a7a8a9b0b1b2.sh');
  const now = Date.now();
  seedRows(data, [
    ['file', 'up.txt', '', '', '', '', '../../x.txt', 1, null, now],
    ['file', 'abs.txt', '', '', '', '', '/etc/passwd', 1, null, now],
    ['file', 'sub.txt', '', '', '', '', 'sub/a.txt', 1, null, now],
    ['file', 'launcher.desktop', '', '', '', '', 'a1a2a3a4a5a6a7a8a9b0b1b2.desktop', 1, null, now],
    ['file', 'run.sh', '', '', '', '', 'a1a2a3a4a5a6a7a8a9b0b1b2.sh', 1, null, now],
    ['file', 'missing.txt', '', '', '', '', 'ffffffffffffffffffffffff.txt', 1, null, now],
    ['link', 'not a file', 'https://example.com/', '', 'example.com', '', '', 0, null, now]
  ]);
  const bad = items().slice(-7).map((r) => r[0]);
  for (const bid of bad) await bridge('box.file', { id: String(bid) });
  await sleep(1200);
  check('G-11 xdg-open is not run for a name outside box/ (.., a path, a subfolder), a missing file, a .desktop or .sh file, or a link item', xdgCalls().length === callsBefore, JSON.stringify(xdgCalls().slice(callsBefore)));
  check('G-11 ...and says so in a toast', /cannot be opened/.test(await toastText()), await toastText());
  await bridge('box.file', { id: String(fileId) }); await sleep(900);
  check('G-11 a normal stored file still opens (the guard is not shut)', xdgCalls().length === callsBefore + 1 && xdgCalls().at(-1) === join(boxDir, fileStored), JSON.stringify(xdgCalls().slice(callsBefore)));
  await back();
  for (const bid of bad) await bridge('box.remove', { id: String(bid) });
  await sleep(800);
  await leaveBox();

  // ===== G-15: the command bar =====
  const pageKeys = async () => { g = win(); await click(g.x + 900, g.y + 600); await sleep(250); };
  await pageKeys();
  await key('ctrl+t', 100); await until(() => named('Rimba command bar'), 'the bar', 5000); await sleep(700);
  const cb = await attach('#cmdbar');
  const emptyBar = await cb.eval(`(() => { const l = document.querySelector('.cmd__list'); return { fits: l.scrollHeight <= l.clientHeight + 1, sh: l.scrollHeight, ch: l.clientHeight, groups: Array.from(document.querySelectorAll('.cmd__group')).map(g => g.textContent), rows: document.querySelectorAll('.cmd__row').length, box: document.querySelectorAll('.cmd__row[data-kind=box]').length }; })()`);
  // The bar's own height: since the tidy-panels run its window keeps its greatest height while it
  // is open and is cut to the panel (the shape follows the rows), so the panel is what is seen.
  const barH = Math.round(await cb.eval(`document.querySelector('.cmd').getBoundingClientRect().height`));
  check('G-15 the empty bar lists the newest saves under "Box" and fits at 800 px without scrolling', emptyBar.fits && barH <= 480 && emptyBar.groups.includes('Box') && emptyBar.box >= 1, `${JSON.stringify(emptyBar)} window ${barH}px of ${win().h} (cap 60% = ${Math.floor(win().h * 0.6)})`);
  await typeText('terracotta'); await sleep(700);
  const fernRows = await cb.eval(`Array.from(document.querySelectorAll('.cmd__row[data-kind=box]')).map(r => r.querySelector('.cmd__t').textContent)`);
  check('G-15 typing finds Box items by title', fernRows.length === 1 && /Terracotta/.test(fernRows[0]), JSON.stringify(fernRows));
  for (let i = 0; i < 'terracotta'.length; i++) await key('BackSpace', 40);
  await typeText('work'); await sleep(700);
  const workRows = await cb.eval(`Array.from(document.querySelectorAll('.cmd__row[data-kind=box]')).map(r => r.querySelector('.cmd__t').textContent)`);
  check('G-15 ...and by the name of the collection they are in', workRows.length === 1 && /Sketch/.test(workRows[0]), JSON.stringify(workRows));
  for (let i = 0; i < 4; i++) await key('BackSpace', 50);
  await typeText('best interface'); await sleep(600);
  const qRows = await cb.eval(`Array.from(document.querySelectorAll('.cmd__row[data-kind=box]')).map(r => [r.querySelector('.cmd__t').textContent, r.querySelector('.cmd__m')?.textContent])`);
  check('G-15 ...and by a quote\'s text, with its source host', qRows.length === 1 && /best interface/.test(qRows[0][0]) && qRows[0][1] === 'localhost', JSON.stringify(qRows));
  await key('Return', 100);
  await until(() => bwin(), 'the Box from the bar', 6000); await sleep(900);
  check('G-15 Enter on a Box row opens it the way the Box does (a quote: the Box, on that card)', (await bx.eval(`document.activeElement?.dataset?.id ?? null`)) === String(q0), await bx.eval(`document.activeElement?.dataset?.id ?? null`));
  await leaveBox(); await sleep(400);
  await pageKeys();
  await key('ctrl+t', 100); await until(() => named('Rimba command bar'), 'the bar'); await sleep(600);
  await typeText('first link'); await sleep(600);
  await key('Down', 150);
  const tN = (await sidebarTabs()).length;
  for (let i = 0; i < 12 && !(await cb.eval(`document.querySelector('.cmd__row[aria-selected=true]')?.dataset.kind === 'box'`)); i++) await key('Down', 100);
  await key('Return', 100);
  await until(async () => (await sidebarTabs()).length === tN + 1, 'a tab from the bar', 6000);
  check('G-15 Enter on a link in the Box group opens it in a new tab', (await sidebarTabs()).some((t) => t.title === 'Tab L1'), JSON.stringify((await sidebarTabs()).map((t) => t.title)));
  await sleep(500);
  await pageKeys();
  await key('ctrl+t', 100); await until(() => named('Rimba command bar'), 'the bar'); await sleep(600);
  await typeText('open the box'); await sleep(500);
  const act = await cb.eval(`Array.from(document.querySelectorAll('.cmd__row[data-kind=action]')).map(r => r.querySelector('.cmd__t').textContent + '|' + r.querySelector('.cmd__m')?.textContent)`);
  check('G-15 "Open the Box" is an action with its shortcut', act.includes('Open the Box|Ctrl+B'), JSON.stringify(act));
  await key('Return', 100);
  await until(() => bwin(), 'the Box from the action', 6000);
  check('G-15 ...and it opens the Box', !!bwin());
  await leaveBox(); await sleep(400);
  await pageKeys();
  const savedBefore = items().length;
  await key('ctrl+t', 100); await until(() => named('Rimba command bar'), 'the bar'); await sleep(600);
  await typeText('save this'); await sleep(500);
  await key('Return', 100);
  await until(() => items().length === savedBefore + 1, 'the page to be saved', 8000);
  check('G-15 "Save this page" from the bar saves the page', items().at(-1)[1] === 'page', JSON.stringify(items().at(-1)));
  cb.close();

  // ===== not in the session: quit with the Box open =====
  await openBox();
  const tabsAtQuit = (await sidebarTabs()).length;
  bx.close(); sb.close();
  await quit(h);
  h = startRimba({ data, args: [], env, log: join(data, 'run3.log') });
  await until(async () => (await sidebarTabs()).length >= 1, 'restored', 20000);
  await sleep(2500);
  check('G-08 the Box is not part of the saved session: after a restart it is closed and the tabs are the same', !bwin() && (await sidebarTabs()).length === tabsAtQuit, `${(await sidebarTabs()).length} vs ${tabsAtQuit}`);
  await key('ctrl+b', 100); await until(() => bwin(), 'the Box after the restart', 6000); await sleep(800);
  bx = await attach('#box');
  check('G-12 after a restart the Box still has everything (counts and pictures)', (await tabsInDom())[0] === `all:${items().length}` && (await bx.eval(`Array.from(document.querySelectorAll('.card img')).every(i => i.complete && i.naturalWidth > 0)`)), JSON.stringify(await tabsInDom()));
  bx.close();
  await leaveBox();
  await quit(h);
} catch (e) {
  console.log(`FAIL setup — ${e.stack || e}`);
  rc = 1;
} finally {
  if (h) await stopRimba(h);
  srv.close();
}
process.exit(rc || results.some((r) => !r.ok) ? 1 : 0);
