// Input in the off-screen command bar and sidebar (run 2): typed text incl. non-ASCII arrives,
// the shortcuts and Esc work, the keyboard is back on the page afterwards, a click in the shadow
// margin reaches the page, the sidebar's find box takes the keyboard, a tooltip shows (the double-click to maximise is g56).
// Usage: node g47-panel-input.mjs     (see run.sh)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, bridge, mainWin, geometry, named, hoverEdge, until, startRimba, stopRimba, check, serve, sidebarTabs, webPages, sidebarButton, click, move, TMP } from './lib.mjs';
import { panelRect } from './panel-lib.mjs';

const page = (q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end('<title>P</title><body style="margin:0;background:#ff00ff"><input id=f autofocus><script>window.__clicks=0;window.__keys=[];addEventListener("click",()=>window.__clicks++);addEventListener("keydown",e=>window.__keys.push(e.key),true)</script>'); };
const srv = serve(8175, { '/p.html': page, '/p2.html': (q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end('<title>Second</title>second'); } });
const data = mkdtempSync(join(TMP, 'rimba-g47-'));
// `-f`: the window that really has the focus: the command bar, Settings and the Box are children
// of the tab window since the tidy-panels run (without it xdotool reports the tab window).
const focusName = () => sh('xdotool getwindowfocus -f getwindowname 2>/dev/null || true');
const bar = () => named('Rimba command bar');
let h;
try {
  h = startRimba({ data, args: ['http://localhost:8175/p.html'] });
  await until(async () => (await sidebarTabs()).length === 1, 'the page');
  await sleep(1500);
  const win = mainWin(); sh(`xdotool windowmove ${win} 100 60 windowsize ${win} 1100 700`); await sleep(900);
  const g = geometry(win);
  await click(g.x + 700, g.y + 500); await sleep(300);

  // ---- the command bar: keyboard, IME-less text, focus return
  sh('xdotool key ctrl+l'); await until(() => bar(), 'the bar on Ctrl+L', 4000); await sleep(500);
  check('Ctrl+L: the bar has the keyboard', /command bar/.test(focusName()), focusName());
  sh("xdotool type --delay 40 'héllo 漢字'"); await sleep(500);
  const v = await cdp('#cmdbar', 'document.querySelector("input").value');
  check('typed text with accents and CJK arrives in the field', /héllo 漢字$/.test(v), JSON.stringify(v));
  sh('xdotool key ctrl+a BackSpace'); sh("xdotool type 'localhost:8175/p2.html'"); await sleep(300); sh('xdotool key Down Up Return'); 
  await until(async () => (await webPages()).some((t) => /Second|p2\.html/.test(t.url + t.title)), 'Enter loads the address', 6000).catch(() => {});
  check('arrows and Enter work: the typed address loaded', (await webPages()).some((t) => /p2\.html/.test(t.url)), (await webPages()).map((t) => t.url).join(' '));
  await sleep(600);
  check('the bar closed after Enter and the page has the keyboard', !bar() && !/command bar/.test(focusName()), `${bar()} ${focusName()}`);
  sh('xdotool key ctrl+t'); await until(() => bar(), 'the bar on Ctrl+T', 4000); await sleep(400);
  sh('xdotool key Escape'); await sleep(700);
  check('Esc closes the bar', !bar());
  check('...and the page has the keyboard again (document.hasFocus)', (await cdp('p2.html', 'document.hasFocus()')) === true, focusName());
  // ---- a click in the shadow margin (composited) or just outside the bar reaches the page
  await bridge('tab.open', { url: 'http://localhost:8175/p.html' }); await sleep(1500);
  sh('xdotool key ctrl+l'); await until(() => bar(), 'the bar', 4000); await sleep(500);
  const br = panelRect(bar(), 'cmd');
  const before = await cdp('8175/p.html', 'window.__clicks');
  await click(br.x + br.w / 2, br.y - 20); await sleep(500);
  check('a click just above the bar (in its shadow margin) reaches the page', (await cdp('8175/p.html', 'window.__clicks')) === before + 1, String(await cdp('8175/p.html', 'window.__clicks')));

  // ---- the sidebar: pin, find box takes the keyboard, a tooltip, double-click maximises
  await bridge('sidebar.pin', { on: '1' }); await sleep(1000);
  await click(g.x + 700, g.y + 500); await sleep(300);
  sh('xdotool key ctrl+f'); await sleep(900);
  sh("xdotool type --delay 40 'abç漢'"); await sleep(500);
  const fv = await cdp('#sidebar', 'document.querySelector(".find__in")?.value');
  check('the sidebar find box takes typed text, accents and CJK included', fv === 'abç漢', JSON.stringify(fv));
  sh('xdotool key Escape'); await sleep(600);
  check('Esc closes the find box', (await cdp('#sidebar', '!document.querySelector(".find__in")')) === true);
  const sb = await sidebarButton('Settings', win);
  move(sb.x, sb.y); await sleep(300); move(sb.x + 1, sb.y); await sleep(1000);
  // A tooltip waits until the pointer has rested for 2 s (user, 2026-11-27).
  const early = await cdp('#sidebar', 'document.querySelector(".tip")?.textContent ?? ""');
  check('no tooltip after 1 s of rest', early === '', JSON.stringify(early));
  await sleep(2200);
  const tip = await cdp('#sidebar', 'document.querySelector(".tip")?.textContent ?? ""');
  check('a tooltip shows over a sidebar button', /Settings/.test(tip), JSON.stringify(tip));
  await sleep(300);
} catch (e) { check('run', false, String(e)); }
finally { if (h) await stopRimba(h); srv.close(); }
