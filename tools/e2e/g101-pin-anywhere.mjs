// G-101: Ctrl+S pins or unpins the sidebar wherever the keyboard is: a page, its fields and
// frames, a page that uses Ctrl+S itself, Settings, the Box, the address bar, no tab at all.
//   tools/e2e/run.sh g101-pin-anywhere.mjs     (needs `just build`)
import { sleep, sh, cdp, bridge, until, serve, startRimba, stopRimba, sidebarTabs, mainWin, geometry, click, logText, check, results } from './lib.mjs';

const PORT = 8979;
const html = (b) => (_q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end(b); };
const srv = serve(PORT, {
  '/a.html': html('<!doctype html><title>A</title><body style="margin:0;height:100vh"><input id=i style="position:fixed;left:60%;top:20%;width:200px;height:40px"><iframe src="/f.html" style="position:fixed;left:55%;top:50%;width:300px;height:200px"></iframe>'),
  '/f.html': html('<!doctype html><title>F</title><body style="margin:0"><textarea style="width:280px;height:180px"></textarea>'),
  '/own.html': html('<!doctype html><title>Own</title><body>own<script>addEventListener("keydown", e => { if (e.ctrlKey && e.key === "s") { e.preventDefault(); e.stopImmediatePropagation(); document.title = "page took it"; } }, true)</script>'),
});
const h = startRimba({ args: [`http://localhost:${PORT}/a.html`] });
const pinned = () => { const m = [...logText(h).matchAll(/\[sidebar\] pinned=(true|false)/g)]; return m.at(-1)?.[1] ?? 'none'; };
const count = () => [...logText(h).matchAll(/\[sidebar\] pinned=/g)].length;
const g = () => geometry(mainWin());
const at = async (x, y) => { const b = g(); await click(b.x + b.w * x, b.y + b.h * y); await sleep(500); };
async function twice(where) {
  for (const n of ['first', 'second']) {
    const c = count();
    sh('xdotool key ctrl+s');
    const ok = await until(() => count() > c, 'a change', 2500).catch(() => false);
    await sleep(900);
    check(`Ctrl+S (${n}) ${where}`, !!ok && count() === c + 1, `changes ${count() - c}, pinned ${pinned()}`);
  }
}
try {
  await until(async () => (await sidebarTabs()).length === 1, 'the page', 30000); await sleep(2500);
  await twice('right after the start, nothing clicked');
  await at(0.75, 0.4); await twice('on a page');
  await at(0.66, 0.24); await twice('in a field of a page');
  await at(0.65, 0.6); await twice('in a frame of a page');
  await bridge('tab.open', { url: `http://localhost:${PORT}/own.html` }); await sleep(2000);
  await twice('on a page that uses Ctrl+S, not clicked');
  await at(0.75, 0.4); await twice('on a page that uses Ctrl+S');
  sh('xdotool key ctrl+Tab'); await sleep(900); await twice('after Ctrl+Tab');
  await bridge('settings.open'); await sleep(1500); await twice('in Settings, just opened');
  await at(0.7, 0.5); await twice('in Settings, clicked');
  await bridge('settings.close', { back: '1' }); await sleep(900); await twice('back from Settings');
  sh('xdotool key ctrl+b'); await sleep(1500); await twice('in the Box');
  sh('xdotool key ctrl+b'); await sleep(1000); await twice('back from the Box');
  sh('xdotool key ctrl+t'); await sleep(1200); await twice('in the address bar'); sh('xdotool key Escape'); await sleep(700);
  await twice('after the address bar');
  for (let i = 0; i < 4 && (await sidebarTabs()).length; i++) { sh('xdotool key ctrl+w'); await sleep(900); }
  if ((await sidebarTabs()).length === 0) await twice('with no tab open');
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
