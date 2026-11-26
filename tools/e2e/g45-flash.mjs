// No white or unshaped overlay frame, and the Save hint fixed at the centre of the right edge.
// A python sampler (frames.py) reads the private display as fast as it can while the sidebar is
// revealed and hidden 20 times, the command bar opened 10 times and the hint shown 10 times, in
// dark and light. A frame is bad when a watched window rectangle shows a square corner (the
// window unshaped) or is mostly near-white (the empty default background). Then the hint's
// y-centre is compared with the window's for three pointer heights.
//   E2E_SIZE=1280x800 tools/e2e/run.sh g45-flash.mjs     (needs `just build`)
// N=<cycles> shortens the run.
import { mkdtempSync, writeFileSync, existsSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, named, hoverEdge, until, startRimba, stopRimba, check, results, TMP, DISPLAY } from './lib.mjs';
import { panelRect } from './panel-lib.mjs';

const PORT = 8432;
const N = +(process.env.N || 20);
const srv = createServer((q, r) => {
  r.writeHead(200, { 'content-type': 'text/html' });
  r.end('<body style="margin:0;background:#ff00ff"><img id=pic src="data:image/svg+xml,%3Csvg xmlns=%27http://www.w3.org/2000/svg%27 width=%27300%27 height=%27200%27%3E%3Crect width=%27300%27 height=%27200%27 fill=%27%23ff00ff%27/%3E%3C/svg%3E" style="position:absolute;left:400px;top:150px">');
}).listen(PORT, '127.0.0.1');
const data = mkdtempSync(join(TMP, 'rimba-g45-'));
const h = startRimba({ data, args: [`http://127.0.0.1:${PORT}/`] });
const here = new URL('.', import.meta.url).pathname;

function sampler(tag, regions) {
  const out = join(data, `${tag}.json`), stop = join(data, `${tag}.stop`);
  const p = spawn('python3', [join(here, 'frames.py'), out, stop, ...regions], { env: { ...process.env, DISPLAY }, stdio: 'inherit' });
  return async () => {
    writeFileSync(stop, '');
    await new Promise((r) => p.on('exit', r));
    return JSON.parse(readFileSync(out, 'utf8'));
  };
}
function bursts(res) {
  const out = []; let cur = null;
  for (const b of res.bad_all || res.bad) {
    if (cur && b.t - cur.end < 0.02) { cur.end = b.t; cur.n++; } else { cur = { start: b.t, end: b.t, n: 1 }; out.push(cur); }
  }
  return out.map((c) => `${c.start}s+${Math.round((c.end - c.start) * 1000)}ms`).join(' ');
}
const verdict = (label, res) => check(`${label}: no white or unshaped frame (${res.frames} frames, p95 gap ${res.p95_gap_ms} ms)`, res.bad_count === 0 && res.frames > 50, res.bad_count ? `${res.bad_count} bad frames; bursts ${bursts(res)}` : '');

try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 100 60 windowsize ${win} 1100 700`);
  await sleep(1200);
  const g = geometry(win);
  const sw = Math.min(320, Math.max(240, Math.floor(g.w / 5)));
  const side = `sidebar:${g.x + 8},${g.y + 8},${sw},${g.h - 16}:tr,br`;
  const cw = Math.max(320, Math.min(640, g.w - 48));
  const cmd = `cmd:${g.x + Math.floor((g.w - cw) / 2)},${g.y + Math.floor(g.h * 14 / 100)},${cw},76:tl,tr`;
  if (process.env.SNAP) sh(`magick import -window root ${process.env.SNAP}`);
  const hint = `hint:${g.x + g.w - 52},${g.y + Math.floor(g.h / 2) - 48},52,96:tl,bl`;
  for (const theme of ['dark', 'light']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(900);
    move(g.x + g.w / 2, g.y + g.h - 40); await sleep(900);
    let stopS = sampler(`side-${theme}`, [side]);
    for (let i = 0; i < N; i++) {
      await hoverEdge(win, 300 + (i % 5) * 40); await sleep(500);
      move(g.x + g.w / 2, g.y + g.h - 40); await sleep(700);
    }
    verdict(`sidebar ${N} reveals and hides (${theme})`, await stopS());
    stopS = sampler(`cmd-${theme}`, [cmd]);
    for (let i = 0; i < Math.ceil(N / 2); i++) {
      await bridge('cmd.open', { mode: 'new' }); await sleep(600);
      await bridge('cmd.close', { back: '0' }); await sleep(400);
    }
    verdict(`command bar ${Math.ceil(N / 2)} opens (${theme})`, await stopS());
    stopS = sampler(`hint-${theme}`, [hint]);
    for (let i = 0; i < Math.ceil(N / 2); i++) {
      move(g.x + g.w / 2, g.y + g.h - 40); await sleep(300);
      for (const [dx, dy] of [[-120, -30], [-60, -10], [0, 0]]) { move(g.x + 400 + 150 + dx, g.y + 150 + 100 + dy); await sleep(80); }
      await sleep(700);
    }
    verdict(`hint ${Math.ceil(N / 2)} shows (${theme})`, await stopS());
  }
  // G-02: the hint sits at the vertical centre of the right edge whatever the pointer height
  for (const dy of [20, 100, 180]) {
    move(g.x + g.w / 2, g.y + g.h - 40); await sleep(900);
    for (const k of [-30, -10, 0]) { move(g.x + 400 + 150, g.y + 150 + dy + k); await sleep(80); }
    await sleep(700);
    const hw = named('Rimba hint');
    if (!hw) { check(`hint shown at pointer height ${dy}`, false); continue; }
    const hg = panelRect(hw, 'hint');
    const diff = Math.abs(hg.y + hg.h / 2 - (g.y + g.h / 2));
    check(`hint y-centre == window y-centre +-2 px (pointer ${dy})`, diff <= 2 && hg.x + hg.w === g.x + g.w, `hint ${JSON.stringify(hg)} window ${JSON.stringify(g)}`);
  }
} catch (e) {
  check('g45 ran to the end', false, e.message);
} finally {
  await stopRimba(h); srv.close();
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
