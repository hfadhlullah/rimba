// G-112: a big photo dragged onto the Save zone. It is in the Box within a second, and Rimba goes on
// answering while its pixels are written (they once were on the interface's own thread: 2.3 s in
// which nothing moved).
import { mkdtempSync, readFileSync, readdirSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { sleep, startRimba, stopRimba, until, sidebarTabs, serve, cdp, dbRows, move, sh, geometry, mainWin, check, results, TMP } from './lib.mjs';

const PORT = 8171;
const send = (type, body) => (_q, r) => { r.writeHead(200, { 'content-type': type }); r.end(body); };
for (const f of ['photo.jpg', 'photo.png']) execFileSync('magick', ['-size', '3840x2160', 'plasma:red-blue', '-quality', f.endsWith('jpg') ? '88' : '10', join(TMP, f)]);
const srv = serve(PORT, {
  '/': send('text/html', '<title>T</title><body style="margin:0">' + ['jpg', 'png'].map((x, i) => `<img id=${x} src="/photo.${x}" style="position:absolute;left:300px;top:${120 + i * 200}px;width:300px">`).join('')),
  '/photo.jpg': send('image/jpeg', readFileSync(join(TMP, 'photo.jpg'))),
  '/photo.png': send('image/png', readFileSync(join(TMP, 'photo.png'))),
});
const h = startRimba({ data: mkdtempSync(join(TMP, 'rimba-g112-')), args: [`http://localhost:${PORT}/`] });
const rows = () => dbRows(h.data, 'select image from box_items order by id');
try {
  await until(async () => (await sidebarTabs())?.length === 1, 'the first tab', 40000);
  await until(() => cdp(`localhost:${PORT}`, 'jpg.complete && png.complete'), 'the pictures', 10000);
  await sleep(2500);
  const g = geometry(mainWin());
  for (const [n, kind, most] of [[1, 'jpg', 1000], [2, 'png', 8000]]) {
    const o = await cdp(`localhost:${PORT}`, `(()=>{const r=${kind}.getBoundingClientRect();return [screenX+r.x+80,screenY+r.y+60]})()`);
    const to = [g.x + g.w - 60, g.y + g.h / 2];
    move(o[0], o[1]); await sleep(300); sh('xdotool mousedown 1'); await sleep(80);
    for (let k = 1; k <= 30; k++) { move(o[0] + (to[0] - o[0]) * k / 30, o[1] + (to[1] - o[1]) * k / 30); await sleep(20); }
    await sleep(700); sh('xdotool mouseup 1');
    // Rimba itself answers all the while: a word to it and back.
    const t0 = Date.now(); let slowest = 0;
    while (rows().length < n && Date.now() - t0 < most + 4000) {
      const t = Date.now();
      await cdp('#sidebar', '1').catch(() => {});
      slowest = Math.max(slowest, Date.now() - t); await sleep(20);
    }
    const took = Date.now() - t0;
    check(`a 4K ${kind} is in the Box soon after the drop`, rows().length === n && took < most, `${took} ms`);
    check(`...and Rimba answers meanwhile (${kind})`, slowest < 500, `slowest answer ${slowest} ms`);
    const file = join(h.data, 'rimba/box', rows()[n - 1]?.[0] ?? '');
    const size = execFileSync('magick', ['identify', '-format', '%wx%h', file], { encoding: 'utf8' });
    check(`...with all its pixels (${kind})`, size === '3840x2160' && file.endsWith(kind), `${size} ${file.slice(-8)}`);
    await sleep(1500);
  }
  check('nothing half-written is left', !readdirSync(join(h.data, 'rimba/box')).some((f) => f.startsWith('.tmp')));
} catch (e) { check('ran to the end', false, String(e)); } finally { await stopRimba(h); srv.close(); }
process.exit(results.some((r) => !r.ok) ? 1 : 0);
