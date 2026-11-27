// RETIRED (kaizen run 2026-11-27-one-window): The sidebar no longer moves or maximises the window since phase 10 (user decision 2026-11-27, native frame): the title bar does. g03-nav.mjs checks that the double-click no longer maximises.
// Kept for its history; it exits at once.
console.log('SKIP retired: see the comment at the top');
process.exit(0);
// The off-screen sidebar still moves and maximises its window: a double-click on its empty area
// maximises the tab window (and again restores it), and a drag of the empty area moves it.
// Usage: node g56-sidebar-window.mjs     (see run.sh)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, sh, startRimba, stopRimba, until, bridge, TMP, mainWin, geometry, move, check, named } from './lib.mjs';

const data = mkdtempSync(join(TMP, 'rimba-g56-'));
let h;
try {
  h = startRimba({ data, args: ['about:blank'] });
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000); await sleep(2000);
  const win = mainWin(); sh(`xdotool windowmove ${win} 100 60 windowsize ${win} 1100 700`); await sleep(900);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1000);
  const spot = async () => {
    const r = await cdp('#sidebar', `(() => { const r = document.querySelector('.side__fill').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
    const go = (await cdp('#sidebar', 'window.__origin ?? 0')) || 0; const gm = geometry(win);
    return [gm.x + 8 + go + r[0], gm.y + 8 + r[1]];
  };
  let [x, y] = await spot();
  move(x, y); await sleep(300); sh('xdotool click --repeat 2 --delay 80 1'); await sleep(900);
  const big = geometry(win);
  check('double-click on the sidebar empty area maximises the window', big.w > 1300, JSON.stringify(big));
  [x, y] = await spot();
  move(x, y); await sleep(300); sh('xdotool click --repeat 2 --delay 80 1'); await sleep(900);
  check('...and again restores it', geometry(win).w === 1100, JSON.stringify(geometry(win)));
  [x, y] = await spot(); const before = geometry(win);
  move(x, y); await sleep(300); sh('xdotool mousedown 1'); for (let i = 1; i <= 10; i++) { move(x + i * 12, y + i * 6); await sleep(40); } sh('xdotool mouseup 1'); await sleep(700);
  const after = geometry(win);
  check('a drag of the empty area moves the window', after.x > before.x + 60 && after.y > before.y + 30, `${JSON.stringify(before)} -> ${JSON.stringify(after)}`);
  const s = named('Rimba sidebar');
  check('the sidebar moved with it', !!s && geometry(s).x === after.x + 8 && geometry(s).y === after.y + 8, `${s && JSON.stringify(geometry(s))} window ${JSON.stringify(after)}`);
} catch (e) { check('run', false, String(e)); }
finally { if (h) await stopRimba(h); }
