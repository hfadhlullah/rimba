// G-09, G-10 (and the spike's CPU numbers): what the off-screen panels cost. Total PSS of every
// Rimba process (/proc/<pid>/smaps_rollup) with 1 and 10 tabs, CPU while nothing shows (SECS s),
// and CPU while a toast is shown every second (SECS s). Run it with RIMBA_PANELS=views for the
// baseline and unset (or osr) for the panels; both numbers are printed, compare them:
//   RIMBA_PANELS=views tools/e2e/run.sh g49-panel-cost.mjs ; tools/e2e/run.sh g49-panel-cost.mjs
import { mkdtempSync, readFileSync, readdirSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { execSync } from 'node:child_process';
import { sleep, cdp, bridge, until, startRimba, stopRimba, sidebarTabs, check, results, TMP } from './lib.mjs';

const SECS = +(process.env.SECS || 10);
const PORT = 8491;
const srv = createServer((q, r) => {
  r.writeHead(200, { 'content-type': 'text/html' });
  r.end(`<!doctype html><title>Tab ${q.url}</title><body style="margin:0;background:#334"><h1>${q.url}</h1>`);
}).listen(PORT, '127.0.0.1');
const data = mkdtempSync(join(TMP, 'rimba-g49-'));
const h = startRimba({ data, args: [`http://127.0.0.1:${PORT}/0`] });
const pids = () => execSync(`pgrep -g ${h.proc.pid} || true`, { encoding: 'utf8' }).split('\n').filter(Boolean).map(Number);
const pssMb = () => {
  let kb = 0;
  for (const p of pids()) { try { kb += +/Pss:\s+(\d+)/.exec(readFileSync(`/proc/${p}/smaps_rollup`, 'utf8'))[1]; } catch {} }
  return +(kb / 1024).toFixed(1);
};
const ticks = () => {
  let t = 0;
  for (const p of pids()) { try { const f = readFileSync(`/proc/${p}/stat`, 'utf8').replace(/^.*\) /, '').split(' '); t += +f[11] + +f[12]; } catch {} }
  return t;
};
const HZ = 100;
const cpu = async (secs, during) => {
  const t0 = ticks(), w0 = Date.now();
  await during(secs);
  return +(((ticks() - t0) / HZ / ((Date.now() - w0) / 1000)) * 100).toFixed(2);
};
try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(4000);
  const one = pssMb();
  console.log(`   PSS, 1 tab: ${one} MB`);
  for (let i = 1; i < 10; i++) { await bridge('tab.open', { url: `http://127.0.0.1:${PORT}/${i}` }); await sleep(900); }
  await until(async () => (await sidebarTabs()).length >= 10, '10 tabs', 20000);
  await sleep(4000);
  const ten = pssMb();
  console.log(`   PSS, 10 tabs: ${ten} MB`);
  const idle = await cpu(SECS, (s) => sleep(s * 1000));
  console.log(`   CPU, nothing shown, ${SECS} s: ${idle} % of a core`);
  const busy = await cpu(SECS, async (s) => {
    for (let i = 0; i < s; i++) { await bridge('drop.item', { kind: 'text', data: `Toast ${i}` }); await sleep(1000); }
    await bridge('toast.hide');
  });
  console.log(`   CPU, a toast every second, ${SECS} s: ${busy} % of a core`);
  console.log(JSON.stringify({ panels: process.env.RIMBA_PANELS || 'default', pss1: one, pss10: ten, idle, busy }));
  check('g49 measured', one > 0 && ten > 0);
} catch (e) {
  check('g49 ran to the end', false, e.message);
} finally {
  await stopRimba(h); srv.close();
}
process.exit(results.some((r) => !r.ok) ? 1 : 0);
