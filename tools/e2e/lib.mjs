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
    if (m && +m[1] > 500) return id;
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
