// Phase 5 (half A), G-01..G-06 and G-14: saving into the Box.
//  G-01 a dropped page picture is stored in box/ (0600, in a 0700 folder) and still shows in the Shelf
//       after a restart with the original site stopped
//  G-02 a dropped link (its text as title) and selected text (a quote with the source host)
//  G-03 a desktop file is copied with its name and size; one over 200 MB is refused with a toast
//  G-04 Ctrl+D and "Save this page" save the page with its og:image; Rimba's views and error pages refuse
//  G-05 the Save hint beside a hovered picture or link saves on click; a spoofing page saves nothing;
//       pictures that are not http(s) or data: are refused; the hint never takes the keyboard
//  G-06 every save toasts "Saved to Unsorted" with Undo; Undo removes the row and its file for good
//  G-14 the drop zone's catch runs, and with reduced motion only a fade does
// Usage: node g25-save.mjs     (see run.sh; needs `just build`)
import { mkdtempSync, readFileSync, readdirSync, statSync, writeFileSync, existsSync, mkdirSync, truncateSync } from 'node:fs';
import { join } from 'node:path';
import { spawn, execFileSync } from 'node:child_process';
import { sleep, cdp, sh, geometry, click, move, check, startRimba, stopRimba, until, serve, bridge, sidebarTabs, mainWin, named, dbRows, attach, makePng, TMP, ROOT, wmQuit, targets } from './lib.mjs';
import { panelRect } from './panel-lib.mjs';

const PORT = 8160;
const data = mkdtempSync(join(TMP, 'rimba-g25-'));
const assets = mkdtempSync(join(TMP, 'rimba-g25-assets-'));
makePng(join(assets, 'pic.png'), '320x200', '#9fd8a1', '#2f7d4f');
makePng(join(assets, 'og.png'), '240x126', '#e8c26a', '#b0612f');
const png = (file) => (req, res) => { res.writeHead(200, { 'content-type': 'image/png' }); res.end(readFileSync(join(assets, file))); };
let srv = serve(PORT, { '/pic.png': png('pic.png'), '/og.png': png('og.png'), '/other.html': (req, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<!doctype html><title>Other page</title><h1>Other</h1>'); } });
const pageUrl = `http://localhost:${PORT}/box-page.html`;
const boxDir = join(data, 'rimba/box');
const items = () => dbRows(data, 'SELECT id, kind, title, url, text, source_host, image, file_name, file_size, collection_id FROM box_items ORDER BY id');
const toastWin = () => named('Rimba toast');
const toastText = () => cdp('#toast', `document.querySelector('.toast__t')?.textContent ?? ''`);
const zoneOn = () => cdp('#dropzone', `document.querySelector('.drop').classList.contains('is-on')`);
const focused = () => sh('xdotool getwindowfocus getwindowname 2>/dev/null || true');
const mode = (p) => (statSync(p).mode & 0o777).toString(8);
const pageRect = async (match, sel) => cdp(match, `(() => { const r = document.querySelector('${sel}').getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; })()`);
const screenOf = (g, r) => ({ x: Math.round(g.x + r[0] + r[2] / 2), y: Math.round(g.y + r[1] + r[3] / 2) });
const waitRows = (n, what, ms = 8000) => until(() => items().length === n, what, ms);
const waitToast = (text) => until(async () => toastWin() && (!text || (await toastText()).includes(text)), `toast ${text ?? ''}`, 5000);
const keys = (m) => cdp(m, 'window.__keys.length');
const typed = async (m, n = 3) => { const b = await keys(m); for (let i = 0; i < n; i++) { sh('xdotool key z'); await sleep(60); } await sleep(250); return (await keys(m)) - b; };
// A real drag from a screen point onto the right-edge zone, then release. `during` runs over the zone.
async function dragToZone(from, during) {
  const g = geometry(mainWin());
  // A save opens the sidebar for a moment (phase 8: the throw lands in its Shelf); let it go first.
  for (let i = 0; i < 40 && named('Rimba sidebar'); i++) await sleep(200);
  move(from.x, from.y); await sleep(250);
  sh('xdotool mousedown 1'); await sleep(200);
  for (let i = 1; i <= 8; i++) { move(from.x + i * 12, from.y + i * 3); await sleep(40); }
  await sleep(450);
  const zx = g.x + g.w - 8 - 60, zy = g.y + Math.round(g.h / 2);
  for (const t of [0.25, 0.5, 0.75, 1]) { move(from.x + 100 + (zx - from.x - 100) * t, from.y + 24 + (zy - from.y - 24) * t); await sleep(60); }
  await sleep(450);
  if (during) await during();
  sh('xdotool mouseup 1');
}

let h, rc = 0;
try {
  h = startRimba({ data, args: [pageUrl] });
  await until(async () => (await sidebarTabs()).length === 1, 'the page');
  await until(async () => (await cdp('box-page.html', 'document.title')) === 'Box test page', 'the page title');
  await sleep(1500);
  let g = geometry(mainWin());

  // The zone's page is made the first time it is shown (lazy panels): shown once by a page drag's report.
  await cdp('box-page.html', "console.debug('__rimba:dragstart__')");
  await until(async () => (await targets()).some((t) => t.url.includes('#dropzone')), "the zone's page");
  await cdp('box-page.html', "console.debug('__rimba:dragend__')"); await sleep(1200);

  // ===== G-01: drop a picture =====
  const catchZone = await attach('#dropzone');
  await catchZone.eval(`window.__log = []; window.__watch = () => { const t0 = performance.now(); (function f() { const p = document.querySelector('.drop__panel'), r = document.querySelector('.drop__ring'); if (p) window.__log.push([Math.round(performance.now() - t0), getComputedStyle(p).transform, +getComputedStyle(r).opacity, document.querySelector('.drop').classList.contains('is-caught')]); if (performance.now() - t0 < 900) requestAnimationFrame(f); })(); }; 1`);
  const pic = screenOf(g, await pageRect('box-page.html', '#pic'));
  await dragToZone(pic, async () => { check('G-01 the drop zone shows during the drag', (await zoneOn()) === true); const nearV = +(await cdp('#dropzone', "getComputedStyle(document.querySelector('.drop')).getPropertyValue('--near')")); check('G-10 (phase 8) a dragged picture makes the zone glow as it nears (--near reaches 1 over it)', nearV > 0.9, `--near ${nearV}`); await catchZone.eval('window.__watch()'); });
  await waitRows(1, 'the picture row');
  let rows = items();
  const img = rows[0];
  check('G-01 a picture item is saved: kind image, title from the alt text, the page as source', img[1] === 'image' && img[2] === 'A green gradient' && img[3] === pageUrl && /localhost/.test(img[5]), JSON.stringify(img));
  check('G-01 its picture is stored in box/ as a PNG with a random name', /^[0-9a-f]{24}\.png$/.test(img[6]) && existsSync(join(boxDir, img[6])), img[6]);
  check('G-01 the stored file is 0600 in a 0700 folder', mode(join(boxDir, img[6])) === '600' && mode(boxDir) === '700', `${mode(join(boxDir, img[6]))} in ${mode(boxDir)}`);
  const dims = execFileSync('magick', ['identify', '-format', '%wx%h', join(boxDir, img[6])], { encoding: 'utf8' });
  check('G-01 it is the picture that was dropped (320x200)', dims === '320x200', dims);
  // The stored picture is for Rimba's own views only (the full G-11 proof is half B's).
  const probe = (match, name) => cdp(match, `(async () => { const f = await fetch('rimba://ui/_box/' + ${JSON.stringify(name)}, { cache: 'no-store' }).then((r) => r.status).catch(() => 'blocked'); const i = await new Promise((res) => { const im = new Image(); im.onload = () => res('loaded'); im.onerror = () => res('refused'); im.src = 'rimba://ui/_box/' + ${JSON.stringify(name)} + '?x=' + Date.now(); setTimeout(() => res('timeout'), 3000); }); return [f, i]; })()`);
  const fromPage = await probe('box-page.html', img[6]);
  check('G-11 a web page cannot load a stored picture (fetch and <img> are refused)', fromPage[0] !== 200 && fromPage[1] !== 'loaded', JSON.stringify(fromPage));
  const fromBar = await probe('#sidebar', img[6]);
  check('G-11 Rimba\'s own sidebar can (the Shelf needs it)', fromBar[0] === 200 && fromBar[1] === 'loaded', JSON.stringify(fromBar));
  const odd = [];
  for (const n of ['..%2Frimba.db', '%2e%2e/rimba.db', '../rimba.db', 'a/b.png', '.tmp-x', 'nope.png', encodeURIComponent('/etc/passwd')]) odd.push((await probe('#sidebar', n))[0]);
  check('G-11 even from a trusted view, names outside box/ (.., a path, a hidden or unknown name) are 404', odd.every((c) => c === 404), JSON.stringify(odd));
  await waitToast('Saved to Unsorted');
  check('G-06 the save shows "Saved to Unsorted" with an Undo button', (await toastText()) === 'Saved to Unsorted' && (await cdp('#toast', `document.querySelector('.toast__undo')?.textContent`)) === 'Undo', await toastText());
  // the catch (G-14)
  await sleep(900);
  const log = await catchZone.eval('window.__log');
  const squashed = log.some((s) => s[1] !== 'none');
  const ringSeen = log.some((s) => s[2] > 0.05 && s[2] <= 1);
  check('G-14 the catch squashes the panel (a transform other than none while it plays)', squashed, JSON.stringify(log.filter((s) => s[1] !== 'none').slice(0, 2)));
  check('G-14 ...and pulses a ring (its opacity rises above 0 then fades back)', ringSeen && log.at(-1)[2] < 0.01 && log.at(-1)[1] === 'none', `${log.length} samples, last ${JSON.stringify(log.at(-1))}`);
  check('G-14 the zone goes by itself after the catch', !(await zoneOn()), String(await zoneOn()));

  // ----- reduced motion: only a fade
  await catchZone.emulate([{ name: 'prefers-reduced-motion', value: 'reduce' }]);
  await catchZone.eval('window.__log = []; 1');
  const before = items().length;
  await dragToZone(pic, async () => { await catchZone.eval('window.__watch()'); });
  await waitRows(before + 1, 'the second picture row');
  await sleep(900);
  const log2 = await catchZone.eval('window.__log');
  check('G-14 with reduced motion the panel never moves (transform stays none)', log2.length > 3 && log2.every((s) => s[1] === 'none'), `${log2.length} samples`);
  check('G-14 ...and the ring only fades (opacity above 0 and back to 0, no transform)', log2.some((s) => s[2] > 0.05) && log2.at(-1)[2] < 0.01, JSON.stringify(log2.filter((s) => s[3]).slice(0, 3)));
  await catchZone.emulate([]);
  catchZone.close();
  // remove the extra picture again (not under test): row and file
  const extra = items().at(-1);
  await bridge('toast.undo'); await sleep(600);
  check('G-06 Undo (the toast\'s button command) removes the row and its stored file', items().length === before && !existsSync(join(boxDir, extra[6])), `${items().length} rows`);

  // ===== G-02: a link and selected text =====
  const lnk = screenOf(g, await pageRect('box-page.html', '#lnk'));
  await dragToZone(lnk);
  await waitRows(2, 'the link row');
  const link = items()[1];
  check('G-02 a dropped link is saved as a link item with its text as the title', link[1] === 'link' && link[2] === 'Link text here' && link[3] === `http://localhost:${PORT}/other.html`, JSON.stringify(link));
  await sleep(700);
  for (let i = 0; i < 40 && named('Rimba sidebar'); i++) await sleep(200); // the throw's peek
  const txt = screenOf(g, await pageRect('box-page.html', '#txt'));
  move(txt.x, txt.y); await sleep(200);
  sh('xdotool click --repeat 3 --delay 80 1'); await sleep(400);
  await dragToZone(txt);
  await waitRows(3, 'the quote row');
  const quote = items()[2];
  check('G-02 dropped selected text is saved as a quote with the source host and page', quote[1] === 'quote' && quote[4].includes('Moss grows where the light is soft.') && /localhost/.test(quote[5]) && quote[3] === pageUrl, JSON.stringify(quote));
  await sleep(700);

  // ===== G-03: desktop files =====
  const small = join(assets, 'notes.txt');
  writeFileSync(small, 'a desktop file to throw\n');
  const bigFile = join(assets, 'big.bin');
  writeFileSync(bigFile, '');
  truncateSync(bigFile, 250 * 1024 * 1024); // sparse: no disk used
  async function dropFile(path, until_) {
    const src = spawn('/usr/bin/python3', [join(ROOT, 'tools/e2e/filesrc.py'), path], { env: { ...process.env, GDK_BACKEND: 'x11', DISPLAY: process.env.E2E_DISPLAY || ':99' }, stdio: ['ignore', 'pipe', 'inherit'] });
    await sleep(2000);
    const g0 = geometry(mainWin());
    move(130, 878); await sleep(300);
    sh('xdotool mousedown 1'); await sleep(300);
    const zx = g0.x + g0.w - 8 - 60, zy = g0.y + Math.round(g0.h / 2);
    // Small steps into the zone: a jump into it is not delivered as a drop (XDND).
    for (const [x, y] of [[140, 860], [200, 800], [400, 600], [700, 450], [zx - 332, zy], [zx - 132, zy], [zx - 32, zy], [zx, zy]]) { move(x, y); await sleep(120); }
    await sleep(600);
    sh('xdotool mouseup 1');
    await until_();
    src.kill();
  }
  await dropFile(small, () => waitRows(4, 'the file row', 10000));
  const file = items()[3];
  check('G-03 a dropped desktop file is saved as a file item with its name and size', file[1] === 'file' && file[2] === 'notes.txt' && file[8] === 24, JSON.stringify(file));
  const copy = join(boxDir, file[7]);
  check('G-03 ...copied into box/ (random name, .txt, same content, 0600)', /^[0-9a-f]{24}\.txt$/.test(file[7]) && readFileSync(copy, 'utf8') === 'a desktop file to throw\n' && mode(copy) === '600', file[7]);
  await sleep(800);
  const filesBefore = readdirSync(boxDir).length;
  await dropFile(bigFile, () => waitToast('over 200 MB'));
  check('G-03 a file over 200 MB is refused with a toast', (await toastText()).includes('big.bin is over 200 MB'), await toastText());
  await sleep(600);
  check('G-03 ...and nothing is stored: no new row, no new file, no half-written file', items().length === 4 && readdirSync(boxDir).length === filesBefore && !readdirSync(boxDir).some((n) => n.startsWith('.tmp-')), `${items().length} rows, ${readdirSync(boxDir).length} files`);
  await sleep(3500);

  // ===== G-04: the page =====
  await click(g.x + 700, g.y + 600); await sleep(300); // focus the page body
  sh('xdotool key ctrl+d');
  await waitRows(5, 'the page row');
  // Its picture comes after the save.
  await until(() => items()[4][6], 'the picture of the page', 5000).catch(() => {});
  let pg = items()[4];
  check('G-04 Ctrl+D saves the page: title, address and its og:image', pg[1] === 'page' && pg[2] === 'Box test page' && pg[3] === pageUrl && /^[0-9a-f]{24}\.png$/.test(pg[6]), JSON.stringify(pg));
  check('G-04 ...the stored picture is the og:image (240x126)', execFileSync('magick', ['identify', '-format', '%wx%h', join(boxDir, pg[6])], { encoding: 'utf8' }) === '240x126');
  await waitToast('Saved to Unsorted');
  check('G-04 Ctrl+D shows "Saved to Unsorted" with Undo', (await toastText()) === 'Saved to Unsorted');
  await sleep(500);
  // the command bar's action
  sh('xdotool key ctrl+t'); await until(() => named('Rimba command bar'), 'the bar', 4000); await sleep(400);
  sh('xdotool type --delay 40 "save this"'); await sleep(500);
  sh('xdotool key Return');
  await waitRows(6, 'the page row from the bar');
  await until(() => items()[5][6], 'the picture of the page', 5000).catch(() => {});
  pg = items()[5];
  check('G-04 "Save this page" in the command bar saves it too', pg[1] === 'page' && pg[2] === 'Box test page' && pg[6] !== '', JSON.stringify(pg));
  await sleep(500);
  // refused: a blank page, an error page, and the new-tab state
  await bridge('tab.open', { url: 'about:blank' }); await sleep(1200);
  await click(g.x + 700, g.y + 600); await sleep(300);
  sh('xdotool key ctrl+d'); await waitToast('Nothing to save here');
  check('G-04 a blank page says "Nothing to save here" and saves nothing', (await toastText()) === 'Nothing to save here' && items().length === 6, await toastText());
  await sleep(3300);
  await bridge('tab.open', { url: 'http://localhost:1/' }); await sleep(2500);
  await click(g.x + 700, g.y + 600); await sleep(300);
  sh('xdotool key ctrl+d'); await waitToast('Nothing to save here');
  check('G-04 an error page says "Nothing to save here" and saves nothing', (await toastText()) === 'Nothing to save here' && items().length === 6, await toastText());
  await sleep(3300);
  for (const t of await sidebarTabs()) await bridge('tab.close', { id: String(t.id) });
  await sleep(1500);
  await bridge('cmd.action', { name: 'save' }); await waitToast('Nothing to save here');
  check('G-04 with no page shown (the new-tab state) the action says "Nothing to save here"', (await toastText()) === 'Nothing to save here' && items().length === 6, await toastText());
  await sleep(3300);
  await bridge('tab.open', { url: pageUrl }); await sleep(2000);
  g = geometry(mainWin());

  // ===== G-05: the hint =====
  const hintWin = () => named('Rimba hint');
  const picA = screenOf(g, await pageRect('box-page.html', '#pic'));
  move(g.x + 600, g.y + 700); await sleep(300);
  for (const [dx, dy] of [[-120, -30], [-60, -10], [0, 0]]) { move(picA.x + dx, picA.y + dy); await sleep(80); }
  await until(() => hintWin(), 'the hint', 3000);
  await sleep(400);
  const hw = hintWin(), gh = panelRect(hw, 'hint'), gm = geometry(mainWin());
  check('G-05 the hint appears beside a hovered picture, flush with the right edge, fixed at its vertical centre', Math.abs(gh.x + gh.w - (gm.x + gm.w)) <= 2 && Math.abs(gh.y + gh.h / 2 - (gm.y + gm.h / 2)) <= 2, `hint ${JSON.stringify(gh)}, window ${JSON.stringify(gm)}, pointer y ${picA.y}`);
  check('G-05 the hint never takes the keyboard (focus is not in it; typing reaches the page)', !/hint/i.test(focused()) && (await typed('box-page.html', 3)) === 3, focused());
  check('G-05 it is out of the taskbar and pager', /SKIP_TASKBAR/.test(sh(`xprop -id ${hw} _NET_WM_STATE`)) && /SKIP_PAGER/.test(sh(`xprop -id ${hw} _NET_WM_STATE`)));
  const n0 = items().length;
  await click(gh.x + gh.w / 2, gh.y + gh.h / 2);
  await waitRows(n0 + 1, 'the picture saved from the hint');
  const viaHint = items().at(-1);
  check('G-05 a click on the hint saves the hovered picture', viaHint[1] === 'image' && viaHint[2] === 'A green gradient' && /^[0-9a-f]{24}\.png$/.test(viaHint[6]), JSON.stringify(viaHint));
  await sleep(600);
  check('G-05 the hint goes after the click, and the page has the keyboard again', !hintWin() && !/hint/i.test(focused()) && (await typed('box-page.html', 2)) === 2, focused());
  await waitToast('Saved to Unsorted'); await sleep(3200);
  // a link
  const lnkA = screenOf(g, await pageRect('box-page.html', '#lnk'));
  move(g.x + 600, g.y + 700); await sleep(300);
  for (const [dx, dy] of [[-60, 20], [-20, 6], [0, 0]]) { move(lnkA.x + dx, lnkA.y + dy); await sleep(80); }
  await until(() => hintWin(), 'the hint for the link', 3000); await sleep(400);
  const gl = panelRect(hintWin(), 'hint');
  check('G-05 the hint stays at the centre for a link too', Math.abs(gl.y + gl.h / 2 - (gm.y + gm.h / 2)) <= 2, `hint y ${gl.y + gl.h / 2}, pointer y ${lnkA.y}`);
  await click(gl.x + gl.w / 2, gl.y + gl.h / 2);
  await waitRows(n0 + 2, 'the link saved from the hint');
  const viaHintLink = items().at(-1);
  check('G-05 ...and a click saves the hovered link with its text', viaHintLink[1] === 'link' && viaHintLink[2] === 'Link text here' && viaHintLink[3].endsWith('/other.html'), JSON.stringify(viaHintLink));
  await sleep(3500);
  // leaving a picture hides the hint after a moment
  move(picA.x, picA.y); await sleep(500); await until(() => hintWin(), 'the hint again', 3000);
  move(g.x + 600, g.y + 700); await sleep(1100);
  check('G-05 the hint hides about 500 ms after the pointer leaves', !hintWin());
  // not in fullscreen
  move(picA.x, picA.y); await sleep(500); await until(() => hintWin(), 'the hint before fullscreen', 3000);
  const pageWs = await attach('box-page.html');
  await pageWs.call('Runtime.evaluate', { expression: 'document.documentElement.requestFullscreen()', userGesture: true, awaitPromise: true });
  await sleep(1800);
  check('G-05 a page going fullscreen hides the hint', !hintWin());
  const gf = geometry(mainWin());
  const picF = screenOf(gf, await pageRect('box-page.html', '#pic'));
  move(gf.x + 900, gf.y + 700); await sleep(200);
  for (const [dx, dy] of [[-120, -30], [-60, -10], [0, 0]]) { move(picF.x + dx, picF.y + dy); await sleep(80); }
  await sleep(1000);
  check('G-05 ...and hovering a picture in fullscreen does not show it', !hintWin());
  await pageWs.call('Runtime.evaluate', { expression: 'document.exitFullscreen()', userGesture: true, awaitPromise: true });
  await sleep(1500); pageWs.close();
  move(g.x + 600, g.y + 700); await sleep(500);
  // not while dragging
  move(picA.x, picA.y); await sleep(500); await until(() => hintWin(), 'the hint before a drag', 3000);
  sh('xdotool mousedown 1'); await sleep(200);
  for (let i = 1; i <= 8; i++) { move(picA.x + i * 12, picA.y + i * 3); await sleep(40); }
  await sleep(500);
  check('G-05 the hint is hidden while a drag is on', !hintWin() && (await zoneOn()) === true);
  move(g.x + 600, g.y + 700); await sleep(200); sh('xdotool mouseup 1'); await sleep(1200);
  check('G-05 (nothing was saved by that drag onto the page)', items().length === n0 + 2, `${items().length} rows`);
  // nothing hovered: the hint's click saves the page
  const n1 = items().length;
  await bridge('hint.save');
  await waitRows(n1 + 1, 'the page saved by hint.save');
  check('G-05 a click on the hint while nothing is hovered saves the page', items().at(-1)[1] === 'page' && items().at(-1)[3] === pageUrl, JSON.stringify(items().at(-1)));
  await sleep(3500);

  // ----- the spoofing page: claims, no click, nothing saved
  await bridge('tab.open', { url: `http://localhost:${PORT}/box-spoof.html` }); await sleep(1800);
  const n2 = items().length;
  for (const [k, u] of [['image', 'file:///etc/passwd'], ['image', 'javascript:alert(1)'], ['image', 'chrome://settings'], ['image', 'rimba://ui/index.html'], ['link', 'javascript:alert(1)'], ['link', 'file:///etc/passwd'], ['link', 'data:text/html,<b>x</b>'], ['image', 'blob:http://localhost/x'], ['image', 'ftp://a.test/x.png']]) {
    await cdp('box-spoof.html', `fake(${JSON.stringify(k)}, ${JSON.stringify(u)})`); await sleep(250);
    if (hintWin()) check(`G-05 a claim for ${k} ${u} is not offered`, false);
  }
  check('G-05 claims for file:, javascript:, chrome:, rimba:, data: links, blob: and ftp: addresses never show the hint', !hintWin());
  await cdp('box-spoof.html', `fake('image', 'https://spoof.invalid/pic.png')`); await sleep(1200);
  check('G-05 a claim for a web picture only shows the hint (it can offer, nothing more)', !!hintWin());
  await sleep(2500);
  check('G-05 ...and with no click nothing is saved, however long the page keeps claiming', items().length === n2 && !toastWin(), `${items().length} rows`);
  await cdp('box-spoof.html', 'fakeEnd()'); await sleep(900);
  check('G-05 ...and the hint goes when the page says the pointer left', !hintWin());
  // a claim from a tab that is not shown is ignored: the spoof tab is shown; open another and claim from the first
  await bridge('tab.open', { url: pageUrl }); await sleep(1800);
  await cdp('box-spoof.html', `fake('link', 'https://spoof.invalid/x')`); await sleep(900);
  check('G-05 a claim from a tab that is not shown is ignored', !hintWin());
  // addresses the drop route refuses (trusted caller, still checked)
  const n3 = items().length;
  // (blob: pictures are fetched through the page since the tidy-panels run: checked in g60.)
  for (const u of ['file:///etc/passwd', 'chrome://version', 'javascript:alert(1)', 'ftp://a.test/x.png', 'data:text/html,<b>x</b>', 'rimba://ui/index.html']) {
    await bridge('drop.item', { kind: 'image', data: u }); await sleep(250);
  }
  await sleep(800);
  check('G-05 pictures that are not http(s) or data:image are refused (nothing saved, a toast says so)', items().length === n3 && (await toastText()) === 'Only web pictures can be saved', `${items().length - n3} new rows, "${await toastText()}"`);
  // Since the tidy-panels run any link is kept (only a web one opens as a tab from the Box).
  await bridge('drop.item', { kind: 'link', data: 'ftp://a.test/notes.txt', title: 'x' }); await sleep(600);
  check('G-05 a link that is not http(s) is saved as a link', items().length === n3 + 1 && items().at(-1)[1] === 'link' && items().at(-1)[3] === 'ftp://a.test/notes.txt', JSON.stringify(items().at(-1)));
  await sleep(3500);

  // ===== G-06: Undo by a real click, and the timeout =====
  const tinyPng = readFileSync(join(assets, 'og.png')).toString('base64');
  const n4 = items().length;
  await bridge('drop.item', { kind: 'image', data: `data:image/png;base64,${tinyPng}`, title: 'from a data address' });
  await waitRows(n4 + 1, 'the data: picture row');
  const dataItem = items().at(-1);
  check('G-05 a data:image address is accepted and stored', dataItem[1] === 'image' && dataItem[2] === 'from a data address' && existsSync(join(boxDir, dataItem[6])), JSON.stringify(dataItem));
  await waitToast('Saved to Unsorted'); await sleep(400);
  const gt = geometry(toastWin());
  const ur = await cdp('#toast', `(() => { const r = document.querySelector('.toast__undo').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  await click(gt.x + ur[0], gt.y + ur[1]); await sleep(900);
  check('G-06 a real click on Undo removes the item and its stored file', items().length === n4 && !existsSync(join(boxDir, dataItem[6])) && !toastWin(), `${items().length} rows, file ${existsSync(join(boxDir, dataItem[6]))}`);
  // the timeout keeps the item
  await bridge('drop.item', { kind: 'link', data: 'https://keep.test/page', title: 'Kept' });
  await waitRows(n4 + 1, 'the kept row');
  await sleep(6800);
  check('G-06 once the toast has timed out the item stays', items().length === n4 + 1 && !toastWin(), `${items().length} rows`);
  // a late Undo does nothing
  await bridge('toast.undo'); await sleep(400);
  check('G-06 a late Undo changes nothing', items().length === n4 + 1);
  // an undone item must not come back after the restart: save one more and undo it
  await bridge('drop.item', { kind: 'link', data: 'https://undone.test/page', title: 'Undone' });
  await waitRows(n4 + 2, 'the undone row'); await sleep(300);
  await bridge('toast.undo'); await sleep(600);
  check('G-06 an undone link row is gone', items().length === n4 + 1 && !items().some((r) => r[2] === 'Undone'));

  // ===== restart with the original site stopped =====
  const expect = items();
  const referenced = new Set(expect.flatMap((r) => [r[6], r[7]]).filter(Boolean));
  writeFileSync(join(boxDir, 'deadbeefdeadbeefdeadbeef.png'), 'stray'); // a file no row points to
  writeFileSync(join(boxDir, '.tmp-halfwritten'), 'x');
  srv.close();
  wmQuit();
  const t0 = Date.now(); while (Date.now() - t0 < 20000 && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200);
  h = startRimba({ data, log: join(data, 'run2.log') });
  await until(async () => (await sidebarTabs()).length >= 1, 'restored tabs', 20000);
  await sleep(2500);
  const after = items();
  check('G-01 after a restart every saved row is still there', JSON.stringify(after) === JSON.stringify(expect), `${after.length} of ${expect.length}`);
  const onDisk = readdirSync(boxDir).sort();
  check('G-01 ...the stored files are there and the ones no row pointed to were cleaned up', [...referenced].every((n) => onDisk.includes(n)) && onDisk.length === referenced.size, `${onDisk.length} files, ${referenced.size} referenced`);
  check('G-01 ...and the folder is 0700, every file 0600', mode(boxDir) === '700' && onDisk.every((n) => mode(join(boxDir, n)) === '600'));
  const shelf = await cdp('#sidebar', `Array.from(document.querySelectorAll('.shelf__grid li:not(.is-empty) .mini')).map(m => { const i = m.querySelector('img'); return { kind: m.dataset.kind, img: i ? [i.naturalWidth, i.src.split('/').pop()] : null }; })`);
  const pictures = shelf.filter((s) => s.img);
  check('G-01 the Shelf shows the saves after the restart, the pictures loaded from the Box with the site stopped', shelf.length === 6 && pictures.length > 0 && pictures.every((p) => p.img[0] > 0), JSON.stringify(shelf));
  const count = await cdp('#sidebar', `document.querySelector('.shelf__count').textContent`);
  check('G-06 ...and the count is right (the undone ones are not back)', +count === expect.length, count);
} catch (e) {
  console.log(`FAIL setup — ${e.stack || e}`);
  rc = 1;
} finally {
  if (h) await stopRimba(h);
  srv.close();
}
const failed = (await import('./lib.mjs')).results.filter((r) => !r.ok).length;
process.exit(rc || failed ? 1 : 0);
