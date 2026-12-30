// G-103: the picture a saved page gets: its og:image when that is about this page, else the main
// picture in view (Pinterest's own share picture for a pin, a page reached without a load).
//   tools/e2e/run.sh g103-page-picture.mjs     (needs `just build`)
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, bridge, until, serve, startRimba, stopRimba, sidebarTabs, dbRows, makePng, TMP, check, results } from './lib.mjs';

const PORT = 8981, B = `http://localhost:${PORT}`;
const pics = { og: '240x126', main: '500x400', small: '210x130', share: '300x157', logo: '220x220' };
for (const [n, size] of Object.entries(pics)) makePng(join(TMP, `g103-${n}.png`), size, 'red', 'blue');
const png = (n) => (_q, r) => { r.writeHead(200, { 'content-type': 'image/png' }); r.end(readFileSync(join(TMP, `g103-${n}.png`))); };
const page = (head, body = '<img src="/small.png" width=210 height=130><img src="/main.png" width=500 height=400>') => (_q, r) => { r.writeHead(200, { 'content-type': 'text/html' }); r.end(`<!doctype html><title>P</title>${head}<body style="margin:300px 0 0 300px">${body}`.replace('margin:300px 0 0 300px', 'margin:20px')); };
const og = (p) => `<meta property="og:image" content="${p}">`, at = (p) => `<meta property="og:url" content="https://elsewhere.test${p}">`;
const srv = serve(PORT, {
  '/og.png': png('og'), '/main.png': png('main'), '/small.png': png('small'), '/images/facebook_share_image.png': png('share'), '/site-logo.png': png('logo'),
  '/post': page(og('/og.png')),
  '/named': page(og('/og.png') + at('/named/')),
  '/pin/1': page(og('/images/facebook_share_image.png')),
  '/other': page(og('/og.png') + at('/')),
  '/logo-only': page(og('/site-logo.png'), '<img src="/small.png" width=60 height=40>text'),
  '/none': page('', 'text'),
});
const h = startRimba({ args: [`${B}/post`] });
const size = () => { const r = dbRows(h.data, 'SELECT url, image FROM box_items ORDER BY id DESC LIMIT 1')[0]; return [r?.[0], r?.[1] ? sh(`magick identify -format %wx%h '${join(h.data, 'rimba/box', r[1])}[0]'`) : 'none']; };
const count = () => dbRows(h.data, 'SELECT COUNT(*) FROM box_items')[0][0];
async function saved(what, url, want) {
  const n = count(); sh('xdotool key ctrl+d');
  await until(() => count() > n, 'the save', 6000).catch(() => {}); await sleep(500);
  const [u, s] = size(); check(what, u === B + url && s === want, `${u} ${s} (want ${want})`);
  await sleep(1500);
}
const go = async (p) => { await bridge('tab.open', { url: B + p }); await sleep(1800); };
try {
  await until(async () => (await sidebarTabs()).length === 1, 'the page', 30000); await sleep(2000);
  await saved('a page with its own og:image gets that', '/post', pics.og);
  await cdp(`${B}/post`, `history.pushState({}, '', '/post/two')`); await sleep(400);
  await saved('a page reached without a load gets its main picture, not the first page\'s', '/post/two', pics.main);
  await go('/named'); await saved('og:url naming this page on another host: its og:image', '/named', pics.og);
  await go('/pin/1'); await saved('the site\'s share picture gives way to the picture in view', '/pin/1', pics.main);
  await go('/other'); await saved('og:url naming another page: the picture in view', '/other', pics.main);
  await go('/logo-only'); await saved('no main picture: the site\'s logo is still used', '/logo-only', pics.logo);
  await go('/none'); await saved('no picture at all: saved without one', '/none', 'none');
} catch (e) { check('ran to the end', false, String(e)); } finally { await stopRimba(h); srv.close(); }
process.exit(results.every((r) => r.ok) ? 0 : 1);
