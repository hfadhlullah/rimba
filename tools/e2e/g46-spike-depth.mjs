// RETIRED (kaizen run 2026-11-27-one-window): A phase-8 spike (the depth of the per-tab window); there are no tab windows since phase 10.
// Kept for its history; it exits at once.
console.log('SKIP retired: see the comment at the top');
process.exit(0);
// Spike step 2a: the depth of the tab window, with and without a compositor. Depth 32 would mean
// the main window can be see-through (smooth outer corners, a blurred background); 24 closes it.
//   E2E_COMPOSITOR=none|xcompmgr tools/e2e/run.sh g46-spike-depth.mjs
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, mainWin, until, startRimba, stopRimba, check, TMP } from './lib.mjs';
const h = startRimba({ data: mkdtempSync(join(TMP, 'rimba-spike-')), args: ['about:blank'] });
try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2000);
  const w = mainWin();
  const info = sh(`xwininfo -id ${w}`);
  const depth = +/Depth: (\d+)/.exec(info)[1];
  check(`tab window depth with E2E_COMPOSITOR=${process.env.E2E_COMPOSITOR}`, true, `depth ${depth}`);
  console.log(info.split('\n').filter((l) => /Depth|Visual|Map State|Class/.test(l)).join(' | '));
} finally { await stopRimba(h); }
