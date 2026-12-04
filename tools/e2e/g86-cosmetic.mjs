// G-02 (run 2026-12-03-feel-faster, lever 1): Hide ad boxes. A local page with elements a filter
// list hides (a generic class rule, a site rule, and one added after load) has them hidden while
// its real content shows. With Settings > Ad blocking > Hide ad boxes off, or the site on the
// "Off on these sites" list, they show again.
import { mkdtempSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, check, startRimba, stopRimba, until, serve, webPages, bridge, results, TMP } from './lib.mjs';

const PORT = 8986;
const page = `<!doctype html><title>Cosmetic</title>
<div id="content" class="article">Real content</div>
<div class="rimba-test-ad">generic ad</div>
<div class="site-box">site ad</div>
<script>setTimeout(()=>{const d=document.createElement('div');d.className='rimba-late-ad';d.textContent='late ad';document.body.appendChild(d)},800)</script>`;
const srv = serve(PORT, { '/c.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(page); } });
const DATA = mkdtempSync(join(TMP, 'rimba-cos-'));
mkdirSync(join(DATA, 'rimba/filters'), { recursive: true });
writeFileSync(join(DATA, 'rimba/filters/test.txt'), '##.rimba-test-ad\n##.rimba-late-ad\nlocalhost##.site-box\n||never-used.example^\n');
const h = startRimba({ data: DATA, args: [`http://localhost:${PORT}/c.html`] });
const shown = () => cdp('/c.html', `JSON.stringify(['#content','.rimba-test-ad','.site-box','.rimba-late-ad'].map(s=>{const e=document.querySelector(s);return e?getComputedStyle(e).display!=='none':null}))`).then(JSON.parse);
const reload = async () => { await cdp('/c.html', 'location.reload(),1').catch(() => 0); await sleep(2500); };
try {
  await until(async () => (await webPages()).some((p) => p.url.includes('/c.html')), 'the page');
  await sleep(2500);
  const on = await shown();
  check('G-02 the real content shows', on[0] === true, JSON.stringify(on));
  check('G-02 a generic rule hides its element', on[1] === false, JSON.stringify(on));
  check('G-02 a site rule hides its element', on[2] === false, JSON.stringify(on));
  check('G-02 an element added after load is hidden', on[3] === false, JSON.stringify(on));
  await bridge('settings.set', { key: 'cosmetic', value: '0' }); await sleep(300);
  await reload();
  const off = await shown();
  check('G-02 with Hide ad boxes off, they show', off.every((x) => x === true), JSON.stringify(off));
  await bridge('settings.set', { key: 'cosmetic', value: '1' });
  await bridge('settings.allow_add', { host: 'localhost' }); await sleep(300);
  await reload();
  const allowed = await shown();
  check('G-02 on a site where ad blocking is off, they show', allowed.every((x) => x === true), JSON.stringify(allowed));
  await bridge('settings.allow_remove', { host: 'localhost' }); await sleep(300);
  await reload();
  const back = await shown();
  check('G-02 back on: hidden again', back[1] === false && back[2] === false && back[0] === true, JSON.stringify(back));
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
