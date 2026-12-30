// The downloads popup's row buttons: Stop on a running download, Move to trash (the desktop's own,
// through gio) on a finished one, Remove from list on a stopped one; each names itself in the row.
//   OUT=<dir> tools/e2e/run.sh g106-download-actions.mjs     (needs `just build`)
import { mkdtempSync, mkdirSync, readdirSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, until, startRimba, stopRimba, serve, check, results, logText, named, shot as whole, TMP, ROOT, WIN } from './lib.mjs';

const OUT = process.env.OUT || join(ROOT, 'target/e2e-tmp/shots'); mkdirSync(OUT, { recursive: true });
const dl = mkdtempSync(join(TMP, 'rimba-dl106-')), data = mkdtempSync(join(TMP, 'rimba-g106-'));
let open = 0;
const file = (name) => (req, res) => { res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': `attachment; filename="${name}"` }); res.end('hello'); };
const srv = serve(8191, {
  '/keep.pdf': file('keep.pdf'), '/label.pdf': file('Delivery label with a long name 156628.pdf'),
  '/slow.bin': (req, res) => { // never ends by itself
    open++; res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': 'attachment; filename="slow.bin"', 'content-length': 50e6 });
    const t = setInterval(() => res.write(Buffer.alloc(65536, 7)), 60); res.on('close', () => { clearInterval(t); open--; });
  },
});
const sb = (js) => cdp('#sidebar', js);
const row = (n) => `[...document.querySelectorAll('.dl-pop [data-dl]')].find(r => r.querySelector('.dl__name').textContent === ${JSON.stringify(n)})`;
const st = (n) => sb(`${row(n)}?.querySelector('.dl__st').textContent ?? null`);
const h = startRimba({ data, args: ['http://localhost:8191/tab-page.html'], env: { XDG_DOWNLOAD_DIR: dl } });
try {
  await until(() => sb('1'), 'sidebar', 30000); await sleep(1500);
  const win = mainWin(), g = geometry(win);
  await bridge('settings.set', { key: 'theme', value: 'dark' }); await bridge('sidebar.pin', { on: '1' }); await sleep(800);
  const over = async (js) => { const r = JSON.parse(await sb(`JSON.stringify((() => { const r = ${js}.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })())`)); move(g.x + r[0] - 3, g.y + r[1]); move(g.x + r[0], g.y + r[1]); await sleep(350); };
  const act = (n, a) => over(`${row(n)}.querySelector('[data-act="download.${a}"]')`);
  const shot = (n) => (WIN ? whole(join(process.env.SHOTS, `dl-${n}.png`)) : sh(`magick import -window root -crop 300x420+${g.x}+${g.y + g.h - 420} +repage ${join(OUT, `dl-${n}.png`)}`));
  const click = async () => { sh('xdotool click 1'); await sleep(500); };
  for (const p of ['keep.pdf', 'label.pdf', 'slow.bin']) { await bridge('tab.open', { url: `http://localhost:8191/${p}` }); await sleep(900); }
  await until(() => existsSync(join(dl, 'keep.pdf')) && readdirSync(dl).some((f) => f.startsWith('Delivery')) && open === 1, 'the downloads');
  await bridge('toast.hide'); await sb("document.getElementById('downloadsBtn').click(); 1"); await sleep(600);
  move(g.x + 900, g.y + 200); await sleep(300);
  check('the running row always shows its Stop button', (await sb(`getComputedStyle(${row('slow.bin')}.querySelector('.dl__acts')).opacity`)) === '1');
  shot('rest');
  check('opened, it shows the progress and no row button has the keyboard', /%/.test(await st('slow.bin')) && !(await sb("!!document.activeElement?.closest('.dl__act')")), await st('slow.bin'));
  await act('slow.bin', 'stop'); shot('stop');
  check('its status line says Stop under the pointer', (await st('slow.bin')) === 'Stop', await st('slow.bin'));
  await click(); await until(async () => (await st('slow.bin')) !== null && open === 0, 'the server side to close');
  move(g.x + 900, g.y + 200); await sleep(400);
  check('Stop ends the download and leaves no part of it', (await st('slow.bin')) === 'Stopped' && !readdirSync(dl).some((f) => /slow|crdownload/i.test(f)), `${await st('slow.bin')}, ${readdirSync(dl)}`);
  check('the ring is gone', (await sb("!!document.querySelector('.dl-ring')")) === false);
  const strangers = []; if (WIN) { await sleep(1000); strangers.push(sh('xdotool strangers || true')); }
  await act('slow.bin', 'forget'); shot('forget');
  check('a stopped row says Remove from list', (await st('slow.bin')) === 'Remove from list');
  await click(); check('and goes', (await st('slow.bin')) === null);
  const long = 'Delivery label with a long name 156628.pdf';
  await act(long, 'show'); check('a finished row says Show in folder', (await st(long)) === 'Show in folder'); shot('show');
  const fit = await sb(`(() => { const r = ${row(long)}, a = r.querySelector('.dl__acts').getBoundingClientRect(), n = r.querySelector('.dl__name').getBoundingClientRect(); return a.left - n.right; })()`);
  check('the name does not run under the buttons', fit >= 0, String(fit));
  await act(long, 'trash'); shot('trash');
  if (WIN) strangers.push(sh('xdotool strangers || true'));
  check('and Move to trash', (await st(long)) === (WIN ? 'Move to Recycle Bin' : 'Move to trash'), await st(long));
  await click(); await until(async () => (await st(long)) === null, 'the row to go');
  // Before the slow look into the bin: it stays 3 s.
  check('a message says so', !!(await until(() => named('Rimba toast'), 'the message', 3000).then(() => 1, () => 0)));
  const bin = join(data, 'Trash/files');
  const inBin = WIN ? execFileSync('powershell', ['-NoProfile', '-Command', "(New-Object -ComObject Shell.Application).Namespace(10).Items() | ForEach-Object { $_.Path + '|' + $_.Name }"], { encoding: 'utf8' }) : existsSync(bin) ? String(readdirSync(bin)) : '';
  check('the file is in the trash, not deleted', !existsSync(join(dl, long)) && inBin.includes('Delivery label with a long name'), inBin.trim() || 'not there');
  check('the other file is untouched', existsSync(join(dl, 'keep.pdf')) && (await st('keep.pdf')) !== null);
  check('the keyboard is still in the popup', (await sb("!!document.activeElement?.closest('.dl-pop')")) === true);
  for (const c of ['stop', 'trash', 'forget']) await bridge(`download.${c}`, { id: '999' });
  await sleep(300); check('an id Rimba does not know does nothing', readdirSync(dl).join() === 'keep.pdf', readdirSync(dl).join());
  await act('keep.pdf', 'trash'); await click(); await until(() => sb("!document.querySelector('.dl-pop') && !document.getElementById('downloadsBtn')"), 'the popup to close');
  check('the last row gone, popup and button go too', true);
  if (WIN) { strangers.push(sh('xdotool strangers || true')); check("Chromium's own list of downloads never opens over the page", strangers.every((x) => !x), strangers.filter(Boolean).join('; ')); }
  check('and is turned off without a complaint', !/cannot turn Chromium|no profile to turn/.test(logText(h)));
} catch (e) { check('g106 ran to the end', false, e.stack || e.message); } finally { await stopRimba(h); srv.close(); }
const bad = results.filter((r) => !r.ok); console.log(bad.length ? `${bad.length} FAILED` : 'ALL PASS'); process.exit(bad.length ? 1 : 0);
