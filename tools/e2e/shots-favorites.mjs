// Screenshots of the Favorites feature for the report (G-14): the grid with five favorites (one
// shown, one loaded in the background), the +N state, a hovered tile with its x, the Undo toast
// and the command bar with the Favorites tile row, at 1280x800 and 1440x900, light and dark.
// The colour scheme is emulated on the overlay views through DevTools (Xvfb has no desktop
// setting). Display 1440x900 (see run.sh). Usage: OUT=<dir> node shots-favorites.mjs
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, sh, geometry, click, move, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, shot, targets, TMP } from './lib.mjs';

const out = process.env.OUT || '.';
const PORT = 8152;
const plain = (req, res) => {
  const t = new URL(req.url, 'http://x').searchParams.get('t') || 'Page';
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(`<!doctype html><meta charset=utf-8><title>${t}</title><body style="font:18px/1.5 system-ui;margin:0;padding:3rem 4rem;background:#fbfcf8;color:#1d2a20"><h1>${t}</h1><p>A calm page for the screenshots.</p>`);
};
const srv = serve(PORT, { '/plain.html': plain });
const site = (host, t, c) => (c ? `http://${host}.localhost:${PORT}/demo.html?t=${encodeURIComponent(t)}&c=${c}` : `http://${host}.localhost:${PORT}/plain.html?t=${encodeURIComponent(t)}`);
const data = mkdtempSync(join(TMP, 'rimba-shots-fav-'));
const named = (name) => sh(`xdotool search --onlyvisible --name "${name}" 2>/dev/null || true`).split('\n').filter(Boolean)[0] || '';
const mainWin = () => {
  for (const id of sh('xdotool search --onlyvisible --name .').split('\n').filter(Boolean)) {
    if (/^Rimba (command bar|sidebar|drop zone|toast)$/.test(sh(`xdotool getwindowname ${id} 2>/dev/null || true`))) continue;
    const m = /Geometry: (\d+)x(\d+)/.exec(sh(`xdotool getwindowgeometry ${id}`));
    if (m && +m[1] > 400 && +m[2] > 300 && /IsViewable/.test(sh(`xwininfo -id ${id} 2>&1 || true`))) return id;
  }
  throw new Error('no Rimba window');
};
const sb = (e) => cdp('#sidebar', e);
const tileIds = () => sb(`Array.from(document.querySelectorAll('.favs [data-fav]')).map(e => +e.dataset.fav)`);
async function at(selector) {
  const r = await sb(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; })()`);
  const g = geometry(mainWin());
  return { x: Math.round(g.x + r[0] + r[2] / 2), y: Math.round(g.y + r[1] + r[3] / 2) };
}
const tile = (id) => `.favs [data-fav="${id}"] .fav__b`;
const barOpen = () => named('Rimba command bar');
const waitBar = () => until(() => barOpen(), 'the bar', 4000);
const quit = async (h) => { const t0 = Date.now(); await bridge('window.close'); while (Date.now() - t0 < 20000 && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200); };

// DevTools sessions kept open, one per overlay view, to emulate the colour scheme.
const sessions = [];
async function attach() {
  sessions.length = 0;
  for (const m of ['#sidebar', '#cmdbar', '#toast']) {
    const t = (await targets()).find((x) => x.url.includes(m));
    const ws = new globalThis.WebSocket(t.webSocketDebuggerUrl);
    await new Promise((r) => (ws.onopen = r));
    sessions.push(ws);
  }
}
let msgId = 0;
const scheme = async (sc) => {
  for (const ws of sessions) {
    const n = ++msgId;
    await new Promise((res) => { const on = (m) => { if (JSON.parse(m.data).id === n) { ws.removeEventListener('message', on); res(); } }; ws.addEventListener('message', on); ws.send(JSON.stringify({ id: n, method: 'Emulation.setEmulatedMedia', params: { features: [{ name: 'prefers-color-scheme', value: sc }] } })); });
  }
  await sleep(400);
};

let h;
try {
  // ---- first run: five favorites and three normal tabs, then quit so every favorite is unloaded
  h = startRimba({ data, args: [site('notes', 'Field notes on tabs', '3b6ea5')] });
  await until(async () => (await sidebarTabs()).length === 1, 'page');
  await sleep(1500);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1000);
  for (const [host, t, c] of [['mail', 'Mail', '2f7d4f'], ['cal', 'Calendar', 'b0612f'], ['code', 'Code review', null], ['radio', 'Radio', '7a4fa3'], ['video', 'Video', null]]) {
    await bridge('tab.open', { url: site(host, t, c) }); await sleep(1700); await bridge('fav.add'); await sleep(700);
  }
  for (const [host, t, c] of [['forest', 'Forest rain, 3 hours', '2f7d4f'], ['guide', 'Tab shortcuts cheat sheet', 'b0612f']]) { await bridge('tab.open', { url: site(host, t, c) }); await sleep(1500); }
  await bridge('tab.activate', { id: String((await sidebarTabs())[0].id) }); await sleep(900);
  await quit(h);
  h = startRimba({ data, log: join(data, 'run2.log') });
  await until(async () => (await sidebarTabs()).length === 3 && (await tileIds()).length === 5, 'restored', 20000);
  await sleep(2000);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
  let ids = await tileIds();
  await click((await at(tile(ids[1]))).x, (await at(tile(ids[1]))).y); await sleep(1800); // Calendar: loaded
  await click((await at(tile(ids[0]))).x, (await at(tile(ids[0]))).y); await sleep(1800); // Mail: shown, Calendar keeps its dot
  await attach();

  const snapAll = async (size) => {
    for (const sc of ['light', 'dark']) {
      await scheme(sc);
      const name = (s) => `${out}/fav-${s}-${size}-${sc}.png`;
      // the grid with five favorites, one shown, one loaded
      move(geometry(mainWin()).x + 700, geometry(mainWin()).y + 500); await sleep(300);
      shot(name('grid'));
      // hover: the x on a tile
      const p = await at(tile(ids[2])); move(p.x, p.y); await sleep(500); shot(name('hover'));
      // the Undo toast (remove the Video favorite, shoot, put it back)
      const last = ids[4];
      await bridge('fav.remove', { id: String(last) }); await until(() => named('Rimba toast'), 'the toast', 3000); await sleep(900);
      shot(name('toast'));
      await cdp('#toast', `document.querySelector('.toast__undo').click(); 1`); await sleep(900);
      // the command bar with the Favorites tile row (the pointer away from the tiles)
      move(geometry(mainWin()).x + 900, geometry(mainWin()).y + 600); await sleep(300);
      sh('xdotool key ctrl+t'); await waitBar(); await sleep(450); shot(name('bar')); sh('xdotool key Escape'); await until(() => !barOpen(), 'bar closed', 3000); await sleep(300);
    }
  };
  const mw = mainWin();
  await snapAll('1280x800');
  await bridge('window.max'); await sleep(1800);
  await snapAll('1440x900');

  // ---- the +N state: nine favorites, two rows of four hold seven and "+2"
  for (const [host, t, c] of [['news', 'News', 'b0612f'], ['docs', 'Docs', null], ['music', 'Music', '7a4fa3'], ['maps', 'Maps', '3b6ea5']]) {
    await bridge('tab.open', { url: site(host, t, c) }); await sleep(1500); await bridge('fav.add'); await sleep(700);
  }
  ids = await tileIds();
  await bridge('tab.activate', { id: String((await sidebarTabs())[0].id) }); await sleep(900);
  for (const size of ['1440x900', '1280x800']) {
    if (size === '1280x800') { await bridge('window.max'); await sleep(1800); }
    for (const sc of ['light', 'dark']) {
      await scheme(sc);
      move(geometry(mainWin()).x + 700, geometry(mainWin()).y + 500); await sleep(300);
      shot(`${out}/fav-more-${size}-${sc}.png`);
    }
  }
  // G-14 measures: the column rule, square tiles, two rows and a +N tile
  const m = await sb(`(() => { const g = document.querySelector('.favs'); const t = Array.from(g.querySelectorAll('.fav')); const rs = t.map((e) => e.getBoundingClientRect()); const rows = new Set(rs.map((r) => Math.round(r.top))); return { cols: getComputedStyle(g).gridTemplateColumns.split(' ').length, rule: getComputedStyle(g).gridTemplateColumns, tiles: t.length, rows: rows.size, square: rs.every((r) => Math.abs(r.width - r.height) < 1), minW: Math.min(...rs.map((r) => r.width)), more: g.querySelector('.fav--more')?.textContent.trim() }; })()`);
  check('G-14 the grid has at most two rows of square tiles (min 48 px) and a +N tile for the rest', m.rows === 2 && m.square && m.minW >= 48 && /^\+\d+$/.test(m.more ?? '') && m.tiles === m.cols * 2, JSON.stringify(m));
  // expanded: click +N
  const more = await at('.fav--more .fav__b'); await click(more.x, more.y); await sleep(500);
  const ex = await sb(`(() => { const g = document.querySelector('.favs'); return { tiles: g.querySelectorAll('[data-fav]').length, more: g.querySelector('.fav--more .fav__b')?.getAttribute('aria-expanded') }; })()`);
  check('G-14 +N expands in place to show every favorite, and collapses again', ex.tiles === 9 && ex.more === 'true', JSON.stringify(ex));
  for (const sc of ['light', 'dark']) { await scheme(sc); shot(`${out}/fav-expanded-1280x800-${sc}.png`); }
  const back = await at('.fav--more .fav__b'); await click(back.x, back.y); await sleep(400);
  check('G-14 ...and collapses again', (await sb(`document.querySelectorAll('.favs [data-fav]').length`)) === 7);
  for (const ws of sessions) ws.close();
  console.log('shots written to', out, '; nine favorites:', ids.length);
} catch (e) { console.log('FAIL script error —', e.message, e.stack?.split('\n')[1] ?? ''); } finally { try { await stopRimba(h); } catch {} srv.close(); }
