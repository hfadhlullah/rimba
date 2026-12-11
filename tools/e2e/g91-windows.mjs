// Several windows (kaizen run 2026-12-11-tab-tearout-split, G-13 to G-17): a second window with
// its own tabs; the sidebar and the panels follow the window you are in; "Move to new window"
// keeps the page live; closing one of two windows closes only its tabs (Ctrl+Shift+T brings them
// back); the windows come back after a restart.
// Usage: toolbox run -c rimba-dev env E2E_DISPLAY=:94 E2E_SIZE=1440x900 OUT=<dir> tools/e2e/run.sh g91-windows.mjs
import { mkdtempSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, geometry, bridge, named, treeOf, dbRows, logText, TMP, ROOT } from './lib.mjs';

const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/g91');
mkdirSync(OUT, { recursive: true });
const srv = serve(8191);
const data = mkdtempSync(join(TMP, 'rimba-g91-'));
const COL = { a: 'd04040', b: '40a040', c: '4060d0', d: 'd0b040' };
const page = (n) => `http://localhost:8191/split-page.html?name=${n}&c=${COL[n]}`;
const names = async () => (await sidebarTabs()).map((t) => /split (\w)/.exec(t.title)?.[1] || t.title).join('');
const OVERLAY = /^Rimba (command bar|sidebar|drop zone|toast|hint|Box|Settings|flyer|menu|split .*|card corner|window corner|active pane)$/;
/** Rimba's windows (top-level, visible, big), sorted by id. */
function mainWins() {
  const out = [];
  for (const id of sh('xdotool search --onlyvisible --name . 2>/dev/null || true').split('\n').filter(Boolean)) {
    const n = sh(`xdotool getwindowname ${id} 2>/dev/null || true`);
    if (OVERLAY.test(n)) continue;
    const t = treeOf(id);
    const root = +sh('xdotool search --maxdepth 0 --name . 2>/dev/null | head -1 || true') || 0;
    void root;
    const g = geometry(id);
    if (g.w > 400 && g.h > 300 && t.viewable && /rimba/i.test(sh(`xprop -id ${id} WM_CLASS 2>/dev/null || true`))) out.push(+id);
  }
  return [...new Set(out)].sort((a, b) => a - b);
}
const activate = async (id) => { console.log('# activate', id, Date.now() % 100000); sh(`xdotool windowactivate --sync ${id} 2>/dev/null || xdotool windowactivate ${id}`); await sleep(500); };
const parentOf = (name) => { const w = named(name); return w ? treeOf(w).parent : 0; };
async function waitWins(n, what) { await until(async () => mainWins().length === n, what, 12000); return mainWins(); }

let h = startRimba({ data, args: [page('a')] });
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'first page');
  await bridge('tab.open', { url: page('b') }); await sleep(1200);
  await until(async () => (await names()) === 'ab', 'a and b');
  const [w0] = await waitWins(1, 'one window');
  sh(`xdotool windowmove ${w0} 20 20 windowsize ${w0} 900 700`); await sleep(800);

  // ---- G-13 a second window with its own tabs
  await bridge('window.new'); await sleep(1500);
  let wins = await waitWins(2, 'a second window');
  const w1 = wins.find((w) => w !== w0);
  check('G-13 Ctrl+N\'s command opens a second Rimba window', !!w1, JSON.stringify(wins));
  await activate(w1);
  check('G-13 the new window starts with no tab (the new-tab state)', (await names()) === '', await names());
  if (named('Rimba command bar')) { sh('xdotool key Escape'); await sleep(400); }
  await bridge('tab.open', { url: page('c') }); await sleep(1500);
  check('G-13 a tab opened there is in the second window\'s list only', (await names()) === 'c', await names());
  const t0 = Date.now();
  await activate(w0);
  await until(async () => (await names()) === 'ab', 'the first window\'s list', 3000).catch(() => {});
  const ms = Date.now() - t0;
  check('G-13 activating the first window brings back its list (a, b)', (await names()) === 'ab', `${await names()} in ${ms} ms`);
  check('G-13 the sidebar is in the first window now', parentOf('Rimba sidebar') === w0 || (await (async () => { sh(`xdotool mousemove ${geometry(w0).x + 3} ${geometry(w0).y + 300}`); await sleep(800); return parentOf('Rimba sidebar') === w0; })()), `${parentOf('Rimba sidebar')} vs ${w0}`);
  await activate(w1);
  await until(async () => (await names()) === 'c', 'the second window\'s list', 3000).catch(() => {});
  check('G-13 activating the second window brings back its list (c)', (await names()) === 'c', await names());

  // ---- G-14 the panels work in the second window
  await bridge('cmd.open', { mode: 'new' }); await sleep(900);
  check('G-14 the command bar opens inside the second window', parentOf('Rimba command bar') === w1, `${parentOf('Rimba command bar')} vs ${w1}`);
  sh('xdotool key Escape'); await sleep(500);
  await bridge('settings.open'); await sleep(1500);
  check('G-14 Settings opens inside the second window', parentOf('Rimba Settings') === w1, `${parentOf('Rimba Settings')} vs ${w1}`);
  await bridge('settings.close'); await sleep(700);
  // typing reaches the second window's page
  const g1 = geometry(w1);
  const f = await cdp(page('c'), '(() => { const r = document.getElementById("t").getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()');
  sh(`xdotool mousemove ${Math.round(g1.x + f[0])} ${Math.round(g1.y + f[1])} click 1`); await sleep(500);
  sh('xdotool type --delay 50 hi'); await sleep(400);
  check('G-14 typing in the second window lands in its page', (await cdp(page('c'), 'document.getElementById("t").value')) === 'hi');

  // ---- G-15 Move to new window: the page goes live, no reload
  await activate(w0); await sleep(600);
  const bId = (await sidebarTabs()).find((t) => /split b/.test(t.title)).id;
  const origin0 = await cdp(page('b'), 'performance.timeOrigin');
  const ticks0 = await cdp(page('b'), 'window.ticks');
  await bridge('tab.window', { id: String(bId) }); await sleep(2000);
  wins = await waitWins(3, 'a third window');
  const w2 = wins.find((w) => w !== w0 && w !== w1);
  check('G-15 "Move to new window" opens a third window', !!w2, JSON.stringify(wins));
  // The window manager may not give a new window the keyboard (openbox here; KWin does): Rimba
  // follows whichever window it says is active, so the person's click on it is what counts.
  await activate(w2);
  await until(async () => (await names()) === 'b', 'third window has b', 3000).catch(() => {});
  check('G-15 the third window lists only b', (await names()) === 'b', await names());
  const origin1 = await cdp(page('b'), 'performance.timeOrigin');
  const ticks1 = await cdp(page('b'), 'window.ticks');
  check('G-15 b\'s page was not reloaded and kept running', origin0 === origin1 && ticks1 > ticks0, `${origin0} ${origin1} ticks ${ticks0} -> ${ticks1}`);
  const g2 = geometry(w2);
  const px = sh(`magick import -window root -crop 1x1+${g2.x + Math.round(g2.w * 0.7)}+${g2.y + Math.round(g2.h * 0.3)} -depth 8 txt:- | tail -1`);
  check('G-15 b\'s page shows in the third window', /40A040|3FA03F|41A141/i.test(px), px);
  sh(`magick import -window root ${join(OUT, 'three-windows.png')}`);
  // typing reaches the moved page
  const fb = await cdp(page('b'), '(() => { const r = document.getElementById("t").getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()');
  sh(`xdotool mousemove ${Math.round(g2.x + fb[0])} ${Math.round(g2.y + fb[1])} click 1`); await sleep(500);
  sh('xdotool type --delay 50 ok'); await sleep(400);
  check('G-15 typing in the moved page still works', (await cdp(page('b'), 'document.getElementById("t").value')) === 'ok');
  const flips = (logText(h).match(/\[window\] window \d+ active/g) || []).length;
  await sleep(1500);
  const flips2 = (logText(h).match(/\[window\] window \d+ active/g) || []).length;
  check('G-15 no back-and-forth between windows after the move', flips2 === flips, `${flips} -> ${flips2} switches in 1.5 s`);
  await activate(w0);
  await until(async () => (await names()) === 'a', 'first window has a', 3000).catch(() => {});
  check('G-15 the first window lists only a now', (await names()) === 'a', await names());

  // ---- G-17 closing one of several windows closes only its tabs
  sh(`python3 -I ${join(ROOT, 'tools/e2e/wmclose.py')} ${w2}`); await sleep(2000);
  wins = mainWins();
  check('G-17 closing the third window leaves two', wins.length === 2 && !wins.includes(w2), JSON.stringify(wins));
  check('G-17 Rimba is still running, b\'s page is closed', (await webPages()).every((t) => !/name=b/.test(t.url)) && (await webPages()).length === 2);
  await activate(w0);
  await until(async () => (await names()) === 'a', 'the first window\'s list after the close', 4000).catch(() => {});
  await bridge('tab.reopen'); await sleep(1800);
  check('G-17 Ctrl+Shift+T brings b back, in the window you are in', (await names()) === 'ab', await names());

  // ---- G-16 the windows come back after a restart
  await activate(w1);
  await until(async () => (await names()) === 'c', 'the second window\'s list before the restart', 4000).catch(() => {});
  sh(`xdotool windowmove ${w1} 700 120 windowsize ${w1} 700 600`); await sleep(1500);
  await bridge('tab.activate', { id: String((await sidebarTabs())[0].id) }); await sleep(1500);
  await sleep(800);
  console.log('saved:', JSON.stringify(dbRows(data, "SELECT key, value FROM ui_state WHERE key IN ('tab_windows', 'windows', 'splits')")), JSON.stringify(dbRows(data, 'SELECT position, url, active FROM tabs')));
  await stopRimba(h); await sleep(1000);
  console.log('saved at quit:', JSON.stringify(dbRows(data, "SELECT key, value FROM ui_state WHERE key IN ('tab_windows', 'windows')")), JSON.stringify(dbRows(data, 'SELECT position, url, active FROM tabs')));
  h = startRimba({ data });
  wins = await waitWins(2, 'two windows after the restart').catch(() => mainWins());
  check('G-16 after a restart there are two windows again', wins.length === 2, JSON.stringify(wins));
  await sleep(2500);
  const lists = {};
  for (const w of wins) { await activate(w); await sleep(900); lists[w] = await names(); }
  const vals = Object.values(lists).sort();
  check('G-16 one window has a and b, the other c', JSON.stringify(vals) === JSON.stringify(['ab', 'c']), JSON.stringify(lists));
  const second = wins.find((w) => lists[w] === 'c');
  const gs = second ? geometry(second) : null;
  check('G-16 the second window is back where it was (700, 120, 700 x 600)', !!gs && Math.abs(gs.w - 700) <= 4 && Math.abs(gs.h - 600) <= 4, JSON.stringify(gs));
  const first = wins.find((w) => lists[w] === 'ab');
  const gf = first ? geometry(first) : null;
  check('G-16 the first window is back at its size too (900 x 700)', !!gf && Math.abs(gf.w - 900) <= 4 && Math.abs(gf.h - 700) <= 4, JSON.stringify(gf));
  sh(`magick import -window root ${join(OUT, 'restored-windows.png')}`);

  // ---- G-16 the first window closed before the quit: the start opens c's window only
  sh(`python3 -I ${join(ROOT, 'tools/e2e/wmclose.py')} ${first}`); await sleep(2500);
  check('the first window closed, one left', mainWins().length === 1, JSON.stringify(mainWins()));
  await sleep(800);
  await stopRimba(h); await sleep(1000);
  h = startRimba({ data });
  await waitWins(1, 'one window after the restart').catch(() => {});
  await sleep(3000);
  wins = mainWins();
  if (wins[0]) await activate(wins[0]);
  check('G-16 with the first window closed before the quit, the start opens one window (no empty one), with c', wins.length === 1 && (await names()) === 'c', `${JSON.stringify(wins)} ${await names()}`);
} catch (e) { console.log('FAIL script error —', e.message, e.stack?.split('\n')[1]); } finally { await stopRimba(h); srv.close(); }
