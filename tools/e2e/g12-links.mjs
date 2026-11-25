// G-07, G-08 (popup part): links and popups. target=_blank and window.open without features open
// a foreground tab; middle-click and Ctrl+click open a background tab after the current one; a
// window.open popup with features opens its own window and keeps window.opener, so it can post
// back; a page in a popup still cannot reach rimba://.
import { sleep, cdp, sh, windowId, geometry, click, move, startRimba, stopRimba, logText, until, serve, webPages, sidebarTabs, check, targets, shot } from './lib.mjs';
const out = process.env.OUT || '.';
const srv = serve(8130);
const h = startRimba({ args: ['http://localhost:8130/links-test.html'] });
const names = async () => (await sidebarTabs()).map((t) => t.title);
const active = async () => (await sidebarTabs()).find((t) => t.active)?.title;
const rect = async (id) => cdp('links-test.html', `(() => { const r = document.getElementById('${id}').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
const backToLinks = async () => { const t = (await sidebarTabs()).find((x) => x.title === 'Links'); await (await import('./lib.mjs')).bridge('tab.activate', { id: String(t.id) }); await sleep(1200); };
const jiggle = async (x, y) => { move(x - 40, y - 30); await sleep(150); move(x, y); await sleep(300); };
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'links page');
  await sleep(2000);
  const g = geometry(windowId());
  const at = async (id) => { const r = await rect(id); return [g.x + r[0], g.y + r[1]]; };
  let p = await at('blank'); await click(...p); await sleep(2500);
  check('G-07 target=_blank opens a new foreground tab', (await names()).length === 2 && (await active()) === 'Tab BLANK', JSON.stringify(await names()) + ' active ' + await active());
  await backToLinks();
  p = await at('open'); await click(...p); await sleep(2500);
  check('G-07 window.open without features opens a foreground tab', (await names()).length === 3 && (await active()) === 'Tab WOPEN', JSON.stringify(await names()));
  await backToLinks();
  p = await at('plain'); await jiggle(...p); sh('xdotool click 2'); await sleep(2500);
  const n = await names();
  check('G-07 middle-click opens a background tab right after the current one', n.length === 4 && n[1] === 'Tab PLAIN' && (await active()) === 'Links', JSON.stringify(n) + ' active ' + await active());
  p = await at('blank'); await jiggle(...p); sh('xdotool keydown ctrl click 1 keyup ctrl'); await sleep(2500);
  const n2 = await names();
  check('G-07 Ctrl+click opens a background tab after the current one', n2.length === 5 && n2[1] === 'Tab BLANK' && (await active()) === 'Links', JSON.stringify(n2));
  // popup
  p = await at('popup'); await jiggle(...p); sh('xdotool click 1'); await sleep(3000);
  const popups = (await targets()).filter((t) => t.type === 'page' && t.url.includes('popup-test.html'));
  check('G-07 window.open with features opens a popup window with window.opener', popups.length === 1 && popups[0].title === 'Sign in popup with opener', popups.map((t) => t.title).join(','));
  check('G-07 the popup is not a tab', (await names()).length === 5, String((await names()).length));
  const wins = sh('xdotool search --onlyvisible --name "Sign in" 2>/dev/null || true').split('\n').filter(Boolean);
  console.log('   popup windows visible:', wins.length);
  shot(`${out}/g12-popup.png`);
  // G-08: from the popup, rimba:// is refused
  await cdp('popup-test.html', "fetch('rimba://ui/_bridge/log?msg=BRIDGE_FROM_POPUP', {method:'POST', mode:'no-cors'}).catch(()=>1); new Image().src='rimba://ui/_bridge/sidebar.pin?on=1'; 1");
  await sleep(800);
  // finish: post back and close
  const pg = geometry(wins[0] || windowId());
  await cdp('popup-test.html', "document.getElementById('done').click(); 1"); await sleep(1500);
  const msg = await cdp('links-test.html', "document.getElementById('msg').textContent");
  check('G-07 the popup posts a message and the opener shows it', msg === 'got: signed-in', msg);
  check('G-07 window.close() in the popup closes its window', (await targets()).filter((t) => t.url.includes('popup-test.html')).length === 0);
  const lg = logText(h);
  check('G-08 a page in a popup cannot reach rimba:// (call refused, nothing pinned)', !lg.includes('BRIDGE_FROM_POPUP') && !lg.includes('pinned=true') && /refused a rimba:\/\//.test(lg), (lg.match(/refused a rimba:/g) || []).length + ' refusals');
  void pg;
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
