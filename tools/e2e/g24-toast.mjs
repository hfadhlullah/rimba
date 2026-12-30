// G-05 (timing), G-09 (never listed), G-12 (never takes the keyboard) of phase 4: the toast window.
// It is shown by removing a favorite (text and Undo) and by a refused duplicate (text only).
//  - where it sits: bottom centre of the tab window, one line plus Undo; it follows the window and
//    stays out of the taskbar and pager;
//  - the keyboard stays in the page while it shows, and after a click on Undo;
//  - 6 s with Undo (3 s without), measured; a newer toast replaces an older one and the older
//    one's timer does not hide it; fullscreen hides it.
// Usage: node g24-toast.mjs     (see run.sh)
import { mkdtempSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { panelRect } from './panel-lib.mjs';
import { WIN, sleep, cdp, sh, geometry, click, check, startRimba, stopRimba, until, serve, bridge, sidebarTabs, targets, ROOT, TMP } from './lib.mjs';

const PORT = 8151;
const page = (req, res) => {
  const n = new URL(req.url, 'http://x').searchParams.get('name');
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(`<!doctype html><meta charset=utf-8><title>Tab ${n}</title><h1>Tab ${n}</h1><input id=field autofocus><script>window.__keys=[];addEventListener('keydown',e=>window.__keys.push(e.key),true);</script>`);
};
const srv = serve(PORT, { '/page.html': page });
const normal = (n) => `http://localhost:${PORT}/page.html?name=${n}`;
const favUrl = (n) => `http://${n.toLowerCase()}.localhost:${PORT}/page.html?name=${n}`;
const data = mkdtempSync(join(TMP, 'rimba-g24-'));
const named = (name) => sh(`xdotool search --onlyvisible --name "${name}" 2>/dev/null || true`).split('\n').filter(Boolean)[0] || '';
const toastWin = () => named('Rimba toast');
const mainWin = () => {
  for (const id of sh('xdotool search --onlyvisible --name .').split('\n').filter(Boolean)) {
    if (/^Rimba (command bar|sidebar|drop zone|toast)$/.test(sh(`xdotool getwindowname ${id} 2>/dev/null || true`))) continue;
    const m = /Geometry: (\d+)x(\d+)/.exec(sh(`xdotool getwindowgeometry ${id}`));
    if (m && +m[1] > 400 && +m[2] > 300 && /IsViewable/.test(sh(`xwininfo -id ${id} 2>&1 || true`))) return id;
  }
  throw new Error('no Rimba window');
};
const rows = () => sidebarTabs();
const rowId = async (n) => (await rows()).find((t) => t.title === `Tab ${n}`)?.id;
const favIds = () => cdp('#sidebar', `Array.from(document.querySelectorAll('.favs [data-fav]')).map(e => +e.dataset.fav)`);
const toastText = () => cdp('#toast', `document.querySelector('.toast__t')?.textContent ?? ''`);
const focused = () => sh('xdotool getwindowfocus getwindowname 2>/dev/null || true');
const keyCount = (n) => cdp(`name=${n}`, 'window.__keys.length');
const typed = async (n, count = 3) => { const b = await keyCount(n); for (let i = 0; i < count; i++) { sh('xdotool key z'); await sleep(60); } await sleep(250); return (await keyCount(n)) - b; };
// The toast is centred over the page area right of a pinned sidebar's strip (panel + inset + 24 px).
// The toast is centred over the page card: pinned, 8 px from the window's edges and 8 px right of the sidebar.
const areaCentre = async (gm) => { const left = Math.min(320, Math.max(240, Math.floor(gm.w / 5))) + 16; return gm.x + left + (gm.w - left - 8) / 2; };
const waitToast = () => until(() => toastWin(), 'the toast', 3000);
const goneAfter = async (limit) => { const t0 = Date.now(); while (Date.now() - t0 < limit) { if (!toastWin()) return Date.now() - t0; await sleep(50); } return -1; };
let h;
try {
  h = startRimba({ data, args: [normal('A')] });
  await until(async () => (await sidebarTabs()).length === 1, 'page A');
  await sleep(1500);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1000);
  for (const n of ['FA', 'FB', 'FC']) { await bridge('tab.open', { url: favUrl(n) }); await sleep(1500); await bridge('fav.add'); await sleep(700); }
  await bridge('tab.activate', { id: String(await rowId('A')) }); await sleep(900);
  check('setup: three favorites, A shown, no toast window shown', (await favIds()).length === 3 && !toastWin(), `${(await favIds()).length} favorites`);

  // ===== where it is, what it says =====
  const ids = await favIds();
  const t0 = Date.now();
  await bridge('fav.remove', { id: String(ids[0]) });
  await waitToast(); const shownAt = Date.now() - t0;
  await sleep(500);
  const tw = toastWin();
  const gt = panelRect(tw), gm = geometry(mainWin());
  check('G-05 the toast says what was removed and has an Undo button', (await toastText()) === 'Tab FA removed from Favorites' && (await cdp('#toast', `document.querySelector('.toast__undo')?.textContent`)) === 'Undo', await toastText());
  check('G-05 it is one line, a pill as wide as its text, bottom centre of the tab window (centre within 3 px, 24 px above the card bottom)', Math.abs(gt.x + gt.w / 2 - (await areaCentre(gm))) <= 3 && Math.abs(gm.y + gm.h - 32 - (gt.y + gt.h)) <= 2 && gt.w < 380 && gt.w >= 160 && gt.h === 48, `toast ${JSON.stringify(gt)} window ${JSON.stringify(gm)}`);
  check('G-05 one line: the text and the button share a row', await cdp('#toast', `(() => { const t = document.querySelector('.toast__t').getBoundingClientRect(), u = document.querySelector('.toast__undo').getBoundingClientRect(); return Math.abs((t.top + t.bottom) / 2 - (u.top + u.bottom) / 2) < 4 && t.height < 30; })()`));
  const state = sh(`xprop -id ${tw} _NET_WM_STATE`);
  check('G-09 the toast is left out of the taskbar and pager and stacks with its tab window (transient, not above everything)', /SKIP_TASKBAR/.test(state) && /SKIP_PAGER/.test(state) && /window id #/.test(sh(`xprop -id ${tw} WM_TRANSIENT_FOR`)) && !/ABOVE/.test(state), state.trim());
  const clients = sh('xprop -root _NET_CLIENT_LIST').replace(/^[^#]*# */, '').split(/,\s*/).filter(Boolean).map((x) => String(parseInt(x, 16)));
  const taskbar = clients.filter((id) => !/SKIP_TASKBAR/.test(sh(`xprop -id ${id} _NET_WM_STATE 2>&1 || true`))).map((id) => sh(`xdotool getwindowname ${id} 2>/dev/null || true`));
  check('G-09 the taskbar list has only the one Rimba window while the toast shows', taskbar.length === 1 && !taskbar.some((n) => /toast/i.test(n)), taskbar.join(' | '));
  console.log(`   toast shown ${shownAt} ms after the command (includes xdotool polling)`);

  // ===== G-12 the keyboard stays in the page =====
  check('G-12 the X focus is not in the toast window while it shows', !/toast/i.test(focused()), focused());
  check('G-12 typing continues in the page while the toast shows (3 of 3 keys arrive)', (await typed('A', 3)) === 3);
  await sleep(WIN ? 0 : 1500); // asking about windows and typing take that long there already
  const again = await typed('A', 3);
  check('G-12 ...and again 2 s into it', again === 3 && !!toastWin(), `${again} of 3, ${Date.now() - t0} ms after the command`);
  // 6 s with Undo
  const gone = await goneAfter(8000);
  const total = Date.now() - t0;
  check('G-05 the toast goes after 6 s (5.6 to 6.6 s from the command)', total >= 5600 && total <= 6600 && gone >= 0, `gone after ${total} ms`);
  check('G-12 the page still has the keyboard after it went', (await typed('A', 2)) === 2);

  // ===== a newer toast replaces an older one, and the older timer does not hide it =====
  const t1 = Date.now();
  await bridge('fav.remove', { id: String(ids[1]) }); await waitToast(); await sleep(4000);
  await bridge('fav.remove', { id: String(ids[2]) }); await sleep(600);
  check('G-05 a new toast replaces the one shown (one window, the new text)', (await toastText()) === 'Tab FC removed from Favorites' && !!toastWin(), await toastText());
  await sleep(2500); // 7 s after the first one: it would be gone if its timer still ran
  check('G-05 ...the first toast\'s timer does not hide it (still there 2.9 s after the second)', !!toastWin(), `at ${Date.now() - t1} ms`);
  const g2 = await goneAfter(8000);
  check('G-05 ...it goes 6 s after the second', Date.now() - t1 >= 4000 + 5600 && Date.now() - t1 <= 4000 + 6900 && g2 >= 0, `gone after ${Date.now() - t1} ms`);
  check('G-05 the replaced toast\'s Undo is lost: the first removal stays', (await favIds()).length === 0, `${(await favIds()).length} favorites`);

  // ===== a refused duplicate: text only, 3 s =====
  await bridge('tab.open', { url: favUrl('FA') }); await sleep(1500); await bridge('fav.add'); await sleep(800);
  await bridge('tab.open', { url: `http://fa.localhost:${PORT}/page.html?name=FA2` }); await sleep(1500);
  const t2 = Date.now();
  await bridge('fav.add'); await waitToast();
  check('G-05 "Already in Favorites" has no Undo button', (await toastText()) === 'Already in Favorites' && (await cdp('#toast', `document.querySelector('.toast__undo')`)) === null, await toastText());
  const g3 = await goneAfter(5000);
  check('G-05 ...and goes after 3 s', Date.now() - t2 >= 2700 && Date.now() - t2 <= 3700 && g3 >= 0, `gone after ${Date.now() - t2} ms`);

  // ===== follows the window =====
  const idA = String((await favIds())[0]);
  await bridge('fav.remove', { id: idA }); await waitToast(); await sleep(400);
  const wm = mainWin();
  sh(`xdotool windowmove ${wm} 160 90`); await sleep(500);
  let a = panelRect(toastWin()), b = geometry(wm);
  check('G-05 the toast follows a window move', Math.abs(a.x + a.w / 2 - (await areaCentre(b))) <= 3 && Math.abs(b.y + b.h - 32 - (a.y + a.h)) <= 2, `toast ${JSON.stringify(a)} window ${JSON.stringify(b)}`);
  sh(`xdotool windowsize ${wm} 1000 640`); await sleep(700);
  a = panelRect(toastWin()); b = geometry(wm);
  check('G-05 ...and a resize', Math.abs(a.x + a.w / 2 - (await areaCentre(b))) <= 3 && Math.abs(b.y + b.h - 32 - (a.y + a.h)) <= 2, `toast ${JSON.stringify(a)} window ${JSON.stringify(b)}`);

  // ===== Undo by a real click keeps the keyboard in the page =====
  await bridge('tab.activate', { id: String(await rowId('A')) }); await sleep(800);
  const g = geometry(toastWin());
  const ur = await cdp('#toast', `(() => { const r = document.querySelector('.toast__undo').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  await click(g.x + ur[0], g.y + ur[1]); await sleep(1000);
  check('G-12 a click on Undo restores the favorite, closes the toast and the page has the keyboard', (await favIds()).length === 1 && !toastWin() && (await typed('A', 3)) === 3, `${(await favIds()).length} favorites, focus ${focused()}`);

  // ===== fullscreen hides it =====
  await bridge('fav.remove', { id: String((await favIds())[0]) }); await waitToast(); await sleep(300);
  const pt = (await targets()).find((x) => x.type === 'page' && x.url.includes('name=A'));
  const ws = new WebSocket(pt.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression: 'document.documentElement.requestFullscreen()', userGesture: true, awaitPromise: true } }));
  await sleep(1500);
  check('G-05 a page going fullscreen hides the toast', !toastWin(), `toast window ${toastWin()}`);
  ws.send(JSON.stringify({ id: 2, method: 'Runtime.evaluate', params: { expression: 'document.exitFullscreen()', userGesture: true, awaitPromise: true } }));
  await sleep(1200); ws.close();
} catch (e) { console.log('FAIL script error —', e.message, e.stack?.split('\n')[1] ?? ''); } finally { try { await stopRimba(h); } catch {} srv.close(); }
