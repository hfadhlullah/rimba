// What Settings and the tab menu say on Windows about what is not there yet or lives elsewhere, and
// that bookmarks are found in Chrome's and Firefox's Windows folders and come in.
//   node w06-words.mjs     (tools/windows/e2e.ps1)
import { mkdtempSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, check, results, startRimba, stopRimba, until, serve, bridge, dbRows, shot, named, TMP, WIN } from './lib.mjs';

const home = mkdtempSync(join(TMP, 'rimba-w06h-')), data = mkdtempSync(join(TMP, 'rimba-w06-')), srv = serve(8193);
const chrome = join(home, 'AppData/Local/Google/Chrome/User Data/Default'); mkdirSync(chrome, { recursive: true });
writeFileSync(join(chrome, 'Bookmarks'), JSON.stringify({ version: 1, roots: { bookmark_bar: { type: 'folder', name: 'Bar', children: [{ type: 'url', name: 'Alpha', url: 'https://alpha.test/' }] } } }));
const pic = async (n) => process.env.SHOTS && shot(join(process.env.SHOTS, `${n}.png`));
const h = startRimba({ data, args: ['http://localhost:8193/tab-page.html?name=A'], env: { RIMBA_IMPORT_HOME: home } });
const st = (js) => cdp('#settings', js), sec = async (id) => { await st(`document.querySelector('.set__nl[data-sec="${id}"]').click(); 1`); await sleep(500); };
const text = () => st("document.querySelector('.set__body, main, body').innerText");
try {
  await until(() => cdp('#sidebar', '1'), 'the sidebar', 30000); await sleep(1500);
  await bridge('sidebar.pin', { on: '1' }); await sleep(600);
  await cdp('#sidebar', "document.querySelector('.tabs [data-tab]').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 60, clientY: 200 })); 1"); await sleep(400);
  const menu = await cdp('#sidebar', "[...document.querySelectorAll('.menu button')].map(b => b.textContent.trim()).join()");
  check('the tab menu offers a new window only where there are several', menu.includes('Rename tab') && menu.includes('Move to new window') === !WIN, menu); await pic('menu');
  await cdp('#sidebar', "document.querySelector('.menu-scrim').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); 1");
  await cdp('#sidebar', "document.getElementById('settingsBtn').click(); 1"); await until(() => named('Rimba Settings'), 'Settings'); await sleep(1000);
  await sec('vault'); const v = await text(); await pic('vault');
  check('the vault starts off on Windows, and Settings says how to turn it on', v.includes('Open Rimba Vault') === !WIN && v.includes('Turn it on in Extensions') === WIN, v.slice(-160));
  await sec('extensions'); const x = await text(); await pic('extensions');
  check('Extensions names the folder of this system', WIN ? x.includes('%LOCALAPPDATA%\\Rimba\\extensions') && !x.includes('~/') : x.includes('~/.local/share/rimba/extensions'), x.slice(-160));
  await sec('search'); await until(() => st("!document.querySelector('[data-import-btn=chrome]').disabled"), 'Chrome to be found'); await pic('import');
  check('Chrome is found in its Windows folder, Firefox is not there', (await st("document.querySelector('[data-import-btn=firefox]').disabled")) === true);
  await st("document.querySelector('[data-import-btn=chrome]').click(); 1"); await until(() => st("/1/.test(document.querySelector('[data-note=import-chrome]')?.textContent ?? '')"), 'the import');
  check('its bookmark comes in', JSON.stringify(dbRows(data, "select * from box_items")).includes('alpha.test'), await st("document.querySelector('[data-note=import-chrome]').textContent"));
} catch (e) { check('w06 ran to the end', false, e.stack || e.message); } finally { await stopRimba(h); srv.close(); }
const bad = results.filter((r) => !r.ok); console.log(bad.length ? `${bad.length} FAILED` : 'ALL PASS'); process.exit(bad.length ? 1 : 0);
