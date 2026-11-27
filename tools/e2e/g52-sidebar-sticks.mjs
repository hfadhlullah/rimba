// The sidebar sticks to its window (run 2, bug "the sidebar came loose"): since the tidy-panels run
// it is a child X window of its tab window (before, an override-redirect top-level, which KWin on
// Wayland kept above other applications and on every desktop), so the window manager never sees
// it; it follows its tab window when that moves or is resized, and when anything else moves or
// resizes it (a tool here) it goes back to where it belongs. Pinned and unpinned, widths as designed.
// Usage: node g52-sidebar-sticks.mjs     (see run.sh)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, check, startRimba, stopRimba, until, serve, bridge, sidebarTabs, mainWin, geometry, hoverEdge, treeOf, named, TMP } from './lib.mjs';
import { depthOf } from './panel-lib.mjs';

const srv = serve(8173, { '/p.html': (q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end('<title>P</title><body>page'); } });
const data = mkdtempSync(join(TMP, 'rimba-g52-'));
const sw = (w) => Math.min(320, Math.max(240, Math.floor(w / 5)));
let h;
// Where the sidebar's window should be for the tab window `g`: the panel is 8 px inside it; a
// 32-bit window also holds its shadow margin (8 px left, top and bottom, 56 px right).
const expected = (g, deep) => (deep
  ? { x: g.x, y: g.y, w: sw(g.w) + 64, h: g.h }
  : { x: g.x + 8, y: g.y + 8, w: sw(g.w), h: g.h - 16 });
const eq = (a, b) => a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h;
const side = () => { const id = named('Rimba sidebar'); return id ? { id, ...geometry(id) } : null; };
const stable = async (g, what) => {
  // Unpinned, the panel closes when the pointer leaves it: keep it revealed.
  if (what === 'unpinned' && !named('Rimba sidebar')) { await hoverEdge(mainWin(), 300); await sleep(700); }
  for (let i = 0; i < 25; i++) { const s = side(); if (s && eq(s, expected(g, depthOf(s.id) === 32))) return s; await sleep(120); }
  const s = side(); return { bad: true, s, want: s && expected(g, depthOf(s.id) === 32) };
};
try {
  h = startRimba({ data, args: ['http://localhost:8173/p.html'] });
  await until(async () => (await sidebarTabs()).length === 1, 'the page');
  await sleep(1500);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 100 60 windowsize ${win} 1100 700`); await sleep(900);
  for (const pinned of [true, false]) {
    const tag = pinned ? 'pinned' : 'unpinned';
    await bridge('sidebar.pin', { on: pinned ? '1' : '0' }); await sleep(1000);
    if (!pinned) { await hoverEdge(win, 300); await sleep(900); }
    let g = geometry(win);
    let s = await stable(g, tag);
    check(`${tag}: the sidebar is 8 px inside its window at the designed width`, !s.bad, JSON.stringify(s));
    const sid = named('Rimba sidebar');
    check(`${tag}: the window manager never sees it (a child of its tab window)`, treeOf(sid).parent === +win, JSON.stringify(treeOf(sid)));
    // Moved or resized by something else: it goes back.
    sh(`xdotool windowmove ${sid} 400 300`); await sleep(300);
    s = await stable(g, tag);
    check(`${tag}: moved by a tool, it goes back`, !s.bad, JSON.stringify(s));
    sh(`xdotool windowsize ${sid} 1000 500`); await sleep(300);
    s = await stable(g, tag);
    check(`${tag}: resized by a tool to 1000 wide, it goes back to its width`, !s.bad, JSON.stringify(s));
    // The tab window moves and is resized: it follows.
    sh(`xdotool windowmove ${win} 150 90`); await sleep(700); g = geometry(win);
    s = await stable(g, tag);
    check(`${tag}: the window moved, the sidebar followed`, !s.bad, JSON.stringify(s));
    sh(`xdotool windowsize ${win} 1280 760`); await sleep(900); g = geometry(win);
    s = await stable(g, tag);
    check(`${tag}: the window was resized, the sidebar followed (width ${sw(g.w)})`, !s.bad, JSON.stringify(s));
    // Alt+drag on it (the gesture that moves any window under KWin): it stays.
    const gs = geometry(named('Rimba sidebar'));
    // (on the address button: the empty parts of the sidebar are its own "drag the window" areas)
    sh(`xdotool mousemove ${gs.x + 100} ${gs.y + 70} keydown alt mousedown 1 mousemove ${gs.x + 400} ${gs.y + 400} mouseup 1 keyup alt`); await sleep(500);
    g = geometry(win);
    s = await stable(g, tag);
    check(`${tag}: alt+drag does not move it`, !s.bad, JSON.stringify(s));
    sh(`xdotool windowmove ${win} 100 60 windowsize ${win} 1100 700`); await sleep(800);
  }
  // Above the page: the topmost of its tab window's children (Chromium's own drawing window included).
  const t = treeOf(named('Rimba sidebar'));
  check('it is above the page in its tab window', t.siblings.at(-1) === +named('Rimba sidebar'), JSON.stringify(t));
} catch (e) { check('run', false, String(e)); }
finally { if (h) await stopRimba(h); srv.close(); }
