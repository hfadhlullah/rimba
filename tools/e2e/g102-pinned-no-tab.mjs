// G-102: the sidebar pinned and no tab open: the Box and Settings lie beside the sidebar, not
// under it, also when the sidebar is pinned or unpinned over them.
//   tools/e2e/run.sh g102-pinned-no-tab.mjs     (needs `just build`; shots in $SHOTS when set)
import { sleep, sh, cdp, bridge, until, startRimba, stopRimba, sidebarTabs, mainWin, geometry, check, results } from './lib.mjs';

const h = startRimba({ args: ['data:text/html,<title>T</title>'] });
const win = (name) => sh(`xdotool search --onlyvisible --name "^${name}$" 2>/dev/null || true`).split('\n').filter(Boolean)[0];
const flat = () => cdp('#sidebar', `document.querySelector('.side').classList.contains('is-flat')`);
const shot = (n) => { if (process.env.SHOTS) sh(`magick import -window root ${process.env.SHOTS}/${n}.png`); };
/** Where the panel `name` starts, from the window's left edge, and where the sidebar ends. */
const edges = (name) => { const m = geometry(mainWin()), s = geometry(win('Rimba sidebar')), p = geometry(win(name)); return { panel: p.x - m.x, right: m.x + m.w - p.x - p.w, side: s.x + s.w - m.x }; };
try {
  await until(async () => (await sidebarTabs()).length === 1, 'the tab', 30000); await sleep(1500);
  await bridge('sidebar.pin', { on: '1' }); await sleep(900);
  sh('xdotool key ctrl+w'); await until(async () => (await sidebarTabs()).length === 0, 'no tab', 5000); await sleep(900);
  check('no tab: the sidebar floats', (await flat()) === false);
  for (const [name, key] of [['Rimba Box', 'ctrl+b'], ['Rimba Settings', 'ctrl+comma']]) {
    sh(`xdotool key ${key}`); await until(() => win(name), name, 5000); await sleep(900); shot(name.slice(6).toLowerCase());
    const e = edges(name);
    check(`${name} is beside the pinned sidebar`, e.panel >= e.side && e.right === 8 && await flat(), JSON.stringify(e));
    sh('xdotool key ctrl+s'); await sleep(1300);
    const m = geometry(mainWin()), p = geometry(win(name));
    check(`...takes the whole window unpinned`, p.x === m.x && p.w === m.w, JSON.stringify(p));
    sh('xdotool key ctrl+s'); await sleep(1300);
    const again = edges(name);
    check(`...and is beside it again pinned`, again.panel >= again.side, JSON.stringify(again));
    sh(`xdotool key ${key}`); await sleep(900);
    check(`${name} closed: the sidebar floats again`, !win(name) && (await flat()) === false);
  }
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
