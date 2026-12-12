// RETIRED (kaizen run 2026-11-27-one-window): Rimba's 8 px window corner mask is gone since phase 10: the window manager's frame draws the corners. tools/e2e/kwin/one_window.py K13 compares them with another application's instead.
// Kept for its history; it exits at once.
console.log('SKIP retired: see the comment at the top');
process.exit(0);
// G-11: the main window has 8 px rounded corners when restored and square ones when maximised.
// The desktop is a flat green (root window background), the page a flat magenta: a corner pixel that the shape
// cut away shows the desktop. (A 1-bit shape: the edge is stepped, not anti-aliased; CEF 156 has
// no see-through main window.)
//   E2E_COMPOSITOR=none|xcompmgr tools/e2e/run.sh g48-window-corners.mjs     (needs `just build`)
import { mkdtempSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, sh, cdp, bridge, mainWin, geometry, until, startRimba, stopRimba, check, results, TMP } from './lib.mjs';
import { pixelAt } from './panel-lib.mjs';
// The corner pieces are off by default (they kept KDE's dock from minimising Rimba): on here.
process.env.RIMBA_CORNERS ??= '1';

const PORT = 8481;
const srv = createServer((q, r) => {
  r.writeHead(200, { 'content-type': 'text/html' });
  r.end('<body style="margin:0;background:#ff00ff"><div style="height:100vh"></div>');
}).listen(PORT, '127.0.0.1');
const data = mkdtempSync(join(TMP, 'rimba-g48-'));
// The desktop colour (xsetroot is not in the toolbox): the root window's background, painted.
sh(`python3 -I -c "from Xlib import display; d = display.Display(); r = d.screen().root; r.change_attributes(background_pixel=0x00ff00); r.clear_area(); d.sync()"`);
const h = startRimba({ data, args: [`http://127.0.0.1:${PORT}/`] });
const shotPath = join(data, 's.png');
const snap = (name) => { sh(`magick import -window root ${shotPath}`); if (name && process.env.SHOTS) sh(`cp ${shotPath} ${process.env.SHOTS}/${name}.png`); };
let GREEN = [0, 255, 0]; // the desktop colour, read from the screen below (a compositor paints its own)
const same = (a, b) => a.every((v, i) => Math.abs(v - b[i]) <= 2);
try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 100 60 windowsize ${win} 1100 700`);
  await sleep(1500);
  const g = geometry(win);
  const corners = { tl: [g.x, g.y], tr: [g.x + g.w - 1, g.y], bl: [g.x, g.y + g.h - 1], br: [g.x + g.w - 1, g.y + g.h - 1] };
  const inner = { tl: [g.x + 8, g.y + 8], tr: [g.x + g.w - 9, g.y + 8], bl: [g.x + 8, g.y + g.h - 9], br: [g.x + g.w - 9, g.y + g.h - 9] };
  snap(`window-corners-${process.env.E2E_COMPOSITOR || 'none'}`);
  GREEN = pixelAt(shotPath, 20, 880);
  for (const k of Object.keys(corners)) {
    check(`G-11 restored: the ${k} corner pixel is the desktop (cut away)`, same(pixelAt(shotPath, ...corners[k]), GREEN), `${pixelAt(shotPath, ...corners[k])}`);
    check(`G-11 restored: 8 px in, the ${k} pixel is the page`, same(pixelAt(shotPath, ...inner[k]), [255, 0, 255]), `${pixelAt(shotPath, ...inner[k])}`);
  }
  const edge = pixelAt(shotPath, g.x + g.w / 2 | 0, g.y);
  check('G-11 restored: the top edge between the corners is the window (not cut)', same(edge, [255, 0, 255]), `${edge}`);
  // Maximised: square.
  await bridge('window.max'); await sleep(1500);
  snap(`window-corners-max-${process.env.E2E_COMPOSITOR || 'none'}`);
  const gm = geometry(win);
  const tl = pixelAt(shotPath, gm.x, gm.y), br = pixelAt(shotPath, gm.x + gm.w - 1, gm.y + gm.h - 1);
  check('G-11 maximised: the corners are square (the page reaches the corner pixel)', !same(tl, GREEN) && !same(br, GREEN) && gm.w >= 1400, `tl ${tl} br ${br} window ${JSON.stringify(gm)}`);
  await bridge('window.max'); await sleep(1500);
  snap();
  const gr = geometry(win);
  check('G-11 restored again: the corners are rounded again', same(pixelAt(shotPath, gr.x, gr.y), GREEN) && gr.w < 1400, `tl ${pixelAt(shotPath, gr.x, gr.y)} window ${JSON.stringify(gr)}`);
} catch (e) {
  check('g48 ran to the end', false, e.message);
} finally {
  await stopRimba(h); srv.close();
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
