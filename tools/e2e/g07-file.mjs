// G-07, desktop file: a GTK window offers a real file as text/uri-list (like a file manager);
// drag it into Rimba and onto the right-edge zone, then (phase 5) check it was copied into the Box
// (RIMBA_DATA is the profile the app runs on; phase1.sh sets it). Usage: node g07-file.mjs <outdir>
import { sh, sleep, move, shot, windowId, geometry, check, dbRows } from './lib.mjs';
import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { spawn } from 'node:child_process';

const out = process.argv[2] || '.';
const log = () => readFileSync(process.env.RIMBA_LOG || '/tmp/claude-1000/rimba.log', 'utf8');
mkdirSync('/tmp/claude-1000/dropme', { recursive: true });
writeFileSync('/tmp/claude-1000/dropme/notes.txt', 'a desktop file to throw\n');
const src = spawn('/usr/bin/python3', [new URL('./filesrc.py', import.meta.url).pathname, '/tmp/claude-1000/dropme/notes.txt'], {
  env: { ...process.env, GDK_BACKEND: 'x11', DISPLAY: process.env.E2E_DISPLAY || ':99' }, stdio: ['ignore', 'pipe', 'inherit'],
});
await sleep(2000);
const wid = windowId();
const g = geometry(wid);
const before = log().split('\n').filter((l) => l.includes('RECEIVED')).length;
move(130, 878); await sleep(300);
sh('xdotool mousedown 1'); await sleep(300);
for (const [x, y] of [[140, 860], [200, 800], [400, 600], [700, 450], [900, 450], [1100, 450], [1200, 450], [1260, 450], [1290, 450]]) { move(x, y); await sleep(120); }
await sleep(700);
const zone = await (async () => {
  const { cdp } = await import('./lib.mjs');
  return cdp('#dropzone', "document.querySelector('.drop').classList.contains('is-on')");
})();
check('desktop file: drop zone appears when the file enters the window', zone === true, String(zone));
shot(`${out}/g07-zone-file.png`);
sh('xdotool mouseup 1'); await sleep(1000);
const lines = log().split('\n');
const entered = lines.filter((l) => l.includes('page drag enter'));
const got = lines.filter((l) => l.includes('RECEIVED'));
check('desktop file: page saw the drag enter (DragHandler)', entered.length > 0, entered.slice(-1)[0] || '');
check('desktop file: dropped item is delivered', got.length > before, got.slice(-1)[0] || '');
if (process.env.RIMBA_DATA) {
  await sleep(1500);
  const rows = dbRows(process.env.RIMBA_DATA, "SELECT kind, title, file_name, file_size FROM box_items WHERE kind = 'file'");
  check('desktop file: saved into the Box with its name and size', rows.length === 1 && rows[0][1] === 'notes.txt' && rows[0][3] === 'a desktop file to throw\n'.length, JSON.stringify(rows));
  const copy = rows[0] && join(process.env.RIMBA_DATA, 'rimba/box', rows[0][2]);
  check('desktop file: a copy is in box/ with the same content', !!copy && existsSync(copy) && readFileSync(copy, 'utf8') === 'a desktop file to throw\n', copy ?? '');
}
src.kill();
