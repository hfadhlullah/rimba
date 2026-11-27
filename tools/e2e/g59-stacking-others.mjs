// Panels stay with their tab window (fix round 1 of "see-through panels", run 2): another
// application's window placed over Rimba stays above the sidebar after the sidebar is revealed
// again; a tab window that is unmapped or minimised leaves no panel on screen (and the panels
// come back with it); and the keyboard goes back to the page when the sidebar that had it hides.
// Usage: node g59-stacking-others.mjs     (see run.sh; E2E_COMPOSITOR=xcompmgr for the see-through case)
import { mkdtempSync } from 'node:fs';
import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { sleep, sh, move, click, check, startRimba, stopRimba, until, serve, bridge, sidebarTabs, mainWin, geometry, hoverEdge, rootStack, named, TMP, DISPLAY } from './lib.mjs';

const srv = serve(8175, { '/p.html': (q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end('<title>P</title><body><input id=i>page'); } });
const data = mkdtempSync(join(TMP, 'rimba-g59-'));
const here = new URL('.', import.meta.url).pathname;
let h, foreign;
const idx = (name) => rootStack().findIndex((w) => w.name === name);
try {
  h = startRimba({ data, args: ['http://localhost:8175/p.html'] });
  await until(async () => (await sidebarTabs()).length === 1, 'the page');
  await sleep(1500);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 100 60 windowsize ${win} 1100 700`); await sleep(1000);
  const g = geometry(win);

  // 1. Another application over Rimba stays above the sidebar after a reveal.
  await bridge('sidebar.pin', { on: '0' }); await sleep(900);
  foreign = spawn('python3', ['-I', join(here, 'foreign.py'), String(g.x + 20), String(g.y + 100), '500', '300'], { env: { ...process.env, DISPLAY }, stdio: 'inherit' });
  await until(async () => !!named('Foreign app'), 'the foreign window');
  await sleep(500);
  // The reveal needs Rimba to be the active application: the foreign window is only a cover.
  sh(`xdotool windowactivate ${win}`); await sleep(500);
  sh(`xdotool windowraise ${named('Foreign app')}`); await sleep(300);
  for (const how of ['reveal', 'pin']) {
    if (how === 'reveal') { await hoverEdge(win, 50); await sleep(900); }
    else { await bridge('sidebar.pin', { on: '1' }); await sleep(900); }
    check(`${how}: the sidebar is on screen`, !!named('Rimba sidebar'));
    const order = rootStack().map((w) => w.name);
    check(`${how}: the foreign window stays above the sidebar`, order.indexOf('Foreign app') > order.indexOf('Rimba sidebar') && order.indexOf('Rimba sidebar') >= 0, order.join(' < '));
    check(`${how}: the sidebar is above its tab window`, order.indexOf('Rimba sidebar') > order.findIndex((n) => n && !/^(Rimba|Foreign)/.test(n)), order.join(' < '));
    await bridge('sidebar.pin', { on: '0' }); await sleep(900);
    move(g.x + g.w / 2, g.y + g.h - 40); await sleep(900);
  }
  // A click on the tab window raises it (restack): the sidebar goes back above it, below the foreign window only if that was above.
  await bridge('sidebar.pin', { on: '1' }); await sleep(900);
  sh(`xdotool windowraise ${named('Foreign app')}`); await sleep(400);
  await bridge('sidebar.pin', { on: '0' }); await sleep(500);
  await bridge('sidebar.pin', { on: '1' }); await sleep(900);
  let order = rootStack().map((w) => w.name);
  check('foreign raised, sidebar pinned again: the foreign window is still above', order.indexOf('Foreign app') > order.indexOf('Rimba sidebar'), order.join(' < '));
  sh(`xdotool windowactivate ${win}`); await sleep(900);
  order = rootStack().map((w) => w.name);
  check('the tab window raised: the sidebar is above it again', order.indexOf('Rimba sidebar') > order.findIndex((n) => n && !/^(Rimba|Foreign)/.test(n)), order.join(' < '));
  foreign.kill(); foreign = null; await sleep(300);

  // 2. Unmapped or minimised tab window: no panel stays on screen; they return with it.
  const panels = () => ['Rimba sidebar', 'Rimba drop zone', 'Rimba toast', 'Rimba hint', 'Rimba command bar'].filter((n) => named(n));
  check('before: the sidebar is on screen', panels().includes('Rimba sidebar'), panels().join());
  sh(`xdotool windowunmap ${win}`); await sleep(1000);
  check('the tab window unmapped: no panel is on screen', panels().length === 0, panels().join());
  sh(`xdotool windowmap ${win}`); await sleep(1200);
  check('mapped again: the sidebar is back', panels().includes('Rimba sidebar'), panels().join());
  sh(`xdotool windowminimize ${win}`); await sleep(1000);
  check('the tab window minimised: no panel is on screen', panels().length === 0, panels().join());
  sh(`xdotool windowmap ${win}`); sh(`xdotool windowactivate ${win}`); await sleep(1200);
  check('restored: the sidebar is back', panels().includes('Rimba sidebar'), panels().join());

  // 3. The keyboard goes back to the page when the sidebar that had it hides.
  await bridge('sidebar.pin', { on: '0' }); await sleep(900);
  await hoverEdge(win, 100); await sleep(900);
  const sid = named('Rimba sidebar');
  const gs = geometry(sid);
  const focusId = () => { try { return sh('xdotool getwindowfocus').trim(); } catch { return ''; } };
  await click(gs.x + 100, gs.y + gs.h / 2); await sleep(500);
  check('a click in the sidebar gives it the keyboard', focusId() === sid, `focus ${focusId()} sidebar ${sid}`);
  move(g.x + g.w / 2, g.y + g.h - 40); await sleep(1500);
  check('the sidebar hid', !named('Rimba sidebar'));
  const root = /id: (0x[0-9a-f]+)/.exec(sh('xwininfo -root'))[1];
  const f = focusId();
  check('the keyboard is back in the page, not on the root window', f !== '' && +f !== +root && f !== sid, `focus ${f} root ${root}`);
} catch (e) { check('run', false, String(e)); }
finally { if (foreign) foreign.kill(); if (h) await stopRimba(h); srv.close(); }
