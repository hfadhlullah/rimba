// G-82: the address bar's Rimba Vault key wears a small padlock while the vault is signed in and
// locked (kaizen run 2026-12-03-vault-lock-icon). A pretend account is written into this
// throwaway profile's extension storage with Bitwarden's own keys (as g75 does): unlocked while
// the user key is in its session storage (user_<id>_crypto_userKey), locked without it. Settings is never
// opened for the first changes (the helper page outlives it now), the icon follows within 2 s,
// the icon still follows after the helper's renderer (Bitwarden's extension process) crashes (the helper is made again),
// a start with the account but no session key shows the padlock, and nothing but a flag reaches
// the sidebar. SHOTS=<dir> also saves screenshots in light and dark.
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, targets, startRimba, stopRimba, until, serve, webPages, bridge, shot, TMP, check, results } from './lib.mjs';

const ID = 'gagabdjcheiaogihddpjjkcgdkhnkegp';
const PORT = 8982;
const srv = serve(PORT, {
  '/a.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<!doctype html><title>Login A</title><body style="background:#fff">a'); },
});
const shots = process.env.SHOTS;
const data = mkdtempSync(join(TMP, 'rimba-g82-'));
let h = startRimba({ data, args: [`http://localhost:${PORT}/a.html`] });
// Crash the renderer of the target whose URL contains `match` (CDP Page.crash): true once its
// debugger connection drops.
async function crashTarget(match) {
  const t = (await targets()).find((x) => x.url.includes(match));
  if (!t) return 'no target';
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  return new Promise((resolve) => {
    ws.onopen = () => ws.send(JSON.stringify({ id: 1, method: 'Page.crash' }));
    ws.onclose = () => resolve(true);
    ws.onerror = () => resolve(true);
    setTimeout(() => { ws.close(); resolve('no crash in 5 s'); }, 5000);
  });
}
const helperUp = async () => (await targets()).some((t) => t.url.startsWith(`chrome-extension://${ID}/sidepanel-disabled.html`));
// 'lock' is the key with its small padlock (`.addr__badge`); 'key' the key alone.
const icon = () => cdp('#sidebar', `(() => { const b = document.querySelector('.addr__key'); if (!b) return 'none'; const key = /key-round/.test(b.querySelector('svg')?.getAttribute('class') || ''); const pad = !!b.querySelector('.addr__badge svg'); return (!key ? '?' : pad ? 'lock' : 'key') + '|' + b.title; })()`);
const inHelper = (js) => cdp('sidepanel-disabled', js);
const signIn = () => inHelper(`new Promise(r => chrome.storage.local.set({ global_account_activeAccountId: { __json__: true, value: JSON.stringify('u1') }, global_account_accounts: { __json__: true, value: JSON.stringify({ u1: { email: 'test@example.com' } }) } }, () => chrome.storage.session.set({ user_u1_crypto_userKey: 'x' }, () => r(1))))`);
const lock = () => inHelper(`new Promise(r => chrome.storage.session.remove('user_u1_crypto_userKey', () => r(1)))`);
const unlock = () => inHelper(`new Promise(r => chrome.storage.session.set({ user_u1_crypto_userKey: 'x' }, () => r(1)))`);
// How long until the icon reads `want` (ms), or -1 after 2 s.
async function within2s(want) {
  const t0 = Date.now();
  while (Date.now() - t0 < 2000) {
    if (String(await icon()).startsWith(want + '|')) return Date.now() - t0;
    await sleep(50);
  }
  return -1;
}
try {
  await until(async () => (await webPages()).some((p) => p.url.includes('/a.html')), 'page', 30000);
  await until(helperUp, 'Rimba Vault helper page (opened at start, no Settings)', 15000).catch(() => {});
  await sleep(1500);
  check('G-02 the helper page is open at start without Settings', await helperUp());
  const signedOut = await icon();
  check('G-01 signed out: the key', signedOut === 'key|Rimba Vault', signedOut);

  await signIn();
  const tUnlocked = await within2s('key');
  check('G-01 signed in and unlocked: the key', tUnlocked >= 0, String(await icon()));

  await lock();
  const tLock = await within2s('lock');
  const locked = await icon();
  check('G-02 a lock (Settings never opened) shows the padlock within 2 s, tooltip "Rimba Vault — locked"', tLock >= 0 && locked === 'lock|Rimba Vault — locked', `${tLock} ms, ${locked}`);
  if (shots) {
    await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
    await bridge('settings.set', { key: 'theme', value: 'light' }); await sleep(800); shot(`${shots}/lock-light.png`);
    await bridge('settings.set', { key: 'theme', value: 'dark' }); await sleep(800); shot(`${shots}/lock-dark.png`);
  }

  await unlock();
  const tUnlock = await within2s('key');
  check('G-02 an unlock shows the key again within 2 s', tUnlock >= 0, `${tUnlock} ms, ${await icon()}`);
  if (shots) { shot(`${shots}/key-dark.png`); await bridge('settings.set', { key: 'theme', value: 'light' }); await sleep(800); shot(`${shots}/key-light.png`); }

  // Settings opened and closed: the helper stays, and the icon still follows.
  await bridge('settings.open'); await sleep(1500);
  await bridge('settings.close'); await sleep(1500);
  check('G-02 the helper page is still open after Settings closed', await helperUp());
  await lock();
  const tAfter = await within2s('lock');
  check('G-02 after Settings closed, a lock still shows the padlock within 2 s', tAfter >= 0, `${tAfter} ms, ${await icon()}`);

  // The helper page's renderer crashes (Bitwarden's extension process): Rimba makes the page
  // again and the icon still follows.
  await unlock();
  await within2s('key');
  const crashed = await crashTarget('sidepanel-disabled');
  check('the helper page\'s renderer is crashed (CDP Page.crash)', crashed === true, String(crashed));
  await sleep(500);
  await until(helperUp, 'helper page made again', 15000).catch(() => {});
  check('Finding 2: the helper page is made again after its process died', await helperUp());
  await sleep(1500);
  await lock();
  const tCrash = await within2s('lock');
  check('Finding 2: after the crash, a lock still shows the padlock within 2 s', tCrash >= 0, `${tCrash} ms, ${await icon()}`);

  // A restart: the session storage is gone, the account stays: locked at start.
  await stopRimba(h);
  h = startRimba({ data, args: [`http://localhost:${PORT}/a.html`] });
  await until(async () => (await webPages()).some((p) => p.url.includes('/a.html')), 'page again', 30000);
  let startIcon = '';
  await until(async () => (startIcon = String(await icon())).startsWith('lock|'), 'padlock at start', 15000).catch(() => {});
  check('G-03 a start with a locked vault shows the padlock with no action', startIcon.startsWith('lock|'), startIcon);
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
