// With no favorites the grid is one row of faint slots with "Drop a tab here": it lights while a
// tab is dragged, takes the tab, and stays as tall when the first favorite lands. Screenshots of
// each state in every theme go to SHOTS.
//   E2E_SIZE=1440x900 SHOTS=<dir> tools/e2e/run.sh g107-favorites-empty.mjs
import { mkdtempSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, bridge, check, results, startRimba, stopRimba, until, serve, sidebarTabs, mainWin, inSidebar, carry, drop, favTiles, attach, move, geometry, TMP, WIN } from './lib.mjs';

const PORT = 8207;
const srv = serve(PORT);
const page = (n) => `http://${n.toLowerCase()}.localhost:${PORT}/tab-page.html?name=${n}`;
const SHOTS = process.env.SHOTS || join(TMP, 'g107');
mkdirSync(SHOTS, { recursive: true });
const h = startRimba({ data: mkdtempSync(join(TMP, 'rimba-g107-')), args: [page('A')] });
const grid = () => cdp('#sidebar', `(() => { const g = document.querySelector('.favs'); const r = g.getBoundingClientRect(); const s = [...g.querySelectorAll('.fav--slot')]; const h = g.querySelector('.favs__hint'); return { empty: g.classList.contains('is-empty'), ready: g.classList.contains('is-ready'), slots: s.length, over: s.filter((e) => e.classList.contains('is-over')).length, rows: new Set(s.map((e) => Math.round(e.getBoundingClientRect().top))).size, cols: getComputedStyle(g).gridTemplateColumns.split(' ').length, h: Math.round(r.height), w: Math.round(r.width), hint: h?.textContent ?? '', fits: !h || h.scrollWidth <= r.width, stops: g.querySelectorAll('button, [tabindex]').length, paint: s[0] ? getComputedStyle(s[0]).backgroundColor + getComputedStyle(s[0]).opacity : '' }; })()`);
const rowSel = async (n) => `.tabs [data-tab="${(await sidebarTabs()).find((t) => t.title === `Tab ${n}`).id}"] .tab__main`;
// The sidebar's own picture: one of the screen waits for the button to be let go during a drag.
let view;
const snap = async (name) => {
  view ||= await attach('#sidebar');
  writeFileSync(join(SHOTS, `${name}.png`), Buffer.from((await view.call('Page.captureScreenshot')).data, 'base64'));
};

try {
  await until(async () => (await sidebarTabs()).length === 1, 'page A', 30000);
  await sleep(1500);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
  await bridge('tab.open', { url: page('B') }); await sleep(1500);
  await until(async () => (await sidebarTabs()).length === 2, 'two tabs');

  const rest = await grid();
  check('no favorites: one row of slots, as many as fit', rest.empty && rest.rows === 1 && rest.slots === rest.cols && rest.slots >= 3, JSON.stringify(rest));
  check('it says what it is for, and nothing in it takes the keyboard', rest.hint === 'Drop a tab here' && rest.stops === 0 && !rest.ready);

  // Dragged in the list only: the slots light, none is chosen, and the tab stays a tab.
  const row = await inSidebar(await rowSel('A'));
  const spot = await inSidebar('.favs', 0.6, 0.5);
  await carry(row, { x: row.x + 4, y: row.y + 24 });
  const lit = await grid();
  check('a dragged tab lights the slots', lit.ready && lit.over === 0 && lit.paint !== rest.paint && lit.h === rest.h, JSON.stringify(lit));
  await drop();
  check('let go in the list, it stays a tab', (await favTiles()).length === 0 && (await sidebarTabs()).length === 2 && !(await grid()).ready);

  for (const [theme, palette] of [['light', 'green'], ['dark', 'green'], ['light', 'mono'], ['dark', 'mono']]) {
    const t = palette === 'mono' ? `${theme}-mono` : theme;
    await bridge('settings.set', { key: 'palette', value: palette });
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(900);
    const g = geometry(mainWin()); move(g.x + g.w / 2, g.y + g.h / 2); await sleep(700);
    await snap(`${t}-rest`);
    const from = await inSidebar(await rowSel('A'));
    await carry(from, { x: from.x + 4, y: from.y + 24 }); await snap(`${t}-dragging`);
    await carryOn(from, spot); await snap(`${t}-over`);
    await carryOn(spot, from); await drop();
  }
  await bridge('settings.set', { key: 'palette', value: 'green' });
  await bridge('settings.set', { key: 'theme', value: 'light' }); await sleep(700);

  // Dropped on it: the first favorite, its page as it was, the row as tall.
  await cdp('name=A', "window.__mark = 'kept'; 1");
  await carry(await inSidebar(await rowSel('A')), spot);
  const over = await grid();
  check('over it, one slot is the one it lands in', over.ready && over.over === 1 && over.h === rest.h, JSON.stringify(over));
  await drop();
  await until(async () => (await favTiles()).length === 1, 'the favorite', 4000).catch(() => {});
  const favs = await favTiles();
  check('dropped, the tab is the first favorite and leaves the list', favs.length === 1 && favs[0].title === 'Tab A' && (await sidebarTabs()).length === 1, JSON.stringify(favs));
  check('its page was not loaded again', (await cdp('name=A', 'window.__mark')) === 'kept');
  const one = await grid();
  check('the grid is as tall with the first favorite', !one.empty && one.h === rest.h, `${rest.h} -> ${one.h}`);
  await snap('one-favorite');

  await bridge('fav.remove', { id: String(favs[0].id) }); await sleep(900);
  check('the last favorite removed, the slots are back', (await grid()).empty);

  // Narrow and wide sidebars.
  for (const w of [1000, WIN ? 1400 : 1440]) {
    sh(`xdotool windowsize ${mainWin()} ${w} 800`); await sleep(1200);
    const g = await grid();
    check(`${w} px wide window: one full row and the hint fits`, g.rows === 1 && g.slots === g.cols && g.fits, JSON.stringify(g));
    await snap(`width-${w}`);
  }
} catch (e) { check('g107 ran to the end', false, e.message); } finally {
  sh('xdotool mouseup 1');
  view?.close();
  await stopRimba(h);
  srv.close();
}
process.exit(results.some((r) => !r.ok) ? 1 : 0);

/** Go on with the button already down. */
async function carryOn(a, b) {
  for (let i = 1; i <= 14; i++) { move(a.x + ((b.x - a.x) * i) / 14, a.y + ((b.y - a.y) * i) / 14); await sleep(25); }
  await sleep(350);
}
