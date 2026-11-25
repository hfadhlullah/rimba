// Screenshots of the command bar for the report: empty, typing (every group), "Go to", "No matches"
// and here mode, at 1280x800 and 1440x900, light and dark. The colour scheme is emulated on the
// bar's view through DevTools (Xvfb has no desktop setting). Display 1440x900 (see run.sh).
// Usage: OUT=<dir> node shots-cmdbar.mjs
import { sleep, cdp, sh, geometry, click, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, shot, targets } from './lib.mjs';
const out = process.env.OUT || '.';
const srv = serve(8143);
const d = (t, c) => `http://localhost:8143/demo.html?t=${encodeURIComponent(t)}&c=${c}`;
const h = startRimba({ args: [d('Rimba field guide', '2f7d4f')] });
const barOpen = () => sh('xdotool search --onlyvisible --name "Rimba command bar" 2>/dev/null || true').split('\n').filter(Boolean)[0];
const type = (t) => sh(`xdotool type --delay 15 -- "${t}"`);
const mainWin = () => {
  for (const id of sh('xdotool search --onlyvisible --name .').split('\n').filter(Boolean)) {
    if (/^Rimba (command bar|sidebar|drop zone)$/.test(sh(`xdotool getwindowname ${id} 2>/dev/null || true`))) continue;
    const m = /Geometry: (\d+)x(\d+)/.exec(sh(`xdotool getwindowgeometry ${id}`));
    if (m && +m[1] > 400 && +m[2] > 300 && /IsViewable/.test(sh(`xwininfo -id ${id} 2>&1 || true`))) return id;
  }
  throw new Error('no Rimba window');
};
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  // pages that stay in history only: visited, then closed
  for (const [t, c] of [['Tab groups explained', '3b6ea5'], ['Reopen a closed tab', 'b0612f'], ['Table of contents', '555555']]) {
    await bridge('tab.open', { url: d(t, c) }); await sleep(1500);
    await bridge('tab.close', { id: String(Math.max(...(await sidebarTabs()).map((x) => x.id))) }); await sleep(700);
  }
  for (const [t, c] of [['Field notes on tabs', '3b6ea5'], ['Tab shortcuts cheat sheet', 'b0612f'], ['Forest rain, 3 hours', '7a4fa3'], ['Tropical rainforest', '2f7d4f']]) {
    await bridge('tab.open', { url: d(t, c) }); await sleep(1500);
  }
  await bridge('tab.activate', { id: String((await sidebarTabs())[2].id) }); await sleep(900);
  const bt = (await targets()).find((x) => x.url.includes('#cmdbar'));
  const ws = new globalThis.WebSocket(bt.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0;
  const call = (method, params) => new Promise((res) => { const n = ++id; const on = (m) => { if (JSON.parse(m.data).id === n) { ws.removeEventListener('message', on); res(); } }; ws.addEventListener('message', on); ws.send(JSON.stringify({ id: n, method, params })); });
  const scheme = (s) => call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: s }] });
  const open = async (key) => { sh(`xdotool key ${key}`); await until(() => barOpen(), 'the bar', 4000); await sleep(350); };
  const shut = async () => { sh('xdotool key Escape'); await until(() => !barOpen(), 'closed', 4000); await sleep(250); };
  const g0 = geometry(mainWin());
  await click(g0.x + 900, g0.y + 500); await sleep(300);
  for (const [w, size] of [[1280, '1280x800'], [1440, '1440x900']]) {
    if (w === 1440) { await bridge('window.max'); await sleep(1800); await click(geometry(mainWin()).x + 900, geometry(mainWin()).y + 500); await sleep(300); }
    for (const sc of ['light', 'dark']) {
      await scheme(sc); await sleep(400);
      const name = (s) => `${out}/cmdbar-${s}-${size}-${sc}.png`;
      await open('ctrl+t'); shot(name('empty')); await shut();
      await open('ctrl+t'); type('tab'); await sleep(500); shot(name('typing')); await shut();
      await open('ctrl+t'); type('tab-page.html'); await sleep(500); shot(name('goto')); await shut();
      await open('ctrl+l'); await sleep(300); shot(name('here'));
      // No matches: this address unchanged and no open tab to match (the list emptied for the shot).
      await call('Runtime.evaluate', { expression: "window.rimba.emit('tabs.list', { active: null, tabs: [] }); 1" }); await sleep(500);
      shot(name('nomatches')); await shut();
      await bridge('tab.activate', { id: String((await sidebarTabs())[2].id) }); await sleep(300);
    }
  }
  ws.close();
  console.log('shots written to', out);
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
