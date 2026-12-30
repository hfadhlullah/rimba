// YouTube's ads (youtube_ads.rs), on a stand-in page served as www.youtube.com: the player data
// loses its ad entries (inline, JSON.parse, fetch), the page's ad boxes are hidden, and an ad that
// shows anyway is muted and played to its end, with the video's sound back after it. With the
// blocker off for the site (allow list), none of it happens.
// Usage: toolbox run -c rimba-dev env E2E_DISPLAY=:94 E2E_SIZE=1440x900 OUT=<dir> tools/e2e/run.sh g98-youtube-ads.mjs
import { mkdtempSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { createServer } from 'node:https';
import { execSync } from 'node:child_process';
import { sleep, check, startRimba, stopRimba, until, cdp, bridge, sidebarTabs, logText, TMP, ROOT } from './lib.mjs';

const PORT = 8198;
// youtube.com is HTTPS-only in Chromium (preloaded HSTS): the stand-in is served over HTTPS with a
// certificate made here, and Rimba is told to accept it.
const certDir = mkdtempSync(join(TMP, 'rimba-g98-cert-'));
execSync(`openssl req -x509 -newkey rsa:2048 -nodes -keyout ${certDir}/k.pem -out ${certDir}/c.pem -days 1 -subj /CN=www.youtube.com 2>/dev/null`);
const srv = createServer({ key: readFileSync(join(certDir, 'k.pem')), cert: readFileSync(join(certDir, 'c.pem')) }, (req, res) => {
  const path = req.url.split('?')[0];
  if (path === '/youtubei/v1/player') { res.writeHead(200, { 'content-type': 'application/json' }); return res.end(JSON.stringify({ videoDetails: { videoId: 'v3' }, adPlacements: [1], playerAds: [1] })); }
  if (path === '/watch') { res.writeHead(200, { 'content-type': 'text/html' }); return res.end(readFileSync(join(ROOT, 'tools/e2e/yt-page.html'))); }
  res.writeHead(404); res.end();
}).listen(PORT, '127.0.0.1');
const data = mkdtempSync(join(TMP, 'rimba-g98-'));
const URL = 'https://www.youtube.com/watch?v=v1';
const h = startRimba({ data, args: ['--autoplay-policy=no-user-gesture-required', `--host-resolver-rules=MAP www.youtube.com:443 127.0.0.1:${PORT}`, '--ignore-certificate-errors', URL], log: join(data, 'rimba.log') });
const page = (e) => cdp('www.youtube.com', e);
try {
  await until(async () => (await sidebarTabs()).length === 1 && (await page('document.readyState')) === 'complete', 'the page');
  await sleep(1000);
  const first = await page('JSON.stringify(Object.keys(ytInitialPlayerResponse))');
  check('the first page\'s player data has no ads (ytInitialPlayerResponse)', first === '["videoDetails","playerAds"]', first);
  const fetched = await page('fromFetch.then((r) => JSON.stringify(r))');
  check('the player\'s fetch answer drops its ads', fetched === '{"videoDetails":{"videoId":"v3"},"playerAds":[1]}', fetched);
  check('JSON.parse of other data is untouched', (await page(`JSON.stringify(JSON.parse('{"a":[1,2],"adPlacementsX":1}'))`)) === '{"a":[1,2],"adPlacementsX":1}');
  const listed = await page(`JSON.stringify(JSON.parse('[{"playerResponse":{"adPlacements":[1],"adSlots":[1],"x":1}},{"y":2}]'))`);
  check('a list of answers (get_watch) drops its ads', listed === '[{"playerResponse":{"x":1}},{"y":2}]', listed);
  const loud = await page(`JSON.stringify(JSON.parse('{"playerConfig":{"audioConfig":{"muteOnStart":true,"x":1}},"messages":[{"youThereRenderer":{}},{"y":1}]}'))`);
  check('a video does not start muted', loud === '{"playerConfig":{"audioConfig":{"x":1}},"messages":[{"y":1}]}', loud);
  // The request for a video asks for no ads; the page's own object, its own setting and other data stay.
  const asked = await page(`(() => { const c = { client: { clientName: 'WEB' } }; const o = { context: c, playerRequest: { playbackContext: {}, videoId: 'a' } }; const s = JSON.parse(JSON.stringify(o)); const own = JSON.parse(JSON.stringify({ context: c, playbackContext: {}, params: 'mine' })); return [s.playerRequest.params, o.playerRequest.params ?? 'none', own.params, JSON.stringify({ context: c })].join(); })()`);
  check('the video is asked for without ads', asked === 'eAFgAQ,none,mine,{"context":{"client":{"clientName":"WEB"}}}', asked);
  // The ad blocker check.
  const alarm = await page(`(async () => { let hit = 0; const o = { onAbnormalityDetected() { hit++; } }; await Promise.resolve().then(() => o.onAbnormalityDetected()); let ok = 0; await Promise.resolve().then(() => { ok++; }); return [hit, ok, window.google_ad_status, /native code/.test(JSON.parse.toString())].join(); })()`);
  check('the ad blocker check stays quiet, other promises run', alarm === '0,1,1,true', alarm);
  const frame = await page(`(() => { const f = document.body.appendChild(document.createElement('iframe')); const same = f.contentWindow.fetch === window.fetch; f.remove(); return same; })()`);
  check('an iframe gives the page no other fetch', frame === true);
  // The wall: the video is loaded again, asking in another way each time, then left alone.
  const wall = await page(`(async () => { const p = document.getElementById('movie_player'); const bad = { videoDetails: { videoId: 'w1' }, playabilityStatus: { status: 'ERROR', errorScreen: { enforcementMessageViewModel: {} } } }; const loads = [];
    let r = bad; p.getPlayerResponse = () => r; p.loadVideoById = (id) => { loads.push(id); const q = JSON.parse(JSON.stringify({ context: { client: { clientName: 'WEB' } }, playbackContext: {} })); loads.push(q.params || '-'); if (loads.length >= 4) r = { videoDetails: { videoId: 'w1' }, playabilityStatus: { status: 'OK' } }; };
    const s = document.createElement('yt-playability-error-supported-renderers'); s.id = 'error-screen'; s.style.display = 'block'; document.body.append(s);
    await new Promise((d) => setTimeout(d, 5500)); const out = loads.join() + '|' + s.style.display; delete p.getPlayerResponse; delete p.loadVideoById; s.remove(); return out; })()`);
  check('a walled video is asked for again another way, then shown', wall === 'w1,eAFgAQ,w1,oAEBogYBLg|none', wall);
  const priv = await page(`(async () => { const p = document.getElementById('movie_player'); let n = 0; p.getPlayerResponse = () => ({ videoDetails: { videoId: 'p1' }, playabilityStatus: { status: 'LOGIN_REQUIRED', errorScreen: { playerErrorMessageRenderer: {} } } }); p.loadVideoById = () => { n++; }; await new Promise((d) => setTimeout(d, 800)); delete p.getPlayerResponse; delete p.loadVideoById; return n; })()`);
  check('another error (private video) is left as it is', priv === 0, String(priv));
  check('the page\'s ad box is hidden', (await page(`getComputedStyle(document.getElementById('feedad')).display`)) === 'none');
  // An ad shows: muted, sent to its end; when it is over the sound is back.
  await page(`(() => { const v = document.querySelector('video'); v.muted = false; v.play(); document.getElementById('movie_player').classList.add('ad-showing'); return 1; })()`);
  await sleep(900);
  const during = await page(`(() => { const v = document.querySelector('video'); return [v.muted, Math.round(v.currentTime * 10) / 10, v.duration]; })()`);
  check('an ad that shows is muted and played to its end', during[0] === true && during[1] >= during[2] - 0.5, JSON.stringify(during));
  await page(`document.getElementById('movie_player').classList.remove('ad-showing'), 1`);
  await sleep(700);
  check('after the ad, the video\'s sound is back', (await page(`document.querySelector('video').muted`)) === false);
  // The script is given to the tab's browser for the pages it loads next (the first page was on its
  // way already): from here on it is in place before the page's own scripts.
  await page('location.reload(), 1'); await sleep(2500);
  await until(async () => (await page('document.readyState')) === 'complete', 'the reloaded page');
  check('loaded again, what the page\'s own script read from it has no ads either', (await page('JSON.stringify(Object.keys(firstSeen))')) === '["videoDetails","playerAds"]', await page('JSON.stringify(firstSeen)'));
  const parsed = await page('JSON.stringify(fromParse)');
  check('and JSON.parse of player data drops its ads', parsed === '{"playerResponse":{"videoDetails":{"videoId":"v2"}},"x":1}', parsed);
  // Allow list: the blocker off for the site, the page's data keeps its ads.
  await bridge('settings.allow_add', { host: 'www.youtube.com' }); await sleep(400);
  await page('location.reload(), 1'); await sleep(2500);
  await until(async () => (await page('document.readyState')) === 'complete', 'the reloaded page');
  const kept = await page('JSON.stringify(Object.keys(ytInitialPlayerResponse))');
  check('with YouTube on the allow list, its player data is left as it is', kept === '["videoDetails","adPlacements","playerAds","adSlots"]', kept);
} catch (e) { console.log('FAIL script error —', e.message); console.log(logText(h).split('\n').filter((l) => !/^\[(adblock|paint|bridge|panel)/.test(l)).slice(-20).join('\n')); } finally {
  console.log('# ' + logText(h).split('\n').filter((l) => /youtube script/.test(l)).join('\n# '));
  await stopRimba(h);
  srv.close();
}
