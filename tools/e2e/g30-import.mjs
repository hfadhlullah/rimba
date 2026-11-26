// Phase 6: bookmark import (G-06). Chrome and Firefox profiles are fixtures under a folder that
// RIMBA_IMPORT_HOME points at; the real ~/.config and ~/.mozilla are never read.
//  found counts per profile, Import into "Imported from Chrome" / "Imported from Firefox" with the
//  exact titles and addresses, folders and non-http(s) addresses left out, a second import adds
//  nothing, Shelf and Box show them without a restart and after one, a locked Firefox file is read
//  from a copy that is deleted, and empty, missing or corrupt files give a calm message.
// Usage: node g30-import.mjs     (see run.sh; needs `just build`)
import { mkdtempSync, writeFileSync, mkdirSync, existsSync, readdirSync } from 'node:fs';
import { execFileSync, spawn } from 'node:child_process';
import { join } from 'node:path';
import { sleep, sh, geometry, click, check, startRimba, stopRimba, until, bridge, sidebarTabs, mainWin, named, boxWin, dbRows, screenOfEl, attach, TMP } from './lib.mjs';

const root = mkdtempSync(join(TMP, 'rimba-g30-'));
const data = join(root, 'data');
const mk = (name) => { const d = join(root, name); mkdirSync(d, { recursive: true }); return d; };

// ---- fixture homes
const chromeJson = {
  roots: {
    bookmark_bar: { type: 'folder', name: 'Bookmarks bar', children: [
      { type: 'url', name: 'Alpha site', url: 'https://alpha.test/' },
      { type: 'folder', name: 'Reading', children: [
        { type: 'url', name: 'Beta article', url: 'http://beta.test/post?id=7' },
        { type: 'url', name: 'Alpha site (again)', url: 'https://alpha.test/' } ] },
      { type: 'url', name: 'Bookmarklet', url: 'javascript:alert(1)' },
      { type: 'url', name: 'Chrome settings', url: 'chrome://settings' },
      { type: 'url', name: 'A file', url: 'file:///etc/passwd' } ] },
    other: { type: 'folder', name: 'Other bookmarks', children: [ { type: 'url', name: '', url: 'https://gamma.test/page' } ] },
    synced: { type: 'folder', name: 'Mobile', children: [] } },
  version: 1,
};
const expectChrome = [['https://alpha.test/', 'Alpha site'], ['http://beta.test/post?id=7', 'Beta article'], ['https://gamma.test/page', 'gamma.test']].sort();
const homeA = mk('homeA');
mkdirSync(join(homeA, '.config/google-chrome/Default'), { recursive: true });
mkdirSync(join(homeA, '.config/google-chrome/Profile 1'), { recursive: true });
mkdirSync(join(homeA, '.mozilla/firefox/abc.default'), { recursive: true });
writeFileSync(join(homeA, '.config/google-chrome/Default/Bookmarks'), JSON.stringify(chromeJson));
writeFileSync(join(homeA, '.config/google-chrome/Profile 1/Bookmarks'), '{ this is not json');
const ffDb = join(homeA, '.mozilla/firefox/abc.default/places.sqlite');
const makeFirefox = (path) => execFileSync('python3', ['-I', '-c', `
import sqlite3,sys
c=sqlite3.connect(sys.argv[1])
c.executescript("""
CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT);
CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, title TEXT);
INSERT INTO moz_places VALUES (1,'https://delta.test/','Delta page'),(2,'place:sort=8','Recent'),(3,'javascript:void(0)','js'),(4,'http://echo.test/a','Echo page title'),(5,'about:reader?url=x','reader');
INSERT INTO moz_bookmarks VALUES (1,2,NULL,'Menu'),(2,1,1,'Delta mark'),(3,1,2,'Smart folder'),(4,1,3,'Bookmarklet'),(5,1,4,''),(6,1,5,'Reader');
""")
c.commit()
`, path]);
makeFirefox(ffDb);
const expectFirefox = [['https://delta.test/', 'Delta mark'], ['http://echo.test/a', 'Echo page title']].sort();
const homeEmpty = mk('homeEmpty');
const homeBroken = mk('homeBroken');
mkdirSync(join(homeBroken, '.config/chromium/Default'), { recursive: true });
writeFileSync(join(homeBroken, '.config/chromium/Default/Bookmarks'), '');
const homeZero = mk('homeZero');
mkdirSync(join(homeZero, '.config/google-chrome/Default'), { recursive: true });
writeFileSync(join(homeZero, '.config/google-chrome/Default/Bookmarks'), JSON.stringify({ roots: { bookmark_bar: { type: 'folder', children: [] } } }));

const quit = async (h) => { await bridge('window.close'); const t0 = Date.now(); while (Date.now() - t0 < 20000 && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200); };
const setWin = () => named('Rimba Settings');
const key = async (k, wait = 250) => { sh(`xdotool key ${k}`); await sleep(wait); };
const rowsOf = (coll) => dbRows(data, `SELECT url, title, kind, source_host FROM box_items WHERE collection_id = (SELECT id FROM collections WHERE name = '${coll}') ORDER BY url`);
const colCount = () => dbRows(data, 'SELECT count(*) FROM collections')[0][0];
const itemCount = () => dbRows(data, 'SELECT count(*) FROM box_items')[0][0];
let st;
const clickAt = async (sel) => { const p = await screenOfEl(st, setWin(), sel); await click(p.x, p.y); await sleep(500); };
const stEval = (e) => st.eval(e);
const note = (w) => stEval(`document.querySelector('[data-note="${w}"]')?.textContent ?? ''`);
const importLines = (b) => stEval(`Array.from(document.querySelectorAll('[data-import="${b}"] .imp__p')).map(e => e.textContent)`);
const focusPage = async () => { const g = geometry(mainWin()); await click(g.x + 700, g.y + 500); await sleep(300); };
const openSettings = async () => {
  await focusPage();
  if (!setWin()) { await key('ctrl+comma', 100); await until(() => setWin(), 'Settings', 5000); }
  st = st || (await attach('#settings'));
  await sleep(1200); // the scan
  // Phase 8: the page shows one section at a time; the import is in Search and Box.
  await st.eval(`document.querySelector('.set__nl[data-sec="search"]').click()`); await sleep(400);
};
const leave = async () => { if (setWin()) { await key('Escape', 100); await until(() => !setWin(), 'Settings to close', 5000); } await sleep(300); };
const start = async (home, log) => {
  const h = startRimba({ data, args: ['--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1', 'http://localhost:9/'], env: { RIMBA_IMPORT_HOME: home }, log: join(root, log) });
  await until(async () => (await sidebarTabs()).length >= 1, 'the tab', 20000); await sleep(2000);
  st = null;
  return h;
};

let h, lock, rc = 0;
try {
  h = await start(homeA, 'run1.log');
  await openSettings();
  const chromeLines = await importLines('chrome'), ffLines = await importLines('firefox');
  check('G-06 the page finds Chrome: Default counts 3 bookmarks, Profile 1 is unreadable', JSON.stringify(chromeLines) === JSON.stringify(['Chrome, Default: 3 bookmarks', "Chrome, Profile 1: can't read this one"]), JSON.stringify(chromeLines));
  check('G-06 ...and Firefox: 2 bookmarks (folders, place: and javascript: left out)', JSON.stringify(ffLines) === JSON.stringify(['Firefox, abc.default: 2 bookmarks']), JSON.stringify(ffLines));
  await clickAt('[data-import-btn="chrome"]');
  await until(async () => (await note('import-chrome')).startsWith('Imported'), 'the Chrome result', 8000);
  check('G-06 Import (Chrome) says "Imported 3." and that one profile could not be read', (await note('import-chrome')) === "Imported 3. 1 profile couldn't be read.", await note('import-chrome'));
  const got = rowsOf('Imported from Chrome');
  check('G-06 the collection "Imported from Chrome" holds exactly the three link items, titles falling back to the host, no folders or other schemes', JSON.stringify(got.map((r) => [r[0], r[1]])) === JSON.stringify(expectChrome) && got.every((r) => r[2] === 'link') && colCount() === 1 && itemCount() === 3, JSON.stringify(got));
  // locked Firefox file: an exclusive lock held by another process while Rimba imports
  lock = spawn('python3', ['-I', '-c', "import sqlite3,sys,time;c=sqlite3.connect(sys.argv[1],isolation_level=None);c.execute('BEGIN EXCLUSIVE');print('locked',flush=True);time.sleep(12)", ffDb], { stdio: ['ignore', 'pipe', 'inherit'] });
  await new Promise((r) => lock.stdout.once('data', r));
  await clickAt('[data-import-btn="firefox"]');
  await until(async () => (await note('import-firefox')).startsWith('Imported'), 'the Firefox result', 8000);
  lock.kill(); lock = null;
  const ff = rowsOf('Imported from Firefox');
  check('G-06 Import (Firefox, file locked by another process) imports from a copy: "Imported 2.", the exact items', (await note('import-firefox')) === 'Imported 2.' && JSON.stringify(ff.map((r) => [r[0], r[1]])) === JSON.stringify(expectFirefox) && colCount() === 2 && itemCount() === 5, `${await note('import-firefox')} ${JSON.stringify(ff)}`);
  check('G-06 the temporary copy is deleted', !readdirSync(join(data, 'rimba')).some((n) => n.startsWith('import-tmp')), readdirSync(join(data, 'rimba')).join(','));
  // twice
  await clickAt('[data-import-btn="chrome"]');
  await until(async () => (await note('import-chrome')).includes('skipped'), 'the second result', 8000);
  await clickAt('[data-import-btn="firefox"]');
  await until(async () => (await note('import-firefox')).includes('skipped'), 'the second result', 8000);
  check('G-06 a second import adds nothing: "Imported 0, skipped 3 already there." (Chrome) and 2 (Firefox)', (await note('import-chrome')) === "Imported 0, skipped 3 already there. 1 profile couldn't be read." && (await note('import-firefox')) === 'Imported 0, skipped 2 already there.' && itemCount() === 5 && colCount() === 2, `${await note('import-chrome')} | ${await note('import-firefox')} | ${itemCount()} items`);
  // Shelf and Box without a restart
  const shelf = await (await import('./lib.mjs')).cdp('#sidebar', `document.querySelector('.shelf__count').textContent`);
  await leave(); await focusPage();
  await key('ctrl+b', 100); await until(() => boxWin(), 'the Box'); await sleep(900);
  const bx = await attach('#box');
  const tabs = await bx.eval(`Array.from(document.querySelectorAll('.col[role=tab]')).map(e => e.textContent.replace(/\\s+/g, ' ').trim())`);
  check('G-06 the Shelf says Box 5 and the Box shows both collections with their counts, with no restart', shelf === '5' && tabs.includes('All 5') && tabs.includes('Imported from Chrome 3') && tabs.includes('Imported from Firefox 2'), `shelf ${shelf} tabs ${JSON.stringify(tabs)}`);
  bx.close();
  await key('Escape', 100); await until(() => !boxWin(), 'the Box to close'); await sleep(300);
  await quit(h);
  // after a restart
  h = await start(homeEmpty, 'run2.log');
  await focusPage();
  await key('ctrl+b', 100); await until(() => boxWin(), 'the Box'); await sleep(900);
  const bx2 = await attach('#box');
  const tabs2 = await bx2.eval(`Array.from(document.querySelectorAll('.col[role=tab]')).map(e => e.textContent.replace(/\\s+/g, ' ').trim())`);
  check('G-06 after a restart the imported items are still in the Box', tabs2.includes('Imported from Chrome 3') && tabs2.includes('Imported from Firefox 2') && itemCount() === 5, JSON.stringify(tabs2));
  bx2.close(); await key('Escape', 100); await until(() => !boxWin(), 'the Box to close'); await sleep(300);
  // nothing found
  await openSettings();
  const none = await stEval(`document.querySelector('[data-imports="none"]')?.textContent ?? ''`);
  check('G-06 with no browsers found the page says so calmly and has both Import buttons off', none === 'No Chrome or Firefox bookmarks found.' && (await stEval(`Array.from(document.querySelectorAll('[data-import-btn]')).every((b) => b.disabled)`)), none);
  await bridge('settings.import', { browser: 'chrome' }); await sleep(900);
  check('G-06 ...and an import asked for anyway says "No Chrome bookmarks found." and changes nothing', (await note('import-chrome')) === 'No Chrome bookmarks found.' && itemCount() === 5 && colCount() === 2, await note('import-chrome'));
  await leave();
  await quit(h);
  // a corrupt file, and an empty one
  h = await start(homeBroken, 'run3.log');
  await openSettings();
  const brokenLines = await importLines('chrome');
  const disabled = await stEval(`document.querySelector('[data-import-btn="chrome"]')?.disabled`);
  await bridge('settings.import', { browser: 'chrome' }); await sleep(900);
  check('G-06 an unreadable file is shown as such, its Import is disabled, and a forced import says nothing was imported', JSON.stringify(brokenLines) === JSON.stringify(["Chromium"].length ? ["Chrome, Default: can't read this one"] : []) && disabled === true && (await note('import-chrome')) === "Couldn't read the Chrome bookmarks. Nothing was imported." && itemCount() === 5, `${JSON.stringify(brokenLines)} ${disabled} ${await note('import-chrome')}`);
  await leave();
  await quit(h);
  h = await start(homeZero, 'run4.log');
  await openSettings();
  const zeroLines = await importLines('chrome');
  await bridge('settings.import', { browser: 'chrome' }); await sleep(900);
  check('G-06 a bookmarks file with no bookmarks: "0 bookmarks", the Import button is off, a forced import says "No bookmarks found in Chrome." and adds nothing', JSON.stringify(zeroLines) === JSON.stringify(['Chrome, Default: 0 bookmarks']) && (await note('import-chrome')) === 'No bookmarks found in Chrome.' && itemCount() === 5, `${JSON.stringify(zeroLines)} ${await note('import-chrome')}`);
  // an unknown browser name is ignored, never a path
  const before = itemCount();
  await bridge('settings.import', { browser: '../../etc' }); await sleep(600);
  check('G-06 only the names chrome and firefox are accepted (anything else is ignored)', itemCount() === before);
  await leave();
} catch (e) { console.log('FAIL script error —', e.stack || e.message); rc = 1; } finally { try { lock?.kill(); } catch {} try { st?.close(); } catch {} await stopRimba(h); }
process.exit(rc);
