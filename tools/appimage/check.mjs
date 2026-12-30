// Start an AppImage on a private X display and check what a user needs from it. Run through
// check.sh (in a container, or here with a throwaway profile); never on your own display.
//   node check.mjs <Rimba-x86_64.AppImage> <output directory>
import { spawn, execSync } from 'node:child_process';
import { mkdirSync, openSync, readFileSync, readdirSync, readlinkSync, existsSync, rmSync } from 'node:fs';
import { get } from 'node:https';
import { join } from 'node:path';
import { DISPLAY, PORT, sleep, sh, cdp, targets, until, check, results, geometry, mainWin, hoverEdge, sidebarTabs, bridge, attach } from '../e2e/lib.mjs';

const [image, out] = process.argv.slice(2);
const home = join(out, 'home');
rmSync(home, { recursive: true, force: true });
for (const d of ['data', 'config', 'cache', 'state']) mkdirSync(join(home, d), { recursive: true });
const env = {
  ...process.env, DISPLAY, HOME: home, RIMBA_DEBUG: '1',
  XDG_DATA_HOME: join(home, 'data'), XDG_CONFIG_HOME: join(home, 'config'),
  XDG_CACHE_HOME: join(home, 'cache'), XDG_STATE_HOME: join(home, 'state'), TMPDIR: '/tmp',
};
delete env.WAYLAND_DISPLAY; delete env.LD_LIBRARY_PATH;
// This may itself run from an AppImage: the one checked must not take over its settings.
delete env.APPIMAGE; delete env.APPDIR; delete env.APPIMAGE_EXTRACT_AND_RUN;
const start = (args, name) => {
  const fd = openSync(join(out, name), 'w');
  const p = spawn(image, args, { cwd: home, env, detached: true, stdio: ['ignore', fd, fd] });
  p.done = new Promise((r) => p.on('exit', (code, signal) => r(signal || code)));
  return p;
};
const log = (n = 'rimba.log') => readFileSync(join(out, n), 'utf8');
const shot = (n) => sh(`import -window root ${join(out, n)}`);
const read = (f) => { try { return readFileSync(f, 'utf8'); } catch { return ''; } };
/** Every process running from the AppImage: its arguments and sandbox state. */
const procs = () => readdirSync('/proc').filter((p) => /^\d+$/.test(p)).map((pid) => {
  // The network and other services start as "/proc/self/exe": the program's real path tells them.
  let exe = ''; try { exe = readlinkSync(`/proc/${pid}/exe`); } catch {}
  let ns = ''; try { ns = readlinkSync(`/proc/${pid}/ns/user`); } catch {}
  return { pid: +pid, exe, ns, args: read(`/proc/${pid}/cmdline`).split('\0'), seccomp: /Seccomp:\s*(\d)/.exec(read(`/proc/${pid}/status`))?.[1] };
}).filter((p) => /\/(\.mount_Rimba|appimage_extracted_)[^/]*\/usr\/lib\/rimba\//.test(p.exe) || (p.exe === '' && p.args[0].includes('/usr/lib/rimba/')));

const app = start([`--remote-debugging-port=${PORT}`, 'https://example.com/'], 'rimba.log');
try {
  await until(async () => (await targets()).some((t) => t.url.startsWith('https://example.com')), 'the page', 60000);
  await sleep(4000);
  check('starts and opens an https page', (await cdp('https://example.com', 'document.title')) === 'Example Domain');
  shot('page.png');

  const all = procs();
  const main = all.find((p) => p.exe.endsWith('/rimba') && !p.args.some((a) => a.startsWith('--type=')));
  const type = (t) => all.filter((p) => p.args.includes(`--type=${t}`));
  check('no process was given --no-sandbox', all.length > 3 && !all.some((p) => p.args.includes('--no-sandbox')), `${all.length} processes`);
  // Renderers are forks of the sandboxed zygote and may keep its arguments.
  const boxed = all.filter((p) => p.seccomp === '2' && (p.ns === '' || p.ns !== main.ns));
  check('pages run in their own user namespace under seccomp', boxed.length >= 2, `${boxed.length} such processes; types: ${[...new Set(all.map((p) => (p.args.find((a) => a.startsWith('--type=')) || 'browser')))].join(' ')}`);
  const lib = (read(`/proc/${main.pid}/environ`).split('\0').find((e) => e.startsWith('LD_LIBRARY_PATH=')) || '').split('=')[1] || '';
  console.log('# libraries taken from the AppImage:', lib.split(':').filter(Boolean).map((d) => d.split('/').pop()).join(' ') || 'none');

  check('the ad block engine loads its lists', /\[adblock\] engine built/.test(log()), (log().match(/\[adblock\].*/g) || []).map((l) => l.replace(/\/.*\//, '')).join('; '));
  const ad = await cdp('https://example.com', `(async () => { const f = (u) => fetch(u, { mode: 'no-cors' }).then(() => 'loaded', () => 'blocked'); return [await f('https://example.com/?x'), await f('https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js')].join() })()`);
  check('an ad script is blocked, the page itself is not', ad === 'loaded,blocked', ad);

  await until(() => mainWin(), 'the window');
  await hoverEdge(mainWin());
  await sleep(1200);
  shot('sidebar.png');
  const shown = sh('xdotool search --onlyvisible --name "Rimba sidebar" || true');
  const tabs = await sidebarTabs();
  check('the sidebar opens', shown !== '' && tabs.length >= 1, JSON.stringify(tabs.map((x) => x.title)));

  const root = main.exe.replace(/\/usr\/lib\/rimba\/rimba$/, '');
  const mount = readFileSync('/proc/mounts', 'utf8').split('\n').find((l) => l.includes(` ${root} `));
  check('runs from a read-only mount', / ro,/.test(mount || ''), mount || `extracted to ${root}`);
  await bridge('settings.set', { key: 'vault_storage', value: 'local' });
  const alive = () => new Promise((ok, no) => {
    const { port } = JSON.parse(read(join(home, 'data/rimba/vault/rimba.json')));
    get({ host: '127.0.0.1', port, path: '/api/config', rejectUnauthorized: false }, (r) => { r.resume(); ok(`port ${port}: ${r.statusCode}`); }).on('error', no);
  });
  const vw = await until(alive, 'the vault server', 20000).catch((e) => String(e) + read(join(home, 'data/rimba/vault/server.log')).slice(0, 300));
  check('Local vault storage: its server starts and answers', / 200$/.test(vw), vw);
  check('Rimba Vault is found', /\[ext\]/.test(log()) || (await targets()).some((x) => x.url.startsWith('chrome-extension://gagabdjcheiaogihddpjjkcgdkhnkegp')));
  check('the profile is in XDG_DATA_HOME/rimba', existsSync(join(home, 'data/rimba/rimba.db')) && existsSync(join(home, 'data/rimba/profile')));

  const t = await attach('https://example.com');
  await t.call('Page.navigate', { url: 'chrome://sandbox' });
  await sleep(2500);
  const report = (await cdp('chrome://sandbox', 'document.body.innerText').catch(() => '')) || '';
  shot('sandbox.png');
  check("Chromium's own report says adequately sandboxed", /You are adequately sandboxed/.test(report), report.replace(/\s+/g, ' ').slice(0, 330));

  const second = start([], 'second.log');
  const code = await Promise.race([second.done, sleep(15000).then(() => 'still running')]);
  check('a second start hands over to the first and ends', code !== 'still running' && app.exitCode === null, `exit ${code}`);

  // xdotool fails when a window closes while it looks through them, as one does right now: ask again.
  let g; for (let i = 0; !g; i++) { try { g = geometry(mainWin()); } catch (e) { if (i > 20) throw e; await sleep(250); } }
  sh(`xdotool mousemove ${g.x + 700} ${g.y + 400} click 1`);
  await sleep(500);
  sh('xdotool key ctrl+q');
  const end = await Promise.race([app.done, sleep(20000).then(() => 'still running')]);
  await sleep(1500);
  check('quits cleanly', end === 0 && procs().length === 0 && !readFileSync('/proc/mounts', 'utf8').includes(root), `exit ${end}, ${procs().length} processes left`);
  console.log('# written in the home directory:', execSync(`cd ${home} && find . -mindepth 1 -maxdepth 3 -not -path '*mesa_shader*' | sort | tr '\\n' ' '`, { encoding: 'utf8' }));
} catch (e) {
  check('ran to the end', false, String(e));
  try { shot('failed.png'); } catch {}
  console.log(log().split('\n').slice(-25).join('\n'));
} finally {
  try { process.kill(-app.pid, 'SIGTERM'); } catch {}
  await sleep(1500);
  for (const p of procs()) { try { process.kill(p.pid, 'SIGKILL'); } catch {} }
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
