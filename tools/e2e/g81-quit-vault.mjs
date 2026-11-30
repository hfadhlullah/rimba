// G-81: closing Rimba (a window-manager close) with Rimba Vault's popup open and Settings → Rimba
// Vault shown ends the process, and the next start restores the session.
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, bridge, mainWin, until, startRimba, stopRimba, serve, sidebarTabs, targets, check, results, TMP } from './lib.mjs';

const here = new URL('.', import.meta.url).pathname;
const PORT = 8986;
const srv = serve(PORT, { '/q.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>Quit page</title>q'); } });
const data = mkdtempSync(join(TMP, 'rimba-e2e-'));
const exited = (h, ms) => new Promise((res) => {
  if (h.proc.exitCode !== null) return res(h.proc.exitCode);
  const t = setTimeout(() => res('timeout'), ms);
  h.proc.once('exit', (c) => { clearTimeout(t); res(c); });
});
let h = startRimba({ data, args: [`http://localhost:${PORT}/q.html`] });
try {
  await until(async () => (await sidebarTabs()).length === 1, 'tab', 30000);
  await sleep(2500);
  await bridge('settings.open'); await sleep(800);
  await cdp('#settings', `document.querySelector('[data-sec=vault]').click()`); await sleep(2500);
  await bridge('vault.open', { view: 'vault' }); await sleep(3000);
  const open = (await targets()).filter((t) => t.url.startsWith('chrome-extension://')).map((t) => t.url.split('/').slice(3).join('/').slice(0, 40));
  check('the vault popup and the helper page are open before the close', open.some((u) => u.startsWith('popup/')) && open.some((u) => u.startsWith('sidepanel')), JSON.stringify(open));
  const t0 = Date.now();
  sh(`python3 ${here}/wmclose.py ${mainWin()}`);
  const code = await exited(h, 12000);
  check('G-01 a window-manager close ends the process with the vault windows open', code !== 'timeout', `${code} after ${Date.now() - t0} ms`);
  await stopRimba(h);
  h = startRimba({ data });
  await until(async () => (await sidebarTabs()).length >= 1, 'tab again', 30000);
  const tabs = await sidebarTabs();
  check('G-02 the session is restored at the next start', tabs.some((t) => /Quit page/.test(t.title)), JSON.stringify(tabs.map((t) => t.title)));
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
