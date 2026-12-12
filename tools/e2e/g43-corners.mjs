// The pixel just outside each rounded corner of the sidebar, command bar, toast and Save hint is
// the page underneath (the page is a flat magenta), light and dark. Without ARGB visuals the X
// shape must remove those corner pixels entirely: no light square. (Drop zone and flyer: not
// reachable without a real drag; see 03-impl.md.)
//   E2E_SIZE=1280x800 tools/e2e/run.sh g43-corners.mjs     (needs `just build`)
import { mkdtempSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { depthOf, panelRect, pageLike } from './panel-lib.mjs';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, named, hoverEdge, until, startRimba, stopRimba, check, results, TMP } from './lib.mjs';
// The corner pieces are off by default (they kept KDE's dock from minimising Rimba): on here.
process.env.RIMBA_CORNERS ??= '1';

const PORT = 8431;
const srv = createServer((q, r) => {
  r.writeHead(200, { 'content-type': 'text/html' });
  r.end('<body style="margin:0;background:#ff00ff"><img id=pic src="data:image/svg+xml,%3Csvg xmlns=%27http://www.w3.org/2000/svg%27 width=%27300%27 height=%27200%27%3E%3Crect width=%27300%27 height=%27200%27 fill=%27%23ff00ff%27/%3E%3C/svg%3E" style="position:absolute;left:600px;top:300px">');
}).listen(PORT, '127.0.0.1');
const data = mkdtempSync(join(TMP, 'rimba-g43-'));
const h = startRimba({ data, args: [`http://127.0.0.1:${PORT}/`] });
const shotPath = join(data, 's.png');
const px = (x, y) => sh(`magick ${shotPath} -crop 1x1+${x}+${y} +repage -format "%[hex:p{0,0}]" info:`).slice(0, 6).toLowerCase();
const snap = () => sh(`magick import -window root ${shotPath}`);

function corners(win, kind) {
  // A see-through panel window also holds its shadow margin: probe the panel itself.
  const g = panelRect(win, kind);
  const all = { tl: [g.x, g.y], tr: [g.x + g.w - 1, g.y], bl: [g.x, g.y + g.h - 1], br: [g.x + g.w - 1, g.y + g.h - 1] };
  const want = kind === 'hint' ? ['tl', 'bl'] : Object.keys(all);
  return want.map((k) => [k, ...all[k]]);
}
async function probe(label, theme, win) {
  snap();
  for (const [k, x, y] of corners(win, label)) {
    const p = px(x, y);
    // Under a compositor the pixel outside the curve may carry the panel's shadow (page-like).
    const seeThrough = depthOf(win) === 32;
    const ok = seeThrough ? pageLike([parseInt(p.slice(0, 2), 16), parseInt(p.slice(2, 4), 16), parseInt(p.slice(4, 6), 16)]) : p === 'ff00ff';
    check(`${label} ${k} corner pixel is the page (${theme})`, ok, `${p} at ${x},${y}`);
  }
}
try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 100 60 windowsize ${win} 1100 700`);
  await sleep(1200);
  const g = geometry(win);
  for (const theme of ['light', 'dark']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(800);
    move(g.x + g.w / 2, g.y + g.h - 40); await sleep(900);
    await hoverEdge(win, 300); await sleep(800); move(g.x + 150, g.y + 300); await sleep(500);
    const sb = named('Rimba sidebar');
    if (sb) await probe('sidebar', theme, sb); else check(`sidebar shown (${theme})`, false);
    move(g.x + g.w / 2, g.y + g.h - 40); await sleep(900);
    await bridge('cmd.open', { mode: 'new' }); await sleep(900);
    const cb = named('Rimba command bar');
    if (cb) await probe('command bar', theme, cb); else check(`command bar shown (${theme})`, false);
    await bridge('cmd.close', { back: '0' }); await sleep(500);
    await bridge('drop.item', { kind: 'text', data: 'Corner check' }); await sleep(700);
    const tw = named('Rimba toast');
    if (tw) await probe('toast', theme, tw); else check(`toast shown (${theme})`, false);
    await bridge('toast.hide'); await sleep(2500);
    move(g.x + g.w / 2, g.y + g.h - 40); await sleep(500);
    for (const [dx, dy] of [[-120, -30], [-60, -10], [0, 0]]) { move(g.x + 600 + 150 + dx, g.y + 300 + 100 + dy); await sleep(80); }
    await sleep(900);
    const hw = named('Rimba hint');
    if (hw) await probe('hint', theme, hw); else check(`hint shown (${theme})`, false);
    move(g.x + g.w / 2, g.y + g.h - 40); await sleep(800);
  }
} catch (e) {
  check('g43 ran to the end', false, e.message);
} finally {
  await stopRimba(h); srv.close();
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
