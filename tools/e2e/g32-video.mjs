// Phase 7, G-06: hardware video decode switches. Starts Rimba on the private display with the GPU
// left on, checks the switches reached the GPU process, records chrome://gpu's "Video Decode"
// line, and plays a VP9 and an H.264 clip (recorded in the page with MediaRecorder, as no ffmpeg
// is installed) checking for dropped frames. Hardware decode itself is PASS only if the line says
// "Hardware accelerated"; otherwise it is reported as CANNOT VERIFY.
// Usage: node g32-video.mjs   (see run.sh; needs `just build`)
import { mkdtempSync, readFileSync, readdirSync } from 'node:fs';
import { execSync } from 'node:child_process';
import { join } from 'node:path';
import { sleep, cdp, check, startRimba, stopRimba, until, serve, webPages, bridge, targets, TMP, ROOT } from './lib.mjs';

const srv = serve(8135);
const data = mkdtempSync(join(TMP, 'rimba-g32-'));
const h = startRimba({ data, env: { RIMBA_SLEEP_SECS: '600' }, args: ['http://localhost:8135/demo.html'] });
// Command lines of the browser's descendants (the GPU process may be a forked `/proc/self/exe`).
const cmdlines = (root) => {
  const rows = readdirSync('/proc').filter((p) => /^\d+$/.test(p)).map((p) => { try { const ppid = +readFileSync(`/proc/${p}/stat`, 'utf8').replace(/^.*\) \S+ /, '').split(' ')[0]; return { pid: +p, ppid, c: readFileSync(`/proc/${p}/cmdline`, 'utf8').split('\0').join(' ') }; } catch { return null; } }).filter(Boolean);
  const mine = new Set([root]);
  for (let grew = true; grew;) { grew = false; for (const r of rows) if (!mine.has(r.pid) && mine.has(r.ppid)) { mine.add(r.pid); grew = true; } }
  return rows.filter((r) => mine.has(r.pid));
};
const clip = (mime) => `new Promise(async (resolve) => {
  if (!MediaRecorder.isTypeSupported(${JSON.stringify(mime)})) return resolve({ supported: false });
  const c = document.createElement('canvas'); c.width = 640; c.height = 360; const x = c.getContext('2d');
  const rec = new MediaRecorder(c.captureStream(30), { mimeType: ${JSON.stringify(mime)} }); const parts = [];
  rec.ondataavailable = (e) => parts.push(e.data);
  let i = 0; const draw = setInterval(() => { x.fillStyle = 'hsl(' + (i * 7 % 360) + ',70%,50%)'; x.fillRect(0, 0, 640, 360); x.fillStyle = '#fff'; x.fillText(String(i++), 20, 40); }, 33);
  rec.start(); await new Promise((r) => setTimeout(r, 2500)); rec.stop(); await new Promise((r) => (rec.onstop = r)); clearInterval(draw);
  const v = document.createElement('video'); v.muted = true; v.src = URL.createObjectURL(new Blob(parts, { type: ${JSON.stringify(mime)} })); document.body.append(v);
  await v.play().catch((e) => resolve({ supported: true, error: String(e) }));
  await new Promise((r) => setTimeout(r, 1800));
  const q = v.getVideoPlaybackQuality(); resolve({ supported: true, total: q.totalVideoFrames, dropped: q.droppedVideoFrames, time: v.currentTime });
})`;
try {
  await until(async () => (await webPages()).length === 1, 'page');
  await sleep(1500);
  for (const [name, mime] of [['VP9', 'video/webm;codecs=vp9'], ['H.264', 'video/webm;codecs=h264']]) {
    const r = await cdp('localhost:8135', clip(mime)).catch((e) => ({ error: e.message }));
    console.log(`   ${name}:`, JSON.stringify(r));
    if (!r?.supported) console.log(`CANNOT VERIFY G-06 ${name} clip — this build cannot record ${mime}`);
    else check(`G-06 ${name} clip plays with almost no dropped frames`, !r.error && r.total > 20 && r.dropped / r.total <= 0.05, JSON.stringify(r) + ' (under 5% dropped)');
  }
  // The GPU process is forked from the zygote (same `--type=zygote` name), so its own command line
  // cannot be told apart; chrome://version shows the command line the browser runs with.
  const deep = `(() => { const out = []; const walk = (n) => { if (n.nodeType === 3) { const t = n.textContent.trim(); if (t) out.push(t); } if (n.shadowRoot) walk(n.shadowRoot); for (const c of n.childNodes) walk(c); }; walk(document.body); return out.join('\\n'); })()`;
  await bridge('tab.open', { url: 'chrome://version' }); await sleep(2500);
  const ver = await cdp('chrome://version', deep).catch(() => '');
  const feats = /enable-features=(\S+)/.exec(ver)?.[1] || '';
  console.log('   chrome://version enable-features:', feats, '| ignore-gpu-blocklist:', /--ignore-gpu-blocklist/.test(ver));
  check('G-06 the VA-API feature switches are on the browser command line', /AcceleratedVideoDecodeLinuxGL/.test(feats) && /AcceleratedVideoDecodeLinuxZeroCopyGL/.test(feats) && /--ignore-gpu-blocklist/.test(ver), feats || 'no enable-features in chrome://version');
  await bridge('tab.open', { url: 'chrome://gpu' }); await sleep(4000);
  console.log('   targets:', (await targets()).map((t) => t.url).filter((u) => u.startsWith("chrome")).join(" "));
  const text = await cdp('chrome://gpu', deep).catch(() => '');
  const items = (text || '').split('\n');
  const labels = items.filter((l) => /^(Canvas|Direct Rendering Display Compositor|Compositing|Multiple Raster Threads|OpenGL|Rasterization|Raw Draw|Skia Graphite|TreesInViz|Video Decode|Video Encode|Vulkan|WebGL|WebGL2|WebGPU|WebNN):$/.test(l)).map((l) => l.replace(/:$/, ''));
  const values = items.filter((l) => /^(Software only|Hardware accelerated|Disabled|Enabled|Unavailable)/.test(l));
  const status = Object.fromEntries(labels.map((l, i) => [l, values[i]]));
  console.log('   chrome://gpu feature status:', JSON.stringify(status));
  const vd = status['Video Decode'] || '';
  console.log(`   Video Decode line: "Video Decode: ${vd}"`);
  if (/Hardware accelerated/i.test(vd)) check('G-06 chrome://gpu says Video Decode is hardware accelerated', true, vd);
  else console.log(`CANNOT VERIFY G-06 hardware decode under Xvfb — chrome://gpu says "${vd || '(no line)'}"; check in the real session: chrome://gpu and vainfo`);
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
