// "Check for updates" and "Update now" (Settings, About), against a release server of its own: what
// is wrong with a release is told and nothing of it is installed; a good one replaces Rimba, which
// opens again with the same tabs, favorites, Box and settings.
// The Rimba it updates is a build for this check only (its key, server and version are in
// update-test.env): `just build-update-test`, then
//   E2E_BUNDLE=target/bundle-update-test tools/e2e/run.sh g111-update.mjs
//   OLD=<the same as an AppImage> NEW=<the AppImage to update to> tools/e2e/run.sh g111-update.mjs
// On Windows (tools/windows/install-test.ps1) that build sits in the installed Rimba (E2E_APP) and NEW
// is the real installer. Without NEW, on Linux, the "AppImage" is a script that starts target/bundle.
import { createHash, createPrivateKey, sign } from 'node:crypto';
import { spawn } from 'node:child_process';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { basename, join } from 'node:path';
import { WIN, ROOT, TMP, PORT as CDP, DISPLAY, sleep, sh, check, cdp, bridge, until, shot, startRimba, stopRimba, sidebarTabs, dbRows, results } from './lib.mjs';

const OUT = process.env.SHOTS || TMP;
const PORT = 8437;
// The private half of the key in update-test.env: for checks, so no secret.
const key = createPrivateKey({ key: Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), Buffer.alloc(32, 0x52)]), format: 'der', type: 'pkcs8' });
const data = mkdtempSync(join(TMP, 'rimba-g111-'));
const updates = join(data, 'rimba/updates');

// ---- the program to replace, and what replaces it
let app, next, version;
if (WIN) {
  app = join(process.env.E2E_APP, 'rimba.dll');
  next = process.env.NEW;
} else {
  mkdirSync(join(data, 'Apps'));
  app = join(data, 'Apps/My Rimba.AppImage');
  next = process.env.NEW || join(data, 'new');
  if (process.env.OLD) copyFileSync(process.env.OLD, app);
  else writeFileSync(app, 'the old one');
  if (!process.env.NEW) writeFileSync(next, `#!/bin/sh\ncd '${ROOT}/target/bundle' && exec ./rimba --ozone-platform=x11 "$@"\n#${'x'.repeat(3 << 20)}\n`);
  chmodSync(app, 0o755);
}
version = process.env.NEW_VERSION || /^version = "([\d.]+)"/m.exec(readFileSync(join(ROOT, 'Cargo.toml'), 'utf8'))[1];
const file = readFileSync(next), name = WIN ? 'Rimba-Setup-x64.exe' : 'Rimba-x86_64.AppImage';
const hash = (b) => createHash('sha256').update(b).digest('hex');

// ---- the release server
let release = {};
const good = () => ({ version, name, size: file.length, sha256: hash(file), body: file, signed: true });
const asked = [];
const server = createServer((req, res) => {
  asked.push(req.url);
  const r = release;
  if (r.gone) return req.socket.destroy();
  if (r.down) return res.writeHead(r.down).end('no');
  const list = Buffer.from(r.raw ?? JSON.stringify({ version: r.version, files: { [WIN ? 'windows-x86_64' : 'linux-x86_64']: { name: r.name, size: r.size, sha256: r.sha256 } } }));
  if (req.url === '/releases/latest/download/update.json') return res.end(list);
  if (req.url === '/releases/latest/download/update.json.sig') return res.end(sign(null, r.signed ? list : Buffer.from('another list'), key).toString('hex'));
  if (req.url !== `/releases/download/v${r.version}/${r.name}`) return res.writeHead(404).end('no');
  // GitHub sends a file from another address.
  res.writeHead(302, { location: `http://127.0.0.1:8439/${r.name}` }).end();
});
const files = createServer((req, res) => {
  const r = release;
  res.writeHead(200, { 'content-length': r.claim ?? r.body.length });
  if (r.cut) { res.write(r.body.subarray(0, r.body.length >> 1)); return setTimeout(() => res.destroy(), 400); }
  if (!r.slow) return res.end(r.body);
  let at = 0; const step = Math.ceil(r.body.length / 60);
  const t = setInterval(() => { if (at >= r.body.length || res.destroyed) { clearInterval(t); return res.end(); } res.write(r.body.subarray(at, (at += step))); }, 100);
});
const web = createServer((req, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(`<title>Tab ${req.url.slice(1)}</title>`); }).listen(8438, '127.0.0.1');
await new Promise((r) => files.listen(8439, '127.0.0.1', r));
await new Promise((r) => server.listen(PORT, '127.0.0.1', r));

const about = (e) => cdp('#settings', e);
const state = () => about(`document.querySelector('[data-update]')?.dataset.update`);
const said = () => about(`document.querySelector('[data-update]').textContent`);
const go = () => about(`document.querySelector('[data-update-go]').click()`);
const reach = (want, ms = 20000) => until(async () => want.split('|').includes(await state()), want, ms).catch(async (e) => { throw new Error(`${e.message}: ${await state()} ${await said()}`); });
const openAbout = async () => { await bridge('settings.open'); await until(() => about(`!!document.querySelector('.set__nl[data-sec="about"]')`), 'Settings'); await about(`document.querySelector('.set__nl[data-sec="about"]').click()`); await sleep(300); };
const program = () => hash(readFileSync(app));
const left = () => (existsSync(updates) ? readdirSync(updates) : []).concat(WIN ? [] : readdirSync(join(data, 'Apps')).filter((f) => f !== basename(app)));
const kept = () => JSON.stringify([
  dbRows(data, 'select url, title from tabs order by position'), dbRows(data, 'select url, title from favorites order by position'),
  dbRows(data, 'select kind, title, url from box_items order by id'), dbRows(data, "select key, value from settings where key in ('theme', 'palette') order by key"),
]);
/** Ask, and take the one step after it if the release is offered. */
const ask = async (r) => { release = r; await go(); await reach('none|current|available|error|manual'); };

const env = WIN ? {} : { XDG_STATE_HOME: join(data, 'state'), ...(process.env.OLD ? {} : { APPIMAGE: app, APPDIR: join(ROOT, process.env.E2E_BUNDLE || 'target/bundle') }) };
let h;
if (process.env.OLD) {
  const e = { ...process.env, ...env, DISPLAY, XDG_DATA_HOME: data, RIMBA_DEBUG: '1' }; delete e.WAYLAND_DISPLAY;
  h = { proc: spawn(app, [`--remote-debugging-port=${CDP}`, 'http://localhost:8438/A'], { env: e, detached: true, stdio: 'ignore' }), data, log: join(data, 'none') };
} else h = startRimba({ data, args: ['http://localhost:8438/A'], env });
const before = program();
try {
  await until(async () => (await sidebarTabs())?.length === 1, 'the first tab', 60000);
  await sleep(1500);
  await bridge('settings.set', { key: 'theme', value: 'light' }); await bridge('settings.set', { key: 'palette', value: 'mono' });
  for (const n of ['B', 'C']) { await bridge('tab.open', { url: `http://localhost:8438/${n}` }); await sleep(1200); }
  await bridge('cmd.action', { name: 'save' }); await sleep(600);
  await bridge('fav.promote', { tab: String((await sidebarTabs())[0].id), at: '0' }); await sleep(900);
  await openAbout();
  check('nothing is asked before the person asks', asked.length === 0 && (await state()) === 'idle', asked.join(' '));
  check('About shows this version', (await about(`document.querySelector('[data-version]').textContent`)) === '0.0.1');
  shot(join(OUT, '1-idle.png'));

  // ---- what is wrong with a release is told, and no file is asked for
  const refused = async (what, r) => { const n = asked.length; await ask(r); const files = asked.slice(n).filter((u) => !u.includes('update.json')); check(what, (await state()) === 'error' && !files.length, `${await said()} ${files}`); };
  await ask({ down: 404 });
  check('no release there: told calmly', (await state()) === 'none' && (await said()) === 'No update is out yet.', await said());
  await refused('the server has a problem: named so, not the connection', { down: 500 });
  check('...with its number', (await said()).includes('(500)'), await said());
  await refused('no connection', { gone: true });
  check('...is told as that', (await said()).includes('Check your connection'), await said());
  shot(join(OUT, '2-error.png'));
  await refused('a list somebody else signed', { ...good(), signed: false });
  await refused('a list that is not one', { ...good(), raw: '{"version":' });
  await refused('a file name that leads elsewhere', { ...good(), name: '../../evil' });
  await ask({ ...good(), version: '0.0.1' }); check('the same version: up to date', (await state()) === 'current', await said());
  await ask({ ...good(), version: '0.0.0' }); check('an older version is not offered', (await state()) === 'current', await said());

  // ---- a file that is not what the list says
  const bad = Buffer.from(file); bad[bad.length >> 1] ^= 1;
  for (const [what, r] of [
    ['one byte is different', { ...good(), body: bad }],
    ['the download breaks off', { ...good(), cut: true }],
    ['the file is longer than listed', { ...good(), body: Buffer.concat([file, Buffer.from('more')]) }],
    ['the file is shorter than listed', { ...good(), body: file.subarray(0, file.length - 9) }],
  ]) {
    await ask(r); await go(); await reach('error', 60000); await sleep(300);
    check(`${what}: told, deleted, not installed`, !left().length && program() === before, `${await said()} left: ${left()}`);
  }
  // It cannot be saved: a file is where its folder should be, and may not be replaced.
  if (!WIN) {
    rmSync(updates, { recursive: true, force: true }); writeFileSync(updates, '');
    chmodSync(join(data, 'rimba'), 0o500);
    await ask(good()); await go(); await reach('error'); check('it cannot be saved: told, not installed', program() === before, await said());
    chmodSync(join(data, 'rimba'), 0o700); rmSync(updates);
  }

  // ---- cancelled, then again
  await ask({ ...good(), slow: true }); await go();
  await until(async () => /\b[1-9]\d?%/.test(await said()), 'some progress'); shot(join(OUT, '3-downloading.png'));
  await go(); await sleep(600);
  check('cancelled, it is offered again and nothing is left', (await state()) === 'available' && !(existsSync(updates) && readdirSync(updates).length), `${await state()} ${left()}`);
  shot(join(OUT, '4-available.png'));

  // ---- changed on the disk between the download and the installation
  release = good(); await go(); await reach('ready', 60000); shot(join(OUT, '5-ready.png'));
  writeFileSync(join(updates, name), bad); await go(); await reach('error', 60000);
  check('changed after the download: told, deleted, not installed', !left().length && program() === before && h.proc.exitCode === null, `${await said()} left: ${left()}`);

  // ---- the good one
  await sleep(500);
  const mine = kept();
  await ask(good()); await go(); await reach('ready', 60000);
  await go();
  await until(() => h.proc.exitCode !== null || h.proc.signalCode !== null, 'the old Rimba to close', 30000);
  await until(() => program() !== before, 'the new program', 120000);
  let again;
  if (WIN) {
    // It opens by itself; the next start has the port this check needs.
    const pid = await until(() => { const p = sh(`powershell -NoProfile -Command "(Get-Process rimba -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0).Id"`).trim(); return /^\d+$/.test(p) && p; }, 'the new Rimba to open by itself', 60000);
    await sleep(4000); shot(join(OUT, '6-updated.png'));
    check('the new Rimba opened by itself', true, `process ${pid}`);
    const told = existsSync(join(data, 'rimba/rimba.log')) ? readFileSync(join(data, 'rimba/rimba.log'), 'utf8') : '';
    check('it says how it went', told.includes(`[update] wanted ${version}, this is ${version}`), told.match(/\[update\].*/)?.[0] ?? 'nothing');
    sh(`xdotool close ${sh(`xdotool mainof ${pid}`).trim()}`); await sleep(5000);
    again = startRimba({ data });
  } else check('the program is the new one, whole', program() === hash(file) && !!(statSync(app).mode & 0o100));
  await until(async () => (await sidebarTabs())?.length === 2, 'its tabs', 60000);
  if (!WIN) {
    const toast = await until(() => cdp('#toast', 'document.body.innerText.trim()'), 'a word about it', 8000).catch(() => '');
    check('the new Rimba opened by itself and says so', toast.includes(`Rimba is now ${version}`), toast); await sleep(500); shot(join(OUT, '6-updated.png'));
  }
  await sleep(1500);
  check('tabs, favorites, Box and settings are the same', kept() === mine, `${mine} -> ${kept()}`);
  await openAbout();
  check('About shows the new version', (await about(`document.querySelector('[data-version]').textContent`)) === version, version);
  check('a copy of the data from before is kept, the download is not', existsSync(join(data, 'rimba/before-update/rimba-0.0.1.db')) && !left().length && !existsSync(updates) && !existsSync(join(data, 'rimba/update.pending')), `left: ${left()}`);
  if (again) await stopRimba(again);
} catch (e) { check('g111 ran to the end', false, e.message); try { shot(join(OUT, 'error.png')); } catch {} } finally {
  await stopRimba(h);
  // The one that opened by itself is a process group of its own.
  if (!WIN) for (const pid of sh(`grep -lsz 'XDG_DATA_HOME=${data}' /proc/[0-9]*/environ | cut -d/ -f3 || true`).split('\n').filter(Boolean)) try { process.kill(+pid, 'SIGTERM'); } catch {}
  for (const s of [server, files, web]) s.close();
}
rmSync(join(data, 'Apps'), { recursive: true, force: true });
process.exit(results.some((r) => !r.ok) ? 1 : 0);
