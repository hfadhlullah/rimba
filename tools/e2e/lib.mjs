// Shared helpers for the scripted checks. They drive a running Rimba on an X display with
// xdotool, and read state through Chrome DevTools (Rimba is started with
// --remote-debugging-port=9222). Run inside the rimba-dev toolbox.
import { execSync } from 'node:child_process';

export const DISPLAY = process.env.E2E_DISPLAY || ':99';
export const PORT = process.env.CDP_PORT || '9222';
export const sh = (cmd) => execSync(cmd, { env: { ...process.env, DISPLAY }, encoding: 'utf8' }).trim();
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
  return { x: g.x + (origin || 0) + r[0], y: g.y + r[1] };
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

export const shot = (path) => sh(`xwd -root -silent | magick xwd:- ${path}`);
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

/** Start Rimba from target/bundle on the private display, in its own process group. */
export function startRimba({ data, args = [], env = {}, extension = false, log } = {}) {
  data ||= mkdtempSync(join(TMP, 'rimba-e2e-'));
  log ||= join(data, 'rimba.log');
  if (extension) {
    mkdirSync(join(data, 'rimba/extensions'), { recursive: true });
    const link = join(data, 'rimba/extensions/bitwarden');
    if (!existsSync(link)) symlinkSync(process.env.BITWARDEN_DIR, link);
  }
  const fd = openSync(log, 'a');
  const e = { ...process.env, ...env, DISPLAY, XDG_DATA_HOME: data, RIMBA_DEBUG: '1' };
  delete e.WAYLAND_DISPLAY;
  const proc = spawn('./rimba', ['--ozone-platform=x11', `--remote-debugging-port=${PORT}`, ...args], {
    cwd: join(ROOT, 'target/bundle'),
    env: e,
    detached: true,
    stdio: ['ignore', fd, fd],
  });
  return { proc, data, log };
}

/** Stop a Rimba started with startRimba and wait for its group to end. */
export async function stopRimba(h, signal = 'SIGTERM') {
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
