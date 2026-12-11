// Kaizen run 2026-12-11-downloads-dock: the footer's downloads button and popup.
//   G-01 no button before any download, one after
//   G-02 the popup lists it as Done and a click on the row opens that file
//   G-03 "Open Downloads folder" opens the download folder, a row's folder button the file's folder
//   G-04 download.open with an unknown id opens nothing
//   G-05 a file that may run code (.desktop) opens its folder instead
//   G-06 a running download shows the ring and rising progress; at most ~4 progress sends a second
//   G-07 shots of the popup next to the concept's Shelf peek (light and dark), computed styles
//   G-08 the gear and grip do not move when the button appears
//   G-09 the popup holds the sidebar out, closes on Esc and on a click outside; the sidebar then hides
//   E2E_SIZE=1280x800 OUT=<dir> tools/e2e/run.sh g89-downloads.mjs     (needs `just build`)
import { execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, existsSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, hoverEdge, until, startRimba, stopRimba, serve, check, results, fakeXdgOpen, TMP, ROOT } from './lib.mjs';

// The window size, as the concept's shots: 1280x800 (default) or 1440x900 (E2E_SIZE).
const [W, H] = (process.env.E2E_SIZE || '1280x800').split('x').map(Number);
const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/shots');
const PROTO = join(ROOT, '.preview/konsep/canopy/review');
mkdirSync(join(OUT, 'pairs'), { recursive: true });
const dl = mkdtempSync(join(TMP, 'rimba-dl89-'));
const bin = mkdtempSync(join(TMP, 'rimba-bin89-'));
const openLog = join(bin, 'open.log');
writeFileSync(openLog, '');
fakeXdgOpen(bin, openLog);
const opened = () => readFileSync(openLog, 'utf8').split('\n').filter(Boolean);

const attach = (name, body) => (req, res) => {
  res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': `attachment; filename="${name}"`, 'content-length': body.length });
  res.end(body);
};
const srv = serve(8189, {
  '/hello.pdf': attach('hello.pdf', Buffer.from('%PDF-1.4 hello from rimba')),
  '/evil.desktop': attach('evil.desktop', Buffer.from('[Desktop Entry]\nType=Application\nExec=true\n')),
  // 2 MB at about 512 KB/s: a running download for a few seconds.
  '/slow.bin': (req, res) => {
    // req: stop writing when the client goes away
    const total = 2 * 1024 * 1024, chunk = 64 * 1024;
    res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': 'attachment; filename="slow.bin"', 'content-length': total });
    let sent = 0;
    const t = setInterval(() => {
      res.write(Buffer.alloc(chunk, 7)); sent += chunk;
      if (sent >= total) { clearInterval(t); res.end(); }
    }, 125);
    req.on('close', () => clearInterval(t));
  },
});
const h = startRimba({ args: ['http://localhost:8189/tab-page.html'], env: { XDG_DOWNLOAD_DIR: dl, PATH: `${bin}:${process.env.PATH}` } });
const sb = (js) => cdp('#sidebar', js);
const rect = (sel) => sb(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return null; const r = e.getBoundingClientRect(); return { l: r.left, t: r.top, r: r.right, b: r.bottom, w: r.width, h: r.height }; })()`);
const download = async (path) => cdp('tab-page.html', `(() => { const a = document.createElement('a'); a.href = '${path}'; document.body.appendChild(a); a.click(); return 1; })()`);
const sidebarOut = async () => (await sb('window.innerWidth')) > 100 && sh('xdotool search --onlyvisible --name "Rimba sidebar" 2>/dev/null || true') !== '';

try {
  await until(() => sb('1'), 'sidebar', 30000);
  await sleep(2500);
  const win = mainWin();
  sh(`xdotool windowmove ${win} 0 0 windowsize ${win} ${W} ${H}`);
  await sleep(1200);
  const g = geometry(win);
  const reveal = async () => { move(g.x + g.w / 2, g.y + g.h / 2); await sleep(600); await hoverEdge(win, 300); await sleep(700); move(g.x + 150, g.y + 300); await sleep(300); };
  const at = async (sel) => { const r = await rect(sel); move(g.x + r.l + r.w / 2, g.y + r.t + r.h / 2); await sleep(120); };

  // G-01 / G-08
  check('G-01 no downloads button before any download', (await sb("!!document.getElementById('downloadsBtn')")) === false);
  await reveal();
  const gear0 = await rect('#settingsBtn'), foot0 = await rect('.side__foot');
  await download('/hello.pdf');
  await until(() => existsSync(join(dl, 'hello.pdf')), 'hello.pdf saved');
  await sleep(800);
  // The "Downloaded" toast (6 s) sits in the sidebar's flow while it shows: wait it out.
  await sleep(6500);
  check('G-01 the downloads button shows after a download', (await sb("!!document.getElementById('downloadsBtn')")) === true);
  await bridge('toast.hide'); await sleep(300);
  await reveal();
  const gear1 = await rect('#settingsBtn'), foot1 = await rect('.side__foot'), btn = await rect('#downloadsBtn');
  check('G-08 the gear and the footer did not move', JSON.stringify(gear0) === JSON.stringify(gear1) && JSON.stringify(foot0) === JSON.stringify(foot1), `${JSON.stringify(gear0)} -> ${JSON.stringify(gear1)}`);
  check('G-08 the button sits at the right end of the footer, the gear\'s size', Math.abs(btn.r - foot1.r) <= 4 && btn.w === gear1.w && btn.h === gear1.h, JSON.stringify({ btn, foot1 }));
  check('G-01 a moss dot marks an unseen finished download', (await sb("!!document.querySelector('#downloadsBtn .dl-dot')")) === true);

  // G-02 / G-09: open the popup with a real click on an unpinned sidebar
  await at('#downloadsBtn');
  const under = await sb(`(() => { const r = document.getElementById('downloadsBtn').getBoundingClientRect(); const e = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2); return e?.closest('button')?.id || e?.className; })()`);
  sh('xdotool click 1'); await sleep(700);
  check('G-09 a real click on the button opens the popup', (await sb("!!document.querySelector('.dl-pop')")) === true, `under the pointer: ${under}`);
  if (!(await sb("!!document.querySelector('.dl-pop')"))) { await sb("document.getElementById('downloadsBtn').click(); 1"); await sleep(600); }
  const row = await sb("(() => { const r = document.querySelector('.dl-pop [data-dl]'); return r ? r.querySelector('.dl__name').textContent + '|' + r.querySelector('.dl__st').textContent : null; })()");
  check('G-02 the popup lists hello.pdf as Done', /^hello\.pdf\|.*Done$/.test(row || ''), String(row));
  check('G-01 opening the popup clears the dot', (await sb("!!document.querySelector('#downloadsBtn .dl-dot')")) === false);
  const pop = await rect('.dl-pop'), addr = await rect('.addr');
  check('G-07 the popup has the address row\'s side inset and sits just above the footer', Math.abs(pop.l - addr.l) <= 1 && Math.abs(pop.r - addr.r) <= 1 && foot1.t - pop.b >= 0 && foot1.t - pop.b <= 16, JSON.stringify({ pop, addr }));
  move(g.x + 900, g.y + 450); await sleep(150); move(g.x + 950, g.y + 460); await sleep(1500);
  check('G-09 the sidebar stays out while the popup is open (pointer away)', await sidebarOut());
  await reveal();
  const n0 = opened().length;
  await at('.dl-pop [data-dl] .dl__open'); sh('xdotool click 1'); await sleep(700);
  check('G-02 a click on the row opens that file', opened().slice(n0).includes(join(dl, 'hello.pdf')), JSON.stringify(opened().slice(n0)));
  await at('.dl-pop [data-dl]'); await at('.dl-pop [data-dl] .dl__dir'); sh('xdotool click 1'); await sleep(700);
  check('G-03 the row\'s folder button opens the file\'s folder', opened().at(-1) === dl, String(opened().at(-1)));

  // G-07: shots, light and dark, next to the concept's Shelf peek
  for (const theme of ['light', 'dark']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(900);
    if (!(await sb("!!document.querySelector('.dl-pop')"))) { await reveal(); await sb("document.getElementById('downloadsBtn').click(); 1"); await sleep(600); }
    const out = join(OUT, `downloads-open-${theme}-${W}.png`);
    sh(`magick import -window root -crop ${g.w}x${g.h}+${g.x}+${g.y} +repage ${out}`);
    const proto = join(PROTO, `shelf-peek-hover-${W}-${theme}.png`);
    if (existsSync(proto)) execFileSync('magick', [proto, out, '-background', '#333', '-gravity', 'north', '+append', join(OUT, 'pairs', `downloads-vs-peek-${theme}-${W}.png`)]);
  }
  const styles = await sb(`(() => {
    const pick = (e) => { const s = getComputedStyle(e); return [s.backgroundColor, s.borderRadius, s.boxShadow, s.left, s.right, s.paddingLeft].join(' / '); };
    const peek = document.querySelector('.shelf'); const was = peek.className; peek.classList.add('is-collapsed');
    const a = pick(peek); peek.className = was;
    const gear = getComputedStyle(document.getElementById('settingsBtn')), b = getComputedStyle(document.getElementById('downloadsBtn'));
    return { peek: a, pop: pick(document.querySelector('.dl-pop')), gear: [gear.width, gear.height, gear.borderRadius].join(' '), btn: [b.width, b.height, b.borderRadius].join(' ') };
  })()`);
  check('G-07 the popup panel has the Shelf peek\'s background, radius, edge and inset', styles.peek === styles.pop, JSON.stringify(styles));
  check('G-07 the button has the gear\'s size and radius', styles.gear === styles.btn, `${styles.gear} vs ${styles.btn}`);

  // "Open Downloads folder" closes the popup and opens the folder
  await sb("document.querySelector('.dl__folder').click(); 1"); await sleep(600);
  check('G-03 "Open Downloads folder" opens the download folder', opened().at(-1) === dl, String(opened().at(-1)));
  check('G-09 it also closes the popup', (await sb("!!document.querySelector('.dl-pop')")) === false);

  // G-04: an id Rimba does not know opens nothing
  const n1 = opened().length;
  await bridge('download.open', { id: '999' }); await sleep(500);
  check('G-04 download.open with an unknown id opens nothing', opened().length === n1, JSON.stringify(opened().slice(n1)));

  // G-05: a launcher file is shown in its folder, never opened
  // A second download from the same page without a gesture is held back by Chromium: from a new tab.
  await bridge('tab.open', { url: 'http://localhost:8189/evil.desktop' });
  await until(() => existsSync(join(dl, 'evil.desktop')), 'evil.desktop saved');
  await sleep(800);
  await reveal(); await sb("document.getElementById('downloadsBtn').click(); 1"); await sleep(600);
  const n2 = opened().length;
  await sb("[...document.querySelectorAll('.dl-pop [data-dl]')].find(r => r.querySelector('.dl__name').textContent === 'evil.desktop').querySelector('.dl__open').click(); 1"); await sleep(700);
  check('G-05 a .desktop file opens its folder, not the file', opened().slice(n2).length === 1 && opened().at(-1) === dl, JSON.stringify(opened().slice(n2)));

  // G-09: Esc closes, then a click outside closes
  // Opened with a real click (as a person does), so the sidebar has the keyboard.
  await sb("document.getElementById('downloadsBtn').click(); 1"); await sleep(400);
  await reveal(); await at('#downloadsBtn'); sh('xdotool click 1'); await sleep(600);
  const openNow = await sb("!!document.querySelector('.dl-pop')");
  sh('xdotool key Escape'); await sleep(500);
  check('G-09 (setup) the popup was open before Esc', openNow === true);
  check('G-09 Esc closes the popup', (await sb("!!document.querySelector('.dl-pop')")) === false);
  await sb("document.getElementById('downloadsBtn').click(); 1"); await sleep(500);
  await at('.addr'); await sb("document.querySelector('.addr').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); 1"); await sleep(400);
  check('G-09 a press outside the popup closes it', (await sb("!!document.querySelector('.dl-pop')")) === false);
  sh('xdotool key Escape'); await sleep(400);
  move(g.x + 900, g.y + 450); await sleep(150); move(g.x + 950, g.y + 460); await sleep(1800);
  check('G-09 with the popup closed the sidebar hides again', !(await sidebarOut()));

  // R-01: the popup must not drop the find box's hold on the sidebar.
  await reveal(); await at('.addr'); sh('xdotool key ctrl+f'); await sleep(700);
  const finding = await sb("!!document.querySelector('.find__in')");
  await sb("document.getElementById('downloadsBtn').click(); 1"); await sleep(400);
  await sb("document.getElementById('downloadsBtn').click(); 1"); await sleep(400);
  move(g.x + 900, g.y + 450); await sleep(150); move(g.x + 950, g.y + 460); await sleep(1800);
  check('R-01 after the popup opens and closes, the open find box still holds the sidebar out', finding && (await sidebarOut()), `find open: ${finding}`);
  await reveal(); await sb("document.querySelector('.find__in')?.focus(); 1"); sh('xdotool key Escape'); await sleep(400);
  move(g.x + 900, g.y + 450); await sleep(150); move(g.x + 950, g.y + 460); await sleep(1800);

  // G-06: a running download
  await sb(`window.__dlCount = 0; const prev = window.rimba.emit; window.rimba.emit = (n, d) => { if (n === 'downloads') window.__dlCount++; prev(n, d); }; 1`);
  await bridge('tab.open', { url: 'http://localhost:8189/slow.bin' });
  await until(() => sb("!!document.querySelector('#downloadsBtn .dl-ring')"), 'the ring', 8000);
  await reveal(); await sb("document.getElementById('downloadsBtn').click(); 1"); await sleep(300);
  const dash = () => sb("document.querySelector('#downloadsBtn .dl-ring circle')?.getAttribute('stroke-dasharray') || ''");
  const st = () => sb("document.querySelector('.dl-pop [data-state=running] .dl__st')?.textContent || ''");
  check('G-09 with the newest download running, focus is still inside the popup (Esc reaches it)', (await sb("!!document.activeElement?.closest('.dl-pop')")) === true, await sb("document.activeElement?.className || ''"));
  const c0 = await sb('window.__dlCount'), d1 = await dash(), s1 = await st();
  await sleep(1000);
  const d2 = await dash(), s2 = await st(), c1 = await sb('window.__dlCount');
  const sh1 = join(OUT, `downloads-running-${W}.png`);
  sh(`magick import -window root -crop ${g.w}x${g.h}+${g.x}+${g.y} +repage ${sh1}`);
  const len = (d) => parseFloat(d.split(' ')[0]) || 0;
  check('G-06 the button shows a ring that grows while the download runs', len(d2) > len(d1) && len(d1) > 0, `${d1} -> ${d2}`);
  check('G-06 the running row shows its progress, rising', /%/.test(s1) && s1 !== s2, `${s1} -> ${s2}`);
  check('G-06 at most about 4 progress updates a second reach the sidebar', c1 - c0 <= 6, `${c1 - c0} in 1 s`);
  await until(() => existsSync(join(dl, 'slow.bin')) && sb("!document.querySelector('#downloadsBtn .dl-ring')"), 'slow.bin done', 15000);
  check('G-06 the ring goes when the download ends', (await sb("!!document.querySelector('#downloadsBtn .dl-ring')")) === false);
} catch (e) {
  check('g89 ran to the end', false, e.stack || e.message);
} finally {
  await stopRimba(h);
  srv.close();
}
const bad = results.filter((r) => !r.ok);
console.log(bad.length ? `${bad.length} FAILED` : 'ALL PASS');
process.exit(bad.length ? 1 : 0);
