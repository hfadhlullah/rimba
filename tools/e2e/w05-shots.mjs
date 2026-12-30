// A picture of every state of the interface in light and dark, on Windows (tools/windows/e2e.ps1)
// and on Linux (run.sh), cropped to Rimba's window, to put side by side:
//   E2E_SIZE=1440x900 SHOTS=<dir> tools/e2e/run.sh w05-shots.mjs
// Same window, same tabs, same saves on both. A person looks at the pairs; this script only fails
// when a state cannot be reached.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, existsSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { WIN, sleep, sh, move, cdp, bridge, mainWin, geometry, named, shot, hoverEdge, until, startRimba, stopRimba, sidebarTabs, check, results, ROOT, TMP } from './lib.mjs';

const OUT = process.env.SHOTS || join(ROOT, 'target/e2e-tmp/w05');
mkdirSync(OUT, { recursive: true });
const PORT = 8435;
const SITE = join(ROOT, 'tools/e2e/concept-site');
const server = createServer((req, res) => {
  const f = join(SITE, req.url.split('?')[0].slice(1) || 'blog.html');
  if (req.url.includes('..') || !existsSync(f)) { res.writeHead(404); return res.end(); }
  res.writeHead(200, { 'content-type': f.endsWith('.html') ? 'text/html' : f.endsWith('.jpg') ? 'image/jpeg' : f.endsWith('.webp') ? 'image/webp' : 'application/octet-stream' });
  res.end(readFileSync(f));
}).listen(PORT, '127.0.0.1');
const site = (host, path) => `http://${host}localhost:${PORT}/${path}`;
const doc = (t, host = '') => site(host, `doc.html?t=${encodeURIComponent(t)}`);
const data = mkdtempSync(join(TMP, 'rimba-w05-'));
const h = startRimba({ data, args: [site('', 'blog.html')] });
let win, g;
const picture = (n) => `data:image/jpeg;base64,${readFileSync(join(SITE, `assets/${n}.jpg`)).toString('base64')}`;
const snap = (name, theme) => {
  const png = join(TMP, 'w05.png');
  shot(png);
  execFileSync('magick', [png, '-crop', `${g.w}x${g.h}+${g.x}+${g.y}`, '+repage', join(OUT, `${name}-${theme}.png`)]);
};
const inSidebar = async (sel, n = 0) => { const s = geometry(named('Rimba sidebar')); const r = await cdp('#sidebar', `(() => { const r = document.querySelectorAll(${JSON.stringify(sel)})[${n}].getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`); return { x: s.x + r[0], y: s.y + r[1] }; };
const away = async () => { move(g.x + g.w * 0.6, g.y + g.h * 0.75); await sleep(500); };
const gone = (t) => until(() => !named(t), `${t} gone`, 5000);
const state = async (name, theme, fn) => { try { await fn(); check(`${name}, ${theme}`, true); } catch (e) { check(`${name}, ${theme}`, false, e.message); sh('xdotool mouseup 1 keyup ctrl key Escape'); await sleep(500); } };

try {
  await until(async () => (await sidebarTabs())?.length === 1, 'the first tab', 40000);
  await sleep(2000);
  win = mainWin();
  sh(`xdotool windowmove ${win} 60 20 windowsize ${win} 1280 800`); await sleep(1000);
  g = geometry(win);
  await bridge('sidebar.pin', { on: '1' });
  for (const t of ['General usage: the Views framework', 'cef-rs', 'Tropical rainforest']) { await bridge('tab.open', { url: doc(t) }); await sleep(1200); }
  for (const f of ['Mail', 'Video', 'Code', 'Calendar']) { await bridge('tab.open', { url: doc(f, `${f.toLowerCase()}.`) }); await sleep(1200); await bridge('fav.add'); await sleep(400); }
  for (const s of [{ kind: 'image', data: picture('aquascape'), title: 'Nature aquarium layout' }, { kind: 'link', data: doc('cef-rs'), title: 'cef-rs: Rust bindings for CEF' }, { kind: 'image', data: picture('monstera'), title: 'Monstera leaf' }, { kind: 'text', data: 'Keep it humid, not wet.' }, { kind: 'image', data: picture('hoh-leaves'), title: 'Hoh rainforest, looking up' }]) { await bridge('drop.item', s); await sleep(900); }
  await bridge('box.newcol', { name: 'Terrariums' });
  await bridge('space.new', { name: 'Work' }); await sleep(500);
  const first = await cdp('#sidebar', `+document.querySelectorAll('[data-space]')[0].dataset.space`);
  await bridge('space.go', { id: String(first) }); await sleep(600);
  const ids = (await sidebarTabs()).map((t) => t.id);
  for (const i of [...ids].reverse()) { await bridge('tab.activate', { id: String(i) }); await sleep(900); }
  // A new space opens the command bar.
  sh('xdotool key Escape'); await bridge('toast.hide'); await sleep(3000);

  for (const [theme, palette] of [['light', 'green'], ['dark', 'green'], ['light', 'mono'], ['dark', 'mono']]) {
    const t = palette === 'mono' ? `${theme}-mono` : theme;
    await bridge('settings.set', { key: 'palette', value: palette });
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(1200);
    await away();
    await state('pinned', t, async () => snap('pinned', t));
    await state('command-bar', t, async () => { sh('xdotool key ctrl+t'); await until(() => named('Rimba command bar'), 'the bar', 5000); await sleep(900); snap('command-bar', t); });
    await state('command-bar-typed', t, async () => { sh('xdotool type --delay 30 -- "tropical"'); await sleep(900); snap('command-bar-typed', t); sh('xdotool key Escape'); await gone('Rimba command bar'); });
    await state('settings', t, async () => { await bridge('settings.open'); await until(() => named('Rimba Settings'), 'Settings', 5000); await sleep(900); snap('settings', t); await bridge('settings.close'); await gone('Rimba Settings'); });
    await state('box', t, async () => { await bridge('box.show'); await until(() => named('Rimba Box'), 'the Box', 5000); await sleep(1300); snap('box', t); await bridge('box.close'); await gone('Rimba Box'); });
    if (palette === 'mono') continue;
    await state('page-menu', t, async () => { move(g.x + 700, g.y + 560); await sleep(300); sh('xdotool click 3'); await until(() => named('Rimba menu'), 'the menu', 5000); await sleep(600); snap('page-menu', t); sh('xdotool key Escape'); await gone('Rimba menu'); });
    await state('tab-menu', t, async () => { const p = await inSidebar('.tabs [data-tab]', 1); move(p.x, p.y); await sleep(300); sh('xdotool click 3'); await sleep(600); snap('tab-menu', t); sh('xdotool key Escape'); await sleep(400); });
    await state('favorite-under-the-pointer', t, async () => { const p = await inSidebar('.favs .fav__b', 1); move(p.x, p.y); await sleep(700); snap('favorite', t); });
    await away();
    await state('ctrl-tab', t, async () => { sh('xdotool keydown ctrl key Tab'); await until(() => named('Rimba switcher'), 'the list', 5000); await sleep(700); snap('ctrl-tab', t); if (!WIN) sh('xdotool key Escape'); sh('xdotool keyup ctrl'); await gone('Rimba switcher'); await bridge('tab.activate', { id: String(ids[0]) }); await sleep(900); });
    await state('toast', t, async () => { sh('xdotool key ctrl+d'); await until(() => named('Rimba toast'), 'the toast', 6000); await sleep(1500); snap('toast', t); await bridge('toast.undo'); await sleep(900); await bridge('toast.hide'); await sleep(600); });
    await state('tab-to-the-save-zone', t, async () => {
      const a = await inSidebar('.tabs [data-tab]', 1), b = { x: g.x + g.w - 160, y: g.y + g.h / 2 - 60 };
      move(a.x, a.y); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
      for (let i = 1; i <= 16; i++) { move(a.x + ((b.x - a.x) * i) / 16, a.y + ((b.y - a.y) * i) / 16); await sleep(40); }
      await sleep(700); snap('save-zone', t); sh('xdotool key Escape'); await sleep(300); sh('xdotool mouseup 1'); await sleep(1000);
    });
    await state('sidebar-over-the-page', t, async () => { await bridge('sidebar.pin', { on: '0' }); await away(); await sleep(1200); snap('unpinned', t); await hoverEdge(win, 300); await sleep(900); move(g.x + 150, g.y + 520); await sleep(500); snap('sidebar-over', t); await bridge('sidebar.pin', { on: '1' }); await sleep(900); });
  }
} catch (e) {
  check('script error', false, `${e.message} ${(e.stack || '').split('\n')[1] || ''}`);
} finally {
  sh('xdotool mouseup 1 keyup ctrl');
  await stopRimba(h);
  server.close();
}
process.exit(results.some((r) => !r.ok) ? 1 : 0);
