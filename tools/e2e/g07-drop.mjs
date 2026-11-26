// G-07: drag an image, a link and selected text from the page onto the right-edge zone, and
// (phase 5) check each was really saved into the Box: a row in the database and, for the picture,
// its stored file. RIMBA_DATA is the profile the app runs on (phase1.sh sets it).
// Usage: node g07-drop.mjs <outdir>   (the app must show http://localhost:8123/drag.html)
import { sh, sleep, cdp, windowId, geometry, move, shot, check, dbRows } from './lib.mjs';
import { readFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';

const out = process.argv[2] || '.';
const wid = windowId();
const g = geometry(wid);
const log = () => readFileSync(process.env.RIMBA_LOG || '/tmp/claude-1000/rimba.log', 'utf8');
const rect = async (sel) =>
  cdp('drag.html', `(() => { const r = document.querySelector('${sel}').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
const zoneOn = () => cdp('#dropzone', "document.querySelector('.drop').classList.contains('is-on')");

async function dragTo(from, label, snap) {
  const before = log().split('\n').filter((l) => l.includes('RECEIVED')).length;
  move(g.x + from[0], g.y + from[1]); await sleep(250);
  sh('xdotool mousedown 1'); await sleep(200);
  for (let i = 1; i <= 8; i++) { move(g.x + from[0] + i * 12, g.y + from[1] + i * 3); await sleep(40); }
  await sleep(500);
  const shown = await zoneOn();
  check(`${label}: drop zone appears when the drag starts`, shown === true, String(shown));
  const target = [g.x + 1232 - 20, g.y + 400];
  for (const t of [0.25, 0.5, 0.75, 1]) {
    move(g.x + from[0] + 100 + (target[0] - g.x - from[0] - 100) * t, g.y + from[1] + 24 + (target[1] - g.y - from[1] - 24) * t);
    await sleep(60);
  }
  await sleep(500);
  if (snap) shot(`${out}/${snap}`);
  sh('xdotool mouseup 1'); await sleep(800);
  const lines = log().split('\n').filter((l) => l.includes('RECEIVED'));
  const got = lines.length > before ? lines[lines.length - 1] : '';
  check(`${label}: dropped item is delivered`, got.includes('RECEIVED'), got);
  await sleep(500);
  return got;
}

const data = process.env.RIMBA_DATA;
const items = () => (data ? dbRows(data, 'SELECT kind, title, url, text, source_host, image FROM box_items ORDER BY id') : []);
const img = await rect('#pic');
const lnk = await rect('#lnk');
await dragTo(img, 'image', 'g07-zone-image.png');
await dragTo(lnk, 'link', 'g07-zone-link.png');

// select the paragraph text with a triple-click, then drag the selection
const txt = await rect('#txt');
move(g.x + txt[0], g.y + txt[1]); await sleep(200);
sh('xdotool click --repeat 3 --delay 80 1'); await sleep(400);
await dragTo(txt, 'selected text', 'g07-zone-text.png');

if (data) {
  await sleep(1500);
  const rows = items();
  const pic = rows.find((r) => r[0] === 'image');
  check('the dropped picture is saved into the Box (a row, titled with its alt text)', !!pic && pic[1] === 'sample', JSON.stringify(pic));
  check('...with its picture stored in box/', !!pic && pic[5] !== '' && existsSync(join(data, 'rimba/box', pic[5])), pic?.[5] ?? '');
  const lnk = rows.find((r) => r[0] === 'link');
  check('the dropped link is saved with its text as the title', !!lnk && lnk[1] === 'A link to example.com' && lnk[2] === 'https://example.com/some/page', JSON.stringify(lnk));
  const quote = rows.find((r) => r[0] === 'quote');
  check('the dropped text is saved as a quote with the source host', !!quote && quote[3] === 'Moss grows where the light is soft.' && quote[4] === 'localhost', JSON.stringify(quote));
  check('nothing else was saved', rows.length === 3, `${rows.length} rows`);
}
