// Windows: the window's own buttons pressed with the pointer, as a person does (g110 asks for it
// without one). After each way back from the taskbar the pressed button is no longer lit once the
// pointer is elsewhere, the sidebar answers the pointer on the screen, and the page takes a click
// and shows it.
import { mkdtempSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, sh, move, click, cdp, bridge, mainWin, geometry, shot, until, startRimba, stopRimba, sidebarTabs, sidebarButton, logText, check, results, TMP } from './lib.mjs';

const OUT = process.env.SHOTS || TMP;
const PORT = 8433;
const COLOURS = ['ff00ff', '00ffff', 'ffff00', '0000ff'];
const server = createServer((req, res) => {
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(`<title>Page</title><body style="margin:0;height:3000px;background:#${COLOURS[0]}"><script>
    let n = 0; const c = ${JSON.stringify(COLOURS)};
    addEventListener('mousedown', () => { document.body.style.background = '#' + c[++n % 4]; });
  </script>`);
}).listen(PORT, '127.0.0.1');
const h = startRimba({ data: mkdtempSync(join(TMP, 'rimba-w10-')), args: [`http://localhost:${PORT}/`] });
let win, n = 0, clicks = 0;
const info = () => JSON.parse(sh(`xdotool info ${win}`));
const near = (hex, want) => [0, 2, 4].every((i) => Math.abs(parseInt(hex.slice(i, i + 2), 16) - parseInt(want.slice(i, i + 2), 16)) < 24);
/** The colours on screen at `at`, from one picture. */
const seen = (what, at) => {
  const path = join(OUT, `${String(++n).padStart(2, '0')}-${what.replace(/\W+/g, '-').toLowerCase()}.png`);
  shot(path);
  return sh(`xdotool pixels ${path} ${at.map((p) => p.map(Math.round).join(',')).join(' ')}`).split('\n').map((v) => v.trim().toLowerCase());
};
/** Inside the button's disc, beside its sign. */
const beside = (b) => [b.x, b.y - 4];

async function alive(what) {
  const g = geometry(win), min = await sidebarButton('Minimise', win), max = await sidebarButton('Maximise', win);
  const mid = [g.x + g.w * 0.7, g.y + g.h * 0.6];
  move(...mid); await sleep(600);
  const lit = await cdp('#sidebar', `document.querySelector('.wc--min').matches(':hover')`);
  const [rest] = seen(`${what} pointer away`, [beside(min)]);
  check(`${what}: "-" is not lit once the pointer is elsewhere`, !lit && !near(rest, 'febc2e'), `hover ${lit}, colour ${rest}`);
  move(max.x, max.y); await sleep(600);
  const [green] = seen(`${what} on maximise`, [beside(max)]);
  check(`${what}: the sidebar answers the pointer on the screen`, near(green, '28c840'), green);
  await click(...mid); await sleep(700);
  const want = COLOURS[++clicks % 4];
  const [page] = seen(`${what} page pressed`, [mid]);
  check(`${what}: the page takes a click and shows it`, near(page, want), `${page}, want ${want}`);
}
const press = async (label) => { const b = await sidebarButton(label, win); await click(b.x, b.y); await sleep(1000); };
const back = async () => { sh(`xdotool restore ${win}`); await sleep(400); sh(`xdotool windowactivate ${win}`); await sleep(1000); };

try {
  await until(async () => (await sidebarTabs())?.length === 1, 'the first tab', 40000);
  await sleep(2000);
  win = mainWin();
  await bridge('settings.set', { key: 'theme', value: 'light' });
  console.log(sh('xdotool animations on'));
  for (const pinned of [true, false]) {
    await bridge('sidebar.pin', { on: '1' }); await sleep(500);
    sh(`xdotool windowmove ${win} 200 100 windowsize ${win} 1000 640`); await sleep(700);
    const as = pinned ? 'pinned' : 'floating';
    if (pinned) await alive('at rest');
    for (const maxed of [false, true]) for (const stay of [false, true]) {
      if (info().zoomed !== maxed) { await press('Maximise'); check(`${as}: the button ${maxed ? 'maximised' : 'restored'} it`, info().zoomed === maxed); }
      const b = await sidebarButton('Minimise', win);
      // Floating: out because the pointer is in it.
      if (!pinned) { move(b.x, b.y); await sleep(300); await bridge('sidebar.pin', { on: '0' }); await sleep(500); }
      await click(b.x, b.y); await sleep(1000);
      check(`${as}: the button minimised it`, info().iconic);
      if (!stay) { move(1200, 850); await sleep(300); }
      await back();
      if (!pinned) { await bridge('sidebar.pin', { on: '1' }); await sleep(600); }
      await alive(`${as}${maxed ? ', maximised' : ''}, pointer ${stay ? 'left on it' : 'moved off'}`);
    }
  }
  // Quickly, one after the other.
  for (let i = 0; i < 4; i++) { await press('Minimise'); await back(); await press('Maximise'); }
  await alive('minimised and maximised four times');
  // The window is far off the screen when Windows asks for its maximised page area: going by where
  // it is, a second screen could be taken for its own.
  console.log([...new Set(logText(h).split('\n').filter((l) => l.includes('maximised: going to')))].join('\n'));
  check('nothing panicked', !/panicked at/.test(logText(h)));
} catch (e) { check('w10 ran to the end', false, `${e.message} ${(e.stack || '').split('\n')[1] || ''}`); } finally {
  await stopRimba(h);
}
server.close();
process.exit(results.some((r) => !r.ok) ? 1 : 0);
