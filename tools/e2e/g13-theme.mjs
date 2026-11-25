// G-11: the interface follows light and dark without a restart. The sidebar's CSS answers
// prefers-color-scheme; here the setting is changed live with DevTools media emulation (Xvfb has
// no desktop portal), and both looks are captured. The real KDE switch is a human check.
import { sleep, cdp, sh, startRimba, stopRimba, until, serve, webPages, sidebarTabs, check, shot, targets, geometry, windowId } from './lib.mjs';
const out = process.env.OUT || '.';
const srv = serve(8130);
const h = startRimba({ args: ['http://localhost:8130/tab-page.html?name=A'] });
// Emulation lasts as long as the DevTools session: keep it open while reading and shooting.
const withScheme = async (scheme, fn) => {
  const t = (await targets()).find((x) => x.url.includes('#sidebar'));
  const ws = new globalThis.WebSocket(t.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  ws.send(JSON.stringify({ id: 1, method: 'Emulation.setEmulatedMedia', params: { features: [{ name: 'prefers-color-scheme', value: scheme }] } }));
  await new Promise((r) => (ws.onmessage = r));
  await sleep(500);
  try { return await fn(); } finally { ws.close(); }
};
const bg = () => cdp('#sidebar', "getComputedStyle(document.querySelector('.side')).backgroundColor");
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'A');
  await sleep(1500);
  const w = windowId(); const g = geometry(w);
  sh(`xdotool mousemove ${g.x + 700} ${g.y + 400}`); await sleep(200);
  for (const dx of [150, 100, 60, 30, 12, 5, 4, 3]) { sh(`xdotool mousemove ${g.x + dx} ${g.y + 400 + (dx % 3)}`); await sleep(40); }
  await sleep(800);
  const light = await withScheme('light', async () => { const c = await bg(); shot(`${out}/g13-light.png`); return c; });
  const dark = await withScheme('dark', async () => { const c = await bg(); shot(`${out}/g13-dark.png`); return c; });
  const light2 = await withScheme('light', bg);
  check('G-11 the sidebar changes between light and dark live, with no restart', light !== dark && light === light2, `light ${light} dark ${dark} light again ${light2}`);
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
