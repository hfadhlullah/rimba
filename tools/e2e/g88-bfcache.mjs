// G-05 (run 2026-12-03-feel-faster, lever 3): Back restores a page from the back-forward cache
// (the same window, `pageshow.persisted`), and Forward too, with ad-box hiding on, also for a
// page with an `unload` handler.
// The profile has been started once before (as a person's has): on a new profile's very first
// start, Rimba Vault's first-install step opens a window a few seconds in, and Chromium flushes
// the back-forward cache then (`CacheFlushed`, once per profile).
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, check, startRimba, stopRimba, until, serve, webPages, results, TMP } from './lib.mjs';

const PORT = 8988;
// A has an `unload` handler, as many older sites do (paulgraham.com's store script): with
// Chromium's DeprecateUnload on, as in Chrome, it does not keep the page out of the cache.
const page = (t) => (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(`<!doctype html><title>${t}</title><script>window.__id=Math.random();addEventListener('pageshow',e=>{window.__persisted=e.persisted});${t === 'A' ? "addEventListener('unload',()=>{})" : ''}</script>${t}`); };
const srv = serve(PORT, { '/a.html': page('A'), '/b.html': page('B') });
const data = mkdtempSync(join(TMP, 'g88-'));
const first = startRimba({ data, args: [`http://localhost:${PORT}/b.html`] });
await sleep(8000);
await stopRimba(first);
await sleep(1500);
srv.hits.clear();
const h = startRimba({ data, args: [`http://localhost:${PORT}/a.html`] });
const at = (p) => until(async () => (await webPages()).some((x) => x.url.includes(p)), p, 10000);
try {
  await at('/a.html'); await sleep(1500);
  const a0 = await cdp('/a.html', 'window.__id');
  await cdp('/a.html', `location.href='http://localhost:${PORT}/b.html'`).catch(() => 0);
  await at('/b.html'); await sleep(1200);
  const b0 = await cdp('/b.html', 'window.__id');
  await cdp('/b.html', 'history.back()').catch(() => 0);
  await at('/a.html'); await sleep(1000);
  const a1 = await cdp('/a.html', 'JSON.stringify({ same: window.__id === ' + a0 + ', persisted: window.__persisted })').then(JSON.parse);
  check('G-05 Back restores the page from the back-forward cache', a1.same && a1.persisted === true, JSON.stringify(a1));
  await cdp('/a.html', 'history.forward()').catch(() => 0);
  await at('/b.html'); await sleep(1000);
  const b1 = await cdp('/b.html', 'JSON.stringify({ same: window.__id === ' + b0 + ', persisted: window.__persisted })').then(JSON.parse);
  check('G-05 Forward restores it too', b1.same && b1.persisted === true, JSON.stringify(b1));
  check('two page loads only (none repeated)', srv.hits.get('/a.html') === 1 && srv.hits.get('/b.html') === 1, JSON.stringify([...srv.hits]));
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
