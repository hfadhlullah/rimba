// G-79: the page's right-click menu. Real right-clicks (xdotool button 3) on a page, a link, a
// picture, selected text and a text field open Rimba's menu with the right groups; its items do
// their thing (new tab, clipboard, Box, Chromium's commands); it stays inside the window, closes
// on Esc, a click outside, the wheel and a tab switch; a page with its own menu keeps it; it opens
// fast and works with the keyboard. SHOTS=<dir> also saves screenshots (light/dark, Green/Monochrome).
import { join } from 'node:path';
import { readFileSync } from 'node:fs';
import { existsSync, readFileSync as readFile, rmSync, mkdirSync as mkdir } from 'node:fs';
import { WIN, skipWin, rustTabs, sidebarTabs, sleep, sh, cdp, startRimba, stopRimba, until, serve, webPages, targets, bridge, check, results, dbRows, logText, makePng, TMP } from './lib.mjs';

const PORT = 8991;
const SHOTS = process.env.SHOTS || '';
const page = `<!doctype html><title>Menu page</title><body style="margin:0;font:18px sans-serif;height:3000px">
<a id=a href="/other.html" style="position:absolute;left:80px;top:60px">a link to other</a>
<img id=big src="/big.png" width=120 height=80 style="position:absolute;left:80px;top:120px">
<img id=small src="/small.png" width=64 height=64 style="position:absolute;left:240px;top:120px">
<p id=p style="position:absolute;left:80px;top:240px">Selectable words in a paragraph</p>
<input id=f value="hello world" style="position:absolute;left:80px;top:320px;width:240px;font:18px sans-serif">
<div id=own style="position:absolute;left:420px;top:60px;width:200px;height:120px;background:#ccc">own menu</div>
<textarea id=sp spellcheck=true style="position:absolute;left:80px;top:400px;width:240px;height:60px;font:18px sans-serif">helo wrold</textarea>
<input type=file id=up style="position:absolute;left:80px;top:500px">
<div id=blank style="position:absolute;left:420px;top:240px;width:200px;height:200px"></div>
<script>
window.log = { clicks: 0, own: 0, keys: '' };
addEventListener('click', () => log.clicks++);
addEventListener('keydown', (e) => (log.keys += e.key.length === 1 ? e.key : ''));
document.getElementById('own').addEventListener('contextmenu', (e) => { e.preventDefault(); log.own++; });
</script></body>`;
const dir = TMP;
makePng(join(dir, 'big.png'), '120x80', 'red', 'blue');
makePng(join(dir, 'small.png'), '64x64', 'green', 'yellow');
const png = (f) => (_q, res) => { res.writeHead(200, { 'content-type': 'image/png' }); res.end(readFileSync(join(dir, f))); };
const html = (body) => (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(body); };
const srv = serve(PORT, {
  '/m.html': html(page),
  '/hang': () => {}, // never answers
  '/other.html': html('<!doctype html><title>Other</title><p>other'),
  '/fr.html': html('<!doctype html><html lang=fr><meta charset=utf-8><title>Une page</title><body style="font:18px sans-serif"><p>Bonjour tout le monde. Ceci est une page en français, écrite pour savoir si le moteur propose de la traduire. Le chat dort sur le canapé pendant que la pluie tombe doucement sur la ville.</p><p>Nous avons mangé du pain et du fromage avant de partir à la gare.</p></body></html>'),
  '/big.png': png('big.png'),
  '/small.png': png('small.png'),
});
// Every file dialog is answered with ANSWER (no portal on the virtual display); the session bus
// points nowhere, so no dialog can ever reach the desktop's real portal.
const ANSWER = join(dir, 'chosen', 'answer.html');
mkdir(join(dir, 'chosen'), { recursive: true });
const NO_BUS = { DBUS_SESSION_BUS_ADDRESS: 'unix:path=/nonexistent-rimba-e2e' };
let h = startRimba({ args: [`http://localhost:${PORT}/m.html`], env: { ...NO_BUS, RIMBA_TEST_FILE_CHOOSER: ANSWER } });

const geo = (id) => { const o = sh(`xwininfo -id ${id}`); const g = (r) => +r.exec(o)[1]; return { x: g(/Absolute upper-left X:\s+(-?\d+)/), y: g(/Absolute upper-left Y:\s+(-?\d+)/), w: g(/Width: (\d+)/), h: g(/Height: (\d+)/) }; };
const pid = (id) => +(/= (\d+)/.exec(sh(`xprop -id ${id} _NET_WM_PID 2>/dev/null || true`))?.[1] ?? 0);
const win = () => sh('xprop -root _NET_CLIENT_LIST').replace(/^[^#]*# ?/, '').split(', ').filter((x) => x.startsWith('0x') && pid(x) === h.proc.pid)[0];
const menuWin = () => sh('xdotool search --onlyvisible --name "^Rimba menu$" 2>/dev/null || true').split('\n').filter(Boolean)[0] || '';
const M = 'm.html';
/** Evaluate `js` in target `t`. */
function evalIn(t, js) {
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  return new Promise((resolve, reject) => {
    ws.onopen = () => ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression: js, returnByValue: true, awaitPromise: true } }));
    ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id === 1) { ws.close(); resolve(d.result?.result?.value); } };
    ws.onerror = reject;
    setTimeout(() => reject(new Error('cdp timeout')), 8000);
  });
}
/** Evaluate in the menu page's tab (the shown one, when more than one has its address). */
async function pageEval(js) {
  const all = (await targets()).filter((t) => t.type === 'page' && t.url.startsWith(`http://localhost:${PORT}/${M}`));
  if (!all.length) throw new Error('no menu page target');
  for (const t of all) {
    if (all.length === 1 || (await evalIn(t, 'document.visibilityState')) === 'visible') return evalIn(t, js);
  }
  return evalIn(all[0], js);
}
const menuEval = (js) => cdp('#menu', js);
/** Screen point of an element of the page (the page fills the window's bottom right: unpinned). */
const at = async (sel, dx = 0) => {
  const g = geo(win());
  const r = JSON.parse(await pageEval(`JSON.stringify((() => { const b = document.querySelector('${sel}').getBoundingClientRect(); return { x: b.x + 12 + ${dx}, y: b.y + b.height / 2, w: innerWidth, h: innerHeight }; })())`));
  return { x: Math.round(g.x + g.w - r.w + r.x), y: Math.round(g.y + g.h - r.h + r.y) };
};
const rightClick = async (p) => { sh(`xdotool mousemove ${p.x} ${p.y}`); await sleep(120); sh('xdotool click 3'); };
const waitMenu = () => until(() => menuWin(), 'the menu window', 3000);
const waitGone = () => until(() => !menuWin(), 'the menu to close', 3000);
const ids = async () => JSON.parse(await menuEval(`JSON.stringify([...document.querySelectorAll('[role=menuitem]')].map(b => b.dataset.id))`));
/** Open the menu on `sel` and return its item ids. */
async function openOn(sel, dx = 0) {
  await rightClick(await at(sel, dx));
  await waitMenu();
  await sleep(250);
  return ids();
}
/** A real click on menu item `id`. */
async function choose(id) {
  const g = geo(menuWin());
  const r = JSON.parse(await until(() => menuEval(`(() => { const e = document.querySelector('[data-id="${id}"]'); if (!e) return ''; const b = e.getBoundingClientRect(); return JSON.stringify([b.x + b.width / 2, b.y + b.height / 2]); })()`), `menu item ${id}`, 3000));
  sh(`xdotool mousemove ${Math.round(g.x + r[0])} ${Math.round(g.y + r[1])}`);
  await sleep(150);
  sh('xdotool click 1');
  await waitGone();
  await sleep(400);
}
/** After a save the sidebar peeks for the landing: the pointer leaves it and it closes. */
const clear = async () => { const g = geo(win()); sh(`xdotool mousemove ${g.x + g.w - 200} ${g.y + g.h - 150}`); await sleep(3200); };
/** After a Rimba stopped: wait until nothing answers on the DevTools port any more. */
const portFree = () => until(async () => { try { await targets(); return false; } catch { return true; } }, 'the DevTools port to be free', 15000);
/** Every mapped window under the root, as "id=name" (Chromium's bubble would be a new one). */
const allWindows = () => sh(`xwininfo -root -tree | grep -E '^ +0x' | grep -v 'has no name' | awk '{id=$1; $1=""; print id "=" $0}' | sed 's/= *"/=/; s/":.*//'`).split('\n').filter(Boolean);
const key = async (k) => { sh(`xdotool key ${k}`); await sleep(200); };
const clip = () => sh('xclip -o -selection clipboard 2>/dev/null || true');
const has = (list, want) => want.every((w) => list.includes(w));
const lacks = (list, no) => no.every((w) => !list.includes(w));
const shot = (name) => SHOTS && sh(`magick import -window root ${join(SHOTS, name)}`);
const PAGE = ['print', 'screenshot', 'source', 'inspect'];
const ROW = ['back', 'forward', 'reload', 'page.box'];

try {
  await until(async () => (await webPages()).length === 1, 'page', 30000);
  // The menu's page is made at the first right-click (run 2026-12-03-lighter-faster).
  await until(() => targets().then((t) => t.some((x) => x.url.includes('#sidebar'))), 'the sidebar', 15000);
  await sleep(2000);
  // The Shelf reports where a throw lands once the sidebar has shown it: shown pinned, then unpinned.
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
  await bridge('sidebar.pin', { on: '0' }); await sleep(800);

  // ---- G-01: the groups for each target
  const onPage = await openOn('#blank');
  check('G-01 page: icon row and page items, nothing else', has(onPage, [...ROW, ...PAGE]) && lacks(onPage, ['link.tab', 'image.box', 'cut', 'search']), onPage.join(','));
  check('G-10 roles: a menu of menuitems', (await menuEval(`document.querySelector('[role=menu]') && document.querySelectorAll('[role=menu] [role=menuitem]').length`)) === onPage.length);
  shot('menu-page.png');
  await key('Escape'); await waitGone();
  check('G-06 Esc closes it', !menuWin());

  const onLink = await openOn('#a');
  check('G-01 link: open, copy, save to Box', has(onLink, ['link.tab', 'link.copy', 'link.box', ...ROW, ...PAGE]), onLink.join(','));
  // ---- G-02: Copy link address
  const winsBefore = allWindows();
  await choose('link.copy');
  check('G-02 Copy link puts that address on the clipboard', clip() === `http://localhost:${PORT}/other.html`, clip());
  // ---- G-16: Rimba's toast says it; no Chromium bubble
  const toastText = await cdp('#toast', `document.querySelector('.toast__t')?.textContent`);
  const added = allWindows().filter((w) => !winsBefore.includes(w) && !/^Rimba /.test(w.split('=')[1] || ''));
  shot('menu-link-copied.png');
  check('G-16 "Link copied" is Rimba\'s toast, no other window appeared', toastText === 'Link copied' && added.length === 0, `toast=${toastText} new windows=${JSON.stringify(added)}`);

  const onImg = await openOn('#big');
  check('G-01 image: open, copy, address, Box', has(onImg, ['image.tab', 'image.copy', 'image.copyurl', 'image.box']), onImg.join(','));
  await key('Escape'); await waitGone();

  await pageEval(`(() => { const r = document.createRange(); r.selectNodeContents(document.getElementById('p')); getSelection().removeAllRanges(); getSelection().addRange(r); })()`);
  const onSel = await openOn('#p');
  const searchLabel = await menuEval(`document.querySelector('[data-id=search]')?.textContent`);
  check('G-01 selection: copy, search for, save text', has(onSel, ['copy', 'search', 'text.box']) && /Selectable words/.test(searchLabel || ''), `${onSel.join(',')} | ${searchLabel}`);
  await choose('copy');
  check('G-01 selection Copy copies it', clip().startsWith('Selectable words'), clip());

  await pageEval(`(() => { const f = document.getElementById('f'); f.focus(); f.setSelectionRange(0, 5); })()`);
  const onField = await openOn('#f');
  check('G-01 field: cut, copy, paste, select all', has(onField, ['cut', 'copy', 'paste', 'selectall']) && lacks(onField, ['search', 'link.tab']), onField.join(','));
  shot('menu-field.png');
  // ---- G-04: Copy, Paste, Select all in a field
  await choose('copy');
  check('G-04 Copy in a field copies the selected text', clip() === 'hello', clip());
  // A right-click in a field puts the caret where it is (at the end here).
  await pageEval(`(() => { const f = document.getElementById('f'); f.value = 'x '; f.focus(); f.setSelectionRange(2, 2); })()`);
  await openOn('#f', 200);
  await choose('paste');
  const pasted = await pageEval(`document.getElementById('f').value`);
  check('G-04 Paste in a field pastes', pasted === 'x hello', pasted);
  await openOn('#f', 200);
  await choose('selectall');
  const sel = await pageEval(`(() => { const f = document.getElementById('f'); return [f.selectionStart, f.selectionEnd, f.value.length].join(','); })()`);
  check('G-04 Select all selects the field', sel === '0,7,7', sel);
  // ---- G-06: the page gets keys again after the menu closed
  await pageEval(`(() => { const f = document.getElementById('f'); f.value = ''; f.focus(); log.keys = ''; })()`);
  await openOn('#f'); await key('Escape'); await waitGone();
  await key('k'); await key('o');
  const typed = await pageEval(`document.getElementById('f').value`);
  check('G-06 after Esc the page gets keys again', typed === 'ko', typed);

  // ---- G-02: Save image to Box saves that picture
  const before = dbRows(h.data, 'SELECT count(*) FROM box_items')[0][0];
  const startFlyer = logText(h).split('\n').filter((l) => l.startsWith('[flyer] throw from')).length;
  const imgAt = await at('#big');
  await openOn('#big');
  await choose('image.box');
  await until(() => dbRows(h.data, 'SELECT count(*) FROM box_items')[0][0] > before, 'the saved picture', 8000);
  const row = dbRows(h.data, "SELECT kind, image FROM box_items ORDER BY id DESC LIMIT 1")[0];
  const dims = row[1] ? sh(`identify -format %wx%h ${join(h.data, 'rimba/box', row[1])}`) : '';
  check('G-02 Save image to Box saves that picture (120x80, not the 64x64 one)', row[0] === 'image' && dims === '120x80', `${row} ${dims}`);
  // ---- G-03: the throw starts at the click
  await sleep(150);
  shot('menu-throw.png');
  const flyLine = logText(h).split('\n').filter((l) => l.startsWith('[flyer] throw from'))[startFlyer] || '';
  const [fx, fy] = (/from (-?\d+),(-?\d+)/.exec(flyLine) || []).slice(1).map(Number);
  check('G-03 the throw starts at the right-click point', Math.abs(fx - imgAt.x) <= 3 && Math.abs(fy - imgAt.y) <= 3, `${flyLine} vs ${imgAt.x},${imgAt.y}`);
  await clear();

  // ---- Save link / text / page to Box, screenshot
  const n0 = dbRows(h.data, 'SELECT count(*) FROM box_items')[0][0];
  await openOn('#a'); await choose('link.box');
  await until(() => dbRows(h.data, 'SELECT count(*) FROM box_items')[0][0] > n0, 'the saved link', 9000);
  const link = dbRows(h.data, 'SELECT kind, url FROM box_items ORDER BY id DESC LIMIT 1')[0];
  check('Save link to Box saves that link', link[0] === 'link' && link[1] === `http://localhost:${PORT}/other.html`, String(link));
  await clear();
  await pageEval(`(() => { const r = document.createRange(); r.selectNodeContents(document.getElementById('p')); getSelection().removeAllRanges(); getSelection().addRange(r); })()`);
  await openOn('#p'); await choose('text.box');
  const quote = await until(() => { const r = dbRows(h.data, 'SELECT kind, text FROM box_items ORDER BY id DESC LIMIT 1')[0]; return r[0] === 'quote' && r; }, 'the quote', 5000).catch(() => null);
  check('Save text to Box saves the selection', quote && quote[1].startsWith('Selectable words'), String(quote));
  await clear();
  await pageEval('getSelection().removeAllRanges()');
  await openOn('#blank'); await choose('screenshot');
  const shotRow = await until(() => { const r = dbRows(h.data, 'SELECT kind, title, image FROM box_items ORDER BY id DESC LIMIT 1')[0]; return /^Screenshot/.test(r[1]) && r; }, 'the screenshot', 8000).catch(() => null);
  const shotDims = shotRow ? sh(`identify -format %wx%h ${join(h.data, 'rimba/box', shotRow[2])}`) : '';
  check('Take screenshot saves the visible page to the Box as a picture', !!shotRow && /^\d+x\d+$/.test(shotDims), `${shotRow} ${shotDims}`);
  await clear();

  // The page button: the address the page is at now, whole, also after a link that was stopped.
  await pageEval(`history.pushState({}, '', '/m.html?video=vi203&list=ls05#t')`); await sleep(400);
  await pageEval(`setTimeout(() => { location.href = '/hang'; setTimeout(() => window.stop(), 700); }, 50); 1`); await sleep(1500);
  await openOn('#blank'); await choose('page.box');
  const pg = await until(() => { const r = dbRows(h.data, 'SELECT kind, url FROM box_items ORDER BY id DESC LIMIT 1')[0]; return r[0] === 'page' && r; }, 'the saved page', 6000).catch(() => null);
  check('Save page to Box keeps the whole address, also after a stopped link', pg?.[1] === `http://localhost:${PORT}/m.html?video=vi203&list=ls05#t`, `${pg}`);
  await clear();
  await pageEval('history.back()'); await sleep(500);

  // ---- G-04: Back and Reload
  await pageEval(`history.pushState({}, '', '/m.html?n=2')`);
  await sleep(300);
  await openOn('#blank'); await choose('back');
  await sleep(500);
  const back = await pageEval('location.search');
  check('G-04 Back goes back in history', back === '', back);
  await pageEval('window.marker = 1');
  await openOn('#blank'); await choose('reload');
  await until(async () => (await pageEval('typeof window.marker').catch(() => '')) === 'undefined', 'the reload', 8000).catch(() => {});
  check('G-04 Reload reloads the page', (await pageEval('typeof window.marker')) === 'undefined');
  await sleep(800);

  // ---- G-02: Open link in new tab
  await openOn('#a'); await choose('link.tab');
  const opened = await until(async () => (await webPages()).find((t) => t.url.endsWith('/other.html')), 'the new tab', 8000).catch(() => null);
  check('G-02 Open link in new tab opens that link', !!opened, (await webPages()).map((t) => t.url).join(' '));

  // ---- G-04: View page source and Inspect
  const idsBefore = rustTabs(h).order;
  await openOn('#blank'); await choose('source');
  const src = await until(async () => (await targets()).find((t) => t.url.startsWith('view-source:')), 'a view-source tab', 8000).catch(() => null);
  check('G-04 View page source opens the source', !!src, (await targets()).map((t) => t.url).join(' '));
  // Closed again: its address has the page's in it.
  for (const id of rustTabs(h).order) if (!idsBefore.includes(id)) await bridge('tab.close', { id: String(id) });
  await until(async () => !(await targets()).some((t) => t.url.startsWith('view-source:')), 'the source tab to close', 5000);
  // Back to the menu page's tab (the source opened in front).
  await until(async () => (await webPages()).some((t) => t.url.includes(M)), 'the page', 3000);
  const tabsNow = await sidebarTabs();
  const mainTab = [tabsNow.find((t) => /Menu page/.test(t.title))?.id, 'Menu page'];
  if (!mainTab[0]) throw new Error('no Menu page tab: ' + JSON.stringify(tabsNow));
  await bridge('tab.activate', { id: String(mainTab[0]) }); await sleep(1200);
  // ---- G-05: near the right and bottom edges it stays inside the window
  const g = geo(win());
  for (const [name, p] of [['right', { x: g.x + g.w - 16, y: g.y + 200 }], ['bottom', { x: g.x + 500, y: g.y + g.h - 16 }], ['corner', { x: g.x + g.w - 16, y: g.y + g.h - 16 }]]) {
    await rightClick(p); await waitMenu(); await sleep(200);
    const m = geo(menuWin());
    const inside = m.x >= g.x && m.y >= g.y && m.x + m.w <= g.x + g.w && m.y + m.h <= g.y + g.h;
    check(`G-05 near the ${name} edge the menu stays inside the window`, inside, `menu ${m.x},${m.y} ${m.w}x${m.h} window ${g.x},${g.y} ${g.w}x${g.h}`);
    await key('Escape'); await waitGone();
  }

  // ---- G-06: a click outside, the wheel, a tab switch
  await pageEval('log.clicks = 0');
  await openOn('#blank');
  const out = await at('#blank', -150);
  sh(`xdotool mousemove ${out.x} ${out.y}`); await sleep(100); sh('xdotool click 1');
  await waitGone().catch(() => {});
  await sleep(300);
  check('G-06 a click outside closes it and the page gets the click', !menuWin() && (await pageEval('log.clicks')) === 1, `menu=${menuWin()} clicks=${await pageEval('log.clicks')}`);
  await openOn('#blank');
  sh('xdotool click 5'); await waitGone().catch(() => {});
  check('G-06 the wheel on the page closes it', !menuWin());
  await pageEval('scrollTo(0, 0)'); await sleep(300);
  await openOn('#blank');
  const other = rustTabs(h).order.find((id) => id !== mainTab[0]);
  await bridge('tab.activate', { id: String(other) }); await sleep(800);
  check('G-06 a tab switch closes it', !menuWin(), `switched to tab ${other}`);
  await bridge('tab.activate', { id: String(mainTab[0]) }); await sleep(1200);

  // ---- G-07: a page's own menu
  await pageEval('log.own = 0');
  await rightClick(await at('#own')); await sleep(700);
  const own = [menuWin(), await pageEval('log.own')];
  check("G-07 a page's own contextmenu handler keeps it, Rimba's menu does not open", !own[0] && own[1] === 1, `menu=${own[0]} own=${own[1]}`);

  // ---- G-09: fast
  const times = [];
  for (let i = 0; i < 5; i++) {
    const p = await at('#blank', i * 10);
    times.push(+sh(`python3 -I ${join(import.meta.dirname, 'menutime.py')} ${win()} ${p.x} ${p.y}`));
    await sleep(200);
    await key('Escape'); await waitGone();
  }
  const rust = logText(h).split('\n').filter((l) => l.startsWith('[menu] on screen')).map((l) => +/screen (\d+) ms/.exec(l)[1]).slice(-5);
  const median = (a) => [...a].sort((x, y) => x - y)[Math.floor(a.length / 2)];
  check('G-09 right-click to menu on screen under 100 ms (median)', median(times) >= 0 && median(times) < 100, `X button press to the menu's MapNotify: ${times.join(', ')} ms; Rust run_context_menu to mapped: ${rust.join(', ')} ms`);

  // ---- G-10: keyboard
  await pageEval(`location.hash = 'k'`);
  await pageEval(`history.pushState({}, '', '/m.html?n=3')`); await sleep(300);
  await openOn('#blank');
  await key('Down');
  const first = await menuEval('document.activeElement?.dataset.id');
  await key('Down');
  const second = await menuEval('document.activeElement?.dataset.id');
  await key('Up');
  const back1 = await menuEval('document.activeElement?.dataset.id');
  await key('v');
  const letter = await menuEval('document.activeElement?.dataset.id');
  check('G-10 arrows move through the items, a letter jumps to its item', first === 'back' && second === 'reload' && back1 === 'back' && letter === 'source', `${first} ${second} ${back1} ${letter}`);
  await key('Up'); await key('Up'); await key('Up'); await key('Up');
  for (let i = 0; i < 20 && (await menuEval('document.activeElement?.dataset.id')) !== 'back'; i++) await key('Down');
  await key('Return'); await waitGone();
  await sleep(500);
  check('G-10 Enter picks the item (Back)', (await pageEval('location.search')) === '', await pageEval('location.href'));

  // ---- Print (Chromium's print preview over the page) and the Ctrl+P the menu shows
  await pageEval('getSelection().removeAllRanges()');
  const printing = async () => (await targets()).some((t) => t.url.startsWith('chrome://print'));
  await openOn('#blank'); await choose('print');
  const shown = await until(printing, 'print preview', 8000).catch(() => false);
  shot('menu-print.png');
  await key('Escape');
  const gone = await until(async () => !(await printing()), 'print preview to close', 5000).catch(() => false);
  check('Print opens the print preview, Esc closes it', shown && gone);
  const p0 = await at('#blank'); sh(`xdotool mousemove ${p0.x} ${p0.y}`); await sleep(100); sh('xdotool click 1'); await sleep(300);
  await key('ctrl+p');
  const byKey = await until(printing, 'print preview from Ctrl+P', 8000).catch(() => false);
  await key('Escape');
  await until(async () => !(await printing()), 'print preview to close', 5000).catch(() => {});
  check('the Ctrl+P shown next to Print opens it too', byKey);
  const again = await openOn('#blank').then(() => true, () => false);
  check('after printing the page has its menu again', again);
  if (again) { await key('Escape'); await waitGone(); }

  // ---- Spelling: what Chromium's model holds for a misspelled word (recorded)
  await pageEval(`(() => { const t = document.getElementById('sp'); t.focus(); t.setSelectionRange(1, 1); })()`);
  await sleep(1500);
  await openOn('#sp', 6);
  const spell = await ids();
  console.log('SPELLING', spell.filter((i) => i.startsWith('spell:') || i === 'adddict').join(',') || 'no suggestions', '|', logText(h).split('\n').filter((l) => l.startsWith('[menu] right-click') && /editable=1/.test(l)).at(-1)?.slice(0, 400));
  await key('Escape'); await waitGone();

  // ---- G-08: Translate is offered only where Chromium's model has it: a French page
  await bridge('tab.open', { url: `http://localhost:${PORT}/fr.html` });
  await until(async () => (await webPages()).some((t) => t.url.endsWith('/fr.html')), 'the French page', 8000);
  await sleep(2500);
  const gf = geo(win());
  await rightClick({ x: gf.x + gf.w - 300, y: gf.y + gf.h - 200 }); await waitMenu(); await sleep(250);
  const frIds = await ids();
  const frModel = logText(h).split('\n').filter((l) => l.startsWith('[menu] right-click')).at(-1) || '';
  shot('menu-french.png');
  await key('Escape'); await waitGone();
  check('G-08 Translate shows exactly when Chromium\'s model has it', frIds.includes('translate') === /50161=/.test(frModel), `French page: ${frIds.includes('translate') ? 'Translate shown' : 'no Translate'}; model: ${frModel.replace(/^.*model: /, '').slice(0, 300)}`);
  const fr = rustTabs(h).order.find((id) => !rustTabs(h).order.slice(0, -1).includes(id));
  if (fr && fr !== mainTab[0]) await bridge('tab.close', { id: String(fr) });
  await bridge('tab.activate', { id: String(mainTab[0]) }); await sleep(1200);

  // ---- G-13: Save page as and Save image as write the chosen file
  rmSync(ANSWER, { force: true });
  await openOn('#blank'); await choose('saveas');
  const savedPage = await until(() => existsSync(ANSWER) && /Menu page/.test(readFile(ANSWER, 'utf8')) && 'ok', 'the saved page', 15000).catch(() => false);
  check('G-13 Save page as writes the page to the chosen file', !!savedPage, existsSync(ANSWER) ? readFile(ANSWER, 'utf8').slice(0, 80) : 'no file');
  await sleep(800);
  rmSync(ANSWER, { force: true }); rmSync(ANSWER.replace(/\.html$/, '_files'), { recursive: true, force: true });
  await openOn('#big'); await choose('image.saveas');
  // Windows: Chromium shows the system's own dialog for a picture and for a page's file field.
  const native = async (what, title) => {
    const d = await until(() => sh(`xdotool search --onlyvisible --name "^${title}$" || true`), 'the dialog', 10000).catch(() => '');
    check(`${what}: Windows' own dialog opens`, !!d);
    await sleep(500); sh('xdotool key Escape'); await sleep(1200);
  };
  if (skipWin('G-13 Save image as writes that picture to the chosen file', 'no test answer for a system dialog')) await native('Save image as', 'Save As');
  else {
    const savedImg = await until(() => existsSync(ANSWER) && sh(`identify -format %wx%h ${ANSWER} 2>/dev/null || true`) === '120x80' && 'ok', 'the saved picture', 15000).catch(() => false);
    check('G-13 Save image as writes that picture to the chosen file', !!savedImg, existsSync(ANSWER) ? sh(`identify -format '%m %wx%h' ${ANSWER} 2>&1 || true`) : 'no file');
  }
  await sleep(800);
  // ---- G-14: a page's file input gets the chosen file
  const up = await at('#up', 20);
  sh(`xdotool mousemove ${up.x} ${up.y}`); await sleep(150); sh('xdotool click 1');
  if (skipWin('G-14 a page\'s <input type=file> gets the chosen file', 'no test answer for a system dialog')) await native('A page\'s file field', 'Open');
  else {
    const upName = await until(async () => (await pageEval(`document.getElementById('up').files[0]?.name || ''`)) || false, 'the uploaded file', 8000).catch(() => '');
    check('G-14 a page\'s <input type=file> gets the chosen file', upName === 'answer.html', `files[0].name=${upName}`);
  }
  // ---- Screenshot to a file
  rmSync(ANSWER, { force: true });
  await openOn('#blank'); await choose('screenshot.file');
  const shotFile = await until(() => existsSync(ANSWER) && sh(`identify -format %m ${ANSWER} 2>/dev/null || true`) === 'PNG' && 'ok', 'the screenshot file', 10000).catch(() => false);
  const shotToast = await cdp('#toast', `document.querySelector('.toast__t')?.textContent`);
  check('Screenshot to a file writes a PNG where chosen', !!shotFile && shotToast === 'Screenshot saved', `${existsSync(ANSWER) ? sh(`identify -format '%m %wx%h' ${ANSWER}`) : 'no file'}; toast=${shotToast}`);
  await clear();

  // ---- G-11: screenshots in light/dark, Green/Monochrome
  if (SHOTS) {
    for (const [theme, palette] of [['light', 'green'], ['dark', 'green'], ['light', 'mono'], ['dark', 'mono']]) {
      await bridge('settings.set', { key: 'theme', value: theme });
      await bridge('settings.set', { key: 'palette', value: palette });
      await sleep(800);
      await pageEval(`(() => { const r = document.createRange(); r.selectNodeContents(document.getElementById('a')); getSelection().removeAllRanges(); })()`);
      await openOn('#a');
      await sleep(300);
      shot(`menu-${theme}-${palette}.png`);
      await key('Escape'); await waitGone();
    }
  }

  // ---- G-04 and G-17: Inspect opens DevTools; closing DevTools leaves the tab, with 2, 3 and 1 tabs
  await bridge('settings.set', { key: 'theme', value: 'light' });
  await bridge('settings.set', { key: 'palette', value: 'green' });
  const devtools = async () => (await targets()).filter((t) => t.url.startsWith('devtools://'));
  const closeDevTools = async () => {
    const main = win();
    const others = sh('xprop -root _NET_CLIENT_LIST').replace(/^[^#]*# ?/, '').split(', ').filter((x) => x.startsWith('0x') && pid(x) === h.proc.pid && x !== main);
    for (const id of others) sh(`python3 -I ${join(import.meta.dirname, 'wmclose.py')} ${id}`);
    await until(async () => (await devtools()).length === 0, 'DevTools to close', 8000);
    await sleep(1500);
  };
  const tabCount = async (n) => {
    for (let i = 0; rustTabs(h).order.length < n && i < 3; i++) { await bridge('tab.open', { url: `http://localhost:${PORT}/other.html?n=${i}` }); await sleep(1500); }
    for (const id of rustTabs(h).order.filter((x) => x !== mainTab[0]).slice(n - 1)) { await bridge('tab.close', { id: String(id) }); await sleep(500); }
    await bridge('tab.activate', { id: String(mainTab[0]) }); await sleep(1500);
  };
  for (const n of [2, 3, 1]) {
    await tabCount(n);
    await openOn('#blank'); await choose('inspect');
    const dt = await until(async () => (await devtools())[0], 'a DevTools target', 8000).catch(() => null);
    if (n === 2) check('G-04 Inspect opens DevTools', !!dt, (await devtools()).map((t) => t.url.slice(0, 60)).join(' '));
    await closeDevTools().catch(() => {});
    const t = rustTabs(h);
    const title = (await sidebarTabs()).find((x) => x.id === mainTab[0])?.title;
    check(`G-17 closing DevTools leaves the inspected tab open (${n} tab${n > 1 ? 's' : ''})`, !!dt && t.order.includes(mainTab[0]) && t.order.length === n && title === 'Menu page', `${JSON.stringify(t)} title=${title}`);
  }
} catch (e) {
  check('ran to the end', false, e.stack);
  if (SHOTS) shot('failed.png');
} finally {
  await stopRimba(h);
}

// ---- G-15: no portal and no test answer: the dialog is cancelled, a toast says so, the page works
try {
  await portFree();
  h = startRimba({ args: [`http://localhost:${PORT}/m.html`], env: NO_BUS });
  await until(async () => (await webPages()).length === 1, 'page', 30000);
  // The menu's page is made at the first right-click (run 2026-12-03-lighter-faster).
  await until(() => targets().then((t) => t.some((x) => x.url.includes('#sidebar'))), 'the sidebar', 15000);
  await sleep(2000);
  await bridge('sidebar.pin', { on: '0' }); await sleep(800);
  await openOn('#blank'); await choose('saveas');
  const t1 = await until(async () => (await cdp('#toast', `document.querySelector('.toast__t')?.textContent`)) === 'No file dialog available' && 'ok', 'the toast', 6000).catch(() => false);
  shot('menu-no-dialog.png');
  const up = await at('#up', 20);
  sh(`xdotool mousemove ${up.x} ${up.y}`); await sleep(150); sh('xdotool click 1'); await sleep(1500);
  // On Windows the page's file field opens Chromium's own dialog: closed again.
  if (WIN) { sh('xdotool key Escape'); await sleep(1000); }
  await pageEval('log.clicks = 0');
  const again = await openOn('#blank').then(() => true, () => false);
  if (again) { await key('Escape'); await waitGone(); }
  const p = await at('#blank'); sh(`xdotool mousemove ${p.x} ${p.y}`); await sleep(100); sh('xdotool click 1'); await sleep(400);
  const clicks = await pageEval('log.clicks');
  check('G-15 with no file dialog the request is cancelled, a toast says so, the page keeps working', !!t1 && again && clicks === 1, `toast=${!!t1} menu again=${again} clicks=${clicks} log: ${logText(h).split('\n').filter((l) => l.startsWith('[chooser]')).join(' | ').slice(0, 300)}`);
} catch (e) {
  check('G-15 ran to the end', false, e.stack);
} finally {
  await stopRimba(h);
  srv.close();
}
// The portal itself (OpenFile/SaveFile on D-Bus) is checked by tools/e2e/portal-test.sh.


process.exit(results.every((r) => r.ok) ? 0 : 1);
