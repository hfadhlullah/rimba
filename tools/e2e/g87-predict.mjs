// G-04 (run 2026-12-03-feel-faster, lever 2): the command bar's prediction. Typing the title of a
// page visited often loads it in a hidden page (in no tab list) while the bar keeps the keyboard;
// (Only the start of its host predicts it: a title match or a row reached with the arrows does
// not.) Enter makes that page the new tab, shown at once, with no second load, in the tab list and with
// its visit recorded. Escape and an unused 10 s close it; Ctrl+L only opens the connection; the
// setting off loads nothing early.
import { copyFileSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { ROOT, TMP, sleep, sh, cdp, check, startRimba, stopRimba, until, serve, webPages, bridge, rustTabs, logText, dbExec, dbRows, results } from './lib.mjs';

const PORT = 8987;
const P = `http://localhost:${PORT}/p.html`;
// The page reports when it was first drawn while visible (two frames after it became visible).
const page = `<!doctype html><title>Predicted page</title><script>
function mark(){if(window.__paint)return;requestAnimationFrame(()=>requestAnimationFrame(()=>{if(!window.__paint)window.__paint=Date.now()}))}
if(document.visibilityState==='visible')mark();
document.addEventListener('visibilitychange',()=>{if(document.visibilityState==='visible')mark()});
</script>Predicted`;
const srv = serve(PORT, {
  // A server that takes 400 ms, like a real site's first byte.
  '/p.html': (_q, res) => setTimeout(() => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(page); }, 400),
  '/start.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<!doctype html><title>Start</title>start'); },
});
// The start tab is on 127.0.0.1, so typing "localh" does not match it: the history row is the top row.
// A profile started once before (as a person's has): on a new profile's very first start, Rimba
// Vault's first-install step opens a tab a few seconds in, which takes the focus from the bar.
const data = mkdtempSync(join(TMP, 'g87-'));
const first = startRimba({ data, args: [`http://127.0.0.1:${PORT}/start.html`] });
await sleep(8000);
await stopRimba(first);
await sleep(1500);
const h = startRimba({ data, env: { RIMBA_SLEEP_SECS: '600' }, args: [`http://127.0.0.1:${PORT}/start.html`] });
const bar = (e) => cdp('#cmdbar', e);
const barOpen = () => sh('xdotool search --onlyvisible --name "Rimba command bar" 2>/dev/null || true').split('\n').filter(Boolean).length > 0;
const openBar = async (mode) => {
  // The pointer off the bar: rows under a still pointer take the selection when they re-render.
  sh('xdotool mousemove 1430 890');
  await bridge('cmd.open', { mode });
  await until(async () => barOpen() && (await bar('document.hasFocus() && document.activeElement?.tagName === "INPUT"')), 'the bar open with the keyboard', 5000);
};
const closeBar = async () => { sh('xdotool key Escape'); await until(() => !barOpen(), 'the bar closed', 4000); await sleep(300); };
const pPages = async () => (await webPages()).filter((p) => p.url.includes('/p.html')).length;
const hits = () => srv.hits.get('/p.html') || 0;
const typeText = (t) => sh(`xdotool type --delay 70 ${t}`);
try {
  await until(async () => (await webPages()).some((p) => p.url.includes('/start.html')), 'the start page');
  await sleep(1500);
  // The first start's tab is restored too: counts are relative to the tabs there now.
  const n0 = rustTabs(h)?.order.length;
  dbExec(h.data, `INSERT INTO history (url, host, title, visit_count, typed_count, first_visit, last_visit) VALUES ('${P}', 'localhost', 'Predicted page', 5, 0, 1, ${Date.now()})`);

  // 1. Typing loads it hidden; the keyboard stays in the bar.
  await openBar('new');
  typeText('localh');
  await until(() => hits() === 1, 'the hidden load', 4000);
  typeText('os');
  await sleep(600);
  const value = await bar('document.querySelector(".cmd__in").value');
  check('G-04 typing a page visited often loads it hidden', hits() === 1 && (await pPages()) === 1, `hits ${hits()}`);
  check('G-04 the bar keeps the keyboard while it loads', value === 'localhos' && (await bar('document.hasFocus()')) === true, value);
  check('G-04 the hidden page is in no tab list', rustTabs(h)?.order.length === n0, JSON.stringify(rustTabs(h)));
  await until(async () => (await cdp('/p.html', 'document.readyState')) === 'complete', 'the hidden page loaded', 4000);
  const hidden = await cdp('/p.html', 'window.__paint = 0; document.visibilityState');
  check('the hidden page is hidden for Chromium', hidden === 'hidden', hidden);

  // 2. Enter: it becomes the tab at once.
  const t0 = Date.now();
  sh('xdotool key Return');
  const painted = await until(async () => (await cdp('/p.html', 'window.__paint')) || 0, 'the page drawn', 5000);
  const ms = painted - t0;
  console.log(`   Enter to first frame, predicted: ${ms} ms`);
  check('G-04 Enter shows the predicted page within 100 ms', ms <= 100, `${ms} ms`);
  check('G-04 no second load', hits() === 1, `hits ${hits()}`);
  await sleep(1200);
  const tabs = rustTabs(h);
  const added = tabs?.order[tabs.order.length - 1];
  check('G-04 it is the new, active tab', tabs?.order.length === n0 + 1 && tabs.active === added, JSON.stringify(tabs));
  const visits = dbRows(h.data, `SELECT visit_count FROM history WHERE url = '${P}'`)[0]?.[0];
  check('G-04 its visit is recorded', visits === 6, String(visits));

  // While it is an open tab the bar offers that tab, so nothing is predicted: close it first.
  await bridge('tab.close', { id: String(added) });
  await until(async () => (await pPages()) === 0, 'the adopted tab closed', 5000);

  // 3. Escape closes an unused one.
  await openBar('new');
  typeText('localh');
  await until(() => hits() === 2, 'a second hidden load', 4000);
  await until(async () => (await pPages()) === 1, 'the hidden page', 4000);
  await closeBar();
  await until(async () => (await pPages()) === 0, 'the hidden page closed', 4000).then(() => 1, () => 0);
  check('G-04 Escape closes the unused hidden page', (await pPages()) === 0, String(await pPages()));

  // 4. Unused for 10 s: closed.
  await openBar('new');
  typeText('localh');
  await until(() => hits() === 3, 'a third hidden load', 4000);
  await sleep(11000);
  check('G-04 an unused hidden page is closed after 10 s', (await pPages()) === 0 && logText(h).includes('not opened, closed'), String(await pPages()));
  await closeBar();

  // 5. Ctrl+L (this tab): only the connection.
  await openBar('here');
  sh('xdotool key ctrl+a BackSpace');
  typeText('localh');
  await sleep(1500);
  check('G-04 Ctrl+L loads nothing early, only opens the connection', hits() === 3 && logText(h).includes(`[predict] warming http://localhost:${PORT}`), `hits ${hits()}`);
  await closeBar();

  // 5b. Not for what was typed matching only the title, nor on a site with ad blocking off.
  await openBar('new');
  typeText('predic');
  await sleep(1500);
  check('G-04 a title match alone loads nothing early', hits() === 3, `hits ${hits()}`);
  await closeBar();
  await bridge('settings.allow_add', { host: 'localhost' }); await sleep(300);
  await openBar('new');
  typeText('localh');
  await sleep(1500);
  check('G-04 a site on the ad-blocking allow list loads nothing early', hits() === 3, `hits ${hits()}`);
  await closeBar();
  await bridge('settings.allow_remove', { host: 'localhost' }); await sleep(300);

  // 5c. A real click away while it loads still closes the bar (review finding 1): on the shown
  // page right after the prediction starts, the bar closes, the click's page has the keyboard and
  // the hidden page goes.
  await openBar('new');
  typeText('localh');
  await until(() => hits() === 4, 'a fourth hidden load', 4000);
  sh('xdotool mousemove 900 500 click 1');
  await until(() => !barOpen(), 'the bar closed by the click', 3000).then(() => 1, () => 0);
  check('G-04 a click on the page while it predicts closes the bar', !barOpen(), String(barOpen()));
  await until(async () => (await pPages()) === 0, 'the hidden page closed', 4000).then(() => 1, () => 0);
  check('G-04 ... and the hidden page goes', (await pPages()) === 0, String(await pPages()));
  const startFocus = await cdp('/start.html', 'document.hasFocus()').catch(() => false);
  check('G-04 ... and the clicked page has the keyboard', startFocus === true, String(startFocus));

  // 6. The setting off: nothing early; Enter loads as before (measured for the report).
  await bridge('settings.set', { key: 'predict', value: '0' }); await sleep(300);
  await openBar('new');
  typeText('localh');
  await sleep(1500);
  check('G-04 with Open likely sites early off, nothing loads early', hits() === 4, `hits ${hits()}`);
  const t1 = Date.now();
  sh('xdotool key Return');
  await until(() => hits() === 5, 'the load', 5000);
  const p2 = await until(async () => (await cdp('/p.html', 'window.__paint')) || 0, 'the new tab drawn', 8000).catch(() => 0);
  console.log(`   Enter to first frame, not predicted: ${p2 ? p2 - t1 : '?'} ms`);
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  // Kept for reading after a failure (the run's own folder is removed).
  try { copyFileSync(h.log, join(ROOT, 'target/g87-last.log')); } catch {}
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
