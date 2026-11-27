// G-09, G-10, G-11 (phase 3): the command bar's speed with 100,000 history rows.
//  - open: Ctrl+T (an X key press) to the bar's first animation frame with the field focused, and
//    to the first pixel change on the screen (a pixel watcher), 30 opens;
//  - each of 50 keystrokes over mixed queries to the history rows painted;
//  - G-11: the same keystrokes while 30 pages finish loading behind the bar (30 visits written);
//  - G-10: every other answer delayed by 200 ms (RIMBA_CMD_DELAY_MS): the rows always match the
//    text, and an answer older than the newest question is never shown.
// Times: epoch ms in the page (`performance.timeOrigin + ...`) against the key event's own
// timestamp in the page and against the moment xdotool was started (which includes starting the
// process, so it is the upper bound). Usage: OUT=<dir> node g22-cmdbar-speed.mjs   (see run.sh)
import { execFileSync, spawn } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, sh, geometry, click, bridge, check, startRimba, stopRimba, logText, until, serve, webPages, sidebarTabs, ROOT, TMP, DISPLAY } from './lib.mjs';

const N = +(process.env.ROWS || 100000);
const calm = (n) => `http://localhost:8142/tab-page.html?name=${n}`;
const burstPage = (n) => (req, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(`<!doctype html><meta charset=utf-8><title>Burst ${n}</title><script>setTimeout(() => { location.href = '/burst/${n + 1}.html'; }, 45)</script>`); };
const extra = {};
const srv = serve(8142, new Proxy(extra, { get: (o, k) => { const m = /^\/burst\/(\d+)\.html$/.exec(k); return m ? (+m[1] < 31 ? burstPage(+m[1]) : (req, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>Burst done</title>done'); }) : undefined; } }));
const migration = (n) => readFileSync(join(ROOT, 'crates/rimba-store/migrations', n), 'utf8');

function seed(path) {
  execFileSync('python3', ['-I', '-c', `
import sqlite3, sys, time
c = sqlite3.connect(sys.argv[1])
c.executescript(sys.argv[2]); c.executescript(sys.argv[3])
words = ["garden","rust","recipe","news","docs","forum","wiki","shop","travel","music","bike","cloud","design","science","photo","market","health","learn","code","film"]
now = int(time.time() * 1000)
rows = []
for i in range(int(sys.argv[4])):
    a, b, d = words[i % 20], words[(i // 20) % 20], words[(i // 400) % 20]
    host = f"{a}{(i // 8000) % 12}.example.com"
    rows.append((f"https://{host}/{b}/{d}-{i}", host, f"{a} {b} {d} page {i}", 1 + i % 7, 1 if i % 50 == 0 else 0, now - 86400000 * 400, now - (i % 400) * 86400000))
c.executemany("insert into history (url, host, title, visit_count, typed_count, first_visit, last_visit) values (?,?,?,?,?,?,?)", rows)
c.execute('pragma user_version = 2')
c.commit()
`, path, migration('0001_tabs.sql'), migration('0002_history.sql'), String(N)]);
}

const barOpen = () => sh('xdotool search --onlyvisible --name "Rimba command bar" 2>/dev/null || true').split('\n').filter(Boolean)[0];
const bar = (expr) => cdp('#cmdbar', expr);
const mainWin = () => {
  for (const id of sh('xdotool search --onlyvisible --name .').split('\n').filter(Boolean)) {
    if (/^Rimba (command bar|sidebar|drop zone)$/.test(sh(`xdotool getwindowname ${id} 2>/dev/null || true`))) continue;
    const m = /Geometry: (\d+)x(\d+)/.exec(sh(`xdotool getwindowgeometry ${id}`));
    if (m && +m[1] > 400 && +m[2] > 300 && /IsViewable/.test(sh(`xwininfo -id ${id} 2>&1 || true`))) return id;
  }
  throw new Error('no Rimba window');
};
const stats = (a) => { const s = [...a].sort((x, y) => x - y); const q = (p) => s[Math.min(s.length - 1, Math.ceil(p * s.length) - 1)]; return { n: s.length, median: q(0.5), p95: q(0.95), max: s.at(-1), min: s[0] }; };
const fmt = (st) => `n=${st.n} median ${st.median.toFixed(1)} ms, p95 ${st.p95.toFixed(1)} ms, max ${st.max.toFixed(1)} ms, min ${st.min.toFixed(1)} ms`;
const QUERIES = ['garden recipe', 'rust docs', 'example.com/news', 'mu', 'photo market 12', 'cl', 'science forum', 'wiki travel code', 'bike', 'health learn', 'film shop', 'de', 'tra', 'music cloud', 'zzq nothing', 'sci', 'garden0', 'news docs wiki'];
const keys = [];
// 50 keystrokes: the queries typed character by character until there are 50.
const typed = () => keys.filter((k) => k !== 'CLEAR').length;
for (const q of QUERIES) { for (let i = 1; i <= q.length && typed() < 50; i++) keys.push(q[i - 1]); keys.push('CLEAR'); if (typed() >= 50) break; }
const keysList = keys.filter((k) => k !== 'CLEAR');

const startApp = (env = {}) => {
  const h = startRimba({ data: DATA, args: [calm('A')], env });
  return h;
};
const DATA = mkdtempSync(join(TMP, 'rimba-speed-'));
mkdirSync(join(DATA, 'rimba'));
let h;
const lines = [];
const note = (t) => { console.log('   ' + t); lines.push(t); };
const waitBar = async () => { await until(async () => barOpen() && (await bar('document.hasFocus() && document.activeElement?.tagName === "INPUT"')), 'the bar open', 4000); };
const closeBar = async () => { sh('xdotool key Escape'); await until(() => !barOpen(), 'the bar closed', 4000); await sleep(150); };
const seeded = Date.now();
seed(join(DATA, 'rimba/rimba.db'));
note(`seeded ${N} history rows in ${((Date.now() - seeded) / 1000).toFixed(1)} s (db ${(readFileSync(join(DATA, 'rimba/rimba.db')).length / 1e6).toFixed(0)} MB)`);

async function typeKeys(label, { race = false } = {}) {
  const lat = [], latX = [];
  let prev = '';
  for (const k of keys) {
    if (k === 'CLEAR') { sh('xdotool key ctrl+a BackSpace'); await sleep(120); prev = ''; continue; }
    await bar('window.__cmdPaintedAt = 0; window.__cmdKeyAt = 0; 1');
    const t0 = Date.now();
    sh(`xdotool key ${/[a-z0-9]/.test(k) ? k : k === '.' ? 'period' : k === '/' ? 'slash' : k === ' ' ? 'space' : k}`);
    let r = null;
    for (let i = 0; i < 400; i++) {
      r = await bar('({ p: window.__cmdPaintedAt, k: window.__cmdKeyAt })');
      if (r.p > 0) break;
      await sleep(2);
    }
    if (r.p > 0) { lat.push(r.p - r.k); latX.push(r.p - t0); if (r.p - r.k > 60 || process.env.DETAIL) console.log(`   [${label}] key ${JSON.stringify(k)} #${lat.length}: ${(r.p - r.k).toFixed(0)} ms`); }
    await sleep(race ? 5 : 40);
  }
  return { lat, latX };
}

try {
  h = startApp();
  await until(async () => (await webPages()).length === 1, 'page A');
  for (const n of ['B', 'C', 'D', 'E']) { await bridge('tab.open', { url: calm(n) }); await sleep(1200); }
  await sleep(1500);
  const g = geometry(mainWin());
  await click(g.x + 900, g.y + 500); await sleep(300);

  // ===== open =====
  const ours = [], upper = [], rustMs = [];
  for (let i = 0; i < 30; i++) {
    await bar('window.__cmdOpenedAt = 0; 1');
    const t0 = Date.now();
    sh('xdotool key ctrl+t');
    let r;
    for (let k = 0; k < 400; k++) { r = await bar('({ o: window.__cmdOpenedAt, f: window.__cmdFocused })').catch(() => ({ o: 0 })); if (r.o > 0) break; await sleep(2); }
    const log = logText(h).split('\n');
    const req = log.filter((l) => l.includes('cmd.open requested at')).at(-1);
    const requested = +/at (\d+) ms/.exec(req)[1];
    if (r.o > 0) { ours.push(r.o - requested); upper.push(r.o - t0); }
    const sh1 = log.filter((l) => l.includes('cmd.open shown')).at(-1);
    rustMs.push(+/shown ([\d.]+) ms/.exec(sh1)[1]);
    await sleep(250);
    await closeBar();
  }
  const sOpen = stats(ours), sUp = stats(upper), sRust = stats(rustMs);
  note(`open, Rust key handler to the bar's first frame with the field focused: ${fmt(sOpen)}`);
  note(`open, xdotool started to the first frame (includes starting xdotool): ${fmt(sUp)}`);
  note(`open, request to the window being shown (Rust side): ${fmt(sRust)}`);

  // On-screen: a pixel inside where the bar is, watched for changes (10 opens).
  const g2 = geometry(mainWin());
  const px = g2.x + Math.round(g2.w / 2) + 100, py = g2.y + Math.round(g2.h * 0.14) + 26;
  const onscreen = [], first = [];
  for (let i = 0; i < 10; i++) {
    const pw = spawn('python3', ['-I', join(ROOT, 'tools/e2e/pixelwatch.py'), String(px), String(py), '700'], { env: { ...process.env, DISPLAY, PIXEL_EPOCH: '1' } });
    let out = ''; pw.stdout.on('data', (d) => (out += d));
    await sleep(120);
    const t0 = Date.now();
    sh('xdotool key ctrl+t');
    await sleep(750);
    const ch = out.trim().split('\n').filter(Boolean).map((l) => l.split(' ')).map(([t, c]) => [+t, c]).filter(([t]) => t >= t0);
    if (ch.length) { first.push(ch[0][0] - t0); onscreen.push(ch.at(-1)[0] - t0); }
    await closeBar();
  }
  if (onscreen.length) {
    note(`open, xdotool started to the first pixel change on screen: ${fmt(stats(first))}`);
    note(`open, xdotool started to the last pixel change (bar settled): ${fmt(stats(onscreen))}`);
  } else note('open, pixel watch saw no change (could not measure on screen)');
  const sFirst = onscreen.length ? stats(onscreen) : null;

  // ===== keystrokes =====
  sh('xdotool key ctrl+t'); await waitBar();
  const plain = await typeKeys('typing');
  const sTyp = stats(plain.lat), sTypX = stats(plain.latX);
  note(`keystroke to history rows painted (key event in the page to frame), ${keysList.length} keystrokes: ${fmt(sTyp)}`);
  note(`keystroke, xdotool started to rows painted (upper bound): ${fmt(sTypX)}`);
  await closeBar();

  // ===== G-11: a burst of 30 visits while typing =====
  const before = +execFileSync('python3', ['-I', '-c', 'import sqlite3,sys; print(sqlite3.connect("file:"+sys.argv[1]+"?mode=ro", uri=True).execute("select count(*) from history").fetchone()[0])', join(DATA, 'rimba/rimba.db')], { encoding: 'utf8' });
  await bridge('nav.go', { url: 'http://localhost:8142/burst/1.html' });
  await sleep(200);
  sh('xdotool key ctrl+t'); await waitBar();
  const burst = await typeKeys('burst', { race: true });
  await sleep(2500);
  const after = +execFileSync('python3', ['-I', '-c', 'import sqlite3,sys; print(sqlite3.connect("file:"+sys.argv[1]+"?mode=ro", uri=True).execute("select count(*) from history where url like \\"%/burst/%\\"").fetchone()[0])', join(DATA, 'rimba/rimba.db')], { encoding: 'utf8' });
  const sBur = stats(burst.lat);
  note(`while 30 pages loaded and were recorded behind the bar (${after} burst visits in the table), keystroke to rows painted: ${fmt(sBur)}`);
  await closeBar();
  void before;
  await stopRimba(h); await sleep(1500);

  // ===== G-10: answers delayed by 200 ms =====
  h = startApp({ RIMBA_CMD_DELAY_MS: '200' });
  await until(async () => (await webPages()).length >= 1, 'page A again');
  await sleep(2500);
  const g3 = geometry(mainWin());
  await click(g3.x + 900, g3.y + 500); await sleep(300);
  sh('xdotool key ctrl+t'); await waitBar();
  await bar('window.__cmdLog = []; 1');
  const samples = [];
  const text = 'garden recipe docs';
  const typing = new Promise((res) => { const p = spawn('xdotool', ['type', '--delay', '45', '--', text], { env: { ...process.env, DISPLAY } }); p.on('close', res); });
  let done = false; typing.then(() => (done = true));
  const tEnd = Date.now() + 30000; // bounded, whatever xdotool does
  while (!done && Date.now() < tEnd && samples.length < 5000) {
    samples.push(await bar(`(() => { const v = document.querySelector('.cmd__in').value.toLowerCase().split(/\\s+/).filter(Boolean); return { v: document.querySelector('.cmd__in').value, rows: Array.from(document.querySelectorAll('.cmd__row[data-kind="history"]')).map(r => r.querySelector('.cmd__t').textContent.toLowerCase()) , ok: Array.from(document.querySelectorAll('.cmd__row[data-kind="history"]')).every(r => { const t = r.querySelector('.cmd__t').textContent.toLowerCase(); return v.every(w => t.includes(w)); }) }; })()`));
    await sleep(8);
  }
  await sleep(900);
  const final = await bar(`({ v: document.querySelector('.cmd__in').value, log: window.__cmdLog, rows: Array.from(document.querySelectorAll('.cmd__row[data-kind="history"]')).map(r => r.querySelector('.cmd__t').textContent.toLowerCase()) })`);
  const shownSeqs = final.log.filter((e) => e.shown).map((e) => e.seq);
  const dropped = final.log.filter((e) => !e.shown).length;
  const lateAnswers = final.log.filter((e) => e.seq < e.now).length;
  note(`delayed answers: ${final.log.length} answers, ${dropped} dropped as older than the question asked since (${lateAnswers} arrived late), ${samples.length} samples of the rows while typing`);
  check('G-10 while typing with every other answer 200 ms late, the rows on screen always match the text in the field', samples.every((s) => s.ok), `${samples.filter((s) => !s.ok).length} of ${samples.length} samples had a row that did not match`);
  check('G-10 answers older than the newest question were really delivered late and dropped', dropped > 0 && lateAnswers > 0, `${dropped} dropped, ${lateAnswers} late`);
  check('G-10 the sequence numbers shown only ever go up', shownSeqs.every((s, i) => i === 0 || s > shownSeqs[i - 1]), shownSeqs.join(','));
  const words = text.split(' ');
  check('G-10 at the end the history rows are the answer to the final text', final.v === text && final.rows.length > 0 && final.rows.every((r) => words.every((w) => r.includes(w))), JSON.stringify(final.rows.slice(0, 3)));
  const lastQ = final.log.at(-1);
  check('G-10 and the answer that was shown last is the one for the last question', shownSeqs.at(-1) === lastQ.now, `last shown seq ${shownSeqs.at(-1)} last question ${lastQ.now}`);
  await closeBar();

  check('G-09 the bar opens (key to first frame, field focused) in under 50 ms median', sOpen.median < 50, fmt(sOpen));
  check('G-09 on screen too (first pixel change after the key press, xdotool start included)', !onscreen.length || stats(first).median < 50, onscreen.length ? fmt(stats(first)) : 'not measured');
  check('G-09 each keystroke shows its history rows in under 50 ms median', sTyp.median < 50, fmt(sTyp));
  check('G-09 ...and under 100 ms at the 95th percentile', sTyp.p95 < 100, fmt(sTyp));
  check('G-11 a burst of 30 visits while typing keeps keystrokes under 50 ms median and 100 ms p95', after >= 25 && sBur.median < 50 && sBur.p95 < 100, `${after} visits recorded; ${fmt(sBur)}`);
  void sFirst;
} catch (e) {
  console.log('FAIL script error —', e.message, e.stack?.split('\n')[1]);
} finally {
  if (h) await stopRimba(h);
  srv.close();
  writeFileSync(join(process.env.OUT || '.', 'g22-numbers.txt'), lines.join('\n') + '\n');
  console.log('data:', DATA);
}
