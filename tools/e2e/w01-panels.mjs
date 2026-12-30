// Windows: every panel shows above a live page and stays above it (tools/windows/e2e.ps1).
// The page is one bright colour, so a pixel of that colour where a panel should be is a panel that
// is not there, and one of another colour beside it is a panel that covers too much. The colours
// are those of a screenshot: what Windows put on the screen.
import { mkdtempSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, sh, move, click, cdp, bridge, mainWin, geometry, named, shot, until, startRimba, stopRimba, sidebarTabs, logText, check, results, TMP } from './lib.mjs';

const OUT = process.env.SHOTS || TMP;
const PORT = 8431;
const COLOUR = { A: 'ff00ff', B: '00e000' };
const server = createServer((req, res) => {
  const n = new URL(req.url, 'http://x').searchParams.get('n') || 'A';
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(`<title>Page ${n}</title><body style="margin:0;height:3000px;background:#${COLOUR[n]}">`);
}).listen(PORT, '127.0.0.1');
const url = (n) => `http://localhost:${PORT}/?n=${n}`;
const data = mkdtempSync(join(TMP, 'rimba-w01-'));
const h = startRimba({ data, args: [url('A')] });

let colour = COLOUR.A;
/** Take a screenshot; the share of the page's colour in a grid over each rectangle. */
function look(name, rects) {
  const path = join(OUT, `${name}.png`);
  shot(path);
  return rects.map(({ x, y, w, h }) => {
    const at = [];
    for (let i = 1; i < 12; i++) for (let j = 1; j < 12; j++) at.push(`${Math.round(x + (w * i) / 12)},${Math.round(y + (h * j) / 12)}`);
    const got = sh(`xdotool pixels ${path} ${at.join(' ')}`).split('\n');
    return got.filter((c) => c.trim() === colour).length / got.length;
  });
}
const pct = (v) => `${Math.round(v * 100)}%`;
/** The panel covers the page where it is, and the page shows in `beside`. */
async function above(what, title, beside, margin = 0, part = [0, 1]) {
  const id = await until(() => named(title), title, 8000).catch(() => '');
  if (!id) return check(what, false, `no window named ${title}`);
  await sleep(500);
  const g = geometry(id);
  // The toast's window has room for its shadow round it; `part` is from where to where it is
  // looked at, in shares of its height (the bar's window is taller than what is drawn, and the
  // Ctrl+Tab list has pictures of the pages).
  const r = { x: g.x + margin, y: g.y + margin + g.h * part[0], w: g.w - 2 * margin, h: (g.h - 2 * margin) * (part[1] - part[0]) };
  const b = beside?.(r);
  const [inside, page] = look(what.replace(/\W+/g, '-').toLowerCase(), b ? [r, b] : [r]);
  check(what, inside < 0.03 && (!b || page > 0.98), `page colour in the panel ${pct(inside)}${b ? `, beside it ${pct(page)}` : ''} (${r.w}x${r.h} at ${r.x},${r.y})`);
}
const card = () => { const g = geometry(mainWin()), s = geometry(named('Rimba sidebar')); return { x: s.x + s.w + 20, y: g.y + 20, w: g.x + g.w - s.x - s.w - 40, h: g.h - 40 }; };
const low = () => { const c = card(); return { x: c.x, y: c.y + c.h * 0.85, w: c.w * 0.3, h: c.h * 0.1 }; };
const shut = (title) => until(() => !named(title), `${title} gone`, 5000).catch(() => {});
const sidebar = (when) => above(`the sidebar ${when}`, 'Rimba sidebar', low);

try {
  await until(() => cdp('#sidebar', '1'), 'the sidebar page', 40000);
  await until(async () => (await sidebarTabs()).length === 1, 'the first tab', 20000);
  await sleep(2500);
  const win = mainWin();
  sh(`xdotool windowactivate ${win}`);
  sh(`xdotool windowmove ${win} 80 40 windowsize ${win} 1200 780`);
  await bridge('sidebar.pin', { on: '1' });
  await sleep(1500);
  console.log(sh(`xdotool info ${win}`));
  console.log(sh(`xdotool children ${win}`));
  await sidebar('is above the page');

  sh('xdotool key ctrl+t');
  await above('the command bar is above the page', 'Rimba command bar', low, 0, [0, 0.5]);
  sh(`xdotool windowsize ${win} 1000 700`); await sleep(900);
  await above('the command bar after a resize', 'Rimba command bar', low, 0, [0, 0.5]);
  sh('xdotool key Escape'); await shut('Rimba command bar');
  await sidebar('after a resize');

  { const c = card(); move(c.x + 200, c.y + 200); await sleep(200); sh('xdotool click 3'); }
  await above('the page menu is above the page', 'Rimba menu', low);
  sh('xdotool key Escape'); await shut('Rimba menu');

  sh('xdotool key ctrl+d');
  await above('the toast is above the page', 'Rimba toast', low, 56);
  await bridge('toast.hide');

  await bridge('tab.open', { url: url('B') });
  await until(async () => (await sidebarTabs()).length === 2, 'the second tab');
  colour = COLOUR.B;
  await sleep(2500);
  await sidebar('after a tab switch');
  sh('xdotool keydown ctrl key Tab');
  await above('the Ctrl+Tab list is above the page', 'Rimba switcher', low, 0, [0.76, 1]);
  sh('xdotool keyup ctrl'); await shut('Rimba switcher');
  colour = COLOUR.A; await sleep(700);
  await sidebar('after Ctrl+Tab');
  await bridge('nav.go', { url: url('B') });
  colour = COLOUR.B; await sleep(2000);
  await sidebar('after a navigation');

  await bridge('settings.open');
  await above('Settings is above the page', 'Rimba Settings');
  await bridge('settings.close'); await shut('Rimba Settings');
  await bridge('box.show');
  await above('the Box is above the page', 'Rimba Box');
  await bridge('box.close'); await shut('Rimba Box');
  await sleep(500);
  await sidebar('after Settings and the Box');
  // Unpinned the page has the whole window, and the sidebar slides in over it.
  await bridge('sidebar.pin', { on: '0' }); await sleep(900);
  { const g = geometry(win); move(g.x + 600, g.y + 400); } await sleep(1200);
  { const g = geometry(win); const [all] = look('the-page-alone', [{ x: g.x + 20, y: g.y + 20, w: g.w - 40, h: g.h - 40 }]); check('unpinned the page has the whole window', all > 0.98, pct(all)); }
  check('no panic in the log', !/panicked at/.test(logText(h)));
} catch (e) {
  check('script error', false, `${e.message} ${(e.stack || '').split('\n')[1] || ''}`);
  try { shot(join(OUT, 'error.png')); } catch {}
} finally {
  sh('xdotool keyup ctrl keyup shift');
  console.log(logText(h).split('\n').slice(-60).join('\n'));
  await stopRimba(h);
  server.close();
}
process.exit(results.some((r) => !r.ok) ? 1 : 0);
