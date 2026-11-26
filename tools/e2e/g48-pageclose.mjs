// A page's own window.close() on a tab it did not open closes only that tab (Rimba keeps running);
// the same request from the window manager quits (g47). Five ways a page can call it (CEF's is_ready_to_be_closed tells a page's close from the window manager's).
//   E2E_SIZE=1280x800 tools/e2e/run.sh g48-pageclose.mjs     (needs `just build`)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, startRimba, stopRimba, logText, until, serve, cdp, webPages, sidebarTabs, bridge, check, results, TMP, PORT } from './lib.mjs';
import { readFileSync } from 'node:fs';

const here = new URL('.', import.meta.url).pathname;
const srv = serve(8131, {
  '/closer-modes.html': (req, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(readFileSync(join(here, 'closer-modes.html'))); },
  '/p.html': (req, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(`<title>Tab ${new URL(req.url, 'http://x').searchParams.get('name')}</title><body>page`); },
});
const up = async () => { try { await fetch(`http://127.0.0.1:${PORT}/json/version`, { signal: AbortSignal.timeout(3000) }); return true; } catch { return false; } };
const names = async () => { try { return (await sidebarTabs()).map((t) => t.title); } catch { return []; } };
for (const mode of ['parse', 'dcl', 'load', 'zero', 'frame']) {
  const data = mkdtempSync(join(TMP, 'rimba-g48-'));
  const h = startRimba({ data, args: ['http://localhost:8131/p.html?name=KEEP1'] });
  try {
    await until(async () => (await webPages()).length >= 1 && (await sidebarTabs()).length >= 1, 'first page', 30000);
    await sleep(2000);
    await bridge('tab.open', { url: 'http://localhost:8131/p.html?name=KEEP2' }); await sleep(1800);
  if (process.env.V) console.log('hook in KEEP2:', await cdp('name=KEEP2', 'String(window.__rimbaClose) + " " + window.close.toString().slice(0, 60)').catch((e) => e.message));
    await bridge('tab.open', { url: `http://localhost:8131/closer-modes.html?mode=${mode}` }); await sleep(4500);
    const n = await names();
    check(`a page calling window.close() (${mode}) closes only its tab`, (await up()) && h.proc.exitCode === null && n.length === 2 && n.includes('Tab KEEP1') && n.includes('Tab KEEP2'), JSON.stringify(n));
    if (process.env.V) console.log(logText(h).split('\n').filter((l) => /\[tabs\]/.test(l)).join('\n'));
  } finally {
    await stopRimba(h);
  }
}
srv.close();
const failed = results.filter((r) => !r.ok);
console.log(failed.length ? `${failed.length} FAILED` : 'ALL PASS');
process.exit(failed.length ? 1 : 0);
