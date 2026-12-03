// G-83 (run 2026-12-03-lighter-faster, lever 1): every background tab is hidden for Chromium, not
// only unmapped. Five more tabs are opened (each shown, so the ones before go to the background): each must say visibilityState 'hidden'
// and draw no animation frames over 4 s. Switching to one makes it visible and drawing, and the
// tab left behind becomes hidden. Before the fix the background tabs drew 60 frames a second.
import { sleep, cdp, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, results } from './lib.mjs';

const PORT = 8983;
const page = (n) => `<!doctype html><title>H${n}</title><script>window.__raf=0;(function f(){window.__raf++;requestAnimationFrame(f)})()</script>h${n}`;
const routes = {};
for (let n = 0; n < 6; n++) routes[`/h${n}.html`] = (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(page(n)); };
const srv = serve(PORT, routes);
const h = startRimba({ env: { RIMBA_SLEEP_SECS: '600' }, args: [`http://localhost:${PORT}/h0.html`] });
const read = (n) => cdp(`/h${n}.html`, 'JSON.stringify({ v: document.visibilityState, raf: window.__raf })').then(JSON.parse);
try {
  await until(async () => (await webPages()).some((p) => p.url.includes('/h0.html')), 'first tab');
  for (let n = 1; n < 6; n++) await bridge('tab.open', { url: `http://localhost:${PORT}/h${n}.html` });
  await until(async () => (await webPages()).filter((p) => p.url.includes(`:${PORT}/h`)).length === 6, 'six tabs', 20000);
  // tab.open shows each new tab, so the five before the last were hidden by a switch, and the
  // first page too: find the visible one, then every other one must be hidden and still.
  await sleep(2000);
  const a = []; for (let n = 0; n < 6; n++) a.push(await read(n));
  await sleep(4000);
  const b = []; for (let n = 0; n < 6; n++) b.push(await read(n));
  const shown = a.map((x, n) => (x.v === 'visible' ? n : -1)).filter((n) => n >= 0);
  check('exactly one tab is visible', shown.length === 1, JSON.stringify(a.map((x) => x.v)));
  const bg = [0, 1, 2, 3, 4, 5].filter((n) => n !== shown[0]);
  const still = bg.map((n) => `${n}:${b[n].v}/${b[n].raf - a[n].raf}`);
  check('G-01 every background tab is hidden and drew no frames in 4 s', bg.every((n) => b[n].v === 'hidden' && b[n].raf === a[n].raf), still.join(' '));
  check('the shown tab draws (above 100 frames in 4 s)', b[shown[0]].raf - a[shown[0]].raf > 100, String(b[shown[0]].raf - a[shown[0]].raf));
  // Switch to a background tab: it shows and draws, the one left behind hides.
  const tabs = await sidebarTabs();
  const target = bg[0];
  const t = tabs.find((x) => x.title === `H${target}`);
  await bridge('tab.activate', { id: String(t.id) }); await sleep(1500);
  const c0 = await read(target), l0 = await read(shown[0]); await sleep(3000);
  const c1 = await read(target), l1 = await read(shown[0]);
  check('G-02 the tab switched to is visible and drawing', c1.v === 'visible' && c1.raf - c0.raf > 60, `${c1.v} ${c1.raf - c0.raf}`);
  check('G-02 the tab left behind is hidden and still', l1.v === 'hidden' && l1.raf === l0.raf, `${l1.v} ${l1.raf - l0.raf}`);
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
