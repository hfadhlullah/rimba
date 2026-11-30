// G-80: favorites whose page is not open are grey; opening one brings its colour back.
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, shot, TMP, check, results } from './lib.mjs';

const PORT = 8987;
const page = (t) => (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(`<title>${t}</title><body>${t}`); };
const srv = serve(PORT, { '/a.html': page('Fav A'), '/b.html': page('Fav B'), '/c.html': page('Plain C') });
const data = mkdtempSync(join(TMP, 'rimba-e2e-'));
const shots = process.env.SHOTS;
const look = () => cdp('#sidebar', `JSON.stringify([...document.querySelectorAll('[data-fav]')].map(t => { const i = t.querySelector('.fav__img, .fav__mark'); return [t.classList.contains('is-closed'), getComputedStyle(i).filter, getComputedStyle(i).opacity]; }))`).then(JSON.parse);
let h = startRimba({ data, args: [`http://localhost:${PORT}/a.html`] });
try {
  await until(async () => (await sidebarTabs()).length === 1, 'tab A', 30000);
  await bridge('tab.open', { url: `http://127.0.0.1:${PORT}/b.html` });
  await until(async () => (await sidebarTabs()).length === 2, 'tab B', 15000);
  await sleep(1500);
  for (const t of await sidebarTabs()) await bridge('fav.promote', { tab: String(t.id), at: '9999' });
  await sleep(1000);
  await stopRimba(h);
  h = startRimba({ data, args: [`http://localhost:${PORT}/c.html`] });
  await until(async () => (await webPages()).some((p) => p.url.includes('/c.html')), 'page C', 30000);
  await bridge('sidebar.pin', { on: '1' }); await sleep(2500);
  const before = await look();
  check('G-01 favorites not open are grey and dimmer', before.length === 2 && before.every(([closed, f, o]) => closed && /grayscale\(1\)/.test(f) && +o < 0.7), JSON.stringify(before));
  const favs = JSON.parse(await cdp('#sidebar', `JSON.stringify([...document.querySelectorAll('[data-fav]')].map(t => t.dataset.fav))`));
  await bridge('fav.open', { id: favs[0] });
  await sleep(2000);
  await bridge('tab.activate', { id: String((await sidebarTabs())[0].id) });
  await sleep(1500);
  const after = await look();
  check('G-01 opening one brings its colour back (the other stays grey)', !after[0][0] && after[0][1] === 'none' && after[1][0] && /grayscale/.test(after[1][1]), JSON.stringify(after));
  await bridge('fav.open', { id: favs[0] }); await sleep(1500);
  const shown = await look();
  check('G-02 the shown favorite keeps its colour', !shown[0][0] && shown[0][1] === 'none', JSON.stringify(shown));
  if (shots) { await bridge('tab.activate', { id: String((await sidebarTabs())[0].id) }); await sleep(1200); shot(`${shots}/fav-grey.png`); }
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
