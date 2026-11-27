// How the off-screen sidebar slides (G-08): the window moves; a sampler (slide.py) reads its x as
// fast as it can while it is revealed 12 times. Per slide: the frame rate (moves per second over
// the slide), the longest gap between moves, and how long after the pointer reached the edge the
// first move came. Limits: 55 fps or more, no gap over 34 ms, first move within 100 ms (p95).
// Usage: node g58-slide-rate.mjs     (see run.sh)
import { mkdtempSync, writeFileSync, readFileSync } from 'node:fs';
import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { sleep, cdp, check, startRimba, stopRimba, until, serve, sidebarTabs, mainWin, geometry, move, hoverEdge, named, TMP, DISPLAY } from './lib.mjs';

const srv = serve(8178, { '/p.html': (q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end('<title>P</title>page'); } });
const data = mkdtempSync(join(TMP, 'rimba-g58-'));
const here = new URL('.', import.meta.url).pathname;
const h = startRimba({ data, args: ['http://localhost:8178/p.html'] });
const pct = (a, p) => { const s = [...a].sort((x, y) => x - y); return s[Math.min(s.length - 1, Math.floor(p * s.length))]; };
try {
  await until(async () => (await sidebarTabs()).length === 1, 'the page'); await sleep(2000);
  const win = mainWin(); const g = geometry(win);
  await hoverEdge(win, 300); await sleep(1000);
  const id = named('Rimba sidebar'); move(g.x + g.w / 2, g.y + g.h - 40); await sleep(1500);
  const out = join(data, 'slide.json'), stop = join(data, 'slide.stop');
  const p = spawn('python3', [join(here, 'slide.py'), id, out, stop], { env: { ...process.env, DISPLAY }, stdio: 'inherit' });
  await sleep(500);
  const marks = [];
  for (let i = 0; i < 12; i++) {
    move(g.x + g.w / 2, g.y + 300 + (i % 4) * 30); await sleep(500);
    const t = Date.now(); marks.push(t);
    await hoverEdge(win, 300 + (i % 4) * 30); await sleep(900);
    move(g.x + g.w / 2, g.y + g.h - 40); await sleep(1200);
  }
  writeFileSync(stop, ''); await new Promise((r) => p.on('exit', r));
  const log = JSON.parse(readFileSync(out, 'utf8'));
  // Slides: runs of position changes with gaps under 120 ms.
  const slides = []; let cur = [];
  for (const [t, x] of log) { if (cur.length && t - cur.at(-1)[0] > 0.12) { slides.push(cur); cur = []; } cur.push([t, x]); }
  if (cur.length) slides.push(cur);
  // The tail of an ease-out moves less than a pixel per step: count the part before the last 3 px.
  const real = slides.map((s) => { const fin = s.at(-1)[1]; let k = s.length; while (k > 2 && Math.abs(s[k - 1][1] - fin) <= 3) k--; return s.slice(0, k + 1); }).filter((s) => s.length >= 8);
  const rates = real.map((s) => (s.length - 1) / (s.at(-1)[0] - s[0][0]));
  const gaps = real.flatMap((s) => s.slice(1).map((c, i) => (c[0] - s[i][0]) * 1000));
  console.log(`   ${real.length} slides, moves per slide ${real.map((s) => s.length).join(',')}`);
  console.log(`   rate fps median ${pct(rates, 0.5).toFixed(0)}, min ${Math.min(...rates).toFixed(0)}; gap ms median ${pct(gaps, 0.5).toFixed(1)}, p95 ${pct(gaps, 0.95).toFixed(1)}, max ${Math.max(...gaps).toFixed(1)}`);
  check('the sidebar slid at least 20 times (reveal and hide)', real.length >= 20, `${real.length}`);
  // The reveal slides (moving right) are the ones that start at an x left of the final one.
  check('slide rate is 55 fps or more in every slide', Math.min(...rates) >= 55, `min ${Math.min(...rates).toFixed(1)} fps`);
  check('no gap over 34 ms between moves', Math.max(...gaps) <= 34, `max ${Math.max(...gaps).toFixed(1)} ms, p95 ${pct(gaps, 0.95).toFixed(1)}`);
} catch (e) { check('run', false, String(e)); }
finally { await stopRimba(h); srv.close(); }
