// Windows: what is dragged out of a page, and a file from another program, lands in the Box when it
// is let go on the Save zone: selected text, a link, a picture, a picture inside a link, a file.
// The zone shows while a drag goes on and leaves when it ends anywhere else. On GitHub (or with LIVE=1) also from
// Google's results and YouTube's (they need the internet, and can ask a data centre for a captcha:
// that is told, not counted as a failure). On X11 g07, g47 and g51 cover the same.
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, sh, move, cdp, bridge, mainWin, geometry, named, shot, until, startRimba, stopRimba, sidebarTabs, dbRows, logText, check, results, ROOT, TMP } from './lib.mjs';

const OUT = process.env.SHOTS || TMP;
const PORT = 8436;
const png = readFileSync(join(ROOT, 'assets/icons/hicolor/256x256/apps/rimba.png'));
const at = (y) => `style="position:absolute;left:40px;top:${y}px"`;
const server = createServer((req, res) => {
  if (req.url.startsWith('/pic')) { res.writeHead(200, { 'content-type': 'image/png' }); return res.end(png); }
  res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
  res.end(req.url.startsWith('/video') ? '<title>The video</title>The video' : `<!doctype html><title>Drags</title><body style="margin:0;font:20px sans-serif">
<p id=text ${at(20)}>Words to keep — é, 森林</p>
<a id=link href="/video?v=1" ${at(100)}>a link to keep</a>
<img id=pic src="/pic.png" alt="A forest" width=160 height=160 ${at(150)}>
<a href="/video?v=2" ${at(340)}><img id=thumb src="/pic2.png" alt="A thumbnail" width=160 height=120></a>
<script>window.__ends=0;addEventListener('dragend',()=>window.__ends++);</script>`);
}).listen(PORT, '127.0.0.1');
const data = mkdtempSync(join(TMP, 'rimba-w09-'));
const h = startRimba({ data, args: [`http://localhost:${PORT}/`], env: { RIMBA_DEBUG_DND: '1' } });

let win;
const page = () => { const s = geometry(named('Rimba sidebar')); return { x: s.x + s.w + 8, y: s.y }; };
const zoneAt = () => { const g = geometry(win); return { x: g.x + g.w - 70, y: g.y + Math.round(g.h / 2) }; };
const items = () => dbRows(data, 'select kind, title, url, text from box_items order by id').map((r) => r.map((v) => v ?? ''));
const go = async (a, b, steps = 20) => { for (let i = 1; i <= steps; i++) { move(Math.round(a.x + ((b.x - a.x) * i) / steps), Math.round(a.y + ((b.y - a.y) * i) / steps)); await sleep(45); } };
/** The middle of what `expr` finds in the page `tab`, on the screen. */
const spot = async (tab, expr) => {
  const r = await cdp(tab, `(() => { const e = ${expr}; if (!e) return null; const r = e.getBoundingClientRect(); return [r.x + Math.min(r.width / 2, 60), r.y + r.height / 2]; })()`);
  if (!r) return null;
  const p = page();
  return { x: p.x + r[0], y: p.y + r[1] };
};
/** Carry it to the zone and let go; gives whether the zone showed and what is new in the Box. */
async function carry(from, name, wait = 0) {
  const before = items().length, to = zoneAt();
  move(from.x, from.y); await sleep(250);
  sh('xdotool mousedown 1'); await sleep(200);
  if (wait) { await go(from, { x: from.x + 120, y: from.y + 30 }, 6); await sleep(wait); }
  await go(from, to);
  await sleep(500);
  const zone = !!named('Rimba drop zone');
  shot(join(OUT, `${name}.png`));
  sh('xdotool mouseup 1');
  await until(() => items().length > before, 'the item', 6000).catch(() => {});
  await sleep(900);
  return { zone, gone: !named('Rimba drop zone'), added: items().slice(before) };
}
const select = (tab, expr) => cdp(tab, `(() => { const e = ${expr}; const r = document.createRange(); r.selectNodeContents(e); getSelection().removeAllRanges(); getSelection().addRange(r); })()`);
const one = (name, r, good) => check(name, r.zone && r.gone && r.added.length === 1 && good(r.added[0]), `zone ${r.zone ? 'shown' : 'hidden'}${r.gone ? '' : ', stayed'}, saved ${JSON.stringify(r.added).slice(0, 300)}`);

try {
  await until(async () => (await sidebarTabs())?.length === 1, 'the first tab', 40000);
  win = mainWin();
  sh(`xdotool windowmove ${win} 150 60 windowsize ${win} 1150 720`);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1500);
  const tab = `localhost:${PORT}`, el = (id) => `document.getElementById('${id}')`;

  await select(tab, el('text'));
  one('selected text is kept as a quote', await carry(await spot(tab, el('text')), 'text'), (i) => i.join(' ').includes('Words to keep — é, 森林'));
  await cdp(tab, 'getSelection().removeAllRanges()');
  one('a link is kept as a link', await carry(await spot(tab, el('link')), 'link'), (i) => i[0] === 'link' && i[2].endsWith('/video?v=1'));
  one('a picture is kept as a picture', await carry(await spot(tab, el('pic')), 'picture'), (i) => i[0] === 'image');
  one('a picture inside a link is kept as the link', await carry(await spot(tab, el('thumb')), 'thumbnail'), (i) => i[0] === 'link' && i[2].endsWith('/video?v=2'));

  one('a slow drag still finds the zone', await carry(await spot(tab, el('link')), 'slow', 9000), (i) => i[0] === 'link');

  // ---- let go on the page: nothing saved, the zone goes
  { const n = items().length, from = await spot(tab, el('link')), p = page();
    move(from.x, from.y); await sleep(250); sh('xdotool mousedown 1'); await sleep(200);
    await go(from, { x: p.x + 420, y: p.y + 420 }); const shown = !!named('Rimba drop zone');
    sh('xdotool mouseup 1'); await sleep(1500);
    check('let go on the page, the zone shows and leaves, nothing is saved', shown && !named('Rimba drop zone') && items().length === n, `shown ${shown}, now ${named('Rimba drop zone') || 'gone'}, ${items().length - n} saved`); }
  // ---- over the zone and back out, then let go: nothing saved, and the page is well
  { const n = items().length, from = await spot(tab, el('link')), p = page();
    move(from.x, from.y); await sleep(250); sh('xdotool mousedown 1'); await sleep(200);
    await go(from, zoneAt()); await go(zoneAt(), { x: p.x + 420, y: p.y + 420 }, 10);
    sh('xdotool mouseup 1'); await sleep(1500);
    check('over the zone and back out saves nothing', items().length === n && !named('Rimba drop zone') && (await cdp(tab, '1+1')) === 2, `${items().length - n} saved`); }

  // ---- a file from another program
  { const file = join(data, 'dragged é.txt'); writeFileSync(file, 'from the desktop');
    const src = spawn('xdotool', ['filesource', file, '20', '300', '20']); let said = ''; src.stdout.on('data', (d) => (said += d)); await sleep(1800);
    const r = await carry({ x: 60, y: 330 }, 'file'); src.kill();
    one('a file from another program is kept', r, (i) => i[0] === 'file' && i[1] === 'dragged é.txt');
    check('the other program is told it was a copy', /Copy/.test(said), said.trim()); }

  if (process.env.LIVE || process.env.GITHUB_ACTIONS) {
    /** A real site: its page, once what is to be dragged is there; null (told, not failed) if it asks for a captcha. */
    const open = async (name, url, host, ready) => {
      await bridge('tab.open', { url }); await sleep(5000);
      for (let i = 0; i < 2; i++) { await cdp(host, `[...document.querySelectorAll('button')].find(b => /^(Reject all|Accept all|Alles afwijzen|Alle ablehnen)$/.test(b.innerText.trim()))?.click()`).catch(() => {}); await sleep(2500); }
      const ok = await until(() => cdp(host, `!!(${ready})`), name, 15000).catch(() => false);
      if (!ok) { shot(join(OUT, `${name}-not-there.png`)); console.log(`SKIPPED ${name}: ${await cdp(host, 'location.href + " | " + document.body.innerText.slice(0, 200)').catch((e) => e.message)}`); }
      return ok;
    };
    const G = `[...document.querySelectorAll('a h3')].find(e => e.getBoundingClientRect().height && /^https?:/.test(e.closest('a').href))`;
    if (await open('google', 'https://www.google.com/search?q=rainforest&hl=en', 'google.', G)) {
      await cdp('google.', `${G}.scrollIntoView({ block: 'center' })`); await sleep(1200);
      one('Google: a result is kept as a link', await carry(await spot('google.', G), 'google-result'), (i) => i[0] === 'link' && /^https?:/.test(i[2]));
      // Some text of a result or of the overview, in view.
      const T = `[...document.querySelectorAll('#search span, #search div, #rso div')].find(e => { const r = e.getBoundingClientRect(); return !e.children.length && e.innerText?.length > 40 && r.height && r.y > 120 && r.y < 550 && r.x < 600; })`;
      if (await cdp('google.', `!!${T}`)) { await select('google.', T); one('Google: selected text is kept as a quote', await carry(await spot('google.', T), 'google-text'), (i) => i.join('').length > 10); }
    }
    const I = `[...document.querySelectorAll('img')].find(e => { const r = e.getBoundingClientRect(); return r.width > 90 && r.height > 90 && r.y > 150 && r.y < 500 && r.x < 700; })`;
    if (await open('google-images', 'https://www.google.com/search?q=rainforest&hl=en&udm=2', 'udm=2', I))
      one('Google Images: a picture is kept', await carry(await spot('udm=2', I), 'google-picture'), (i) => i[0] === 'image' || i[0] === 'link');
    const V = `[...document.querySelectorAll('ytd-video-renderer a#thumbnail img, ytd-video-renderer a[href^="/watch"] img')].find(e => { const r = e.getBoundingClientRect(); return r.width > 90 && r.y > 60 && r.y < 550; })`;
    if (await open('youtube', 'https://www.youtube.com/results?search_query=rainforest', 'youtube.', V)) {
      one('YouTube: a video is kept as its link', await carry(await spot('youtube.', V), 'youtube-video'), (i) => i[0] === 'link' && /youtube\.com\/(watch|shorts)/.test(i[2]));
      const N = `[...document.querySelectorAll('ytd-video-renderer a#video-title')].find(e => { const r = e.getBoundingClientRect(); return r.height && r.y > 60 && r.y < 550; })`;
      one('YouTube: a title is kept as its link', await carry(await spot('youtube.', N), 'youtube-title'), (i) => i[0] === 'link' && /youtube\.com\/(watch|shorts)/.test(i[2]));
    }
  }
} catch (e) { check('w09 ran to the end', false, e.message); try { shot(join(OUT, 'error.png')); } catch {} } finally {
  sh('xdotool mouseup 1');
  if (results.some((r) => !r.ok)) console.log((logText(h).match(/\[(xdnd|drop|box)\].*/g) || []).slice(-60).join('\n'));
  await stopRimba(h);
  server.close();
}
process.exit(results.some((r) => !r.ok) ? 1 : 0);
