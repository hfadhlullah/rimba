// Phase 7: tab sleeping (G-01 to G-04). Run with RIMBA_SLEEP_SECS=8 in the environment of the check.
//  G-01 a background tab's window and renderer go after the delay; the sidebar still lists it
//       (dimmed); the session row is kept; clicking it brings the page back within 2 s, with
//       its URL and title, and no second history visit
//  G-02 the shown tab, a tab loading, a tab with a beforeunload handler and a tab with sound stay awake
//  G-03 two sleeping tabs survive a quit and start, loading only when shown
//  G-04 Never keeps tabs awake past the delay, 5 minutes sleeps them again, the value survives a restart
// Usage: node g33-sleep.mjs   (see run.sh; needs `just build`)
import { mkdtempSync } from 'node:fs';
import { execSync } from 'node:child_process';
import { join } from 'node:path';
import { WIN, PORT, sleep, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, dbRows, logText, TMP, wmQuit } from './lib.mjs';

const DELAY = +(process.env.RIMBA_SLEEP_SECS || 8);
const srv = serve(8133, { '/slow.html': () => {} }); // never answers: a load that stays in progress
const page = (n, x = '') => `http://localhost:8133/sleep-page.html?name=${n}${x}`;
const data = mkdtempSync(join(TMP, 'rimba-g33-'));
const env = { RIMBA_SLEEP_SECS: String(DELAY) };
const tab = async (n) => (await sidebarTabs()).find((t) => t.title === `Sleep ${n}`);
const loaded = async (n) => (await tab(n))?.loaded;
const processes = async () => {
  const { webSocketDebuggerUrl: url } = await (await fetch(`http://127.0.0.1:${PORT}/json/version`)).json();
  const ws = new WebSocket(url);
  return new Promise((ok, no) => {
    ws.onopen = () => ws.send(JSON.stringify({ id: 1, method: 'SystemInfo.getProcessInfo' }));
    ws.onmessage = (m) => { ws.close(); ok(JSON.parse(m.data).result.processInfo); };
    ws.onerror = no;
  });
};
// Renderers (forked from the sandboxed zygote, so they keep its `--type=zygote` name) among the
// descendants of the browser process.
const renderers = (h) => {
  // Windows: as Chromium counts them (listing processes there can take longer than the delay).
  if (WIN) return processes().then((all) => all.filter((p) => p.type === 'renderer').length);
  const rows = execSync('ps -eo pid=,ppid=,args=', { encoding: 'utf8' }).split('\n').filter(Boolean).map((l) => { const m = /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(l); return { pid: +m[1], ppid: +m[2], args: m[3] }; });
  const mine = new Set([h.proc.pid]);
  for (let grew = true; grew;) { grew = false; for (const r of rows) if (!mine.has(r.pid) && mine.has(r.ppid)) { mine.add(r.pid); grew = true; } }
  const zyg = new Set(rows.filter((r) => mine.has(r.pid) && r.args.includes('--type=zygote') && !r.args.includes('--no-zygote-sandbox') && r.ppid === h.proc.pid).map((r) => r.pid));
  // The sandbox puts a second zygote between the first and the renderers: count all below it.
  const below = new Set(zyg);
  for (let grew = true; grew;) { grew = false; for (const r of rows) if (!below.has(r.pid) && below.has(r.ppid)) { below.add(r.pid); grew = true; } }
  return String(below.size - zyg.size);
};
const hits = (n) => srv.log.filter((u) => u.includes(`name=${n}`)).length;
const visits = (n) => dbRows(data, `select visit_count from history where url like '%name=${n}'`);
let h;
try {
  h = startRimba({ data, env, args: ['--autoplay-policy=no-user-gesture-required', page('A')] });
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'A');
  for (const [n, x] of [['B', ''], ['C', '&bu=1'], ['D', '&audio=1'], ['E', '']]) { await bridge('tab.open', { url: page(n, x) }); await sleep(700); }
  await bridge('tab.open', { url: 'http://localhost:8133/slow.html' }); await sleep(800);
  // E and F are the shown tab and the loading one; A is the one to sleep (leave it).
  await bridge('tab.activate', { id: String((await tab('E')).id) }); await sleep(500);
  const t0 = Date.now();
  const r0 = +(await renderers(h)), w0 = (await webPages()).length;
  // let A's page hold a value and a draft the sleep may lose
  const asleepA = await until(async () => (await loaded('A')) === false && Date.now(), 'A to sleep', (DELAY + 12) * 1000);
  const took = (asleepA - t0) / 1000;
  await sleep(1200);
  const r1 = +(await renderers(h)), w1 = (await webPages()).length;
  console.log(`   renderers ${r0} -> ${r1}, page targets ${w0} -> ${w1}, A slept ${took.toFixed(1)} s after the check started`);
  check('G-01 after the delay the background tab\'s window and renderer are gone', w1 < w0 && r1 < r0, `page targets ${w0}->${w1}, renderers ${r0}->${r1}`);
  const rowsA = dbRows(data, "select url from tabs").flat();
  check('G-01 the sidebar still lists A, dimmed, and the saved session keeps its row', (await tab('A')) && !(await loaded('A')) && (await sidebarTabs()).length === 6, `${(await sidebarTabs()).length} rows`);
  await sleep(1500); // save debounce
  check('G-01 session row intact', dbRows(data, "select url from tabs").flat().some((u) => u.includes('name=A')), JSON.stringify(dbRows(data, 'select url from tabs').flat().length));
  const before = hits('A'), v0 = visits('A');
  const tw = Date.now();
  await bridge('tab.activate', { id: String((await tab('A')).id) });
  await until(async () => (await tab('A'))?.active && (await webPages()).some((t) => t.url.includes('name=A') && t.title === 'Sleep A'), 'A back', 8000);
  const back = Date.now() - tw;
  check('G-01 clicking it brings the page back within 2 s with its URL and title', back < 2000, `${back} ms`);
  check('G-01 the page was fetched again (a fresh load)', hits('A') === before + 1, `${before} -> ${hits('A')}`);
  await sleep(1200);
  check('G-01 the wake is not a second history visit', JSON.stringify(visits('A')) === JSON.stringify(v0), `${JSON.stringify(v0)} -> ${JSON.stringify(visits('A'))}`);

  // ---- G-02: let everything idle long enough for a second round
  await bridge('tab.activate', { id: String((await tab('E')).id) });
  await sleep((DELAY + 10) * 1000);
  const st = Object.fromEntries(['A', 'B', 'C', 'D', 'E'].map((n) => [n, null]));
  for (const n of Object.keys(st)) st[n] = await loaded(n);
  const slow = (await sidebarTabs()).find((t) => !t.title.startsWith('Sleep'));
  console.log('   loaded after the second round:', JSON.stringify(st), 'slow tab loaded:', slow?.loaded);
  check('G-02 the shown tab stays awake', st.E === true);
  check('G-02 a tab with a beforeunload handler stays awake', st.C === true);
  check('G-02 a tab playing audio stays awake', st.D === true);
  check('G-02 a tab with a load in progress stays awake', slow?.loaded === true);
  check('G-02 plain background tabs (A, B) did sleep', st.A === false && st.B === false, JSON.stringify(st));

  // ---- G-04: Never, then 5 min
  await bridge('settings.set', { key: 'sleep_min', value: '7' });
  check('G-04 an invalid value from the bridge is refused', /refused sleep_min="7"/.test(logText(h)));
  await bridge('settings.set', { key: 'sleep_min', value: '0' });
  await bridge('tab.activate', { id: String((await tab('B')).id) });
  await sleep(400);
  await bridge('tab.activate', { id: String((await tab('E')).id) });
  await sleep((DELAY + 10) * 1000);
  check('G-04 Never keeps tabs awake past the delay (B, shown a moment ago, is still loaded)', (await loaded('B')) === true);
  await bridge('settings.set', { key: 'sleep_min', value: '5' });
  await sleep((DELAY + 10) * 1000);
  // with RIMBA_SLEEP_SECS set the delay is the env value, so 5 min only matters as "on"
  check('G-04 back to 5 minutes sleeps them again', (await loaded('B')) === false, String(await loaded('B')));

  // ---- G-03: quit with A and B asleep, start again
  await sleep(1500);
  const list = (await sidebarTabs()).map((t) => t.title);
  wmQuit();
  const t1 = Date.now();
  while (Date.now() - t1 < 20000 && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200);
  check('G-03 quit with sleeping tabs finishes cleanly (exit 0)', h.proc.exitCode === 0, `exit ${h.proc.exitCode}`);
  srv.log.length = 0;
  h = startRimba({ data, env, log: join(data, 'run2.log') });
  await until(async () => (await sidebarTabs()).length === list.length, 'restored list', 20000);
  await sleep(2000);
  const list2 = (await sidebarTabs()).map((t) => t.title);
  check('G-03 the list is as before the quit', JSON.stringify(list) === JSON.stringify(list2), `${JSON.stringify(list2)}`);
  check('G-03 the sleeping tabs did not load at start', hits('A') === 0 && hits('B') === 0, `A${hits('A')} B${hits('B')}`);
  check('G-04 sleep_min=5 survives the restart', /sleep_min=5/.test(logText({ log: join(data, 'run2.log') })));
  await bridge('tab.activate', { id: String((await tab('B')).id) });
  await until(async () => hits('B') === 1, 'B loads when shown', 8000);
  check('G-03 a sleeping tab loads when shown', hits('B') === 1 && hits('A') === 0);
} catch (e) { console.log('FAIL script error —', e.message); } finally { if (h) await stopRimba(h); srv.close(); }
