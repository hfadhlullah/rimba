// Step 1 spike evidence: closing a tab whose view was added to the main window crashes Rimba.
// Usage: V=<1|4|6|ok> node spike-close-crash.mjs   (see run.sh)
//   ok  open B and C, never show B, close B                       -> survives
//   1   show B, show A again, close B (hidden)                    -> SIGSEGV
//   4   show B, close B (active)                                  -> SIGSEGV
//   6   show B, show A again, close A (the first tab, swapped)    -> SIGSEGV
// After a crash: `coredumpctl info <pid>` shows ViewSubregionAnchor::MaybeUpdateAnchor under
// TabStripModel::CloseWebContents (libcef.so, CEF 156).
import { sleep, startRimba, stopRimba, until, serve, webPages, bridge } from './lib.mjs';

const v = process.env.V || '4';
const srv = serve(8130);
const h = startRimba({ args: ['http://localhost:8130/tab-page.html?name=A'] });
const alive = async () => {
  try { await fetch('http://127.0.0.1:9222/json/version', { signal: AbortSignal.timeout(3000) }); return true; } catch { return false; }
};
const open = (n) => bridge('tab.open', { url: `http://localhost:8130/tab-page.html?name=${n}` });
try {
  await until(async () => (await webPages()).length === 1, 'page A');
  await sleep(1500);
  await open('B'); await sleep(1500);
  await open('C'); await sleep(1500);
  await bridge('tab.activate', { id: '1' }); await sleep(800); // C was active; go back to A so B is hidden
  let victim = '2';
  if (v === '1' || v === '6') { await bridge('tab.activate', { id: '2' }); await sleep(800); await bridge('tab.activate', { id: '1' }); await sleep(800); if (v === '6') victim = '1'; }
  if (v === '4') { await bridge('tab.activate', { id: '2' }); await sleep(800); }
  console.log(`variant ${v}: before closing tab ${victim}, Rimba is ${(await alive()) ? 'up' : 'down'}`);
  await bridge('tab.close', { id: victim }); await sleep(2500);
  console.log(`variant ${v}: after closing tab ${victim}, Rimba is ${(await alive()) ? 'up' : 'DOWN (crashed)'}`);
} catch (e) {
  console.log('error', e.message);
} finally {
  await stopRimba(h);
  srv.close();
}
