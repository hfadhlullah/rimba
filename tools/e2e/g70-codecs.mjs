// G-70: the bundled engine plays H.264 and AAC (Reddit, Twitter and most news sites need them).
import { sleep, cdp, startRimba, stopRimba, until, serve, webPages, check, results } from './lib.mjs';

const PORT = 8970;
const srv = serve(PORT, { '/t.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>T</title>'); } });
const h = startRimba({ args: [`http://localhost:${PORT}/t.html`] });
try {
  await until(async () => (await webPages()).length === 1, 'page', 30000);
  await sleep(1000);
  const r = await cdp('t.html', `JSON.stringify({
    h264: MediaSource.isTypeSupported('video/mp4; codecs="avc1.42E01E"'),
    aac: MediaSource.isTypeSupported('audio/mp4; codecs="mp4a.40.2"'),
    mp4: document.createElement('video').canPlayType('video/mp4; codecs="avc1.42E01E, mp4a.40.2"')
  })`);
  const v = JSON.parse(r);
  check('G-70 H.264 video is supported', v.h264 === true, r);
  check('G-70 AAC audio is supported', v.aac === true, r);
  check('G-70 a plain mp4 can play', v.mp4 === 'probably', r);
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
