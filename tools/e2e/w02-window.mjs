// Windows: the frameless window moves and resizes from every edge, maximises to exactly the work
// area, comes back, minimises and snaps, with the page and the sidebar in the right place each
// time (tools/windows/e2e.ps1). Real mouse and keys; the rectangles are those Windows gives.
import { mkdtempSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, named, shot, until, startRimba, stopRimba, sidebarTabs, logText, check, results, TMP } from './lib.mjs';

const OUT = process.env.SHOTS || TMP;
const PORT = 8432;
const PAGE = 'ff00ff';
const server = createServer((req, res) => {
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(`<title>Page</title><body style="margin:0;height:3000px;background:#${PAGE}">`);
}).listen(PORT, '127.0.0.1');
const data = mkdtempSync(join(TMP, 'rimba-w02-'));
const h = startRimba({ data, args: [`http://localhost:${PORT}/`] });

let win;
const info = () => JSON.parse(sh(`xdotool info ${win}`));
const near = (a, b, by = 1) => a.length === b.length && a.every((v, i) => Math.abs(v - b[i]) <= by);
let n = 0;
/** The page fills the card and the sidebar is beside it, in what is on the screen. */
async function inPlace(what) {
  await sleep(700);
  const g = geometry(win), s = geometry(named('Rimba sidebar'));
  const side = Math.min(320, Math.max(240, Math.floor(g.w / 5)));
  const path = join(OUT, `${String(++n).padStart(2, '0')}-${what.replace(/\W+/g, '-').toLowerCase()}.png`);
  shot(path);
  const left = g.x + side + 16, right = g.x + g.w - 8, bottom = g.y + g.h - 8;
  // Just inside the card's edges is page, just outside is not; the middle of the sidebar is not page.
  const mid = Math.round(g.y + g.h / 2), x = Math.round((left + right) / 2);
  const at = [[left + 3, mid], [right - 3, mid], [x, g.y + 11], [x, bottom - 3], [left - 3, mid], [right + 3, mid], [x, g.y + 4], [x, bottom + 3], [g.x + 8 + side / 2, mid]];
  const c = sh(`xdotool pixels ${path} ${at.map((p) => p.map(Math.round).join(',')).join(' ')}`).split('\n').map((v) => v.trim());
  const page = c.map((v) => v === PAGE);
  // What is off the screen (a window half out of it) is not judged.
  const ok = page.every((p, i) => p === i < 4 || c[i] === 'outside');
  const sideOk = near([s.x, s.y, s.w, s.h], [g.x + 8, g.y + 8, side, g.h - 16], 1);
  check(`${what}: the page and the sidebar are in place`, ok && sideOk, `window ${JSON.stringify(g)} sidebar ${JSON.stringify(s)} pixels ${c.join(' ')}`);
}
const drag = async (from, by, steps = 8) => {
  move(from[0], from[1]); await sleep(250);
  sh('xdotool mousedown 1'); await sleep(200);
  for (let i = 1; i <= steps; i++) { move(from[0] + (by[0] * i) / steps, from[1] + (by[1] * i) / steps); await sleep(40); }
  await sleep(200); sh('xdotool mouseup 1'); await sleep(600);
};
const reset = async () => { sh(`xdotool windowmove ${win} 200 100 windowsize ${win} 1000 640`); await sleep(700); };

try {
  await until(async () => (await sidebarTabs())?.length === 1, 'the first tab', 40000);
  await sleep(2000);
  win = mainWin();
  await bridge('sidebar.pin', { on: '1' });
  await reset();
  const i0 = info();
  console.log(JSON.stringify(i0));
  check('no frame: the page area is the whole window', near(i0.window, i0.client), `${i0.window} ${i0.client}`);
  check('it has the styles that snap, minimise and maximise', (i0.style & 0x70000) === 0x70000, `0x${(i0.style >>> 0).toString(16)}`);
  check('Windows was asked for round corners', i0.corner === 2 || i0.corner === -1, `corner preference ${i0.corner} (2 is round, -1 cannot be read)`);
  await inPlace('at rest');

  // From each edge and corner, clockwise from the top left.
  const [x, y, w, hh] = [200, 100, 1000, 640];
  const cases = [
    ['top left', [x + 3, y + 3], [-40, -30], [x - 40, y - 30, w + 40, hh + 30]],
    ['top', [x + 500, y + 1], [0, -30], [x, y - 30, w, hh + 30]],
    ['top right', [x + w - 3, y + 3], [40, -30], [x, y - 30, w + 40, hh + 30]],
    ['right', [x + w - 2, y + 300], [60, 0], [x, y, w + 60, hh]],
    ['bottom right', [x + w - 3, y + hh - 3], [50, 40], [x, y, w + 50, hh + 40]],
    ['bottom', [x + 500, y + hh - 2], [0, 40], [x, y, w, hh + 40]],
    ['bottom left', [x + 3, y + hh - 3], [-50, 40], [x - 50, y, w + 50, hh + 40]],
    ['left', [x + 1, y + 300], [-60, 0], [x - 60, y, w + 60, hh]],
  ];
  for (const [name, from, by, want] of cases) {
    await reset();
    await drag(from, by);
    const got = info().client;
    check(`resize from the ${name}`, near(got, want, 3), `${got} (want ${want})`);
    if (name === 'bottom right' || name === 'left') await inPlace(`after a resize from the ${name}`);
  }

  // By the empty top of the sidebar (between the buttons), as on Linux.
  await reset();
  const spot = await cdp('#sidebar', `(() => { for (let y = 6; y < 60; y += 4) for (let x = 20; x < innerWidth - 20; x += 6) { const e = document.elementFromPoint(x, y); if (e && !e.closest('button, input, a, [data-tab], [data-fav], [role="button"], .url, .find, .shelf, .tabs')) return [x, y]; } return null; })()`);
  await drag([200 + 8 + spot[0], 100 + 8 + spot[1]], [120, 60], 12);
  check('the window moves by the empty top of the sidebar', near(info().client, [320, 160, 1000, 640], 14) && info().client[2] === 1000, `${info().client} (want about 320,160)`);
  await inPlace('after a move');
  await sleep(300);
  // The panel that was pressed is not still held: the next click works.
  await reset();

  await bridge('window.max'); await sleep(900);
  let i = info();
  check('maximised it is exactly the work area', i.zoomed && near(i.client, i.work, 0), `client ${i.client} work area ${i.work}`);
  await inPlace('maximised');
  await bridge('window.max'); await sleep(900);
  check('restored it is where it was', !info().zoomed && near(info().client, [200, 100, 1000, 640]), `${info().client}`);
  await inPlace('restored');

  await bridge('window.min'); await sleep(1200);
  check('minimised, no panel stays on the screen', info().iconic && !named('Rimba sidebar'), `iconic ${info().iconic}, sidebar ${named('Rimba sidebar') || 'hidden'}`);
  shot(join(OUT, 'minimised.png'));
  sh(`xdotool restore ${win}`); await sleep(600); sh(`xdotool windowactivate ${win}`); await sleep(600);
  check('back from the taskbar it is where it was', near(info().client, [200, 100, 1000, 640]), `${info().client}`);
  await inPlace('back from the taskbar');

  sh(`xdotool windowactivate ${win}`); await sleep(400);
  const wa = info().work, half = Math.round(wa[2] / 2);
  sh('xdotool key super+Left'); await sleep(1500); sh('xdotool key Escape'); await sleep(500);
  i = info();
  check('Win+Left puts it on the left half', near(i.client, [wa[0], wa[1], half, wa[3]], 9), `client ${i.client} work area ${wa}`);
  await inPlace('snapped left');
  sh(`xdotool windowactivate ${win}`); await sleep(300);
  sh('xdotool key super+Right'); await sleep(1200);
  if (near(info().client, [200, 100, 1000, 640], 9)) { sh('xdotool key super+Right'); await sleep(1500); }
  sh('xdotool key Escape'); await sleep(500);
  i = info();
  check('Win+Right puts it on the right half', near(i.client, [wa[0] + half, wa[1], half, wa[3]], 9), `client ${i.client} work area ${wa}`);
  await inPlace('snapped right');
  sh(`xdotool windowactivate ${win}`); await sleep(300);
  // The snapping keys also with the keyboard in a panel.
  await reset();
  sh('xdotool key ctrl+t'); await until(() => named('Rimba command bar'), 'the command bar', 5000); await sleep(500);
  sh('xdotool key super+Up'); await sleep(1200);
  check('Win+Up maximises it with the command bar open', info().zoomed, `${info().client}`);
  sh('xdotool key Escape'); await sleep(300);
  check('no panic in the log', !/panicked at/.test(logText(h)));
} catch (e) {
  check('script error', false, `${e.message} ${(e.stack || '').split('\n')[1] || ''}`);
  try { shot(join(OUT, 'error.png')); } catch {}
} finally {
  sh('xdotool mouseup 1 keyup ctrl keyup shift');
  await stopRimba(h);
  server.close();
}
process.exit(results.some((r) => !r.ok) ? 1 : 0);
