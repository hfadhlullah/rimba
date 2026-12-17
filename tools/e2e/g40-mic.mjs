// Microphone permission: a page's getUserMedia({audio}) is allowed without a prompt (voice chat),
// while the camera keeps CEF's default handling (not silently granted).
// Usage: node g40-mic.mjs   (see run.sh; needs `just build`)
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, check, startRimba, stopRimba, until, serve, webPages, TMP } from './lib.mjs';

const srv = serve(8140);
const data = mkdtempSync(join(TMP, 'rimba-g40-'));
// A fake capture device stands in for a sound card; it does not answer the permission request.
const h = startRimba({ data, args: ['--use-fake-device-for-media-stream', 'http://localhost:8140/demo.html'] });
const ask = (c) => `Promise.race([
  navigator.mediaDevices.getUserMedia(${c}).then((s) => { const n = s.getTracks().length; s.getTracks().forEach((t) => t.stop()); return 'ok:' + n; }, (e) => e.name),
  new Promise((r) => setTimeout(() => r('timeout'), 4000)),
])`;
try {
  await until(async () => (await webPages()).length === 1, 'page');
  await sleep(1500);
  const mic = await cdp('localhost:8140', ask('{ audio: true }'));
  console.log('   audio:', mic);
  check('mic is granted without a prompt', mic === 'ok:1', mic);
  const cam = await cdp('localhost:8140', ask('{ video: true }'));
  console.log('   video:', cam);
  check('camera is not silently granted', cam !== 'ok:1', cam);
} finally {
  await stopRimba(h);
  srv.close();
}
