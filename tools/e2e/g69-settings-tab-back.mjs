// G-69: Settings is a tab you can go back to: open it, leave it for another tab or a favorite
// (real clicks), click its row: it shows again.
import { sleep, sh, cdp, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, check, results } from './lib.mjs';

const PORT = 8969;
const srv = serve(PORT, { '/p.html': (q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(`<title>Page ${new URL(q.url, 'http://x').searchParams.get('n')}</title><body style="background:#f0f">`); } });
const url = (n) => `http://localhost:${PORT}/p.html?n=${n}`;
const h = startRimba({ args: [url('A')] });
const rowAt = async (re) => JSON.parse(await cdp('#sidebar', `JSON.stringify((() => { const e = [...document.querySelectorAll('.tabs [data-tab], .favs [data-fav]')].find(e => ${re}.test(e.textContent) || ${re}.test(e.getAttribute('title') || '') || ${re}.test(e.querySelector('[aria-label]')?.getAttribute('aria-label') || '')); if (!e) return null; const r = e.getBoundingClientRect(); return [r.x + Math.min(40, r.width / 2), r.y + r.height / 2, window.screenX, window.screenY]; })())`));
const sidebarOrigin = () => { const o = sh(`xdotool search --name 'Page|Settings|Rimba' 2>/dev/null | head -1`); return o; };
async function clickRow(re) {
  const p = await rowAt(re);
  if (!p) return false;
  // The sidebar panel sits 8 px in from the window's top left; the window is at the WM's place.
  const pid = (id) => +(/= (\d+)/.exec(sh(`xprop -id ${id} _NET_WM_PID 2>/dev/null || true`))?.[1] ?? 0);
  const wid = sh('xprop -root _NET_CLIENT_LIST').replace(/^[^#]*# ?/, '').split(', ').filter((x) => x.startsWith('0x') && pid(x) === h.proc.pid)[0];
  const o = sh(`xwininfo -id ${wid}`);
  const x = +/Absolute upper-left X:\s+(-?\d+)/.exec(o)[1], y = +/Absolute upper-left Y:\s+(-?\d+)/.exec(o)[1];
  sh(`xdotool mousemove ${+x + 8 + Math.round(p[0])} ${+y + 8 + Math.round(p[1])} sleep 0.3 click 1`);
  return true;
}
const state = async () => (await sidebarTabs()).map((t) => `${t.title}${t.active ? '*' : ''}`).join(', ');
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'first page', 30000);
  await sleep(1500);
  await bridge('sidebar.pin', { on: '1' }); await sleep(800);
  await bridge('tab.open', { url: url('B') }); await sleep(1500);
  await bridge('fav.add'); await sleep(1200);
  await bridge('tab.open', { url: url('C') }); await sleep(1500);
  await bridge('settings.open'); await sleep(1500);
  console.log('   open:', await state());
  await clickRow('/Page A/'); await sleep(1200);
  console.log('   after A:', await state());
  await clickRow('/^Settings/'); await sleep(1500);
  const s1 = await state();
  check('G-69 back to Settings after another tab (a real click on its row)', /Settings\*/.test(s1), s1);
  await clickRow('/Page B/'); await sleep(1500);
  console.log('   after favorite:', await state());
  await clickRow('/^Settings/'); await sleep(1500);
  const s2 = await state();
  check('G-69 back to Settings after a favorite', /Settings\*/.test(s2), s2);
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
