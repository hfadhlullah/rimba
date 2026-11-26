// A window-manager close (the taskbar, Alt+F4: _NET_CLOSE_WINDOW) of any tab window quits Rimba:
// with four tabs, one close request ends the process with code 0, and the next start restores all
// four tabs. A tab's own Ctrl+W closes only that tab (checked first, on the same session).
//   E2E_SIZE=1280x800 tools/e2e/run.sh g47-wmclose.mjs     (needs `just build`)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, bridge, mainWin, until, startRimba, stopRimba, check, results, TMP } from './lib.mjs';

const data = mkdtempSync(join(TMP, 'rimba-g47-'));
const here = new URL('.', import.meta.url).pathname;
const tabCount = () => cdp('#sidebar', `document.querySelectorAll('.tabs [data-tab]').length`);
const exited = (h, ms) => new Promise((res) => {
  if (h.proc.exitCode !== null) return res(h.proc.exitCode);
  const t = setTimeout(() => res('timeout'), ms);
  h.proc.once('exit', (c) => { clearTimeout(t); res(c); });
});
let h = startRimba({ data });
try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  for (const t of ['One', 'Two', 'Three', 'Four']) { await bridge('tab.open', { url: `data:text/html,<title>${t}</title><body>${t}` }); await sleep(900); }
  const n0 = await tabCount();
  // Rimba's own close of one tab: the others stay.
  const ids = await cdp('#sidebar', `[...document.querySelectorAll('.tabs [data-tab]')].map((e) => e.dataset.tab)`);
  await bridge('tab.close', { id: ids.at(-1) }); await sleep(1200);
  check('closing one tab from Rimba leaves the others and the process', (await tabCount()) === n0 - 1 && h.proc.exitCode === null, `${n0} -> ${await tabCount()}`);
  await bridge('tab.open', { url: 'data:text/html,<title>Five</title><body>Five' }); await sleep(2500);
  const before = await tabCount();
  check('four or more tabs before the close', before >= 4, String(before));
  sh(`python3 ${here}/wmclose.py ${mainWin()}`);
  const code = await exited(h, 15000);
  check('one window-manager close ends the process with code 0', code === 0, String(code));
  await sleep(500);
  h = startRimba({ data });
  await until(() => cdp('#sidebar', '1'), 'sidebar again', 30000);
  await sleep(3000);
  const after = await tabCount();
  check('the session restores every tab', after === before, `${before} -> ${after}`);
} catch (e) {
  check('g47 ran to the end', false, e.message);
} finally {
  await stopRimba(h);
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
