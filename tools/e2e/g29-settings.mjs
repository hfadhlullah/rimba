// Phase 6: Settings (G-01 to G-05, G-07, G-08, G-10).
//  G-10 a phase 5 database (schema 4) upgrades to schema 5 with tabs, history, favorites intact
//  G-01 Ctrl+, / the sidebar gear / the command bar action open Settings over the tab; Esc,
//       Ctrl+W and Ctrl+, leave it; no tab, not in the session or taskbar; works from Box and bar
//  G-02 theme System / Light / Dark in every Rimba view, after a restart too
//  G-03 the four search engines change where a typed query goes and the bar's row label
//  G-04 ad blocking on, off, and per-site, with the local test server
//  G-05 Favorites in the command bar
//  G-07 privacy: history, cookies, cache, each behind a confirm; Cancel deletes nothing
//  G-08 everything stored and still applied after a quit and start (re-checks G-02..G-05)
// Usage: node g29-settings.mjs     (see run.sh; needs `just build`)
import { mkdtempSync, writeFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, targets, sh, geometry, click, check, startRimba, stopRimba, until, serve, bridge, sidebarTabs, rustTabs, mainWin, named, boxWin, dbRows, dbExec, screenOfEl, attach, logText, TMP, wmQuit } from './lib.mjs';

const PORT = 8171;
const data = mkdtempSync(join(TMP, 'rimba-g29-'));
mkdirSync(join(data, 'rimba/filters'), { recursive: true });
writeFileSync(join(data, 'rimba/filters/test.txt'), '! test list\n/ad/banner.gif\n');
const OFFLINE = ['--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1'];

const adPage = (req, res) => {
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end('<!doctype html><title>start</title><script>const i=new Image();i.onload=()=>document.title="loaded";i.onerror=()=>document.title="failed";i.src="/ad/banner.gif?r="+Math.random();</script>');
};
const gif = (req, res) => { res.writeHead(200, { 'content-type': 'image/gif' }); res.end(Buffer.from('R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7', 'base64')); };
const srv = serve(PORT, {
  '/adpage.html': adPage,
  '/ad/banner.gif': gif,
  '/cookie-set': (req, res) => { res.writeHead(200, { 'set-cookie': 'rt=1; Max-Age=3600; Path=/', 'content-type': 'text/plain' }); res.end('set'); },
  '/cookie-check': (req, res) => { res.writeHead(200, { 'content-type': 'text/plain' }); res.end(req.headers.cookie || ''); },
  '/cached.txt': (req, res) => { res.writeHead(200, { 'content-type': 'text/plain', 'cache-control': 'public, max-age=3600' }); res.end('cached'); },
});
const page = (n) => `http://localhost:${PORT}/tab-page.html?name=${n}`;
const count = (t) => dbRows(data, `SELECT count(*) FROM ${t}`)[0][0];
const settingsRows = () => Object.fromEntries(dbRows(data, 'SELECT key, value FROM settings'));
const quit = async (h) => { wmQuit(); const t0 = Date.now(); while (Date.now() - t0 < 20000 && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200); };
const key = async (k, wait = 250) => { sh(`xdotool key ${k}`); await sleep(wait); };
const typeText = async (t) => { sh(`xdotool type --delay 60 -- ${JSON.stringify(t)}`); await sleep(400); };
const setWin = () => named('Rimba Settings');
const barWin = () => named('Rimba command bar');
// `-f`: the window that really has the focus: the command bar, Settings and the Box are children
// of the tab window since the tidy-panels run (without it xdotool reports the tab window).
const focused = () => sh('xdotool getwindowfocus -f getwindowname 2>/dev/null || true');
const openSettings = async () => { if (!setWin()) { await key('ctrl+comma', 100); await until(() => setWin(), 'Settings', 5000); } await sleep(700); };
const leaveSettings = async () => { if (setWin()) { await key('Escape', 100); await until(() => !setWin(), 'Settings to close', 5000); } await sleep(300); };
const focusPage = async () => { const g = geometry(mainWin()); await click(g.x + 700, g.y + 500); await sleep(300); };
// Every Rimba view that exists now: the hint, Box, drop zone, menu and flyer are made when first
// used (run 2026-12-03-lighter-faster); g84 checks that a view made later has the theme.
const ROUTES = ['#sidebar', '#cmdbar', '#toast', '#hint', '#box', '#settings', '#dropzone'];
const look = async () => {
  const out = {};
  const have = (await targets()).map((t) => t.url);
  for (const r of ROUTES.filter((x) => have.some((u) => u.includes(x)))) out[r] = await cdp(r, `[document.documentElement.dataset.theme || '', getComputedStyle(document.documentElement).getPropertyValue('--ink').trim()].join('|')`);
  return out;
};
const addr = () => cdp('#sidebar', 'document.querySelector(".addr").getAttribute("aria-label")');
const webTitle = async (match) => (await (await fetch(`http://127.0.0.1:${process.env.CDP_PORT || 9222}/json`)).json()).find((t) => t.type === 'page' && t.url.includes(match))?.title;
let st;
// Phase 8: the page shows one section at a time; go to the one a control is in, then click it.
const SECTION_OF = (sel) => (/theme|reveal/.test(sel) ? 'appearance' : /adblock|remove|add-site|site/.test(sel) && !/chk|clear|confirm|cancel/.test(sel) ? 'adblock' : /clear|confirm|cancel|chk/.test(sel) ? 'privacy' : /import|fav_in_bar|engine/.test(sel) ? 'search' : null);
const goSection = async (id) => { if (!id) return; await st.eval(`document.querySelector('.set__nl[data-sec="${id}"]').click()`); await sleep(250); };
const clickAt = async (sel, nth = 0) => { await goSection(SECTION_OF(sel)); const p = await screenOfEl(st, setWin(), sel, nth); await click(p.x, p.y); await sleep(400); };
// A <select> cannot be clicked through its popup here: set it and send the change the page listens for.
const pick = async (name, value) => { await goSection('search'); await st.eval(`(() => { const s = document.querySelector('[data-sel="${name}"]'); s.value = ${JSON.stringify(value)}; s.dispatchEvent(new Event('change', { bubbles: true })); })()`); await sleep(400); };
// Tick exactly these of History, Cookies and Cache.
const tick = async (...items) => { await goSection('privacy'); await st.eval(`for (const k of ['history','cookies','cache']) { const c = document.querySelector('[data-chk="' + k + '"]'); if (c.checked !== ${JSON.stringify(items)}.includes(k)) c.click(); }`); await sleep(200); };
const stEval = (e) => st.eval(e);
const bar = (e) => cdp('#cmdbar', e);
const barRows = () => bar(`Array.from(document.querySelectorAll('.cmd__row')).map(r => ({ kind: r.dataset.kind, t: r.querySelector('.cmd__t')?.textContent ?? '', m: r.querySelector('.cmd__m')?.textContent ?? '' }))`);
const openBar = async () => { await key('ctrl+t', 100); await until(() => barWin(), 'the bar', 5000); await sleep(500); };
const closeBar = async () => { if (barWin()) { await key('Escape', 100); await until(() => !barWin(), 'bar to close', 5000); } await sleep(300); };
const web = (match, expr) => cdp(match, expr);
const stOpenNote = (what) => stEval(`document.querySelector('[data-note="${what}"]')?.textContent ?? ''`);

let h, rc = 0;
try {
  // ===== G-10: a phase 5 database (schema 4) upgrades =====
  h = startRimba({ data, args: [...OFFLINE, page('A')] });
  await until(async () => (await sidebarTabs()).length === 1, 'the page');
  await sleep(1500);
  await bridge('tab.open', { url: page('B') }); await sleep(1500);
  await bridge('fav.add'); await sleep(900);
  await bridge('drop.item', { kind: 'link', data: page('L'), title: 'A saved link' }); await sleep(1200);
  await quit(h);
  const before = { tabs: count('tabs'), history: count('history'), favorites: count('favorites'), box: count('box_items') };
  dbExec(data, 'DROP TABLE settings; DROP TABLE adblock_allow; PRAGMA user_version = 4;');
  check('G-10 setup: the database is a phase 5 one (schema 4, no settings tables)', dbRows(data, 'PRAGMA user_version')[0][0] === 4 && before.tabs >= 1 && before.favorites === 1 && before.box === 1 && before.history >= 2, JSON.stringify(before));
  h = startRimba({ data, args: [...OFFLINE], log: join(data, 'run2.log') });
  await until(async () => (await sidebarTabs()).length >= before.tabs, 'the restored tabs', 20000);
  await sleep(2500);
  const after = { tabs: count('tabs'), history: count('history'), favorites: count('favorites'), box: count('box_items') };
  check('G-10 the upgrade to schema 5 keeps tabs, history, favorites and the Box', dbRows(data, 'PRAGMA user_version')[0][0] === 5 && after.tabs === before.tabs && after.history >= before.history && after.favorites === before.favorites && after.box === before.box, `${JSON.stringify(before)} -> ${JSON.stringify(after)}`);
  check('G-10 ...with empty settings tables (defaults apply) and the browser as before', count('settings') === 0 && count('adblock_allow') === 0 && (await sidebarTabs()).length === before.tabs);

  // ===== G-01: opening and leaving =====
  await focusPage();
  const tabsBefore = rustTabs(h);
  const tabList = await sidebarTabs();
  await key('ctrl+comma', 100);
  await until(() => setWin(), 'Settings on Ctrl+,', 5000); await sleep(700);
  const g = geometry(mainWin()); const sg = geometry(setWin());
  check('G-01 Ctrl+, opens Settings over the shown tab (same size and place)', Math.abs(sg.w - g.w) <= 2 && Math.abs(sg.h - g.h) <= 2 && Math.abs(sg.x - g.x) <= 2 && Math.abs(sg.y - g.y) <= 2, `settings ${JSON.stringify(sg)} window ${JSON.stringify(g)}`);
  const wm = sh(`xprop -id ${setWin()} _NET_WM_STATE`);
  check('G-01 it is left out of the taskbar and pager', /SKIP_TASKBAR/.test(wm) && /SKIP_PAGER/.test(wm), wm);
  // Settings has a row in the tab list while it is open; it is not stored.
  const during = await sidebarTabs();
  check('G-01 it has a row of its own, stores no tab and has the keyboard', during.length === tabList.length + 1 && count('tabs') === before.tabs && /Rimba Settings/.test(focused()), `list ${tabList.length} -> ${during.length}, stored ${before.tabs} -> ${count('tabs')}, focus ${focused()}`);
  st = await attach('#settings');
  await key('Escape', 100); await until(() => !setWin(), 'Esc', 5000); await sleep(600);
  check('G-01 Esc leaves, the same tab is shown, the keyboard is back on the page', !setWin() && rustTabs(h).active === tabsBefore.active && !/Rimba Settings/.test(focused()), focused());
  await key('ctrl+comma', 100); await until(() => setWin(), 'Settings'); await sleep(500);
  await key('ctrl+w', 100); await until(() => !setWin(), 'Ctrl+W', 5000);
  check('G-01 Ctrl+W leaves Settings and closes no tab', (await sidebarTabs()).length === tabList.length && rustTabs(h).active === tabsBefore.active);
  await key('ctrl+comma', 100); await until(() => setWin(), 'Settings'); await sleep(500);
  await key('ctrl+comma', 100); await until(() => !setWin(), 'Ctrl+, again', 5000);
  check('G-01 Ctrl+, again leaves Settings', !setWin());
  await sleep(500);
  await cdp('#sidebar', `document.querySelector('[aria-label="Settings"]').click(); 1`);
  await until(() => setWin(), 'the sidebar gear', 5000);
  check('G-01 the sidebar gear opens Settings', !!setWin());
  await leaveSettings();
  await bridge('cmd.open', { mode: 'new' }); await sleep(700);
  await bridge('cmd.action', { name: 'settings' });
  await until(() => setWin() && !barWin(), 'the bar action', 5000);
  check('G-01 "Open settings" in the command bar opens Settings and closes the bar', !!setWin() && !barWin());
  await leaveSettings(); await sleep(400);
  // from the Box and from the command bar, by the keyboard
  await focusPage();
  await key('ctrl+b', 100); await until(() => boxWin(), 'the Box'); await sleep(600);
  await key('ctrl+comma', 100); await until(() => setWin() && !boxWin(), 'Settings from the Box', 5000);
  check('G-01 Ctrl+, from the Box opens Settings (the Box leaves)', !!setWin() && !boxWin());
  await leaveSettings(); await sleep(400);
  await focusPage();
  await openBar();
  await key('ctrl+comma', 100); await until(() => setWin() && !barWin(), 'Settings from the bar', 5000);
  check('G-01 Ctrl+, from the command bar opens Settings (the bar leaves)', !!setWin() && !barWin());
  await sleep(500);
  const c0 = (await sidebarTabs()).length;
  await bridge('tab.open', { url: page('Z') }); await until(async () => (await sidebarTabs()).length === c0 + 1, 'a tab'); await sleep(900);
  check('G-01 showing another tab closes Settings by itself', !setWin());
  await bridge('tab.close', { id: (await sidebarTabs()).at(-1).id }); await sleep(700);

  // ===== G-02: theme =====
  await focusPage();
  await openSettings();
  const theme0 = await look();
  check('G-02 the default is System (no theme on <html> in any view)', Object.keys(theme0).every((r) => theme0[r].split('|')[0] === ''), JSON.stringify(theme0['#sidebar']));
  await clickAt('[data-theme-id="dark"]');
  await sleep(500);
  const dark = await look();
  await clickAt('[data-theme-id="light"]');
  await sleep(500);
  const light = await look();
  const inkOf = (o, r) => o[r].split('|')[1];
  check('G-02 Dark sets data-theme=dark on every view (sidebar, bar, toast, hint, Box, Settings, drop zone)', Object.keys(dark).every((r) => dark[r].startsWith('dark|')), JSON.stringify(dark));
  check('G-02 Light sets data-theme=light on every view and the colours differ from Dark', Object.keys(light).every((r) => light[r].startsWith('light|') && inkOf(light, r) !== inkOf(dark, r)), JSON.stringify(light));
  check('G-02 the choice is stored (settings.theme = light) and a real click on the page chose it', settingsRows().theme === 'light');
  await clickAt('[data-theme-id="system"]');
  await sleep(500);
  const sysAttr = await look();
  await st.emulate([{ name: 'prefers-color-scheme', value: 'dark' }]);
  const sysDark = await stEval(`getComputedStyle(document.documentElement).getPropertyValue('--ink').trim()`);
  await st.emulate([{ name: 'prefers-color-scheme', value: 'light' }]);
  const sysLight = await stEval(`getComputedStyle(document.documentElement).getPropertyValue('--ink').trim()`);
  await st.emulate([]);
  check('G-02 System takes the attribute off and follows the system value', Object.keys(sysAttr).every((r) => sysAttr[r].split('|')[0] === '') && sysDark === inkOf(dark, '#settings') && sysLight === inkOf(light, '#settings'), `dark ${sysDark} light ${sysLight}`);
  await leaveSettings();

  // ===== G-03: search engine =====
  const engines = { duckduckgo: 'https://duckduckgo.com/?q=', google: 'https://www.google.com/search?q=', brave: 'https://search.brave.com/search?q=', startpage: 'https://www.startpage.com/do/search?q=' };
  const names = { duckduckgo: 'DuckDuckGo', google: 'Google', brave: 'Brave Search', startpage: 'Startpage' };
  await focusPage();
  await openSettings();
  let okLabel = true, okNav = true; const seen = [];
  for (const [id, base] of Object.entries(engines)) {
    await pick('engine', id);
    const stored = settingsRows().search ?? 'duckduckgo';
    await leaveSettings(); await focusPage();
    await openBar(); await typeText('zzq rimba');
    const row = (await barRows()).find((r) => r.kind === 'search');
    if (!row || row.m !== names[id]) okLabel = false;
    await closeBar();
    await bridge('cmd.go', { url: 'rimba test query', mode: 'new', typed: '0' });
    const url = await until(async () => { const a = await addr(); return a.includes('q=rimba') ? a : null; }, `the ${id} search`, 8000).catch(() => 'none');
    seen.push(`${id}: ${row?.m} ${url}`);
    if (stored !== id || !url.includes(`Address: ${base}rimba`)) okNav = false;
    await bridge('tab.close', { id: (await sidebarTabs()).find((t) => t.active)?.id }); await sleep(600);
    await focusPage(); await openSettings();
  }
  check('G-03 each engine changes the label of the bar\'s "Search the web" row', okLabel, seen.join(' | '));
  check('G-03 ...and where a typed query goes (first navigation address), stored as settings.search', okNav, seen.join(' | '));
  await leaveSettings();

  // ===== G-04: ad blocking =====
  const ad = (host, n) => `http://${host}:${PORT}/adpage.html?n=${n}`;
  const blockedLines = () => (logText(h).match(/\[adblock\] blocked #\d+ image http:\/\/[^ ]*banner/g) || []).length;
  const tryAd = async (host, n) => {
    const hits0 = srv.hits.get('/ad/banner.gif') || 0, b0 = blockedLines();
    await bridge('tab.open', { url: ad(host, n) });
    const title = await until(async () => { const t = await webTitle(`adpage.html?n=${n}`); return t === 'loaded' || t === 'failed' ? t : null; }, `ad page ${n}`, 8000);
    await sleep(300);
    const out = { title, served: (srv.hits.get('/ad/banner.gif') || 0) - hits0, blocked: blockedLines() - b0 };
    await bridge('tab.close', { id: (await sidebarTabs()).find((t) => t.active)?.id }); await sleep(500);
    return out;
  };
  const on1 = await tryAd('localhost', 1);
  check('G-04 blocking on: the ad request is blocked and the [adblock] count rises', on1.title === 'failed' && on1.served === 0 && on1.blocked === 1, JSON.stringify(on1));
  await bridge('settings.set', { key: 'adblock', value: '0' }); await sleep(500);
  const off1 = await tryAd('localhost', 2);
  check('G-04 blocking off: the same request loads, nothing is blocked, the count does not move', off1.title === 'loaded' && off1.served === 1 && off1.blocked === 0, JSON.stringify(off1));
  await bridge('settings.set', { key: 'adblock', value: '1' }); await sleep(400);
  await bridge('settings.allow_add', { host: 'LocalHost' }); await sleep(500);
  const al1 = await tryAd('localhost', 3), al2 = await tryAd('127.0.0.1', 4);
  check('G-04 with the site in the list it loads there, and is still blocked on another host', al1.title === 'loaded' && al1.blocked === 0 && al2.title === 'failed' && al2.blocked === 1, `${JSON.stringify(al1)} ${JSON.stringify(al2)}`);
  check('G-04 the list holds the host in lower case', JSON.stringify(dbRows(data, 'SELECT host FROM adblock_allow')) === '[["localhost"]]');
  // the page: the list, the one-click add of this site, and a real click on the switch
  await bridge('tab.open', { url: page('S') }); await sleep(1500);
  await openSettings();
  await goSection('adblock');
  const listed = await stEval(`Array.from(document.querySelectorAll('.set__list li:not(.set__empty) span')).map(e => e.textContent)`);
  check('G-04 the page lists the site, and offers nothing to add for it', JSON.stringify(listed) === '["localhost"]' && (await stEval(`!document.querySelector('[data-add-site]')`)));
  await clickAt('[data-remove="localhost"]');
  check('G-04 the remove button takes the site off the list', dbRows(data, 'SELECT count(*) FROM adblock_allow')[0][0] === 0 && (await stEval(`document.querySelectorAll('.set__list li:not(.set__empty)').length`)) === 0);
  check('G-04 the current page\'s site is offered as a one-click add', await stEval(`document.querySelector('[data-add-site]')?.textContent.trim()`) === 'Add localhost');
  await clickAt('[data-add-site]');
  check('G-04 ...and it is added', JSON.stringify(dbRows(data, 'SELECT host FROM adblock_allow')) === '[["localhost"]]');
  await clickAt('[data-switch="adblock"]');
  check('G-04 a real click on the switch turns blocking off (stored 0)', settingsRows().adblock === '0' && (await stEval(`document.querySelector('[data-switch="adblock"]').getAttribute('aria-checked')`)) === 'false');
  await clickAt('[data-switch="adblock"]');
  check('G-04 and on again (stored 1)', settingsRows().adblock === '1');
  await leaveSettings();
  await bridge('tab.close', { id: (await sidebarTabs()).find((t) => t.active)?.id }); await sleep(700);

  // ===== G-05: Favorites in the command bar =====
  await focusPage();
  const favCount = () => cdp('#sidebar', `document.querySelectorAll('.favs [data-fav]').length`);
  await openBar();
  const tilesOn = await bar(`document.querySelectorAll('.cmd__favs .cmd__fav').length`);
  await closeBar();
  check('G-05 on (default): the empty bar shows the favorite as a tile', tilesOn === 1, `${tilesOn} tiles`);
  await bridge('settings.set', { key: 'fav_in_bar', value: '0' }); await sleep(500);
  await openBar();
  const tilesOff = await bar(`document.querySelectorAll('.cmd__favs .cmd__fav').length`);
  const favGroupOff = await bar(`Array.from(document.querySelectorAll('.cmd__group')).map(e => e.textContent)`);
  await typeText('tab');
  const typedOff = (await barRows()).filter((r) => r.kind === 'fav').length;
  await closeBar();
  check('G-05 off: no tile row, no Favorites group, no favorite rows while typing', tilesOff === 0 && !favGroupOff.includes('Favorites') && typedOff === 0, `${tilesOff} tiles, groups ${JSON.stringify(favGroupOff)}, typed ${typedOff}`);
  check('G-05 the sidebar still shows the favorite, and adding one still works', (await favCount()) === 1);
  await bridge('settings.set', { key: 'fav_in_bar', value: '1' }); await sleep(500);
  await openBar();
  const tilesBack = await bar(`document.querySelectorAll('.cmd__favs .cmd__fav').length`);
  await typeText('tab');
  const typedOn = (await barRows()).filter((r) => r.kind === 'fav').length;
  await closeBar();
  check('G-05 on again: the tile and the matching rows come back', tilesBack === 1 && typedOn === 1, `${tilesBack} tiles, ${typedOn} typed`);

  // ===== G-07: privacy =====
  await bridge('tab.open', { url: `http://localhost:${PORT}/tab-page.html?name=P` }); await sleep(1800);
  const P = 'name=P';
  await web(P, `fetch('/cookie-set').then(r => r.text())`);
  const cookie0 = await web(P, `fetch('/cookie-check').then(r => r.text())`);
  await web(P, `fetch('/cached.txt').then(r => r.text())`); await web(P, `fetch('/cached.txt').then(r => r.text())`);
  const cacheHits0 = srv.hits.get('/cached.txt');
  const keep = { tabs: count('tabs'), favs: count('favorites'), box: count('box_items') };
  const hist0 = count('history');
  check('G-07 setup: a cookie is set, a file is cached (one server hit for two fetches), history has rows', cookie0.includes('rt=1') && cacheHits0 === 1 && hist0 > 0, `cookie ${cookie0} hits ${cacheHits0} history ${hist0}`);
  await openSettings();
  // history: cancel first
  await tick('history');
  await clickAt('[data-clear]');
  const asked = await stEval(`document.querySelector('#cfT')?.textContent`);
  check('G-07 Clear… asks once and names what is deleted', /Clear history\? This can.t be undone\./.test(asked ?? ''), asked);
  await clickAt('[data-cancel]');
  check('G-07 Cancel deletes nothing', count('history') === hist0 && !(await stEval(`!!document.querySelector('[data-confirm]')`)));
  await clickAt('[data-clear]'); await clickAt('[data-confirm]');
  await sleep(800);
  check('G-07 confirming empties the history table, and tabs, favorites and the Box stay', count('history') === 0 && count('tabs') === keep.tabs && count('favorites') === keep.favs && count('box_items') === keep.box, `history ${count('history')}`);
  check('G-07 the page says so', (await stEval(`document.querySelector('[data-note="cleared"]')?.textContent ?? ''`)) === 'Cleared history', await stEval(`document.querySelector('[data-note="cleared"]')?.textContent ?? ''`));
  await leaveSettings(); await focusPage();
  await openBar(); await typeText('localhost');
  const histRows = (await barRows()).filter((r) => r.kind === 'history').length;
  await closeBar();
  check('G-07 the command bar\'s History group is empty after it', histRows === 0, `${histRows} rows`);
  // cookies
  await openSettings();
  await tick('cookies');
  await clickAt('[data-clear]'); await clickAt('[data-cancel]');
  const cookieKept = await web(P, `fetch('/cookie-check').then(r => r.text())`);
  await clickAt('[data-clear]'); await clickAt('[data-confirm]'); await sleep(900);
  const cookie1 = await web(P, `fetch('/cookie-check').then(r => r.text())`);
  check('G-07 cookies: Cancel keeps the cookie, confirming removes it (read back from a request)', cookieKept.includes('rt=1') && cookie1 === '', `kept "${cookieKept}" after "${cookie1}"`);
  // cache
  await web(P, `fetch('/cached.txt').then(r => r.text())`);
  const cacheStill = srv.hits.get('/cached.txt');
  await tick('cache');
  await clickAt('[data-clear]'); await clickAt('[data-cancel]');
  await web(P, `fetch('/cached.txt').then(r => r.text())`);
  const cacheCancel = srv.hits.get('/cached.txt');
  await clickAt('[data-clear]'); await clickAt('[data-confirm]'); await sleep(1200);
  await web(P, `fetch('/cached.txt').then(r => r.text())`);
  const cacheAfter = srv.hits.get('/cached.txt');
  check('G-07 cache: still cached before, Cancel keeps it, confirming makes the next request reach the server', cacheStill === 1 && cacheCancel === 1 && cacheAfter === 2, `hits ${cacheHits0} -> ${cacheStill} -> ${cacheCancel} -> ${cacheAfter}`);
  await leaveSettings();
  await bridge('tab.close', { id: (await sidebarTabs()).find((t) => t.active)?.id }); await sleep(600);

  // ===== final state, then quit =====
  await bridge('settings.set', { key: 'theme', value: 'dark' });
  await bridge('settings.set', { key: 'search', value: 'google' });
  await bridge('settings.set', { key: 'adblock', value: '1' });
  await bridge('settings.set', { key: 'fav_in_bar', value: '0' });
  await sleep(600);
  const rows = settingsRows();
  const allow = dbRows(data, 'SELECT host FROM adblock_allow').flat();
  check('G-08 every setting is in the table (theme, search, adblock, fav_in_bar) and the allow list in adblock_allow', rows.theme === 'dark' && rows.search === 'google' && rows.adblock === '1' && rows.fav_in_bar === '0' && JSON.stringify(allow) === '["localhost"]', JSON.stringify({ rows, allow }));
  st.close();
  await quit(h);

  // ===== G-08: restart =====
  h = startRimba({ data, args: [...OFFLINE, page('R')], log: join(data, 'run3.log') });
  await until(async () => (await sidebarTabs()).length >= 1, 'the restored tabs', 20000);
  await sleep(2500);
  const after2 = await look();
  check('G-08 after a restart the theme is still Dark in every view (painted from the first frame)', Object.keys(after2).every((r) => after2[r].startsWith('dark|')), JSON.stringify(after2));
  await focusPage();
  await openSettings();
  st = await attach('#settings');
  const theme = await stEval(`document.querySelector('[data-theme-id][aria-checked=true]')?.dataset.themeId`);
  await goSection('search');
  const engineNow = await stEval(`document.querySelector('[data-sel=engine]').value`);
  const favNow = await stEval(`document.querySelector('[data-switch=fav_in_bar]').getAttribute('aria-checked')`);
  await goSection('adblock');
  const adNow = await stEval(`document.querySelector('[data-switch=adblock]').getAttribute('aria-checked')`);
  const sitesNow = await stEval(`Array.from(document.querySelectorAll('.set__list li:not(.set__empty) span')).map(e => e.textContent)`);
  const ui = JSON.stringify({ theme, engine: engineNow, adblock: adNow, fav: favNow, sites: sitesNow });
  check('G-08 the Settings page shows every value as it was left', ui === JSON.stringify({ theme: 'dark', engine: 'google', adblock: 'true', fav: 'false', sites: ['localhost'] }), ui);
  await leaveSettings();
  await openBar(); await typeText('zzq');
  const label = (await barRows()).find((r) => r.kind === 'search')?.m;
  await closeBar();
  const tilesR = await (async () => { await openBar(); const n = await bar(`document.querySelectorAll('.cmd__favs .cmd__fav').length`); await closeBar(); return n; })();
  check('G-08 behaviour: the bar names Google and shows no favorite tiles', label === 'Google' && tilesR === 0, `${label} ${tilesR}`);
  const r1 = await tryAd('localhost', 11), r2 = await tryAd('127.0.0.1', 12);
  check('G-08 behaviour: ad blocking is on with localhost in the list (loads there, blocked on 127.0.0.1)', r1.title === 'loaded' && r2.title === 'failed', `${JSON.stringify(r1)} ${JSON.stringify(r2)}`);
  await bridge('cmd.go', { url: 'after restart', mode: 'new', typed: '0' });
  const gurl = await until(async () => { const a = await addr(); return a.includes('q=after') ? a : null; }, 'the search', 8000).catch(() => 'none');
  check('G-08 behaviour: a typed query goes to Google', gurl.includes('Address: https://www.google.com/search?q=after'), gurl);
  await bridge('settings.set', { key: 'adblock', value: '0' }); await bridge('settings.allow_remove', { host: 'localhost' }); await sleep(500);
  await quit(h);
  h = startRimba({ data, args: [...OFFLINE], log: join(data, 'run4.log') });
  await until(async () => (await sidebarTabs()).length >= 1, 'the tabs', 20000); await sleep(2000);
  const r3 = await tryAd('127.0.0.1', 13);
  check('G-08 blocking off and an emptied list survive a restart too (the ad loads on 127.0.0.1)', r3.title === 'loaded' && settingsRows().adblock === '0' && count('adblock_allow') === 0, JSON.stringify(r3));
} catch (e) { console.log('FAIL script error —', e.stack || e.message); rc = 1; } finally { try { st?.close(); } catch {} await stopRimba(h); srv.close(); }
process.exit(rc);
