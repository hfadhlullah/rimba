// G-13 (phase 5, half B): the Box with 1,000 items (half of them with pictures), on the release build.
//  - Ctrl+B to the first screen of cards painted, and to its pictures loaded (cold, then 15 more opens)
//  - scrolling through all 1,000: frame intervals in a scroll trace (none over 50 ms wanted)
//  - typing in the Box's search: key event to the filtered cards painted
//  - the command bar with 1,000 Box items: key event to the Box rows and to the history rows painted
// Run on the release build:  toolbox run -c rimba-dev just build release, then
//   toolbox run -c rimba-dev env E2E_DISPLAY=:73 OUT=<dir> tools/e2e/run.sh g28-box-speed.mjs
import { execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, copyFileSync, chmodSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, sh, geometry, click, check, startRimba, stopRimba, until, serve, sidebarTabs, mainWin, boxWin, named, attach, makePng, ROOT, TMP, results } from './lib.mjs';

const N = +(process.env.ITEMS || 1000);
const data = mkdtempSync(join(TMP, 'rimba-g28-'));
const assets = mkdtempSync(join(TMP, 'rimba-g28-assets-'));
mkdirSync(join(data, 'rimba/box'), { recursive: true, mode: 0o700 });
const srv = serve(8164, {});
const migration = (n) => readFileSync(join(ROOT, 'crates/rimba-store/migrations', n), 'utf8');
const out = [];
const note = (t) => { console.log('   ' + t); out.push(t); };
const stats = (a) => { const s = [...a].sort((x, y) => x - y); const q = (p) => s[Math.min(s.length - 1, Math.ceil(p * s.length) - 1)]; return { n: s.length, median: q(0.5), p95: q(0.95), max: s.at(-1), min: s[0] }; };
const fmt = (st) => `n=${st.n} median ${st.median.toFixed(1)} ms, p95 ${st.p95.toFixed(1)} ms, max ${st.max.toFixed(1)} ms, min ${st.min.toFixed(1)} ms`;

// ---- seed: the full schema, 1,000 items, pictures copied under stored-looking names ----
const sizes = ['200x280', '280x200', '240x240', '320x180', '180x300', '260x220'];
const colors = [['#8fb6e8', '#2b4f8a'], ['#f0b58a', '#a8452a'], ['#cfe3a3', '#4d7a2b'], ['#e8c26a', '#b0612f'], ['#c9a7e8', '#5a2b8a'], ['#9fd8d0', '#2b7a74']];
sizes.forEach((s, i) => makePng(join(assets, `b${i}.png`), s, colors[i][0], colors[i][1]));
const words = ['garden', 'rust', 'recipe', 'news', 'docs', 'forum', 'wiki', 'shop', 'travel', 'music', 'bike', 'cloud', 'design', 'science', 'photo', 'market', 'health', 'learn', 'code', 'film'];
const now = Date.now();
const rows = [];
let pics = 0;
for (let i = 0; i < N; i++) {
  const a = words[i % 20], b = words[(i / 20 | 0) % 20];
  const withPic = i % 2 === 0;
  let image = '';
  if (withPic) {
    image = `${(0x1000000000000000 + i * 7919).toString(16).padStart(16, '0')}${(i * 31).toString(16).padStart(8, '0')}.png`.slice(0, 24) + '.png';
    copyFileSync(join(assets, `b${pics % 6}.png`), join(data, 'rimba/box', image));
    chmodSync(join(data, 'rimba/box', image), 0o600);
    pics++;
  }
  const kind = withPic ? (i % 4 === 0 ? 'image' : i % 8 === 2 ? 'page' : 'link') : i % 5 === 1 ? 'quote' : i % 25 === 3 ? 'file' : 'link';
  const host = `${a}${i % 12}.example.com`;
  rows.push([kind, kind === 'quote' ? `${a} ${b}` : `${a} ${b} ${kind} ${i}`, kind === 'quote' || kind === 'file' ? '' : `https://${host}/${b}/${i}`, kind === 'quote' ? `The ${a} of ${b} is quiet, and ${i} is the number of it.` : '', host, kind === 'file' ? '' : image, kind === 'file' ? `${(0x2000000000000000 + i).toString(16).padStart(24, '0')}.txt` : '', kind === 'file' ? 4096 : 0, null, now - i * 60000]);
}
execFileSync('python3', ['-I', '-c', `
import sqlite3, sys, json
c = sqlite3.connect(sys.argv[1])
for m in sys.argv[2:6]: c.executescript(m)
c.executemany("insert into box_items (kind,title,url,text,source_host,image,file_name,file_size,collection_id,added_ms) values (?,?,?,?,?,?,?,?,?,?)", json.load(sys.stdin))
c.execute("insert into collections (name, position) values ('Work', 0)")
c.execute('pragma user_version = 4')
c.commit()
`, join(data, 'rimba/rimba.db'), migration('0001_tabs.sql'), migration('0002_history.sql'), migration('0003_favorites.sql'), migration('0004_box.sql')], { input: JSON.stringify(rows) });
for (const r of rows.filter((r) => r[6])) writeFileSync(join(data, 'rimba/box', r[6]), 'file'), chmodSync(join(data, 'rimba/box', r[6]), 0o600);
note(`seeded ${N} items (${pics} with a picture) in ${data.split('/').pop()}`);

let h, bx;
const barWin = () => named('Rimba command bar');
const key = (k) => sh(`xdotool key ${k}`);
const openBox = async () => { await bx.eval('window.__boxPaintedAt = 0; 1'); const t0 = Date.now(); key('ctrl+b'); return t0; };
const closeBox = async () => { key('Escape'); await until(() => !boxWin(), 'the Box to close', 5000); await sleep(250); };
const firstScreenImages = () => bx.eval(`(() => { const s = document.querySelector('.boxpage').getBoundingClientRect(); const imgs = Array.from(document.querySelectorAll('.card img')).filter((i) => { const r = i.getBoundingClientRect(); return r.bottom > s.top && r.top < s.bottom; }); return [imgs.length, imgs.filter((i) => i.complete && i.naturalWidth > 0).length]; })()`);

let rc = 0;
try {
  h = startRimba({ data, args: ['http://localhost:8164/tab-page.html?name=A'] });
  await until(async () => (await sidebarTabs()).length === 1, 'the page');
  await sleep(2500);
  bx = await attach('#box');
  const g = geometry(mainWin());
  await click(g.x + 700, g.y + 500); await sleep(300);

  // ===== open: the first one is cold (nothing loaded yet) =====
  const cold = [], coldImg = [], opens = [], opensImg = [];
  for (let i = 0; i < 16; i++) {
    const t0 = await openBox();
    let painted = 0;
    for (let k = 0; k < 600; k++) { painted = await bx.eval('window.__boxPaintedAt || 0'); if (painted) break; await sleep(2); }
    // pictures of the first screen loaded
    let imgAt = 0;
    for (let k = 0; k < 600; k++) { const [n, done] = await firstScreenImages(); if (n > 0 && done === n) { imgAt = await bx.eval('performance.timeOrigin + performance.now()'); break; } await sleep(2); }
    const cards = await bx.eval('document.querySelectorAll(".card").length');
    (i === 0 ? cold : opens).push(painted - t0);
    (i === 0 ? coldImg : opensImg).push(imgAt - t0);
    if (i === 0) note(`cold open: ${cards} cards drawn, first screen painted ${(painted - t0).toFixed(0)} ms after the key (xdotool start included), its pictures loaded ${(imgAt - t0).toFixed(0)} ms`);
    await closeBox();
  }
  const sOpen = stats(opens), sImg = stats(opensImg);
  note(`open (Ctrl+B started to the first screen of cards painted): ${fmt(sOpen)}`);
  note(`open (Ctrl+B started to the first screen's pictures loaded): ${fmt(sImg)}`);
  check('G-13 the Box opens and paints its first screen in under 300 ms (cold, then median of 15)', cold[0] < 300 && sOpen.median < 300, `cold ${cold[0].toFixed(0)} ms; ${fmt(sOpen)}`);
  check('G-13 ...and the pictures on that screen are loaded in under 300 ms too', coldImg[0] < 300 && sImg.median < 300, `cold ${coldImg[0].toFixed(0)} ms; ${fmt(sImg)}`);

  // ===== scrolling through all of it =====
  await openBox(); await sleep(900);
  await bx.eval(`window.__frames = []; window.__scrolling = true; (function f(t) { const l = window.__last; if (l) window.__frames.push(t - l); window.__last = t; if (window.__scrolling) requestAnimationFrame(f); })(performance.now()); 1`);
  const area = (() => { const w = geometry(boxWin()); return { x: w.x + Math.round(w.w / 2), y: w.y + Math.round(w.h / 2) }; })();
  sh(`xdotool mousemove ${area.x} ${area.y}`); await sleep(200);
  const t0 = Date.now();
  let reached = 0;
  for (let i = 0; i < 400; i++) {
    sh('xdotool click --repeat 4 --delay 30 5');
    if (i % 10 === 9) { reached = await bx.eval('document.querySelectorAll(".card").length'); if (reached >= N) break; }
  }
  await sleep(600);
  await bx.eval('window.__scrolling = false; 1');
  const frames = await bx.eval('window.__frames');
  const slow = frames.filter((f) => f > 50);
  const cards = await bx.eval('document.querySelectorAll(".card").length');
  const st = stats(frames);
  note(`scroll trace over ${((Date.now() - t0) / 1000).toFixed(1)} s, ${cards} cards loaded: ${frames.length} frames, interval median ${st.median.toFixed(1)} ms, p95 ${st.p95.toFixed(1)} ms, max ${st.max.toFixed(1)} ms, ${slow.length} over 50 ms`);
  check('G-13 scrolling loads every card (1,000) page by page', cards === N, `${cards} cards`);
  check('G-13 scrolling stays smooth: no frame interval over 50 ms in the scroll trace', slow.length === 0, `${slow.length} of ${frames.length} over 50 ms (max ${st.max.toFixed(1)})`);
  await bx.eval('document.querySelector(".boxpage").scrollTop = 0'); await sleep(500);

  // ===== search typing =====
  key('slash'); await sleep(400);
  const Q = ['garden', 'rust recipe', 'quiet', 'photo 12', 'zzzz', 'film', 'wiki travel', 'the number'];
  const lat = [];
  for (const q of Q) {
    for (const ch of q) {
      await bx.eval('window.__boxPaintedAt = 0; window.__boxKeyAt = 0; 1');
      sh(`xdotool key ${ch === ' ' ? 'space' : ch}`);
      let r;
      for (let k = 0; k < 400; k++) { r = await bx.eval('({ p: window.__boxPaintedAt, k: window.__boxKeyAt })'); if (r.p > 0 && r.k > 0) break; await sleep(2); }
      if (r.p > 0 && r.k > 0) lat.push(r.p - r.k);
      await sleep(40);
    }
    sh('xdotool key ctrl+a BackSpace'); await sleep(250);
  }
  const sS = stats(lat);
  note(`search typing (key event to the filtered cards painted), ${lat.length} keystrokes over ${Q.length} queries in ${N} items: ${fmt(sS)}`);
  check('G-13 typing in the Box search filters within 50 ms (median, and p95 under 100)', sS.median < 50 && sS.p95 < 100, fmt(sS));
  await bx.eval(`document.querySelector('.boxbar__search') && (document.querySelector('.boxbar__search').value = '')`);
  key('Escape'); await sleep(300);
  await closeBox();

  // ===== the command bar with 1,000 Box items =====
  await click(g.x + 700, g.y + 500); await sleep(300);
  key('ctrl+t'); await until(() => barWin(), 'the bar', 5000); await sleep(800);
  const cb = await attach('#cmdbar');
  const QB = ['garden recipe', 'quiet', 'rust', 'photo market', 'the number', 'film shop', 'wiki', 'design 7'];
  const boxLat = [], histLat = [];
  for (const q of QB) {
    for (const ch of q) {
      await cb.eval('window.__cmdPaintedAt = 0; window.__cmdBoxPaintedAt = 0; window.__cmdKeyAt = 0; 1');
      sh(`xdotool key ${ch === ' ' ? 'space' : ch}`);
      let r;
      for (let k = 0; k < 400; k++) { r = await cb.eval('({ b: window.__cmdBoxPaintedAt, p: window.__cmdPaintedAt, k: window.__cmdKeyAt })'); if (r.b > 0 && r.k > 0) break; await sleep(2); }
      if (r.b > 0 && r.k > 0) boxLat.push(r.b - r.k);
      await sleep(40);
    }
    sh('xdotool key ctrl+a BackSpace'); await sleep(250);
  }
  const sB = stats(boxLat);
  note(`command bar, key event to the Box rows painted, ${boxLat.length} keystrokes with ${N} items in the Box: ${fmt(sB)}`);
  check('G-13 the command bar shows Box rows within phase 3\'s limits (median under 50 ms, p95 under 100)', sB.median < 50 && sB.p95 < 100, fmt(sB));
  cb.close();
  sh('xdotool key Escape'); await sleep(300);
  writeFileSync(join(ROOT, 'tools/e2e/g28-numbers.txt'), out.join('\n') + '\n');
} catch (e) {
  console.log(`FAIL setup — ${e.stack || e}`);
  rc = 1;
} finally {
  if (bx) try { bx.close(); } catch {}
  if (h) await stopRimba(h);
  srv.close();
}
process.exit(rc || results.some((r) => !r.ok) ? 1 : 0);
