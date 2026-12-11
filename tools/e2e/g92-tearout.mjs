// Tear-out (kaizen run 2026-12-11-tab-tearout-split, G-18): a tab dragged from the sidebar and let
// go outside every Rimba window opens alone in a new window where it was let go; let go on another
// Rimba window it moves there; the last tab leaving a window closes it; a split pane's tab can be
// torn out too; the Save zone still wins at the right edge. Real xdotool drags.
// Usage: toolbox run -c rimba-dev env E2E_DISPLAY=:94 E2E_SIZE=1440x900 OUT=<dir> tools/e2e/run.sh g92-tearout.mjs
import { mkdtempSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, geometry, bridge, named, treeOf, dbRows, hoverEdge, move, TMP, ROOT } from './lib.mjs';

const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/g92');
mkdirSync(OUT, { recursive: true });
const srv = serve(8192);
const data = mkdtempSync(join(TMP, 'rimba-g92-'));
const COL = { a: 'd04040', b: '40a040', c: '4060d0', d: 'd0b040' };
const page = (n) => `http://localhost:8192/split-page.html?name=${n}&c=${COL[n]}`;
const names = async () => (await sidebarTabs()).map((t) => /split (\w)/.exec(t.title)?.[1] || t.title).join('');
const OVERLAY = /^Rimba (command bar|sidebar|drop zone|toast|hint|Box|Settings|flyer|menu|split .*|card corner|window corner|active pane)$/;
function mainWins() {
  const out = [];
  for (const id of sh('xdotool search --onlyvisible --name . 2>/dev/null || true').split('\n').filter(Boolean)) {
    if (OVERLAY.test(sh(`xdotool getwindowname ${id} 2>/dev/null || true`))) continue;
    const g = geometry(id);
    if (g.w > 400 && g.h > 300 && treeOf(id).viewable && /rimba/i.test(sh(`xprop -id ${id} WM_CLASS 2>/dev/null || true`))) out.push(+id);
  }
  return [...new Set(out)].sort((a, b) => a - b);
}
const activate = async (id) => { sh(`xdotool windowactivate --sync ${id} 2>/dev/null || xdotool windowactivate ${id}`); await sleep(600); };
const waitList = (s, ms = 4000) => until(async () => (await names()) === s, `list ${s}`, ms).catch(() => {});
const boxCount = () => dbRows(data, 'SELECT COUNT(*) FROM box_items')[0][0];

/** Drag tab `name`'s row out of the sidebar of window `win` to screen x, y and let go. */
async function dragOut(win, name, x, y, shotName) {
  const g = geometry(win);
  await hoverEdge(win, 300); await sleep(700);
  const t = (await sidebarTabs()).find((r) => new RegExp(`split ${name}`).test(r.title));
  const r = await cdp('#sidebar', `(() => { const r = document.querySelector('.tabs [data-tab="${t.id}"]').getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
  const sx = g.x + r[0], sy = g.y + r[1];
  move(sx, sy); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 6; i++) { move(sx + i * 4, sy + i * 3); await sleep(35); }
  for (let i = 1; i <= 18; i++) { move(sx + 24 + (x - sx - 24) * i / 18, sy + 18 + (y - sy - 18) * i / 18); await sleep(40); }
  move(x + 1, y); await sleep(150); move(x, y); await sleep(400);
  const note = await cdp('#flyer', "document.querySelector('.note')?.textContent || ''").catch(() => '');
  const fl = named('Rimba flyer'); const fg = fl ? geometry(fl) : null;
  if (shotName) sh(`magick import -window root ${join(OUT, shotName)}`);
  sh('xdotool mouseup 1'); await sleep(2200);
  return { note, fg };
}

let h = startRimba({ data, args: [page('a')] });
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'first page');
  for (const n of ['b', 'c', 'd']) { await bridge('tab.open', { url: page(n) }); await sleep(900); }
  await waitList('abcd', 8000);
  const [w0] = mainWins();
  sh(`xdotool windowmove ${w0} 20 20 windowsize ${w0} 860 700`); await sleep(900);

  // ---- tear b out to the empty right side of the screen
  const before = boxCount();
  const out1 = await dragOut(w0, 'b', 1180, 420, 'tearout-dragging.png');
  check('G-18 outside the window the chip says "New window"', out1.note === 'New window', JSON.stringify(out1.note));
  check('G-18 the chip follows the pointer outside the window', !!out1.fg && out1.fg.x > 880, JSON.stringify(out1.fg));
  let wins = mainWins();
  const w1 = wins.find((w) => w !== w0);
  check('G-18 let go outside: a new window opens', wins.length === 2 && !!w1, JSON.stringify(wins));
  const g1 = w1 ? geometry(w1) : null;
  check('G-18 the new window is where the tab was let go (the point is inside it)', !!g1 && 1180 >= g1.x && 1180 <= g1.x + g1.w && 420 >= g1.y && 420 <= g1.y + g1.h, JSON.stringify(g1));
  if (w1) { await activate(w1); await waitList('b'); }
  check('G-18 the new window has only b', (await names()) === 'b', await names());
  check('G-18 nothing was saved to the Box', boxCount() === before);
  await activate(w0); await waitList('acd');
  check('G-18 the first window keeps a, c, d', (await names()) === 'acd', await names());
  sh(`magick import -window root ${join(OUT, 'tearout-two-windows.png')}`);

  // ---- drag c onto the other window: it moves there
  const gw1 = geometry(w1);
  await dragOut(w0, 'c', gw1.x + gw1.w / 2, gw1.y + gw1.h / 2);
  wins = mainWins();
  check('G-18 let go on the other window: no new window', wins.length === 2, JSON.stringify(wins));
  await activate(w1); await waitList('bc');
  check('G-18 c moved into the other window (b, c)', (await names()) === 'bc', await names());
  await activate(w0); await waitList('ad');

  // ---- a split pane's tab torn out
  await activate(w0); await waitList('ad');
  const g0 = geometry(w0);
  const aId = (await sidebarTabs()).find((t) => /split a/.test(t.title)).id;
  await bridge('tab.activate', { id: String(aId) }); await sleep(900);
  await dragOut(w0, 'd', g0.x + g0.w - 190, g0.y + g0.h * 0.3);
  const split = await cdp('#sidebar', `document.querySelectorAll('.tabs .combo [data-tab]').length`);
  check('a and d split in the first window', split === 2, String(split));
  await dragOut(w0, 'd', 1250, 110); // outside both windows (the second covers the lower right)
  wins = mainWins();
  check('G-18 a split pane\'s tab tears out to a third window', wins.length === 3, JSON.stringify(wins));
  await activate(w0); await waitList('a');
  check('G-18 the split is gone in the first window, a is left', (await names()) === 'a' && (await cdp('#sidebar', `document.querySelectorAll('.tabs .combo [data-tab]').length`)) === 0, await names());

  // ---- the last tab leaving a window closes it
  const w2 = mainWins().find((w) => w !== w0 && w !== w1);
  await activate(w0); await waitList('a');
  const gw2 = geometry(w2);
  await dragOut(w0, 'a', gw2.x + gw2.w / 2, gw2.y + gw2.h / 2);
  wins = mainWins();
  check('G-18 the first window\'s last tab moved out: that window closes', wins.length === 2 && !wins.includes(w0), JSON.stringify(wins));
  await activate(w2); await waitList('da');
  check('G-18 a joined d\'s window', (await names()) === 'da', await names());
  check('G-18 Rimba is still running with all four pages', (await webPages()).length === 4);

  // ---- the Save zone still wins at the right edge
  const gz = geometry(w2);
  const n0 = boxCount();
  await dragOut(w2, 'a', gz.x + gz.w - 60, gz.y + gz.h / 2);
  check('G-18 a tab let go on the Save zone is saved, not torn out', boxCount() === n0 + 1 && mainWins().length === 2, `${n0} -> ${boxCount()}, ${mainWins().length} windows`);
} catch (e) { console.log('FAIL script error —', e.message, e.stack?.split('\n')[1]); } finally { await stopRimba(h); srv.close(); }
