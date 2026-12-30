// A call is never put to sleep: a page allowed to use the microphone (also after it let go of it,
// as a muted call does) and a page showing a live stream keep running in the background, in this space
// or another. Going to another site lets the tab sleep again.
// Usage: node g105-call-awake.mjs   (see run.sh; needs `just build`)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, check, startRimba, stopRimba, until, serve, sidebarTabs, bridge, TMP } from './lib.mjs';

const DELAY = 4, srv = serve(8147);
const page = (n) => `http://localhost:8147/sleep-page.html?name=${n}`;
const data = mkdtempSync(join(TMP, 'rimba-g105-'));
const tab = async (n) => (await sidebarTabs()).find((t) => t.title === `Sleep ${n}`);
const hits = (n) => srv.log.filter((u) => u.includes(`name=${n}`)).length;
const on = (n, js) => cdp(`name=${n}`, js);
let h;
try {
  h = startRimba({ data, env: { RIMBA_SLEEP_SECS: String(DELAY) }, args: ['--host-resolver-rules=MAP *.zoom.us 127.0.0.1', '--use-fake-device-for-media-stream', page('Plain').replace('localhost', '127.0.0.1')] });
  await until(() => tab('Plain'), 'first page');
  for (const n of ['Mic', 'Stream', 'Shown']) { await bridge('tab.open', { url: page(n) }); await until(() => tab(n), n); }
  await bridge('tab.open', { url: page('Meeting').replace('localhost', 'us05web.zoom.us') }); await until(() => tab('Meeting'), 'Meeting');
  await bridge('tab.activate', { id: String((await tab('Shown')).id) }); await sleep(500);
  check('the call has the microphone', (await on('Mic', `navigator.mediaDevices.getUserMedia({ audio: true }).then((s) => { window.call = 1; s.getTracks().forEach((t) => setTimeout(() => t.stop(), 500)); return 'ok'; }, (e) => e.name)`)) === 'ok');
  await on('Stream', `(() => { const c = document.createElement('canvas'); c.getContext('2d').fillRect(0, 0, 9, 9); const v = document.createElement('video'); v.muted = true; v.srcObject = c.captureStream(5); document.body.append(v); window.call = 1; })()`);
  await until(async () => (await tab('Plain')).loaded === false, 'the plain tab to sleep', 30000);
  await sleep((DELAY + 3) * 1000);
  check('a muted call stays awake', (await tab('Mic')).loaded === true);
  check('a meeting site stays awake without microphone or stream', (await tab('Meeting')).loaded === true && hits('Meeting') === 1);
  check('a page with a live stream stays awake', (await tab('Stream')).loaded === true);
  const ids = { Mic: (await tab('Mic')).id, Stream: (await tab('Stream')).id };
  for (const n of ['Mic', 'Stream']) {
    await bridge('space.new', { name: `Away ${n}` }); await sleep(900); // off to an empty space, then back
    await bridge('tab.activate', { id: String(ids[n]) }); await sleep(700);
    check(`${n}: coming back does not load it again`, hits(n) === 1 && (await on(n, 'window.call')) === 1, `${hits(n)} loads`);
  }
  await on('Mic', `location.href = ${JSON.stringify(page('Left').replace('localhost', '127.0.0.1'))}`);
  await until(() => tab('Left'), 'the call to end');
  await bridge('tab.activate', { id: String((await tab('Shown')).id) });
  check('after the call the tab may sleep', await until(async () => (await tab('Left')).loaded === false, 'sleep after the call', 25000).then(() => true, () => false));
} catch (e) { console.log('FAIL script error —', e.message); } finally { if (h) await stopRimba(h); srv.close(); }
