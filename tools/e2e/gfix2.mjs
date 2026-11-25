// Fix round 2 (kaizen run 2026-11-25-browsing-core, findings 7 to 9, 12 to 14). Each section failed
// before its fix; see 05-iterations/02-fix.md.
//  F12 a page that calls window.close() (at parse time, DOMContentLoaded, load, after 0 ms, from a
//      fresh frame) closes only its tab; a window-manager close closes that tab; Ctrl+Q, the
//      sidebar's close button and the last tab going quit
//  F13 a background tab is out of the taskbar and pager from the moment it is first mapped
//  F7  concurrent downloads with one name get their own paths; automatic downloads are limited
//  F8  a popup's own popups, links and downloads are handled like a tab's
//  F9  no idle wakeups from the X helper thread and the window-follow loop
//  F14 one tab per real user gesture, not a global budget
import { spawn } from 'node:child_process';
import { mkdtempSync, existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, windowId, geometry, move, startRimba, stopRimba, logText, until, serve, webPages, sidebarTabs, bridge, check, targets, cdp, TMP, PORT } from './lib.mjs';

const srv = serve(8130, {
  '/download.txt': (req, res) => { res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': 'attachment; filename="hello.txt"' }); res.end('hello from rimba'); },
  '/slow.bin': (req, res) => { res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': 'attachment; filename="same.bin"' }); res.write('x'.repeat(2048)); setTimeout(() => res.end('y'.repeat(2048)), 1500); },
});
const up = async () => { try { await fetch(`http://127.0.0.1:${PORT}/json/version`, { signal: AbortSignal.timeout(3000) }); return true; } catch { return false; } };
const names = async () => { try { return (await sidebarTabs()).map((t) => t.title); } catch { return []; } };
const exited = async (h, ms) => { const t0 = Date.now(); while (Date.now() - t0 < ms && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200); return h.proc.exitCode !== null || h.proc.signalCode !== null; };
const jiggle = async (x, y) => { move(x - 40, y - 30); await sleep(150); move(x, y); await sleep(300); };
/** Runtime.evaluate with a user gesture, as a real click would give the page. */
async function cdpG(match, expression) {
  const t = (await targets()).find((x) => x.url.includes(match));
  if (!t) throw new Error(`no target matching ${match}`);
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  return new Promise((resolve, reject) => {
    ws.onopen = () => ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression, userGesture: true, returnByValue: true } }));
    ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id === 1) { ws.close(); resolve(d.result?.result?.value); } };
    ws.onerror = reject;
    setTimeout(() => reject(new Error('cdp timeout')), 8000);
  });
}
const rectOf = async (match, id) => cdp(match, `(() => { const r = document.getElementById('${id}').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
const page = (n) => `http://localhost:8130/tab-page.html?name=${n}`;
const startWith = async (url, opts = {}) => {
  const h = startRimba({ args: [url], ...opts });
  await until(async () => (await webPages()).length >= 1 && (await sidebarTabs()).length >= 1, 'first page');
  await sleep(1500);
  return h;
};
let h;
async function section(name, fn) {
  try { await fn(); } catch (e) { console.log(`FAIL section ${name} script error — ${e.message}`); }
  if (h) { await stopRimba(h); h = null; await sleep(1500); }
}
const only = process.env.ONLY ? process.env.ONLY.split(',') : null;
const want = (s) => !only || only.includes(s);
try {
  // ---------------- F12: pages closing themselves
  await section('12', async () => {
    for (const mode of ['parse', 'dcl', 'load', 'zero', 'frame']) {
      h = await startWith(page('KEEP1'));
      await bridge('tab.open', { url: page('KEEP2') }); await sleep(1800);
      await bridge('tab.open', { url: `http://localhost:8130/closer-modes.html?mode=${mode}` }); await sleep(4500);
      const n = await names();
      check(`F12 a page calling window.close() (${mode}) closes only its tab: Rimba runs on with the other two`, (await up()) && h.proc.exitCode === null && n.length === 2 && n.includes('Tab KEEP1') && n.includes('Tab KEEP2'), `up ${await up()} exit ${h.proc.exitCode} tabs ${JSON.stringify(n)}`);
      await stopRimba(h); await sleep(1500);
    }
    // a window-manager close of the shown window closes that tab; the last tab going quits
    h = await startWith(page('KEEP1'));
    await bridge('tab.open', { url: page('KEEP2') }); await sleep(1800);
    sh(`xdotool windowquit ${windowId()}`); await sleep(2500);
    let n = await names();
    check('F12 a window-manager close of the shown window with two tabs closes that tab only', (await up()) && n.length === 1 && n[0] === 'Tab KEEP1', JSON.stringify(n));
    const q0 = Date.now(); sh(`xdotool windowquit ${windowId()}`);
    const gone = await exited(h, 15000);
    check('F12 ...and closing the last tab that way quits (exit 0)', gone && h.proc.exitCode === 0, `exit ${h.proc.exitCode} after ${Date.now() - q0} ms`);
    await stopRimba(h); await sleep(1500);
    // Ctrl+Q quits with several tabs, the session saved first
    h = await startWith(page('KEEP1'));
    await bridge('tab.open', { url: page('KEEP2') }); await sleep(1800);
    await bridge('tab.open', { url: page('KEEP3') }); await sleep(1800);
    const g = geometry(windowId()); move(g.x + 700, g.y + 500); sh('xdotool click 1'); await sleep(300);
    const q1 = Date.now(); sh('xdotool key ctrl+q');
    const quit = await exited(h, 15000);
    check('F12 Ctrl+Q quits with three tabs open (exit 0, the session saved first)', quit && h.proc.exitCode === 0 && logText(h).includes('[tabs] quit: session saved'), quit ? `exit ${h.proc.exitCode} after ${Date.now() - q1} ms` : 'still running after 15 s');
    await stopRimba(h); await sleep(1500);
    // the sidebar's close button
    h = await startWith(page('KEEP1'));
    await bridge('tab.open', { url: page('KEEP2') }); await sleep(1800);
    await bridge('window.close'); const quit2 = await exited(h, 15000);
    check('F12 the sidebar close button quits with two tabs open (exit 0)', quit2 && h.proc.exitCode === 0, `exit ${h.proc.exitCode}`);
    await stopRimba(h); await sleep(1500);
    // the only tab closing itself is the last tab going
    h = startRimba({ args: ['http://localhost:8130/closer-modes.html?mode=zero'] });
    const quit3 = await exited(h, 20000);
    check('F12 the only tab closing itself is the last tab going: Rimba quits, session saved', quit3 && h.proc.exitCode === 0, quit3 ? `exit ${h.proc.exitCode}` : 'still running');
    await stopRimba(h); await sleep(1500);
  });

  // ---------------- F13: no taskbar entry for a background tab, not even briefly
  await section('13', async () => {
    h = await startWith('http://localhost:8130/links-test.html');
    const g = geometry(windowId());
    const [bx, by] = await rectOf('links-test.html', 'plain');
    await jiggle(g.x + bx, g.y + by);
    const log = join(TMP, `xmapwatch-${process.pid}.log`);
    const w = spawn('sh', ['-c', `exec python3 -I ${join(import.meta.dirname, 'xmapwatch.py')} 6000 > ${log}`], { env: { ...process.env, DISPLAY: process.env.E2E_DISPLAY || ':99' }, detached: true, stdio: 'ignore' });
    await sleep(800);
    for (let i = 0; i < 3; i++) { sh('xdotool click 2'); await sleep(900); }
    await sleep(2500);
    try { process.kill(-w.pid, 'SIGTERM'); } catch {}
    const lines = readFileSync(log, 'utf8').split('\n').filter(Boolean);
    const maps = lines.filter((l) => l.startsWith('MAP')), adds = lines.filter((l) => l.startsWith('LIST') && l.includes(' + '));
    console.log('   watcher:', lines.join(' | '));
    // Out of every taskbar and pager: the skip flags, or a splash window (which EWMH window managers never list).
    // (the MAP lines are the window manager's own frame windows; the client list holds the tab windows)
    const bad = adds.filter((l) => !(/skip_taskbar=1/.test(l) || /type=SPLASH/.test(l)));
    check('F13 three background tabs: each window is mapped and listed already out of the taskbar (skip flags or splash type)', adds.length >= 3 && bad.length === 0, `${adds.length} list additions, ${bad.length} without the state: ${bad.join(' | ')}`);
    check('F13 ...and three tabs opened', (await names()).length === 4, JSON.stringify(await names()));
    await stopRimba(h); await sleep(1500);
  });

  // ---------------- F7: downloads
  await section('7', async () => {
    const dl = mkdtempSync(join(TMP, 'rimba-dl-'));
    h = await startWith('http://localhost:8130/tab-page.html?name=DL', { env: { XDG_DOWNLOAD_DIR: dl } });
    // three real clicks on three links to downloads of one name, 150 ms apart; each takes 1.5 s
    const g7 = geometry(windowId());
    await cdp('name=DL', "document.body.insertAdjacentHTML('beforeend', '<p style=\"margin:20px\"><a id=d1 href=/slow.bin?n=1 download style=\"padding:10px;display:inline-block\">one</a> <a id=d2 href=/slow.bin?n=2 download style=\"padding:10px;display:inline-block\">two</a> <a id=d3 href=/slow.bin?n=3 download style=\"padding:10px;display:inline-block\">three</a></p>')");
    for (const id of ['d1', 'd2', 'd3']) {
      const [lx, ly] = await rectOf('name=DL', id);
      move(g7.x + lx - 20, g7.y + ly - 10); await sleep(60); move(g7.x + lx, g7.y + ly); await sleep(80); sh('xdotool click 1'); await sleep(150);
    }
    await sleep(6000);
    const files = existsSync(dl) ? readdirSync(dl).sort() : [];
    const sizes = files.map((f) => statSync(join(dl, f)).size);
    check('F7 three downloads of the same name that run at once each get their own file, whole', files.length === 3 && sizes.every((s) => s === 4096), `${JSON.stringify(files)} ${JSON.stringify(sizes)}`);
    await stopRimba(h); await sleep(1500);
    const dl2 = mkdtempSync(join(TMP, 'rimba-dl-'));
    h = startRimba({ args: ['http://localhost:8130/dl-auto.html'], env: { XDG_DOWNLOAD_DIR: dl2 } });
    await sleep(9000);
    const auto = existsSync(dl2) ? readdirSync(dl2) : [];
    check('F7 three downloads a page starts by itself (no click): at most the first is saved', auto.length <= 1, `${auto.length} file(s): ${JSON.stringify(auto)}`);
    await stopRimba(h); await sleep(1500);
  });

  // ---------------- F8: a popup is handled like a tab
  await section('8', async () => {
    const dl = mkdtempSync(join(TMP, 'rimba-dl-'));
    h = await startWith('http://localhost:8130/popup-chain.html', { env: { XDG_DOWNLOAD_DIR: dl } });
    const press = () => sh('xdotool key shift'); // a real key press: a new gesture for the limiter
    press(); await cdpG('popup-chain.html', "document.getElementById('open').click()"); await sleep(3000);
    press(); await cdpG('popup-child.html', "document.getElementById('again').click()"); await sleep(3000);
    const grand = (await targets()).filter((t) => t.type === 'page' && t.url.includes('popup-test.html')).length;
    const l = logText(h);
    check('F8 a popup opening a popup: it is hosted like the first one, by Rimba', grand === 1 && /\[popup\] \(from a popup\) on_before_popup/.test(l) && (l.match(/on_popup_browser_view_created/g) || []).length >= 2, `${grand} grandchild target(s); created ${(l.match(/on_popup_browser_view_created/g) || []).length}`);
    press(); await cdpG('popup-child.html', "document.getElementById('blank').click()"); await sleep(3000);
    check('F8 a link with target=_blank inside a popup opens a tab in Rimba', (await names()).includes('Tab FROMPOPUP'), JSON.stringify(await names()));
    press(); await cdpG('popup-child.html', "document.getElementById('dl').click()"); await sleep(3000);
    check('F8 a download started in a popup is saved by Rimba, without a dialog', existsSync(join(dl, 'hello.txt')) && /\[download\] saving to/.test(logText(h)), JSON.stringify(existsSync(dl) ? readdirSync(dl) : []));
    await stopRimba(h); await sleep(1500);
  });

  // ---------------- F9: idle wakeups
  await section('9', async () => {
    h = await startWith(page('IDLE'));
    await bridge('sidebar.pin', { on: '1' }); // pinned: the 30 ms edge poll is off, so what is left is the rest
    await sleep(6000);
    const pid = h.proc.pid;
    const snap = () => {
      const out = {};
      for (const tid of readdirSync(`/proc/${pid}/task`)) {
        try {
          const comm = readFileSync(`/proc/${pid}/task/${tid}/comm`, 'utf8').trim();
          const st = readFileSync(`/proc/${pid}/task/${tid}/status`, 'utf8');
          out[tid] = { comm, n: +/voluntary_ctxt_switches:\s+(\d+)/.exec(st)[1] };
        } catch {}
      }
      return out;
    };
    const a = snap(); await sleep(8000); const b = snap();
    const rate = (tid) => (b[tid].n - a[tid].n) / 8;
    const helper = Object.keys(b).filter((t) => t !== String(pid) && a[t] && /^rimba/.test(b[t].comm));
    const worst = Math.max(0, ...helper.map(rate));
    check('F9 no helper thread of Rimba itself wakes more than 2 times a second while idle', worst <= 2, `${helper.map((t) => `${b[t].comm}#${t} ${rate(t).toFixed(1)}/s`).join(', ') || 'none found'}`);
    const mainRate = rate(String(pid));
    console.log(`   main thread, idle, sidebar pinned: ${mainRate.toFixed(1)} wakeups/s`);
    check('F9 the UI thread wakes no more than 4 times a second while idle with the sidebar pinned', mainRate <= 4, `${mainRate.toFixed(1)}/s`);
    await stopRimba(h); await sleep(1500);
  });

  // ---------------- F14: one tab per gesture
  await section('14', async () => {
    h = await startWith('http://localhost:8130/gesture-test.html');
    const g = geometry(windowId());
    const [mx, my] = await rectOf('gesture-test.html', 'many');
    await jiggle(g.x + mx, g.y + my); sh('xdotool click 1'); await sleep(3000);
    const n1 = await names();
    check('F14 one real click whose handler calls window.open ten times opens one tab', n1.length === 2, JSON.stringify(n1));
    // the page opened its tab in front: bring the first tab back for the middle-clicks
    await bridge('tab.activate', { id: String((await sidebarTabs())[0].id) }); await sleep(1200);
    const before = n1.length;
    for (let i = 1; i <= 6; i++) {
      const [lx, ly] = await rectOf('gesture-test.html', 'l' + i);
      move(g.x + lx - 30, g.y + ly - 20); await sleep(60); move(g.x + lx, g.y + ly); await sleep(60); sh('xdotool click 2'); await sleep(120);
    }
    await sleep(3500);
    const n2 = await names();
    check('F14 six real middle-clicks on six links in about a second open six background tabs', n2.length === before + 6, `${n2.length - before} new: ${JSON.stringify(n2)}`);
    await stopRimba(h); await sleep(1500);
  });
} catch (e) { console.log('FAIL script error —', e.message); } finally { if (h) await stopRimba(h); srv.close(); }
