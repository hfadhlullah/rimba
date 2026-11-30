// G-72: a link or picture dragged from the page over the page itself is accepted (a copy cursor,
// not "blocked"), dropping it there does nothing, and a page's own drop zone still works.
import { sleep, sh, cdp, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, check, results } from './lib.mjs';

const PORT = 8972;
const page = `<!doctype html><title>Drag</title><body style="margin:0;height:100vh">
<a id=a href="/other" style="position:fixed;left:30%;top:30%;font:40px sans-serif">a link</a>
<div id=own style="position:fixed;left:60%;top:60%;width:200px;height:120px;background:#ccc">own zone</div>
<script>
window.log = { over: 0, accepted: 0, drops: 0, ownDrops: 0 };
addEventListener('dragover', e => { log.over++; if (e.defaultPrevented) log.accepted++; });
addEventListener('drop', e => { log.drops++; log.effect = e.dataTransfer.dropEffect; });
const o = document.getElementById('own');
o.addEventListener('dragover', e => { e.preventDefault(); e.dataTransfer.dropEffect = 'move'; });
o.addEventListener('drop', e => { e.preventDefault(); log.ownDrops++; });
</script></body>`;
const srv = serve(PORT, { '/d.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(page); } });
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
  const a = await at('#a');
  await drag(a, { x: a.x + 60, y: a.y + 160 });
  const l1 = JSON.parse(await cdp('d.html', 'JSON.stringify(log)'));
  const url1 = await cdp('d.html', 'location.pathname');
  check('G-72 over the page the drag is accepted (no blocked cursor)', l1.drops === 1 && l1.effect !== 'none', JSON.stringify(l1));
  check('G-72 dropping it on the page does nothing (no navigation)', url1 === '/d.html', url1);
  await cdp('d.html', 'Object.assign(log, { over: 0, accepted: 0, drops: 0, ownDrops: 0 })');
  await drag(await at('#a'), await at('#own'));
  const l2 = JSON.parse(await cdp('d.html', 'JSON.stringify(log)'));
  check("G-72 the page's own drop zone still gets the drop", l2.ownDrops === 1, JSON.stringify(l2));
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
