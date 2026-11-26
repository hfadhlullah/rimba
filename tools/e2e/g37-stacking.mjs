// Overlays stack with their tab window, never above other applications (a bug seen on KDE X11:
// the revealed sidebar showed over a terminal). Another X window (ImageMagick `display`) is put
// on top of Rimba on the private display; no mapped Rimba window may be stacked above it, with the
// sidebar revealed, pinned, and after Rimba was minimised. Reads _NET_CLIENT_LIST_STACKING.
// Usage: node g37-stacking.mjs   (see run.sh; needs `just build`)
import { mkdtempSync } from 'node:fs';
import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { sleep, sh, cdp, check, startRimba, stopRimba, until, serve, webPages, sidebarTabs, mainWin, geometry, move, hoverEdge, bridge, TMP, ROOT, DISPLAY } from './lib.mjs';

const srv = serve(8137);
const data = mkdtempSync(join(TMP, 'rimba-g37-'));
const h = startRimba({ data, args: ['http://localhost:8137/demo.html'] });
let other;
const stacking = () => (sh('xprop -root _NET_CLIENT_LIST_STACKING').split('#')[1] || '').split(',').map((x) => x.trim()).filter(Boolean).map((x) => parseInt(x, 16));
const nameOf = (id) => sh(`xdotool getwindowname 0x${id.toString(16)} 2>/dev/null || true`);
const mapped = (id) => /IsViewable/.test(sh(`xwininfo -id 0x${id.toString(16)} 2>&1 || true`));
async function report(label) {
  const st = stacking();
  const oi = st.indexOf(otherId);
  const above = st.slice(oi + 1).filter((id) => mapped(id) && /^Rimba|^Small|rimba/i.test(nameOf(id)));
  check(`${label}: no Rimba window above the other application`, oi >= 0 && above.length === 0, above.map((i) => nameOf(i)).join(', ') || 'none above');
}
let otherId = 0;
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  await sleep(2000);
  const win = mainWin(); const g = geometry(win);
  const putOther = async () => {
    other = spawn('display', ['-geometry', `+${g.x + 60}+${g.y + 60}`, join(ROOT, 'tools/e2e/icon.png')], { env: { ...process.env, DISPLAY }, detached: true, stdio: 'ignore' });
    await sleep(1500);
    otherId = parseInt(sh(`xdotool search --onlyvisible --name "icon.png" | tail -1`) || "0", 10);
    // The person clicks it: the window manager raises and activates it.
    sh(`xdotool windowactivate ${otherId}`); sh(`xdotool windowraise ${otherId}`);

  };
  await hoverEdge(win, 300); await sleep(700);
  const wasUp = !!sh('xdotool search --onlyvisible --name "Rimba sidebar" || true');
  check('the sidebar is revealed before the other window opens', wasUp);
  await putOther();
  check('the other window exists', otherId > 0, `id ${otherId}`);
  await sleep(500);
  await report('sidebar revealed, another window on top');
  await sleep(900);
  check('the revealed, unpinned sidebar went away when another application took the focus', !sh('xdotool search --onlyvisible --name "Rimba sidebar" || true'));
  try { process.kill(-other.pid); } catch {}
  await sleep(600);
  // pinned: it stays attached to its window and is not above another application either
  await bridge('sidebar.pin', { on: '1' }).catch(() => {});
  await sleep(900);
  await putOther(); await sleep(600);
  await report('sidebar pinned, another window on top');
  try { process.kill(-other.pid); } catch {}
  await sleep(500);
  // minimised: every Rimba overlay goes with the window
  sh(`xdotool windowminimize ${win}`); await sleep(900);
  const vis = sh('xdotool search --onlyvisible --name "^Rimba (sidebar|drop zone|toast|hint|command bar|flyer)$" || true');
  check('after a minimise no Rimba overlay is on screen', vis === '', vis || 'none');
  await putOther(); await sleep(500);
  await report('after minimise, another window on top');
  try { process.kill(-other.pid); } catch {}
  sh(`xdotool windowmap ${win} 2>/dev/null || true`);
} catch (e) { console.log('FAIL script error —', e.message); } finally {
  try { process.kill(-other.pid); } catch {}
  await stopRimba(h); srv.close();
}
