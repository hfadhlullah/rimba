// The collapsed Shelf's hover peek: its rect lies inside the sidebar's, with the same side inset as
// the address row and the tab rows, sits just above the footer, and fits its content (1 tile, 3+).
// Also: no "Hover to peek" tooltip on the grip. Pairs (prototype left, app right) for light and dark,
// with 1 item and with 3+ items, go to <OUT>/pairs/shelf-peek-<1|3>-<theme>-1280.png.
//   E2E_SIZE=1280x800 OUT=<dir> tools/e2e/run.sh g40-peek.mjs     (needs `just build`)
import { execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, hoverEdge, until, startRimba, stopRimba, check, results, TMP, ROOT } from './lib.mjs';

const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/shots');
const PROTO = join(ROOT, '.preview/konsep/canopy/review');
mkdirSync(join(OUT, 'app'), { recursive: true });
mkdirSync(join(OUT, 'pairs'), { recursive: true });
const SITE_DIR = join(ROOT, 'tools/e2e/concept-site');
const jpg = (n) => `data:image/jpeg;base64,${readFileSync(join(SITE_DIR, `assets/${n}.jpg`)).toString('base64')}`;
const data = mkdtempSync(join(TMP, 'rimba-g40-'));
const h = startRimba({ data });
const pt = async (sel) => cdp('#sidebar', `(() => { const r = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return [r.x + r.width/2, r.y + r.height/2]; })()`);
const rect = (sel) => cdp('#sidebar', `(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return null; const r = e.getBoundingClientRect(); return { l: r.left, t: r.top, r: r.right, b: r.bottom, w: r.width, h: r.height, vw: innerWidth, vh: innerHeight }; })()`);

async function peekCase(label, theme, g, win) {
  move(g.x + g.w / 2, g.y + g.h / 2); await sleep(700);
  await hoverEdge(win, 300); await sleep(600); move(g.x + 150, g.y + 300); await sleep(400);
  const p = await pt('.shelf__handle'); move(g.x + p[0], g.y + p[1]); await sleep(700);
  const s = await rect('.shelf'), a = await rect('.addr'), f = await rect('.side__foot'), hd = await rect('.shelf__handle');
  const cs = await cdp('#sidebar', `getComputedStyle(document.querySelector('.shelf')).position + '|' + document.querySelector('.shelf__handle').title`);
  const tag = `${label} items, ${theme}`;
  check(`peek is absolutely positioned (${tag})`, cs.startsWith('absolute'), cs);
  check(`peek rect inside the sidebar rect (${tag})`, s.l >= 0 && s.t >= 0 && s.r <= s.vw && s.b <= s.vh, JSON.stringify(s));
  check(`peek has the same side inset as the address row (${tag})`, Math.abs(s.l - a.l) <= 1 && Math.abs((s.vw - s.r) - (s.vw - a.r)) <= 1, `peek ${s.l}..${s.r}, addr ${a.l}..${a.r}`);
  check(`peek sits just above the footer (${tag})`, f.t - s.b >= 0 && f.t - s.b <= 16, `gap ${f.t - s.b}`);
  check(`peek height fits the content: head + one tile row (${tag})`, s.h < 170, `h ${s.h}`);
  check(`no tooltip on the grip (${tag})`, !cs.endsWith('|') ? false : true, cs);
  const out = join(OUT, 'app', `shelf-peek-${label}-${theme}-1280.png`);
  sh(`xwd -root -silent | magick xwd:- -crop ${g.w}x${g.h}+${g.x}+${g.y} +repage ${out}`);
  const proto = join(PROTO, `shelf-peek-hover-1280-${theme}.png`);
  if (existsSync(proto)) execFileSync('magick', [proto, out, '-background', '#333', '-gravity', 'north', '+append', join(OUT, 'pairs', `shelf-peek-${label}-${theme}-1280.png`)]);
  move(g.x + g.w / 2, g.y + g.h / 2); await sleep(500);
}

try {
  await until(() => cdp('#sidebar', '1'), 'sidebar', 30000);
  await sleep(2500);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 0 0 windowsize ${win} 1280 800`);
  await sleep(1200);
  const g = geometry(win);
  for (const t of ['General', 'cef-rs', 'Fedora']) { await bridge('tab.open', { url: `data:text/html,<title>${t}</title>${t}` }); await sleep(700); }
  await bridge('shelf.collapse', { on: '1' }); await sleep(500);
  await bridge('drop.item', { kind: 'text', data: 'Australia was once home to Quinkan, a spirit of the rock.' }); await sleep(900);
  await bridge('toast.hide'); await sleep(400);
  for (const theme of ['light', 'dark']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(800);
    await peekCase('1', theme, g, win);
  }
  for (const s of [{ kind: 'image', data: jpg('aquascape'), title: 'Aquarium' }, { kind: 'image', data: jpg('monstera'), title: 'Monstera' }, { kind: 'text', data: 'Keep it humid, not wet.' }]) {
    await bridge('drop.item', s); await sleep(800);
  }
  await bridge('toast.hide'); await sleep(2500);
  for (const theme of ['light', 'dark']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(800);
    await peekCase('3', theme, g, win);
  }
} catch (e) {
  check('g40 ran to the end', false, e.message);
} finally {
  await stopRimba(h);
}
const bad = results.filter((r) => !r.ok);
console.log(bad.length ? `${bad.length} FAILED` : 'ALL PASS');
process.exit(bad.length ? 1 : 0);
