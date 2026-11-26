// Phase 7, G-05: a page in a background tab is throttled. Tab T runs a 10 ms interval counter and a
// requestAnimationFrame counter. Hidden for 15 s it must say visibilityState 'hidden', tick about
// once a second and draw no frames; shown again it runs at full rate.
// Usage: node g31-throttle.mjs   (see run.sh; needs `just build`)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, TMP } from './lib.mjs';

const srv = serve(8134);
const data = mkdtempSync(join(TMP, 'rimba-g31-'));
const h = startRimba({ data, env: { RIMBA_SLEEP_SECS: '600' }, args: ['http://localhost:8134/throttle-page.html?name=T'] });
const read = () => cdp('name=T', 'JSON.stringify({ v: document.visibilityState, t: window.__t, raf: window.__raf })').then(JSON.parse);
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'T');
  await sleep(1500);
  const fg0 = await read(); await sleep(5000); const fg1 = await read();
  const fgT = (fg1.t - fg0.t) / 5, fgR = (fg1.raf - fg0.raf) / 5;
  console.log(`   foreground: ${fg1.v}, ${fgT.toFixed(0)} ticks/s, ${fgR.toFixed(0)} frames/s`);
  check('G-05 foreground page: visible, timers near full rate (above 50/s), animation frames running', fg1.v === 'visible' && fgT > 50 && fgR > 20, `${fgT.toFixed(0)} ticks/s, ${fgR.toFixed(0)} frames/s`);
  await bridge('tab.open', { url: 'http://localhost:8134/demo.html?name=other' }); await sleep(2000);
  const b0 = await read(); await sleep(15000); const b1 = await read();
  const bT = (b1.t - b0.t) / 15, bR = b1.raf - b0.raf;
  console.log(`   background 15 s: ${b1.v}, ${bT.toFixed(2)} ticks/s, ${bR} frames`);
  check('G-05 background page: hidden, about 1 tick a second (0.5 to 2), no animation frames', b1.v === 'hidden' && bT >= 0.5 && bT <= 2 && bR === 0, `${b1.v}, ${bT.toFixed(2)} ticks/s, ${bR} frames`);
  await bridge('tab.activate', { id: String((await sidebarTabs())[0].id) }); await sleep(1500);
  const f0 = await read(); await sleep(3000); const f1 = await read();
  check('G-05 back in front: visible again at full rate', f1.v === 'visible' && (f1.t - f0.t) / 3 > 50 && (f1.raf - f0.raf) > 30, `${((f1.t - f0.t) / 3).toFixed(0)} ticks/s, ${((f1.raf - f0.raf) / 3).toFixed(0)} frames/s`);
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
