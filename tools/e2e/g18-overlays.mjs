// G-18: the sidebar and the command bar load only rimba:// (and data:) resources. (The drop zone
// is made at the first drag now, run 2026-12-03-lighter-faster: g51 checks it once it exists.)
import { sleep, cdp, targets, startRimba, stopRimba, until, serve, webPages, sidebarTabs, check, bridge } from './lib.mjs';
const srv = serve(8130);
const h = startRimba({ args: ['http://localhost:8130/demo.html?t=Overlay%20check'] });
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  await sleep(2500);
  for (const m of ['#sidebar', '#cmdbar']) {
    const t = (await targets()).find((x) => x.url.includes(m));
    const ws = new globalThis.WebSocket(t.webSocketDebuggerUrl);
    await new Promise((r) => (ws.onopen = r));
    const tree = await new Promise((r) => { ws.onmessage = (e) => { const d = JSON.parse(e.data); if (d.id === 1) r(d.result); }; ws.send(JSON.stringify({ id: 1, method: 'Page.getResourceTree' })); });
    ws.close();
    const urls = [tree.frameTree.frame.url, ...tree.frameTree.resources.map((x) => x.url)];
    const bad = urls.filter((u) => !u.startsWith('rimba://') && !u.startsWith('data:'));
    check(`G-18 the ${m.slice(1)} overlay loaded ${urls.length} resources, all from rimba:// or data:`, urls.length > 0 && bad.length === 0, bad.join(', '));
  }
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
