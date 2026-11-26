// Screenshots for the report (G-17), light and dark, at 1280x800 (the tab window as it opens) and
// 1440x900 (maximised on the 1440x900 virtual display):
//  - the Shelf open, collapsed (the grip) and peeking, and the Save hint beside a hovered picture
//  - the Box with every card type and a collection, the Move picker, the empty Box
//  - the command bar with the Box group
// The colour scheme is emulated on the overlay views through DevTools (Xvfb has no desktop
// setting). Display 1440x900 (see run.sh).
// Usage: OUT=<dir> node shots-box.mjs
import { mkdtempSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { sleep, cdp, sh, geometry, click, move, check, startRimba, stopRimba, until, serve, bridge, sidebarTabs, mainWin, named, boxWin, dbRows, seedRows, storeCopy, attach, makePng, shot, screenOfEl, TMP, results } from './lib.mjs';

const out = process.env.OUT || '.';
const PORT = 8162;
const assets = mkdtempSync(join(TMP, 'rimba-shots-box-assets-'));
makePng(join(assets, 'pic.png'), '320x200', '#9fd8a1', '#2f7d4f');
makePng(join(assets, 'og.png'), '240x126', '#e8c26a', '#b0612f');
const seedPics = [['#8fb6e8', '#2b4f8a', '200x280', 'Sketch of a reading chair'], ['#f0b58a', '#a8452a', '280x200', 'Terracotta roofs'], ['#cfe3a3', '#4d7a2b', '240x240', 'Fern, close up'], ['#e8c8ef', '#7a3a8f', '300x200', 'Lilac in the rain']];
seedPics.forEach(([a, b, size], i) => makePng(join(assets, `seed${i}.png`), size, a, b));
const png = (file) => (req, res) => { res.writeHead(200, { 'content-type': 'image/png' }); res.end(readFileSync(join(assets, file))); };
const srv = serve(PORT, { '/pic.png': png('pic.png'), '/og.png': png('og.png') });
const pageUrl = `http://localhost:${PORT}/box-page.html`;
const SIZES = [['1280x800', false], ['1440x900', true]];
let data, h, sb;
const rows = () => dbRows(data, 'SELECT id, kind, title FROM box_items ORDER BY id');
const sessions = {};
const MODULES = ['#sidebar', '#hint', '#toast', '#box', '#cmdbar'];
async function scheme(sc) {
  for (const m of MODULES) await sessions[m].emulate([{ name: 'prefers-color-scheme', value: sc }]);
  await sleep(600);
}
const win = () => geometry(mainWin());
const crop = async (name) => {
  const g = win(), tmp = join(assets, 'full.png');
  shot(tmp);
  execFileSync('magick', [tmp, '-crop', `${g.w}x${g.h}+${g.x}+${g.y}`, '+repage', join(out, name)]);
  console.log(`   shot ${name} (${g.w}x${g.h})`);
};
const at = async (s, selector) => screenOfEl(s, mainWin(), selector);
const clickAt = async (s, sel) => { const p = await at(s, sel); await click(p.x, p.y); };
const hoverAt = async (s, sel) => { const p = await at(s, sel); move(p.x - 8, p.y - 4); await sleep(60); move(p.x, p.y); };
// The pointer rests in the empty strip above the Box's header, over no card.
const awayTop = async () => { const g = win(); move(g.x + g.w / 2 + 100, g.y + 4); await sleep(60); move(g.x + g.w / 2 + 120, g.y + 8); };
const away = async () => { const g = win(); move(g.x + g.w - 200, g.y + g.h - 150); await sleep(60); move(g.x + g.w - 180, g.y + g.h - 140); };
const state = () => sb.eval(`(() => { const s = document.querySelector('.shelf'); return { collapsed: s.classList.contains('is-collapsed'), peek: s.classList.contains('is-peek') }; })()`);
const quit = async () => { await bridge('window.close'); const t0 = Date.now(); while (Date.now() - t0 < 20000 && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200); };
async function start(args) {
  data = mkdtempSync(join(TMP, 'rimba-shots-box-'));
  h = startRimba({ data, args });
  await until(async () => (await sidebarTabs()).length === 1, 'page');
  await sleep(1500);
}
async function attachAll() {
  for (const m of MODULES) sessions[m] = await attach(m);
  sb = sessions['#sidebar'];
}
async function detachAll() {
  for (const s of Object.values(sessions)) try { s.close(); } catch {}
  for (const k of Object.keys(sessions)) delete sessions[k];
}
async function openBox() { if (!boxWin()) { await bridge('box.show'); await until(() => boxWin(), 'the Box', 5000); } await sleep(1100); }
async function leaveBox() { if (boxWin()) { await bridge('box.close', { back: '1' }); await until(() => !boxWin(), 'the Box to close', 5000); } await sleep(500); }
async function maximise() {
  await bridge('window.max');
  await sleep(2500);
  await bridge('toast.hide');
}

async function emptyRun() {
  await start([pageUrl]);
  await attachAll();
  for (const [size, max] of SIZES) {
    if (max) await maximise();
    for (const sc of ['light', 'dark']) {
      await scheme(sc);
      await openBox(); await sessions['#box'].eval('document.querySelector(".boxpage").scrollTop = 0'); await sleep(500);
      await awayTop(); await sleep(300);
      await crop(`box-empty-${size}-${sc}.png`);
      await leaveBox();
    }
  }
  await detachAll();
  await quit();
}

async function seededRun() {
  await start([`http://localhost:${PORT}/demo.html?t=${encodeURIComponent('Field notes on tabs')}&c=3b6ea5`]);
  for (const [t, c] of [['Forest rain, 3 hours', '2f7d4f'], ['Tab shortcuts cheat sheet', 'b0612f']]) { await bridge('tab.open', { url: `http://localhost:${PORT}/demo.html?t=${encodeURIComponent(t)}&c=${c}` }); await sleep(1400); }
  await bridge('tab.open', { url: pageUrl }); await sleep(1800);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
  await bridge('fav.add'); await sleep(900);
  await attachAll();

  // seed: oldest first, so the Shelf's six are a mix
  const dataUrl = (i) => `data:image/png;base64,${readFileSync(join(assets, `seed${i}.png`)).toString('base64')}`;
  const save = async (params) => { const n = rows().length; await bridge('drop.item', params); await until(() => rows().length === n + 1, 'a save', 8000); await sleep(350); };
  await save({ kind: 'link', data: 'https://example.com/old', title: 'An older link' });
  await save({ kind: 'image', data: dataUrl(0), title: seedPics[0][3] });
  await save({ kind: 'link', data: 'https://example.com/forest', title: 'Forest rain, 3 hours' });
  await save({ kind: 'image', data: dataUrl(1), title: seedPics[1][3] });
  await save({ kind: 'text', data: 'The best interface is the one you forget you are using.' });
  await save({ kind: 'image', data: dataUrl(2), title: seedPics[2][3] });
  await save({ kind: 'image', data: dataUrl(3), title: seedPics[3][3] });
  await save({ kind: 'text', data: 'Quiet things are kept.' });
  await bridge('cmd.action', { name: 'save' }); await until(() => rows().some((r) => r[1] === 'page'), 'the page', 8000); await sleep(1500);
  const fname = storeCopy(data, join(assets, 'seed0.png'), '5a4b3c2d1e0f9a8b7c6d5e4f.pdf');
  seedRows(data, [['file', 'Quarterly_planning_notes_2026.pdf', '', '', '', '', fname, 2400000, null, Date.now() - 500]]);
  await bridge('box.newcol', { name: 'Reading' }); await sleep(700);
  await bridge('box.newcol', { name: 'Ideas' }); await sleep(700);
  const ids = rows();
  const idOf = (title) => ids.find((r) => r[2] === title)[0];
  for (const t of ['Forest rain, 3 hours', seedPics[2][3]]) await bridge('box.move', { id: String(idOf(t)), to: '1' });
  await bridge('box.move', { id: String(idOf(seedPics[3][3])), to: '2' });
  await sleep(800);
  await bridge('toast.hide'); await sleep(2200); // the landing has played; the toast is gone

  for (const [size, max] of SIZES) {
    if (max) await maximise();
    for (const sc of ['light', 'dark']) {
      await scheme(sc);
      // the Shelf: open, collapsed, peeking
      await away(); await sleep(500);
      await crop(`box-shelf-open-${size}-${sc}.png`);
      await clickAt(sb, '.shelf__toggle'); await sleep(700);
      await away(); await sleep(700);
      await crop(`box-shelf-collapsed-${size}-${sc}.png`);
      await hoverAt(sb, '.shelf__handle'); await sleep(450); // before the native tooltip shows
      await crop(`box-shelf-peek-${size}-${sc}.png`);
      await away(); await sleep(800);
      await hoverAt(sb, '.shelf__handle'); await sleep(500);
      await clickAt(sb, '.shelf__handle'); await sleep(300); // pin, then open again from the peek
      await clickAt(sb, '.shelf__toggle'); await sleep(700);
      await away(); await sleep(500);
      check(`the Shelf is open again for the next scene (${size} ${sc})`, !(await state()).collapsed);
      // the hint, beside the picture
      const g = win();
      const r = await cdp('box-page.html', `(() => { const r = document.querySelector('#pic').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
      move(g.x + g.w - 300, g.y + g.h - 150); await sleep(300);
      const push = await cdp('#sidebar', `document.querySelector('.side').getBoundingClientRect().width`) + 24;
      for (const [dx, dy] of [[-120, -40], [-60, -10], [0, 0]]) { move(g.x + push + r[0] + dx, g.y + r[1] + dy); await sleep(80); }
      await until(() => named('Rimba hint'), 'the hint', 4000); await sleep(700);
      await crop(`box-hint-${size}-${sc}.png`);
      move(g.x + g.w - 300, g.y + g.h - 150); await sleep(1000);

      // the Box with every card type, and the Move picker
      await openBox();
      const bx = sessions['#box'];
      await bx.eval('document.querySelector(".boxpage").scrollTop = 0');
      await awayTop(); await sleep(400);
      await crop(`box-page-${size}-${sc}.png`);
      const target = await bx.eval(`document.querySelector('.card--link')?.dataset.id`);
      await bx.eval(`document.querySelector('.card[data-id="${target}"]').focus()`);
      sh('xdotool key m'); await sleep(700);
      await crop(`box-picker-${size}-${sc}.png`);
      sh('xdotool key Escape'); await sleep(400);
      await leaveBox();

      // the command bar with the Box group (empty bar, then a search)
      move(g.x + g.w - 300, g.y + g.h - 150); await click(g.x + g.w - 300, g.y + g.h - 150); await sleep(300);
      sh('xdotool key ctrl+t'); await until(() => named('Rimba command bar'), 'the bar', 5000); await sleep(900);
      await crop(`box-cmdbar-${size}-${sc}.png`);
      sh('xdotool type --delay 80 fern'); await sleep(900);
      await crop(`box-cmdbar-typed-${size}-${sc}.png`);
      sh('xdotool key Escape'); await sleep(500);
    }
  }
  await detachAll();
  await quit();
}

let rc = 0;
try {
  await emptyRun();
  await seededRun();
} catch (e) {
  console.log(`FAIL setup — ${e.stack || e}`);
  rc = 1;
} finally {
  await detachAll();
  if (h) await stopRimba(h);
  srv.close();
}
process.exit(rc || results.some((r) => !r.ok) ? 1 : 0);
