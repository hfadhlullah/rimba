// G-64: the shown page takes the pointer: a click reaches it and the wheel scrolls it (one window,
// pinned and unpinned, after a tab switch).
import { sleep, sh, cdp, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, check, results } from './lib.mjs';

const PORT = 8964;
const page = `<!doctype html><title>Page</title><body style="margin:0;height:6000px;background:linear-gradient(#f0f,#0ff)">
<button id=b style="position:fixed;left:40%;top:40%;width:200px;height:120px" onclick="window.clicks=(window.clicks||0)+1">click</button>
<script>window.clicks=0;document.title='Page '+new URLSearchParams(location.search).get('name')</script></body>`;
const srv = serve(PORT, { '/p.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(page); } });
const url = (n) => `http://localhost:${PORT}/p.html?name=${n}`;
const h = startRimba({ args: [url('A')] });
const geo = (id) => { const o = sh(`xwininfo -id ${id}`); const g = (r) => +r.exec(o)[1]; return { x: g(/Absolute upper-left X:\s+(-?\d+)/), y: g(/Absolute upper-left Y:\s+(-?\d+)/), w: g(/Width: (\d+)/), h: g(/Height: (\d+)/) }; };
const pid = (id) => +(/= (\d+)/.exec(sh(`xprop -id ${id} _NET_WM_PID 2>/dev/null || true`))?.[1] ?? 0);
const win = () => sh('xprop -root _NET_CLIENT_LIST').replace(/^[^#]*# ?/, '').split(', ').filter((x) => x.startsWith('0x') && pid(x) === h.proc.pid)[0];

async function probe(label, name) {
  const g = geo(win());
  const target = `name=${name}`;
  await cdp(target, 'window.scrollTo(0,0); window.clicks=0');
  // The button sits at 40%/40% of the page's own viewport: find it in screen pixels.
  const r = JSON.parse(await cdp(target, 'JSON.stringify((() => { const b = document.getElementById("b").getBoundingClientRect(); return { x: b.x + b.width / 2 + window.screenX, y: b.y + b.height / 2 + window.screenY, ix: b.x + b.width / 2, iy: b.y + b.height / 2, w: innerWidth, h: innerHeight }; })())'));
  // Pages are children: screenX is not reliable; place relative to the window's client area,
  // assuming the page fills the right/bottom of it (a pinned card is inset on the left and top).
  const px = g.x + g.w - r.w + r.ix, py = g.y + g.h - r.h + r.iy;
  sh(`xdotool mousemove ${Math.round(px)} ${Math.round(py)}`); await sleep(300);
  sh('xdotool click 1'); await sleep(500);
  const clicks = +(await cdp(target, 'window.clicks'));
  sh(`xdotool mousemove ${Math.round(px)} ${Math.round(py + 150)}`); await sleep(300);
  for (let i = 0; i < 5; i++) { sh('xdotool click 5'); await sleep(120); }
  await sleep(800);
  const y = +(await cdp(target, 'Math.round(scrollY)'));
  check(`${label}: a click on the page reaches it`, clicks === 1, `clicks ${clicks}`);
  check(`${label}: the wheel scrolls the page`, y > 100, `scrollY ${y}`);
}

try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'first page', 30000);
  await sleep(2000);
  await bridge('sidebar.pin', { on: '0' }); await sleep(1000);
  await probe('unpinned', 'A');
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
  await probe('pinned', 'A');
  await bridge('tab.open', { url: url('B') }); await sleep(2000);
  await probe('pinned, second tab', 'B');
  const a = (await sidebarTabs()).find((t) => t.title === 'Page A');
  await bridge('tab.activate', { id: String(a.id) }); await sleep(1000);
  await probe('pinned, back to the first tab', 'A');
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
