// The Box opens what a card points to (user report on 7584ad8: "Open reddit.com" in the picture
// viewer did nothing). Real clicks (xdotool) on the off-screen Box panel:
//   B1 a picture saved from a page keeps that page's address
//   B2 in the picture viewer, "Open <host>" opens the page as the shown tab and the Box closes
//   B3 a click on a link card opens it as the shown tab and the Box closes
//   B4 a click on a page card opens it as the shown tab and the Box closes
// Usage: node g63-box-open.mjs     (see run.sh; needs `just build`)
import { mkdtempSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, click, check, results, startRimba, stopRimba, until, serve, bridge, sidebarTabs, rustTabs, attach, screenOfEl, boxWin, dbRows, makePng, TMP } from './lib.mjs';

const PORT = 8164;
const assets = mkdtempSync(join(TMP, 'rimba-g63-assets-'));
makePng(join(assets, 'pic.png'), '240x160', '#9fd8a1', '#2f7d4f');
const page = (req, res) => {
  const n = new URL(req.url, 'http://x').searchParams.get('name');
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(`<!doctype html><meta charset=utf-8><title>Page ${n}</title><body><h1>Page ${n}</h1>`);
};
const srv = serve(PORT, { '/p.html': page });
const url = (n) => `http://localhost:${PORT}/p.html?name=${n}`;
const data = mkdtempSync(join(TMP, 'rimba-g63-'));
const items = () => dbRows(data, 'SELECT id, kind, title, url FROM box_items ORDER BY id');
const du = `data:image/png;base64,${readFileSync(join(assets, 'pic.png')).toString('base64')}`;
const shown = async () => { const r = (await sidebarTabs()).find((t) => t.active); return r?.title; };
let h, bx;
const openBox = async () => { sh('xdotool key ctrl+b'); await until(() => boxWin(), 'the Box', 6000); await sleep(900); bx = await attach('#box'); };
const clickEl = async (sel) => { await until(() => bx.eval(`!!document.querySelector(${JSON.stringify(sel)})`), sel, 5000); const p = await screenOfEl(bx, boxWin(), sel); await click(p.x, p.y); };
const save = async (params) => { const n = items().length; await bridge('drop.item', params); await until(() => items().length === n + 1, 'a save', 8000); await sleep(500); };
try {
  h = startRimba({ data, args: [url('Source')] });
  await until(async () => (await sidebarTabs()).length === 1, 'the page', 30000);
  await sleep(2000);
  // Saved the way a drop on the Save zone saves: a picture from the shown page, a link, the page itself.
  await save({ kind: 'image', data: du, title: 'A picture from the source page' });
  await save({ kind: 'link', data: url('Linked'), title: 'A link' });
  await bridge('tab.open', { url: url('Saved') }); await sleep(1500);
  await bridge('cmd.action', { name: 'save' }); await until(() => items().some((r) => r[1] === 'page'), 'the page save', 8000); await sleep(800);
  await bridge('tab.activate', { id: String((await sidebarTabs()).find((t) => t.title === 'Page Source').id) }); await sleep(1000);
  const pic = items().find((r) => r[1] === 'image');
  check('B1 a picture saved from a page keeps the page\'s address', pic && pic[3] === url('Source'), JSON.stringify(pic));
  // Close the source tab, so opening the picture's page must make a new tab.
  sh('xdotool key ctrl+w'); await sleep(1200);

  // B2: the picture viewer's "Open <host>"
  await openBox();
  await clickEl(`.card[data-id="${pic[0]}"]`); await sleep(700);
  check('B2 setup: a click on the picture opens the viewer, with "Open localhost"', await bx.eval(`document.querySelector('.viewer__open')?.textContent.trim()`) === 'Open localhost', await bx.eval(`document.querySelector('.viewer__open')?.textContent`));
  const hit = await bx.eval(`(() => { const r = document.querySelector('.viewer__open').getBoundingClientRect(); const e = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2); window.__clicks = []; const f0 = window.fetch; window.fetch = (u, o) => { window.__clicks.push('fetch ' + String(u).slice(0, 60)); return f0(u, o); }; addEventListener('pointerdown', (ev) => window.__clicks.push('down ' + ev.target.className + ' ' + Math.round(ev.clientX) + ',' + Math.round(ev.clientY)), true); addEventListener('click', (ev) => window.__clicks.push('click ' + ev.target.className), true); return e?.className + ' at ' + Math.round(r.x + r.width / 2) + ',' + Math.round(r.y + r.height / 2); })()`);
  await clickEl('.viewer__open');
  await sleep(2000);
  console.log('   B2: element at the button:', hit, '| events:', JSON.stringify(await bx.eval('window.__clicks').catch(() => 'gone')));
  check('B2 "Open <host>" in the viewer opens the page as the shown tab and the Box closes', (await shown()) === 'Page Source' && !boxWin(), `shown ${await shown()}, Box ${boxWin() ? 'open' : 'closed'}, tabs ${JSON.stringify((await sidebarTabs()).map((t) => t.title))} ${JSON.stringify(rustTabs(h))}`);

  // B3: a link card
  await openBox();
  const link = items().find((r) => r[1] === 'link');
  await clickEl(`.card[data-id="${link[0]}"]`); await sleep(2000);
  check('B3 a click on a link card opens it as the shown tab and the Box closes', (await shown()) === 'Page Linked' && !boxWin(), `shown ${await shown()}, Box ${boxWin() ? 'open' : 'closed'}`);

  // B4: a page card
  const savedTab = (await sidebarTabs()).find((t) => t.title === 'Page Saved');
  await bridge('tab.close', { id: String(savedTab.id) }); await sleep(1000);
  await openBox();
  const pg = items().find((r) => r[1] === 'page');
  await clickEl(`.card[data-id="${pg[0]}"]`); await sleep(2000);
  check('B4 a click on a page card opens it as the shown tab and the Box closes', (await shown()) === 'Page Saved' && !boxWin(), `shown ${await shown()}, Box ${boxWin() ? 'open' : 'closed'}`);
} catch (e) {
  check('script error', false, e.stack);
} finally {
  if (h) await stopRimba(h);
  srv.close();
}
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
