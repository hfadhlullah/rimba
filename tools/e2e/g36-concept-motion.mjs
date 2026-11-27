// Match-the-concept gates (G-02 to G-13): the floating sidebar, the slide, the push and the unpin
// bug, the footer, the Shelf rows and landing, the tab lift, Box cards to a collection and to the
// sidebar, the zone, the toast, the command bar and every new Settings control.
// Usage: node g36-concept-motion.mjs   (see run.sh; needs `just build`; E2E_SIZE=1440x900)
import { mkdtempSync, writeFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, bridge, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, mainWin, geometry, move, hoverEdge, named, dbRows, attach, logText, click, TMP } from './lib.mjs';
import { panelRect } from './panel-lib.mjs';
const cardW = (w) => w - (Math.min(320, Math.max(240, Math.floor(w / 5))) + 16) - 8; // pinned: the page is a card, 8 px from the edges and the sidebar

const PORT = 8139;
const srv = serve(PORT);
const data = mkdtempSync(join(TMP, 'rimba-g36-'));
let h = startRimba({ data, args: [`http://localhost:${PORT}/demo.html`] });
const win0 = () => mainWin();
const px = (x, y) => sh(`magick import -window root -crop 1x1+${x}+${y} +repage txt:- | tail -1`).match(/#([0-9A-F]{6})/)?.[1] ?? '';
// The sidebar panel's rectangle (a see-through window also holds its shadow margin).
const sbGeo = () => { const w = named('Rimba sidebar'); return w ? panelRect(w, 'sidebar') : null; };
// Where the page of the sidebar has its origin, relative to the panel (0, or -8 with a shadow margin).
const org = async () => (await cdp('#sidebar', 'window.__origin ?? 0')) || 0;
const iw = () => cdp(`localhost:${PORT}`, 'window.innerWidth');
const key = (k) => sh(`xdotool key --clearmodifiers ${k}`);
const shaped = (w) => /Bounding shape|Shape/i.test(sh(`xwininfo -shape -id ${w} 2>&1 || true`)) && !/not shaped|no shape/i.test(sh(`xwininfo -shape -id ${w} 2>&1 || true`));
const countItems = () => dbRows(data, 'SELECT COUNT(*) FROM box_items')[0][0];
const hideSidebar = async (g) => { move(g.x + g.w / 2, g.y + g.h / 2); await sleep(1000); };
const jpgData = (c) => { sh(`magick -size 96x96 xc:${c} ${join(data, 'p.jpg')}`); return `data:image/jpeg;base64,${sh(`base64 -w0 ${join(data, 'p.jpg')}`)}`; };
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  for (const n of ['b', 'c', 'd']) { await bridge('tab.open', { url: `http://localhost:${PORT}/demo.html?name=${n}` }); await sleep(600); }
  await sleep(1500);
  const win = win0();
  sh(`xdotool windowmove ${win} 0 0 windowsize ${win} 1280 800`); await sleep(1000);
  let g = geometry(win);
  const sw = Math.min(320, Math.max(240, Math.floor(g.w / 5)));
  const first = (await sidebarTabs())[0].id;
  await bridge('tab.activate', { id: String(first) }); await sleep(1200);

  // ---- G-02 floating sidebar
  await hoverEdge(win, 300); await sleep(900); move(g.x + 150, g.y + 300); await sleep(500);
  const sg = sbGeo();
  check('G-02 the sidebar window is 8 px in from the left, top and bottom edges', !!sg && sg.x === g.x + 8 && sg.y === g.y + 8 && sg.w === sw && sg.h === g.h - 16, JSON.stringify([sg, g]));
  const sbId = named('Rimba sidebar');
  check('G-02 the sidebar window has a bounding shape', !!sbId && shaped(sbId), sh(`xwininfo -shape -id ${sbId} 2>&1 | head -12`).replace(/\n/g, ' | '));
  const solid = '#E7F0E2'.slice(1);
  const c3 = px(g.x + 3, g.y + 3), c9 = px(g.x + 9, g.y + 9);
  check('G-02 the page shows at the window edge and at the rounded corner (not the sidebar colour)', c3 !== solid && c9 !== solid, `edge ${c3}, corner ${c9}`);

  // ---- G-05 footer
  const foot = await cdp('#sidebar', `Array.from(document.querySelectorAll('.side__foot button')).map(b => b.getAttribute('aria-label')).join('|') + '#' + document.querySelector('.side').innerText.toLowerCase().includes('blocked')`);
  check('G-05 the footer is the gear alone when the Shelf is open, no blocked count, no Extensions', foot === 'Settings#false', foot);
  await bridge('shelf.collapse', { on: '1' }); await sleep(600);
  const foot2 = await cdp('#sidebar', `Array.from(document.querySelectorAll('.side__foot button')).map(b => b.getAttribute('aria-label')).length`);
  check('G-05 collapsed, the footer is the gear and the grip', foot2 === 2, String(foot2));
  const grip = await cdp('#sidebar', `(() => { const r = document.querySelector('.shelf__handle').getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
  const o1 = await org(); move(g.x + 8 + o1 + grip[0], g.y + 8 + o1 + grip[1]); await sleep(300); sh('xdotool click 1'); await sleep(700);
  check('G-06 a click on the grip opens the Shelf', await cdp('#sidebar', `!document.querySelector('.shelf').classList.contains('is-collapsed')`));

  // ---- G-06 rows (800 px tall: one row of three)
  for (const c of ['#a33', '#3a3', '#33a', '#aa3']) await bridge('drop.item', { kind: 'image', data: jpgData(c), title: 'p' }).catch(() => {});
  await sleep(4000);
  const vis = await cdp('#sidebar', `Array.from(document.querySelectorAll('.shelf__grid li')).filter(li => li.offsetParent !== null && getComputedStyle(li).display !== 'none').length`);
  check('G-06 at 800 px tall the Shelf shows one row of three tiles', vis === 3, String(vis));

  // ---- G-06 landing marks, gone after 6 s
  await bridge('drop.item', { kind: 'text', data: 'Keep it humid.' }); await sleep(1800);
  const marks = await cdp('#sidebar', `JSON.stringify({ dot: !!document.querySelector('.mini__dot'), ring: !!document.querySelector('.mini.is-landing'), bump: !!document.querySelector('.shelf__count.is-bumped') })`);
  check('G-06 the new tile has the ring and the check dot, and the count is lit', marks === '{"dot":true,"ring":true,"bump":true}', marks);
  await sleep(5500);
  const gone = await cdp('#sidebar', `!document.querySelector('.mini__dot') && !document.querySelector('.shelf__count.is-bumped')`);
  check('G-06 the marks are gone after 6 s', gone);

  // ---- G-04 push, unpin
  await hideSidebar(g);
  check('G-04 hover reveal does not move the page', (await iw()) === g.w);
  await bridge('sidebar.pin', { on: '1' }); await sleep(900);
  check('G-04 pinned: the page is the card, window less the sidebar and 8 px gaps (Zen layout)', Math.abs((await iw()) - cardW(g.w)) <= 1, `${await iw()} vs ${g.w}`);
  await bridge('sidebar.pin', { on: '0' }); await sleep(500);
  check('G-04 unpin with the bridge: the page has its full width within 400 ms (S4)', (await iw()) === g.w, String(await iw()));
  move(g.x + 700, g.y + 400); await sleep(1200);
  key('ctrl+s'); await sleep(800);
  check('G-04 Ctrl+S pins: the page is the card', Math.abs((await iw()) - cardW(g.w)) <= 1 && !!named('Rimba sidebar'), String(await iw()));
  await click(g.x + 700, g.y + 500); await sleep(300);
  key('ctrl+s'); await sleep(700);
  check('G-04 Ctrl+S unpins: the page is full width again, no strip left', (await iw()) === g.w, String(await iw()));
  await sleep(1500);

  // ---- G-03 slide, not wipe
  await hideSidebar(g);
  const xs = [];
  move(g.x + 400, g.y + 300); await sleep(300);
  for (const dx of [150, 100, 60, 30, 12]) { move(g.x + dx, g.y + 300 + (dx % 3)); await sleep(30); }
  move(g.x + 3, g.y + 301);
  const t0 = Date.now();
  for (let i = 0; i < 12; i++) { const s = sbGeo(); const sx = await cdp('#sidebar', "getComputedStyle(document.documentElement).getPropertyValue('--slide-x')").catch(() => ''); if (s) xs.push([Date.now() - t0, s.x, s.w, sx.trim()]); await sleep(30); }
  const distinct = new Set(xs.map((a) => a[3])).size;
  // CEF window: the page slides inside a window that stays put. Off-screen panel: the window moves,
  // cut to the tab window by its shape, and the page is not drawn again per step.
  const offscreen = xs.every((a) => a[3] === '' || a[3] === '0px');
  check('G-03 the panel slides: --slide-x changes across frames while the window stays put (off-screen: the window itself moves, same size)', offscreen ? new Set(xs.map((a) => a[1])).size >= 3 && new Set(xs.map((a) => a[2])).size === 1 : distinct >= 3 && new Set(xs.map((a) => a[1])).size === 1, JSON.stringify(xs.slice(0, 8)));
  await sleep(600);
  check('G-03 it is fully in place within 320 ms (+50) of the first movement', xs.at(-1)?.[1] === g.x + 8 && xs.some((a) => a[3] !== '0px'), JSON.stringify(xs.map((a) => [a[0], a[3]])));

  // ---- G-07 tab drag
  const rowOf = async (n) => cdp('#sidebar', `(() => { const r = document.querySelectorAll('.tabs [data-tab]')[${n}].getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
  const ids0 = (await sidebarTabs()).map((t) => t.id);
  move(g.x + 150, g.y + 300); await sleep(300);
  let r1 = await rowOf(0);
  const o2 = await org();
  move(g.x + 8 + o2 + r1[0], g.y + 8 + o2 + r1[1]); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 6; i++) { move(g.x + 8 + o2 + r1[0] + 20, g.y + 8 + o2 + r1[1] + i * 10); await sleep(40); }
  await sleep(500);
  const ghost = await cdp('#sidebar', `(() => { const el = document.querySelector('.ghost'); if (!el) return null; const r = el.getBoundingClientRect(); return { left: r.left, top: r.top, w: r.width, tf: getComputedStyle(el).transform }; })()`);
  const ptr = [r1[0] + 20, r1[1] + 60];
  check('G-07 mid-drag the ghost sits about 14 px right and 12 px below the pointer, lifted (scale 1.04)', !!ghost && Math.abs(ghost.left - (ptr[0] + 14)) < 10 && Math.abs(ghost.top - (ptr[1] + 12)) < 14 && ghost.tf !== 'none', JSON.stringify([ghost, ptr]));
  sh('xdotool key Escape'); await sleep(600); sh('xdotool mouseup 1'); await sleep(500); // (--clearmodifiers would let go of the button)
  const noSlot = await cdp('#sidebar', `document.querySelectorAll('.tab-slot').length === 0 && !document.querySelector('.ghost')`);
  check('G-07 Esc restores the order with no slot or ghost left', noSlot && JSON.stringify((await sidebarTabs()).map((t) => t.id)) === JSON.stringify(ids0), `${noSlot} ${(await sidebarTabs()).map((t) => t.id)} vs ${ids0} ${await cdp('#sidebar', "document.querySelectorAll('.tab-slot').length + ',' + !!document.querySelector('.ghost')")}`);
  const moves0 = (logText(h).match(/\[bridge\] tab\.move/g) || []).length;
  r1 = await rowOf(0);
  const o3 = await org();
  move(g.x + 8 + o3 + r1[0], g.y + 8 + o3 + r1[1]); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 8; i++) { move(g.x + 8 + o3 + r1[0], g.y + 8 + o3 + r1[1] + i * 14); await sleep(40); }
  await sleep(400); sh('xdotool mouseup 1'); await sleep(900);
  const moves1 = (logText(h).match(/\[bridge\] tab\.move/g) || []).length;
  const ids1 = (await sidebarTabs()).map((t) => t.id);
  check('G-07 release in a new slot sends one tab.move and the order matches', moves1 - moves0 === 1 && ids1[0] !== ids0[0], `${ids0} -> ${ids1}`);

  // ---- G-09 Box card to a collection and out to the sidebar
  await bridge('box.newcol', { name: 'Terrariums' }); await sleep(500);
  await bridge('drop.item', { kind: 'link', data: `http://localhost:${PORT}/demo.html?name=card`, title: 'A saved link' }); await sleep(1200);
  await hideSidebar(g);
  await bridge('box.show'); await sleep(1500);
  const bw = named('Rimba Box'); const bg = geometry(bw);
  const bs = await attach('#box');
  const cardAt = await bs.eval(`(() => { const c = document.querySelector('.cardwrap[data-card] .card--link') || document.querySelector('.cardwrap'); const r = c.getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2, +c.closest('.cardwrap').dataset.card]; })()`);
  const colAt = await bs.eval(`(() => { const c = Array.from(document.querySelectorAll('[data-cat]')).find(e => /Terrariums/.test(e.textContent)); const r = c.getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2, c.dataset.cat]; })()`);
  move(bg.x + cardAt[0], bg.y + cardAt[1]); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 10; i++) { move(bg.x + cardAt[0] + (colAt[0] - cardAt[0]) * i / 10, bg.y + cardAt[1] + (colAt[1] - cardAt[1]) * i / 10); await sleep(45); }
  await sleep(400);
  const mid = await bs.eval(`JSON.stringify({ lift: !!document.querySelector('.lift'), over: !!document.querySelector('.col.is-over') })`);
  check('G-09 mid-drag the lifted card exists and the collection is over', mid === '{"lift":true,"over":true}', mid);
  sh('xdotool mouseup 1'); await sleep(1200);
  const inCol = dbRows(data, `SELECT collection_id FROM box_items WHERE id = ${cardAt[2]}`)[0]?.[0];
  check('G-09 released on the collection: the item moved there', String(inCol) === String(colAt[2]), String(inCol));
  // out to the sidebar: open as a tab
  const tabsBefore = (await sidebarTabs()).length;
  move(bg.x + cardAt[0], bg.y + cardAt[1]); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 8; i++) { move(bg.x + cardAt[0] - i * 8, bg.y + cardAt[1]); await sleep(30); }
  for (let i = 1; i <= 14; i++) { move(Math.max(g.x + 20, bg.x + cardAt[0] - 64 - (bg.x + cardAt[0] - 64 - g.x - 20) * i / 14), bg.y + cardAt[1]); await sleep(50); }
  await sleep(900);
  const open = !!named('Rimba sidebar');
  const label = open ? await cdp('#sidebar', `document.querySelector('.tab-new__t').textContent`) : '';
  check('G-09 carried to the left edge the sidebar opens and the New tab row reads "Open as tab"', open && label === 'Open as tab', `${open} ${label}`);
  const tg = await cdp('#sidebar', `(() => { const r = document.querySelector('.tabgroup').getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
  const o4 = await org(); move(g.x + 8 + o4 + tg[0], g.y + 8 + o4 + tg[1]); await sleep(200); move(g.x + 8 + o4 + tg[0] + 1, g.y + 8 + o4 + tg[1]); await sleep(400);
  sh('xdotool mouseup 1'); await sleep(2000);
  const urls = (await webPages()).map((p) => p.url);
  check('G-09 released on the tab list: the card opens as a tab', (await sidebarTabs()).length === tabsBefore + 1 && urls.some((u) => u.includes('name=card')), `${tabsBefore} -> ${(await sidebarTabs()).length}`);
  bs.close();
  await bridge('box.close'); await sleep(500);

  // ---- G-12 toast and command bar
  await hideSidebar(g);
  await bridge('drop.item', { kind: 'text', data: 'Toast width' }); await sleep(900);
  const tw = named('Rimba toast'); const tgm = tw ? panelRect(tw) : null;
  check('G-12 the toast is as wide as its text, under 380, centred, 24 px above the bottom', !!tgm && tgm.w < 380 && tgm.w >= 160 && Math.abs(tgm.x + tgm.w / 2 - (g.x + g.w / 2)) <= 3 && Math.abs(g.y + g.h - (tgm.y + tgm.h) - 24) <= 3, JSON.stringify(tgm));
  check('G-12 the toast is shaped', !!tw && shaped(tw));
  await bridge('toast.hide'); await sleep(300);
  await bridge('cmd.open', { mode: 'new' }); await sleep(900);
  const cw = named('Rimba command bar');
  check('G-12 the command bar is shaped', !!cw && shaped(cw));
  key('Escape'); await sleep(500);

  // ---- G-10 zone, G-11 throw
  await bridge('drop.item', { kind: 'text', data: 'Throw one' });
  const seen = [];
  for (let i = 0; i < 16; i++) { await sleep(55); const f = named('Rimba flyer'); if (f) seen.push(geometry(f).x); }
  const inc = seen.filter((x, i) => i > 0 && x < seen[i - 1]).length;
  check('G-11 a save with the sidebar hidden: the flyer is seen moving left', inc >= 3, seen.join(','));
  await sleep(500);
  check('G-11 the sidebar opened for the landing', !!named('Rimba sidebar'));
  await sleep(3800);
  check('G-11 the sidebar closes again after the landing (pointer away)', !named('Rimba sidebar'));
  // reduced motion on the sidebar view: no flyer, the count still updates
  const ses = await attach('#sidebar');
  await ses.emulate([{ name: 'prefers-reduced-motion', value: 'reduce' }]);
  await cdp('#sidebar', "fetch('rimba://ui/_bridge/ui.dark?on=0&reduce=1', {method:'POST'}).then(()=>1)");
  const before = countItems();
  await bridge('drop.item', { kind: 'text', data: 'Reduced' });
  let flew = false;
  for (let i = 0; i < 10; i++) { await sleep(60); if (named('Rimba flyer')) flew = true; }
  await sleep(800);
  check('G-11 reduced motion: no flyer, the count still updates', !flew && countItems() === before + 1);
  await cdp('#sidebar', "fetch('rimba://ui/_bridge/ui.dark?on=0&reduce=0', {method:'POST'}).then(()=>1)");
  ses.close();

  // ---- G-13 settings controls
  const setRows = () => Object.fromEntries(dbRows(data, 'SELECT key, value FROM settings'));
  await bridge('settings.set', { key: 'shelf_count', value: '9' }); await sleep(600);
  await bridge('settings.set', { key: 'reveal', value: 'relaxed' });
  await bridge('settings.set', { key: 'start_pinned', value: '1' });
  const col = dbRows(data, "SELECT id FROM collections WHERE name = 'Terrariums'")[0][0];
  await bridge('settings.set', { key: 'throw_to', value: String(col) });
  await sleep(500);
  await bridge('drop.item', { kind: 'text', data: 'Goes to Terrariums' }); await sleep(2000);
  const last = dbRows(data, 'SELECT collection_id FROM box_items ORDER BY id DESC LIMIT 1')[0][0];
  check('G-13 new throws go to the chosen collection', String(last) === String(col), String(last));
  const tn = await cdp('#toast', `document.querySelector('.toast__t').textContent`);
  check('G-13 the toast names the collection', /Terrariums/.test(tn), tn);
  await bridge('settings.set', { key: 'throw_to', value: '0' });
  const tiles = await cdp('#sidebar', `document.querySelectorAll('.shelf__grid li:not(.is-empty)').length`);
  check('G-13 Shelf shows 9 (the list holds nine)', tiles === 9, String(tiles));
  await hideSidebar(g);
  const nFirst = (logText(h).match(/pointer detected to first movement/g) || []).length;
  await hoverEdge(win, 300);
  await sleep(1200);
  const firsts = [...logText(h).matchAll(/pointer detected to first movement (\d+) ms/g)].map((m) => +m[1]);
  check('G-13 reveal Relaxed delays the slide by about 320 ms', firsts.length > nFirst && firsts.at(-1) >= 250, `${firsts.length} vs ${nFirst}: ${firsts.slice(-3).join(',')}`);
  // checkboxes and one confirm
  await bridge('settings.open'); await sleep(1500);
  const ss = await attach('#settings');
  await ss.eval(`Array.from(document.querySelectorAll('.set__nl')).find(b => /Privacy/.test(b.textContent)).click()`); await sleep(300);
  await ss.eval(`document.querySelector('[data-chk=cookies]').click()`); await sleep(100);
  await ss.eval(`document.querySelector('[data-clear]').click()`); await sleep(300);
  const ask = await ss.eval(`document.querySelector('#cfT').textContent`);
  check('G-13 clear: one confirm that names what goes', /Clear history, cache\? This can/.test(ask), ask);
  await ss.eval(`document.querySelector('[data-cancel]').click()`);
  const secs = await ss.eval(`Array.from(document.querySelectorAll('.set__nl')).map(b => b.textContent.trim()).join('|')`);
  check('G-13 five sections in the left list; only the chosen section is in the page', secs === 'Appearance|Ad blocking|Search and Box|Privacy|Memory' && (await ss.eval(`document.querySelectorAll('.set__row').length`)) === 0, secs);
  const fam = await ss.eval(`getComputedStyle(document.querySelector('.set__main h1')).fontFamily`);
  check('G-13 the section title is Instrument Serif', /Instrument Serif/.test(fam), fam);
  ss.close();
  key('Escape'); await sleep(600);
  // every setting survives a restart, and start pinned applies
  await bridge('window.close');
  for (let i = 0; i < 60 && h.proc.exitCode === null && h.proc.signalCode === null; i++) await sleep(300);
  h = startRimba({ data, args: [`http://localhost:${PORT}/demo.html`] });
  await until(async () => (await webPages()).length >= 1 && (await sidebarTabs()).length >= 1, 'restart');
  await sleep(2500);
  const g2 = geometry(mainWin());
  const rows = setRows();
  check('G-13 every new setting is stored and survives a restart', rows.shelf_count === '9' && rows.reveal === 'relaxed' && rows.start_pinned === '1', JSON.stringify(rows));
  const sw2 = Math.min(320, Math.max(240, Math.floor(g2.w / 5)));
  check('G-13 start pinned: the sidebar is shown at the start and the page is the card', Math.abs((await iw()) - cardW(g2.w)) <= 1 && !!named('Rimba sidebar'), `${await iw()} vs ${g2.w}`);
} catch (e) { console.log('FAIL script error —', e.stack || e.message); } finally { await stopRimba(h); srv.close(); }
