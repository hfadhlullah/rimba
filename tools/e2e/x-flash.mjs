import { spawn } from 'node:child_process';
import { WIN, sleep, bridge, geometry, windowId, startRimba, stopRimba, until, serve, sidebarTabs, logText, check } from './lib.mjs';
const srv = serve(8130);
const url = (n, bg) => `http://localhost:8130/spike3-page.html?name=${n}&bg=${bg}`;
for (const mode of ['a', 'b', 'c', 'd', 'e', 'f']) {
  const h = startRimba({ args: [url('P1', 'ff0000')], env: { RIMBA_COVER: mode } });
  await until(async () => (await sidebarTabs())?.length === 1, 'tab', 40000); await sleep(1500);
  await bridge('tab.open', { url: url('P2', '0000ff') }); await sleep(2000);
  const id = (await sidebarTabs()).map((t) => t.id), g = geometry(windowId());
  let n = 0;
  for (let i = 0; i < 12; i++) {
    const p = spawn('xdotool', ['pixelwatch', String(g.x + g.w - 120), String(g.y + g.h - 120), '700']); let buf = ''; p.stdout.on('data', (d) => (buf += d));
    await sleep(150); const t = Date.now(); await bridge('tab.activate', { id: String(id[i % 2]) });
    await new Promise((r) => p.on('close', r));
    const seq = buf.trim().split(/\r?\n/).map((l) => l.replace(' ', '@')); if (seq.length !== 2) n++;
    console.log(mode, i, seq.join(' ')); await sleep(250);
  }
  console.log(`mode ${mode}: ${n} of 12 with another colour`);
  await stopRimba(h);
}
check('done', true); srv.close(); process.exit(0);
