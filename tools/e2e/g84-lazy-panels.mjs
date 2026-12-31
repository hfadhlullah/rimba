// G-84 (run 2026-12-03-lighter-faster, lever 3): Rimba's panels are made when first needed. At
// start only the sidebar's and the command bar's pages exist; Settings, the Box and the toast are made the
// first time they open and show within 300 ms (window on screen, page showing its content);
// Settings and the Box close their page 60 s after they were hidden (RIMBA_DEBUG log) and open
// again the same way. A page made later has the theme set before it existed (Dark for the Box,
// Light for Settings made again). The time limit is the plan's: a first open must not feel slower.
import { sleep, cdp, check, startRimba, stopRimba, until, serve, webPages, bridge, targets, named, logText, results } from './lib.mjs';

const PORT = 8984;
const srv = serve(PORT, { '/a.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<!doctype html><title>A</title>a'); } });
const h = startRimba({ env: { RIMBA_DEBUG: '1' }, args: [`http://localhost:${PORT}/a.html`] });
const panels = async () => (await targets()).filter((t) => t.url.startsWith('rimba://ui/')).map((t) => t.url.split('#')[1]).sort();
// ms from the command until the panel's window is on screen, or -1 after 3 s.
async function opens(cmd, title) {
  const t0 = Date.now();
  await bridge(cmd);
  while (Date.now() - t0 < 3000) {
    if (named(title)) return Date.now() - t0;
    await sleep(15);
  }
  return -1;
}
try {
  await until(async () => (await webPages()).some((p) => p.url.includes('/a.html')), 'page', 30000);
  await sleep(4000);
  const atStart = await panels();
  check('G-05 at start only the sidebar and command bar pages exist', JSON.stringify(atStart) === JSON.stringify(['cmdbar', 'sidebar']), JSON.stringify(atStart));

  // The first toast (its page is made for it) comes at once and says what it should.
  const t0 = Date.now();
  await bridge('drop.item', { kind: 'text', data: 'Some words to keep' });
  await until(() => named('Rimba toast'), 'the toast', 3000).catch(() => {});
  const tT = Date.now() - t0;
  const says = await cdp('#toast', "document.querySelector('.toast__t')?.textContent ?? ''").catch(() => '');
  check('the first toast is on screen within 300 ms, with its words', tT <= 300 && says === 'Saved to Unsorted', `${tT} ms ${says}`);

  const tS = await opens('settings.open', 'Rimba Settings');
  check('G-05 Settings, made on first open, is on screen within 300 ms', tS >= 0 && tS <= 300, `${tS} ms`);
  await sleep(800);
  check('Settings shows its content after a lazy start', (await panels()).includes('settings'));
  await bridge('settings.close'); await sleep(500);

  // A page made after a theme change paints in that theme (it missed the settings.changed).
  await bridge('settings.set', { key: 'theme', value: 'dark' }); await sleep(500);
  const tB = await opens('box.show', 'Rimba Box');
  check('G-05 the Box, made on first open, is on screen within 300 ms', tB >= 0 && tB <= 300, `${tB} ms`);
  await sleep(500);
  const boxTheme = await cdp('#box', "document.documentElement.dataset.theme || ''");
  check('G-05 the Box, made after the theme was set to Dark, is Dark', boxTheme === 'dark', boxTheme);
  await bridge('box.close'); await sleep(500);

  // Hidden for 60 s: the pages close (the panels still answer an open).
  await sleep(61500);
  const log = logText(h);
  const left = await panels();
  check('G-05 Settings and the Box closed their page 60 s after being hidden', /settings closed after 60 s/.test(log) && /box closed after 60 s/.test(log) && !left.includes('settings') && !left.includes('box'), JSON.stringify(left));
  // It was hidden later than they were: it stays up for some seconds.
  await until(() => /toast closed after 60 s/.test(logText(h)), 'the toast to close', 20000).catch(() => {});
  const later = await panels();
  check('the toast closed its page too', !later.includes('toast'), JSON.stringify(later));
  // A theme set while Settings has no page: the page made again has it.
  await bridge('settings.set', { key: 'theme', value: 'light' }); await sleep(300);
  const tS2 = await opens('settings.open', 'Rimba Settings');
  check('G-05 Settings opens again after its page closed, within 300 ms', tS2 >= 0 && tS2 <= 300, `${tS2} ms`);
  await sleep(800);
  const setTheme = await cdp('#settings', "document.documentElement.dataset.theme || ''");
  check('G-05 Settings, made again, follows the theme set while it had no page (Light)', setTheme === 'light', setTheme);
  if (!results.every((r) => r.ok)) console.log(logText(h).split('\n').filter((l) => /\[(panel|box|settings)\]/.test(l)).slice(-30).join('\n'));
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
