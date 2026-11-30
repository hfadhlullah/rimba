// G-77: Settings → Appearance → Colour. Monochrome greys every Rimba view in light and dark (and
// follows the system), Green keeps today's colours, the choice survives a restart, contrast holds.
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, cdp, startRimba, stopRimba, until, serve, webPages, bridge, shot, TMP, check, results } from './lib.mjs';

const PORT = 8977;
const srv = serve(PORT, { '/t.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>T</title>'); } });
const data = mkdtempSync(join(TMP, 'rimba-e2e-'));
const VIEWS = ['#sidebar', '#cmdbar', '#box', '#settings'];
const TOKENS = ['--sidebar-solid', '--ink', '--box-bg', '--moss'];
const read = (view) => cdp(view, `JSON.stringify(Object.fromEntries(${JSON.stringify(TOKENS)}.map(k => [k, getComputedStyle(document.documentElement).getPropertyValue(k).trim()])))`).then(JSON.parse);
const parse = (v) => { const m = /oklch\(\s*([\d.]+)%\s+([\d.]+)\s+([\d.]+)/.exec(v); return m ? { l: +m[1] / 100, c: +m[2] } : null; };
const lum = (v) => { const p = parse(v); return p.l ** 3; };
const contrast = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
const same = (v, w) => { const a = /oklch\(([^)]*)\)/.exec(v)?.[1].split(/\s+/).map(parseFloat); const b = /oklch\(([^)]*)\)/.exec(w)[1].split(/\s+/).map(parseFloat); return !!a && a.length === b.length && a.every((x, i) => x === b[i]); };
const shots = process.env.SHOTS;
let h = startRimba({ data, args: [`http://localhost:${PORT}/t.html`] });
try {
  await until(async () => (await webPages()).length === 1, 'page', 30000);
  await sleep(2000);
  const green = {};
  for (const theme of ['light', 'dark']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(600);
    green[theme] = await read('#sidebar');
  }
  check('G-03 Green light is today\'s colours', same(green.light['--sidebar-solid'], 'oklch(94.5% 0.022 135)') && same(green.light['--moss'], 'oklch(50% 0.12 138)'), JSON.stringify(green.light));
  check('G-03 Green dark is today\'s colours', same(green.dark['--sidebar-solid'], 'oklch(31% 0.04 150)') && same(green.dark['--moss'], 'oklch(72% 0.13 136)'), JSON.stringify(green.dark));
  await bridge('settings.set', { key: 'palette', value: 'mono' }); await sleep(800);
  for (const theme of ['light', 'dark']) {
    await bridge('settings.set', { key: 'theme', value: theme }); await sleep(800);
    const all = {};
    for (const v of VIEWS) all[v] = await read(v);
    const neutral = VIEWS.every((v) => TOKENS.every((k) => parse(all[v][k])?.c < 0.01));
    const l = parse(all['#sidebar']['--sidebar-solid']).l;
    check(`G-0${theme === 'light' ? 1 : 2} Monochrome ${theme}: every view is grey`, neutral && (theme === 'light' ? l > 0.8 : l < 0.4), JSON.stringify(all['#sidebar']));
    const cm = contrast(all['#sidebar']['--ink'], all['#sidebar']['--sidebar-solid']);
    const cg = contrast(green[theme]['--ink'], green[theme]['--sidebar-solid']);
    check(`G-05 ${theme}: ink on the sidebar keeps its contrast`, cm >= cg * 0.98, `mono ${cm.toFixed(2)} green ${cg.toFixed(2)}`);
    if (shots) { await bridge('settings.open'); await sleep(1500); shot(`${shots}/colour-mono-${theme}.png`); await bridge('settings.close'); await sleep(600); await bridge('sidebar.pin', { on: '1' }); await sleep(1200); shot(`${shots}/colour-mono-${theme}-sidebar.png`); await bridge('sidebar.pin', { on: '0' }); await sleep(600); }
  }
  await bridge('settings.set', { key: 'theme', value: 'system' }); await sleep(800);
  const sysDark = await cdp('#sidebar', 'matchMedia("(prefers-color-scheme: dark)").matches');
  const ls = parse((await read('#sidebar'))['--sidebar-solid']).l;
  check('G-02 Monochrome System follows the system', sysDark ? ls < 0.4 : ls > 0.8, `system dark ${sysDark}, L ${ls}`);
  await bridge('settings.set', { key: 'theme', value: 'light' }); await sleep(500);
  await stopRimba(h);
  h = startRimba({ data, args: [`http://localhost:${PORT}/t.html`] });
  await until(async () => (await webPages()).length === 1, 'page again', 30000);
  await sleep(1500);
  const attr = await cdp('#sidebar', 'document.documentElement.dataset.palette || ""');
  const served = await cdp('#sidebar', 'fetch(location.href).then(r => r.text()).then(t => /<html[^>]*data-palette="mono"/.test(t))');
  check('G-04 Monochrome is kept after a restart', attr === 'mono', attr);
  check('G-04 the served page carries it from the first frame (no green flash)', served === true, String(served));
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
