// G-01, G-02, G-03, G-04, G-13, G-18 (phase 3): the command bar from the keyboard. Ctrl+T and
// Ctrl+L open it, typing lists open tabs, history, "Go to" and "Search the web", Enter opens the
// choice (new tab or this tab), Esc gives the keyboard back to the page. Real X key presses
// (xdotool); the bar and the tabs are read over DevTools. Screenshots for the design check go
// to $OUT when SHOTS=1 (see shots in g20-cmdbar-shots.mjs).
// Usage: OUT=<dir> node g20-cmdbar.mjs     (see run.sh)
import { panelRect } from './panel-lib.mjs';
import { sleep, cdp, sh, geometry, click, shot, check, startRimba, stopRimba, logText, until, serve, webPages, sidebarTabs, bridge, targets } from './lib.mjs';

const out = process.env.OUT || '.';
const srv = serve(8140);
const calm = (n) => `http://localhost:8140/tab-page.html?name=${n}`;
const h = startRimba({ args: [calm('A')] });
const barWin = () => sh('xdotool search --onlyvisible --name "Rimba command bar" 2>/dev/null || true').split('\n').filter(Boolean)[0] || '';
const anyBarWin = () => sh('xdotool search --name "Rimba command bar" 2>/dev/null || true').split('\n').filter(Boolean)[0] || '';
const mainWin = () => {
  for (const id of sh('xdotool search --onlyvisible --name .').split('\n').filter(Boolean)) {
    const name = sh(`xdotool getwindowname ${id} 2>/dev/null || true`);
    if (/^Rimba (command bar|sidebar|drop zone)$/.test(name)) continue;
    const m = /Geometry: (\d+)x(\d+)/.exec(sh(`xdotool getwindowgeometry ${id}`));
    if (m && +m[1] > 400 && +m[2] > 300 && /IsViewable/.test(sh(`xwininfo -id ${id} 2>&1 || true`))) return id;
  }
  throw new Error('no Rimba window');
};
const bar = (expr) => cdp('#cmdbar', expr);
const rows = () => bar(`Array.from(document.querySelectorAll('.cmd__row')).map(r => ({ kind: r.dataset.kind, t: r.querySelector('.cmd__t').textContent, m: r.querySelector('.cmd__m')?.textContent ?? '', sel: r.getAttribute('aria-selected') === 'true' }))`);
const field = () => bar(`({ v: document.querySelector('.cmd__in').value, a: document.querySelector('.cmd__in').selectionStart, b: document.querySelector('.cmd__in').selectionEnd, focus: document.activeElement === document.querySelector('.cmd__in') && document.hasFocus() })`);
const tabs = async () => (await sidebarTabs()).map((t) => t.title);
const active = async () => (await sidebarTabs()).find((t) => t.active)?.title;
const addr = () => cdp('#sidebar', 'document.querySelector(".addr").getAttribute("aria-label")');
const pageOf = async (n) => (await webPages()).find((t) => t.url.includes(`name=${n}`));
const fieldOf = async (n) => cdp((await pageOf(n)).url, 'document.getElementById("field").value');
const waitOpen = () => until(async () => barWin() && (await field()).focus, 'the bar open and focused', 4000);
const waitShut = () => until(() => !barWin(), 'the bar closed', 4000);
const type = (t) => sh(`xdotool type --delay 12 -- "${t}"`);
// A key press reaches the page: its own keydown listener (tab-page.html) saw it.
const keyReaches = async (n) => {
  const count = async () => cdp((await pageOf(n)).url, 'window.__keys.length');
  const before = await count();
  sh('xdotool key z'); await sleep(300);
  return (await count()) === before + 1;
};
// `-f`: the window that really has the focus: the command bar, Settings and the Box are children
// of the tab window since the tidy-panels run (without it xdotool reports the tab window).
const wid0 = () => sh('xdotool getwindowfocus -f getwindowname');
try {
  await until(async () => (await webPages()).length === 1, 'page A');
  await until(() => cdp('#sidebar', 'document.querySelectorAll(".tabs [data-tab]").length'), 'sidebar tab list');
  await until(() => anyBarWin(), 'the (hidden) bar window exists', 8000).catch(() => {});
  for (const n of ['B', 'C', 'D', 'E']) { await bridge('tab.open', { url: calm(n) }); await sleep(1500); }
  await until(async () => (await sidebarTabs()).length === 5, 'five tabs');
  check('setup: five tabs', (await sidebarTabs()).length === 5, (await tabs()).join(', '));
  // (Off-screen, the bar's window is made at its first show, not at start.)
  check('the bar is not shown at the start', !barWin(), `window ${anyBarWin()}`);
  const g = geometry(mainWin());
  await click(g.x + 900, g.y + 500); await sleep(400);

  // ===== G-01 Ctrl+T =====
  sh('xdotool key ctrl+t'); await waitOpen();
  let f = await field();
  check('G-01 Ctrl+T opens the bar, empty and focused', f.v === '' && f.focus, JSON.stringify(f));
  check('G-01 X focus is in the bar window', /command bar/i.test(wid0()), wid0());
  const r0 = await rows();
  check('G-01 the empty bar lists tabs and actions (no history, no web search)', r0.some((r) => r.kind === 'tab') && r0.some((r) => r.kind === 'action') && !r0.some((r) => r.kind === 'history' || r.kind === 'search'), JSON.stringify(r0.map((r) => r.kind)));
  check('G-01 the current tab is marked "This tab"', r0.some((r) => r.kind === 'tab' && r.m === 'This tab'));
  type('http://localhost:8140/tab-page.html?name=N1');
  await sleep(300);
  const r1 = await rows();
  check('G-01 an address shows "Go to" first', r1[0]?.kind === 'go' && r1[0].t.startsWith('Go to localhost:8140'), JSON.stringify(r1.slice(0, 2)));
  check('G-01 and no "Search the web" row for an address', !r1.some((r) => r.kind === 'search'));
  sh('xdotool key Return'); await waitShut(); await until(async () => (await sidebarTabs()).length === 6, 'a sixth tab', 6000);
  await sleep(1200);
  check('G-01 Enter opens the address in a new tab and the bar closes', (await tabs()).length === 6 && (await active()) === 'Tab N1', `${(await tabs()).join(', ')} active ${await active()}`);
  check('G-01 focus is in the new page (a typed key arrives)', await keyReaches('N1'));

  // ===== G-02 Ctrl+L =====
  sh('xdotool key ctrl+l'); await waitOpen();
  f = await field();
  check('G-02 Ctrl+L opens the bar with this address, all selected', f.v.includes('name=N1') && f.a === 0 && f.b === f.v.length && f.focus, JSON.stringify(f));
  type('http://localhost:8140/tab-page.html?name=N2'); await sleep(200);
  sh('xdotool key Return'); await waitShut(); await sleep(2000);
  check('G-02 Enter loads it in the same tab, the tab count is unchanged', (await tabs()).length === 6 && (await active()) === 'Tab N2', `${(await tabs()).join(', ')}`);
  check('G-02 the address row shows the new page', (await addr()).includes('name=N2'), await addr());
  check('G-02 focus is in the page after Enter', await keyReaches('N2'));
  sh('xdotool key ctrl+l'); await waitOpen();
  const addrBefore = await addr(), tabsBefore = (await tabs()).join();
  type('something else'); await sleep(150);
  sh('xdotool key Escape'); await waitShut(); await sleep(500);
  check('G-02 Esc closes the bar with nothing changed', (await addr()) === addrBefore && (await tabs()).join() === tabsBefore, await addr());
  check('G-02 focus returns to the page after Esc (keys reach it)', await keyReaches('N2'));
  sh('xdotool key ctrl+t'); await waitOpen(); sh('xdotool key Escape'); await waitShut(); await sleep(300);
  check('G-02 Esc after Ctrl+T also returns the keyboard to the page', await keyReaches('N2'));
  // A click on the page closes the bar and the page keeps the keyboard.
  sh('xdotool key ctrl+t'); await waitOpen();
  const g2 = geometry(mainWin());
  await click(g2.x + 1000, g2.y + 650); await waitShut(); await sleep(300);
  check('click outside closes the bar, the page has the keyboard', await keyReaches('N2'));

  // The bar opened again while it is open still closes when focus moves to the page (review
  // finding 1): Ctrl+T then Ctrl+L, Ctrl+T then Ctrl+T, Ctrl+L then Ctrl+T.
  for (const [a, b] of [['ctrl+t', 'ctrl+l'], ['ctrl+t', 'ctrl+t'], ['ctrl+l', 'ctrl+t']]) {
    sh(`xdotool key ${a}`); await waitOpen();
    sh(`xdotool key ${b}`); await sleep(500); await waitOpen();
    const g3 = geometry(mainWin());
    await click(g3.x + 1000, g3.y + 650);
    let shut = true;
    await until(() => !barWin(), 'closed by a click', 2500).catch(() => { shut = false; });
    check(`G-02 ${a} then ${b} while open: a click on the page still closes the bar`, shut, shut ? '' : 'still open');
    if (!shut) { sh('xdotool key Escape'); await sleep(500); }
    check(`G-02 ${a} then ${b}: the page has the keyboard afterwards`, await keyReaches('N2'));
  }
  sh('xdotool key ctrl+t'); await waitOpen();
  sh('xdotool key ctrl+l'); await sleep(500); await waitOpen();
  sh('xdotool key Escape'); await waitShut(); await sleep(300);
  check('G-02 Ctrl+T then Ctrl+L then Esc closes it and the page has the keyboard', await keyReaches('N2'));

  // ===== empty bar: at most three actions, no scrolling at 800 px =====
  sh('xdotool key ctrl+t'); await waitOpen(); await sleep(300);
  {
    const e = await rows();
    const sc = await bar(`(() => { const l = document.querySelector('.cmd__list'); return { over: l.scrollHeight - l.clientHeight, fadeBottom: l.classList.contains('fade-bottom') }; })()`);
    check('empty bar shows at most 3 actions', e.filter((x) => x.kind === 'action').length === 3, JSON.stringify(e.map((x) => x.kind)));
    check('empty bar does not scroll at 800 px', sc.over <= 1 && !sc.fadeBottom, `${JSON.stringify(sc)} window ${JSON.stringify(geometry(mainWin()))}`);
  }
  sh('xdotool key Escape'); await waitShut();

  // ===== typing: "Search the web" is a fixed last row, in view =====
  sh('xdotool key ctrl+t'); await waitOpen(); type('tab'); await sleep(400);
  {
    const v = await bar(`(() => { const r = document.querySelector('.cmd__row[data-kind="search"]'); if (!r) return null; const b = r.getBoundingClientRect(); const l = document.querySelector('.cmd__list'); return { top: b.top, bottom: b.bottom, inner: innerHeight, scrolls: l.scrollHeight > l.clientHeight, listBottom: l.getBoundingClientRect().bottom, inList: l.contains(r) }; })()`);
    check('typing "tab": the search row is fully in view below the list, not inside it', !!v && v.bottom <= v.inner && v.top >= v.listBottom - 1 && !v.inList, JSON.stringify(v));
    const rr = await rows();
    check('typing "tab": the list scrolls (more rows than fit) while the search row stays last', rr.at(-1)?.kind === 'search' && rr.length > 8, `${rr.length} rows`);
    sh('xdotool key Up'); await sleep(100);
    check('typing "tab": Up from the first row selects the search row', (await rows()).at(-1).sel === true);
  }
  sh('xdotool key Escape'); await waitShut();

  // ===== G-03 open tabs in the bar =====
  sh('xdotool key ctrl+t'); await waitOpen(); type('tab c'); await sleep(300);
  let r = await rows();
  check('G-03 typing part of a tab title lists that tab first', r[0]?.kind === 'tab' && r[0].t === 'Tab C', JSON.stringify(r.map((x) => `${x.kind}:${x.t}`)));
  const before = (await tabs()).length;
  sh('xdotool key Return'); await waitShut(); await sleep(1000);
  check('G-03 Enter in new mode switches to it without a new tab', (await active()) === 'Tab C' && (await tabs()).length === before, `${await active()} ${(await tabs()).length}`);
  sh('xdotool key ctrl+l'); await waitOpen(); type('localhost:8140'); await sleep(300);
  r = await rows();
  check('G-03 the host matches a tab too', r.some((x) => x.kind === 'tab' && x.m === 'localhost:8140'), JSON.stringify(r.map((x) => `${x.kind}:${x.m}`)));
  sh('xdotool key ctrl+a'); type('tab d'); await sleep(300);
  r = await rows();
  check('G-03 here mode lists the tab as well', r[0]?.kind === 'tab' && r[0].t === 'Tab D', JSON.stringify(r.slice(0, 2)));
  sh('xdotool key Return'); await waitShut(); await sleep(1000);
  check('G-03 Enter in here mode switches to it, no tab is loaded over the current one', (await active()) === 'Tab D' && (await tabs()).length === before, `${await active()} ${(await tabs()).join(', ')}`);
  check('G-03 and the page of the tab we left still has its own page', !!(await pageOf('C')) && !!(await pageOf('N2')));
  // arrows
  sh('xdotool key ctrl+t'); await waitOpen(); type('tab'); await sleep(300);
  sh('xdotool key Down Down'); await sleep(100);
  r = await rows();
  check('G-03 Down moves the selection (two rows down)', r[2]?.sel === true, JSON.stringify(r.map((x) => x.sel)));
  sh('xdotool key Up'); await sleep(100); r = await rows();
  check('G-03 Up moves it back', r[1]?.sel === true);
  sh('xdotool key Tab'); await sleep(100); r = await rows();
  check('G-03 Tab moves down like Down', r[2]?.sel === true);
  sh('xdotool key shift+Tab'); await sleep(100); r = await rows();
  check('G-03 Shift+Tab moves up', r[1]?.sel === true);
  sh('xdotool key Escape'); await waitShut();
  // mouse
  sh('xdotool key ctrl+t'); await waitOpen(); type('tab b'); await sleep(300);
  const rect = await bar(`(() => { const r = document.querySelector('.cmd__row[data-kind="tab"]').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  const bw = barWin(); const bg = geometry(bw);
  await click(bg.x + rect[0], bg.y + rect[1]); await waitShut(); await sleep(1000);
  check('G-03 a click on a row runs it (switches to Tab B)', (await active()) === 'Tab B', await active());

  // ===== G-04 web search =====
  sh('xdotool key ctrl+t'); await waitOpen(); type('hello world'); await sleep(300);
  r = await rows();
  check('G-04 text that is not an address ends with "Search the web for"', r.at(-1)?.kind === 'search' && r.at(-1).t === 'Search the web for “hello world”', JSON.stringify(r.at(-1)));
  check('G-04 and has no "Go to" row', !r.some((x) => x.kind === 'go'));
  sh('xdotool key End'); // keep the selection on the first row; pick the search row with Up from the top (wraps to the last)
  sh('xdotool key Up'); await sleep(100);
  r = await rows();
  check('G-04 Up from the first row wraps to the search row', r.at(-1).sel === true, JSON.stringify(r.map((x) => x.sel)));
  const tabsN = (await tabs()).length;
  sh('xdotool key Return'); await waitShut(); await sleep(1800);
  {
  // DuckDuckGo adds its own parameters to the address once it answers; the text is the q parameter.
  const u = new URL((await addr()).replace(/^Address: /, ''));
  check('G-04 Enter opens the DuckDuckGo results for exactly that text, in a new tab', u.origin === 'https://duckduckgo.com' && u.searchParams.get('q') === 'hello world' && (await tabs()).length === tabsN + 1, await addr());
}

  // ===== G-13 window =====
  sh('xdotool key ctrl+t'); await waitOpen(); await sleep(300);
  const bw2 = barWin();
  const state = sh(`xprop -id ${bw2} _NET_WM_STATE`);
  check('G-13 the bar is left out of the taskbar and pager', /SKIP_TASKBAR/.test(state) && /SKIP_PAGER/.test(state), state.trim());
  check('G-13 exactly one bar window', sh('xdotool search --name "Rimba command bar" | wc -l') === '1');
  let mw = geometry(mainWin()), bgm = panelRect(bw2, 'cmd');
  const cx = (gg) => gg.x + gg.w / 2;
  check('G-13 the bar is centred on the tab window, 14% from the top, 640 wide', Math.abs(cx(bgm) - cx(mw)) <= 2 && Math.abs(bgm.y - (mw.y + Math.round(mw.h * 0.14))) <= 3 && bgm.w === 640, `bar ${JSON.stringify(bgm)} window ${JSON.stringify(mw)}`);
  shot(`${out}/g20-bar-open.png`);
  sh(`xdotool windowmove ${mainWin()} 120 60`); await sleep(900);
  mw = geometry(mainWin()); bgm = panelRect(barWin() || bw2, 'cmd');
  check('G-13 after the window moved the bar is centred on it again', Math.abs(cx(bgm) - cx(mw)) <= 2 && Math.abs(bgm.y - (mw.y + Math.round(mw.h * 0.14))) <= 3, `bar ${JSON.stringify(bgm)} window ${JSON.stringify(mw)}`);
  sh(`xdotool windowsize ${mainWin()} 1100 700`); await sleep(1200);
  mw = geometry(mainWin()); bgm = panelRect(barWin() || bw2, 'cmd');
  check('G-13 after the window was resized the bar is centred again', Math.abs(cx(bgm) - cx(mw)) <= 2 && Math.abs(bgm.y - (mw.y + Math.round(mw.h * 0.14))) <= 3, `bar ${JSON.stringify(bgm)} window ${JSON.stringify(mw)}`);
  sh(`xdotool windowsize ${mainWin()} 560 600`); await sleep(1200);
  check('G-13 in a narrow window the bar is narrower than 640', panelRect(barWin() || bw2, 'cmd').w < 640 || geometry(mainWin()).w >= 640 + 48, JSON.stringify(panelRect(barWin() || bw2, 'cmd')));
  sh(`xdotool windowsize ${mainWin()} 1280 800`); await sleep(1000);
  sh('xdotool key Escape'); await waitShut();
  // fullscreen
  await bridge('tab.open', { url: 'http://localhost:8140/essentials-test.html' }); await sleep(2000);
  const fsPage = (await webPages()).find((t) => t.url.includes('essentials-test'));
  const evalGesture = async (url, expression) => {
    const t = (await targets()).find((x) => x.url === url); const ws = new WebSocket(t.webSocketDebuggerUrl);
    await new Promise((res) => (ws.onopen = res));
    ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression, userGesture: true, awaitPromise: true } }));
    await new Promise((res) => (ws.onmessage = (m) => JSON.parse(m.data).id === 1 && res())); ws.close();
  };
  sh('xdotool key ctrl+t'); await waitOpen();
  await evalGesture(fsPage.url, "document.getElementById('vid').requestFullscreen()"); await sleep(1800);
  check('G-13 the bar is hidden when the page goes fullscreen', !barWin() && /FULLSCREEN/.test(sh(`xprop -id ${mainWin()} _NET_WM_STATE`)), `bar ${barWin() || 'none'}`);
  sh('xdotool key ctrl+t'); await sleep(800);
  check('G-13 Ctrl+T in fullscreen video does not show the bar', !barWin(), barWin() || 'none');
  sh('xdotool key Escape'); await sleep(1500);
  sh('xdotool key ctrl+t'); await sleep(800);
  check('G-13 after leaving fullscreen the bar opens again', !!barWin());
  sh('xdotool key Escape'); await waitShut();

  // ===== G-18 no tabs =====
  for (const t of await sidebarTabs()) { await bridge('tab.close', { id: String(t.id) }); await sleep(500); }
  await sleep(2500);
  check('G-18 with every tab closed the window shows the new-tab state', (await sidebarTabs()).length === 0 && (await webPages()).length === 0);
  await until(() => barWin(), 'the bar after the last tab closed', 4000).catch(() => {});
  if (!barWin()) { sh('xdotool key ctrl+t'); await sleep(800); }
  check('G-18 the bar is open on the new-tab state, focused', !!barWin() && (await field()).focus, JSON.stringify(await field().catch(() => null)));
  shot(`${out}/g20-bar-newtab.png`);
  sh('xdotool key Escape'); await waitShut(); await sleep(400);
  sh('xdotool key ctrl+t'); await waitOpen();
  check('G-18 Ctrl+T opens it again after Esc', true);
  type('http://localhost:8140/tab-page.html?name=FIRST'); sh('xdotool key Return'); await waitShut();
  await until(async () => (await sidebarTabs()).length === 1, 'the first tab', 6000).catch(() => {});
  await sleep(1500);
  check('G-18 Enter on an address creates the first tab', (await tabs()).join() === 'Tab FIRST', (await tabs()).join());
  check('G-18 and the new page has the keyboard', await keyReaches('FIRST'));
} catch (e) {
  console.log('FAIL script error —', e.message, e.stack?.split('\n')[1]);
} finally {
  await stopRimba(h);
  srv.close();
  console.log('log:', h.log);
  const bad = logText(h).split('\n').filter((l) => /panicked|SIGSEGV|crash/i.test(l));
  check('no panic or crash in the log', bad.length === 0, bad.slice(0, 3).join(' | '));
  process.exitCode = 0;
}
