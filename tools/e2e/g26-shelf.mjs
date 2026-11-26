// Phase 5 (half A), G-07 and G-14 (landing): the Shelf in the sidebar.
//  - the last 6 saves, newest first, with the count and "Box N"; the title in Instrument Serif 26
//  - the toggle collapses it to the grip; hovering the grip peeks it, a click pins the peek; the
//    state is remembered after a restart
//  - clicking a card: links and pages open as a tab; pictures, quotes and files open the Box on that card
//    (half B), and "Box N" opens the Box
//  - the landing: a scale-in with a moss ring (the grip pulses when collapsed); reduced motion = fades
// Usage: node g26-shelf.mjs     (see run.sh; needs `just build`)
import { mkdtempSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, sh, geometry, click, move, check, startRimba, stopRimba, until, serve, bridge, sidebarTabs, mainWin, boxWin, dbRows, attach, makePng, logText, TMP, results } from './lib.mjs';

const PORT = 8161;
const data = mkdtempSync(join(TMP, 'rimba-g26-'));
const assets = mkdtempSync(join(TMP, 'rimba-g26-assets-'));
makePng(join(assets, 'pic.png'), '96x96', '#9fd8a1', '#2f7d4f');
const dataUrl = `data:image/png;base64,${readFileSync(join(assets, 'pic.png')).toString('base64')}`;
const srv = serve(PORT, {});
const tabUrl = (n) => `http://localhost:${PORT}/tab-page.html?name=${n}`;
const rows = () => dbRows(data, 'SELECT id, kind, title FROM box_items ORDER BY id DESC');
let sb;
const quit = async (h) => { await bridge('window.close'); const t0 = Date.now(); while (Date.now() - t0 < 20000 && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200); };
const shelfCards = () => sb.eval(`Array.from(document.querySelectorAll('.shelf__grid li:not(.is-empty) .mini')).map(m => ({ id: +m.dataset.id, kind: m.dataset.kind, label: m.getAttribute('aria-label') }))`);
const state = () => sb.eval(`(() => { const s = document.querySelector('.shelf'); const g = document.querySelector('.shelf__grid'); const h = document.querySelector('.shelf__handle'); return { collapsed: s.classList.contains('is-collapsed'), peek: s.classList.contains('is-peek'), vis: getComputedStyle(s).visibility, op: +getComputedStyle(s).opacity, handle: !!h, expanded: h?.getAttribute('aria-expanded'), count: document.querySelector('.shelf__count').textContent, empty: document.querySelectorAll('.shelf__grid li.is-empty').length, cols: getComputedStyle(g).gridTemplateColumns.split(' ').length }; })()`);
async function at(selector, nth = 0) {
  const r = await sb.eval(`(() => { const r = document.querySelectorAll(${JSON.stringify(selector)})[${nth}].getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; })()`);
  const g = geometry(mainWin());
  // The sidebar window is 8 px inside the tab window (phase 8: the floating panel).
  return { x: Math.round(g.x + 8 + r[0] + r[2] / 2), y: Math.round(g.y + 8 + r[1] + r[3] / 2) };
}
const clickAt = async (selector, nth = 0) => { const p = await at(selector, nth); await click(p.x, p.y); };
const hoverAt = async (selector) => { const p = await at(selector); move(p.x - 8, p.y - 4); await sleep(60); move(p.x, p.y); };
const away = async () => { const g = geometry(mainWin()); move(g.x + 700, g.y + 300); await sleep(60); move(g.x + 720, g.y + 310); };
const saveLink = async (n, title) => { await bridge('drop.item', { kind: 'link', data: tabUrl(n), title }); await until(() => rows().some((r) => r[2] === title), `row ${title}`); await sleep(250); };

let h, rc = 0;
try {
  h = startRimba({ data, args: [tabUrl('A')] });
  await until(async () => (await sidebarTabs()).length === 1, 'page A');
  await sleep(1500);
  // The Shelf shows two rows of three in a window 860 px tall or more (one row below that: g36).
  { const w = mainWin(); sh(`xdotool windowmove ${w} 0 0 windowsize ${w} 1440 900`); await sleep(900); }
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
  sb = await attach('#sidebar');

  // ===== empty =====
  let s = await state();
  check('G-07 with nothing saved the Shelf shows three empty outlines and a count of 0', s.empty === 3 && s.count === '0' && (await shelfCards()).length === 0, JSON.stringify(s));
  const font = await sb.eval(`(() => { const c = getComputedStyle(document.querySelector('.shelf__h')); return [c.fontFamily, c.fontSize]; })()`);
  check('G-17 the Shelf title is Instrument Serif 26', /Instrument Serif/.test(font[0]) && font[1] === '26px', font.join(' / '));

  // ===== eight saves: the Shelf keeps the last six =====
  await saveLink('L1', 'First link');
  await saveLink('L2', 'Second link');
  await bridge('drop.item', { kind: 'image', data: dataUrl, title: 'A picture' }); await until(() => rows().some((r) => r[2] === 'A picture'), 'picture'); await sleep(300);
  await bridge('drop.item', { kind: 'text', data: 'Quiet things are kept.' }); await until(() => rows().some((r) => r[1] === 'quote'), 'quote'); await sleep(300);
  await bridge('cmd.action', { name: 'save' }); await until(() => rows().some((r) => r[1] === 'page'), 'page'); await sleep(1200);
  await saveLink('L3', 'Third link');
  await saveLink('L4', 'Fourth link');
  await saveLink('L5', 'Fifth link');
  const db = rows();
  const cards = await shelfCards();
  check('G-07 the Shelf shows the last 6 saves, newest first', cards.length === 6 && JSON.stringify(cards.map((c) => c.id)) === JSON.stringify(db.slice(0, 6).map((r) => r[0])), `${cards.map((c) => c.id)} vs ${db.slice(0, 6).map((r) => r[0])}`);
  s = await state();
  check('G-07 "Box N" shows the total (8), three cards across, no empty outlines', s.count === String(db.length) && db.length === 8 && s.cols === 3 && s.empty === 0, JSON.stringify(s));
  check('G-07 the cards say what they are (labels carry the kind and title)', cards[0].label.replace(/^Just saved\. /, '').startsWith('Link: Fifth link') && cards.some((c) => c.kind === 'quote' && c.label.startsWith('Quote: Quiet things are kept.')) && cards.some((c) => c.kind === 'image' && c.label.startsWith('Picture: A picture')), JSON.stringify(cards.map((c) => c.label)));

  // ===== open items =====
  const tabs0 = (await sidebarTabs()).length;
  await clickAt('.shelf__grid li:not(.is-empty) .mini', 0); // Fifth link
  await until(async () => (await sidebarTabs()).length === tabs0 + 1, 'a tab for the link', 6000);
  check('G-07 a click on a link card opens it in a new tab', (await sidebarTabs()).some((t) => t.title === 'Tab L5'), JSON.stringify((await sidebarTabs()).map((t) => t.title)));
  const pageIdx = cards.findIndex((c) => c.kind === 'page');
  await clickAt('.shelf__grid li:not(.is-empty) .mini', pageIdx);
  await until(async () => (await sidebarTabs()).length === tabs0 + 2, 'a tab for the page', 6000);
  await sleep(2000); // its window is shown (a tab shown after this would close the Box)
  check('G-07 a click on a page card opens its address in a new tab', (await sidebarTabs()).filter((t) => t.title === 'Tab A').length === 2, JSON.stringify((await sidebarTabs()).map((t) => t.title)));
  for (const kind of ['image', 'quote']) {
    const i = cards.findIndex((c) => c.kind === kind);
    await clickAt('.shelf__grid li:not(.is-empty) .mini', i);
    await until(() => boxWin(), `the Box for a ${kind}`, 5000); await sleep(900);
    const box = await attach('#box');
    const got = await box.eval(`document.activeElement?.dataset?.id ?? null`);
    box.close();
    check(`G-07 a click on a ${kind} card opens the Box focused on that card`, got === String(cards[i].id), `focused ${got}, wanted ${cards[i].id}`);
    sh('xdotool key Escape'); await until(() => !boxWin(), 'the Box to close', 5000); await sleep(500);
  }
  check('G-07 no tab was opened for them', (await sidebarTabs()).length === tabs0 + 2);
  await clickAt('.shelf__box');
  await until(() => boxWin(), 'the Box from "Box N"', 5000); await sleep(500);
  check('G-07 "Box N" opens the Box', !!boxWin());
  sh('xdotool key Escape'); await until(() => !boxWin(), 'the Box to close', 5000); await sleep(500);

  // ===== landing (G-14; phase 8: the concept's marks, a moss ring and a check dot for 6 s) =====
  const watch = `window.__log = []; window.__watch = () => { const t0 = performance.now(); (function f() { const el = document.querySelector('.mini.is-landing'); window.__log.push([Math.round(performance.now() - t0), !!el, !!document.querySelector('.mini__dot'), !!document.querySelector('.shelf__count.is-bumped')]); if (performance.now() - t0 < 7200) setTimeout(f, 100); })(); }; 1`;
  await sb.eval(watch);
  await sb.eval('window.__watch()');
  await saveLink('L6', 'Sixth link');
  await sleep(7400);
  let log = await sb.eval('window.__log');
  const lit = log.filter((x) => x[1] && x[2] && x[3]);
  check('G-14 the new card lights up: a moss ring, a check dot, and the Box count lit', lit.length > 10, `${lit.length} of ${log.length} samples`);
  check('G-14 ...for about 6 s and then it is a plain card again', lit.length > 0 && lit.at(-1)[0] >= 5000 && lit.at(-1)[0] <= 6900 && (await sb.eval(`document.querySelector('.mini.is-landing')`)) === null, `last lit at ${lit.at(-1)?.[0]} ms`);
  await sb.emulate([{ name: 'prefers-reduced-motion', value: 'reduce' }]);
  await sb.eval(watch); await sb.eval('window.__watch()');
  await saveLink('L7', 'Seventh link');
  await sleep(2000);
  log = await sb.eval('window.__log');
  check('G-14 with reduced motion the marks still show (no flight, no pulse)', log.some((x) => x[1] && x[2]), `${log.length} samples`);
  await sb.emulate([]);
  await sleep(5500);

  // ===== collapse, peek, pin =====
  await clickAt('.shelf__toggle'); await sleep(500);
  s = await state();
  check('G-07 the toggle collapses the Shelf to the grip', s.collapsed && s.handle && s.vis === 'hidden', JSON.stringify(s));
  check('G-07 the collapsed state is stored', dbRows(data, "SELECT value FROM ui_state WHERE key='shelf_collapsed'")[0]?.[0] === '1');
  await away(); await sleep(500);
  await hoverAt('.shelf__handle'); await sleep(700);
  s = await state();
  check('G-07 hovering the grip pulls the Shelf up as a peek', s.peek && s.vis === 'visible' && s.op > 0.95, JSON.stringify(s));
  await away(); await sleep(900);
  s = await state();
  check('G-07 moving away puts the peek back', !s.peek && s.vis === 'hidden', JSON.stringify(s));
  await hoverAt('.shelf__handle'); await sleep(500);
  await clickAt('.shelf__handle'); await sleep(300);
  await away(); await sleep(1200);
  s = await state();
  check('G-07 a click on the grip opens the Shelf again (the concept), and that is stored', !s.collapsed && !s.handle && dbRows(data, "SELECT value FROM ui_state WHERE key='shelf_collapsed'")[0]?.[0] === '0', JSON.stringify(s));
  await sb.eval(`document.querySelector('.shelf__toggle').click()`); await sleep(700); await away(); await sleep(900);
  s = await state();
  // pulse of the grip when something lands while collapsed (G-14)
  await sb.eval(`window.__g = []; window.__gw = () => { const t0 = performance.now(); (function f() { const g = document.querySelector('.shelf__handle .grip'); if (g) window.__g.push([Math.round(performance.now() - t0), getComputedStyle(g).transform, +getComputedStyle(g, '::after').opacity, getComputedStyle(g).animationName]); if (performance.now() - t0 < 1400) requestAnimationFrame(f); })(); }; 1`);
  await sb.eval('window.__gw()');
  await saveLink('L8', 'Eighth link'); await sleep(1500);
  let g1 = await sb.eval('window.__g');
  check('G-14 collapsed, the grip pulses instead (it stretches and a moss glow rises)', g1.some((x) => x[1] !== 'none') && g1.some((x) => x[2] > 0.5), `${g1.length} samples ${JSON.stringify(g1.find((x) => x[1] !== 'none'))}`);
  await sb.emulate([{ name: 'prefers-reduced-motion', value: 'reduce' }]);
  await sb.eval(`window.__g = []; 1`); await sb.eval('window.__gw()');
  await saveLink('L9', 'Ninth link'); await sleep(1500);
  g1 = await sb.eval('window.__g');
  check('G-14 with reduced motion the grip does not stretch, the glow only fades', g1.length > 3 && g1.every((x) => x[1] === 'none' || x[3] === 'none') && g1.some((x) => x[2] > 0.5), `${g1.length} samples`);
  await sb.emulate([]);

  // ===== remembered after a restart =====
  sb.close();
  await quit(h);
  h = startRimba({ data, log: join(data, 'run2.log') });
  await until(async () => (await sidebarTabs()).length >= 1, 'restored', 20000);
  await sleep(2000);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
  sb = await attach('#sidebar');
  s = await state();
  check('G-07 after a restart the Shelf is still collapsed', s.collapsed && s.handle, JSON.stringify(s));
  const cards2 = await shelfCards();
  check('G-07 ...and still shows the last 6 saves, newest first', cards2.length === 6 && JSON.stringify(cards2.map((c) => c.id)) === JSON.stringify(rows().slice(0, 6).map((r) => r[0])), `${cards2.map((c) => c.id)}`);
  await hoverAt('.shelf__handle'); await sleep(600);
  await clickAt('.shelf__handle'); await sleep(500);
  s = await state();
  check('G-07 opening it from the peek expands it again, and that is stored', !s.collapsed && !s.handle && dbRows(data, "SELECT value FROM ui_state WHERE key='shelf_collapsed'")[0]?.[0] === '0', JSON.stringify(s));
  sb.close();
  quit(h).catch(() => {});
  await sleep(100);
} catch (e) {
  console.log(`FAIL setup — ${e.stack || e}`);
  rc = 1;
} finally {
  if (h) await stopRimba(h);
  srv.close();
}
process.exit(rc || results.some((r) => !r.ok) ? 1 : 0);
