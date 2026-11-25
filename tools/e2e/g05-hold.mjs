// Sidebar unpinned: typing in the address field must keep the sidebar open when the pointer
// leaves it, and the typed text must survive. Usage: node g05-hold.mjs <outdir>
// (Rimba on any http page, sidebar NOT pinned.)
import { sh, sleep, cdp, windowId, geometry, click, move, hoverEdge, sidebarButton, shot, check } from './lib.mjs';

const out = process.argv[2] || '.';
const wid = windowId();
const g = geometry(wid);
move(g.x + 700, g.y + 500); await sleep(500);
await hoverEdge(wid); await sleep(900);
check('unpinned sidebar revealed by the edge', (await cdp('#sidebar', "document.querySelector('.side') ? window.innerWidth : 0")) > 100);
const url = await cdp('#sidebar', "document.querySelector('.addr').getAttribute('aria-label')");
const b = await sidebarButton(url, wid);
await click(b.x, b.y); await sleep(400);
sh('xdotool type --delay 15 "example.org/typed-halfway"'); await sleep(200);
move(g.x + 900, g.y + 450); await sleep(150); move(g.x + 950, g.y + 460);
await sleep(1500); // well past the 300 ms leave delay and the slide
const w = await cdp('#sidebar', 'window.innerWidth');
const val = await cdp('#sidebar', "document.querySelector('.addr--edit')?.value ?? null");
shot(`${out}/g05-hold.png`);
check('sidebar stays open while the address is edited', w > 100, `view width ${w}`);
check('typed text survives', val === 'example.org/typed-halfway', String(val));
sh('xdotool key Escape'); await sleep(200);
move(g.x + 900, g.y + 450); await sleep(1500);
const w2 = await cdp('#sidebar', 'window.innerWidth');
const mapped = sh('xdotool search --onlyvisible --name "Rimba sidebar" 2>/dev/null || true').trim() !== '';
check('sidebar collapses after the edit ends and the pointer is away (its window is withdrawn)', !mapped, `sidebar window mapped: ${mapped}, last view width ${w2}`);

// pinned: the page is pushed by the sidebar width + 24 px (DESIGN.md)
const sw = Math.min(320, Math.max(240, Math.floor(g.w / 5)));
await click(g.x + 900, g.y + 450); sh('xdotool key ctrl+s'); await sleep(1200);
const pageW = await cdp('localhost:8124', 'window.innerWidth');
check('pinned: page gap is 24 px', pageW === g.w - sw - 24, `page ${pageW}, window ${g.w}, sidebar ${sw}`);
