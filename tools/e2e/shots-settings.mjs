// Screenshots of the Settings window for the design check (G-11), light and dark, at 1280x800
// (the tab window as it opens) and 1440x900 (maximised), and once narrow (stacked, 880 wide):
// the page with an allow list and an import result, and a confirm. The theme is chosen the way a
// person does, through Settings, so this also shows each theme choice painting every part of the page.
// Usage: OUT=<dir> node shots-settings.mjs     (see run.sh; display 1440x900)
import { mkdtempSync, writeFileSync, mkdirSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { sleep, sh, geometry, click, check, startRimba, stopRimba, until, bridge, sidebarTabs, mainWin, named, attach, shot, screenOfEl, TMP } from './lib.mjs';

const out = process.env.OUT || '.';
const root = mkdtempSync(join(TMP, 'rimba-shots-settings-'));
const home = join(root, 'home');
mkdirSync(join(home, '.config/google-chrome/Default'), { recursive: true });
mkdirSync(join(home, '.mozilla/firefox/abc.default'), { recursive: true });
writeFileSync(join(home, '.config/google-chrome/Default/Bookmarks'), JSON.stringify({ roots: { bookmark_bar: { type: 'folder', children: [
  { type: 'url', name: 'Alpha site', url: 'https://alpha.test/' }, { type: 'url', name: 'Beta article', url: 'https://beta.test/post' }, { type: 'url', name: 'Gamma', url: 'https://gamma.test/' }] } } }));
execFileSync('python3', ['-I', '-c', `
import sqlite3,sys
c=sqlite3.connect(sys.argv[1])
c.executescript("""
CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT);
CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, title TEXT);
INSERT INTO moz_places VALUES (1,'https://delta.test/','Delta'),(2,'http://echo.test/a','Echo');
INSERT INTO moz_bookmarks VALUES (1,1,1,'Delta mark'),(2,1,2,'Echo');
""")
c.commit()
`, join(home, '.mozilla/firefox/abc.default/places.sqlite')]);

mkdirSync(join(root, 'data'), { recursive: true });
const setWin = () => named('Rimba Settings');
const win = () => geometry(mainWin());
const crop = (name) => {
  const g = win(), tmp = join(root, 'full.png');
  shot(tmp);
  execFileSync('magick', [tmp, '-crop', `${g.w}x${g.h}+${g.x}+${g.y}`, '+repage', join(out, name)]);
  console.log(`   shot ${name} (${g.w}x${g.h})`);
};
let h, st;
const stEval = (e) => st.eval(e);
const clickAt = async (sel) => { const p = await screenOfEl(st, setWin(), sel); await click(p.x, p.y); await sleep(500); };
const show = async () => { if (!setWin()) { await bridge('settings.open'); await until(() => setWin(), 'Settings', 5000); } await sleep(1300); };
const hide = async () => { if (setWin()) { await bridge('settings.close', { back: '1' }); await until(() => !setWin(), 'Settings to close', 5000); } await sleep(400); };
try {
  h = startRimba({ data: join(root, 'data'), args: ['--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1', 'http://localhost:9/'], env: { RIMBA_IMPORT_HOME: home } });
  await until(async () => (await sidebarTabs()).length >= 1, 'the tab', 20000); await sleep(2000);
  for (const host of ['example.com', 'news.example.org', 'localhost']) await bridge('settings.allow_add', { host });
  await show();
  st = await attach('#settings');
  await clickAt('[data-import-btn="chrome"]');
  await until(async () => (await stEval(`document.querySelector('[data-note="import-chrome"]')?.textContent ?? ''`)).startsWith('Imported'), 'the import', 8000);
  await bridge('toast.hide');
  await hide();
  for (const [size, max] of [['1280x800', false], ['1440x900', true]]) {
    if (max) { await bridge('window.max'); await sleep(2500); await bridge('toast.hide'); }
    for (const theme of ['light', 'dark']) {
      await bridge('settings.set', { key: 'theme', value: theme }); await sleep(500);
      await show();
      crop(`settings-${theme}-${size}.png`);
      await clickAt('[data-clear="history"]'); await sleep(300);
      crop(`settings-${theme}-${size}-confirm.png`);
      await stEval(`document.querySelector('[data-cancel]').click(); 1`);
      await hide();
    }
  }
  // narrow: stacked
  await bridge('window.max'); await sleep(2500);
  sh(`xdotool windowsize ${mainWin()} 880 700`); await sleep(2000);
  await bridge('settings.set', { key: 'theme', value: 'light' }); await sleep(400);
  await show();
  const cols = await stEval(`getComputedStyle(document.querySelector('.cols')).gridTemplateColumns.split(' ').length`);
  crop('settings-light-880x700.png');
  check('G-11 narrow (880 wide): one column', cols === 1, `${cols} columns`);
  await hide();
  await bridge('window.max'); await sleep(2500);
  await show();
  const cols2 = await stEval(`getComputedStyle(document.querySelector('.cols')).gridTemplateColumns.split(' ').length`);
  const fonts = await stEval(`JSON.stringify([getComputedStyle(document.querySelector('.head__t')).fontFamily.split(',')[0], getComputedStyle(document.querySelector('.lbl')).fontFamily.split(',')[0], Array.from(document.querySelectorAll('h2')).map(e => e.textContent.trim()), getComputedStyle(document.querySelector('.settings')).scrollbarWidth, document.body.innerText.includes('—')])`);
  check('G-11 wide (1440): two columns; title in Instrument Serif, text in Figtree; sections Appearance, Ad blocking, Search & Box, Privacy; no em dash', cols2 === 2 && fonts === JSON.stringify(['"Instrument Serif"', 'Figtree', ['Appearance', 'Ad blocking', 'Search & Box', 'Privacy'], 'none', false]), `${cols2} columns ${fonts}`);
  await hide();
} catch (e) { console.log('FAIL script error —', e.stack || e.message); } finally { try { st?.close(); } catch {} await stopRimba(h); }
