// A favorite goes back to the tabs: dragged onto the list (it lands where the slot is) or with
// "Move to tabs" in its menu. An open page is not loaded again, one that is not open waits as a
// tab, Undo makes it a favorite again where it was, and all of it survives a restart.
//   tools/e2e/run.sh g108-favorite-to-tab.mjs
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, bridge, check, results, startRimba, stopRimba, until, serve, sidebarTabs, inSidebar, carry, drop, favTiles, named, dbRows, wmQuit, webPages, click, logText, TMP } from './lib.mjs';

const PORT = 8208;
const srv = serve(PORT);
const page = (n) => `http://${n.toLowerCase()}.localhost:${PORT}/tab-page.html?name=${n}`;
const data = mkdtempSync(join(TMP, 'rimba-g108-'));
let h = startRimba({ data, args: [page('A')] });
const names = async () => (await sidebarTabs()).map((t) => t.title.replace('Tab ', '')).join('');
const favs = async () => (await favTiles()).map((f) => f.title.replace('Tab ', '')).join('');
const idOf = async (n) => (await favTiles()).find((f) => f.title === `Tab ${n}`)?.id;
const tabId = async (n) => (await sidebarTabs()).find((t) => t.title === `Tab ${n}`)?.id;
const tile = async (n) => `.favs [data-fav="${await idOf(n)}"] .fav__b`;
const loads = (n) => srv.log.filter((u) => u.startsWith('/tab-page') && u.includes(`name=${n}`)).length;
const toast = () => cdp('#toast', `document.querySelector('.toast__t')?.textContent ?? ''`);
const menu = () => cdp('#sidebar', `[...document.querySelectorAll('.menu [role=menuitem]')].map((b) => b.textContent)`);
const slots = () => cdp('#sidebar', `[document.querySelectorAll('.tabs .tab-slot').length, document.querySelectorAll('.favs .fav--slot').length]`);
const state = async () => `favorites ${await favs()}, tabs ${await names()}`;

try {
  await until(async () => (await sidebarTabs()).length === 1, 'page A', 30000);
  await sleep(1500);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
  for (const n of ['B', 'C', 'D', 'E']) { await bridge('tab.open', { url: page(n) }); await sleep(1300); }
  for (const n of ['C', 'D', 'E']) { await bridge('fav.promote', { tab: String(await tabId(n)), at: '9999' }); await sleep(700); }
  check('setup: three favorites, two tabs', (await favs()) === 'CDE' && (await names()) === 'AB', await state());

  // By a drag, between A and B: the slot opens over A first and moves A down, so past where A is then.
  await cdp('name=D', "window.__mark = 'kept'; 1");
  const seen = loads('D');
  const a = await inSidebar(`.tabs [data-tab="${await tabId('A')}"]`, 0.5, 1.7);
  await carry(await inSidebar(await tile('D')), a);
  check('over the list a slot opens there, and the grid keeps its own', JSON.stringify(await slots()) === '[1,1]', JSON.stringify(await slots()));
  await drop();
  check('dropped, it is a tab where the slot was', (await names()) === 'ADB' && (await favs()) === 'CE', await state());
  check('its page was not loaded again', (await cdp('name=D', 'window.__mark')) === 'kept' && loads('D') === seen);
  check('no slot is left behind', JSON.stringify(await slots()) === '[0,0]');
  await until(() => named('Rimba toast'), 'the toast', 4000);
  check('a toast says so', (await toast()) === 'Tab D moved to tabs', await toast());
  await bridge('toast.undo'); await sleep(900);
  check('Undo makes it the favorite it was, in its place, with the same page', (await names()) === 'AB' && (await favs()) === 'CDE' && (await cdp('name=D', 'window.__mark')) === 'kept', await state());

  // Let go outside the list: nothing changes.
  await carry(await inSidebar(await tile('C')), a, await inSidebar(await tile('C'), 0.15));
  await drop();
  check('carried over the list and back, it stays', (await names()) === 'AB' && (await favs()) === 'CDE', await state());

  // From the menu, the one that is shown.
  await bridge('fav.open', { id: String(await idOf('E')) }); await sleep(900);
  const p = await inSidebar(await tile('E')); await click(p.x, p.y); sh('xdotool click 3'); await sleep(600);
  const items = await menu();
  check('its menu has Move to tabs, and Mute while it is open', items.includes('Move to tabs') && items.includes('Mute'), items.join(' | '));
  await cdp('#sidebar', `[...document.querySelectorAll('.menu [role=menuitem]')].find((b) => b.textContent === 'Move to tabs').click(), 1`); await sleep(900);
  const e = (await sidebarTabs()).find((t) => t.title === 'Tab E');
  check('from the menu it goes to the end of the list and stays the page shown', (await names()) === 'ABE' && !!e?.active && (await favs()) === 'CD', await state());

  // One that is not open: a tab that loads when it is shown.
  await bridge('fav.open', { id: String(await idOf('C')) }); await sleep(700);
  sh('xdotool key ctrl+w'); await sleep(1200);
  check('setup: C is not open', (await favTiles())[0].closed && !(await webPages()).some((t) => t.url.includes('name=C')));
  const before = loads('C');
  await carry(await inSidebar(await tile('C')), await inSidebar(`.tabs [data-tab="${await tabId('A')}"]`, 0.5, 0.2));
  await drop();
  const c = (await sidebarTabs())[0];
  check('one that is not open becomes a tab that waits', c.title === 'Tab C' && !c.loaded && loads('C') === before, JSON.stringify(c));
  await bridge('toast.undo'); await sleep(700);
  check('Undo puts that one back too', (await favs()) === 'CD' && (await names()) === 'ABE', await state());
  await bridge('fav.open', { id: String(await idOf('C')) });
  await until(() => loads('C') === before + 1, 'C to load', 8000).catch(() => {});
  check('it opens as a favorite does', loads('C') === before + 1 && (await favTiles())[0].active);

  // The last ones: the grid is empty again, and dropping under the list works.
  await carry(await inSidebar(await tile('D')), await inSidebar('.tab-new'));
  await drop();
  await bridge('fav.demote', { id: String(await idOf('C')), at: '0' }); await sleep(900);
  check('the last favorite gone, the slots are back', (await names()) === 'CABED' && (await favs()) === '' && (await cdp('#sidebar', `!!document.querySelector('.favs.is-empty')`)), await state());

  wmQuit(); await until(() => h.proc.exitCode !== null || h.proc.signalCode !== null, 'the end', 20000); await sleep(800);
  check('saved: no favorites, five tabs', dbRows(data, 'select count(*) from favorites')[0][0] === 0 && dbRows(data, 'select count(*) from tabs')[0][0] === 5);
  h = startRimba({ data });
  await until(async () => (await sidebarTabs()).length === 5, 'the tabs after a restart', 30000);
  check('after a restart they are tabs, in the same order', (await names()) === 'CABED' && (await favs()) === '', await state());
  check('nothing panicked', !/panicked/.test(logText(h)));
} catch (e) { check('g108 ran to the end', false, e.message); } finally {
  sh('xdotool mouseup 1');
  await stopRimba(h);
  srv.close();
}
process.exit(results.some((r) => !r.ok) ? 1 : 0);
