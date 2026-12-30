// Windows: rimba.exe, its window, a page's pop-up window and the developer tools carry Rimba's
// icon and name, not Chromium's.
import { mkdtempSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, sh, cdp, mainWin, shot, until, startRimba, stopRimba, sidebarTabs, targets, click, geometry, check, results, ROOT, TMP } from './lib.mjs';

const OUT = process.env.SHOTS || TMP;
const PORT = 8228;
const server = createServer((req, res) => {
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(req.url === '/pop' ? '<title>Popped</title><h1>Popped' : `<title>Opener</title><body style="height:100vh;margin:0" onclick="window.open('/pop', 'p', 'width=500,height=400')"><h1>Opener`);
}).listen(PORT, '127.0.0.1');
const h = startRimba({ data: mkdtempSync(join(TMP, 'rimba-w08-')), args: [`http://localhost:${PORT}/`] });
const exe = join(ROOT, 'target/Rimba-windows-x64/rimba.exe');
// Up to 32 px the icon is the leaf alone, above that the leaf on its plate.
const want = join(ROOT, 'assets/icons/hicolor/32x32/apps/rimba.png');
const x = (...a) => execFileSync('xdotool', a, { encoding: 'utf8' }).trim();

/** How far a picture is from Rimba's icon, both on white at 32 px: 0 is the same, 1 the opposite. */
function off(path) {
  const flat = ['-background', 'white', '-alpha', 'remove', '-resize', '32x32!'];
  try {
    execFileSync('magick', ['compare', '-metric', 'RMSE', '(', path, ...flat, ')', '(', want, ...flat, ')', 'null:'], { stdio: ['ignore', 'pipe', 'pipe'] });
    return 0;
  } catch (e) { return +(/\(([\d.e-]+)\)/.exec(String(e.stderr))?.[1] ?? 1); }
}
function carries(what, ...args) {
  const path = join(OUT, `${what.replace(/\W+/g, '-')}.png`);
  let size = '', d = 1;
  try { size = x(...args, path); d = off(path); if (args[2] === 'small' && !size.startsWith('16x')) d = 1; } catch (e) { size = String(e.stderr || e.message).trim(); }
  check(`${what} is Rimba's icon`, d < 0.12, `${size}, off by ${d}`);
}
const others = () => sh('xdotool search --onlyvisible --name .').split('\n').filter((id) => id !== win && !/^Rimba /.test(x('getwindowname', id)) && /Chrome_WidgetWin/.test(JSON.parse(x('info', id)).class) && !(JSON.parse(x('info', id)).style & 0x40000000));
let win;
try {
  await until(async () => (await sidebarTabs())?.length === 1, 'the first tab', 40000);
  await sleep(2000);
  win = mainWin();
  carries('the program', 'exeicon', exe);
  check('the program is called Rimba', /^Rimba \| Rimba \| Rimba \| \d+\.\d+\.\d+$/.test(x('version', exe)), x('version', exe));
  carries('the window, large', 'icon', win, 'big');
  carries('the window, small', 'icon', win, 'small');
  const g = geometry(win);
  await click(g.x + g.w / 2, g.y + g.h / 2);
  const pop = await until(() => others()[0], 'the pop-up window', 8000);
  await sleep(800);
  carries('a pop-up, large', 'icon', pop, 'big');
  carries('a pop-up, small', 'icon', pop, 'small');
  sh(`xdotool close ${pop}`); await until(() => !others().length, 'the pop-up to close', 8000);
  sh(`xdotool windowactivate ${win}`); await sleep(500);
  sh('xdotool key ctrl+shift+i');
  await until(async () => (await targets()).some((t) => t.url.startsWith('devtools://')), 'the developer tools', 10000);
  const dev = await until(() => others()[0], 'the developer tools window', 8000);
  await sleep(2500);
  carries('the developer tools, large', 'icon', dev, 'big');
  carries('the developer tools, small', 'icon', dev, 'small');
  check('the developer tools window has a title', /DevTools/.test(x('getwindowname', dev)), x('getwindowname', dev));
  shot(join(OUT, 'devtools.png'));
} catch (e) { check('w08 ran to the end', false, e.message); try { shot(join(OUT, 'error.png')); } catch {} } finally {
  await stopRimba(h);
  server.close();
}
process.exit(results.some((r) => !r.ok) ? 1 : 0);
