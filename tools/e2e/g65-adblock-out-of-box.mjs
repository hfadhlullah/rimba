// G-65: ad blocking works out of the box: with an empty data folder Rimba loads the filter lists
// that ship in the bundle and blocks a known ad script and tracker on a page.
import { sleep, startRimba, stopRimba, logText, until, serve, webPages, check, results } from './lib.mjs';

const PORT = 8965;
const page = `<!doctype html><title>Ads</title><p>ads
<script src="https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js"></script>
<img src="https://www.google-analytics.com/collect?v=1&t=pageview" width=1 height=1>`;
const srv = serve(PORT, { '/a.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(page); } });
const h = startRimba({ args: [`http://localhost:${PORT}/a.html`] });
try {
  await until(async () => (await webPages()).length === 1, 'page', 30000);
  await sleep(3000);
  const log = logText(h);
  const loaded = log.split('\n').filter((l) => l.startsWith('[adblock] loaded'));
  check('G-65 the bundled filter lists are loaded (empty data folder)', loaded.length >= 2, loaded.join(' | ') || 'none');
  const blocked = log.split('\n').filter((l) => l.startsWith('[adblock] blocked'));
  check('G-65 the ad script and the tracker are blocked', blocked.some((l) => l.includes('googlesyndication')) && blocked.some((l) => l.includes('google-analytics')), blocked.join(' | ') || 'none');
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
