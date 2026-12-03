// G-06 (see-through panels, run 2): a desktop file dragged in from another application (a GTK
// window offering text/uri-list, as a file manager does) reaches the drop zone panel by XDND and
// is saved in the Box with its name and size.
// Usage: node g51-xdnd.mjs     (see run.sh)
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { spawn } from 'node:child_process';
import { sleep, sh, move, check, startRimba, stopRimba, until, serve, sidebarTabs, dbRows, logText, ROOT, TMP, DISPLAY, mainWin, geometry, cdp, targets } from './lib.mjs';

const srv = serve(8172, { '/p.html': (q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end('<title>P</title><body>page'); } });
const data = mkdtempSync(join(TMP, 'rimba-g51-'));
const dir = join(TMP, 'dropme'); mkdirSync(dir, { recursive: true });
const file = join(dir, 'notes.txt'); writeFileSync(file, 'a desktop file to throw\n');
let h, src;
try {
  h = startRimba({ data, args: ['http://localhost:8172/p.html'], env: { RIMBA_DEBUG_DND: '1' } });
  await until(async () => (await sidebarTabs()).length === 1, 'the page');
  src = spawn('/usr/bin/python3', [join(ROOT, 'tools/e2e/filesrc.py'), file], { env: { ...process.env, GDK_BACKEND: 'x11', DISPLAY }, stdio: ['ignore', 'pipe', 'inherit'] });
  let srcOut = ''; src.stdout.on('data', (d) => (srcOut += d));
  await sleep(2500);
  const g = geometry(mainWin());
  move(130, 878); await sleep(300);
  sh('xdotool mousedown 1'); await sleep(300);
  for (const [x, y] of [[140, 860], [200, 800], [400, 600], [700, 450], [900, 450], [1100, 450], [1200, 450], [g.x + g.w - 68, g.y + Math.round(g.h / 2)]]) { move(x, y); await sleep(150); }
  await sleep(700);
  const on = await cdp('#dropzone', "document.querySelector('.drop').classList.contains('is-on')");
  check('the drop zone shows when a file enters the window', on === true, String(on));
  // G-18 (moved here from g18, run 2026-12-03-lighter-faster: the zone is made at the first drag):
  // the drop zone loads only rimba:// and data: resources.
  {
    const t = (await targets()).find((x) => x.url.includes('#dropzone'));
    const ws = new globalThis.WebSocket(t.webSocketDebuggerUrl);
    await new Promise((r) => (ws.onopen = r));
    const tree = await new Promise((r) => { ws.onmessage = (e) => { const d = JSON.parse(e.data); if (d.id === 1) r(d.result); }; ws.send(JSON.stringify({ id: 1, method: 'Page.getResourceTree' })); });
    ws.close();
    const urls = [tree.frameTree.frame.url, ...tree.frameTree.resources.map((x) => x.url)];
    const bad = urls.filter((u) => !u.startsWith('rimba://') && !u.startsWith('data:'));
    check(`G-18 the dropzone overlay loaded ${urls.length} resources, all from rimba:// or data:`, urls.length > 0 && bad.length === 0, bad.join(', '));
  }
  sh('xdotool mouseup 1'); await sleep(1500);
  console.log('source said:', srcOut.replace(/\n/g, ' '));
  const log = logText(h);
  check('XDND: the zone got the drag (Enter and Drop)', /\[xdnd\] enter zone/.test(log) && /\[xdnd\] drop zone/.test(log), (log.match(/\[xdnd\] (enter|drop).*/g) || []).join(' | ').slice(0, 200));
  check('the file was delivered to the zone', /RECEIVED kind=file/.test(log), (log.match(/RECEIVED.*/g) || []).pop() || '');
  await sleep(1500);
  const rows = dbRows(data, "SELECT kind, title, file_size FROM box_items WHERE kind = 'file'");
  check('saved into the Box with its name and size', rows.length === 1 && rows[0][1] === 'notes.txt' && +rows[0][2] === 'a desktop file to throw\n'.length, JSON.stringify(rows));
} catch (e) { check('run', false, String(e)); }
finally { src?.kill(); if (h) await stopRimba(h); srv.close(); }
