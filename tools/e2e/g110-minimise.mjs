// Minimised and back, in every order with maximised: the page and the sidebar are in their places,
// drawn, and the page still repaints. On Linux the window manager is run.sh's openbox. On Windows
// also at 150%, with the system's animations on as on a person's own computer, and with pictures of
// the moment the window comes back.
//   SHOTS=<dir> tools/e2e/run.sh g110-minimise.mjs
import { mkdtempSync, mkdirSync } from 'node:fs';
import { createServer } from 'node:http';
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, named, shot, until, startRimba, stopRimba, sidebarTabs, logText, check, results, TMP, WIN } from './lib.mjs';

const OUT = process.env.SHOTS || join(TMP, 'g110');
mkdirSync(OUT, { recursive: true });
const PORT = 8210;
const server = createServer((req, res) => {
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end('<title>Page</title><body style="margin:0;height:3000px;background:#ff00ff">');
}).listen(PORT, '127.0.0.1');
let h, win, n = 0, S = 1;
const PASSES = WIN ? [1, 1.5] : [1];
const near = (a, b, by) => a.every((v, i) => Math.abs(v - b[i]) <= by);
const pixels = (path, at) => {
  const pts = at.map((p) => p.map(Math.round));
  if (WIN) return sh(`xdotool pixels ${path} ${pts.map((p) => p.join(',')).join(' ')}`).split('\n').map((v) => v.trim().toLowerCase());
  return sh(`magick ${path} -depth 8 -format '${pts.map(([x, y]) => `%[hex:p{${x},${y}}]`).join(' ')}' info:`).split(' ').map((v) => v.slice(0, 6).toLowerCase());
};
const info = () => (WIN ? JSON.parse(sh(`xdotool info ${win}`)) : { zoomed: /MAXIMIZED_HORZ/.test(sh(`xprop -id ${win} _NET_WM_STATE`)), iconic: /HIDDEN/.test(sh(`xprop -id ${win} _NET_WM_STATE`)) });

let colour = 0;
/** The window as a person sees it: where the page and the sidebar are, and that both are drawn. */
async function look(what, pinned = true) {
  // A colour the page has not had: it shows only when the page paints now.
  const c = ['ff00ff', '00ffff', 'ffff00', '00ff00'][++colour % 4];
  await cdp(`localhost:${PORT}`, `document.body.style.background = '#${c}'; document.visibilityState`).then((v) => v !== 'visible' && check(`${what}: the page knows it is seen`, false, v));
  await sleep(700);
  if (S > 1) what = `${S * 100}%: ${what}`;
  const g = geometry(win);
  const path = join(OUT, `${String(++n).padStart(2, '0')}-${what.replace(/\W+/g, '-').toLowerCase()}.png`);
  await shot(path);
  const side = Math.round(Math.min(320, Math.max(240, Math.floor(g.w / S / 5))) * S);
  const left = pinned ? g.x + side + 16 * S : g.x + 8 * S, right = g.x + g.w - 8 * S, bottom = g.y + g.h - 8 * S;
  const mid = g.y + g.h / 2, x = (left + right) / 2;
  const page = pixels(path, [[left + 4, mid], [right - 4, mid], [x, g.y + 12 * S], [x, bottom - 4], [x, mid]]);
  let ok = page.every((p) => p === c), more = '';
  if (pinned) {
    const s = named('Rimba sidebar') ? geometry(named('Rimba sidebar')) : { x: 0, y: 0, w: 0, h: 0 };
    // Its rows and buttons: a blank one has one colour.
    const seen = new Set(pixels(path, Array.from({ length: 260 }, (_, i) => [g.x + (20 + (i % 26) * 8) * S, g.y + (22 + Math.floor(i / 26) * 26) * S])));
    ok &&= near([s.x, s.y, s.w, s.h], [g.x + 8 * S, g.y + 8 * S, side, g.h - 16 * S], S > 1 ? 2 : 1) && seen.size >= 5 && !seen.has(c);
    more = ` sidebar ${s.x},${s.y} ${s.w}x${s.h}, ${seen.size} colours`;
  }
  check(`${what}: the page and the sidebar are in place and drawn`, ok, `window ${g.x},${g.y} ${g.w}x${g.h}${more} page ${page.join(' ')} (want ${c})`);
}
const minimise = async () => { await bridge('window.min'); await sleep(1100); if (!info().iconic) check('it is minimised', false); };
/** The taskbar's click. */
const back = async () => {
  const film = Array.from({ length: 5 }, (_, i) => join(OUT, `back-${S * 100}-${n}-${i}.png`));
  // The pointer in the middle of the screen, over the page: on the address field its colour changes.
  if (WIN) move(800, 450);
  // In one go: starting a program takes longer than the window needs to come back.
  if (WIN) { sh(`xdotool restore ${win} ${film.slice(0, 4).map((f) => `shotnow ${f}`).join(' ')}`); await sleep(500); }
  sh(`xdotool windowactivate ${win}`); await sleep(900);
  if (WIN) together(film);
};
/** The window came back in one piece: in no picture is the sidebar there without the page, or the page without it. */
function together(film) {
  shot(film[4]);
  const g = geometry(win), s = named('Rimba sidebar') && geometry(named('Rimba sidebar'));
  if (!s) return;
  const x = s.x + s.w + 24 * S, area = { sidebar: [s.w, s.h, s.x, s.y], page: [g.x + g.w - 24 * S - x, g.h - 48 * S, x, g.y + 24 * S] };
  // How much of an area differs from the picture taken once all is still: an empty strip instead of the sidebar is over 5 %.
  const differs = (f, [w, h, l, t]) => {
    const crop = `${Math.round(w)}x${Math.round(h)}+${Math.round(l)}+${Math.round(t)}`;
    const r = spawnSync('magick', ['compare', '-metric', 'AE', '-fuzz', '1%', '(', f, '-crop', crop, '+repage', ')', '(', film[4], '-crop', crop, '+repage', ')', 'null:'], { encoding: 'utf8' });
    // The count of differing pixels, in brackets where ImageMagick puts its own scale first; some print the share there.
    const v = parseFloat(/\(([\d.e+-]+)\)/.exec(r.stderr)?.[1] ?? r.stderr);
    return v <= 1 ? v : v / (w * h);
  };
  const seen = film.slice(0, 4).map((f) => [differs(f, area.sidebar), differs(f, area.page)]);
  const ok = seen.every(([a, b]) => (a < 0.02) === (b < 0.02));
  check(`${S * 100}%, ${n}: the sidebar and the page come back together`, ok, seen.map((p) => p.map((d) => `${(d * 100).toFixed(1)}%`).join('/')).join(' '));
}
const max = async (on) => { if (info().zoomed !== on) { await bridge('window.max'); await sleep(900); } if (info().zoomed !== on) check(`it is ${on ? '' : 'not '}maximised`, false); };
/** Maximised straight from the taskbar's menu, while it is minimised. */
const maxFromTaskbar = async () => { sh(`xdotool zoom ${win}`); await sleep(400); sh(`xdotool windowactivate ${win}`); await sleep(1100); };

for (S of PASSES) try {
  if (WIN) console.log(sh('xdotool animations on'));
  h = startRimba({ data: mkdtempSync(join(TMP, 'rimba-g110-')), args: [...(S > 1 ? [`--force-device-scale-factor=${S}`] : []), `http://localhost:${PORT}/`] });
  await until(async () => (await sidebarTabs())?.length === 1, 'the first tab', 40000);
  await sleep(1500);
  win = mainWin();
  await bridge('settings.set', { key: 'theme', value: 'light' });
  await bridge('sidebar.pin', { on: '1' }); await sleep(600);
  sh(`xdotool windowmove ${win} 200 60 windowsize ${win} 1000 640`); await sleep(700);
  await look('at rest');
  await minimise(); await back(); await look('minimised and back');
  await max(true); await look('then maximised');
  await minimise(); await back(); await look('maximised, minimised and back');
  if (WIN) check('it came back maximised', info().zoomed);
  await minimise(); await back(); await look('and once more');
  await max(false); await look('then restored');
  if (WIN) {
    await minimise(); await maxFromTaskbar(); await look('minimised, then maximised at once');
    await max(false); await look('restored after that');
    for (const [what, away, again] of [
      ['Win+D and again', 'super+d', 'super+d'], ['Win+M and Win+Shift+M', 'super+m', 'super+shift+m'],
    ]) for (const on of [false, true]) {
      await max(on);
      sh(`xdotool key ${away}`); await sleep(1300); sh(`xdotool key ${again}`); await sleep(1300);
      await look(`${on ? 'maximised, ' : ''}${what}`);
    }
    await max(true); sh('xdotool key super+Down'); await sleep(900); sh('xdotool key super+Down'); await sleep(1100);
    if (info().iconic) { sh('xdotool key super+Up'); await sleep(1100); if (info().iconic) await back(); }
    sh('xdotool key Escape'); await sleep(300); await look('Win+Down twice, Win+Up');
  }
  await bridge('sidebar.pin', { on: '0' }); await max(true);
  { const g = geometry(win); move(g.x + g.w / 2, g.y + g.h / 2); } await sleep(900);
  await look('sidebar hidden, maximised', false);
  await minimise(); await back(); await look('sidebar hidden, maximised, minimised and back', false);
  await bridge('sidebar.pin', { on: '1' }); await sleep(600);
  // Long enough for Chromium to put a page nobody sees to rest.
  await minimise(); await sleep(12000); await back(); await look('minimised for a while');
  check('nothing panicked', !/panicked at/.test(logText(h)));
} catch (e) { check('g110 ran to the end', false, `${e.message} ${(e.stack || '').split('\n')[1] || ''}`); } finally {
  await stopRimba(h);
}
server.close();
process.exit(results.some((r) => !r.ok) ? 1 : 0);
