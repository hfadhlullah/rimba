// G-12, G-13, G-14, G-15, G-04 (card corner): the Zen-style pinned layout. Pinned, the page is a
// rounded card 8 px from the window's edges and 8 px right of the sidebar, on a window of the
// sidebar's colour, and the sidebar sits flat on that colour. Unpinned the page runs edge to
// edge. The page is a flat magenta with a 4 px cyan stripe at its left edge, so a pixel's
// colour says what is there.
//   E2E_COMPOSITOR=none|xcompmgr|picom [E2E_SIZE=1440x900] tools/e2e/run.sh g50-pinned-layout.mjs
//   SHOTS=<dir> keeps the screenshots (pinned-light.png, pinned-dark.png, ...).
import { mkdtempSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, until, startRimba, stopRimba, check, results, TMP } from './lib.mjs';
import { pixelAt, box, isPage } from './panel-lib.mjs';
// The corner pieces are off by default (they kept KDE's dock from minimising Rimba): on here.
process.env.RIMBA_CORNERS ??= '1';

const MODE = process.env.E2E_COMPOSITOR || 'none';
const PORT = 8501;
let clicks = 0;
const srv = createServer((q, r) => {
  if (q.url.startsWith('/click')) { clicks++; r.writeHead(204); r.end(); return; }
  r.writeHead(200, { 'content-type': 'text/html' });
  r.end('<body style="margin:0;background:#ff00ff"><div style="position:fixed;left:0;top:0;width:4px;height:100%;background:#00ffff"></div><script>document.addEventListener("mousedown",()=>fetch("/click"))</script><div style="height:100vh"></div>');
}).listen(PORT, '127.0.0.1');
const data = mkdtempSync(join(TMP, 'rimba-g50-'));
const h = startRimba({ data, args: [`http://127.0.0.1:${PORT}/`] });
const shotPath = join(data, 's.png');
const snap = (name) => { sh(`magick import -window root ${shotPath}`); if (name && process.env.SHOTS) sh(`cp ${shotPath} ${process.env.SHOTS}/${name}.png`); };
const SURFACE = { dark: [0x21, 0x36, 0x25], light: [0xe7, 0xf0, 0xe2] };
const near = (a, b, t = 2) => a.every((v, i) => Math.abs(v - b[i]) <= t);
const sw = (w) => Math.min(320, Math.max(240, Math.floor(w / 5)));
const pageWidth = () => cdp(`127.0.0.1:${PORT}`, 'innerWidth');

try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  const win = mainWin();
  const [W, H] = (process.env.E2E_SIZE || '1440x900').split('x').map(Number);
  const ww = Math.min(1100, W - 200), wh = Math.min(700, H - 120);
  sh(`xdotool windowmove ${win} 100 60 windowsize ${win} ${ww} ${wh}`);
  await sleep(1500);
  const g = geometry(win);
  for (const theme of ['light', 'dark']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(800);
    const surf = SURFACE[theme];
    for (const pinned of [true, false]) {
      await bridge('sidebar.pin', { on: pinned ? '1' : '0' }); await sleep(1200);
      move(g.x + g.w / 2, g.y + g.h / 2); await sleep(700);
      snap(`${pinned ? 'pinned' : 'unpinned'}-${theme}-${MODE}`);
      const tag = `${pinned ? 'pinned' : 'unpinned'}, ${theme}`;
      const left = pinned ? 8 + sw(g.w) + 8 : 0;
      const inset = pinned ? 8 : 0;
      const card = { x: g.x + left, y: g.y + inset, w: g.w - left - inset, h: g.h - 2 * inset };
      // The page's width is the card's width.
      const iw = await pageWidth();
      check(`G-12 the page is ${card.w} px wide: the card (${tag})`, Math.abs(iw - card.w) <= 1, `innerWidth ${iw}`);
      // The cyan stripe is at the card's left edge.
      const row = box(shotPath, g.x, g.y + g.h / 2 | 0, g.w, 1);
      const first = row.findIndex(([r, gg, b]) => r === 0 && gg === 255 && b === 255);
      check(`G-12 the page's left edge is at the card's left edge (${tag})`, first >= 0 && Math.abs(first - left) <= 1, `stripe at ${first}, card left ${left}`);
      if (pinned) {
        // The window colour in the margins and between the sidebar and the card.
        const probes = { top: [g.x + g.w / 2, g.y + 4], bottom: [g.x + g.w / 2, g.y + g.h - 5], right: [g.x + g.w - 5, g.y + g.h / 2], gap: [g.x + 8 + sw(g.w) + 4, g.y + g.h / 2], 'left of the sidebar': [g.x + 3, g.y + g.h / 2] };
        for (const [k, [x, y]] of Object.entries(probes)) {
          const p = pixelAt(shotPath, x | 0, y | 0);
          check(`G-13 the ${k} margin is the sidebar colour (${tag})`, near(p, surf), `${p} want ${surf}`);
        }
        // The sidebar sits flat on it: an empty pixel inside where the panel used to be.
        const empty = pixelAt(shotPath, g.x + 8 + sw(g.w) - 3, g.y + g.h / 2 | 0);
        check(`G-15 the pinned sidebar is flat on the window colour: no panel edge or ring (${tag})`, near(empty, surf), `${empty}`);
        // No grey margins: every sampled pixel of the top margin row is the surface colour.
        const rowTop = box(shotPath, g.x + 20, g.y + 4, g.w - 40, 1);
        const bad = rowTop.filter((p) => !near(p, surf)).length;
        check(`G-13 the whole top margin is the sidebar colour, no grey or black (${tag})`, bad === 0, `${bad} of ${rowTop.length} pixels differ`);
        // The card's corners are rounded: the corner pixel is the window colour, 10 px in the page.
        for (const [k, [cx, cy]] of Object.entries({ tl: [card.x, card.y], tr: [card.x + card.w - 1, card.y], bl: [card.x, card.y + card.h - 1], br: [card.x + card.w - 1, card.y + card.h - 1] })) {
          const px = pixelAt(shotPath, cx, cy);
          const bx = k.endsWith('l') ? cx : cx - 9, by = k.startsWith('t') ? cy : cy - 9;
          const area = box(shotPath, bx, by, 10, 10);
          const surfaceOnly = area.filter((p) => near(p, surf)).length;
          const pageOnly = area.filter((p) => isPage(p) || (p[1] === 255 && p[0] === 0)).length;
          const blended = 100 - surfaceOnly - pageOnly;
          if (MODE === 'none') {
            check(`G-14 the ${k} card corner is rounded, stepped: only the window colour or the page (${tag})`, near(px, surf) && blended === 0, `corner ${px}, ${blended} blended`);
          } else {
            check(`G-14 the ${k} card corner is rounded and anti-aliased (${tag})`, near(px, surf) && blended >= 3, `corner ${px}, ${blended} blended`);
          }
        }
        // A click on the card's corner pixel reaches the page: the corner pieces take no pointer.
        const before = clicks;
        move(card.x + 5, card.y + 5); await sleep(150); sh('xdotool click 1'); await sleep(400);
        check(`G-04 a click near the card corner reaches the page (${tag})`, clicks === before + 1, `${before} -> ${clicks}`);
      } else {
        const p = pixelAt(shotPath, g.x + g.w / 2 | 0, g.y + 3);
        check(`G-12 unpinned: the page runs edge to edge (${tag})`, isPage(p) || near(p, [255, 0, 255], 2), `${p}`);
      }
    }
  }
  // Pin and unpin ten times: the layout comes back to the same card every time.
  for (let i = 0; i < 10; i++) { await bridge('sidebar.pin', { on: i % 2 ? '0' : '1' }); await sleep(250); }
  await bridge('sidebar.pin', { on: '1' }); await sleep(1000);
  const iw2 = await pageWidth();
  check('G-12 after ten pin/unpin toggles the card is the same', Math.abs(iw2 - (g.w - (8 + sw(g.w) + 8) - 8)) <= 1, `innerWidth ${iw2}`);
  // A resize keeps the card.
  sh(`xdotool windowsize ${win} 900 600`); await sleep(1200);
  const g2 = geometry(win);
  const iw3 = await pageWidth();
  check('G-12 after a resize the card follows (page width = window less the sidebar and 8 px gaps)', Math.abs(iw3 - (g2.w - (8 + sw(g2.w) + 8) - 8)) <= 1, `innerWidth ${iw3}, window ${g2.w}`);
} catch (e) {
  check('g50 ran to the end', false, e.message);
} finally {
  await stopRimba(h); srv.close();
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
