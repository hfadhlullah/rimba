// G-01: a screenshot of every state of the Canopy concept in light and dark, taken of the real
// app (target/bundle) on the private display, each paired with the prototype's review image.
// Pairs: prototype on the left, the app on the right, in <OUT>/pairs/<state>-<light|dark>.png.
// Usage (see run.sh; needs `just build`):
//   E2E_SIZE=1280x800 SZ=1280 OUT=<dir> tools/e2e/run.sh g35-concept-shots.mjs
//   E2E_SIZE=1440x900 SZ=1440 OUT=<dir> tools/e2e/run.sh g35-concept-shots.mjs    (the 1440 set)
// The app is cropped to the tab window, so the prototype's own desk and "Canopy" bar differ.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, existsSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, sh, move, click, cdp, bridge, attach, mainWin, geometry, named, hoverEdge, until, startRimba, stopRimba, logText, TMP, ROOT, dbRows } from './lib.mjs';

const SZ = process.env.SZ || '1280';
const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/shots');
const PROTO = join(ROOT, '.preview/konsep/canopy/review');
const SITE_DIR = join(ROOT, 'tools/e2e/concept-site');
const PORT = 8417;
const SITE = `http://127.0.0.1:${PORT}`;
mkdirSync(join(OUT, 'app'), { recursive: true });
mkdirSync(join(OUT, 'pairs'), { recursive: true });

const servers = [1, 2, 3, 4, 5, 6, 7].map((i) => {
  const s = createServer((req, res) => {
    const p = req.url.split('?')[0];
    const f = join(SITE_DIR, p === '/' ? 'blog.html' : p.slice(1));
    if (!p.includes('..') && existsSync(f)) {
      res.writeHead(200, { 'content-type': f.endsWith('.html') ? 'text/html' : f.endsWith('.webp') ? 'image/webp' : f.endsWith('.jpg') ? 'image/jpeg' : 'application/octet-stream' });
      res.end(readFileSync(f));
    } else { res.writeHead(404); res.end('no'); }
  });
  s.listen(PORT, `127.0.0.${i}`);
  return s;
});

const data = mkdtempSync(join(TMP, 'rimba-g35-'));
const h = startRimba({ data, args: [`${SITE}/blog.html`] });
const key = (k) => sh(`xdotool key --clearmodifiers ${k}`);
const jpg = (n) => `data:image/jpeg;base64,${readFileSync(join(SITE_DIR, `assets/${n}.jpg`)).toString('base64')}`;
const made = [];

let win, g;
function cap(name, theme, proto) {
  const out = join(OUT, 'app', `${name}-${theme}-${SZ}.png`);
  g = geometry(win);
  sh(`xwd -root -silent | magick xwd:- -crop ${g.w}x${g.h}+${g.x}+${g.y} +repage ${out}`);
  const p = proto && join(PROTO, `${proto}-${SZ === '1440' ? '1440' : '1280'}-${theme}.png`);
  if (p && existsSync(p)) {
    execFileSync('magick', [p, out, '-background', '#333', '-gravity', 'north', '+append', join(OUT, 'pairs', `${name}-${theme}-${SZ}.png`)]);
  }
  made.push(`${name}-${theme}`);
  console.log('shot', name, theme);
}
const pt = async (sel, view = '#sidebar') => cdp(view, `(() => { const r = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
const hide = async () => { move(g.x + g.w / 2, g.y + g.h / 2); await sleep(900); };
const step = async (name, fn) => { try { await fn(); } catch (e) { console.log(`FAIL state ${name}: ${e.message}`); } };

async function pageEmulate(dark) {
  const t = (await (await fetch(`http://127.0.0.1:${process.env.CDP_PORT || '9222'}/json`)).json()).filter((x) => x.type === 'page' && /^http:\/\/127/.test(x.url));
  const sessions = [];
  for (const x of t) { const s = await attach(x.url); await s.emulate([{ name: 'prefers-color-scheme', value: dark ? 'dark' : 'light' }]); sessions.push(s); }
  return sessions;
}

async function settingsSection(name) {
  await cdp('#settings', `(() => { const b = Array.from(document.querySelectorAll('.set__nl')).find((e) => e.textContent.trim().toLowerCase().startsWith(${JSON.stringify(name)})); b && b.click(); return !!b; })()`);
  await sleep(400);
}

try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  win = mainWin();
  sh(`xdotool windowmove ${win} 0 0 windowsize ${win} ${SZ} ${SZ === '1440' ? 900 : 800}`);
  await sleep(1200);
  // ---- seed: tabs, favorites, Box
  const tabsToOpen = ['General usage: the Views framework', 'cef-rs', 'lofi forest rain, 3 hours', 'Tropical rainforest', 'Fedora Kinoite'];
  for (const t of tabsToOpen) { await bridge('tab.open', { url: `${SITE}/doc.html?t=${encodeURIComponent(t)}` }); await sleep(900); }
  const favs = ['Mail', 'Video', 'Code', 'Calendar', 'Radio', 'Encyclopedia'];
  for (const [i, f] of favs.entries()) { await bridge('tab.open', { url: `http://127.0.0.${i + 2}:${PORT}/doc.html?t=${f}` }); await sleep(800); await bridge('fav.add'); await sleep(300); }
  const saves = [
    { kind: 'image', data: jpg('aquascape'), title: 'Nature aquarium layout' },
    { kind: 'link', data: `${SITE}/doc.html?t=cef-rs`, title: 'cef-rs: Rust bindings for CEF' },
    { kind: 'image', data: jpg('monstera'), title: 'Monstera leaf' },
    { kind: 'image', data: jpg('summer-leaves'), title: 'Summer forest leaves' },
    { kind: 'text', data: 'Keep it humid, not wet.' },
    { kind: 'image', data: jpg('wood-sorrel'), title: 'Wood sorrel after rain' },
    { kind: 'image', data: jpg('hoh-leaves'), title: 'Hoh rainforest, looking up' },
  ];
  for (const s of saves) { await bridge('drop.item', s); await sleep(700); }
  await bridge('box.newcol', { name: 'Terrariums' }); await sleep(300);
  const ids = await cdp('#sidebar', `Array.from(document.querySelectorAll('.tabs [data-tab]')).map(e => +e.dataset.tab)`);
  await bridge('tab.activate', { id: String(ids[0]) }); await sleep(1500);
  await bridge('toast.hide'); await sleep(400);
  g = geometry(win);

  for (const theme of ['light', 'dark']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(800);
    const ses = await pageEmulate(theme === 'dark');
    await hide();
    await step('browse', async () => cap('browse', theme, 'browse'));
    await step('browse-open', async () => {
      await hoverEdge(win, 300); await sleep(700); move(g.x + 150, g.y + 300); await sleep(500);
      cap('browse-open', theme, 'browse-open');
    });
    await hoverEdge(win, 300); await sleep(700); move(g.x + 150, g.y + 300); await sleep(400);
    const tr = await pt('.tabs [data-tab]:nth-child(2)');
    await step('tab-hover', async () => { move(g.x + tr[0], g.y + tr[1]); await sleep(400); cap('tab-hover', theme, 'browse-open'); });
    await step('footer-gear', async () => { const p = await pt('[aria-label="Settings"]'); move(g.x + p[0], g.y + p[1]); await sleep(500); cap('footer-gear', theme, 'state-footer-gear'); });
    await step('fav-hover', async () => { const p = await pt('.fav__b'); move(g.x + p[0], g.y + p[1]); await sleep(400); cap('fav-hover', theme, 'fav-hover-x'); });
    // ---- tab reorder, mid-drag, then out over the page
    await step('tab-drag', async () => {
      move(g.x + tr[0], g.y + tr[1]); await sleep(200); sh('xdotool mousedown 1'); await sleep(120);
      for (let i = 1; i <= 8; i++) { move(g.x + tr[0] + 4, g.y + tr[1] + i * 12); await sleep(40); }
      await sleep(400); cap('tab-reorder-drag', theme, 'state-tab-reorder-drag');
      for (let i = 1; i <= 12; i++) { move(g.x + tr[0] + i * 45, g.y + tr[1] + 96 + i * 8); await sleep(40); }
      move(g.x + g.w - 69, g.y + g.h / 2); await sleep(150); move(g.x + g.w - 68, g.y + g.h / 2); await sleep(700);
      cap('tab-out', theme, 'state-tab-out-save');
      sh('xdotool key Escape'); await sleep(300); sh('xdotool mouseup 1'); await sleep(900);
    });
    // ---- the Shelf collapsed and its peek
    await step('shelf', async () => {
      await bridge('shelf.collapse', { on: '1' }); await sleep(600);
      await hoverEdge(win, 300); await sleep(600); move(g.x + 150, g.y + 300); await sleep(500);
      cap('shelf-collapsed', theme, 'shelf-collapsed-minimal');
      const p = await pt('.shelf__handle'); move(g.x + p[0], g.y + p[1]); await sleep(600);
      cap('shelf-peek', theme, 'shelf-peek-hover');
      await bridge('shelf.collapse', { on: '0' }); await sleep(500);
    });
    // ---- pinned
    await step('pinned', async () => {
      await bridge('sidebar.pin', { on: '1' }); await sleep(1200); move(g.x + 900, g.y + 400); await sleep(400);
      cap('pinned', theme, 'state-pinned');
      await bridge('sidebar.pin', { on: '0' }); await sleep(500); await hide();
    });
    // ---- the Save hint, drag near and over the zone
    const img = await cdp('blog.html', `(() => { const r = document.querySelector('.post__hero img').getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
    await step('hint', async () => {
      move(g.x + img[0], g.y + img[1]); await sleep(150); move(g.x + img[0] + 10, g.y + img[1] + 5); await sleep(900);
      cap('hint', theme, 'state-hint');
    });
    await step('drag-zone', async () => {
      sh('xdotool mousedown 1'); await sleep(150);
      for (let i = 1; i <= 6; i++) { move(g.x + img[0] + i * 4, g.y + img[1] + i * 3); await sleep(40); }
      for (let i = 1; i <= 14; i++) { move(g.x + img[0] + (g.w - 140 - img[0]) * i / 14, g.y + img[1] + (g.h / 2 - img[1]) * i / 14); await sleep(50); }
      await sleep(600); cap('drag-near', theme, 'throw-live-drag');
      move(g.x + g.w - 68, g.y + g.h / 2); await sleep(150); move(g.x + g.w - 69, g.y + g.h / 2); await sleep(700);
      cap('drag-over', theme, 'throw-live-drag');
      sh('xdotool key Escape'); await sleep(200); sh('xdotool mouseup 1'); await sleep(1200);
      await bridge('drop.hide'); await sleep(300);
    });
    // ---- a save: throw in flight, landed with the toast
    await step('throw', async () => {
      await bridge('shelf.collapse', { on: '1' }); await sleep(500);
      await bridge('drop.item', { kind: 'image', data: jpg('fern-frond'), title: 'Fern frond' });
      await sleep(450); cap('throw-mid-flight', theme, 'throw-mid-flight');
      await sleep(1100); cap('throw-landed-toast', theme, 'state-shelf-collapsed-landed');
      await bridge('shelf.collapse', { on: '0' }); await sleep(2500);
      await bridge('toast.hide'); await sleep(300); await hide();
    });
    // ---- command bar
    await step('command', async () => {
      await click(g.x + 700, g.y + 300); await sleep(300);
      await bridge('cmd.open', { mode: 'new' }); await sleep(900); cap('command-empty', theme, 'command');
      sh('xdotool type --delay 60 moss'); await sleep(900); cap('command-typed', theme, 'state-command-typed');
      key('Escape'); await sleep(500);
    });
    // ---- Box
    await step('box', async () => {
      await bridge('box.show'); await sleep(1500); move(g.x + 700, g.y + g.h - 80); await sleep(300); cap('box', theme, 'box');
      const bw = named('Rimba Box'); const bg = bw ? geometry(bw) : g;
      const c = await cdp('#box', `(() => { const c = document.querySelector('.board [data-id], .board .card'); if (!c) return null; const r = c.getBoundingClientRect(); return [r.x + r.width/2, r.y + 30]; })()`);
      move(bg.x + c[0], bg.y + c[1]); await sleep(500); cap('box-card-hover', theme, 'box-card-hover-x');
      // a card mid-drag over a collection, then over the sidebar's tab list
      const col = await cdp('#box', `(() => { const c = Array.from(document.querySelectorAll('[data-cat]')).find(e => /Terrariums/.test(e.textContent)); const r = c.getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
      move(bg.x + c[0], bg.y + c[1]); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
      for (let i = 1; i <= 10; i++) { move(bg.x + c[0] + (col[0] - c[0]) * i / 10, bg.y + c[1] + (col[1] - c[1]) * i / 10); await sleep(45); }
      await sleep(500); cap('box-card-over-collection', theme, 'state-card-to-collection');
      for (let i = 1; i <= 10; i++) { move(bg.x + col[0] - (col[0] + bg.x - g.x - 20) * i / 10, bg.y + col[1] + 150 * i / 10); await sleep(45); }
      await sleep(1000); cap('box-card-over-sidebar', theme, 'state-card-to-tab');
      sh('xdotool key Escape'); await sleep(300); sh('xdotool mouseup 1'); await sleep(600);
      key('Escape'); await sleep(700);
    });
    // ---- Settings, section by section
    await step('settings', async () => {
      await bridge('settings.open'); await sleep(1500); move(g.x + g.w / 2, g.y + g.h - 40); await sleep(300);
      for (const [name, label, proto] of [['appearance', 'appearance', 'settings-appearance'], ['adblock', 'ad block', 'settings-adblock'], ['search', 'search', 'settings-search-box'], ['privacy', 'privacy', 'settings-privacy']]) {
        await settingsSection(label); await sleep(300); cap(`settings-${name}`, theme, proto);
      }
      await settingsSection('privacy'); await cdp('#settings', `document.querySelector('[data-clear]').click()`); await sleep(400);
      cap('settings-confirm', theme, 'state-settings-confirm');
      key('Escape'); await sleep(300); key('Escape'); await sleep(700);
    });
    ses.forEach((s) => s.close());
  }
  console.log(`captured ${made.length} states: ${made.join(' ')}`);
} catch (e) {
  console.error('ERR', e);
} finally {
  await stopRimba(h);
  servers.forEach((s) => s.close());
  console.log('log tail:\n' + logText(h).split('\n').slice(-8).join('\n'));
  execFileSync('find', [data, '-mindepth', '0', '-delete']);
}
