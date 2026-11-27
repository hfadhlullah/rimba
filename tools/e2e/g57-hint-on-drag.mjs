// The Save hint no longer shows on a hover (the user: "show this only while dragging"). Hovering a
// picture and a link near the right edge shows nothing; a drag of the picture shows the Save zone
// (the drag-time Save target) and still no hover hint; saving without a drag works from Ctrl+D and
// from the command bar's "Save this page" row.
// Usage: node g57-hint-on-drag.mjs     (see run.sh)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, named, until, startRimba, stopRimba, check, serve, sidebarTabs, dbRows, TMP } from './lib.mjs';

const svg = "data:image/svg+xml,%3Csvg xmlns=%27http://www.w3.org/2000/svg%27 width=%27300%27 height=%27200%27%3E%3Crect width=%27300%27 height=%27200%27 fill=%27%23ff00ff%27/%3E%3C/svg%3E";
const srv = serve(8177, { '/p.html': (q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end(`<title>Hint page</title><body style="margin:0;background:#ff00ff"><img id=pic src="${svg}" style="position:absolute;left:300px;top:150px"><a id=lnk href="/other.html" style="position:absolute;left:300px;top:420px;font-size:30px">A link to save</a>`); } });
const data = mkdtempSync(join(TMP, 'rimba-g57-'));
const boxCount = () => dbRows(data, 'SELECT COUNT(*) FROM box_items')[0][0];
let h;
try {
  // RIMBA_HOVER_HINT is unset: the default (the checks of the hint window set it to 1).
  h = startRimba({ data, args: ['http://localhost:8177/p.html'], env: { RIMBA_HOVER_HINT: '' } });
  await until(async () => (await sidebarTabs()).length === 1, 'the page');
  await sleep(1500);
  const win = mainWin(); sh(`xdotool windowmove ${win} 100 60 windowsize ${win} 1100 700`); await sleep(900);
  const g = geometry(win);
  move(g.x + g.w / 2, g.y + g.h - 40); await sleep(300);
  for (const [dx, dy] of [[-120, -30], [-60, -10], [0, 0]]) { move(g.x + 450 + dx, g.y + 250 + dy); await sleep(80); }
  await sleep(1200);
  check('hovering a picture shows no Save hint', !named('Rimba hint'));
  for (const [dx, dy] of [[-40, -10], [0, 0]]) { move(g.x + 340 + dx, g.y + 440 + dy); await sleep(80); }
  await sleep(1200);
  check('hovering a link shows no Save hint', !named('Rimba hint'));
  move(g.x + g.w - 20, g.y + g.h / 2); await sleep(1200);
  check('resting the pointer at the right edge shows nothing', !named('Rimba hint') && !named('Rimba drop zone'));
  // A drag of the picture: the zone is the Save target; the hover hint stays away.
  move(g.x + 450, g.y + 250); await sleep(250); sh('xdotool mousedown 1'); await sleep(200);
  for (let i = 1; i <= 8; i++) { move(g.x + 450 + i * 12, g.y + 250 + i * 3); await sleep(40); }
  await sleep(600);
  check('while a picture is dragged the Save zone shows', !!named('Rimba drop zone'));
  check('...and there is no hover hint', !named('Rimba hint'));
  sh('xdotool mouseup 1'); await sleep(1200);
  // Saving without a drag.
  const n0 = boxCount();
  sh('xdotool key ctrl+d'); await sleep(1500);
  check('Ctrl+D saves the page without a drag', boxCount() === n0 + 1, `${n0} -> ${boxCount()}`);
  await bridge('cmd.open', { mode: 'new' }); await sleep(600);
  await bridge('cmd.action', { name: 'save' }); await sleep(1500);
  check('the command bar\'s save row saves the page', boxCount() === n0 + 2, `${boxCount()}`);
} catch (e) { check('run', false, String(e)); }
finally { if (h) await stopRimba(h); srv.close(); }
