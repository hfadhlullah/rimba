// Two Settings that did nothing on 7584ad8 (fixed in kaizen run 2026-11-27-one-window):
//   R1 "Sidebar reveal": with real pointer moves to the window's left edge, the time from reaching
//      the edge to the sidebar's first frame on screen is about 0, 250 and 600 ms for Instant, Short
//      and Relaxed (the sidebar page's own mouseenter used to open it at once, past the wait)
//   R2 brushing the edge for 100 ms with Relaxed set does not open the sidebar
//   P1 "Start with sidebar pinned" on, Rimba started again with the same profile: the sidebar is
//      pinned and the page is the card beside it; off and started again: unpinned, the page full width
// Usage: node g62-settings-sidebar.mjs     (see run.sh; needs `just build`)
import { spawnSync } from 'node:child_process';
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, startRimba, stopRimba, until, serve, webPages, sidebarTabs, bridge, check, results, mainWin, wmQuit, TMP, DISPLAY } from './lib.mjs';

const PORT = 8162;
const srv = serve(PORT, {
  '/p.html': (req, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<!doctype html><title>Page P</title><body style="margin:0;background:#ff00ff">'); },
});
const URL_P = `http://localhost:${PORT}/p.html`;

// The pointer goes to the left edge the way a hand does; then the sidebar's X window (a child of
// Rimba's window, named "Rimba sidebar") is polled until it is on screen. One clock for both.
const PROBE = `
import sys, time, subprocess
from Xlib import display, X
wid, x, y, stay, wait = int(sys.argv[1], 0), int(sys.argv[2]), int(sys.argv[3]), float(sys.argv[4]), float(sys.argv[5])
d = display.Display(); top = d.create_resource_object('window', wid)
def shown():
    for c in top.query_tree().children:
        try:
            if c.get_wm_name() == 'Rimba sidebar' and c.get_attributes().map_state == X.IsViewable: return True
        except Exception: pass
    return False
mv = lambda px: subprocess.run(['xdotool', 'mousemove', str(px), str(y)])
mv(x + 500); time.sleep(0.6)
for dx in (150, 100, 60, 30, 12): mv(x + dx); time.sleep(0.04)
if shown(): print('ALREADY'); sys.exit()
mv(x + 3); t0 = time.time()
end = t0 + wait
while time.time() < end:
    if stay and time.time() - t0 >= stay:
        mv(x + 500); stay = 0
    if shown(): print('%.0f' % ((time.time() - t0) * 1000)); sys.exit()
    time.sleep(0.002)
print('NONE')
`;
const probe = (wid, x, y, stay, wait) => spawnSync('python3', ['-I', '-c', PROBE, String(wid), String(x), String(y), String(stay), String(wait)], { env: { ...process.env, DISPLAY }, encoding: 'utf8' }).stdout.trim();
const geo = (id) => { const o = sh(`xwininfo -id ${id}`); const g = (r) => +r.exec(o)[1]; return { x: g(/Absolute upper-left X:\s+(-?\d+)/), y: g(/Absolute upper-left Y:\s+(-?\d+)/), w: g(/Width: (\d+)/), h: g(/Height: (\d+)/) }; };

let h;
const data = mkdtempSync(join(TMP, 'rimba-g62-'));
const start = async () => {
  h = startRimba({ data, args: [URL_P] });
  await until(async () => (await webPages()).length >= 1 && (await sidebarTabs()).length >= 1, 'page', 30000);
  await sleep(2000);
};
const quit = async () => {
  wmQuit();
  const t0 = Date.now();
  while (Date.now() - t0 < 20000 && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200);
  await stopRimba(h);
};
try {
  await start();
  const wid = mainWin();
  const g = geo(wid);
  for (const [value, want, lo, hi] of [['instant', 0, 0, 150], ['short', 250, 220, 400], ['relaxed', 600, 570, 750]]) {
    await bridge('settings.set', { key: 'reveal', value }); await sleep(600);
    const got = [];
    for (let i = 0; i < 3; i++) {
      got.push(probe(wid, g.x, g.y + 400, 0, 2.5));
      sh(`xdotool mousemove ${g.x + 700} ${g.y + 400}`); await sleep(1500);
    }
    const ms = got.map(Number);
    check(`R1 "${value}": edge to the sidebar's first frame about ${want} ms (${lo}-${hi})`, ms.every((m) => m >= lo && m <= hi), `${got.join(', ')} ms`);
  }
  await bridge('settings.set', { key: 'reveal', value: 'relaxed' }); await sleep(600);
  const brushed = [];
  for (let i = 0; i < 3; i++) { brushed.push(probe(wid, g.x, g.y + 400, 0.1, 1.5)); await sleep(800); }
  check('R2 Relaxed: brushing the edge for 100 ms does not open the sidebar', brushed.every((b) => b === 'NONE'), brushed.join(', '));
  await bridge('settings.set', { key: 'reveal', value: 'instant' });

  // ---- start pinned
  await bridge('settings.set', { key: 'start_pinned', value: '1' }); await sleep(600);
  await quit();
  await start();
  let w2 = mainWin(), g2 = geo(w2);
  const sw = Math.min(320, Math.max(240, Math.floor(g2.w / 5)));
  let inner = await cdp('p.html', 'innerWidth + "x" + innerHeight');
  let ui = await cdp('#sidebar', 'document.querySelector(".side")?.classList.contains("is-flat")');
  check('P1 "Start with sidebar pinned" on, started again: pinned, the page is the card beside the sidebar', inner === `${g2.w - 8 - sw - 8 - 8}x${g2.h - 16}` && ui === true, `page ${inner} in ${g2.w}x${g2.h}, sidebar flat ${ui}`);
  await bridge('settings.set', { key: 'start_pinned', value: '0' }); await sleep(600);
  await quit();
  await start();
  w2 = mainWin(); g2 = geo(w2);
  inner = await cdp('p.html', 'innerWidth + "x" + innerHeight');
  ui = await cdp('#sidebar', 'document.querySelector(".side")?.classList.contains("is-flat")');
  check('P1 off, started again: not pinned, the page fills the window', inner === `${g2.w}x${g2.h}` && ui === false, `page ${inner} in ${g2.w}x${g2.h}, sidebar flat ${ui}`);
} catch (e) {
  check('script error', false, e.stack);
} finally {
  if (h) await stopRimba(h);
  srv.close();
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
