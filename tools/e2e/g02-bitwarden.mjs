// G-02: Bitwarden with tab windows. Needs BITWARDEN_DIR (the unpacked MV3 build). Its content
// script runs in a first, second and third tab (also in a tab that was hidden and shown again),
// and its popup still opens. The inline menu itself needs a logged-in vault: a human check.
import { sleep, cdp, sh, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, contexts, targets, check, shot } from './lib.mjs';
const out = process.env.OUT || '.';
const srv = serve(8130);
const page = (n) => `http://localhost:8130/tab-page.html?name=${n}`;
const h = startRimba({ args: [page('A')], extension: true });
const ctx = async (n) => (await contexts((await webPages()).find((t) => t.url.includes(`name=${n}`)).url)).some((c) => c.includes('Bitwarden'));
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'A', 30000);
  await sleep(5000);
  await bridge('tab.open', { url: page('B') }); await sleep(2500);
  await bridge('tab.open', { url: page('C') }); await sleep(2500);
  check('G-02 Bitwarden\'s content script runs in the first, second and third tab window', (await ctx('A')) && (await ctx('B')) && (await ctx('C')));
  const ids = (await sidebarTabs()).map((t) => t.id);
  for (const id of [ids[0], ids[1], ids[0]]) { await bridge('tab.activate', { id: String(id) }); await sleep(700); }
  check('G-02 ...and still in a tab that was hidden and shown again', await ctx('A'));
  await bridge('ext.popup'); await sleep(3500);
  const pop = (await targets()).filter((t) => t.url.startsWith('chrome-extension://') && /popup/.test(t.url));
  check('G-02 the extension popup opens', pop.length >= 1, pop.map((t) => t.url.slice(0, 80)).join(','));
  shot(`${out}/g02-bitwarden-popup.png`);
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
