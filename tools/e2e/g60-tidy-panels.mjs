// Tidy panels (run 2026-11-27-tidy-panels): what the user still saw on KDE (Plasma 6, Wayland,
// Rimba through XWayland), checked here on a private X display. The same causes are reproduced on
// a nested headless KWin by tools/e2e/kwin/ (see its README).
//  1 margin colour: pinned, the margins around the page card are the surface colour, light and
//    dark, also after tab switches (CEF puts the theme's #1f1f1f back when a page joins a window)
//  6 sidebar never alone: it is a child window of the shown tab window, inside it (left edge 8 px
//    in, height 16 px less), after tab switches, Settings, the Box, move, resize, maximise and
//    minimise/restore, and never on screen while that window is not
//  4 Settings is laid out in the tab window like a tab: a child of it at the page card
//  5 the dragged tab: real input, a press on a tab and small moves over the sidebar's edge: from
//    the first move the chip is the topmost window, whole, half over the sidebar and half over the
//    page (screenshot attachments/g60-chip-mid-drag.png when E2E_SHOTS is set)
//  2 command bar: opaque, and while 20 characters are typed and deleted no frame shows the page
//    inside the bar, a hole in it, or a part of it below where it ends
//  3 save anything: a non-web link, a picture by http and by data:, text and a file each land in
//    the Box with their kind; only an empty drop is refused
// Usage: node g60-tidy-panels.mjs     (see run.sh; needs `just build`)
import { mkdtempSync, writeFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { spawn, execFileSync } from 'node:child_process';
import { sleep, sh, check, cdp, startRimba, stopRimba, until, serve, bridge, sidebarTabs, mainWin, geometry, hoverEdge, rootStack, named, move, dbRows, makePng, treeOf, TMP, ROOT, DISPLAY } from './lib.mjs';

const PORT = 8176;
const assets = mkdtempSync(join(TMP, 'rimba-g60-assets-'));
makePng(join(assets, 'pic.png'), '200x120', '#9fd8a1', '#2f7d4f');
const page = (title, body = '') => (q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end(`<!doctype html><title>${title}</title><style>body{margin:0;background:#ff00ff;color:#fff;font:20px sans-serif}</style><body>${body}`); };
const srv = serve(PORT, {
  '/a.html': page('Page A', '<h1>A</h1>'),
  '/b.html': page('Page B', '<h1>B</h1>'),
  '/c.html': page('Page C', '<h1>C</h1>'),
  '/pic.png': (q, r) => { r.writeHead(200, { 'content-type': 'image/png' }); r.end(execFileSync('cat', [join(assets, 'pic.png')])); },
});
const url = (p) => `http://localhost:${PORT}/${p}.html`;
const data = mkdtempSync(join(TMP, 'rimba-g60-'));
const LIGHT = [231, 240, 226], DARK = [33, 54, 37];
const pix = (pts) => sh(`python3 -I ${join(ROOT, 'tools/e2e/pix.py')} ${pts.flat().join(' ')}`).split('\n').map((l) => l.split(',').map(Number));
const same = (a, b) => a.every((v, i) => Math.abs(v - b[i]) <= 2);
const parentOf = (id) => treeOf(id);
const sw = (w) => Math.min(320, Math.max(240, Math.floor(w / 5)));
const sideId = () => sh(`xdotool search --name "^Rimba sidebar$" 2>/dev/null || true`).split('\n').filter(Boolean)[0] || '';
const items = () => dbRows(data, 'SELECT id, kind, title, url, text, image, file_name FROM box_items ORDER BY id');
const shots = process.env.E2E_SHOTS;

// The sidebar is a child of the shown tab window, viewable, 8 px in, as tall as it less 16 px.
async function sidebarInside(what, pinned = true) {
  let last = '';
  for (let i = 0; i < 25; i++) {
    const win = mainWin(), g = geometry(win), id = sideId();
    if (id) {
      const p = parentOf(id), s = geometry(id);
      const ok = p.parent === +win && p.viewable && s.x === g.x + 8 && s.y === g.y + 8 && s.h === g.h - 16 && s.w === sw(g.w);
      last = JSON.stringify({ win: +win, parent: p.parent, viewable: p.viewable, g, s, pinned });
      if (ok) return check(`6 ${what}: the sidebar is in the shown tab window, 8 px in, its height less 16`, true);
    }
    await sleep(150);
  }
  check(`6 ${what}: the sidebar is in the shown tab window, 8 px in, its height less 16`, false, last);
}

// The pinned margins: left edge, the gap between sidebar and card, right, top and bottom.
function margins(g) {
  const s = sw(g.w);
  return [[g.x + 3, g.y + g.h / 2], [g.x + 8 + s + 4, g.y + g.h / 2], [g.x + g.w - 4, g.y + g.h / 2], [g.x + g.w / 2, g.y + 4], [g.x + g.w / 2, g.y + g.h - 4]].map(([x, y]) => [Math.round(x), Math.round(y)]);
}

let h;
try {
  h = startRimba({ data, args: [url('a')] });
  await until(async () => (await sidebarTabs()).length === 1, 'the page');
  await bridge('tab.open', { url: url('b') }); await sleep(800);
  await bridge('tab.open', { url: url('c') }); await sleep(1500);
  let win = mainWin();
  sh(`xdotool windowmove ${win} 80 60 windowsize ${win} 1200 760`); await sleep(1000);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);

  // ===== 1: the margin colour, light and dark, after tab switches =====
  for (const [theme, want] of [['light', LIGHT], ['dark', DARK]]) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(1200);
    const tabs = await sidebarTabs();
    for (const t of tabs) {
      await bridge('tab.activate', { id: String(t.id) }); await sleep(900);
      const g = geometry(mainWin());
      const got = pix(margins(g));
      check(`1 ${theme}, tab "${t.title}": every margin around the card is the surface colour`, got.every((p) => same(p, want)), JSON.stringify(got));
    }
  }
  await bridge('settings.set', { key: 'theme', value: 'light' }); await sleep(800);

  // ===== 6: the sidebar stays in its tab window =====
  await sidebarInside('pinned');
  const tabs = await sidebarTabs();
  // Sampling during switches: never a frame where the sidebar is mapped and its window is not.
  const alone = [];
  for (const t of [...tabs, ...tabs]) {
    bridge('tab.activate', { id: String(t.id) });
    for (let k = 0; k < 8; k++) {
      const id = sideId();
      if (id) { const p = parentOf(id); const tw = parentOf(String(p.parent)); if (p.viewable && !tw.viewable) alone.push(t.id); }
      await sleep(15);
    }
    await sleep(300);
  }
  check('6 six tab switches, sampled every 15 ms: the sidebar is never viewable while its tab window is not', alone.length === 0, JSON.stringify(alone));
  await sidebarInside('after tab switches');
  win = mainWin();
  sh(`xdotool windowmove ${win} 200 120`); await sleep(800);
  await sidebarInside('after a move');
  sh(`xdotool windowsize ${win} 1000 640`); await sleep(1000);
  await sidebarInside('after a resize');
  await bridge('window.max'); await sleep(1500);
  await sidebarInside('maximised');
  await bridge('window.max'); await sleep(1500);
  await sidebarInside('restored from maximised');
  win = mainWin();
  sh(`xdotool windowminimize ${win}`); await sleep(1200);
  const sid = sideId();
  check('6 minimised: the sidebar is not on screen', !sid || !parentOf(sid).viewable);
  sh(`xdotool windowactivate ${win} 2>/dev/null || xdotool windowmap ${win}`); await sleep(1500);
  await sidebarInside('after minimise and restore');

  // ===== 4: Settings in the tab window, at the page card =====
  await bridge('settings.open'); await sleep(1500);
  const set = named('Rimba Settings');
  win = mainWin();
  const g = geometry(win), sg = set ? geometry(set) : null;
  const card = { x: g.x + 8 + sw(g.w) + 8, y: g.y + 8, w: g.w - (8 + sw(g.w) + 8) - 8, h: g.h - 16 };
  check('4 Settings is a child of the tab window (not a window of its own)', !!set && parentOf(set).parent === +win, set ? String(parentOf(set).parent) : 'none');
  check('4 pinned: Settings is exactly the page card', !!sg && sg.x === card.x && sg.y === card.y && sg.w === card.w && sg.h === card.h, JSON.stringify({ sg, card }));
  await sidebarInside('with Settings open');
  await bridge('sidebar.pin', { on: '0' }); await sleep(1200);
  const sg2 = named('Rimba Settings') ? geometry(named('Rimba Settings')) : null;
  check('4 unpinned: Settings fills the tab window, edge to edge', !!sg2 && sg2.x === g.x && sg2.y === g.y && sg2.w === g.w && sg2.h === g.h, JSON.stringify({ sg2, g }));
  await hoverEdge(win, 300); await sleep(900);
  await sidebarInside('unpinned, revealed over Settings', false);
  await bridge('settings.close'); await sleep(800);
  check('4 Settings closes', !named('Rimba Settings'));
  // The Box is laid out the same way.
  await bridge('box.show'); await sleep(1500);
  const bx = named('Rimba Box');
  check('4 the Box is a child of the tab window too', !!bx && parentOf(bx).parent === +mainWin());
  await bridge('box.close'); await sleep(800);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1200);

  // ===== 5: the dragged tab, real input =====
  win = mainWin();
  const gw = geometry(win);
  const rows = await cdp('#sidebar', `Array.from(document.querySelectorAll('[data-tab]')).map((el) => { const r = el.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })`);
  // (-0 for a window without a shadow margin, which DevTools does not send as a value)
  const origin = (await cdp('#sidebar', 'window.__origin ?? 0')) || 0;
  const from = { x: Math.round(gw.x + 8 + origin + rows[1][0]), y: Math.round(gw.y + 8 + rows[1][1]) };
  const edge = gw.x + 8 + sw(gw.w);
  move(from.x, from.y); await sleep(300);
  sh('xdotool mousedown 1'); await sleep(150);
  // Small steps: the first ones stay in the sidebar (the chip is there from the start).
  move(from.x + 3, from.y); await sleep(40);
  move(from.x + 7, from.y + 1); await sleep(40);
  move(from.x + 12, from.y + 1); await sleep(300);
  const early = named('Rimba flyer');
  check('5 within the sidebar, a few px into the drag, the chip is already its own window', !!early);
  // On to where the chip (14 px right of the pointer, 240 wide) is half over the sidebar's edge.
  const px = edge - 14 - 120;
  for (let x = from.x + 12; x <= px; x += 6) { move(x, from.y + 1); await sleep(16); }
  move(px, from.y + 1); await sleep(400);
  const fl = named('Rimba flyer');
  const stack = rootStack();
  const fr = fl ? geometry(fl) : null;
  check('5 the chip is the topmost window while held', !!fl && stack.at(-1)?.id === +fl, JSON.stringify(stack.slice(-3)));
  // The chip's own box: a 32-bit flyer holds a shadow margin around it.
  const deep = fl && /Depth: 32/.test(sh(`xwininfo -id ${fl}`));
  const chip = fr && (deep ? { x: fr.x + 56, y: fr.y + 56, w: fr.w - 112, h: fr.h - 112 } : fr);
  check('5 it straddles the sidebar\'s edge (half over the sidebar, half over the page)', !!chip && chip.x < edge - 40 && chip.x + chip.w > edge + 40, JSON.stringify({ chip, edge }));
  if (chip) {
    const y = chip.y + Math.round(chip.h / 2);
    const [l, r] = pix([[edge - 30, y], [edge + 30, y]]);
    const side = pix([[gw.x + 8 + 6, y]])[0];
    check('5 whole: inside the chip both sides of the edge are the chip (not the sidebar, not the page)', same(l, r) && !same(l, side) && !(r[0] > 230 && r[1] < 40 && r[2] > 230), JSON.stringify({ l, r, side }));
  }
  if (shots) sh(`magick import -window root ${shots}/g60-chip-mid-drag.png`);
  sh('xdotool key Escape'); await sleep(100);
  sh('xdotool mouseup 1'); await sleep(800);
  check('5 put back: the chip goes', !named('Rimba flyer'));

  // ===== 2: the command bar while typing =====
  move(gw.x + gw.w - 200, gw.y + 300); sh('xdotool click 1'); await sleep(400);
  sh('xdotool key ctrl+l'); await sleep(1200);
  const bar = named('Rimba command bar');
  check('2 the command bar is a child of the tab window', !!bar && parentOf(bar).parent === +mainWin());
  const bg = bar && geometry(bar);
  const frames = spawn('python3', ['-I', join(ROOT, 'tools/e2e/barframes.py'), String(bg.x), String(bg.y), String(bg.w), String(bg.h), '8'], { env: { ...process.env, DISPLAY }, stdio: ['ignore', 'pipe', 'inherit'] });
  let out = '';
  frames.stdout.on('data', (d) => (out += d));
  await sleep(300);
  sh('xdotool type --delay 70 "page b page c page a"'); await sleep(300);
  for (let i = 0; i < 20; i++) { sh('xdotool key BackSpace'); await sleep(60); }
  await sleep(500);
  frames.kill('SIGINT');
  await new Promise((r) => frames.on('close', r));
  const res = JSON.parse(out.trim().split('\n').at(-1) || '{}');
  check('2 frames were sampled while typing and deleting', res.frames > 40, JSON.stringify({ frames: res.frames, heights: res.heights }));
  check('2 the bar grew and shrank with its rows', (res.heights?.length ?? 0) >= 2, JSON.stringify(res.heights));
  check('2 no frame shows the page inside the bar, a hole in it, or a part of it below its end', res.bad === 0, JSON.stringify(res.why));
  sh('xdotool key Escape'); await sleep(600);

  // ===== 3: save anything =====
  const n0 = items().length;
  await bridge('drop.item', { kind: 'link', data: 'ftp://files.test/notes.txt', title: 'Notes on a server' });
  await until(() => items().length === n0 + 1, 'the ftp link', 6000);
  check('3 a link that is not a web one is saved as a link', items().at(-1)[1] === 'link' && items().at(-1)[3] === 'ftp://files.test/notes.txt', JSON.stringify(items().at(-1)));
  await sleep(500);
  await bridge('drop.item', { kind: 'image', data: `http://localhost:${PORT}/pic.png`, title: 'web picture' });
  await until(() => items().length === n0 + 2, 'the http picture', 8000);
  check('3 a web picture is saved with its bytes', items().at(-1)[1] === 'image' && existsSync(join(data, 'rimba/box', items().at(-1)[5])), JSON.stringify(items().at(-1)));
  await sleep(500);
  const b64 = execFileSync('base64', ['-w0', join(assets, 'pic.png')], { encoding: 'utf8' });
  await bridge('drop.item', { kind: 'link', data: `data:image/png;base64,${b64}`, title: '' });
  await until(() => items().length === n0 + 3, 'the data: picture', 8000);
  check('3 a data: picture (even dragged as an address) is saved as a picture', items().at(-1)[1] === 'image' && existsSync(join(data, 'rimba/box', items().at(-1)[5])), JSON.stringify(items().at(-1)));
  await sleep(500);
  await bridge('drop.item', { kind: 'text', data: 'Moss grows where the light is soft.' });
  await until(() => items().length === n0 + 4, 'the quote', 6000);
  check('3 text is saved as a quote', items().at(-1)[1] === 'quote' && items().at(-1)[4].includes('Moss grows'), JSON.stringify(items().at(-1)));
  await sleep(500);
  // A file from a file manager, by a real XDND drag onto the Save zone.
  const file = join(assets, 'notes.txt'); writeFileSync(file, 'twenty-four bytes here.\n');
  const src = spawn('/usr/bin/python3', [join(ROOT, 'tools/e2e/filesrc.py'), file], { env: { ...process.env, GDK_BACKEND: 'x11', DISPLAY }, stdio: ['ignore', 'pipe', 'inherit'] });
  await sleep(2000);
  const g2 = geometry(mainWin());
  // filesrc.py's window is at the screen's bottom left (as in g25).
  move(130, 878); await sleep(300); sh('xdotool mousedown 1'); await sleep(300);
  const zx = g2.x + g2.w - 8 - 60, zy = g2.y + Math.round(g2.h / 2);
  for (const [x, y] of [[140, 860], [200, 800], [400, 600], [zx - 332, zy], [zx - 132, zy], [zx - 32, zy], [zx, zy]]) { move(x, y); await sleep(120); }
  await sleep(600); sh('xdotool mouseup 1');
  await until(() => items().length === n0 + 5, 'the file', 10000).catch(() => {});
  src.kill();
  check('3 a file dropped from another application is saved as a file', items().at(-1)?.[1] === 'file' && items().at(-1)?.[2] === 'notes.txt', JSON.stringify(items().at(-1)));
  await sleep(500);
  await bridge('drop.item', { kind: 'text', data: '   ' }); await sleep(800);
  check('3 only an empty drop is refused', items().length === n0 + 5);
} catch (e) {
  check('g60 ran to the end', false, String(e?.stack || e));
} finally {
  if (h) await stopRimba(h);
  srv.close();
}
