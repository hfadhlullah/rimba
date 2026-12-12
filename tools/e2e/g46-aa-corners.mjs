// Spike gate and G-02/G-03 of the see-through panels: the toast drawn off-screen into a window of
// Rimba's own. The page behind is a flat magenta, so a pixel's colour says what is there.
//   composited (E2E_COMPOSITOR=xcompmgr|picom): the window is 32-bit (depth 32); each corner of
//     the pill has at least 3 blended pixels (neither the page nor the panel colour); the pixel
//     outside the curve is page, or page under the shadow (never the panel colour or black); a
//     shadow falls below the panel; a click in the shadow margin reaches the page.
//   none: the window is 24-bit and its corners are cut: every corner pixel is exactly the page,
//     and no pixel of the corner box is dark.
// Also: time from toast.show to the first frame, over N toasts, and the Undo click.
//   E2E_COMPOSITOR=xcompmgr tools/e2e/run.sh g46-aa-corners.mjs     (needs `just build`)
import { mkdtempSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, named, until, startRimba, stopRimba, check, results, logText, TMP } from './lib.mjs';
import { depthOf, panelRect, pixelAt, box, pageLike, isPage, MARGIN } from './panel-lib.mjs';
// The corner pieces are off by default (they kept KDE's dock from minimising Rimba): on here.
process.env.RIMBA_CORNERS ??= '1';

const MODE = process.env.E2E_COMPOSITOR || 'none';
const N = +(process.env.N || 30);
const PORT = 8461;
let clicks = 0;
const srv = createServer((q, r) => {
  if (q.url.startsWith('/click')) { clicks++; r.writeHead(204); r.end(); return; }
  r.writeHead(200, { 'content-type': 'text/html' });
  r.end('<body style="margin:0;background:#ff00ff"><script>document.addEventListener(\'mousedown\',()=>fetch(\'/click\'))</script><div style="height:100vh"></div>');
}).listen(PORT, '127.0.0.1');
const data = mkdtempSync(join(TMP, 'rimba-g46-'));
const h = startRimba({ data, args: [`http://127.0.0.1:${PORT}/`] });
const shotPath = join(data, 's.png');
const snap = (name) => { sh(`magick import -window root ${shotPath}`); if (name && process.env.SHOTS) sh(`cp ${shotPath} ${process.env.SHOTS}/${name}.png`); };
const pct = (a, p) => { const s = [...a].sort((x, y) => x - y); return s[Math.min(s.length - 1, Math.floor(p * s.length))]; };

async function toast(text) { await bridge('drop.item', { kind: 'text', data: text }); }

try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 100 60 windowsize ${win} 1100 700`);
  await sleep(1200);
  const g = geometry(win);
  for (const theme of ['light', 'dark']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(800);
    move(g.x + g.w / 2, g.y + 200); await sleep(500);
    await toast('Corner check');
    const tw = await until(() => named('Rimba toast'), `the toast (${theme})`, 5000);
    await sleep(900);
    const depth = depthOf(tw);
    const r = panelRect(tw);
    snap(`toast-${theme}-${MODE}`);
    if (MODE === 'none') {
      check(`toast window is 24-bit without a compositor (${theme})`, depth === 24, `depth ${depth}`);
      let bad = 0;
      for (const [cx, cy] of [[r.x, r.y], [r.x + r.w - 1, r.y], [r.x, r.y + r.h - 1], [r.x + r.w - 1, r.y + r.h - 1]]) {
        if (!isPage(pixelAt(shotPath, cx, cy))) bad++;
      }
      check(`G-03 toast corner pixels are exactly the page (${theme})`, bad === 0, `${bad} of 4 differ`);
      const dark = box(shotPath, r.x - 4, r.y - 4, r.w + 8, r.h + 8).filter(([a, b, c]) => a < 0x10 && b < 0x10 && c < 0x10).length;
      check(`G-03 no black pixel in or around the toast (${theme})`, dark === 0, `${dark} dark pixels`);
    } else {
      check(`G-02 toast window is 32-bit with a compositor (${theme})`, depth === 32, `depth ${depth}`);
      const R = Math.floor(r.h / 2);
      // The corner boxes of the pill: R x R, each from the panel's own corner.
      const corners = { tl: [r.x, r.y], tr: [r.x + r.w - R, r.y], bl: [r.x, r.y + r.h - R], br: [r.x + r.w - R, r.y + r.h - R] };
      // The panel colour is what sits at the middle of the pill's left end.
      const panel = pixelAt(shotPath, r.x + R, r.y + R);
      const near = (a, b) => Math.abs(a[0] - b[0]) <= 12 && Math.abs(a[1] - b[1]) <= 12 && Math.abs(a[2] - b[2]) <= 12;
      for (const [k, [bx, by]] of Object.entries(corners)) {
        const px = box(shotPath, bx, by, R, R);
        const blended = px.filter((p) => !pageLike(p) && !near(p, panel)).length;
        check(`G-02 toast ${k} corner has anti-aliased pixels (${theme})`, blended >= 3, `${blended} blended pixels`);
      }
      const out = pixelAt(shotPath, r.x + 1, r.y + 1);
      check(`G-02 the pixel outside the curve is the page under a shadow, not the panel or black (${theme})`, pageLike(out) && !near(out, panel), `rgb ${out}`);
      const below = [3, 8, 14, 20].map((d) => pixelAt(shotPath, r.x + r.w / 2 | 0, r.y + r.h + d)[0]);
      check(`G-02 a shadow falls below the toast, fading out (${theme})`, below[0] < 250 && below[0] <= below[1] && below[1] <= below[2] + 2 && below[2] <= below[3] + 2 && below[3] <= 255, `red under the toast: ${below}`);
      const rootPx = pixelAt(shotPath, 20, 880), beyond = pixelAt(shotPath, (r.x + r.w / 2) | 0, g.y + g.h + 3);
      check(`G-02 the shadow is cut at the tab window's edge: nothing drawn outside it (${theme})`, beyond.every((v, i) => Math.abs(v - rootPx[i]) <= 2), `outside ${beyond}, desktop ${rootPx}`);
      // A click in the margin (right of the pill, inside the window) reaches the page.
      move(g.x + g.w / 2, g.y + 150); await sleep(150); sh('xdotool click 1'); await sleep(400);
      check(`control: a click on the page far from the toast reaches it (${theme})`, clicks >= 1, `clicks ${clicks}`);
      const before = clicks;
      move(r.x + r.w + 20, r.y + r.h / 2); await sleep(150); sh('xdotool click 1'); await sleep(400);
      check(`G-04 a click in the shadow margin reaches the page (${theme})`, clicks === before + 1, `clicks ${before} -> ${clicks}`);
    }
    await bridge('toast.hide'); await sleep(800);
  }

  // From the command to the first frame, N toasts (the Rust side logs it with RIMBA_DEBUG).
  const mark = logText(h).length;
  for (let i = 0; i < N; i++) { await toast(`Toast ${i}`); await sleep(500); await bridge('toast.hide'); await sleep(250); }
  const log = logText(h).slice(mark);
  const ms = [...log.matchAll(/\[panel\] toast mapped (\d+) ms after show/g)].map((m) => +m[1]);
  console.log(`   show -> first frame (mapped): n=${ms.length} p50 ${pct(ms, 0.5)} ms, p95 ${pct(ms, 0.95)} ms, max ${Math.max(...ms)} ms`);
  const blit = [...log.matchAll(/\[panel\] toast paint at \d+ ms, blit (\d+) us/g)].map((m) => +m[1]);
  console.log(`   blit: n=${blit.length} p50 ${pct(blit, 0.5)} us, p95 ${pct(blit, 0.95)} us`);
  check('spike: toast first frame p95 within 50 ms', ms.length >= N * 0.9 && pct(ms, 0.95) <= 50, `p50 ${pct(ms, 0.5)} p95 ${pct(ms, 0.95)} n=${ms.length}`);

  // The Undo click: remove a favorite, click Undo in the toast.
  await bridge('tab.open', { url: `http://fav.localhost:${PORT}/` }); await sleep(1500);
  await bridge('fav.add'); await sleep(700);
  const ids = await cdp('#sidebar', `Array.from(document.querySelectorAll('.favs [data-fav]')).map(e => +e.dataset.fav)`);
  await bridge('fav.remove', { id: String(ids[0]) });
  const tw2 = await until(() => named('Rimba toast'), 'the toast with Undo', 4000);
  await sleep(700);
  const gt = geometry(tw2);
  const margin = depthOf(tw2) === 32 ? MARGIN : 0;
  const ur = await cdp('#toast', `(() => { const r = document.querySelector('.toast__undo').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  move(gt.x + ur[0], gt.y + ur[1]); await sleep(200); sh('xdotool click 1'); await sleep(1000);
  const back = await cdp('#sidebar', `document.querySelectorAll('.favs [data-fav]').length`);
  check('spike: the Undo click works (the favorite is back, the toast is gone)', back === 1 && !named('Rimba toast'), `${back} favorites, toast ${named('Rimba toast') || 'gone'}`);
} catch (e) {
  check('g46 ran to the end', false, e.message);
} finally {
  await stopRimba(h); srv.close();
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
