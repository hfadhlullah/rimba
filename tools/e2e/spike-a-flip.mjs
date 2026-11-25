// Spike round 2: does a title change in a hidden (swapped-out) tab crash Rimba?
import { sleep, startRimba, stopRimba, until, serve, webPages, bridge } from './lib.mjs';
const srv = serve(8130);
const h = startRimba({ args: ['http://localhost:8130/tab-page.html?name=F&flip=1'] });
const up = async () => { try { await fetch('http://127.0.0.1:9222/json/version', { signal: AbortSignal.timeout(3000) }); return true; } catch { return false; } };
try {
  await until(async () => (await webPages()).length === 1, 'page');
  await sleep(2000);
  console.log('page F changes its title every 300 ms; shown: up =', await up());
  await bridge('tab.open', { url: 'http://localhost:8130/tab-page.html?name=B' }); await sleep(4000);
  console.log('F hidden for 4 s after being swapped out: Rimba up =', await up());
} catch (e) { console.log('error', e.message); } finally { await stopRimba(h); srv.close(); }
