// Spike round 2 (a): shown tabs are blanked and pooled, never closed through CEF.
// Usage: PHASE=cycle|memory|quit node spike-a-pool.mjs   (see run.sh)
import { sleep, cdp, sh, geometry, windowId, click, startRimba, stopRimba, until, serve, webPages, bridge, sidebarTabs, logText, targets } from './lib.mjs';
import { execSync } from 'node:child_process';
const phase = process.env.PHASE || 'cycle';
const srv = serve(8130);
const page = (n) => `http://localhost:8130/tab-page.html?name=${n}`;
const h = startRimba({ args: [page('A')] });
const up = async () => { try { await fetch('http://127.0.0.1:9222/json/version', { signal: AbortSignal.timeout(3000) }); return true; } catch { return false; } };
const kids = (pid) => { const out = [pid]; for (const c of execSync(`pgrep -P ${pid} || true`, { encoding: 'utf8' }).split('\n').filter(Boolean)) out.push(...kids(+c)); return out; };
const pss = () => { let kb = 0; for (const p of kids(h.proc.pid)) { try { kb += +/Pss:\s+(\d+)/.exec(execSync(`cat /proc/${p}/smaps_rollup`, { encoding: 'utf8' }))[1]; } catch {} } return Math.round(kb / 1024); };
const ids = async () => (await sidebarTabs()).map((t) => t.id);
const open = async (n) => { await bridge('tab.open', { url: page(n) }); await sleep(2200); };
try {
  await until(async () => (await webPages()).length === 1, 'page A');
  await sleep(2500);
  if (phase === 'cycle') {
    for (let i = 1; i <= 20; i++) {
      await open('P' + i);
      const all = await ids();
      await bridge('tab.close', { id: String(all.at(-1)) }); await sleep(500);
      await bridge('tab.reopen'); await sleep(900);
      const all2 = await ids();
      await bridge('tab.close', { id: String(all2.at(-1)) }); await sleep(500);
      if (!(await up())) { console.log(`CRASH at round ${i}`); break; }
    }
    console.log('20 rounds of open, close, reopen, close: Rimba', (await up()) ? 'still up' : 'DOWN');
    console.log('log:', logText(h).split('\n').filter((l) => l.includes('reuses')).length, 'reuses; pool targets now:', (await targets()).filter((t) => t.type === 'page' && t.url === 'about:blank').length, 'blank pages');
    // reuse shows the new page and takes input
    await open('R');
    const wp = await webPages();
    const r = wp.find((t) => t.url.includes('name=R'));
    console.log('reused view shows the new page:', !!r, r?.title, '| web page targets', wp.length, '| blank targets', (await targets()).filter((t) => t.url === 'about:blank').length);
    const g = geometry(windowId());
    const pos = await cdp('name=R', '(() => { const r = document.getElementById("field").getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()');
    await click(g.x + pos[0], g.y + pos[1]); await sleep(300);
    sh('xdotool type --delay 20 pooled'); await sleep(400);
    console.log('reused view takes input:', await cdp('name=R', 'document.getElementById("field").value'));
    console.log('back history of the reused view (can go back to a closed tab\'s page):', await cdp('#sidebar', 'document.querySelector(\'[aria-label="Back"]\').disabled === false'));
  }
  if (phase === 'memory') {
    const base = pss();
    for (let i = 1; i <= 10; i++) await open('M' + i);
    await sleep(3000);
    const live = pss();
    for (const id of (await ids()).slice(1).reverse()) { await bridge('tab.close', { id: String(id) }); await sleep(400); }
    await sleep(4000);
    const pooled = pss();
    console.log(`PSS MiB: 1 tab ${base}; 11 live tabs ${live}; after closing 10 (10 blank pooled views) ${pooled}; per pooled view ${((pooled - base) / 10).toFixed(1)}; per live tab ${((live - base) / 10).toFixed(1)}; processes ${kids(h.proc.pid).length}`);
  }
  if (phase === 'quit') {
    for (let i = 1; i <= 3; i++) await open('Q' + i);
    for (const id of (await ids()).slice(1, 3)) { await bridge('tab.close', { id: String(id) }); await sleep(500); } // two pooled
    await open('Q9'); await open('Q10'); await sleep(1000); // reuse
    for (const id of (await ids()).slice(1, 2)) { await bridge('tab.close', { id: String(id) }); await sleep(500); } // one pooled again
    console.log('tabs before quit:', JSON.stringify((await sidebarTabs()).map((t) => t.title)), 'pooled via log:', logText(h).split('\n').filter((l) => l.includes('reuses')).length, 'reuses so far');
    await sleep(900); // let the debounced save happen first, to tell it from the on-quit save
    await bridge('window.close');
    const t0 = Date.now();
    while (Date.now() - t0 < 15000) { try { process.kill(h.proc.pid, 0); if (h.proc.exitCode !== null) break; } catch { break; } await sleep(200); }
    console.log('exit code', h.proc.exitCode, 'signal', h.proc.signalCode, 'after', Date.now() - t0, 'ms');
    console.log(execSync(`python3 -I -c "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); print('saved tabs:', c.execute('select position,url,active from tabs order by position').fetchall())" ${h.data}/rimba/rimba.db`, { encoding: 'utf8' }));
  }
} catch (e) { console.log('error', e.message); } finally { await stopRimba(h); srv.close(); console.log(h.log); }
