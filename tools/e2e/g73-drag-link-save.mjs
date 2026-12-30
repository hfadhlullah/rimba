// G-73: a link dragged from a page onto the Save zone is saved with its real address.
import { sleep, sh, cdp, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, dbRows, check, results } from './lib.mjs';

const PORT = 8973;
const page = `<!doctype html><title>Drag</title><body style="margin:0;height:100vh">
<a id=a href="https://example.com/post/1" style="position:fixed;left:30%;top:30%;font:40px sans-serif">a link</a>
<a id=b href="https://example.com/post/2" style="position:fixed;left:30%;top:50%;font:40px sans-serif">blocked link</a>
<div id=card style="position:fixed;left:5%;top:70%;width:300px"><img src="/pic.png" width=200 height=120><br><a id=c href="http://localhost:8973/bare.html" style="font:30px sans-serif">post</a></div>
<a id=v href="http://localhost:8973/bare.html?v=next" style="position:fixed;left:60%;top:5%"><img id=vi src="/pic.png?t" width=200 height=110></a>
<img id=solo src="/pic.png?solo" width=120 height=80 style="position:fixed;left:5%;top:5%">
<div role=button tabindex=0 style="position:fixed;left:25%;top:5%;width:150px;height:100px;cursor:pointer"><img src="/pic.png?under" alt="A collage" width=150 height=100 style="position:absolute;inset:0"><canvas width=150 height=100 style="position:absolute;inset:0"></canvas><div id=cover style="position:absolute;inset:0"><div style="position:absolute;left:4px;bottom:4px;font-size:9px">Click to make bigger</div></div></div>
<div style="position:fixed;left:42%;top:5%;width:150px;height:100px"><img src="/pic.png?crop" width=150 height=100 style="position:absolute;inset:0"><div id=crop style="position:absolute;inset:0;cursor:move"></div></div>
<div id=own style="position:fixed;left:60%;top:60%;width:200px;height:120px;background:#ccc">own zone</div>
<script>
window.log = { over: 0, accepted: 0, drops: 0, ownDrops: 0 };
addEventListener('dragover', e => { log.over++; if (e.defaultPrevented) log.accepted++; });
addEventListener('drop', e => { log.drops++; log.effect = e.dataTransfer.dropEffect; });
const o = document.getElementById('own');
o.addEventListener('dragover', e => { e.preventDefault(); e.dataTransfer.dropEffect = 'move'; });
o.addEventListener('drop', e => { e.preventDefault(); log.ownDrops++; });
document.getElementById('b').addEventListener('dragstart', e => e.dataTransfer.setData('text/uri-list', 'about:blank#blocked'));
</script></body>`;
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { makePng, TMP } from './lib.mjs';
const png = join(TMP, `g73-${process.pid}.png`);
makePng(png, '400x240', 'green', 'yellow');
const srv = serve(PORT, {
  '/d.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(page); },
  '/bare.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>Blocked</title>'); },
  '/pic.png': (_q, res) => { res.writeHead(200, { 'content-type': 'image/png' }); res.end(readFileSync(png)); },
});
const h = startRimba({ args: [`http://localhost:${PORT}/d.html`] });
const geo = (id) => { const o = sh(`xwininfo -id ${id}`); const g = (r) => +r.exec(o)[1]; return { x: g(/Absolute upper-left X:\s+(-?\d+)/), y: g(/Absolute upper-left Y:\s+(-?\d+)/), w: g(/Width: (\d+)/), h: g(/Height: (\d+)/) }; };
const pid = (id) => +(/= (\d+)/.exec(sh(`xprop -id ${id} _NET_WM_PID 2>/dev/null || true`))?.[1] ?? 0);
const win = () => sh('xprop -root _NET_CLIENT_LIST').replace(/^[^#]*# ?/, '').split(', ').filter((x) => x.startsWith('0x') && pid(x) === h.proc.pid)[0];
const at = async (sel) => {
  const g = geo(win());
  const r = JSON.parse(await cdp('d.html', `JSON.stringify((() => { const b = document.querySelector('${sel}').getBoundingClientRect(); return { ix: b.x + b.width / 2, iy: b.y + b.height / 2, w: innerWidth, h: innerHeight }; })())`));
  return { x: Math.round(g.x + g.w - r.w + r.ix), y: Math.round(g.y + g.h - r.h + r.iy) };
};
async function drag(from, to) {
  sh(`xdotool mousemove ${from.x} ${from.y}`); await sleep(250);
  sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 16; i++) { sh(`xdotool mousemove ${Math.round(from.x + (to.x - from.x) * i / 16)} ${Math.round(from.y + (to.y - from.y) * i / 16)}`); await sleep(50); }
  await sleep(600);
  sh('xdotool mouseup 1'); await sleep(900);
}
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page', 30000);
  await sleep(2000);
  await bridge('sidebar.pin', { on: '0' }); await sleep(800);
  const g = geo(win());
  await drag(await at('#a'), { x: g.x + g.w - 70, y: g.y + Math.round(g.h / 2) });
  await sleep(1500);
  const rows = dbRows(h.data, 'SELECT kind, url FROM box_items ORDER BY id');
  check('G-73 the dragged link is saved with its address', rows.some((r) => r[1] === 'https://example.com/post/1'), JSON.stringify(rows));
  await sleep(1500);
  await drag(await at('#b'), { x: g.x + g.w - 70, y: g.y + Math.round(g.h / 2) });
  await sleep(1500);
  const rows2 = dbRows(h.data, 'SELECT kind, url FROM box_items ORDER BY id');
  check('G-73 a link Chromium hands over as about:blank#blocked is saved with its real address', rows2.some((r) => r[1] === 'https://example.com/post/2'), JSON.stringify(rows2));
  await sleep(1500);
  await drag(await at('#c'), { x: g.x + g.w - 70, y: g.y + Math.round(g.h / 2) });
  await until(() => dbRows(h.data, "SELECT 1 FROM box_items WHERE url LIKE '%/bare.html'").length > 0, 'card saved', 10000);
  const card = dbRows(h.data, "SELECT url, image FROM box_items WHERE url LIKE '%/bare.html'")[0];
  check('G-73 a link whose page gives no picture takes the one shown with it in the page', !!card?.[1], JSON.stringify(card));
  // YouTube's list: a video's thumbnail dragged from beside the one playing saves that video.
  await sleep(1500);
  await drag(await at('#vi'), { x: g.x + g.w - 70, y: g.y + Math.round(g.h / 2) });
  await until(() => dbRows(h.data, "SELECT 1 FROM box_items WHERE url LIKE '%v=next'").length > 0, 'thumbnail link saved', 10000).catch(() => {});
  const vid = dbRows(h.data, "SELECT kind, url FROM box_items WHERE url LIKE '%v=next'")[0];
  check('G-73 a thumbnail inside a link saves the link it opens, not the page or the picture', vid?.[0] === 'link', JSON.stringify(dbRows(h.data, 'SELECT kind, url FROM box_items ORDER BY id')));
  await sleep(1500);
  await drag(await at('#solo'), { x: g.x + g.w - 70, y: g.y + Math.round(g.h / 2) });
  await sleep(2500);
  const last = dbRows(h.data, 'SELECT kind, url FROM box_items ORDER BY id DESC LIMIT 1')[0];
  check('G-73 a picture in no link is still saved as a picture', last?.[0] === 'image', JSON.stringify(last));
  // Pinterest's collages: a hover layer and a canvas lie over the picture.
  await cdp('d.html', `addEventListener('dragstart', () => { log.starts = (log.starts || 0) + 1; }, true)`);
  await sleep(1500);
  await drag(await at('#cover'), { x: g.x + g.w - 70, y: g.y + Math.round(g.h / 2) });
  await sleep(2500);
  const under = dbRows(h.data, 'SELECT kind, url, title FROM box_items ORDER BY id DESC LIMIT 1')[0];
  check('G-73 a picture under a cover of its size is saved as that picture', under?.[0] === 'image' && await cdp('d.html', 'log.starts') === 1, JSON.stringify(under));
  check('G-73 ...and the page is left as it was', await cdp('d.html', `document.querySelector('#cover').hasAttribute('draggable')`) === false);
  const count = () => dbRows(h.data, 'SELECT COUNT(*) FROM box_items')[0][0];
  const n = count();
  await drag(await at('#crop'), { x: g.x + g.w - 70, y: g.y + Math.round(g.h / 2) });
  await sleep(1500);
  check('G-73 a cover the page moves itself (a cropper) starts no drag', count() === n && await cdp('d.html', 'log.starts') === 1);
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
