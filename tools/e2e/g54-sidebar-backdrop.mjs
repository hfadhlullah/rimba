// No opaque backdrop around the see-through sidebar (run 2, bug "a light square around the
// sidebar that glitches when it expands or collapses"). A sampler (frames.py) reads the display as
// fast as it can while the sidebar is revealed and hidden 10 times, then while it is pinned and
// unpinned 10 times, in dark and light; the regions are the window's top-left corner (where the
// panel's 8 px gap and its corner are), the left strip and the bottom strip. A frame is bad when
// a region is 25% or more near-white. Also: the sidebar window is 32-bit with a compositor and
// its first frame is never a light square (checked by the same samples).
// Usage: node g54-sidebar-backdrop.mjs     (see run.sh; N=<cycles> shortens it)
import { mkdtempSync, writeFileSync, readFileSync } from 'node:fs';
import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { sleep, sh, move, bridge, mainWin, geometry, hoverEdge, until, startRimba, stopRimba, check, serve, sidebarTabs, TMP, DISPLAY } from './lib.mjs';

const N = +(process.env.N || 10);
const srv = serve(8174, { '/p.html': (q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end('<title>P</title><body style="margin:0;background:#ff00ff">'); } });
const data = mkdtempSync(join(TMP, 'rimba-g54-'));
const here = new URL('.', import.meta.url).pathname;
let h;
function sampler(tag, regions) {
  const out = join(data, `${tag}.json`), stop = join(data, `${tag}.stop`);
  const p = spawn('python3', [join(here, 'frames.py'), out, stop, ...regions], { env: { ...process.env, DISPLAY }, stdio: 'inherit' });
  return async () => { writeFileSync(stop, ''); await new Promise((r) => p.on('exit', r)); return JSON.parse(readFileSync(out, 'utf8')); };
}
const verdict = (label, res) => check(`${label}: no white or light frame (${res.frames} frames)`, res.bad_count === 0 && res.frames > 50, res.bad_count ? `${res.bad_count} bad frames, first at ${res.bad[0].t}s ${res.bad[0].region} ${res.bad[0].why}` : '');
try {
  h = startRimba({ data, args: ['http://localhost:8174/p.html'] });
  await until(async () => (await sidebarTabs()).length === 1, 'the page');
  await sleep(2000);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 100 60 windowsize ${win} 1100 700`); await sleep(1200);
  const g = geometry(win);
  const regions = [`tl:${g.x},${g.y},80,80:none`, `left:${g.x},${g.y + 100},24,400:none`, `bottom:${g.x + 40},${g.y + g.h - 24},200,24:none`];
  for (const theme of ['dark', 'light']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(900);
    await bridge('sidebar.pin', { on: '0' }); await sleep(900);
    move(g.x + g.w / 2, g.y + g.h - 40); await sleep(900);
    let stop = sampler(`slide-${theme}`, regions);
    for (let i = 0; i < N; i++) { await hoverEdge(win, 300 + (i % 5) * 40); await sleep(500); move(g.x + g.w / 2, g.y + g.h - 40); await sleep(700); }
    verdict(`${N} reveals and hides (${theme})`, await stop());
    stop = sampler(`pin-${theme}`, regions);
    for (let i = 0; i < N; i++) { await bridge('sidebar.pin', { on: '1' }); await sleep(500); await bridge('sidebar.pin', { on: '0' }); await sleep(500); }
    verdict(`${N} pin and unpin toggles (${theme})`, await stop());
  }
} catch (e) { check('run', false, String(e)); }
finally { if (h) await stopRimba(h); srv.close(); }
