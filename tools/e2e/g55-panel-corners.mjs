// Corners of the off-screen command bar, drop zone and sidebar (run 2; the toast is g46). The page
// behind is flat #ff00ff, so a pixel's colour says what is there.
//   composited (E2E_COMPOSITOR=xcompmgr|picom): the window is 32-bit; each corner of the panel has
//     at least 3 blended pixels; the pixel just outside the curve is page (or page under a shadow),
//     never the panel colour or black.
//   none: the window is 24-bit; every pixel just outside each corner is exactly the page.
// The sidebar is unpinned and revealed (pinned it is flat and square by design: g50).
// Since the tidy-panels run the command bar and the sidebar are child windows of the tab window,
// which the X server draws without alpha: 24-bit and stepped (the none case) with a compositor too.
// Usage: E2E_COMPOSITOR=xcompmgr node g55-panel-corners.mjs     (see run.sh)
import { mkdtempSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, named, until, startRimba, stopRimba, check, hoverEdge, TMP } from './lib.mjs';
import { depthOf, panelRect, pixelAt, box, pageLike, isPage } from './panel-lib.mjs';
// The corner pieces are off by default (they kept KDE's dock from minimising Rimba): on here.
process.env.RIMBA_CORNERS ??= '1';

const MODE = process.env.E2E_COMPOSITOR || 'none';
const PORT = 8476;
const srv = createServer((q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end('<body style="margin:0;background:#ff00ff"><div style="height:100vh"></div>'); }).listen(PORT, '127.0.0.1');
const data = mkdtempSync(join(TMP, 'rimba-g55-'));
const shotPath = join(data, 's.png');
const snap = () => sh(`magick import -window root ${shotPath}`);
let h;
// The panel's rectangle: the window less its margin (8, 8, 56, 8 for the sidebar).
const rectOf = (win, kind) => {
  const g = geometry(win);
  if (depthOf(win) !== 32) return g;
  if (kind === 'sidebar') return { x: g.x + 8, y: g.y + 8, w: g.w - 8 - 56, h: g.h - 16 };
  return panelRect(win, kind);
};
async function corners(label, win, kind, R = 16) {
  snap();
  const depth = depthOf(win), r = rectOf(win, kind);
  const at = { tl: [r.x, r.y], tr: [r.x + r.w - R, r.y], bl: [r.x, r.y + r.h - R], br: [r.x + r.w - R, r.y + r.h - R] };
  const embedded = kind === 'cmd' || kind === 'sidebar';
  if (MODE === 'none' || embedded) {
    check(`${label}: 24-bit window${embedded ? ' (in the tab window)' : ' without a compositor'}`, depth === 24, `depth ${depth}`);
    const out = [[r.x, r.y], [r.x + r.w - 1, r.y], [r.x, r.y + r.h - 1], [r.x + r.w - 1, r.y + r.h - 1]];
    const bad = out.filter(([x, y]) => !isPage(pixelAt(shotPath, x, y))).length;
    check(`${label}: the four corner pixels are exactly the page (clipped, stepped)`, bad === 0, `${bad} of 4 differ`);
  } else {
    check(`${label}: 32-bit window with a compositor`, depth === 32, `depth ${depth}`);
    const panel = pixelAt(shotPath, r.x + r.w / 2 | 0, r.y + 30);
    const near = (a, b) => Math.abs(a[0] - b[0]) <= 12 && Math.abs(a[1] - b[1]) <= 12 && Math.abs(a[2] - b[2]) <= 12;
    for (const [k, [bx, by]] of Object.entries(at)) {
      const blended = box(shotPath, bx, by, R, R).filter((p) => !pageLike(p) && !near(p, panel)).length;
      check(`${label}: ${k} corner has anti-aliased pixels`, blended >= 3, `${blended} blended`);
    }
    const out = pixelAt(shotPath, r.x + 1, r.y + 1);
    check(`${label}: the pixel outside the curve is page (under a shadow), not the panel or black`, pageLike(out) && !near(out, panel), `rgb ${out}`);
  }
}
try {
  h = startRimba({ data, args: [`http://127.0.0.1:${PORT}/`] });
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 100 60 windowsize ${win} 1100 700`); await sleep(1200);
  const g = geometry(win);
  for (const theme of ['light', 'dark']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(800);
    await bridge('sidebar.pin', { on: '0' }); move(g.x + g.w / 2, g.y + g.h - 40); await sleep(1500);
    await bridge('cmd.open', { mode: 'new' });
    await corners(`command bar (${theme})`, await until(() => named('Rimba command bar'), 'the bar', 4000), 'cmd');
    await bridge('cmd.close'); await sleep(900);
    await bridge('drop.show'); await sleep(900);
    await corners(`drop zone (${theme})`, await until(() => named('Rimba drop zone'), 'the zone', 4000), 'zone');
    await bridge('drop.hide'); await sleep(800);
    await hoverEdge(win, 300); await sleep(1200);
    await corners(`sidebar (${theme})`, await until(() => named('Rimba sidebar'), 'the sidebar', 4000), 'sidebar');
    move(g.x + g.w / 2, g.y + g.h - 40); await sleep(1500);
  }
} catch (e) { check('run', false, String(e)); }
finally { if (h) await stopRimba(h); srv.close(); }
