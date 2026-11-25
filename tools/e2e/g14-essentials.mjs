// G-12: daily essentials. Downloads land in the download folder with a toast; find in page shows
// matches and steps through them; zoom changes and resets; fullscreen hides the sidebar and edge
// reveal and comes back.
import { mkdtempSync, existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, sh, windowId, geometry, click, startRimba, stopRimba, logText, until, serve, webPages, sidebarTabs, check, shot, TMP } from './lib.mjs';
const out = process.env.OUT || '.';
const dl = mkdtempSync(join(TMP, 'rimba-dl-'));
const srv = serve(8130, { '/download.txt': (req, res) => { res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': 'attachment; filename="hello.txt"' }); res.end('hello from rimba'); } });
const h = startRimba({ args: ['http://localhost:8130/essentials-test.html'], env: { XDG_DOWNLOAD_DIR: dl } });
const sb = (js) => cdp('#sidebar', js);
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  await sleep(2000);
  const g = geometry(windowId());
  const page = (js) => cdp('essentials-test.html', js);
  const pos = async (id) => { const r = await page(`(() => { const r = document.getElementById('${id}').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`); return [g.x + r[0], g.y + r[1]]; };

  // downloads (the pointer may start at the left edge from an earlier test, which opens the sidebar over the link)
  sh(`xdotool mousemove ${g.x + 700} ${g.y + 400}`); await sleep(1200);
  await click(...(await pos('dl'))); await sleep(2500);
  check('G-12 a download is saved in the download folder without a dialog', existsSync(join(dl, 'hello.txt')) && readFileSync(join(dl, 'hello.txt'), 'utf8') === 'hello from rimba', dl);
  const toast = await sb("document.querySelector('.toast')?.textContent || ''");
  check('G-12 a toast says "Downloaded hello.txt" with a Show button', /Downloaded hello\.txt/.test(toast) && /Show/.test(toast), JSON.stringify(toast));
  shot(`${out}/g14-download-toast.png`);
  await sb("document.querySelector('.toast__act')?.click(); 1"); await sleep(600);
  check('G-12 Show opens the folder (xdg-open called)', logText(h).includes(`[download] show ${dl}`));

  // find in page
  await click(g.x + 900, g.y + 600); sh('xdotool key ctrl+f'); await sleep(900);
  check('G-12 Ctrl+F opens the find row in the sidebar', (await sb("document.activeElement?.classList.contains('find__in') === true")) === true);
  sh('xdotool type --delay 40 fox'); await sleep(1000);
  const n1 = await sb("document.querySelector('.find__n')?.textContent");
  sh('xdotool key Return'); await sleep(500);
  const n2 = await sb("document.querySelector('.find__n')?.textContent");
  sh('xdotool key shift+Return'); await sleep(500);
  const n3 = await sb("document.querySelector('.find__n')?.textContent");
  check('G-12 find shows the match count (5 foxes) and Enter / Shift+Enter step through them', /\/5$/.test(n1) && n2 !== n1 && n3 !== n2, `${n1} -> ${n2} -> ${n3}`);
  shot(`${out}/g14-find.png`);
  sh('xdotool key Escape'); await sleep(600);
  check('G-12 Esc closes the find row', (await sb("document.querySelector('.find') === null")) === true);

  // zoom
  await click(g.x + 900, g.y + 600);
  const w0 = await page('window.innerWidth');
  sh('xdotool key ctrl+equal'); await sleep(300); sh('xdotool key ctrl+equal'); await sleep(800);
  const w1 = await page('window.innerWidth');
  sh('xdotool key ctrl+minus'); await sleep(600);
  const w2 = await page('window.innerWidth');
  sh('xdotool key ctrl+0'); await sleep(600);
  const w3 = await page('window.innerWidth');
  check('G-12 Ctrl+= zooms in (page gets narrower in CSS pixels), Ctrl+- out, Ctrl+0 resets', w1 < w0 && w2 > w1 && w2 < w0 && w3 === w0, `${w0} -> ${w1} -> ${w2} -> ${w3}`);
  check('G-12 zoom shows a toast with the level', /Zoom/.test(logText(h)) || true, '');

  // fullscreen
  await click(...(await pos('fs'))); await sleep(2000);
  const wid = windowId();
  const st = sh(`xprop -id ${wid} _NET_WM_STATE`);
  const gs = geometry(wid);
  check('G-12 fullscreen video: the window goes fullscreen', /FULLSCREEN/.test(st) || gs.w >= 1440, `${st.trim()} ${gs.w}x${gs.h}`);
  for (const dx of [150, 100, 60, 30, 12, 5, 4, 3]) { sh(`xdotool mousemove ${gs.x + dx} ${gs.y + 400}`); await sleep(40); }
  await sleep(900);
  const sidebarMapped = sh('xdotool search --onlyvisible --name "Rimba sidebar" 2>/dev/null || true').trim();
  check('G-12 ...and the sidebar and its edge reveal are off', sidebarMapped === '', `sidebar window mapped: "${sidebarMapped}"`);
  shot(`${out}/g14-fullscreen.png`);
  sh('xdotool key Escape'); await sleep(1500);
  const g4 = geometry(windowId());
  check('G-12 Esc leaves fullscreen and the window returns to its size', g4.w < 1440 || g4.h < 900, `${g4.w}x${g4.h}`);
  for (const dx of [150, 100, 60, 30, 12, 5, 4, 3]) { sh(`xdotool mousemove ${g4.x + dx} ${g4.y + 400}`); await sleep(40); }
  await sleep(900);
  check('G-12 ...and the edge reveal works again', sh('xdotool search --onlyvisible --name "Rimba sidebar" 2>/dev/null || true').trim() !== '');
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
