// G-78: Rimba Vault, Local. Choosing Local starts Rimba's own Vaultwarden on 127.0.0.1 over HTTPS
// with a certificate only Rimba trusts, points Rimba Vault at it, closes signups after the first
// account, keeps its files private, writes a backup that holds the account, stops with Rimba
// (also when Rimba is killed), and Cloud goes back to Bitwarden's servers.
import { mkdtempSync, readFileSync, writeFileSync, statSync, existsSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { execFileSync, spawnSync } from 'node:child_process';
import { sleep, cdp, startRimba, stopRimba, until, serve, webPages, bridge, shot, TMP, check, results } from './lib.mjs';

const PORT = 8988;
const srv = serve(PORT, { '/t.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>T</title>'); } });
const data = mkdtempSync(join(TMP, 'rimba-e2e-'));
const vault = join(data, 'rimba/vault');
const shots = process.env.SHOTS;
const conf = () => JSON.parse(readFileSync(join(vault, 'rimba.json'), 'utf8'));
// The Vaultwarden processes of this check (their working directory is this profile's vault).
const servers = () => readdirSync('/proc').filter((p) => /^\d+$/.test(p)).filter((p) => {
  try { return execFileSync('readlink', [`/proc/${p}/cwd`], { encoding: 'utf8' }).trim() === vault && readFileSync(`/proc/${p}/cmdline`, 'utf8').includes('vaultwarden'); } catch { return false; }
});
const curl = (args) => spawnSync('curl', ['-s', '-o', '/dev/null', '-w', '%{http_code}', '--max-time', '5', ...args], { encoding: 'utf8' });
const env = async () => {
  await bridge('settings.open'); await sleep(400);
  await bridge('vault.state'); await sleep(1800);
  return cdp('sidepanel-disabled', `new Promise(r => chrome.storage.local.get('global_environment_environment', s => r(JSON.stringify((v => (v && v.__json__) ? JSON.parse(v.value) : (v || null))(s.global_environment_environment)))))`);
};
// Bitwarden's signup, as Vaultwarden 1.37 takes it: a verification token (given back directly,
// there is no mail server), then the account (test key strings; the server does not read them).
const register = (base, email) => {
  const post = (path, body) => spawnSync('curl', ['-s', '-k', '-w', '\n%{http_code}', '--max-time', '5', '-X', 'POST', '-H', 'content-type: application/json', `${base}${path}`, '--data', JSON.stringify(body)], { encoding: 'utf8' }).stdout.trim().split('\n');
  const [tok, c1] = post('/identity/accounts/register/send-verification-email', { email, name: 'Test', receiveMarketingEmails: false });
  if (c1 !== '200') return c1;
  const token = tok.startsWith('"') ? JSON.parse(tok) : tok;
  return post('/identity/accounts/register/finish', { email, emailVerificationToken: token, masterPasswordHash: 'aGFzaA==', masterPasswordHint: null, userSymmetricKey: '2.YWJj|ZGVm|Z2hp', userAsymmetricKeys: { publicKey: 'cHVi', encryptedPrivateKey: '2.YWJj|ZGVm|Z2hp' }, kdf: 0, kdfIterations: 600000 })[1];
};
let h = startRimba({ data, args: [`http://localhost:${PORT}/t.html`] });
try {
  await until(async () => (await webPages()).length === 1, 'page', 30000);
  await sleep(2500);
  // Cloud (the default): nothing runs.
  const cloudEnv = await env();
  check('G-08 Cloud: no local server runs and Rimba Vault is on Bitwarden\'s cloud', servers().length === 0 && !/Self-hosted/.test(cloudEnv ?? ''), `${servers()} ${cloudEnv}`);
  // Local.
  await bridge('settings.set', { key: 'vault_storage', value: 'local' });
  await until(async () => servers().length === 1, 'server', 15000);
  const { port } = conf();
  const base = `https://127.0.0.1:${port}`;
  await until(async () => curl(['-k', `${base}/api/config`]).stdout === '200', 'server answering', 20000);
  const ss = execFileSync('ss', ['-Hltn'], { encoding: 'utf8' }).split('\n').filter((l) => l.includes(`:${port} `));
  check('G-01 the server listens on 127.0.0.1 only', ss.length === 1 && ss[0].includes(`127.0.0.1:${port}`), JSON.stringify(ss));
  const plain = curl([`${base}/api/config`]);
  await sleep(2500);
  const local = await env();
  const fetched = await cdp('sidepanel-disabled', `fetch('${base}/api/config').then(r => r.status).catch(e => 'error ' + e)`);
  check('G-02 only Rimba trusts its certificate: curl without -k fails, Rimba Vault\'s fetch works', plain.stdout === '000' && plain.status !== 0 && fetched === 200, `curl ${plain.stdout}/${plain.status} rimba ${fetched}`);
  check('G-03 Rimba Vault is pointed at the local server', JSON.parse(local)?.region === 'Self-hosted' && JSON.parse(local)?.urls?.base === base, local);
  check('G-02 nothing outside the vault folder: no NSS database was made', !existsSync(join(data, '.pki')) && !existsSync(join(process.env.HOME || '', '.pki-rimba-e2e')));
  // The first account, then signups close.
  const first = register(base, 'one@example.com');
  await bridge('vault.state'); await sleep(4000);
  await until(async () => curl(['-k', `${base}/api/config`]).stdout === '200', 'server again', 20000);
  const second = register(base, 'two@example.com');
  check('G-03 the first account is created on the local server', first === '200', `register ${first}`);
  check('G-04 after it, a second signup is refused', second !== '200', `second register ${second}`);
  if (shots) { await cdp('#settings', `document.querySelector('[data-sec=vault]').click()`); await sleep(1200); shot(`${shots}/local-settings.png`); }
  // Private files.
  const mode = (p) => (statSync(p).mode & 0o777).toString(8);
  check('G-06 vault files are private: vault/ 700, tls key 600, data/ 700', mode(vault) === '700' && mode(join(vault, 'tls/key.pem')) === '600' && mode(join(vault, 'data')) === '700', `${mode(vault)} ${mode(join(vault, 'tls/key.pem'))} ${mode(join(vault, 'data'))}`);
  // Backup.
  // Rimba takes a folder in its own temporary folder only (lib.mjs, startRimba: /tmp for a long path).
  const out = mkdtempSync(join((process.env.TMPDIR || '').length > 48 ? '/tmp' : tmpdir(), 'rimba-backup-'));
  await bridge('vault.export_to', { folder: out }); await sleep(1500);
  const dir = readdirSync(out).find((d) => d.startsWith('rimba-vault-backup-'));
  const users = dir ? JSON.parse(execFileSync('python3', ['-I', '-c', "import sqlite3,sys,json;c=sqlite3.connect('file:'+sys.argv[1]+'?mode=ro',uri=True);print(json.dumps([r[0] for r in c.execute('select email from users')]))", join(out, dir, 'db.sqlite3')], { encoding: 'utf8' })) : [];
  check('G-07 Export backup writes a copy that holds the account', users.includes('one@example.com') && existsSync(join(out, dir, 'README.txt')), `${dir} ${JSON.stringify(users)}`);
  rmSync(out, { recursive: true, force: true });
  // Stops with Rimba.
  await stopRimba(h);
  await sleep(1000);
  check('G-05 the server stops when Rimba quits', servers().length === 0, servers().join(','));
  { const c = conf(); c.last_backup = Math.floor(Date.now() / 1000) - 40 * 86400; c.last_reminder = 0; writeFileSync(join(vault, 'rimba.json'), JSON.stringify(c)); }
  h = startRimba({ data, args: [`http://localhost:${PORT}/t.html`] });
  await until(async () => servers().length === 1, 'server at start', 30000);
  await sleep(5000);
  const toast = await cdp('#toast', `document.body.innerText`).catch(() => '');
  check('G-07 at start, Local with an account and its last backup 40 days ago: a reminder toast', /last backed up 40 days ago/.test(toast), toast);
  process.kill(h.proc.pid, 'SIGKILL');
  await sleep(2000);
  check('G-05 ...and when Rimba is killed', servers().length === 0, servers().join(','));
  await stopRimba(h);
  // Back to Cloud.
  h = startRimba({ data, args: [`http://localhost:${PORT}/t.html`] });
  await until(async () => (await webPages()).length === 1, 'page again', 30000);
  await until(async () => servers().length === 1, 'server again', 15000);
  await bridge('settings.set', { key: 'vault_storage', value: 'cloud' });
  await sleep(3000);
  const back = await env();
  check('G-08 Cloud again: the server stops and Rimba Vault is back on the cloud', servers().length === 0 && JSON.parse(back)?.region === 'US', `${servers()} ${back}`);
  await stopRimba(h);
  // A second profile: the signup window, and a port another program took.
  const data2 = mkdtempSync(join(TMP, 'rimba-e2e-'));
  const vault2 = join(data2, 'rimba/vault');
  const conf2 = () => JSON.parse(readFileSync(join(vault2, 'rimba.json'), 'utf8'));
  const servers2 = () => readdirSync('/proc').filter((p) => /^\d+$/.test(p)).filter((p) => { try { return execFileSync('readlink', [`/proc/${p}/cwd`], { encoding: 'utf8' }).trim() === vault2; } catch { return false; } });
  h = startRimba({ data: data2, args: [`http://localhost:${PORT}/t.html`] });
  await until(async () => (await webPages()).length === 1, 'page 2', 30000);
  await sleep(2000);
  await bridge('settings.set', { key: 'vault_storage', value: 'local' });
  await until(async () => servers2().length === 1, 'server 2', 15000);
  { const c = conf2(); c.signup_until = 1; writeFileSync(join(vault2, 'rimba.json'), JSON.stringify(c)); }
  await bridge('settings.open'); await sleep(300); await bridge('vault.state'); await sleep(4000);
  const base2 = `https://127.0.0.1:${conf2().port}`;
  await until(async () => curl(['-k', `${base2}/api/config`]).stdout === '200', 'server 2 again', 20000);
  const late = register(base2, 'late@example.com');
  check('G-04 after the 15-minute window, a first signup is refused too (nobody can take an empty server)', late !== '200', `register ${late}`);
  const oldPort = conf2().port;
  await stopRimba(h);
  const { createServer } = await import('node:net');
  const blocker = createServer().listen(oldPort, '127.0.0.1');
  await sleep(500);
  h = startRimba({ data: data2, args: [`http://localhost:${PORT}/t.html`] });
  await until(async () => (await webPages()).length === 1, 'page 3', 30000);
  await until(async () => servers2().length === 1, 'server 3', 15000);
  await sleep(2500);
  const moved = conf2().port;
  await bridge('settings.open'); await sleep(300); await bridge('vault.state'); await sleep(2500);
  const env3 = await cdp('sidepanel-disabled', `new Promise(r => chrome.storage.local.get('global_environment_environment', s => r(JSON.stringify((v => (v && v.__json__) ? JSON.parse(v.value) : (v || null))(s.global_environment_environment)))))`);
  blocker.close();
  check('Port taken at start: the server moves to a free port and Rimba Vault follows it', moved !== oldPort && curl(['-k', `https://127.0.0.1:${moved}/api/config`]).stdout === '200' && JSON.parse(env3)?.urls?.base === `https://127.0.0.1:${moved}`, `${oldPort} -> ${moved} ${env3}`);
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  for (const p of servers()) { try { process.kill(+p, 'SIGTERM'); } catch {} }
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
