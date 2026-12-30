// Shared helpers for the scripted checks. They drive a running Rimba on an X display with
// xdotool, and read state through Chrome DevTools (Rimba is started with
// --remote-debugging-port=9222). Run inside the rimba-dev toolbox.
// On Windows (tools/windows/e2e.ps1, on GitHub's runner) tools/windows/xdotool.cs answers the
// xdotool, xprop and xwininfo commands.
import { execSync, execFileSync as execFile } from 'node:child_process';

export const WIN = process.platform === 'win32';

export const DISPLAY = process.env.E2E_DISPLAY || ':99';
export const PORT = process.env.CDP_PORT || '9222';
export const sh = (cmd) => (WIN ? winSh(cmd) : execSync(cmd, { env: { ...process.env, DISPLAY }, encoding: 'utf8' }).trim());

/** `sh` on Windows: Git's bash; a plain xdotool, xprop or xwininfo command runs without it (a shell
 * takes a tenth of a second to start). */
function winSh(cmd) {
  const opts = { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] };
  // The X scripts beside this file that the tool answers too, and a screenshot of the desktop.
  cmd = cmd.replace(/^python3 -I \S*?wmclose\.py /, 'xdotool close ').replace(/^python3 -I \S*?menutime\.py /, 'xdotool menutime ');
  cmd = cmd.replace(/^identify /, 'magick identify ').replace(/^xclip -o -selection clipboard\b/, 'xdotool clip');
  if (/^magick import -window root \S+$/.test(cmd)) return execFile('xdotool', ['shot', cmd.split(' ')[4]], opts).trim();
  const m = /^(xdotool|xprop|xwininfo) ([^|&;`$<>\n']*?)( 2>(&1|\/dev\/null))?( \|\| true)?$/.exec(cmd);
  if (m) {
    const args = [...m[2].matchAll(/"((?:\\.|[^"\\])*)"|(\S+)/g)].map((a) => a[1]?.replace(/\\(.)/g, '$1') ?? a[2]);
    try {
      return execFile(m[1], args, opts).trim();
    } catch (e) {
      if (m[5]) return (e.stdout || '').trim();
      throw e;
    }
  }
  // Paths go in with forward slashes: bash takes a backslash for itself.
  const c = cmd.replace(/\b[A-Za-z]:\\[^\s"']*/g, (p) => p.replaceAll('\\', '/'));
  return execSync(c, { ...opts, shell: 'C:\\Program Files\\Git\\bin\\bash.exe' }).trim();
}

/** Give the keyboard to a panel's window. Windows: with a click on an empty part of it at `x`, `y`
 * (it has no focus a program from outside could set). */
export async function focusPanel(id, x, y) {
  if (!WIN) return void sh(`xdotool windowfocus ${id} 2>&1 || true`);
  const g = geometry(id);
  await click(g.x + x, g.y + y);
}

/** Say what a check leaves out on Windows, and why. True there, so `if (skipWin(...)) ...`. */
export function skipWin(name, why) {
  if (WIN) console.log(`SKIP ${name} — ${why}`);
  return WIN;
}
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export async function targets() {
  return (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
}

export async function pageUrl() {
  const t = (await targets()).find((x) => x.type === 'page' && !x.url.startsWith('rimba:'));
  return t?.url;
}

export async function cdp(match, expression) {
  const t = (await targets()).find((x) => x.url.includes(match));
  if (!t) throw new Error(`no target matching ${match}`);
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  return new Promise((resolve, reject) => {
    ws.onopen = () =>
      ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression, returnByValue: true, awaitPromise: true } }));
    ws.onmessage = (m) => {
      const d = JSON.parse(m.data);
      if (d.id === 1) {
        ws.close();
        resolve(d.result?.result?.value);
      }
    };
    ws.onerror = reject;
    setTimeout(() => reject(new Error('cdp timeout')), 8000);
  });
}

/** Main window id: the big window of class "rimba". */
export function windowId() {
  if (WIN) return mainWin(); // the resize edges are windows of their own there
  const ids = sh('xdotool search --name .').split('\n').filter(Boolean);
  for (const id of ids) {
    const m = /Geometry: (\d+)x(\d+)/.exec(sh(`xdotool getwindowgeometry ${id}`));
    if (m && +m[1] > 500 && /IsViewable/.test(sh(`xwininfo -id ${id} 2>&1 || true`))) return id;
  }
  throw new Error('no Rimba window found');
}

export function geometry(wid) {
  const out = sh(`xdotool getwindowgeometry ${wid}`);
  const [, x, y] = /Position: (-?\d+),(-?\d+)/.exec(out);
  const [, w, h] = /Geometry: (\d+)x(\d+)/.exec(out);
  return { x: +x, y: +y, w: +w, h: +h };
}

export const move = (x, y) => sh(`xdotool mousemove ${Math.round(x)} ${Math.round(y)}`);
export const click = async (x, y) => {
  move(x, y);
  await sleep(150);
  sh('xdotool click 1');
};

/** Center of a sidebar button (by aria-label) in screen coordinates. */
export async function sidebarButton(label, wid) {
  const r = await cdp('#sidebar', `(() => { const b = document.querySelector('[aria-label="${label}"]'); const r = b.getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
  const g = geometry(wid);
  const origin = await cdp('#sidebar', 'window.__origin ?? 0');
  // The sidebar window is 8 px inside the tab window (phase 8: the floating panel).
  return { x: g.x + 8 + (origin || 0) + r[0], y: g.y + 8 + r[1] };
}

/** Pointer approach to the left hotspot with a small wiggle (XTEST needs real motion). */
export async function hoverEdge(wid, y = 400) {
  const g = geometry(wid);
  move(g.x + 400, g.y + y);
  await sleep(400);
  for (const dx of [150, 100, 60, 30, 12, 5, 4, 3]) {
    move(g.x + dx, g.y + y + (dx % 3));
    await sleep(40);
  }
}

export const shot = (path) => (WIN ? execFile('xdotool', ['shot', path]) : sh(`magick import -window root ${path}`));
export const results = [];
export function check(name, ok, detail = '') {
  results.push({ name, ok, detail });
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`);
}

/** Execution contexts of a page target (content scripts of extensions show as isolated worlds). */
export async function contexts(match) {
  const t = (await targets()).find((x) => x.type === 'page' && x.url.includes(match));
  if (!t) throw new Error(`no target matching ${match}`);
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  const found = [];
  ws.onmessage = (m) => {
    const d = JSON.parse(m.data);
    if (d.method === 'Runtime.executionContextCreated') found.push(d.params.context);
  };
  await new Promise((r) => (ws.onopen = r));
  ws.send(JSON.stringify({ id: 1, method: 'Runtime.enable' }));
  await sleep(700);
  ws.close();
  return found.map((c) => `${c.name}|${c.origin}`);
}

// ---- starting and stopping Rimba, test pages, and reading the tab list ----
import { spawn } from 'node:child_process';
import { mkdtempSync, openSync, readFileSync, existsSync, mkdirSync, symlinkSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

export const ROOT = join(dirname(fileURLToPath(import.meta.url)), '../..');
export const TMP = process.env.E2E_TMP || tmpdir();

/** Whether this process's cgroup, or one above it, has a memory limit of at most 8 GiB (run.sh's
 * systemd-run scope, E2E_MEM, default 4G). */
export function memoryCapped() {
  // GitHub's Windows machine is thrown away after the run; nowhere else on Windows.
  if (WIN) return process.env.GITHUB_ACTIONS === 'true';
  let path;
  try {
    path = readFileSync('/proc/self/cgroup', 'utf8').split('\n').find((l) => l.startsWith('0::'))?.slice(3);
  } catch {
    return false;
  }
  for (; path !== undefined; path = path === '/' || path === '' ? undefined : dirname(path)) {
    try {
      const v = readFileSync(`/sys/fs/cgroup${path}/memory.max`, 'utf8').trim();
      if (v !== 'max' && +v <= 8 * 2 ** 30) return true;
    } catch {}
  }
  return false;
}

/** Start Rimba from target/bundle on the private display, in its own process group. Refuses outside
 * a memory limit: run the check through run.sh (an uncapped test once took the desktop's apps down
 * with it). */
export function startRimba({ data, args = [], env = {}, extension = false, log, background = false } = {}) {
  if (!memoryCapped()) {
    throw new Error('refusing to start Rimba without a memory limit: run the check through tools/e2e/run.sh (systemd-run scope, E2E_MEM)');
  }
  data ||= mkdtempSync(join(TMP, 'rimba-e2e-'));
  log ||= join(data, 'rimba.log');
  if (extension) {
    mkdirSync(join(data, 'rimba/extensions'), { recursive: true });
    const link = join(data, 'rimba/extensions/bitwarden');
    if (!existsSync(link)) symlinkSync(process.env.BITWARDEN_DIR, link);
  }
  const fd = openSync(log, 'a');
  // The hover Save hint is off by default; the checks of the hint window turn it on (g51 checks it is off).
  const e = { RIMBA_HOVER_HINT: '1', RIMBA_START_URL: 'https://en.wikipedia.org/wiki/Main_Page', ...process.env, ...env, DISPLAY, XDG_DATA_HOME: data, RIMBA_DEBUG: '1' };
  delete e.WAYLAND_DISPLAY;
  if (WIN) {
    const dir = process.env.E2E_APP || join(ROOT, 'target/Rimba-windows-x64');
    const proc = spawn(join(dir, 'rimba.exe'), [`--remote-debugging-port=${PORT}`, ...args], {
      cwd: dir, env: { ...e, RIMBA_DATA_DIR: join(data, 'rimba') }, stdio: ['ignore', fd, fd],
    });
    // In front, as when a person starts it.
    if (!background) spawn('xdotool', ['front', String(proc.pid)], { stdio: 'ignore' });
    return { proc, data, log };
  }
  // Chromium keeps its one-instance socket under TMPDIR, and a socket path must stay short (about
  // 100 bytes): from a deep checkout (a kaizen worktree) its temporary files go to /tmp instead.
  // The profile itself stays in `data`.
  if ((e.TMPDIR || '').length > 48) e.TMPDIR = '/tmp';
  const proc = spawn('./rimba', ['--ozone-platform=x11', `--remote-debugging-port=${PORT}`, ...args], {
    cwd: join(ROOT, process.env.E2E_BUNDLE || 'target/bundle'),
    env: e,
    detached: true,
    stdio: ['ignore', fd, fd],
  });
  return { proc, data, log };
}

/** Stop a Rimba started with startRimba and wait for its group to end. */
export async function stopRimba(h, signal = 'SIGTERM') {
  if (WIN) {
    // No signals: ask its window to close, then end what is left.
    const id = signal === 'SIGTERM' && h.proc.exitCode === null && sh(`xdotool mainof ${h.proc.pid} || true`);
    if (id) sh(`xdotool close ${id} || true`);
    for (let i = 0; id && i < 100 && h.proc.exitCode === null; i++) await sleep(100);
    try { execFile('taskkill', ['/F', '/T', '/PID', String(h.proc.pid)], { stdio: 'ignore' }); } catch {}
    await sleep(300);
    return;
  }
  try { process.kill(-h.proc.pid, signal); } catch {}
  for (let i = 0; i < 100; i++) {
    try { process.kill(h.proc.pid, 0); } catch { return; }
    await sleep(100);
  }
  try { process.kill(-h.proc.pid, 'SIGKILL'); } catch {}
}

export const logText = (h) => (existsSync(h.log) ? readFileSync(h.log, 'utf8') : '');

/** Wait until `fn` returns something truthy, or throw. */
export async function until(fn, what, ms = 15000) {
  const t0 = Date.now();
  for (;;) {
    try { const v = await fn(); if (v) return v; } catch {}
    if (Date.now() - t0 > ms) throw new Error(`timed out waiting for ${what}`);
    await sleep(150);
  }
}

/** Serve tools/e2e (and extra routes) on a port, counting requests per path. */
export function serve(port, extra = {}) {
  const hits = new Map();
  const log = [];
  const server = createServer((req, res) => {
    const path = req.url.split('?')[0];
    hits.set(path, (hits.get(path) || 0) + 1);
    log.push(req.url);
    if (extra[path]) return extra[path](req, res);
    const file = join(ROOT, 'tools/e2e', path === '/' ? 'tab-page.html' : path.slice(1));
    if (!path.includes('..') && existsSync(file)) {
      const type = file.endsWith('.html') ? 'text/html' : file.endsWith('.png') ? 'image/png' : 'application/octet-stream';
      res.writeHead(200, { 'content-type': type });
      res.end(readFileSync(file));
    } else {
      res.writeHead(404);
      res.end('not found');
    }
  });
  server.listen(port, '127.0.0.1');
  return { server, hits, log, close: () => server.close() };
}

/** Page targets that are web pages (no Rimba interface, no extension pages). */
export async function webPages() {
  return (await targets()).filter((t) => t.type === 'page' && /^https?:\/\/(localhost|127\.0\.0\.1)/.test(t.url));
}

/** The sidebar's tab rows as the DOM shows them. */
export async function sidebarTabs() {
  return cdp('#sidebar', `Array.from(document.querySelectorAll('.tabs [data-tab]')).map(e => ({ id: +e.dataset.tab, title: e.querySelector('.tab__t')?.textContent, active: e.classList.contains('is-active'), loaded: !e.classList.contains('is-sleeping'), loading: !!e.querySelector('.tab__spin'), fav: !!e.querySelector('.tab__fav') }))`);
}

/** Rust's view of the list: the last `[tabs] list` line in the log. */
export function rustTabs(h) {
  const lines = logText(h).split('\n').filter((l) => l.startsWith('[tabs] list'));
  const m = /active=(None|Some\((\d+)\)) order=(.*)$/.exec(lines.at(-1) || '');
  return m ? { active: m[2] ? +m[2] : null, order: m[3] ? m[3].split(',').map(Number) : [] } : null;
}

/** Ask Rust for something the way the sidebar does. */
export const bridge = (cmd, params = {}) =>
  cdp('#sidebar', `fetch('rimba://ui/_bridge/${cmd}?' + new URLSearchParams(${JSON.stringify(params)}), {method:'POST'}).then(() => 1)`);

export const titleOf = (wid) => sh(`xprop -id ${wid} _NET_WM_NAME`).replace(/^[^=]*= "?/, '').replace(/"$/, '');

/** document.visibilityState of every web page, keyed by its `name=` query. */
export async function visibility() {
  const out = {};
  for (const t of await webPages()) {
    const name = /name=(\w+)/.exec(t.url)?.[1] || t.url;
    out[name] = await cdp(t.url, 'document.visibilityState').catch(() => 'error');
  }
  return out;
}

// ---- helpers added for the Box checks (g25, g26, shots-box) ----
import { execFileSync } from 'node:child_process';

/** First visible window with this name (an overlay's title, e.g. "Rimba toast"), or ''. */
export const named = (name) => sh(`xdotool search --onlyvisible --name "${name}" 2>/dev/null || true`).split('\n').filter(Boolean)[0] || '';

/** The visible tab window (not one of the overlays). */
export function mainWin() {
  for (const id of sh('xdotool search --onlyvisible --name .').split('\n').filter(Boolean)) {
    if (/^Rimba (command bar|sidebar|drop zone|toast|hint|Box|Settings|flyer)$/.test(sh(`xdotool getwindowname ${id} 2>/dev/null || true`))) continue;
    const m = /Geometry: (\d+)x(\d+)/.exec(sh(`xdotool getwindowgeometry ${id}`));
    if (m && +m[1] > 400 && +m[2] > 300 && /IsViewable/.test(sh(`xwininfo -id ${id} 2>&1 || true`))) return id;
  }
  throw new Error('no Rimba window');
}

/** Rows of `sql` from the database under XDG_DATA_HOME `data` (read only, safe while Rimba runs). */
export function dbRows(data, sql) {
  const code = "import sqlite3,sys,json;c=sqlite3.connect('file:'+sys.argv[1]+'?mode=ro',uri=True);print(json.dumps([list(r) for r in c.execute(sys.argv[2])]))";
  return JSON.parse(execFileSync('python3', ['-I', '-c', code, join(data, 'rimba/rimba.db'), sql], { encoding: 'utf8' }));
}

/** A DevTools session kept open on a view (emulation lasts as long as it does). */
export async function attach(match) {
  const t = (await targets()).find((x) => x.url.includes(match));
  if (!t) throw new Error(`no target matching ${match}`);
  const ws = new globalThis.WebSocket(t.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let n = 0;
  const call = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = ++n;
      const on = (m) => {
        const d = JSON.parse(m.data);
        if (d.id === id) { ws.removeEventListener('message', on); resolve(d.result); }
      };
      ws.addEventListener('message', on);
      ws.send(JSON.stringify({ id, method, params }));
      setTimeout(() => reject(new Error(`cdp timeout: ${method}`)), 8000);
    });
  return {
    call,
    eval: async (expression) => (await call('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true }))?.result?.value,
    emulate: (features) => call('Emulation.setEmulatedMedia', { features }),
    close: () => ws.close(),
  };
}

/** Make a PNG with ImageMagick. */
export function makePng(path, size, from, to) {
  execFileSync('magick', ['-size', size, `gradient:${from}-${to}`, path]);
}

// ---- helpers added for the Box page checks (g27, g28, shots-box) ----
import { writeFileSync, copyFileSync, chmodSync } from 'node:fs';

/** The Box's window (visible only while the Box is open), or ''. */
export const boxWin = () => named('Rimba Box');

/** Screen position of an element of a view: the view's window origin plus its box. */
export async function screenOfEl(s, win, selector, nth = 0, off = 0) {
  const r = await s.eval(`(() => { const r = document.querySelectorAll(${JSON.stringify(selector)})[${nth}].getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; })()`);
  const g = geometry(win);
  return { x: Math.round(g.x + off + r[0] + r[2] / 2), y: Math.round(g.y + off + r[1] + r[3] / 2), w: r[2], h: r[3] };
}

/** A real drag between two screen points, in small steps (XDND needs real motion). */
export async function dragBetween(from, to, steps = 14) {
  move(from.x, from.y); await sleep(200);
  sh('xdotool mousedown 1'); await sleep(150);
  for (let i = 1; i <= 5; i++) { move(from.x + i * 3, from.y + i * 2); await sleep(30); }
  for (let i = 1; i <= steps; i++) { move(from.x + (to.x - from.x) * i / steps, from.y + (to.y - from.y) * i / steps); await sleep(45); }
  // Let the target answer the last position before the button goes up (XDND is a handshake).
  move(to.x + 1, to.y); await sleep(150); move(to.x, to.y); await sleep(700);
  sh('xdotool mouseup 1');
}

/** Insert rows into a running or stopped Rimba's database (python's sqlite3, a write connection). */
export function seedRows(data, rows) {
  const code = "import sqlite3,sys,json;c=sqlite3.connect(sys.argv[1],timeout=20);c.executemany('INSERT INTO box_items (kind,title,url,text,source_host,image,file_name,file_size,collection_id,added_ms) VALUES (?,?,?,?,?,?,?,?,?,?)',[tuple(r) for r in json.load(sys.stdin)]);c.commit()";
  execFileSync('python3', ['-I', '-c', code, join(data, 'rimba/rimba.db')], { input: JSON.stringify(rows), encoding: 'utf8' });
}

/** Run any SQL (statements, no result) on the database. */
export function dbExec(data, sql) {
  const code = "import sqlite3,sys;c=sqlite3.connect(sys.argv[1],timeout=20);c.executescript(sys.argv[2]);c.commit()";
  execFileSync('python3', ['-I', '-c', code, join(data, 'rimba/rimba.db'), sql], { encoding: 'utf8' });
}

/** A fake xdg-open that writes what it was given to `log`; returns the directory to put first in PATH. */
export function fakeXdgOpen(dir, log) {
  mkdirSync(dir, { recursive: true });
  const bin = join(dir, 'xdg-open');
  writeFileSync(bin, `#!/bin/sh\necho "$@" >> ${log}\n`);
  chmodSync(bin, 0o755);
  return dir;
}

/** Copy `from` into the box folder under a stored-looking name and return the name. */
export function storeCopy(data, from, name) {
  const dir = join(data, 'rimba/box');
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  copyFileSync(from, join(dir, name));
  chmodSync(join(dir, name), 0o600);
  return name;
}

/** Where a window is in the window tree (`xparent.py`): its parent, whether it is on screen, and
 *  its parent's children bottom to top. The sidebar, command bar, Settings and the Box are
 *  children of the shown tab window since the tidy-panels run. */
export function treeOf(id) {
  const [a, b = ''] = sh(`python3 -I ${join(ROOT, 'tools/e2e/xparent.py')} ${id}`).split('\n');
  const [parent, viewable] = a.split(' ').map(Number);
  return { parent, viewable: viewable === 1, siblings: b.split(' ').filter(Boolean).map(Number) };
}

/** Top-level windows bottom to top, override-redirect windows included (`stack.py`):
 *  [{ id, x, y, w, h, name }]. _NET_CLIENT_LIST_STACKING leaves the unmanaged panels out. */
export function rootStack() {
  return sh(`python3 -I ${join(ROOT, 'tools/e2e/stack.py')}`).split('\n').filter(Boolean).map((l) => {
    const [id, x, y, w, h, ...n] = l.split(' ');
    return { id: +id, x: +x, y: +y, w: +w, h: +h, name: n.join(' ') };
  });
}

// ---- the window's own actions (phase 10: the window manager's frame does them) ----

/** Quit Rimba the way the title bar's close button does: the window manager's close request. */
export function wmQuit() {
  if (WIN) return void sh(`xdotool close ${mainWin()}`);
  sh(`python3 -I ${join(ROOT, 'tools/e2e/wmclose.py')} ${mainWin()}`);
}

/** Maximise the window, or restore it when it is maximised, through the window manager. */
export function wmToggleMax() {
  if (WIN) return void sh(`xdotool zoom ${mainWin()}`);
  const id = mainWin();
  const on = /MAXIMIZED_HORZ/.test(sh(`xprop -id ${id} _NET_WM_STATE`)) ? 0 : 1;
  sh(`python3 -I -c "
from Xlib import X, display, protocol
d = display.Display(); w = d.create_resource_object('window', ${id})
a = [d.intern_atom('_NET_WM_STATE_MAXIMIZED_VERT'), d.intern_atom('_NET_WM_STATE_MAXIMIZED_HORZ')]
ev = protocol.event.ClientMessage(window=w, client_type=d.intern_atom('_NET_WM_STATE'), data=(32, [${on}, a[0], a[1], 1, 0]))
d.screen().root.send_event(ev, event_mask=X.SubstructureRedirectMask | X.SubstructureNotifyMask); d.flush(); d.sync()"`);
}

// ---- helpers for the favorites checks (g107, g108, g109); the sidebar is pinned ----

/** Screen position inside an element of the pinned sidebar, at the fractions `dx`, `dy` of it. */
export async function inSidebar(selector, dx = 0.5, dy = 0.5) {
  const r = await cdp('#sidebar', `(() => { const e = document.querySelector(${JSON.stringify(selector)}); if (!e) return null; const r = e.getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; })()`);
  if (!r) throw new Error(`no ${selector} in the sidebar`);
  const g = geometry(mainWin());
  return { x: Math.round(g.x + 8 + r[0] + r[2] * dx), y: Math.round(g.y + 8 + r[1] + r[3] * dy) };
}

/** Press at `from` and move through `via`, a rest at each; the button stays down (`drop`). */
export async function carry(from, ...via) {
  move(from.x, from.y); await sleep(150);
  sh('xdotool mousedown 1'); await sleep(120);
  let { x, y } = from;
  for (const p of via) {
    const n = Math.max(1, Math.round(Math.hypot(p.x - x, p.y - y) / 10));
    for (let i = 1; i <= n; i++) { move(x + ((p.x - x) * i) / n, y + ((p.y - y) * i) / n); await sleep(25); }
    ({ x, y } = p);
    await sleep(300);
  }
}
export const drop = async () => { sh('xdotool mouseup 1'); await sleep(900); };

/** The favorites' tiles, in order. */
export const favTiles = () => cdp('#sidebar', `Array.from(document.querySelectorAll('.favs [data-fav]')).map(e => ({ id: +e.dataset.fav, title: e.querySelector('.fav__b').title.split('\\n')[0], active: e.classList.contains('is-active'), closed: e.classList.contains('is-closed'), sound: e.querySelector('.fav__snd') ? (e.querySelector('.fav__snd').classList.contains('is-muted') ? 'muted' : 'on') : 'none' }))`);
