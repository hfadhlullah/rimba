// Spike round 2 (b): Chromium-owned tabs. Needs Rimba run with RIMBA_SPIKE=1 (set here).
// BITWARDEN_DIR=<unpacked extension> optional. Usage: node spike-b-chrome-tabs.mjs [outdir]
import { sleep, cdp, sh, startRimba, stopRimba, until, serve, webPages, bridge, targets, logText, shot, contexts } from './lib.mjs';
const out = process.env.OUT || '.';
const srv = serve(8130);
const h = startRimba({ args: ['http://localhost:8130/tab-page.html?name=A'], env: { RIMBA_SPIKE: '1' }, extension: !!process.env.BITWARDEN_DIR });
const cmd = async (id) => { await bridge('spike.cmd', { id: String(id) }); await sleep(1500); };
const list = async () => (await targets()).filter((t) => t.type === 'page' && !t.url.startsWith('rimba:') && !t.url.includes('bitwarden.com')).map((t) => `${t.title}|${t.url}`);
try {
  await until(async () => (await webPages()).length === 1, 'page A');
  await sleep(2000);
  console.log('start', JSON.stringify(await list()));
  await cmd(34014); // IDC_NEW_TAB
  console.log('after IDC_NEW_TAB', JSON.stringify(await list()));
  shot(`${out}/spike-b-newtab.png`);
  await bridge('nav.go', { url: 'http://localhost:8130/tab-page.html?name=B' }); await sleep(2000);
  console.log('after nav.go', JSON.stringify(await list()));
  shot(`${out}/spike-b-b.png`);
  await cmd(34016); // IDC_SELECT_NEXT_TAB
  shot(`${out}/spike-b-next.png`);
  console.log('visibility', JSON.stringify(await Promise.all((await webPages()).map(async (t) => [t.title, await cdp(t.url, 'document.visibilityState')]))));
  await cmd(34032); // IDC_MOVE_TAB_NEXT
  await cmd(34015); // IDC_CLOSE_TAB
  console.log('after IDC_CLOSE_TAB', JSON.stringify(await list()));
  if (process.env.BITWARDEN_DIR) for (const t of await webPages()) console.log('contexts', t.title, JSON.stringify(await contexts(t.url)));
  console.log(logText(h).split('\n').filter((l) => l.startsWith('[spike]')).join('\n'));
} catch (e) { console.log('error', e.message); } finally { await stopRimba(h); srv.close(); }
