// G-74: a middle click on a page starts autoscroll: moving the pointer down scrolls the page.
import { sleep, sh, cdp, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, check, results } from './lib.mjs';

const PORT = 8975;
const page = '<!doctype html><title>Long</title><body style="margin:0;height:20000px;background:linear-gradient(#f0f,#0ff)">';
const srv = serve(PORT, { '/l.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(page); } });
const h = startRimba({ args: [`http://localhost:${PORT}/l.html`] });
const geo = (id) => { const o = sh(`xwininfo -id ${id}`); const g = (r) => +r.exec(o)[1]; return { x: g(/Absolute upper-left X:\s+(-?\d+)/), y: g(/Absolute upper-left Y:\s+(-?\d+)/), w: g(/Width: (\d+)/), h: g(/Height: (\d+)/) }; };
const pid = (id) => +(/= (\d+)/.exec(sh(`xprop -id ${id} _NET_WM_PID 2>/dev/null || true`))?.[1] ?? 0);
const win = () => sh('xprop -root _NET_CLIENT_LIST').replace(/^[^#]*# ?/, '').split(', ').filter((x) => x.startsWith('0x') && pid(x) === h.proc.pid)[0];
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page', 30000);
  await sleep(2000);
  await bridge('sidebar.pin', { on: '0' }); await sleep(800);
  const g = geo(win());
  const x = g.x + Math.round(g.w * 0.6), y = g.y + Math.round(g.h * 0.4);
  sh(`xdotool mousemove ${x} ${y}`); await sleep(300);
  sh('xdotool click 2'); await sleep(300);
  for (let i = 1; i <= 6; i++) { sh(`xdotool mousemove ${x} ${y + i * 25}`); await sleep(80); }
  await sleep(1500);
  const sy = +(await cdp('l.html', 'Math.round(scrollY)'));
  sh('xdotool key Escape'); await sleep(300);
  check('G-74 middle click, then moving the pointer down scrolls the page', sy > 200, `scrollY ${sy}`);
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
