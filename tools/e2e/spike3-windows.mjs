// Spike round 3: one frameless Chrome-style window per tab (RIMBA_SPIKE_WIN=1).
// PHASE=main (crash rounds, switch timing, geometry, window manager, focus, sidebar, hidden
// tabs, memory) | quit | ext (needs BITWARDEN_DIR). See run.sh.
import { execSync } from 'node:child_process';
import { sleep, cdp, sh, startRimba, stopRimba, until, serve, bridge, targets, logText, shot, contexts } from './lib.mjs';
const phase = process.env.PHASE || 'main';
const srv = serve(8130);
const page = (n, bg, extra = '') => `http://localhost:8130/spike3-page.html?name=${n}&bg=${bg}&busy=1${extra}`;
const h = startRimba({ args: [page('A', 'ff0000')], env: { RIMBA_SPIKE_WIN: '1' }, extension: phase === 'ext' });
const up = async () => { try { await fetch('http://127.0.0.1:9222/json/version', { signal: AbortSignal.timeout(3000) }); return true; } catch { return false; } };
const kids = (pid) => { const out = [pid]; for (const c of execSync(`pgrep -P ${pid} || true`, { encoding: 'utf8' }).split('\n').filter(Boolean)) out.push(...kids(+c)); return out; };
const pss = () => { let kb = 0; for (const p of kids(h.proc.pid)) { try { kb += +/Pss:\s+(\d+)/.exec(execSync(`cat /proc/${p}/smaps_rollup`, { encoding: 'utf8' }))[1]; } catch {} } return Math.round(kb / 1024); };
const pages = async () => (await targets()).filter((t) => t.type === 'page' && t.url.includes('spike3-page'));
const name = (t) => /name=(\w+)/.exec(t.url)[1];
const wins = () => { // [{id, title, mapped}] top-level windows of Rimba, by title "Tab ..."
  const ids = sh(`xdotool search --pid ${h.proc.pid} --name "^Tab" 2>/dev/null || true`).split('\n').filter(Boolean);
  return ids.map((id) => ({ id, title: sh(`xprop -id ${id} _NET_WM_NAME 2>/dev/null || true`).replace(/^[^=]*= "?/, '').replace(/"$/, ''), mapped: /IsViewable/.test(sh(`xwininfo -id ${id} 2>&1 || true`)) }));
};
const geo = (id) => { const o = sh(`xwininfo -id ${id}`); const g = (r) => +r.exec(o)[1]; return { x: g(/Absolute upper-left X:\s+(-?\d+)/), y: g(/Absolute upper-left Y:\s+(-?\d+)/), w: g(/Width: (\d+)/), h: g(/Height: (\d+)/) }; };
const visibleWin = () => wins().filter((w) => w.mapped);
const cmdOf = (log, n) => { const m = [...log.matchAll(/switch to (\d+): cmd_epoch_ms=([\d.]+)/g)].filter((x) => +x[1] === n); return m.at(-1) ? +m.at(-1)[2] : null; };
const side = (c, p) => bridge(c, p);
const sw = async (id) => { await bridge('spike3.switch', { id: String(id) }); await sleep(500); };
const open = async (n, bg, extra) => { await bridge('spike3.open', { url: page(n, bg, extra) }); await sleep(1800); };
try {
  await until(async () => (await pages()).length === 1, 'tab 1');
  await until(() => targets().then((t) => t.some((x) => x.url.includes('#sidebar'))), 'sidebar view');
  await sleep(1500);
  if (phase === 'main') {
    // ---- 1. no crash: 5 busy tabs, 20 rounds of open / switch / close
    for (const [n, bg] of [['B', '0000ff'], ['C', '00ff00'], ['D', 'ffff00'], ['E', 'ff00ff']]) await open(n, bg);
    console.log('5 tabs: page targets', (await pages()).length, '| mapped tab windows', visibleWin().length, 'of', wins().length);
    const ids = [1, 2, 3, 4, 5];
    let nextId = 6, alive = true;
    for (let i = 1; i <= 20 && alive; i++) {
      await open('R' + i, 'aaaaaa'); const nid = nextId++;
      await sw(ids[i % ids.length]); await sw(nid);
      await bridge('spike3.close', { id: String(nid) }); await sleep(500);
      alive = await up();
      if (!alive) console.log('CRASH in round', i);
    }
    await sleep(3000);
    await bridge('spike3.stats'); await sleep(300);
    console.log('1. after 20 rounds of open/switch/close with title, favicon and loading changing constantly: Rimba', (await up()) ? 'UP' : 'DOWN', '|', logText(h).split('\n').filter((l) => l.includes('stats windows')).at(-1));
    if (!(await up())) throw new Error('crashed');
    console.log('   remaining windows:', JSON.stringify(wins().map((w) => [w.title.slice(0, 8), w.mapped])));

    // ---- 3. window manager
    console.log('3. window list (_NET_CLIENT_LIST titles):');
    const list = sh('xprop -root _NET_CLIENT_LIST').replace(/^[^#]*# /, '').split(', ');
    for (const id of list) console.log('   ', id, sh(`xprop -id ${id} _NET_WM_NAME 2>/dev/null || true`).slice(0, 60));
    for (const w of wins().slice(0, 5)) console.log('   tab window', w.id, 'mapped', w.mapped, sh(`xprop -id ${w.id} _NET_WM_STATE WM_STATE 2>&1 | tr '\\n' ' '`));

    // ---- 2. switch timing, flash, geometry (tabs 1 red and 2 blue)
    const act = (n) => pages().then((p) => p.find((t) => name(t) === n));
    const times = [];
    for (let i = 0; i < 20; i++) {
      const to = i % 2 === 0 ? 2 : 1; const nm = to === 2 ? 'B' : 'A';
      await bridge('spike3.switch', { id: String(to) }); await sleep(600);
      const t = await act(nm); const raf = await cdp(t.url, 'window.__raf ?? null'); const c = cmdOf(logText(h), to);
      if (raf && c) times.push(raf - c);
    }
    times.sort((a, b) => a - b);
    console.log(`2. switch: command to first animation frame of the shown page, n=${times.length}: median ${times[Math.floor(times.length / 2)]?.toFixed(0)} ms, worst ${times.at(-1)?.toFixed(0)} ms, best ${times[0]?.toFixed(0)} ms`);
    // flash: sample the page centre pixel right after a switch
    const g0 = geo(visibleWin()[0].id); const px = g0.x + g0.w - 100, py = g0.y + g0.h - 100;
    const seq = [];
    await bridge('spike3.switch', { id: '1' }); await sleep(700);
    const t0 = Date.now(); await bridge('spike3.switch', { id: '2' });
    for (let i = 0; i < 8; i++) { seq.push(`${Date.now() - t0}ms:${sh(`import -window root -crop 1x1+${px}+${py} -depth 8 txt:- | tail -1 | grep -o '#[0-9A-F]*'`)}`); }
    console.log('   pixel at the page corner during a red-to-blue switch:', seq.join(' '));
    shot(`${process.env.OUT || '.'}/spike3-after-switch.png`);
    // geometry kept
    await sw(1); const v = visibleWin()[0];
    sh(`xdotool windowmove ${v.id} 120 90 windowsize ${v.id} 900 620`); await sleep(500);
    const before = geo(v.id); await sw(2); const after = geo(visibleWin()[0].id);
    console.log('   geometry after move+resize:', JSON.stringify(before), '-> next tab window', JSON.stringify(after));
    await bridge('window.max'); await sleep(800); const mx = geo(visibleWin()[0].id); await sw(1); const mx2 = geo(visibleWin()[0].id);
    console.log('   maximised', JSON.stringify(mx), '-> after switch', JSON.stringify(mx2), '| maximised state kept:', /MAXIMIZED_HORZ/.test(sh(`xprop -id ${visibleWin()[0].id} _NET_WM_STATE`)));
    await bridge('window.max'); await sleep(800);

    // ---- 3b. focus: typing without clicking reaches the new page
    await sw(2); const bt = await act('B'); console.log('   focus state after switching to B: X focus window', JSON.stringify(sh('xdotool getwindowfocus getwindowname 2>&1 || true')), '| B document.hasFocus()', await cdp(bt.url, 'document.hasFocus()'), '| activeElement', await cdp(bt.url, 'document.activeElement?.id'));
    sh('xdotool type --delay 30 abc'); await sleep(500); console.log('3b. focus after switch: typed abc into B without a click ->', JSON.stringify(await cdp(bt.url, 'document.getElementById("field").value')));
    await sw(1); sh('xdotool type --delay 30 xyz'); await sleep(500);
    const at = await act('A'); console.log('    and into A ->', JSON.stringify(await cdp(at.url, 'document.getElementById("field").value')));

    // ---- 6. hidden tabs: throttling
    for (const n of ['A', 'B', 'C']) { const t = await act(n); console.log('6.', n, 'visibilityState', await cdp(t.url, 'document.visibilityState'), '| visibility events', JSON.stringify((await cdp(t.url, 'window.__vis')).map((x) => x[0]))); }
    await sw(1); const tc = await act('C'); const c0 = await cdp(tc.url, 'window.__ticks()'); await sleep(12000); const c1 = await cdp(tc.url, 'window.__ticks()');
    console.log(`   hidden tab C counted ${c1 - c0} timer ticks in 12 s (100 ms timer: 120 means unthrottled, about 12 means 1 Hz throttling)`);

    // ---- 4. sidebar
    const w1 = visibleWin()[0]; const gg = geo(w1.id);
    sh(`xdotool mousemove ${gg.x + 700} ${gg.y + 400}`); await sleep(500);
    const sbMapped = () => sh('xdotool search --onlyvisible --pid ' + h.proc.pid + ' --name "" 2>/dev/null | wc -l');
    console.log('4. sidebar before hover: visible windows', sbMapped().trim());
    for (const dx of [150, 100, 60, 30, 12, 5, 4, 3]) { sh(`xdotool mousemove ${gg.x + dx} ${gg.y + 400 + (dx % 3)}`); await sleep(40); }
    await sleep(700);
    console.log('   after the pointer reaches the left edge: visible windows', sbMapped().trim(), '| log:', logText(h).split('\n').filter((l) => l.includes('sidebar shown')).length, 'reveal(s)');
    shot(`${process.env.OUT || '.'}/spike3-sidebar-revealed.png`);
    // trust: sidebar calls work, a page's call is refused
    await cdp('#sidebar', "fetch('rimba://ui/_bridge/log?msg=FROM_SIDEBAR_OK', {method:'POST'}).then(() => 1)"); await sleep(300);
    await bridge('sidebar.pin', { on: '1' }); await sleep(900);
    const pa = await act('A'); const innerW = await cdp(pa.url, 'document.documentElement.clientWidth'); const g2 = geo(visibleWin().find((w) => w.title.includes('Tab A'))?.id ?? visibleWin()[0].id);
    console.log(`   pinned: page width ${innerW} in a ${g2.w} px window (sidebar + 24 px gutter pushes the page: ${g2.w - innerW} px)`);
    shot(`${process.env.OUT || '.'}/spike3-sidebar-pinned.png`);
    await sw(3); const g3 = await cdp((await act('C')).url, 'document.documentElement.clientWidth'); console.log('   pin kept on the next tab window: page width', g3);
    await bridge('sidebar.pin', { on: '0' });
    await open('X', 'dddddd', '&attack=1'); await sleep(1500);
    const lg = logText(h);
    console.log('   trust: sidebar call reaches Rust:', lg.includes('[ui] FROM_SIDEBAR_OK'), '| page fetch refused:', !lg.includes('ATTACK_FETCH'), '| page <img> pin refused:', !/pinned=true[\s\S]*pinned=true/.test(lg), '| refusals logged:', (lg.match(/refused a rimba:\/\//g) || []).length);

    // ---- 5. memory
    for (const id of wins().map((w) => w.id)) void id;
    console.log('5. PSS MiB with all windows now:', pss(), '| tab windows', wins().length, '| processes', kids(h.proc.pid).length);
  }
  if (phase === 'mem') {
    const base = pss();
    for (const [n, bg] of [['B', '0000ff'], ['C', '00ff00'], ['D', 'ffff00'], ['E', 'ff00ff']]) await open(n, bg);
    await sleep(8000);
    console.log(`5. PSS MiB: 1 tab window ${base}; 5 tab windows (busy pages: title, favicon and loading changing) ${pss()}; processes ${kids(h.proc.pid).length}`);
  }
  if (phase === 'quit') {
    for (const [n, bg] of [['B', '0000ff'], ['C', '00ff00']]) await open(n, bg);
    await sw(2);
    const wid = visibleWin()[0].id;
    sh(`xdotool windowquit ${wid} 2>&1 || xdotool windowclose ${wid}`);
    const t0 = Date.now();
    while (Date.now() - t0 < 20000 && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200);
    console.log('quit by the window manager close request: exit code', h.proc.exitCode, 'signal', h.proc.signalCode, 'after', Date.now() - t0, 'ms');
    console.log(logText(h).split('\n').filter((l) => l.includes('[spike3] can_close') || l.includes('quitting') || l.includes('destroyed')).join('\n'));
    try { console.log('session file:', execSync(`cat ${h.data}/rimba/spike3-session.txt`, { encoding: 'utf8' }).split('\n').length, 'urls'); } catch { console.log('no session file'); }
  }
  if (phase === 'ext') {
    await open('B', '0000ff'); await sleep(2000);
    for (const t of await pages()) console.log('contexts', name(t), JSON.stringify(await contexts(t.url)));
    const all = (await targets()).filter((t) => t.type === 'page').map((t) => t.title + '|' + t.url.slice(0, 60));
    console.log('page targets', JSON.stringify(all));
    console.log('windows visible to the WM:', sh('xprop -root _NET_CLIENT_LIST').slice(0, 120), '| tab windows', wins().length);
    shot(`${process.env.OUT || '.'}/spike3-bitwarden.png`);
  }
} catch (e) { console.log('error', e.message); } finally { await stopRimba(h); srv.close(); console.log(h.log); }
