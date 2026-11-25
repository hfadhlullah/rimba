// Tab icons: a page's favicon (an ordinary PNG over http) is fetched by Rust and shown in the tab
// row as a data: URL; a page without one keeps the letter glyph.
import { sleep, cdp, startRimba, stopRimba, until, serve, webPages, sidebarTabs, check, bridge } from './lib.mjs';
const srv = serve(8130);
const h = startRimba({ args: ['http://localhost:8130/favicon-test.html'] });
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  await sleep(3000);
  const t = await sidebarTabs();
  const src = await cdp('#sidebar', "document.querySelector('.tab__fav')?.getAttribute('src')?.slice(0, 30) ?? null");
  check('a favicon is shown in the tab row as a data: URL (the sidebar loads nothing from the web)', t[0].fav && src?.startsWith('data:image/png;base64,'), String(src));
  await bridge('tab.open', { url: 'http://localhost:8130/tab-page.html?name=Plain' }); await sleep(2500);
  const t2 = await sidebarTabs();
  check('a page without an icon keeps the letter glyph', t2.length === 2 && !t2[1].fav);
  check('the icon survives in the first row after a switch', (await sidebarTabs())[0].fav);
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
