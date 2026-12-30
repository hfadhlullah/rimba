// Spaces, tab names, the Ctrl+Tab list and the page card's rounded corners, with a real pointer and
// real keys:
//  - "+" makes a space and goes to it; each space has its own favorites and tabs; showing a tab of
//    another space (Ctrl+Tab) switches the sidebar to it; going to a space shows its last tab;
//  - a tab moves to a space from its menu and by a drag onto the space's name; so does a favorite;
//  - double-click renames a tab, an empty name gives the page's title back, Esc changes nothing;
//  - a held Ctrl+Tab shows the list (favorites too), a quick one does not, Esc leaves it;
//  - deleting a space keeps its tabs, Undo puts it back; all of it survives a restart;
//  - pinned, the page's corners are the window colour outside the arc and mixed on it.
//   tools/e2e/run.sh g99-spaces.mjs     (needs `just build`; shots in $SHOTS when set)
import { mkdtempSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { WIN, skipWin, sleep, sh, move, click, cdp, bridge, mainWin, geometry, named, until, startRimba, stopRimba, sidebarTabs, check, results, TMP, wmQuit, dbRows } from './lib.mjs';

const PORT = +(process.env.G99_PORT || 8499);
const srv = createServer((q, r) => {
  const n = new URL(q.url, 'http://x').searchParams.get('n');
  r.writeHead(n ? 200 : 404, { 'content-type': 'text/html' });
  r.end(`<title>Page ${n}</title><body style="margin:0;height:3000px;background:${n?.endsWith('2') ? '#2060ff' : '#ff00ff'}">`);
}).listen(PORT, '127.0.0.1');
const url = (n) => `http://${n.toLowerCase()}.localhost:${PORT}/?n=${n}`;
const data = mkdtempSync(join(TMP, 'rimba-g99-'));
const sb = (e) => cdp('#sidebar', e);
const names = async () => (await sidebarTabs()).map((t) => t.title).join();
const active = async () => (await sidebarTabs()).find((t) => t.active)?.title;
const spaces = () => sb(`Array.from(document.querySelectorAll('[data-space]')).map(e => (e.getAttribute('aria-selected') === 'true' ? '*' : '') + e.textContent).join()`);
const favs = () => sb(`Array.from(document.querySelectorAll('.favs [data-fav] .fav__b')).map(e => e.title.split('\\n')[0]).join()`);
// The folders stand behind the favorites until the pointer is there.
const cabinet = async () => { const r = await sb(`(() => { const r = document.querySelector('.spaces').getBoundingClientRect(); return [r.x + r.width - 6, r.y + r.height - 3]; })()`); const g = geometry(mainWin()); move(g.x + 8 + r[0], g.y + 8 + r[1]); await sleep(650); };
// How far each folder is out: 0 is all the way.
const down = () => sb(`[...document.querySelectorAll('.space')].map(e => Math.round(new DOMMatrix(getComputedStyle(e).transform).m42)).join()`);
const at = async (expr) => {
  if (/data-space|spaces__new/.test(expr)) await cabinet();
  const r = await sb(`(() => { const e = ${expr}; if (!e) return null; const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  if (!r) throw new Error(`not in the sidebar: ${expr}`);
  const g = geometry(mainWin());
  return { x: g.x + 8 + r[0], y: g.y + 8 + r[1] };
};
const byText = (sel, t) => `[...document.querySelectorAll('${sel}')].find(e => e.textContent.trim() === '${t}')`;
const row = (t) => `[...document.querySelectorAll('.tabs [data-tab]')].find(e => e.querySelector('.tab__t')?.textContent === '${t}')`;
const clickAt = async (expr) => { const p = await at(expr); await click(p.x, p.y); };
const rightClick = async (expr) => { const p = await at(expr); move(p.x, p.y); await sleep(150); sh('xdotool click 3'); await sleep(250); };
const dbl = async (expr) => { const p = await at(expr); move(p.x, p.y); await sleep(200); sh('xdotool click --repeat 2 --delay 80 1'); };
const drag = async (from, to) => {
  const [a, b] = [await at(from), await at(to)];
  move(a.x, a.y); await sleep(150); sh('xdotool mousedown 1'); await sleep(100);
  for (let i = 1; i <= 12; i++) { move(a.x + ((b.x - a.x) * i) / 12, a.y + ((b.y - a.y) * i) / 12); await sleep(25); }
  await sleep(200);
  const lit = await sb(`document.querySelector('.space.is-drop')?.textContent ?? ''`);
  sh('xdotool mouseup 1'); await sleep(400);
  return lit;
};
const typed = (t) => sh(`xdotool type --delay 15 -- "${t}"`);
const editing = () => until(() => sb(`document.activeElement?.classList.contains('name') && document.hasFocus()`), 'a name field with the keyboard', 4000);
const is = (fn, want, what) => until(async () => (await fn()) === want, what, 4000).catch(() => {}).then(async () => { const v = await fn(); check(what, v === want, `${v} (want ${want})`); });
const sw = (e) => cdp('#switcher', e);
const shot = (n) => { if (process.env.SHOTS) sh(`magick import -window root ${process.env.SHOTS}/${n}.png`); };
const png = join(data, 's.png');
const px = (x, y) => sh(`magick ${png} -crop 1x1+${x}+${y} +repage -depth 8 -format "%[hex:p{0,0}]" info:`).slice(0, 6).toLowerCase();

let h = startRimba({ data, args: [url('A')] });
try {
  await until(() => sb('1'), 'the sidebar', 30000);
  await until(async () => (await sidebarTabs()).length === 1, 'the first tab');
  await bridge('sidebar.pin', { on: '1' }); await sleep(800);
  for (const n of ['B', 'C']) await bridge('tab.open', { url: url(n) });
  await is(names, 'Page A,Page B,Page C', 'three tabs in the one space');
  await is(spaces, '*Personal', 'a new profile has one space');

  // ---- the page card's corners
  await sleep(900);
  sh(`magick import -window root ${png}`); shot('corners');
  const g = geometry(mainWin());
  const cardX = g.x + 8 + (await sb(`document.querySelector('.side').getBoundingClientRect().width`)) + 8;
  const [r, b] = [g.x + g.w - 9, g.y + g.h - 9];
  const frame = px(g.x + g.w - 5, g.y + 300);
  // Windows' desktop composition rounds a colour one step up or down.
  const same = (a, b) => [0, 2, 4].every((i) => Math.abs(parseInt(a.slice(i, i + 2), 16) - parseInt(b.slice(i, i + 2), 16)) <= (WIN ? 1 : 0));
  const arc = { 'top left': [cardX, g.y + 8, 1, 1], 'top right': [r, g.y + 8, -1, 1], 'bottom right': [r, b, -1, -1], 'bottom left': [cardX, b, 1, -1] };
  for (const [k, [x, y, dx, dy]] of Object.entries(arc)) {
    const sq = sh(`magick ${png} -crop 10x10+${Math.min(x, x + dx * 9)}+${Math.min(y, y + dy * 9)} +repage -depth 8 txt:-`).match(/#[0-9A-F]{6}/g).map((c) => c.slice(1).toLowerCase());
    const n = { frame: sq.filter((c) => same(c, frame)).length, page: sq.filter((c) => same(c, 'ff00ff')).length };
    const mixed = 100 - n.frame - n.page;
    check(`the page's ${k} corner is round and smooth`, same(px(x, y), frame) && same(px(x + dx * 5, y + dy * 5), 'ff00ff') && n.frame > 8 && n.page > 60 && mixed >= 8, `${n.frame} px frame, ${n.page} page, ${mixed} mixed`);
  }

  // ---- names
  await dbl(row('Page B')); await editing();
  typed('Invoices'); sh('xdotool key Return');
  await is(names, 'Page A,Invoices,Page C', 'double-click renames a tab');
  await cdp('n=B', `document.title = 'Changed'; 1`); await sleep(500);
  await is(names, 'Page A,Invoices,Page C', 'its name stays when the page changes its title');
  await dbl(row('Page C')); await editing(); typed('Nope'); sh('xdotool key Escape');
  await is(names, 'Page A,Invoices,Page C', 'Esc keeps the old name');
  await rightClick(row('Page C')); await clickAt(byText('.menu button', 'Rename tab')); await editing(); typed('Third'); sh('xdotool key Return');
  await is(names, 'Page A,Invoices,Third', 'Rename tab in the menu');
  await dbl(row('Third')); await editing(); sh('xdotool key BackSpace Return');
  await is(names, 'Page A,Invoices,Page C', 'an empty name gives the title back');

  // ---- spaces
  await clickAt(`document.querySelector('.spaces__new')`); await editing(); typed('Work'); sh('xdotool key Return');
  await is(spaces, 'Personal,*Work', 'the + makes a space and goes to it');
  await is(names, '', 'the new space is empty');
  await sleep(400); sh('xdotool key Escape'); await sleep(300);
  await bridge('tab.open', { url: url('W') });
  await is(names, 'Page W', 'a new tab opens in the shown space');
  await clickAt(byText('[data-space]', 'Personal'));
  await is(names, 'Page A,Invoices,Page C', 'back in Personal, its own tabs');
  await is(active, 'Page C', '...and the tab it had last');
  await rightClick(row('Page A')); shot('tab-menu'); await clickAt(byText('.menu button', 'Move to Work'));
  await is(names, 'Invoices,Page C', 'Move to Work in the menu, the shown tab stays');
  const lit = await drag(row('Invoices'), byText('[data-space]', 'Work'));
  check('a tab dragged over a space lights its name', lit === 'Work', lit);
  await is(names, 'Page C', '...and dropped there leaves this space');
  await bridge('tab.open', { url: url('F') }); await sleep(700);
  await bridge('fav.add'); await is(favs, 'Page F', 'a favorite in Personal');
  await clickAt(byText('[data-space]', 'Work'));
  await is(names, 'Page W,Page A,Invoices', 'Work has the moved tabs');
  await is(favs, '', '...and none of the favorites');
  await bridge('tab.open', { url: `${url('F')}2` }); await sleep(700); await bridge('fav.add');
  await is(favs, 'Page F2', 'the same site can be a favorite in each space');
  await clickAt(row('Page W')); await is(active, 'Page W', 'Page W shown'); await sleep(400);

  // ---- Ctrl+Tab
  // Changed while shown, then left by a click: its picture is what was left.
  await clickAt(row('Invoices')); await sleep(1500);
  await cdp('n=B', `document.body.style.background = '#00c060'; 1`); await sleep(200);
  await clickAt(row('Page W')); await is(active, 'Page W', 'Page W shown again'); await sleep(400);
  // Left from under the command bar, and from under the sidebar when it slides over the page.
  const idOf = async (t) => String((await sidebarTabs()).find((x) => x.title === t).id);
  const pic = (id, x, y) => sb(`new Promise(ok => { const i = new Image(); i.onerror = () => ok('none'); i.onload = () => {
    const c = document.createElement('canvas'); c.width = i.naturalWidth; c.height = i.naturalHeight;
    const g = c.getContext('2d'); g.drawImage(i, 0, 0); const p = g.getImageData(${x}, ${y}, 1, 1).data;
    ok([p[0], p[1], p[2]].map(v => Math.round(v / 32)).join('/')); }; i.src = 'rimba://ui/_thumb/${id}?t=' + Date.now(); })`);
  const w = await idOf('Page W'), inv = await idOf('Invoices');
  await sleep(1000); await cdp('n=W', `document.body.style.background = '#ff8000'; 1`); await sleep(200);
  sh('xdotool key ctrl+t'); await sleep(900);
  await bridge('tab.activate', { id: inv }); await sleep(400);
  await is(() => pic(w, 170, 50), '8/4/0', 'the picture of a tab left through the command bar is the page, not the bar');
  sh('xdotool key Escape'); await sleep(400);
  await bridge('sidebar.pin', { on: '0' }); await sleep(500);
  const mid = geometry(mainWin()); move(mid.x + 800, mid.y + 400); await sleep(1500);
  await cdp('n=B', `document.body.style.background = '#8000ff'; 1`); await sleep(200);
  move(mid.x + 30, mid.y + 400); await sleep(100); move(mid.x + 3, mid.y + 400); await sleep(100); move(mid.x + 2, mid.y + 401); await sleep(900);
  await clickAt(row('Page W')); await is(active, 'Page W', 'Page W from the sliding sidebar'); await sleep(300);
  await is(() => pic(inv, 20, 100), '4/0/8', '...and of one left through the sliding sidebar, the page, not the sidebar');
  await cdp('n=B', `document.body.style.background = '#00c060'; 1`);
  await bridge('sidebar.pin', { on: '1' }); await sleep(600);
  sh('xdotool key ctrl+Tab');
  await is(active, 'Page A', 'a quick Ctrl+Tab goes to the next tab');
  check('...with no list', !named('Rimba switcher'));
  sh('xdotool keydown ctrl key Tab');
  const t0 = Date.now();
  await until(() => named('Rimba switcher'), 'the list', 5000);
  const first = Date.now() - t0;
  await sleep(400); shot('switcher');
  const list = await sw(`Array.from(document.querySelectorAll('.sw__space, .sw__row')).map(e => e.className.includes('space') ? '#' + e.textContent : (e.getAttribute('aria-selected') === 'true' ? '*' : '') + e.querySelector('.sw__t').textContent + (e.querySelector('.sw__now') ? '!' : '') + (e.querySelector('.sw__star') ? '+' : '')).join()`);
  check('held, the list shows every space, its favorites and tabs, this tab and the choice', list === '#Personal,Page F+,Page C,#Work,Page F2+,Page W,Page A!,*Invoices', list);
  const fits = await sw(`(() => { const l = document.querySelector('.sw__list'); return [l.scrollHeight, l.clientHeight]; })()`);
  check('the list fits its window', fits[0] === fits[1], `${fits}, first shown after ${first} ms`);
  const pics = await sw(`Array.from(document.querySelectorAll('.sw__row')).map(e => {
    const i = e.querySelector('.sw__shot'), n = e.querySelector('.sw__t').textContent;
    if (!i?.naturalWidth) return n + ' none';
    const c = document.createElement('canvas'); c.width = i.naturalWidth; c.height = i.naturalHeight;
    const x = c.getContext('2d'); x.drawImage(i, 0, 0);
    const p = x.getImageData(170, 100, 1, 1).data; return n + ' ' + [p[0], p[1], p[2]].map(v => Math.round(v / 32)).join('/');
  }).join()`);
  check('each page opened has its picture, as it was left', pics === 'Page F 8/0/8,Page C 8/0/8,Page F2 1/3/8,Page W 8/4/0,Page A 8/0/8,Invoices 4/0/8', pics);
  sh('xdotool key Tab'); await sleep(150);
  await is(active, 'Page A', 'nothing is switched while Ctrl is held');
  sh('xdotool keyup ctrl');
  await is(spaces, '*Personal,Work', 'letting go on a tab of Personal switches to Personal');
  await until(() => !named('Rimba switcher'), 'the list gone', 3000).catch(() => {});
  check('...and the list is gone', !named('Rimba switcher'));
  await is(names, 'Page C', '...with Personal\'s tabs'); await sleep(400);
  sh('xdotool keydown ctrl keydown shift key Tab'); await sleep(700);
  check('the list comes up again', !!named('Rimba switcher'));
  const leave = async (what) => {
    if (!skipWin(what, 'Esc with Ctrl held is the Start menu there, with Shift too the Task Manager')) {
      sh('xdotool key Escape'); await sleep(300); sh('xdotool keyup shift keyup ctrl'); await sleep(300);
      return is(spaces, '*Personal,Work', what);
    }
    sh('xdotool keyup shift keyup ctrl'); await sleep(600);
    await clickAt(byText('[data-space]', 'Personal')); await sleep(300);
    await clickAt(row('Page C')); await sleep(400);
  };
  await leave('Esc leaves it where it was');

  // ---- the cabinet
  const away = async () => { const g = geometry(mainWin()); move(g.x + g.w / 2, g.y + g.h / 2); await sleep(2200); };
  const favTop = () => sb(`document.querySelector('.favs')?.getBoundingClientRect().top`);
  await away(); const rest = await favTop(); shot('cabinet-rest');
  await is(down, '15,19', 'at rest only the folders\' edges show');
  check('...in their place', await sb(`document.querySelector('.spaces__in').scrollTop`) === 0);
  await cabinet(); shot('cabinet-open');
  await is(down, '0,0', 'the pointer on the favorites brings them up');
  check('...and the favorites stay where they are', await favTop() === rest, `${rest} ${await favTop()}`);
  const over = await sb(`document.querySelector('.space').getBoundingClientRect().top - document.querySelector('.addr').getBoundingClientRect().bottom`);
  check('...and they do not cover the address', over >= 0, `${over}`);
  await away(); await is(down, '15,19', 'they go back when it leaves');

  // ---- Settings is a tab in the list; few cards leave nothing empty
  const cards = () => sw(`Array.from(document.querySelectorAll('.sw__t')).map(e => e.textContent).join()`);
  const hold = async () => { sh('xdotool keydown ctrl key Tab'); await until(() => named('Rimba switcher'), 'the list', 5000); await sleep(400); };
  await bridge('settings.open'); await until(() => cdp('#settings', `document.hasFocus()`), 'Settings', 5000); await sleep(500);
  await hold(); shot('with-settings');
  const withSet = await sw(`[...document.querySelectorAll('.sw__row')].map(e => e.querySelector('.sw__t').textContent + (e.querySelector('.sw__now') ? '!' : '')).join()`);
  check('Settings is in the list while it is open, as this tab', withSet === 'Page F,Page C,Settings!,Page F2,Page W,Page A,Invoices', withSet);
  sh('xdotool keyup ctrl'); await sleep(700);
  await is(spaces, 'Personal,*Work', 'Ctrl+Tab from Settings goes on to the next tab');
  await clickAt(byText('[data-space]', 'Personal')); await sleep(500);
  await is(names, 'Page C,Settings', 'Settings is left in the sidebar');
  sh('xdotool keydown ctrl key Tab'); await sleep(500);
  for (let i = 0; i < 9 && (await sw(`document.querySelector('[aria-selected="true"] .sw__t').textContent`)) !== 'Settings'; i++) { sh('xdotool key Tab'); await sleep(120); }
  sh('xdotool keyup ctrl');
  await is(active, 'Settings', 'letting go on Settings opens it');
  await bridge('settings.close', { back: '1' }); await sleep(500);

  // ---- Settings: the plain list
  await bridge('settings.open'); await until(() => cdp('#settings', `!!document.querySelector('[data-switcher="simple"]')`), 'the setting', 5000);
  await sleep(500); shot('settings');
  await cdp('#settings', `document.querySelector('[data-switcher="simple"]').click()`); await sleep(400);
  await bridge('settings.close', { back: '1' }); await sleep(600);
  sh('xdotool keydown ctrl key Tab'); await until(() => named('Rimba switcher'), 'the plain list', 5000).catch(() => {}); await sleep(400); shot('simple');
  const plain = await sw(`(() => { const l = document.querySelector('.sw__list'), r = [...document.querySelectorAll('.sw__row')]; return [r.length, document.querySelectorAll('.sw__pic').length, r[0].offsetHeight, l.scrollHeight - l.clientHeight, document.querySelectorAll('.sw__this').length].join(); })()`);
  check('Simple: rows with no pictures, all in the window, this tab marked', plain === '6,0,40,0,1', plain);
  await leave('Esc leaves the plain list too');

  // ---- deleting a space
  await rightClick(byText('[data-space]', 'Work')); await clickAt(byText('.menu button', 'Delete space'));
  await is(spaces, '*Personal', 'a deleted space is gone');
  await is(async () => (await names()).split(',').sort().join(), 'Invoices,Page A,Page C,Page W', 'its tabs are kept');
  await is(favs, 'Page F,Page F2', 'so are its favorites');
  await bridge('toast.undo');
  await is(spaces, '*Personal,Work', 'Undo puts it back');
  await is(names, 'Page C', '...with its tabs');
  await is(favs, 'Page F', '...and its favorites');

  // ---- a restart
  await clickAt(byText('[data-space]', 'Work')); await sleep(300);
  await clickAt(row('Invoices')); await is(active, 'Invoices', 'Invoices shown'); await sleep(900);
  wmQuit(); await until(() => h.proc.exitCode !== null || h.proc.signalCode !== null, 'the quit', 20000);
  h = startRimba({ data, args: [] });
  await until(async () => (await spaces())?.includes('Work'), 'the sidebar again', 30000);
  await is(spaces, 'Personal,*Work', 'after a restart: the spaces, and the one shown');
  await is(names, 'Page W,Page A,Invoices', '...its tabs, with their names');
  await is(active, 'Invoices', '...and its tab');
  await is(favs, 'Page F2', '...and its favorites'); shot('restart');
  check('the list is still set to Simple', dbRows(data, "select value from settings where key = 'switcher'")[0]?.[0] === 'simple');
  await bridge('sidebar.pin', { on: '1' }); await sleep(1000); // it starts unpinned
  await clickAt(byText('[data-space]', 'Personal'));
  await is(active, 'Page C', '...and Personal\'s tab (its last one was a favorite, closed now)');
} catch (e) {
  check('g99 ran to the end', false, e.stack); shot('failed');
} finally {
  sh('xdotool keyup ctrl keyup shift mouseup 1');
  await stopRimba(h); srv.close();
}
const failed = results.filter((x) => !x.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
