// G-68: the theme reaches pages from the start: a saved Dark (and System on a dark sidebar) gives
// the first page prefers-color-scheme: dark after a restart.
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, startRimba, stopRimba, until, serve, webPages, bridge, check, results } from './lib.mjs';

const PORT = 8968;
const srv = serve(PORT, { '/t.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>T</title>'); } });
const data = mkdtempSync(join(process.env.E2E_TMP || '/tmp', 'rimba-g68-'));
const dark = () => cdp('t.html', 'matchMedia("(prefers-color-scheme: dark)").matches');
try {
  let h = startRimba({ data, args: [`http://localhost:${PORT}/t.html`] });
  await until(async () => (await webPages()).length === 1, 'page', 30000);
  await sleep(1500);
  await bridge('settings.set', { key: 'theme', value: 'dark' }); await sleep(1500);
  await stopRimba(h);
  await sleep(1500);
  h = startRimba({ data, args: [`http://localhost:${PORT}/t.html`] });
  await until(async () => (await webPages()).length >= 1, 'page again', 30000);
  await sleep(2500);
  const d = await dark();
  check('G-68 after a restart with Dark saved, the first page is dark', d === true, String(d));
  await stopRimba(h);
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
