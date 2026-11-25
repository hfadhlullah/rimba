// G-10 (measurable part): the tab row follows DESIGN.md: 40 px tall, 12 px inset, 16 px icon slot,
// 12 px gap, 28 px close button, 6 px right inset; the active row is on --chip with the small shadow.
import { sleep, cdp, startRimba, stopRimba, until, serve, webPages, sidebarTabs, check, bridge } from './lib.mjs';
const srv = serve(8130);
const h = startRimba({ args: ['http://localhost:8130/demo.html?t=Metrics'] });
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  await bridge('tab.open', { url: 'http://localhost:8130/demo.html?t=Second' }); await sleep(2500);
  const m = await cdp('#sidebar', `(() => { const row = document.querySelector('.tab.is-active'); const r = row.getBoundingClientRect(); const main = row.querySelector('.tab__main').getBoundingClientRect(); const icon = row.querySelector('.gl, .tab__fav').getBoundingClientRect(); const title = row.querySelector('.tab__t').getBoundingClientRect(); const x = row.querySelector('.tab__x').getBoundingClientRect(); const cs = getComputedStyle(row); return { h: r.height, iconLeft: icon.left - r.left, iconW: icon.width, gap: title.left - icon.right, closeW: x.width, closeRight: r.right - x.right, bg: cs.backgroundColor, shadow: cs.boxShadow }; })()`);
  console.log('   measured:', JSON.stringify(m));
  check('G-10 tab row is 40 px tall', m.h === 40, String(m.h));
  check('G-10 12 px inset, 16 px icon slot, 12 px gap', m.iconLeft === 12 && m.iconW === 16 && m.gap === 12, `inset ${m.iconLeft}, icon ${m.iconW}, gap ${m.gap}`);
  check('G-10 28 px close button, 6 px inset on the right', m.closeW === 28 && m.closeRight === 6, `close ${m.closeW}, right ${m.closeRight}`);
  check('G-10 the active row has a background and a small shadow', m.bg !== 'rgba(0, 0, 0, 0)' && m.shadow !== 'none', `${m.bg} ${m.shadow}`);
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
