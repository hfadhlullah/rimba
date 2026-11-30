// G-71: a link saved to the Box gets the picture its page shows when shared (og:image).
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, startRimba, stopRimba, until, serve, webPages, bridge, dbRows, makePng, TMP, check, results } from './lib.mjs';

const PORT = 8971;
const png = join(TMP, `g71-${process.pid}.png`);
makePng(png, '400x240', 'red', 'blue');
const html = (head) => (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(`<html><head>${head}</head><body>x</body></html>`); };
const srv = serve(PORT, {
  '/t.html': html('<title>T</title>'),
  '/post.html': html(`<title>Post</title><meta property="og:image" content="/pic.png?a=1&amp;b=2">`),
  '/bare.html': html('<title>Bare</title>'),
  '/pic.png': (_q, res) => { res.writeHead(200, { 'content-type': 'image/png' }); res.end(readFileSync(png)); },
});
const h = startRimba({ args: [`http://localhost:${PORT}/t.html`] });
const rows = () => dbRows(h.data, 'SELECT url, image FROM box_items ORDER BY id');
try {
  await until(async () => (await webPages()).length === 1, 'page', 30000);
  await sleep(1500);
  await bridge('drop.item', { kind: 'link', data: `http://localhost:${PORT}/post.html`, title: 'A post' });
  await until(() => rows().some((r) => r[0].endsWith('/post.html')), 'post saved', 10000);
  await bridge('drop.item', { kind: 'link', data: `http://localhost:${PORT}/bare.html`, title: 'Bare' });
  await until(() => rows().some((r) => r[0].endsWith('/bare.html')), 'bare saved', 10000);
  const r = rows();
  const post = r.find((x) => x[0].endsWith('/post.html'));
  const bare = r.find((x) => x[0].endsWith('/bare.html'));
  check('G-71 a link to a page with og:image is saved with that picture', !!post?.[1], JSON.stringify(post));
  check('G-71 a page with no picture is saved bare', bare && !bare[1], JSON.stringify(bare));
  check('G-71 the picture was fetched (query kept)', srv.log.some((u) => u === '/pic.png?a=1&b=2'), srv.log.join(' '));
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
