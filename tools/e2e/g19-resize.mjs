// RETIRED (kaizen run 2026-11-27-one-window): Rimba's own resize strips are gone since phase 10: the window manager's frame resizes the window. g61-one-window.mjs checks a window-manager resize and the 640 x 480 minimum instead.
// Kept for its history; it exits at once.
console.log('SKIP retired: see the comment at the top');
process.exit(0);
// G-19: resize the frameless window by dragging each edge and corner (xdotool on Xvfb with
// Openbox), the cursor strips exist, the left-edge sidebar reveal still works, and the window
// stops at 640x480.
import { sleep, sh, windowId, geometry, startRimba, stopRimba, until, serve, webPages, sidebarTabs, check, logText } from './lib.mjs';
const srv = serve(8130);
const h = startRimba({ args: ['http://localhost:8130/tab-page.html?name=A'] });
const mm = (x, y) => sh(`xdotool mousemove ${Math.max(0, Math.round(x))} ${Math.max(0, Math.round(y))}`);
const drag = async (x, y, dx, dy) => { mm(x, y); await sleep(250); sh('xdotool mousedown 1'); await sleep(200); for (const f of [0.25, 0.5, 0.75, 1]) { mm(Math.round(x + dx * f), Math.round(y + dy * f)); await sleep(90); } sh('xdotool mouseup 1'); await sleep(500); };
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  await sleep(1500);
  const wid = () => windowId();
  const reset = async () => { const w = wid(); sh(`xdotool windowsize ${w} 1000 700 windowmove ${w} 200 100`); await sleep(700); return geometry(w); };
  const cases = [
    ['E edge', (g) => [g.x + g.w - 3, g.y + g.h / 2, 100, 0], (a, b) => b.w === a.w + 100 && b.x === a.x],
    ['S edge', (g) => [g.x + g.w / 2, g.y + g.h - 3, 0, 60], (a, b) => b.h === a.h + 60 && b.y === a.y],
    ['W edge', (g) => [g.x + 3, g.y + g.h / 2 + 50, -80, 0], (a, b) => b.w === a.w + 80 && b.x === a.x - 80],
    ['N edge', (g) => [g.x + g.w / 2, g.y + 3, 0, -50], (a, b) => b.h === a.h + 50 && b.y === a.y - 50],
    ['SE corner', (g) => [g.x + g.w - 4, g.y + g.h - 4, 70, 50], (a, b) => b.w === a.w + 70 && b.h === a.h + 50],
    ['NE corner', (g) => [g.x + g.w - 4, g.y + 4, 60, -40], (a, b) => b.w === a.w + 60 && b.h === a.h + 40 && b.y === a.y - 40],
    ['SW corner', (g) => [g.x + 4, g.y + g.h - 4, -50, 40], (a, b) => b.w === a.w + 50 && b.h === a.h + 40 && b.x === a.x - 50],
    ['NW corner', (g) => [g.x + 4, g.y + 4, -40, -30], (a, b) => b.w === a.w + 40 && b.h === a.h + 30 && b.x === a.x - 40 && b.y === a.y - 30],
  ];
  for (const [name, f, ok] of cases) {
    const a = await reset();
    const [x, y, dx, dy] = f(a);
    await drag(Math.round(x), Math.round(y), dx, dy);
    const b = geometry(wid());
    check(`G-19 dragging the ${name} resizes the window`, ok(a, b), `${a.w}x${a.h}@${a.x},${a.y} -> ${b.w}x${b.h}@${b.x},${b.y}`);
  }
  // minimum size
  let a = await reset();
  await drag(a.x + a.w - 3, a.y + a.h / 2, -2000, 0);
  let b = geometry(wid());
  check('G-19 the window stops at 640 wide', b.w === 640, `${b.w}`);
  a = await reset();
  await drag(a.x + a.w / 2, a.y + a.h - 3, 0, -2000);
  b = geometry(wid());
  check('G-19 the window stops at 480 high', b.h === 480, `${b.h}`);
  // cursor strips: eight input-only children on the window, each with its own resize cursor
  a = await reset();
  const tree = sh(`xwininfo -tree -id ${wid()}`);
  const kids = [...tree.matchAll(/^\s+(0x[0-9a-f]+) \(has no name\)/gm)].map((m) => m[1]);
  const inputOnly = kids.filter((k) => /InputOnly/.test(sh(`xwininfo -id ${k} 2>&1 || true`)));
  check('G-19 eight input-only strips (the resize cursors) sit on the window edges and corners', inputOnly.length === 8, `${inputOnly.length} input-only children of ${kids.length} unnamed`);
  // maximised windows do not resize from their edges
  // left-edge sidebar reveal still works with the strips there
  a = await reset();
  mm(a.x + 300, a.y + 300); await sleep(300);
  for (const dx of [150, 100, 60, 30, 12, 5, 4, 3]) { mm(a.x + dx, a.y + 300 + (dx % 3)); await sleep(40); }
  await sleep(900);
  check('G-19 the left-edge sidebar reveal still works', sh('xdotool search --onlyvisible --name "Rimba sidebar" 2>/dev/null || true').trim() !== '');
  void logText;
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
