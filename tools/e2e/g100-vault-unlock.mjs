// Unlocking Rimba Vault, with a real account on a throwaway local server and its password typed:
//  - signed out, a start brings no window; signed in and locked, the start asks for the password
//    once, with the keyboard in the field; unlocking closes the window and opens no tab;
//  - Bitwarden's own unlock request opens in that window, not in a tab, and closes the same way;
//  - closed without unlocking it does not come back; the key's own window stays after an unlock.
import { mkdtempSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { pbkdf2Sync, createHmac, createCipheriv, randomBytes, generateKeyPairSync } from 'node:crypto';
import { sleep, sh, cdp, startRimba, stopRimba, until, serve, bridge, shot, named, click, geometry, mainWin, sidebarTabs, TMP, check, results } from './lib.mjs';

const ID = 'gagabdjcheiaogihddpjjkcgdkhnkegp', PORT = 8996, EMAIL = 'one@example.com', PASS = 'a long test passphrase';
const srv = serve(PORT, { '/t.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>T</title><body>page'); } });
const data = mkdtempSync(join(TMP, 'rimba-g100-'));
const page = `http://localhost:${PORT}/t.html`;
const ITER = 600000;
const mk = pbkdf2Sync(PASS, EMAIL, ITER, 32, 'sha256');
const part = (info) => createHmac('sha256', mk).update(info).update(Buffer.from([1])).digest();
const seal = (plain, enc, mac) => {
  const iv = randomBytes(16), c = createCipheriv('aes-256-cbc', enc, iv), ct = Buffer.concat([c.update(plain), c.final()]);
  return `2.${[iv, ct, createHmac('sha256', mac).update(iv).update(ct).digest()].map((b) => b.toString('base64')).join('|')}`;
};
function register(base) {
  const post = (path, body) => spawnSync('curl', ['-s', '-k', '-w', '\n%{http_code}', '--max-time', '8', '-X', 'POST', '-H', 'content-type: application/json', `${base}${path}`, '--data', JSON.stringify(body)], { encoding: 'utf8' }).stdout.trim().split('\n');
  const [tok] = post('/identity/accounts/register/send-verification-email', { email: EMAIL, name: 'Test', receiveMarketingEmails: false });
  const key = randomBytes(64), { publicKey, privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
  return post('/identity/accounts/register/finish', {
    email: EMAIL, emailVerificationToken: tok.startsWith('"') ? JSON.parse(tok) : tok, masterPasswordHint: null,
    masterPasswordHash: pbkdf2Sync(mk, PASS, 1, 32, 'sha256').toString('base64'), kdf: 0, kdfIterations: ITER,
    userSymmetricKey: seal(key, part('enc'), part('mac')),
    userAsymmetricKeys: { publicKey: publicKey.export({ type: 'spki', format: 'der' }).toString('base64'), encryptedPrivateKey: seal(privateKey.export({ type: 'pkcs8', format: 'der' }), key.subarray(0, 32), key.subarray(32)) },
  }).at(-1);
}
const win = () => named('^Rimba Vault$');
const pop = (e) => cdp('popup/index.html', e);
const field = (type) => until(() => pop(`(() => { const a = document.activeElement; return document.hasFocus() && a?.tagName === 'INPUT' && a.type === '${type}'; })()`).catch(() => false), `the ${type} field with the keyboard`, 15000);
const typed = (t) => { sh(`xdotool type --delay 12 -- "${t}"`); sh('xdotool key Return'); };
const unlocked = () => cdp('sidepanel-disabled', `new Promise(r => chrome.storage.session.get(null, s => r(Object.keys(s).some(k => k.endsWith('_crypto_userKey')))))`);
const tabs = async () => (await sidebarTabs()).map((t) => t.title).join();
const gone = (ms) => until(() => !win(), 'the window gone', ms).then(() => true, () => false);
const start = async (args) => { const h = startRimba({ data, args }); await until(async () => /(^|,)T(,|$)/.test(await tabs().catch(() => '')), 'the page', 15000).catch(async (e) => { console.log('sidebar says', await sidebarTabs().then(JSON.stringify, String)); throw e; }); return h; };

let h = await start([page]);
try {
  await sleep(4000);
  check('signed out: a start asks for nothing', !win());
  await bridge('settings.set', { key: 'vault_storage', value: 'local' });
  const conf = await until(() => { try { return JSON.parse(readFileSync(join(data, 'rimba/vault/rimba.json'), 'utf8')); } catch { return null; } }, 'the local server', 15000);
  const base = `https://127.0.0.1:${conf.port}`;
  await until(() => spawnSync('curl', ['-sk', '-o', '/dev/null', '-w', '%{http_code}', `${base}/api/config`], { encoding: 'utf8' }).stdout === '200', 'its answer', 20000);
  const code = register(base); check('an account on the local server', code === '200', code);
  await sleep(2500);
  await bridge('vault.open');
  // The first run shows an introduction before the sign-in form.
  await until(async () => {
    if (await pop(`!!document.querySelector('input[type=email]')`).catch(() => false)) return true;
    await pop(`[...document.querySelectorAll('button, a')].find(b => /log in|get started|skip/i.test(b.textContent))?.click()`).catch(() => {}); await sleep(600);
    return false;
  }, 'the sign-in form', 15000);
  await pop(`document.querySelector('input[type=email]').focus()`); typed(EMAIL);
  await until(() => pop(`!!document.querySelector('input[type=password]')?.offsetParent`).catch(() => false), 'the password step', 12000);
  await pop(`document.querySelector('input[type=password]').focus()`); await sleep(300); typed(PASS);
  await until(unlocked, 'the sign-in', 20000); await sleep(1500);
  check('signed in; the key\'s own window stays', !!win());
  await stopRimba(h); await sleep(2500); // the DevTools port is free again

  // ---- a start with the vault locked
  h = await start([]);
  const before = await tabs(); console.log('tabs at the start:', before);
  await until(win, 'the unlock window', 15000);
  await field('password'); check('a start with the vault locked asks for the password, ready to type', true);
  if (process.env.SHOTS) shot(`${process.env.SHOTS}/unlock.png`);
  await sleep(3000); check('...and stays while the page finishes loading', !!win());
  typed(PASS);
  check('unlocking closes it', (await gone(12000)) && (await unlocked()), `unlocked ${await unlocked().catch((e) => e)}`);
  await sleep(1500);
  check('...with no new tab', (await tabs()) === before && !win(), await tabs());

  // ---- Bitwarden asks (its own call for a locked vault's suggestion in a page)
  await bridge('vault.lock'); await until(async () => (await unlocked()) === false, 'the lock, with the vault still there', 12000); await sleep(1500);
  check('locking it later asks for nothing, and the address bar\'s key shows it', !win() && await cdp('#sidebar', `!!document.querySelector('.addr__badge')`));
  const ask = () => cdp('sidepanel-disabled', `chrome.windows.create({ type: 'popup', focused: true, width: 380, height: 630, url: chrome.runtime.getURL('popup/index.html?uilocation=popout&singleActionPopout=auth_unlockExtension') }).then(() => 1)`);
  await ask(); await until(win, 'the window', 10000).catch(() => {}); await sleep(800);
  check('Bitwarden\'s unlock request opens in the window, not in a tab', !!win() && (await tabs()) === before, await tabs());
  await field('password'); typed(PASS);
  check('...and closes once unlocked', await gone(12000)); await sleep(1000);
  check('...with no new tab', (await tabs()) === before, await tabs());

  // ---- left without unlocking; and the key's own window
  await bridge('vault.lock'); await until(async () => (await unlocked()) === false, 'the second lock', 12000); await sleep(1500);
  await ask(); await until(win, 'the window', 10000); await field('password');
  const g = geometry(mainWin()); await click(g.x + g.w - 60, g.y + g.h - 60);
  check('a click in Rimba closes it', await gone(4000)); await sleep(2500);
  check('...and it does not come back', !win());
  await bridge('vault.open'); await field('password'); typed(PASS);
  await until(unlocked, 'the unlock', 12000); await sleep(2000);
  check('the window opened with the key stays after an unlock', !!win());
} catch (e) {
  check('g100 ran to the end', false, `${e.stack} | ${await pop('location.href + " " + document.body.innerText.slice(0, 300)').catch(() => 'no popup')}`);
  if (process.env.SHOTS) shot(`${process.env.SHOTS}/unlock-failed.png`);
} finally { await stopRimba(h); srv.close(); }
process.exit(results.every((r) => r.ok) ? 0 : 1);
