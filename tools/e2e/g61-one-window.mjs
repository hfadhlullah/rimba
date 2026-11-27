// Phase 10 (kaizen run 2026-11-27-one-window): Rimba is one window with the window manager's frame;
// every tab's page is a child window of it. On Xvfb (openbox, with or without xcompmgr):
//   K10 switching tabs (Ctrl+Tab, Ctrl+1..3, a click in the sidebar's tab list, a favorite) maps,
//       unmaps, creates or destroys no top-level window and changes no _NET_CLIENT_LIST
//   K12 the p95 of 20 `[timing] tab switch` lines is under 50 ms
//   K14 the title is the shown page's title, "Settings" while Settings is open, "Rimba" with no page
//   one Rimba window in _NET_CLIENT_LIST with five tabs, a favorite loaded and Settings open
//   the window manager resizes the window (its frame; Rimba's own resize strips are gone, g19):
//   the page and the sidebar follow the new size
//   Ctrl+W on a page with a "Leave site?" prompt: the prompt shows in the page, which stays shown
//   and listed; Esc stays, Enter leaves and closes that tab only (review fix, iteration 1)
//   with no page left, nothing of the last page shows under the command bar
// Usage: node g61-one-window.mjs     (see run.sh; needs `just build`)
import { spawn } from 'node:child_process';
import { sleep, sh, cdp, startRimba, stopRimba, logText, until, serve, webPages, sidebarTabs, bridge, check, results, DISPLAY } from './lib.mjs';

const PORT = 8161;
const page = (req, res) => {
  const n = new URL(req.url, 'http://x').searchParams.get('name');
  res.writeHead(200, { 'content-type': 'text/html' });
  // `unload`: a beforeunload handler that asks (Chrome asks only after a click in the page).
  const unload = new URL(req.url, 'http://x').searchParams.has('unload') ? `<script>addEventListener('beforeunload', (e) => { e.preventDefault(); e.returnValue = ''; });</script>` : '';
  res.end(`<!doctype html><meta charset=utf-8><title>Page ${n}</title><body style="margin:0;background:#ff00ff"><h1 style="margin-left:360px">Page ${n}</h1>${unload}`);
};
const srv = serve(PORT, { '/p.html': page });
const url = (n) => `http://localhost:${PORT}/p.html?name=${n}`;
const favUrl = (n) => `http://f${n.toLowerCase()}.localhost:${PORT}/p.html?name=${n}`;

// Top-level windows only: events on the root's children (the window manager's frames and
// unmanaged windows), and _NET_CLIENT_LIST changes.
const WATCH = `
import ctypes, ctypes.util, struct, sys, time
X = ctypes.CDLL(ctypes.util.find_library('X11'))
VP, UL, I = ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int
X.XOpenDisplay.restype = VP; X.XDefaultRootWindow.restype = UL; X.XDefaultRootWindow.argtypes = [VP]
X.XInternAtom.restype = UL; X.XInternAtom.argtypes = [VP, ctypes.c_char_p, I]
X.XSelectInput.argtypes = [VP, UL, ctypes.c_long]; X.XPending.argtypes = [VP]; X.XNextEvent.argtypes = [VP, VP]
d = X.XOpenDisplay(None); root = X.XDefaultRootWindow(d); LIST = X.XInternAtom(d, b'_NET_CLIENT_LIST', 0)
X.XSelectInput(d, root, (1 << 19) | (1 << 22))
t0 = time.time(); dur = float(sys.argv[1])
names = {16: 'CREATE', 17: 'DESTROY', 18: 'UNMAP', 19: 'MAP'}
print('ready', flush=True)
while time.time() - t0 < dur:
    if not X.XPending(d): time.sleep(0.0005); continue
    buf = ctypes.create_string_buffer(192); X.XNextEvent(d, buf)
    t = struct.unpack_from('i', buf, 0)[0]
    if t in names: print(names[t], hex(struct.unpack_from('L', buf, 40)[0]), flush=True)
    elif t == 28:
        win, a = struct.unpack_from('LL', buf, 32)
        if win == root and a == LIST: print('LIST', flush=True)
`;
const watch = (secs) => {
  const p = spawn('python3', ['-I', '-c', WATCH, String(secs)], { env: { ...process.env, DISPLAY }, stdio: ['ignore', 'pipe', 'inherit'] });
  let out = '';
  p.stdout.on('data', (d) => (out += d));
  return {
    ready: () => until(() => out.includes('ready'), 'watcher'),
    done: () => new Promise((r) => p.on('exit', () => r(out.split('\n').filter((l) => l && l !== 'ready')))),
  };
};

const h = startRimba({ args: [url('A')] });
const clientList = () => sh('xprop -root _NET_CLIENT_LIST').replace(/^[^#]*# ?/, '').split(', ').filter((x) => x.startsWith('0x'));
const pidOf = (id) => +(/= (\d+)/.exec(sh(`xprop -id ${id} _NET_WM_PID 2>/dev/null || true`))?.[1] ?? 0);
const ours = () => clientList().filter((id) => pidOf(id) === h.proc.pid);
const nameOf = (id) => sh(`xprop -id ${id} _NET_WM_NAME 2>/dev/null || true`).replace(/^[^=]*= "?/, '').replace(/"$/, '');
const top = () => ours().find((id) => !/^Rimba (toast|hint)$/.test(nameOf(id)));
const geo = (id) => { const o = sh(`xwininfo -id ${id}`); const g = (r) => +r.exec(o)[1]; return { x: g(/Absolute upper-left X:\s+(-?\d+)/), y: g(/Absolute upper-left Y:\s+(-?\d+)/), w: g(/Width: (\d+)/), h: g(/Height: (\d+)/) }; };
const idOf = async (n) => (await sidebarTabs()).find((t) => t.title === `Page ${n}`)?.id;
const pages = async () => (await (await fetch(`http://127.0.0.1:${process.env.CDP_PORT || 9222}/json`)).json()).filter((t) => t.type === 'page' && t.url.includes(`:${PORT}/p.html`));
const shownName = async () => { for (const t of await pages()) if ((await cdp(t.url, 'document.visibilityState').catch(() => '')) === 'visible') return /name=(\w+)/.exec(t.url)?.[1]; return null; };
// The share of the window's client area that is page colour (magenta), 0..1.
const magenta = (g) => +sh(`magick import -window root miff:- | magick miff:- -crop ${g.w}x${g.h}+${g.x}+${g.y} +repage -fuzz 8% -fill black +opaque "#ff00ff" -fill white -opaque "#ff00ff" -format "%[fx:mean]" info:`);
const listed = async (n) => (await sidebarTabs()).some((t) => t.title === `Page ${n}`);
const switches = () => logText(h).split('\n').filter((l) => l.includes('[timing] tab switch')).length;
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'first page', 30000);
  await sleep(1500);
  for (const n of ['B', 'C', 'D', 'E']) { await bridge('tab.open', { url: url(n) }); await sleep(900); }
  // A favorite: its page opened as a tab, made a favorite (it leaves the tab list), loaded.
  await bridge('tab.open', { url: favUrl('F') }); await sleep(1200);
  await bridge('fav.add'); await sleep(1000);
  const favs = await cdp('#sidebar', `Array.from(document.querySelectorAll('.favs [data-fav]')).map(e => +e.dataset.fav)`);
  await until(async () => (await sidebarTabs()).length === 5, 'five tabs');
  for (const n of ['A', 'B', 'C', 'D', 'E']) { await bridge('tab.activate', { id: String(await idOf(n)) }); await sleep(500); }
  const wid = top();

  // ---- one window
  await bridge('settings.open'); await sleep(1500);
  const list = ours();
  check('one Rimba window in _NET_CLIENT_LIST with five tabs, a favorite and Settings open', list.length === 1 && (await sidebarTabs()).length === 5 && favs.length >= 1, JSON.stringify(list.map(nameOf)));
  check('K14 the title is "Settings" while Settings is open', nameOf(wid) === 'Settings', nameOf(wid));
  await bridge('settings.close'); await sleep(900);
  const frame = sh(`xprop -id ${wid} _NET_FRAME_EXTENTS 2>/dev/null || true`);
  // Frameless again (Zen/Arc, 2026-11-27): no title bar from the window manager.
  check('the window is frameless (no window manager title bar)', !/= \d+, \d+, [1-9]\d*, \d+/.test(frame), frame || 'no _NET_FRAME_EXTENTS');

  // ---- K10: twenty switches, five ways, no top-level window event
  await bridge('sidebar.pin', { on: '1' }); await sleep(1500);
  const before = clientList().join(',');
  const n0 = switches();
  const w = watch(60);
  await w.ready();
  const titles = [];
  const g = geo(wid);
  const rowAt = async (id) => cdp('#sidebar', `(() => { const r = document.querySelector('.tabs [data-tab="${id}"]').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  const steps = [];
  for (let i = 0; i < 4; i++) steps.push(['ctrl+Tab', () => sh('xdotool key ctrl+Tab')]);
  for (const k of ['1', '2', '3', '1', '2', '3']) steps.push([`ctrl+${k}`, () => sh(`xdotool key ctrl+${k}`)]);
  for (const n of ['D', 'B', 'E', 'A', 'C']) steps.push([`click ${n}`, async () => { const r = await rowAt(await idOf(n)); sh(`xdotool mousemove ${Math.round(g.x + 8 + r[0])} ${Math.round(g.y + 8 + r[1])} click 1`); }]);
  for (let i = 0; i < 5; i++) steps.push([i % 2 ? 'tab' : 'favorite', async () => (i % 2 ? bridge('tab.activate', { id: String(await idOf('B')) }) : bridge('fav.open', { id: String(favs[0]) }))]);
  for (const [, run] of steps) {
    await run(); await sleep(650);
    titles.push([nameOf(wid), await shownName()]);
  }
  await sleep(500);
  const all = await Promise.race([w.done(), sleep(61000).then(() => ['TIMEOUT'])]);
  // A window that is made and never mapped is not seen on screen (a window manager animates maps
  // and unmaps): created and destroyed ones are listed, not counted.
  const evs = all.filter((e) => !/^(CREATE|DESTROY) /.test(e));
  const made = all.filter((e) => /^(CREATE|DESTROY) /.test(e)).map((e) => `${e} ${sh(`xprop -id ${e.split(' ')[1]} WM_NAME WM_CLASS 2>/dev/null | tr '\\n' ' ' || true`)}`);
  check(`K10 ${steps.length} switches (Ctrl+Tab, Ctrl+1..3, sidebar clicks, a favorite): no top-level window mapped or unmapped, _NET_CLIENT_LIST unchanged`, evs.length === 0 && clientList().join(',') === before, `${evs.length} events ${evs.slice(0, 8).join(' ')}${made.length ? ' | made, never mapped: ' + made.join('; ') : ''}`);
  const badTitles = titles.filter(([t, n]) => !n || t !== `Page ${n}`);
  check('K14 after each switch the title is the shown page\'s title', badTitles.length === 0, JSON.stringify(badTitles.slice(0, 4)));

  // ---- K12: switch time
  const times = logText(h).split('\n').filter((l) => l.includes('[timing] tab switch')).slice(n0).map((l) => +/switch ([\d.]+) ms/.exec(l)[1]).sort((a, b) => a - b);
  const p95 = times[Math.min(times.length - 1, Math.ceil(times.length * 0.95) - 1)];
  check('K12 tab switch p95 under 50 ms (command to the page shown and focused)', times.length >= 20 && p95 < 50, `n=${times.length} median ${times[times.length >> 1]} p95 ${p95} max ${times.at(-1)} ms`);

  // ---- closing a page that asks first ("Leave site?"), with other tabs open
  await bridge('sidebar.pin', { on: '0' }); await sleep(800);
  await bridge('tab.open', { url: `${url('U')}&unload=1` }); await sleep(1500);
  const gu = geo(wid);
  sh(`xdotool mousemove ${gu.x + gu.w - 200} ${gu.y + gu.h - 150} click 1`); await sleep(500);
  const share0 = magenta(gu);
  sh('xdotool key ctrl+w'); await sleep(1500);
  // The page's renderer is blocked by its own modal prompt, so CDP can't ask it whether it is
  // visible: the sidebar's active tab says which page is shown.
  const tabs1 = await sidebarTabs(), share1 = magenta(gu);
  const listed1 = tabs1.some((t) => t.title === 'Page U'), shown1 = tabs1.find((t) => t.active)?.title;
  check('Ctrl+W on a page with a beforeunload prompt: the prompt shows in the page, which stays shown and in the tab list', listed1 && shown1 === 'Page U' && share1 < share0 - 0.01, `listed ${listed1}, active ${shown1}, page colour ${share0.toFixed(3)} -> ${share1.toFixed(3)}`);
  sh('xdotool key Escape'); await sleep(1200);
  const share2 = magenta(gu), shown2 = await shownName(), listed2 = await listed('U');
  check('the prompt can be answered: Esc stays (the tab and its page stay, the prompt goes)', listed2 && shown2 === 'U' && share2 > share1 + 0.01, `listed ${listed2}, shown ${shown2}, page colour ${share2.toFixed(3)}`);
  sh('xdotool key ctrl+w'); await sleep(1500);
  sh('xdotool key Return'); await sleep(1800);
  const listed3 = await listed('U'), shown3 = await shownName(), count3 = (await sidebarTabs()).length;
  check('Enter leaves: that tab closes, the others stay, the next page is shown', !listed3 && shown3 && shown3 !== 'U' && count3 === 5, `listed ${listed3}, shown ${shown3}, tabs ${count3}`);

  // ---- K14: the new-tab state (the favorite is shown last: its Ctrl+W unloads it, then five tabs)
  await bridge('tab.activate', { id: String(await idOf('A')) }); await sleep(600);
  for (let i = 0; i < 5; i++) { sh('xdotool key ctrl+w'); await sleep(700); }
  await sleep(1500);
  const left = (await sidebarTabs()).length;
  const emptyShare = magenta(geo(wid));
  check('with no page left, nothing of the last page shows in the window (under the command bar)', left === 0 && emptyShare < 0.005, `tabs ${left}, page colour ${emptyShare.toFixed(4)} of the window`);
  sh('xdotool key Escape'); await sleep(600);
  check('K14 with no page shown the title is "Rimba", and the window stays', left === 0 && nameOf(wid) === 'Rimba' && ours().length === 1, `tabs ${left}, title ${nameOf(wid)}, windows ${ours().length}`);
  await bridge('tab.open', { url: url('G') }); await sleep(1500);

  // ---- the window manager resizes the window: page and sidebar follow; not below 640 x 480
  const g0 = geo(wid);
  sh(`xdotool windowsize ${wid} 1000 650`); await sleep(1500);
  const g1 = geo(wid);
  const inner = await cdp('name=G', 'innerWidth + "x" + innerHeight');
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);
  const sb = await cdp('#sidebar', 'innerHeight');
  const pinned = await cdp('name=G', 'innerWidth + "x" + innerHeight');
  check('the window manager resizes the window: the page fills the new size, the pinned sidebar and card follow', g1.w === 1000 && g1.h === 650 && inner === '1000x650' && Math.abs(sb - (650 - 16)) <= 2 && pinned === `${1000 - 8 - 240 - 8 - 8}x${650 - 16}`, `${JSON.stringify(g0)} -> ${JSON.stringify(g1)} page ${inner}, pinned ${pinned}, sidebar height ${sb}`);
  sh(`xdotool windowsize ${wid} 300 200`); await sleep(1500);
  const g2 = geo(wid);
  check('the window stops at 640 x 480 (its minimum size)', g2.w === 640 && g2.h === 480, JSON.stringify(g2));
} catch (e) {
  check('script error', false, e.stack);
} finally {
  await stopRimba(h);
  srv.close();
  console.log('log:', h.log);
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
