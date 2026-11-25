// Screenshots for the report: the sidebar with tabs and the new-tab state, at 1280x800 and
// 1440x900, light and dark (the colour scheme is emulated on the sidebar through DevTools, since
// Xvfb has no desktop setting). Usage: OUT=<dir> node shots.mjs   (see run.sh, display 1440x900)
import { sleep, cdp, sh, windowId, geometry, click, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, shot, targets } from './lib.mjs';
const out = process.env.OUT || '.';
const srv = serve(8130);
const d = (t, c) => `http://localhost:8130/demo.html?t=${encodeURIComponent(t)}&c=${c}`;
const h = startRimba({ args: [d('Moss, a field guide', '2f7d4f')] });
const withScheme = async (scheme, fn) => {
  const t = (await targets()).find((x) => x.url.includes('#sidebar'));
  const ws = new globalThis.WebSocket(t.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  ws.send(JSON.stringify({ id: 1, method: 'Emulation.setEmulatedMedia', params: { features: [{ name: 'prefers-color-scheme', value: scheme }] } }));
  await new Promise((r) => (ws.onmessage = r));
  await sleep(600);
  try { return await fn(); } finally { ws.close(); }
};
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  await sleep(1500);
  for (const [t, c] of [['Fedora Kinoite docs', '3b6ea5'], ['A very long tab title that keeps going until it must be cut with an ellipsis', 'b0612f'], ['Forest rain, 3 hours', '7a4fa3'], ['Tropical rainforest', '2f7d4f'], ['Rimba roadmap', '555555']]) {
    await bridge('tab.open', { url: d(t, c) }); await sleep(1500);
  }
  await bridge('tab.activate', { id: '3' }); await sleep(800);
  const g0 = geometry(windowId());
  await click(g0.x + 900, g0.y + 500); sh('xdotool key ctrl+s'); await sleep(1500);
  for (const [w, label] of [[1280, '1280x800'], [1440, '1440x900']]) {
    if (w === 1440) { await bridge('window.max'); await sleep(1500); }
    for (const scheme of ['light', 'dark']) {
      await withScheme(scheme, async () => { shot(`${out}/shot-tabs-${label}-${scheme}.png`); });
    }
  }
  await bridge('window.max'); await sleep(1200); // back to 1280x800
  // the new-tab state
  for (const id of (await sidebarTabs()).map((t) => t.id)) { await bridge('tab.close', { id: String(id) }); await sleep(500); }
  await sleep(2500);
  for (const [w, label] of [[1280, '1280x800'], [1440, '1440x900']]) {
    if (w === 1440) { await bridge('window.max'); await sleep(1500); }
    for (const scheme of ['light', 'dark']) {
      await withScheme(scheme, async () => { shot(`${out}/shot-newtab-${label}-${scheme}.png`); });
    }
  }
  console.log('shots written to', out);
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
