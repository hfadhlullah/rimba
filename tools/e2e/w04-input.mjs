// Windows: the mouse and the keyboard in the panels, with real events (SendInput): click, double
// click, right click, wheel, a drag in the sidebar, accents (dead keys, AltGr), shortcuts, the page
// taking the keyboard back, Alt+F4. And what part 1 of the port leaves out stays quiet: Ctrl+N, a
// tab dragged out of the window, split view, drags from a page and from another program
// (tools/windows/e2e.ps1).
import { spawn } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, sh, move, click, cdp, bridge, mainWin, geometry, named, shot, until, startRimba, stopRimba, sidebarTabs, webPages, dbRows, logText, check, results, TMP } from './lib.mjs';

const OUT = process.env.SHOTS || TMP;
const PORT = 8434;
const server = createServer((req, res) => {
  const n = new URL(req.url, 'http://x').searchParams.get('n') || 'x';
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(`<!doctype html><meta charset=utf-8><title>Page ${n}</title><body style="margin:0;height:4000px;font:20px sans-serif">
<input id=field style="position:absolute;left:40px;top:40px;width:300px;height:40px">
<a id=link href="https://example.com/x" style="position:absolute;left:40px;top:120px">a link to drag</a>
<script>window.__keys=[];addEventListener('keydown',e=>window.__keys.push(e.key),true);window.__wheel=0;addEventListener('wheel',e=>window.__wheel+=e.deltaY);
window.__drags=0;addEventListener('dragstart',()=>window.__drags++);</script>`);
}).listen(PORT, '127.0.0.1');
const url = (n) => `http://localhost:${PORT}/?n=${n}`;
const data = mkdtempSync(join(TMP, 'rimba-w04-'));
let h = startRimba({ data, args: [url('A')] });

const sb = (e) => cdp('#sidebar', e);
const names = async () => (await sidebarTabs()).map((t) => t.title.replace('Page ', '')).join('');
const active = async () => (await sidebarTabs()).find((t) => t.active)?.title.replace('Page ', '');
const focused = () => sh('xdotool getwindowfocus -f getwindowname || true');
const windows = () => sh('xprop -root _NET_CLIENT_LIST').split('#')[1].split(',').filter((x) => x.trim()).length;
let win;
const at = async (expr) => {
  const r = await sb(`(() => { const e = ${expr}; if (!e) return null; const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  if (!r) throw new Error(`not in the sidebar: ${expr}`);
  const g = geometry(named('Rimba sidebar'));
  return { x: g.x + r[0], y: g.y + r[1] };
};
const row = (t) => `[...document.querySelectorAll('.tabs [data-tab]')].find(e => e.querySelector('.tab__t')?.textContent === 'Page ${t}')`;
const page = () => { const s = geometry(named('Rimba sidebar')); return { x: s.x + s.w + 8, y: s.y }; };
const field = (n) => cdp(`n=${n}`, 'document.getElementById("field").value');
const bar = () => cdp('#cmdbar', 'document.querySelector("input").value');
const openBar = async () => { sh('xdotool key ctrl+t'); await until(() => named('Rimba command bar'), 'the command bar', 5000); await until(() => cdp('#cmdbar', 'document.hasFocus()'), 'its keyboard', 3000).catch(() => {}); await sleep(200); };
const shutBar = async () => { sh('xdotool key Escape'); await until(() => !named('Rimba command bar'), 'the bar gone', 5000); await sleep(200); };
const slow = async (a, b, steps = 14) => { move(a.x, a.y); await sleep(200); sh('xdotool mousedown 1'); await sleep(150); for (let i = 1; i <= steps; i++) { move(a.x + ((b.x - a.x) * i) / steps, a.y + ((b.y - a.y) * i) / steps); await sleep(45); } await sleep(400); };

try {
  await until(async () => (await sidebarTabs())?.length === 1, 'the first tab', 40000);
  await sleep(1500);
  win = mainWin();
  sh(`xdotool windowmove ${win} 150 60 windowsize ${win} 1150 720`);
  await bridge('sidebar.pin', { on: '1' }); await sleep(800);
  for (const n of ['B', 'C']) { await bridge('tab.open', { url: url(n) }); await sleep(1500); }
  await until(async () => (await names()) === 'ABC', 'three tabs');

  // ---- the mouse
  { const p = await at(row('A')); await click(p.x, p.y); await sleep(900); }
  check('a click on a row shows its tab', (await active()) === 'A', await active());
  { const p = await at(row('B')); move(p.x, p.y); await sleep(200); sh('xdotool click --repeat 2 --delay 80 1'); await sleep(600); }
  check('a double click on a row edits its name', await sb(`document.activeElement?.classList.contains('name') && document.hasFocus()`), focused());
  sh('xdotool key Escape'); await sleep(300);
  { const p = await at(row('A')); move(p.x, p.y); await sleep(150); sh('xdotool click 3'); await sleep(500); }
  check('a right click on a row opens its menu', (await sb(`document.querySelectorAll('[role=menuitem]').length`)) > 2);
  shot(join(OUT, 'tab-menu.png'));
  { const s = geometry(named('Rimba sidebar')); await click(s.x + 120, s.y + 470); await sleep(400); }
  check('a click beside it closes it', (await sb(`document.querySelectorAll('[role=menuitem]').length`)) === 0);
  { const [a, c] = [await at(row('C')), await at(row('A'))]; await slow(a, { x: c.x, y: c.y - 14 }); shot(join(OUT, 'row-drag.png')); sh('xdotool mouseup 1'); await sleep(800); }
  check('a row dragged to the top of the list is first', (await names()) === 'CAB', await names());
  await bridge('settings.open'); await until(() => named('Rimba Settings'), 'Settings', 5000); await sleep(700);
  { const g = geometry(named('Rimba Settings')); await click(g.x + 500, g.y + 300); move(g.x + 500, g.y + 320); await sleep(200);
    // Its first page fits the window: what the page was told counts, down and back up.
    await cdp('#settings', `window.__wheel = []; addEventListener('wheel', (e) => window.__wheel.push(Math.sign(e.deltaY)), { passive: true }); 1`);
    sh('xdotool click 5'); await sleep(200); sh('xdotool click 4'); await sleep(500);
    const w = await cdp('#settings', 'window.__wheel.join()'); check('the wheel reaches Settings, down and up', w === '1,-1', w); }
  await bridge('settings.close'); await sleep(600);
  { const p = page(); move(p.x + 400, p.y + 400); await sleep(200); sh('xdotool click 5'); await sleep(500); }
  check('the wheel scrolls the page', (await cdp(`n=${await active()}`, 'window.__wheel')) > 0);
  await cdp(`n=${await active()}`, 'scrollTo(0,0)');

  // ---- the keyboard
  await openBar();
  check('Ctrl+T gives the command bar the keyboard', /command bar/.test(focused()), focused());
  sh('xdotool type --delay 20 -- "Ab1 -/?@#"'); await sleep(400);
  check('letters, capitals, digits and signs arrive as typed', (await bar()) === 'Ab1 -/?@#', await bar());
  sh('xdotool key ctrl+a'); sh('xdotool type --delay 20 -- "é ñ ü ß €"'); await sleep(400);
  check('Ctrl+A selects, and accented letters replace it', (await bar()) === 'é ñ ü ß €', await bar());
  sh('xdotool key ctrl+a'); console.log(sh('xdotool layout 00020409')); await sleep(500);
  // Chromium reads the whole new layout at the first key, which eats a dead key.
  sh('xdotool key x'); await sleep(150); sh('xdotool key BackSpace'); await sleep(150);
  sh('xdotool key apostrophe'); await sleep(60); sh('xdotool key e'); await sleep(100); sh('xdotool key AltGr+n'); await sleep(400);
  check('dead keys and AltGr (US-International): \' then e, AltGr+n', (await bar()) === 'éñ', await bar());
  console.log(sh('xdotool layout 00000409')); await sleep(300);
  sh('xdotool key BackSpace'); await sleep(250);
  check('Backspace takes one letter', (await bar()) === 'é', await bar());
  await shutBar();
  const n0 = await active();
  { const p = page(); await click(p.x + 100, p.y + 60); await sleep(400); }
  sh('xdotool type --delay 20 -- "page é"'); await sleep(400);
  check('after Esc and a click the page has the keyboard', (await field(n0)) === 'page é', await field(n0));
  await openBar();
  { const p = page(); await click(p.x + 100, p.y + 60); await sleep(700); }
  sh('xdotool type --delay 20 -- "+"'); await sleep(400);
  check('a click on the page closes the bar and takes the keyboard back', !named('Rimba command bar') && (await field(n0)).includes('+'), `${await field(n0)}, bar ${named('Rimba command bar') || 'gone'}`);
  await openBar(); await shutBar();
  sh('xdotool type --delay 20 -- "z"'); await sleep(400);
  check('Esc in the bar gives the page the keyboard without a click', (await field(n0)).includes('z'), await field(n0));
  sh('xdotool key ctrl+Tab'); await sleep(900);
  check('Ctrl+Tab goes to another tab', (await active()) !== n0, `${n0} -> ${await active()}`);

  // ---- what is not there yet stays quiet
  const [w0, t0] = [windows(), await names()];
  sh('xdotool key ctrl+n'); await sleep(1500);
  check('Ctrl+N opens nothing and loses nothing', windows() === w0 && (await names()) === t0, `${windows()} windows, tabs ${await names()}`);
  { const a = await at(row('B')); await slow(a, { x: 1400, y: 450 }); shot(join(OUT, 'tab-outside.png')); sh('xdotool mouseup 1'); await sleep(1200); }
  check('a tab let go outside the window flies back: no window, no tab lost', windows() === w0 && (await names()).length === 3 && !named('Rimba flyer'), `${windows()} windows, tabs ${await names()}, flyer ${named('Rimba flyer') || 'gone'}`);
  { const a = await at(row('B')); const p = page(); await slow(a, { x: p.x + 120, y: p.y + 300 }); shot(join(OUT, 'tab-over-page.png')); sh('xdotool mouseup 1'); await sleep(1200); }
  check('a tab let go over the page does not split it', (await names()).length === 3 && !named('Rimba split outline') && !named('Rimba flyer'), await names());
  const items = () => dbRows(data, 'select count(*) from box_items')[0][0];
  { const b0 = items(), a = await at(row('B')), g = geometry(win); await slow(a, { x: g.x + g.w - 70, y: g.y + g.h / 2 }, 22); shot(join(OUT, 'tab-on-zone.png'));
    const zone = named('Rimba drop zone'); sh('xdotool mouseup 1'); await sleep(2000);
    check('a tab dropped on the Save zone is saved in the Box', !!zone && items() === b0 + 1, `zone ${zone || 'hidden'}, ${b0} -> ${items()} items`); }
  await sleep(1500);
  { const n = await active(), p = page(); await cdp(`n=${n}`, 'scrollTo(0,0)'); const r = await cdp(`n=${n}`, `(() => { const r = document.getElementById('link').getBoundingClientRect(); return [r.x + 30, r.y + r.height / 2]; })()`);
    await slow({ x: p.x + r[0], y: p.y + r[1] }, { x: p.x + 500, y: p.y + 300 }); shot(join(OUT, 'link-drag.png'));
    const zone = named('Rimba drop zone'); sh('xdotool mouseup 1'); await sleep(900);
    check('a link dragged in a page shows no Save zone', (await cdp(`n=${n}`, 'window.__drags')) === 1 && !zone, `drags ${await cdp(`n=${n}`, 'window.__drags')}, zone ${zone || 'hidden'}`); }
  { const file = join(data, 'dragged.txt'); writeFileSync(file, 'x'); const g = geometry(win), p = page();
    const src = spawn('xdotool', ['filesource', file, '20', '300', '12']); let said = ''; src.stdout.on('data', (d) => (said += d)); await sleep(1800);
    const b0 = items(), before = await names();
    await slow({ x: 60, y: 330 }, { x: g.x + g.w - 70, y: g.y + g.h / 2 }, 22); shot(join(OUT, 'file-drag.png'));
    const zone = named('Rimba drop zone'); sh('xdotool mouseup 1'); await sleep(1500);
    check('a file dragged in from another program shows no Save zone, and Rimba goes on', !zone && items() === b0 && (await names()).length === before.length && (await webPages()).length > 0, `zone ${zone || 'hidden'}, tabs ${await names()}, ${said.trim()}`); void p; src.kill(); }

  // ---- Alt+F4 with the keyboard in a panel closes Rimba, not the panel
  sh(`xdotool windowactivate ${win}`); await sleep(500);
  await openBar();
  sh('xdotool key alt+F4');
  const t = Date.now(); while (Date.now() - t < 20000 && h.proc.exitCode === null) await sleep(200);
  check('Alt+F4 with the keyboard in the command bar closes Rimba', h.proc.exitCode === 0, `exit code ${h.proc.exitCode} after ${Date.now() - t} ms`);
  check('no panic in the log', !/panicked at/.test(logText(h)));
} catch (e) {
  check('script error', false, `${e.message} ${(e.stack || '').split('\n')[1] || ''}`);
  try { shot(join(OUT, 'error.png')); } catch {}
} finally {
  sh('xdotool mouseup 1 keyup ctrl keyup shift');
  console.log(logText(h).split('\n').slice(-40).join('\n'));
  await stopRimba(h);
  server.close();
}
process.exit(results.some((r) => !r.ok) ? 1 : 0);
