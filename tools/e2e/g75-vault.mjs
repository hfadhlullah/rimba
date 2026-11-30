// G-75: Rimba Vault (Bitwarden's open-source extension, built in). Fresh profile: loaded with its
// fixed id, the address bar's key opens the popup tied to the shown page's tab, no Chrome window
// ever opens (first start, an extension's chrome.tabs.create), Settings → Rimba Vault reads its
// state and opens the generator, the fill switch writes Bitwarden's setting, Settings →
// Extensions turns it off for the next start, and cold starts load the first page with no reload.
import { mkdtempSync, existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, targets, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, shot, TMP, check, results } from './lib.mjs';

const ID = 'gagabdjcheiaogihddpjjkcgdkhnkegp';
const PORT = 8975;
const page = (t) => `<!doctype html><title>${t}</title><form><input name=u autocomplete=username><input type=password name=p autocomplete=current-password></form>`;
const srv = serve(PORT, {
  '/a.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(page('Login A')); },
  '/b.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(page('Page B')); },
  '/c.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>Cold</title>cold'); },
});
const shots = process.env.SHOTS;
const data = mkdtempSync(join(TMP, 'rimba-e2e-'));
let h = startRimba({ data, args: [`http://localhost:${PORT}/a.html`] });
const pid = (id) => +(/= (\d+)/.exec(sh(`xprop -id ${id} _NET_WM_PID 2>/dev/null || true`))?.[1] ?? 0);
const wins = () => sh('xprop -root _NET_CLIENT_LIST').replace(/^[^#]*# ?/, '').split(', ').filter((x) => x.startsWith('0x') && pid(x) === h.proc.pid).map((w) => sh(`xprop -id ${w} _NET_WM_NAME`).replace(/^[^=]*= /, ''));
const swUp = async () => (await targets()).some((t) => t.type === 'service_worker' && t.url.startsWith(`chrome-extension://${ID}/`));
const popup = async () => (await targets()).find((t) => t.url.includes('uilocation=popout'));
const closePopup = async () => { for (let i = 0; i < 10 && (await popup()); i++) { sh('xdotool key Escape'); await bridge('tab.activate', { id: '0' }).catch(() => {}); await sleep(300); const w = sh(`xdotool search --name "Rimba Vault" 2>/dev/null || true`).split('\n').filter(Boolean); for (const x of w) sh(`xdotool windowclose ${x} 2>/dev/null || true`); await sleep(400); } };
try {
  await until(async () => (await webPages()).some((p) => p.url.includes('/a.html')), 'page', 30000);
  await until(swUp, 'Rimba Vault service worker', 15000).catch(() => {});
  await sleep(3000);
  check('G-01 Rimba Vault is loaded on a fresh profile, with its fixed id', await swUp());
  const w0 = wins();
  check('G-03 a fresh start opens only Rimba\'s window (no Chrome window for Bitwarden\'s first-run page)', w0.length === 1, JSON.stringify(w0));
  const key = await cdp('#sidebar', `!!document.querySelector('.addr__key')`);
  check('G-01 the address bar shows the Rimba Vault key', key === true);
  if (shots) { await bridge('sidebar.pin', { on: '1' }); await sleep(1200); shot(`${shots}/vault-key.png`); }

  // The key opens the popup for the shown page's tab.
  await cdp('#sidebar', `document.querySelector('.addr__key').click()`);
  await until(async () => (await popup())?.url.includes('senderTabId'), 'popup with the tab', 10000).catch(() => {});
  const p = await popup();
  const tabs = p ? JSON.parse(await cdp('uilocation=popout', `new Promise(r => chrome.tabs.query({}, t => r(JSON.stringify(t.map(x => [x.id, x.url])))))`)) : [];
  const pageTab = tabs.find((t) => t[1].endsWith('/a.html'));
  const sender = /senderTabId=(\d+)/.exec(p?.url ?? '')?.[1];
  check('G-04 the popup opens for the shown page\'s tab (senderTabId)', !!pageTab && String(pageTab[0]) === sender, `${p?.url} tabs ${JSON.stringify(tabs)}`);
  // The popup reloads itself with the tab id: let it settle before using it.
  await sleep(3500);
  if (shots) shot(`${shots}/vault-popup.png`);

  // An extension opening a tab: it becomes a Rimba tab, no Chrome window.
  const before = (await sidebarTabs()).length;
  await cdp('uilocation=popout', `chrome.tabs.create({ url: 'http://localhost:${PORT}/b.html' }).then(() => 1)`);
  await sleep(2500);
  const after = await sidebarTabs();
  const w1 = wins().filter((t) => !/Rimba Vault/.test(t));
  check('G-03 an extension\'s chrome.tabs.create opens a Rimba tab', after.length === before + 1 && after.some((t) => /Page B/.test(JSON.stringify(t))), JSON.stringify(after));
  check('G-03 ...and no Chrome window', w1.length === 1, JSON.stringify(wins()));
  await closePopup();

  // Settings → Rimba Vault.
  await bridge('settings.open'); await sleep(1500);
  await cdp('#settings', `document.querySelector('[data-sec=vault]').click()`);
  await until(async () => (await cdp('#settings', `document.querySelector('[data-vault-status]')?.textContent`)) !== 'Checking…', 'vault status', 10000).catch(() => {});
  const status = await cdp('#settings', `document.querySelector('[data-vault-status]')?.textContent`);
  check('G-08 Settings → Rimba Vault reads the vault: Signed out on a fresh profile', status === 'Signed out', status);
  if (shots) shot(`${shots}/vault-settings.png`);
  await cdp('#settings', `document.querySelector('[data-vault-fill]').click()`);
  await sleep(1500);
  await cdp('#settings', `document.querySelector('[data-vault-generate]').click()`);
  await until(async () => (await popup())?.url.includes('#/generator'), 'generator', 10000).catch(() => {});
  const gen = await popup();
  check('G-08 Generate password opens the vault at its generator', !!gen?.url.includes('#/generator'), gen?.url);
  const fill = gen ? await cdp('uilocation=popout', `new Promise(r => chrome.storage.local.get('global_autofillSettingsLocal_inlineMenuVisibility', s => r(JSON.stringify(s))))`) : '';
  check('G-08 the fill switch turns Bitwarden\'s fill menu off (its setting is 0, in Bitwarden\'s wrapped form)', /"__json__":true,"value":"0"/.test(fill), fill);
  // Status reading, with a pretend account written into this throwaway profile's extension
  // storage (Bitwarden's own keys): unlocked while the user key and the session key are there.
  const status2 = async () => {
    await bridge('settings.open'); await sleep(600);
    await cdp('#settings', `document.querySelector('[data-sec=appearance]').click()`); await sleep(200);
    await cdp('#settings', `document.querySelector('[data-sec=vault]').click()`); await sleep(1800);
    return cdp('#settings', `document.querySelector('[data-vault-status]')?.textContent`);
  };
  await closePopup();
  await status2();
  await cdp('sidepanel-disabled', `new Promise(r => chrome.storage.local.set({ global_account_activeAccountId: { __json__: true, value: JSON.stringify('u1') }, global_account_accounts: { __json__: true, value: JSON.stringify({ u1: { email: 'test@example.com' } }) }, session_user_u1_crypto_userKey: 'x' }, () => chrome.storage.session.set({ 'session-key': 'k' }, () => r(1))))`);
  const unlocked = await status2();
  await cdp('sidepanel-disabled', `new Promise(r => chrome.storage.session.remove('session-key', () => r(1)))`);
  const locked = await status2();
  check('G-08 Status reads Unlocked with the user key and session key there, Locked without the session key', unlocked === 'Unlocked · test@example.com' && locked === 'Locked · test@example.com', `${unlocked} / ${locked}`);
  await cdp('sidepanel-disabled', `new Promise(r => chrome.storage.local.remove(['global_account_activeAccountId', 'global_account_accounts', 'session_user_u1_crypto_userKey'], () => r(1)))`);

  // Settings → Extensions: off from the next start.
  await bridge('settings.open'); await sleep(800);
  await cdp('#settings', `document.querySelector('[data-sec=extensions]').click()`); await sleep(400);
  if (shots) shot(`${shots}/vault-extensions.png`);
  await cdp('#settings', `document.querySelector('[data-ext=rimba-vault]').click()`); await sleep(800);
  const off = existsSync(join(data, 'rimba/extensions-off')) ? readFileSync(join(data, 'rimba/extensions-off'), 'utf8') : '';
  await stopRimba(h);
  h = startRimba({ data, args: [`http://localhost:${PORT}/a.html`] });
  await until(async () => (await webPages()).some((q) => q.url.includes('/a.html')), 'page again', 30000);
  await sleep(3000);
  const keyGone = await cdp('#sidebar', `!document.querySelector('.addr__key')`);
  check('G-01 Extensions → off: Rimba Vault is not loaded at the next start, the key is gone', off.trim() === 'rimba-vault' && !(await swUp()) && keyGone === true, `off=${JSON.stringify(off)}`);
  await stopRimba(h);

  // Cold starts (fresh profile each) load the first page, no reload trick.
  const times = [];
  for (let i = 0; i < 10; i++) {
    h = startRimba({ args: [`http://localhost:${PORT}/c.html?${i}`] });
    const t0 = Date.now();
    try {
      await until(async () => (await webPages()).some((q) => q.url.includes('/c.html')), 'cold target', 20000);
      await until(async () => (await cdp('c.html', 'document.title')) === 'Cold', 'cold load', 15000);
      times.push(Date.now() - t0);
    } catch { times.push(-1); }
    await stopRimba(h);
  }
  check('G-05 10 of 10 cold starts with Rimba Vault load the first page, each requested once', times.every((t) => t > 0 && t < 5000) && srv.hits.get('/c.html') === 10, `${JSON.stringify(times)} requests ${srv.hits.get('/c.html')}`);
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
