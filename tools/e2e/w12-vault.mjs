// Windows: Rimba Vault (tools/windows/e2e.ps1). It is loaded with its fixed id, the address bar has
// its key, and Local storage runs Rimba's own Vaultwarden: on 127.0.0.1 only, trusted by Rimba
// alone, closed to signups after the first account, backed up, and gone with Rimba, also when Rimba
// is killed. The Linux checks are g75-vault.mjs and g78-vault-local.mjs.
import { mkdtempSync, readFileSync, existsSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { execFileSync, spawnSync } from 'node:child_process';
import { sleep, cdp, targets, startRimba, stopRimba, until, serve, webPages, bridge, shot, logText, TMP, check, results } from './lib.mjs';

const ID = 'gagabdjcheiaogihddpjjkcgdkhnkegp';
const OUT = process.env.SHOTS || TMP;
const PORT = 8435;
const srv = serve(PORT, { '/t.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>T</title>'); } });
const data = mkdtempSync(join(TMP, 'rimba-w12-'));
const vault = join(data, 'rimba', 'vault');
const conf = () => JSON.parse(readFileSync(join(vault, 'rimba.json'), 'utf8'));
const servers = () => execFileSync('tasklist', ['/FI', 'IMAGENAME eq vaultwarden.exe', '/FO', 'CSV', '/NH'], { encoding: 'utf8' }).split('\n').filter((l) => l.startsWith('"vaultwarden'));
const curl = (args) => spawnSync('curl.exe', ['-s', '-o', 'NUL', '-w', '%{http_code}', '--max-time', '5', ...args], { encoding: 'utf8' });
const answers = (base) => until(() => curl(['-k', `${base}/api/config`]).stdout === '200', 'the server answering', 30000);
const env = async () => {
  await bridge('settings.open'); await sleep(400);
  await bridge('vault.state'); await sleep(1800);
  return cdp('sidepanel-disabled', `new Promise(r => chrome.storage.local.get('global_environment_environment', s => r(JSON.stringify((v => (v && v.__json__) ? JSON.parse(v.value) : (v || null))(s.global_environment_environment)))))`);
};
// As in g78-vault-local.mjs: Vaultwarden's signup, with test key strings it does not read.
const register = (base, email) => {
  const post = (path, body) => spawnSync('curl.exe', ['-s', '-k', '-w', '\n%{http_code}', '--max-time', '5', '-X', 'POST', '-H', 'content-type: application/json', `${base}${path}`, '--data-binary', '@-'], { encoding: 'utf8', input: JSON.stringify(body) }).stdout.trim().split('\n');
  const [tok, c1] = post('/identity/accounts/register/send-verification-email', { email, name: 'Test', receiveMarketingEmails: false });
  if (c1 !== '200') return c1;
  const token = tok.startsWith('"') ? JSON.parse(tok) : tok;
  return post('/identity/accounts/register/finish', { email, emailVerificationToken: token, masterPasswordHash: 'aGFzaA==', masterPasswordHint: null, userSymmetricKey: '2.YWJj|ZGVm|Z2hp', userAsymmetricKeys: { publicKey: 'cHVi', encryptedPrivateKey: '2.YWJj|ZGVm|Z2hp' }, kdf: 0, kdfIterations: 600000 })[1];
};
const start = () => startRimba({ data, args: [`http://localhost:${PORT}/t.html`] });
let h = start();
try {
  await until(async () => (await webPages()).length === 1, 'the page', 40000);
  await sleep(4000);
  const loaded = async () => (await targets()).some((t) => t.url.startsWith(`chrome-extension://${ID}/`));
  check('it starts off: not loaded, no key in the address bar', !(await loaded()) && !(await cdp('#sidebar', `!!document.querySelector('.addr__key')`)));
  await bridge('ext.set', { key: 'rimba-vault', on: '1' }); await sleep(500);
  await stopRimba(h);
  h = start();
  await until(async () => (await webPages()).length === 1, 'the page', 40000);
  await until(async () => (await targets()).some((t) => t.type === 'service_worker' && t.url.startsWith(`chrome-extension://${ID}/`)), 'the extension', 20000).catch(() => {});
  check('Rimba Vault is loaded, with its fixed id', (await targets()).some((t) => t.url.startsWith(`chrome-extension://${ID}/`)));
  await until(() => cdp('#sidebar', `!!document.querySelector('.addr__key')`), 'the key', 10000).catch(() => {});
  check('the address bar has its key', await cdp('#sidebar', `!!document.querySelector('.addr__key')`));
  // The extension's welcome page comes and goes at a first start; it would take the focus from the popup.
  await until(() => logText(h).includes('a Chrome window was opened'), 'the welcome page', 10000).catch(() => {});
  await sleep(2000);
  check('Cloud, as it starts: no server runs', servers().length === 0, servers().join());

  await cdp('#sidebar', `document.querySelector('.addr__key').click()`);
  const popup = async () => (await targets()).find((t) => t.url.includes('uilocation=popout'));
  await until(async () => (await popup())?.url.includes('senderTabId'), 'the popup', 15000).catch(() => {});
  await sleep(3500);
  shot(join(OUT, '01-popup.png'));
  const words = await cdp('uilocation=popout', 'document.body.innerText').catch(() => '');
  check('the key opens the vault', words.trim().length > 10, JSON.stringify(words.slice(0, 80)));

  await bridge('settings.set', { key: 'vault_storage', value: 'local' });
  await until(() => servers().length === 1, 'the server', 20000);
  const base = `https://127.0.0.1:${conf().port}`;
  await answers(base);
  const heard = execFileSync('netstat', ['-ano', '-p', 'TCP'], { encoding: 'utf8' }).split('\n').filter((l) => l.includes(`:${conf().port} `) && /LISTEN/.test(l));
  check('the server listens on 127.0.0.1 only', heard.length === 1 && heard[0].includes(`127.0.0.1:${conf().port}`), JSON.stringify(heard));
  const plain = curl([`${base}/api/config`]);
  await sleep(2500);
  const local = await env();
  const fetched = await cdp('sidepanel-disabled', `fetch('${base}/api/config').then(r => r.status).catch(e => 'error ' + e)`);
  check('only Rimba trusts its certificate', plain.stdout === '000' && fetched === 200, `curl ${plain.stdout}/${plain.status} rimba ${fetched}`);
  check('Rimba Vault is pointed at it', JSON.parse(local)?.urls?.base === base, local);
  await cdp('#settings', `document.querySelector('[data-sec=vault]').click()`); await sleep(1200);
  shot(join(OUT, '02-settings.png'));

  const first = register(base, 'one@example.com');
  await bridge('vault.state'); await sleep(4000);
  await answers(base);
  const second = register(base, 'two@example.com');
  check('the first account is made, a second is refused', first === '200' && second !== '200', `${first} then ${second}`);

  const out = mkdtempSync(join(tmpdir(), 'rimba-backup-'));
  await bridge('vault.export_to', { folder: out }); await sleep(2000);
  const dir = readdirSync(out).find((d) => d.startsWith('rimba-vault-backup-')) ?? '';
  const users = dir ? execFileSync('python3', ['-I', '-c', "import sqlite3,sys;print([r[0] for r in sqlite3.connect(sys.argv[1]).execute('select email from users')])", join(out, dir, 'db.sqlite3')], { encoding: 'utf8' }) : '';
  check('the backup holds the account', users.includes('one@example.com') && existsSync(join(out, dir, 'README.txt')), `${dir} ${users}`);

  await stopRimba(h);
  await sleep(1000);
  check('Rimba closes cleanly after the vault\'s first run', h.proc.exitCode === 0, `exit ${h.proc.exitCode}`);
  check('the server ends with Rimba', servers().length === 0, servers().join());
  h = start();
  await until(() => servers().length === 1, 'the server at the next start', 40000);
  await answers(base);
  // Only Rimba itself is ended, not what it started.
  execFileSync('taskkill', ['/F', '/PID', String(h.proc.pid)]);
  await sleep(2000);
  check('...and when Rimba is killed', servers().length === 0, servers().join());
  await stopRimba(h);
  h = start();
  await until(() => servers().length === 1, 'the server once more', 40000);
  await bridge('settings.set', { key: 'vault_storage', value: 'cloud' });
  await sleep(3000);
  const back = await env();
  await sleep(500);
  check('Cloud again: the server ends and Rimba Vault is back on Bitwarden', servers().length === 0 && JSON.parse(back)?.region === 'US', `${servers()} ${back}`);
  await stopRimba(h);
  check('...and after a later one', h.proc.exitCode === 0, `exit ${h.proc.exitCode}`);
  console.log(logText(h).split('\n').slice(-15).join('\n'));
} catch (e) {
  check('ran to the end', false, String(e));
  console.log(logText(h).split('\n').filter((l) => /\[(vault|ext)\]/.test(l)).slice(-15).join('\n'));
  const log = join(vault, 'server.log');
  if (existsSync(log)) console.log(readFileSync(log, 'utf8').slice(-2000));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.some((r) => !r.ok) ? 1 : 0);
