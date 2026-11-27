// G-03: back, forward, reload, address edit, the window's own actions (the window manager's frame
// since phase 10). Usage: node g03-nav.mjs <outdir>
import { sh, sleep, cdp, pageUrl, windowId, geometry, click, move, hoverEdge, sidebarButton, shot, check } from './lib.mjs';

const out = process.argv[2] || '.';
const wid = windowId();
let g = geometry(wid);
await click(g.x + 700, g.y + 500); sh('xdotool key ctrl+s'); // pin so the sidebar stays put while we click
await sleep(900);
const startUrl = await pageUrl();

// address row: click, type, Enter
let b = await sidebarButton(`Address: ${startUrl}`, wid);
await click(b.x, b.y);
await sleep(400);
sh('xdotool type --delay 15 "example.com"');
await sleep(200);
shot(`${out}/g03-address-edit.png`);
sh('xdotool key Return');
await sleep(4000);
check('address row: edit + Enter navigates', (await pageUrl()) === 'https://example.com/', await pageUrl());

b = await sidebarButton('Back', wid); await click(b.x, b.y); await sleep(3000);
check('back', (await pageUrl()) === startUrl, await pageUrl());
b = await sidebarButton('Forward', wid); await click(b.x, b.y); await sleep(3000);
check('forward', (await pageUrl()) === 'https://example.com/', await pageUrl());

// reload: mark the document and see it replaced
await cdp('example.com', 'window.__marker = 1');
b = await sidebarButton('Reload', wid); await click(b.x, b.y); await sleep(3000);
check('reload', (await cdp('example.com', 'window.__marker ?? null')) === null);

// The window (phase 10): the window manager's frame minimises, maximises, moves and closes it
// (user decision 2026-11-27, native frame). The sidebar's own window controls, its window drag
// and its double-click maximise are gone; the same window actions are checked through the window
// manager, and the sidebar and page must follow them.
const wmState = (on, ...atoms) => sh(`python3 -I -c "
from Xlib import X, display, protocol
d = display.Display(); w = d.create_resource_object('window', ${wid})
a = [d.intern_atom(n) for n in ${JSON.stringify(atoms).replace(/"/g, "'")}]
ev = protocol.event.ClientMessage(window=w, client_type=d.intern_atom('_NET_WM_STATE'), data=(32, [${on ? 1 : 0}, a[0], a[1] if len(a) > 1 else 0, 1, 0]))
d.screen().root.send_event(ev, event_mask=X.SubstructureRedirectMask | X.SubstructureNotifyMask); d.flush(); d.sync()"`);
const controls = await cdp('#sidebar', `['Minimise', 'Maximise', 'Close window'].filter((l) => document.querySelector('[aria-label="' + l + '"]')).length`);
check('no window controls in the sidebar (the frame has them)', controls === 0, `${controls} found`);
g = geometry(wid);
const normal = { ...g };
wmState(true, '_NET_WM_STATE_MAXIMIZED_VERT', '_NET_WM_STATE_MAXIMIZED_HORZ'); await sleep(1500);
let gm = geometry(wid);
const pageW = await cdp('example.com', 'innerWidth').catch(() => null);
check('maximise (window manager): the window grows and the page with it', gm.w > normal.w && gm.h >= normal.h && pageW > normal.w - 400, `${normal.w}x${normal.h} -> ${gm.w}x${gm.h} page width ${pageW}`);
shot(`${out}/g03-maximised.png`);
wmState(false, '_NET_WM_STATE_MAXIMIZED_VERT', '_NET_WM_STATE_MAXIMIZED_HORZ'); await sleep(1500);
let gr = geometry(wid);
check('restore from maximised', gr.w === normal.w && gr.h === normal.h, `${gr.w}x${gr.h}`);

// the empty sidebar area no longer moves or maximises the window (the title bar does)
const fill = await cdp('#sidebar', "(() => { const r = document.querySelector('.side__fill').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()");
const before = geometry(wid);
const dragX = before.x + 8 + fill[0], dragY = before.y + 8 + fill[1];
move(dragX, dragY); await sleep(200); sh('xdotool click --repeat 2 --delay 90 1'); await sleep(1500);
const gd = geometry(wid);
check('double-click on the empty sidebar area does not maximise any more', gd.w === normal.w && gd.h === normal.h, `${gd.w}x${gd.h}`);
// the window manager moves the window: the sidebar goes with it
sh(`xdotool windowmove ${wid} ${before.x + 60} ${before.y + 40}`); await sleep(1200);
const after = geometry(wid);
const sb = sh('xwininfo -id $(xdotool search --name "Rimba sidebar" | head -1) | grep -E "Absolute upper-left (X|Y)" | grep -o "[-0-9]*$" | tr "\\n" " "').trim().split(' ').map(Number);
check('the window manager moves the window and the sidebar goes with it', (after.x !== before.x || after.y !== before.y) && sb[0] === after.x + 8 && sb[1] === after.y + 8, `${before.x},${before.y} -> ${after.x},${after.y} sidebar at ${sb}`);

// minimise
sh(`xdotool windowminimize ${wid}`); await sleep(1200);
const state = sh(`xprop -id ${wid} _NET_WM_STATE`);
check('minimise', state.includes('HIDDEN'), state);
sh(`xdotool windowmap ${wid} windowactivate ${wid} || true`); await sleep(1000);

// close: the window manager's close request (the title bar's close button) quits
sh(`python3 -I wmclose.py ${wid}`);
let alive = true;
// Only the Rimba these checks started (remote debugging on 9222), never another one on the machine.
for (let i = 0; i < 30 && alive; i++) { await sleep(200); try { sh('pgrep -f "rimba --ozone-platform=x11 --remote-debugging-port=9222"'); } catch { alive = false; } } // quit saves the session and closes every page
check('close window ends the app', !alive);

