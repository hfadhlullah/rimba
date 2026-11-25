// Step 9 note: what Chrome style does without a toolbar for JavaScript dialogs, the file chooser
// and permission prompts. Records what happens (screenshots, page result); fixes nothing.
import { sleep, cdp, sh, windowId, geometry, click, shot, startRimba, stopRimba, until, serve, webPages, sidebarTabs, targets } from './lib.mjs';
const out = process.env.OUT || '.';
const srv = serve(8130);
const h = startRimba({ args: ['http://localhost:8130/dialogs-test.html'] });
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'page');
  await sleep(2000);
  const g = geometry(windowId());
  const pos = async (id) => { const r = await cdp('dialogs-test.html', `(() => { const r = document.getElementById('${id}').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`); return [g.x + r[0], g.y + r[1]]; };
  const wins = () => sh('xdotool search --onlyvisible --name "." 2>/dev/null | wc -l').trim();
  const result = () => cdp('dialogs-test.html', "document.getElementById('out').textContent").catch(() => '(page busy: a modal dialog is open)');
  for (const id of ['alert', 'confirm']) {
    sh('xdotool mousemove 700 500'); await sleep(300);
    await click(...(await pos(id))); await sleep(1500);
    shot(`${out}/g15-${id}.png`);
    console.log(`${id}: visible X windows ${wins()}; page says ${await result()}`);
    sh('xdotool key Return'); await sleep(800);
    console.log(`   after Enter: ${await result()}`);
  }
  await click(...(await pos('file'))); await sleep(2000);
  shot(`${out}/g15-file.png`);
  console.log('file chooser: windows now', wins(), '| titles:', sh('xdotool search --onlyvisible --name "." 2>/dev/null | while read w; do xdotool getwindowname $w; done | sort -u | tr "\\n" "|"'));
  sh('xdotool key Escape'); await sleep(800);
  for (const id of ['geo', 'notif']) {
    await click(...(await pos(id))); await sleep(2500);
    shot(`${out}/g15-${id}.png`);
    console.log(`${id}: page says ${await result()}`);
  }
} catch (e) { console.log('error', e.message); } finally { await stopRimba(h); srv.close(); }
