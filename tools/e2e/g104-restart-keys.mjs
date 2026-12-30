// G-104: after a restart the tab that comes back has the keyboard: a shortcut and typing work
// with nothing clicked (the vault's hidden helper page, made at the start, took it).
//   tools/e2e/run.sh g104-restart-keys.mjs     (needs `just build`)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, until, serve, startRimba, stopRimba, sidebarTabs, logText, TMP, check, results } from './lib.mjs';

const PORT = 8983, U = `http://localhost:${PORT}/`;
const srv = serve(PORT, { '/': (_q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end('<!doctype html><title>Page</title><body>page<script>window.keys="";addEventListener("keydown",e=>{window.keys+=e.key})</script>'); } });
const data = mkdtempSync(join(TMP, 'rimba-g104-'));
let h = startRimba({ data, args: [U] });
const pins = () => [...logText(h).matchAll(/\[shortcut\] Pin/g)].length;
try {
  await until(async () => (await sidebarTabs()).length === 1, 'the page', 30000); await sleep(2500);
  for (const n of [1, 2, 3]) {
    sh('xdotool key ctrl+q'); await until(() => h.proc.exitCode !== null || h.proc.signalCode !== null, 'the quit', 10000); await sleep(1500);
    h = startRimba({ data, args: [], log: join(data, `run${n}.log`) });
    await until(async () => (await sidebarTabs()).length === 1, 'the restored tab', 30000); await sleep(2500);
    const where = sh('xdotool getwindowfocus; xdotool getwindowfocus getwindowname; xprop -root _NET_ACTIVE_WINDOW').replace(/\n/g, ' | ');
    const before = pins(); sh('xdotool key ctrl+s'); await sleep(900);
    check(`restart ${n}: Ctrl+S works with nothing clicked`, pins() === before + 1, where);
    sh('xdotool key x'); await sleep(400);
    const keys = await cdp(U, 'window.keys + " focus=" + document.hasFocus()');
    check(`restart ${n}: the page gets the typing`, keys.includes('x'), keys);
  }
  // A page opened in the background does not take it either.
  await cdp(U, `(() => { const a = document.createElement('a'); a.href = '/?bg'; a.textContent = 'x'; a.style.cssText = 'position:fixed;inset:0;font-size:80px'; document.body.append(a); })()`);
  sh('xdotool mousemove 800 400 click 2'); await until(async () => (await sidebarTabs()).length === 2, 'the background tab', 8000); await sleep(1500);
  const before = pins(); sh('xdotool key ctrl+s'); await sleep(900);
  check('after a tab opened in the background: Ctrl+S works', pins() === before + 1);
} catch (e) { check('ran to the end', false, String(e)); } finally { await stopRimba(h); srv.close(); }
process.exit(results.every((r) => r.ok) ? 0 : 1);
