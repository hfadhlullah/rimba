// Reveal the sidebar and click its Extensions button (opens the extension popup window).
import { windowId, hoverEdge, sleep, sidebarButton, click } from './lib.mjs';
const wid = windowId();
await hoverEdge(wid);
await sleep(900);
const b = await sidebarButton('Extensions', wid);
await click(b.x, b.y);
await sleep(2500);
