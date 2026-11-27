// G-67: web pages follow Rimba's theme: Light and Dark set the pages' prefers-color-scheme.
import { sleep, cdp, startRimba, stopRimba, until, serve, webPages, bridge, check, results } from './lib.mjs';

const PORT = 8967;
const srv = serve(PORT, { '/t.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>T</title>'); } });
const h = startRimba({ args: [`http://localhost:${PORT}/t.html`] });
const dark = () => cdp('t.html', 'matchMedia("(prefers-color-scheme: dark)").matches');
try {
  await until(async () => (await webPages()).length === 1, 'page', 30000);
  await sleep(1500);
  await bridge('settings.set', { key: 'theme', value: 'dark' }); await sleep(1200);
  const d = await dark();
  await bridge('settings.set', { key: 'theme', value: 'light' }); await sleep(1200);
  const l = await dark();
  await bridge('settings.set', { key: 'theme', value: 'system' }); await sleep(1500);
  const side = await cdp('#sidebar', 'matchMedia("(prefers-color-scheme: dark)").matches');
  const sys = await dark();
  check('G-67 Dark: pages see prefers-color-scheme: dark', d === true, String(d));
  check('G-67 Light: pages see prefers-color-scheme: light', l === false, String(l));
  check('G-67 System: pages match the sidebar', sys === side, `page ${sys} sidebar ${side}`);
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
