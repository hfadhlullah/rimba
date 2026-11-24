// G-04 evidence: the pinned sidebar in light and dark at 1280x800 and at 1440x900 (maximised).
// Light/dark are forced with the tokens' data-theme override. Usage: node g04-shots.mjs <outdir>
import { sh, sleep, cdp, windowId, geometry, click, shot } from './lib.mjs';

const out = process.argv[2] || '.';
const wid = windowId();
const g = geometry(wid);
await click(g.x + 700, g.y + 500);
sh('xdotool key ctrl+s');
await sleep(1200);

// The virtual display has no system theme, so force the tokens' `data-theme` override
// (the tokens also follow prefers-color-scheme, which is what the real app uses).
async function emulate(scheme) {
  await cdp('#sidebar', `document.documentElement.dataset.theme = '${scheme}'; 1`);
  await sleep(600);
}

for (const scheme of ['light', 'dark']) {
  await emulate(scheme);
  shot(`${out}/g04-1280-${scheme}.png`);
}
const gm = geometry(wid);
const b = await cdp('#sidebar', "(() => { const r = document.querySelector('[aria-label=\"Maximise\"]').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()");
await click(gm.x + b[0], gm.y + b[1]);
await sleep(1500);
for (const scheme of ['light', 'dark']) {
  await emulate(scheme);
  shot(`${out}/g04-1440-${scheme}.png`);
}
console.log('screenshots written to', out);
