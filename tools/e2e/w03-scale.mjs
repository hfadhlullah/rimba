// Windows: on a screen at 125%, 150% and 200% the panels are as big in scaled units as at 100%, what
// they draw fills them, and clicks and drags land where they should (tools/windows/e2e.ps1). The
// scale is Chromium's --force-device-scale-factor: the machine's own cannot be changed.
import { mkdtempSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, sh, move, click, cdp, bridge, mainWin, geometry, named, shot, until, startRimba, stopRimba, sidebarTabs, logText, check, results, TMP } from './lib.mjs';

const OUT = process.env.SHOTS || TMP;
const PORT = 8433;
const server = createServer((req, res) => {
  const n = new URL(req.url, 'http://x').searchParams.get('n');
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(`<!doctype html><title>Page ${n}</title><body style="margin:0;height:3000px;background:#ff00ff"><button id=b style="position:absolute;left:200px;top:180px;width:60px;height:24px" onclick="window.__hit=(window.__hit||0)+1">hit</button>
<script>addEventListener('contextmenu',e=>window.__menu=[e.clientX,e.clientY])</script>`);
}).listen(PORT, '127.0.0.1');
console.log(sh('xdotool resolution 1920 1080 || true'));
const near = (a, b, by) => Math.abs(a - b) <= by;
const inner = (view) => cdp(view, '[innerWidth, innerHeight, devicePixelRatio]');

for (const S of [1, 1.25, 1.5, 2]) {
  const tag = `${S * 100}%`;
  const data = mkdtempSync(join(TMP, 'rimba-w03-'));
  const h = startRimba({ data, args: [`--force-device-scale-factor=${S}`, `http://localhost:${PORT}/?n=A`] });
  const snap = (n) => shot(join(OUT, `${S * 100}-${n}.png`));
  // Units of the interface: the window is 850 x 480 of them at every scale.
  const px = (n) => Math.round(n * S);
  try {
    await until(async () => (await sidebarTabs())?.length === 1, 'the first tab', 40000);
    await sleep(2000);
    const win = mainWin();
    sh(`xdotool windowmove ${win} 60 30 windowsize ${win} ${px(850)} ${px(480)}`); await sleep(1200);
    await bridge('sidebar.pin', { on: '1' }); await sleep(1000);
    await bridge('tab.open', { url: `http://localhost:${PORT}/?n=B` }); await sleep(2200);
    const g = geometry(win), s = geometry(named('Rimba sidebar'));
    const [iw, ih, dpr] = await inner('#sidebar');
    check(`${tag}: the sidebar is 240 units wide, 8 in from the edges`, near(s.w / S, 240, 1) && near((s.x - g.x) / S, 8, 1) && near((g.h - s.h) / S, 16, 1.5), `${s.w}x${s.h} px at ${s.x - g.x},${s.y - g.y}`);
    check(`${tag}: its page fills it at that scale`, near(iw * S, s.w, 2 * S) && near(ih * S, s.h, 2 * S) && near(dpr, S, 0.01), `${iw}x${ih} at ${dpr}`);
    snap('sidebar');
    { const r = await cdp('#sidebar', `(() => { const r = [...document.querySelectorAll('.tabs [data-tab]')][0].getBoundingClientRect(); return [r.x + 40, r.y + r.height / 2, r.height]; })()`);
      await click(s.x + r[0] * S, s.y + r[1] * S); await sleep(1000);
      check(`${tag}: a click on the first row shows its tab`, (await sidebarTabs())[0].active, JSON.stringify(r)); }
    // The page card starts 8 units right of the sidebar.
    const page = { x: s.x + s.w + px(8), y: s.y };
    await click(page.x + 230 * S, page.y + 192 * S); await sleep(400);
    check(`${tag}: a click in the page lands where it should`, (await cdp('n=A', 'window.__hit')) === 1);
    { move(page.x + 300 * S, page.y + 60 * S); await sleep(200); sh('xdotool click 3');
      const id = await until(() => named('Rimba menu'), 'the page menu', 5000); await sleep(500);
      const m = geometry(id), [w] = await inner('#menu');
      check(`${tag}: the page menu opens at the pointer, as big as its page`, near(m.x, page.x + 302 * S, 3 * S) && near(m.y, page.y + 62 * S, 3 * S) && near(m.w, w * S, 2 * S) && m.w / S > 200, `${JSON.stringify(m)} pointer ${Math.round(page.x + 300 * S)},${Math.round(page.y + 60 * S)}`);
      snap('menu'); sh('xdotool key Escape'); await sleep(500); }
    sh('xdotool key ctrl+t');
    { const id = await until(() => named('Rimba command bar'), 'the command bar', 5000); await sleep(700);
      const c = geometry(id), want = Math.min(640, 850 - 240 - 24 - 48);
      const [w] = await inner('#cmdbar');
      check(`${tag}: the command bar is ${want} units wide in the middle of the card`, near(c.w / S, want, 2) && near(w * S, c.w, 2 * S) && near(c.x + c.w / 2, page.x + (g.x + g.w - px(8) - page.x) / 2, 3), JSON.stringify(c));
      const r = await cdp('#cmdbar', `(() => { const e = document.querySelector('input'); const r = e.getBoundingClientRect(); return [r.x + 30, r.y + r.height / 2]; })()`);
      sh('xdotool type --delay 15 -- "abc"'); await sleep(200); await click(c.x + r[0] * S, c.y + r[1] * S); await sleep(300);
      check(`${tag}: a click in its field keeps it open`, !!named('Rimba command bar') && (await cdp('#cmdbar', 'document.querySelector("input").value')) === 'abc');
      snap('command-bar'); sh('xdotool key Escape'); await sleep(600); }
    sh('xdotool key ctrl+d');
    { const id = await until(() => named('Rimba toast'), 'the toast', 5000); await sleep(600);
      const t = geometry(id), k = 56 * S, box = { x: t.x + k, y: t.y + k, w: t.w - 2 * k, h: t.h - 2 * k };
      check(`${tag}: the toast is 48 units high, 24 above the card's bottom`, near(box.h / S, 48, 1.5) && near((g.y + g.h - px(8) - box.y - box.h) / S, 24, 2), JSON.stringify(box));
      snap('toast'); }
    // Drag a row: the chip follows the pointer, 14 right of and 12 below it.
    { const r = await cdp('#sidebar', `(() => { const r = [...document.querySelectorAll('.tabs [data-tab]')][1].getBoundingClientRect(); return [r.x + 40, r.y + r.height / 2]; })()`);
      const a = [s.x + r[0] * S, s.y + r[1] * S], b = [page.x + 120 * S, page.y + 160 * S];
      move(...a); await sleep(200); sh('xdotool mousedown 1'); await sleep(150);
      for (let i = 1; i <= 14; i++) { move(a[0] + ((b[0] - a[0]) * i) / 14, a[1] + ((b[1] - a[1]) * i) / 14); await sleep(45); }
      await sleep(500); snap('drag');
      const f = named('Rimba flyer') && geometry(named('Rimba flyer')), z = named('Rimba drop zone') && geometry(named('Rimba drop zone'));
      sh('xdotool mouseup 1'); await sleep(900);
      const k = 56 * S;
      check(`${tag}: a dragged tab's chip is at the pointer`, f && near(f.x + k, b[0] + 14 * S, 4 * S) && near(f.y + k, b[1] + 12 * S, 4 * S) && near((f.w - 2 * k) / S, 240, 2), `${JSON.stringify(f)} pointer ${b.map(Math.round)}`);
      check(`${tag}: the Save zone is 120 units wide, 8 from the card's edge`, z && near((z.w - 2 * k) / S, 120, 2) && near((g.x + g.w - px(8) - (z.x + z.w - k)) / S, 8, 2), JSON.stringify(z)); }
    await bridge('settings.open'); await until(() => named('Rimba Settings'), 'Settings', 5000); await sleep(900);
    { const c = geometry(named('Rimba Settings')), [w, hh] = await inner('#settings');
      check(`${tag}: Settings fills the card`, near(c.x, page.x, 1) && near(c.x + c.w, g.x + g.w - px(8), 1) && near(w * S, c.w, 2 * S) && near(hh * S, c.h, 2 * S), `${JSON.stringify(c)} page ${w}x${hh}`);
      snap('settings'); }
    check(`${tag}: no panic in the log`, !/panicked at/.test(logText(h)));
  } catch (e) {
    check(`${tag}: script error`, false, `${e.message} ${(e.stack || '').split('\n')[1] || ''}`);
    try { snap('error'); } catch {}
  } finally {
    sh('xdotool mouseup 1 keyup ctrl');
    console.log(logText(h).split('\n').filter((l) => /scale|panicked/.test(l)).join('\n'));
    await stopRimba(h);
  }
}
sh('xdotool resolution 1440 900 || true');
server.close();
process.exit(results.some((r) => !r.ok) ? 1 : 0);
