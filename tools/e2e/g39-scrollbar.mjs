// Web page scrollbars (plan addition): Chromium's overlay scrollbar, thin and track-less, shown on
// scroll or hover and gone when idle; sites are not styled. Takes a long page (the concept's article)
// idle, while scrolling and after it faded, crops the right edge, and checks that the bar shows while
// scrolling and that the picture is the idle one again afterwards. Writes the crops to $OUT (default target/e2e-tmp/g39).
import { mkdtempSync, mkdirSync } from 'node:fs';
import { createServer } from 'node:http';
import { readFileSync, existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { sleep, sh, check, startRimba, stopRimba, until, webPages, sidebarTabs, mainWin, geometry, move, TMP, ROOT } from './lib.mjs';
const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/g39');
mkdirSync(OUT, { recursive: true });
const dir = join(ROOT, 'tools/e2e/concept-site');
const srv = createServer((req, res) => { const p = req.url.split('?')[0]; const f = join(dir, p === '/' ? 'blog.html' : p.slice(1)); if (!p.includes('..') && existsSync(f)) { res.writeHead(200, { 'content-type': f.endsWith('.html') ? 'text/html' : 'image/webp' }); res.end(readFileSync(f)); } else { res.writeHead(404); res.end(); } });
srv.listen(8139, '127.0.0.1');
const data = mkdtempSync(join(TMP, 'rimba-g39-'));
const h = startRimba({ data, args: ['http://127.0.0.1:8139/blog.html'] });
const crop = (name) => { const g = geometry(mainWin()); const out = join(OUT, `${name}.png`); sh(`xwd -root -silent | magick xwd:- -crop 40x${g.h}+${g.x + g.w - 40}+${g.y} +repage ${out}`); return out; };
// the share of pixels in the strip that differ from the page's own background (the bar and its track)
const marks = (png) => +execFileSync('magick', [png, '-crop', '16x600+24+100', '+repage', '-format', '%[fx:standard_deviation]', 'info:'], { encoding: 'utf8' });
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  await sleep(2500);
  const g = geometry(mainWin());
  move(g.x + g.w / 2, g.y + g.h / 2); await sleep(4000);
  const idle = marks(crop('idle'));
  sh('xdotool click 5'); sh('xdotool click 5'); await sleep(250);
  const scrolling = marks(crop('scrolling'));
  await sleep(4500);
  const after = marks(crop('faded'));
  console.log(`   strip variation: idle ${idle.toFixed(4)}, scrolling ${scrolling.toFixed(4)}, after ${after.toFixed(4)}`);
  // The strip holds some of the page itself, so idle is the baseline: the bar is what is added to it.
  check('it shows while scrolling (a thin bar appears over the page)', scrolling > idle + 0.05, `${scrolling} vs ${idle}`);
  check('and it fades back to the idle picture when scrolling stops (no permanent bar or track)', Math.abs(after - idle) < 0.002, `${after} vs ${idle}`);
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
