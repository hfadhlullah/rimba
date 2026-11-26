// Phase 7: sidebar reveal and UI frame rate. The pointer is moved to the left edge 12 times
// (sidebar not pinned); Rimba's own log gives the time from the pointer being detected to the first
// movement and to fully shown. A requestAnimationFrame log in the sidebar view, read for the
// 400 ms after each reveal began, gives the frame rate and the longest frame gap of the slide.
// Usage: node g34-reveal.mjs   (see run.sh; needs `just build`)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, windowId, geometry, move, logText, TMP, hoverEdge } from './lib.mjs';

const srv = serve(8136);
const data = mkdtempSync(join(TMP, 'rimba-g34-'));
const h = startRimba({ data, env: { RIMBA_SLEEP_SECS: '600' }, args: ['http://localhost:8136/demo.html'] });
const stat = (a) => { const s = [...a].sort((x, y) => x - y); return { n: s.length, median: s[Math.floor(s.length / 2)], p95: s[Math.min(s.length - 1, Math.floor(s.length * 0.95))], max: s.at(-1) }; };
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  await sleep(2000);
  await cdp('#sidebar', 'window.__f = []; const f = (t) => { window.__f.push(performance.timeOrigin + t); requestAnimationFrame(f); }; requestAnimationFrame(f); 1');
  const wid = windowId();
  const starts = [];
  for (let i = 0; i < 12; i++) {
    const t = Date.now();
    await hoverEdge(wid, 300 + (i % 3) * 40);
    starts.push(t);
    await sleep(700);
    const g = geometry(wid); move(g.x + 700, g.y + 450); await sleep(900);
  }
  const log = logText(h);
  const first = [...log.matchAll(/sidebar reveal: pointer detected to first movement (\d+) ms/g)].map((m) => +m[1]);
  const full = [...log.matchAll(/sidebar reveal: pointer detected to fully shown (\d+) ms/g)].map((m) => +m[1]);
  console.log('   first movement ms:', JSON.stringify(stat(first)), ' fully shown ms:', JSON.stringify(stat(full)));
  check('sidebar reveal starts moving under 100 ms (log, pointer detected to first movement)', first.length >= 10 && stat(first).max < 100, JSON.stringify(stat(first)));
  const frames = await cdp('#sidebar', 'window.__f');
  // frames of the 12 slides: the 400 ms after each hover began (the approach itself takes ~0.6 s, so use the log's fully-shown moment)
  const gaps = [], fps = [];
  for (const t0 of starts) {
    const win = frames.filter((x) => x >= t0 + 500 && x <= t0 + 1100);
    if (win.length > 3) { fps.push(win.length / ((win.at(-1) - win[0]) / 1000)); for (let i = 1; i < win.length; i++) gaps.push(win[i] - win[i - 1]); }
  }
  console.log('   sidebar rAF rate over the slide windows (frames/s):', JSON.stringify(stat(fps)), ' frame gap ms:', JSON.stringify(stat(gaps)));
  check('UI draws at about 60 fps while the sidebar slides (median frame gap under 20 ms)', gaps.length > 20 && stat(gaps).median < 20, JSON.stringify(stat(gaps)));
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
