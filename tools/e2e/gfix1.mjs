// Fix round 1 (kaizen run 2026-11-25-browsing-core, findings 1 to 4): checks that failed before the fixes.
//  F1  the console channel cannot open tabs for a page (no gesture, not http(s)); a real middle-click still can
//  F2  a page that calls window.close() closes only its own tab
//  F3  quitting with a popup window open ends the process
//  F4  a background tab that was never shown reports visibilityState hidden
import { sleep, cdp, sh, windowId, geometry, move, startRimba, stopRimba, logText, until, serve, webPages, sidebarTabs, bridge, check, targets, visibility } from './lib.mjs';
const srv = serve(8130);
const up = async () => { try { await fetch(`http://127.0.0.1:${process.env.CDP_PORT || 9222}/json/version`, { signal: AbortSignal.timeout(3000) }); return true; } catch { return false; } };
const names = async () => { try { return (await sidebarTabs()).map((t) => t.title); } catch { return []; } };
const jiggle = async (x, y) => { move(x - 40, y - 30); await sleep(150); move(x, y); await sleep(300); };
const exited = async (h, ms) => { const t0 = Date.now(); while (Date.now() - t0 < ms && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200); return h.proc.exitCode !== null || h.proc.signalCode !== null; };
let h;
try {
  // ---------------- F1: the hostile page, then a real middle-click on the same run
  h = startRimba({ args: ['http://localhost:8130/abuse-test.html'] });
  await until(async () => (await webPages()).length >= 1 && (await sidebarTabs()).length >= 1, 'abuse page');
  await sleep(4000);
  const n1 = (await names()).length;
  const l1 = logText(h);
  check('F1 a page writing __rimba:openbg__ to the console opens no tab (chrome://, file://, javascript:, http without a click, from a frame)', n1 === 1 && !(await targets()).some((t) => /chrome:\/\/version|FORGED|etc\/hostname/.test(t.url)), `${n1} tab(s): ${(await names()).join(',')}`);
  await stopRimba(h); await sleep(2000);

  h = startRimba({ args: ['http://localhost:8130/links-test.html'] });
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'links page');
  await sleep(2000);
  const g = geometry(windowId());
  const rect = async (id) => cdp('links-test.html', `(() => { const r = document.getElementById('${id}').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  const at = async (id) => { const r = await rect(id); return [g.x + r[0], g.y + r[1]]; };
  let p = await at('plain'); await jiggle(...p);
  const front0 = sh('xdotool getactivewindow');
  sh('xdotool click 2'); await sleep(2500);
  const front1 = sh('xdotool getactivewindow');
  check('F4 opening a background tab does not take the front or the focus from the active window', front0 === front1, `${front0} -> ${front1}`);
  const n2 = await names();
  check('F1 a real middle-click on a link still opens a background tab', n2.length === 2 && n2[1] === 'Tab PLAIN', JSON.stringify(n2));
  // a click that is not on a link, then a forged message right after: nothing opens
  p = await at('plain'); await jiggle(p[0] + 300, p[1] + 150); sh('xdotool click 2'); await sleep(300);
  await cdp('links-test.html', "console.debug('__rimba:openbg__http://localhost:8130/tab-page.html?name=AFTERCLICK'); 1"); await sleep(1500);
  check('F1 a forged message after a middle-click that was not on a link opens nothing', (await names()).length === 2, JSON.stringify(await names()));
  // ---------------- F4: the background tab was never shown
  const vis = await visibility();
  check('F4 a background tab that was never shown reports visibilityState hidden', vis.PLAIN === 'hidden', JSON.stringify(vis));
  const ticks = async () => cdp('name=PLAIN', 'window.__ticks()');
  const t0 = await ticks(); await sleep(3000); const t1 = await ticks();
  check('F4 ...and its 100 ms timer is throttled (under 15 ticks in 3 s, 30 unthrottled)', t1 - t0 < 15, `${t1 - t0} ticks in 3 s`);
  // ---------------- F3: a popup open, then a window-manager quit
  p = await at('popup'); await jiggle(...p); sh('xdotool click 1'); await sleep(3000);
  const popups = (await targets()).filter((t) => t.type === 'page' && t.url.includes('popup-test.html'));
  check('F3 setup: the sign-in popup is open', popups.length === 1, String(popups.length));
  // two tabs are open here, so Rimba's own quit (the sidebar close button) is what quits (fix round 2: a window-manager close closes one tab)
  const q0 = Date.now(); await bridge('window.close');
  const done = await exited(h, 15000);
  check('F3 quit with a popup open: the process exits within 15 s', done, done ? `exit ${h.proc.exitCode} after ${Date.now() - q0} ms` : 'still running after 15 s');
  await stopRimba(h); await sleep(2000);

  // ---------------- F2: window.close() in a tab
  h = startRimba({ args: ['http://localhost:8130/tab-page.html?name=KEEP1'] });
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'KEEP1');
  await sleep(1500);
  await bridge('tab.open', { url: 'http://localhost:8130/tab-page.html?name=KEEP2' }); await sleep(1800);
  await bridge('tab.open', { url: 'http://localhost:8130/closer.html' }); await sleep(5000);
  const n3 = await names();
  check('F2 a page calling window.close() closes only its own tab: Rimba still runs with the other tabs', (await up()) && h.proc.exitCode === null && n3.length === 2 && n3.includes('Tab KEEP1') && n3.includes('Tab KEEP2'), `up ${await up()} exit ${h.proc.exitCode} tabs ${JSON.stringify(n3)}`);
  const act = (await sidebarTabs().catch(() => [])).find((t) => t.active);
  check('F2 ...and a neighbour tab is shown', !!act && (await webPages().catch(() => [])).length >= 2, JSON.stringify(act));
  // a tab that closes itself while another tab is shown
  await bridge('tab.open', { url: 'http://localhost:8130/closer.html?bg' });
  await sleep(300);
  await bridge('tab.activate', { id: String((await sidebarTabs())[0].id) }); await sleep(4500);
  const nb = await names();
  check('F2 a tab that closes itself while another tab is shown: only it goes, Rimba runs on', (await up()) && nb.length === 2, JSON.stringify(nb));
  // Rimba's own quit still quits (fix round 2: a window-manager close of one of several tabs now closes that tab, see gfix2.mjs)
  await bridge('window.close');
  check('F2 the sidebar close button quits (exit 0)', (await exited(h, 15000)) && h.proc.exitCode === 0, `exit ${h.proc.exitCode}`);

  // ---------------- F2: the last tab closes itself: that is the last tab going (fix round 2), Rimba quits
  await sleep(2000);
  h = startRimba({ args: ['http://localhost:8130/closer.html'] });
  check('F2 the only tab closes itself: Rimba quits (exit 0)', (await exited(h, 20000)) && h.proc.exitCode === 0, `exit ${h.proc.exitCode}`);
  await stopRimba(h); await sleep(2000);

  // ---------------- F3: popup open, every tab closed, then quit from the new-tab window
  h = startRimba({ args: ['http://localhost:8130/links-test.html'] });
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'links page 2');
  await sleep(2000);
  const g3 = geometry(windowId());
  const r3 = await cdp('links-test.html', "(() => { const r = document.getElementById('popup').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()");
  await jiggle(g3.x + r3[0], g3.y + r3[1]); sh('xdotool click 1'); await sleep(3000);
  const open3 = (await targets()).filter((t) => t.url.includes('popup-test.html')).length;
  await bridge('tab.close', { id: String((await sidebarTabs())[0].id) }); await sleep(2500);
  check('F3 popup open and the last tab closed: Rimba stays open in the new-tab state, popup open', open3 === 1 && (await up()) && (await names()).length === 0, `popup ${open3}, tabs ${(await names()).length}`);
  const wid3 = windowId(); const q3 = Date.now(); sh(`xdotool windowquit ${wid3}`);
  const done3 = await exited(h, 15000);
  check('F3 quitting from the new-tab window with a popup open: the process exits within 15 s', done3, done3 ? `exit ${h.proc.exitCode} after ${Date.now() - q3} ms` : 'still running after 15 s');
} catch (e) { console.log('FAIL script error —', e.message); } finally { if (h) await stopRimba(h); srv.close(); }
