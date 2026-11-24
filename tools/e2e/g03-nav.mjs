// G-03: back, forward, reload, address edit, window controls. Usage: node g03-nav.mjs <outdir>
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

// window controls
g = geometry(wid);
const normal = { ...g };
b = await sidebarButton('Maximise', wid); await click(b.x, b.y); await sleep(1500);
let gm = geometry(wid);
check('maximise', gm.w > normal.w && gm.h >= normal.h, `${normal.w}x${normal.h} -> ${gm.w}x${gm.h}`);
shot(`${out}/g03-maximised.png`);
b = await sidebarButton('Maximise', wid); await click(b.x, b.y); await sleep(1500);
let gr = geometry(wid);
check('restore from maximised', gr.w === normal.w && gr.h === normal.h, `${gr.w}x${gr.h}`);

// drag the window by an empty part of the sidebar (the strip between reload and the window
// controls is only ~16 px wide, so use the empty area below the address row)
const fill = await cdp('#sidebar', "(() => { const r = document.querySelector('.side__fill').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()");
const before = geometry(wid);
const dragX = before.x + fill[0], dragY = before.y + fill[1];
move(dragX, dragY); await sleep(200);
sh('xdotool mousedown 1'); await sleep(200);
move(dragX + 60, dragY + 40); await sleep(100); move(dragX + 160, dragY + 90); await sleep(100); sh('xdotool mouseup 1'); await sleep(700);
const after = geometry(wid);
check('window drag by the empty sidebar area', after.x !== before.x || after.y !== before.y, `${before.x},${before.y} -> ${after.x},${after.y}`);

// double-click on the same empty area maximises
const dx = dragX + (after.x - before.x), dy = dragY + (after.y - before.y);
move(dx, dy); await sleep(200); sh('xdotool click --repeat 2 --delay 90 1'); await sleep(1500);
const gd = geometry(wid);
check('double-click the empty area maximises', gd.w > normal.w, `${gd.w}x${gd.h}`);
b = await sidebarButton('Maximise', wid); await click(b.x, b.y); await sleep(1200); // back to normal

// minimise
b = await sidebarButton('Minimise', wid); await click(b.x, b.y); await sleep(1200);
const state = sh(`xprop -id ${wid} _NET_WM_STATE`);
check('minimise', state.includes('HIDDEN'), state);
sh(`xdotool windowmap ${wid} windowactivate ${wid} || true`); await sleep(1000);

// close
b = await sidebarButton('Close window', wid).catch(() => null);
if (b) { await click(b.x, b.y); await sleep(2000); }
let alive = true;
try { sh('pgrep -x rimba'); } catch { alive = false; }
check('close window ends the app', !alive);
