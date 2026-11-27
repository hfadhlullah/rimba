// G-66: a new tab's page never flashes: no black (an empty window) and no white (Chromium's blank
// first frame) where the page goes, before a dark page shows. The page answers late on purpose.
import { sleep, sh, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, check, results } from './lib.mjs';

const PORT = 8966;
const dark = '<!doctype html><title>Dark</title><body style="margin:0;background:#203040;height:100vh"><h1 style="color:#203040">dark</h1>';
const srv = serve(PORT, {
  '/d.html': (_q, res) => setTimeout(() => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(dark); }, 700),
  '/a.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>A</title><body style="background:#203040">'); },
});
const h = startRimba({ args: [`http://localhost:${PORT}/a.html`] });
const px = (x, y) => sh(`magick import -window root -crop 1x1+${x}+${y} -depth 8 txt:- | tail -1`).match(/#([0-9A-F]{6})/i)?.[1] ?? '';
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'first page', 30000);
  await sleep(2000);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
  const samples = [];
  await bridge('tab.open', { url: `http://localhost:${PORT}/d.html` });
  const t0 = Date.now();
  while (Date.now() - t0 < 3000 && samples.length < 40) { samples.push(px(900, 450)); await sleep(60); }
  const lum = (h) => { const n = parseInt(h, 16); return ((n >> 16 & 255) + (n >> 8 & 255) + (n & 255)) / 3; };
  const white = samples.filter((s) => s && lum(s) > 235);
  const black = samples.filter((s) => s && lum(s) < 6);
  check('G-66 no white frame where the new page goes', white.length === 0, `${white.length} white of ${samples.length}: ${[...new Set(samples)].join(' ')}`);
  check('G-66 no black frame where the new page goes', black.length === 0, `${black.length} black of ${samples.length}`);
  check('G-66 the dark page shows in the end', samples.slice(-3).every((s) => s.toUpperCase() === '203040'), samples.slice(-3).join(' '));
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
