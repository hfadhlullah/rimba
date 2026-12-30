// Rimba started again right after it was closed (a second click on the dock): the closing one
// still holds the profile for a moment; the new one waits for it and opens its window, instead of
// ending with "the engine did not start". A Rimba that is running (not closing) still gets the
// command line of a second start, which opens nothing of its own.
// Usage: toolbox run -c rimba-dev env E2E_DISPLAY=:94 E2E_SIZE=1440x900 OUT=<dir> tools/e2e/run.sh g95-relaunch.mjs
import { mkdtempSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { WIN, sleep, sh, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, mainWin, geometry, logText, TMP } from './lib.mjs';

const srv = serve(8195);
const data = mkdtempSync(join(TMP, 'rimba-g95-'));
const url = 'http://localhost:8195/tab-page.html?name=R1';
let a = startRimba({ data, args: [url], log: join(data, 'a.log') }), b, c;
const alive = (h) => { try { process.kill(h.proc.pid, 0); return h.proc.exitCode === null; } catch { return false; } };
// The first Rimba held still, and let go on.
const still = () => { try { WIN ? sh(`xdotool suspend ${a.proc.pid}`) : process.kill(-a.proc.pid, 'SIGSTOP'); } catch {} };
const goOn = () => { try { WIN ? sh(`xdotool resume ${a.proc.pid}`) : process.kill(-a.proc.pid, 'SIGCONT'); } catch {} };
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'first Rimba');
  await sleep(1500);
  // A second start while the first runs: handed over, it ends; the first stays as it was.
  c = startRimba({ data, args: [], log: join(data, 'c.log') });
  await sleep(4000);
  check('a second start while Rimba runs ends (the running one keeps the profile)', !alive(c) && alive(a), logText(c).split('\n').filter((l) => /rimba:|profile/.test(l)).join(' | '));
  // Close it (Ctrl+Q) and start it again at once.
  const g = geometry(mainWin());
  sh(`xdotool mousemove ${g.x + 700} ${g.y + 400} click 1`); await sleep(300);
  sh('xdotool key ctrl+q');
  // On a real desktop the closing Rimba takes a second or two to end (1.6 s in the report); here
  // it ends at once. Held still (SIGSTOP) for 2 s, it is a Rimba that is still closing.
  await until(() => existsSync(join(data, 'rimba', 'quitting.pid')), 'the quitting marker', 5000);
  still();
  await sleep(200);
  const held = alive(a); // on a slow machine it can be gone before it is held: then there is nothing to wait for
  b = startRimba({ data, args: [], log: join(data, 'b.log') });
  const t0 = Date.now();
  await sleep(2000);
  goOn();
  await until(async () => !alive(a), 'the first Rimba gone', 15000);
  await sleep(1000);
  await until(async () => alive(b) && (await webPages()).length === 1, 'the new Rimba\'s page', 20000).catch(() => {});
  const pages = await webPages();
  const log = logText(b);
  console.log('# new start log:', log.split('\n').filter((l) => /rimba:|\[profile\]/.test(l)).join(' | '));
  check('started right after closing, the new Rimba opens its window and the last session', alive(b) && pages.length === 1 && /R1/.test(pages[0]?.url || ''), `${pages.length} pages, ${Date.now() - t0} ms`);
  if (!held) console.log('SKIP it waited for the closing one — that one had already ended');
  else check('it waited for the closing one rather than ending', /still closing: waiting/.test(log) && !/engine did not start/.test(log));
} catch (e) { console.log('FAIL script error —', e.message); } finally {
  goOn();
  for (const h of [a, b, c]) if (h) await stopRimba(h);
  srv.close();
}
