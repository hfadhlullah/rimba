// A tab that makes sound shows a speaker on its row; a click on it (or Mute tab in the row's
// right-click menu) mutes the tab, the speaker shows muted, and a second click unmutes. The
// speaker goes when the sound stops, and a muted tab stays muted while it plays on.
// Usage: toolbox run -c rimba-dev env E2E_DISPLAY=:94 E2E_SIZE=1440x900 OUT=<dir> tools/e2e/run.sh g96-mute.mjs
import { mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, check, startRimba, stopRimba, until, serve, cdp, bridge, sidebarTabs, logText, shot, TMP } from './lib.mjs';

const srv = serve(8196);
const data = mkdtempSync(join(TMP, 'rimba-g96-'));
const OUT = process.env.OUT || TMP;
const h = startRimba({ data, args: ['--autoplay-policy=no-user-gesture-required', 'http://localhost:8196/audio-page.html'], log: join(data, 'rimba.log') });
const sb = (e) => cdp('#sidebar', e);
const speaker = (title) => sb(`(() => { const r = [...document.querySelectorAll('.tabs [data-tab]')].find((e) => e.querySelector('.tab__t')?.textContent === ${JSON.stringify(title)}); const s = r?.querySelector('.tab__snd'); return s ? (s.classList.contains('is-muted') ? 'muted' : 'on') : 'none'; })()`);
const page = (e) => cdp('audio-page', e);
try {
  await until(async () => (await sidebarTabs()).length === 1, 'the audio page');
  await bridge('tab.open', { url: 'http://localhost:8196/tab-page.html?name=Quiet' });
  await until(async () => (await sidebarTabs()).length === 2, 'two tabs');
  await sleep(2000);
  check('a page that makes no sound has no speaker', (await speaker('Audio page')) === 'none' && (await speaker('Tab Quiet')) === 'none');
  await bridge('tab.activate', { id: String((await sidebarTabs()).find((t) => t.title === 'Audio page').id) }); await sleep(1000);
  await page('player.play().catch((e) => console.log("play: " + e)), 1');
  console.log('# playing:', await page('[player.paused, player.readyState, player.currentTime]'));
  await until(async () => (await speaker('Audio page')) === 'on', 'the speaker', 5000).catch(() => {});
  check('playing sound, its row shows the speaker', (await speaker('Audio page')) === 'on', await speaker('Audio page'));
  check('the other tab shows none', (await speaker('Tab Quiet')) === 'none');
  // Click the speaker: muted.
  await sb(`document.querySelector('.tabs [data-tab] .tab__snd').click(), 1`);
  await sleep(600);
  check('a click on the speaker mutes the tab', (await speaker('Audio page')) === 'muted', await speaker('Audio page'));
  check('the page keeps playing (only its sound is off)', (await page('player.paused')) === false);
  await shot(join(OUT, 'g96-muted.png'));
  // Pause: a muted tab keeps the muted speaker (so it can be unmuted).
  await page('player.pause(), 1'); await sleep(600);
  check('paused, a muted tab still shows the muted speaker', (await speaker('Audio page')) === 'muted');
  // Unmute through the bridge (the right-click menu sends the same), then the speaker goes.
  const id = (await sidebarTabs()).find((t) => t.title === 'Audio page').id;
  await bridge('tab.mute', { id: String(id), on: '0' }); await sleep(600);
  check('unmuted and silent, the speaker goes', (await speaker('Audio page')) === 'none', await speaker('Audio page'));
  await page('player.play(), 1'); await sleep(800);
  check('playing again, the speaker is back', (await speaker('Audio page')) === 'on');
  await bridge('tab.mute', { id: String(id), on: '1' }); await sleep(600);
  check('Mute tab (menu) mutes it', (await speaker('Audio page')) === 'muted');
  await page('location.reload(), 1'); await sleep(2500);
  check('a reloaded page stays muted', (await speaker('Audio page')) === 'muted', await speaker('Audio page'));
  // The context menu offers it.
  const r = await sb(`(() => { const e = document.querySelector('.tabs [data-tab]'); const b = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: b.left + 20, clientY: b.top + 10 })); return 1; })()`);
  await sleep(300);
  check('the right-click menu offers Unmute tab', (await sb(`[...document.querySelectorAll('.menu [role=menuitem]')].map((b) => b.textContent).join('|')`) || '').includes('Unmute tab'), r);
} catch (e) { console.log('FAIL script error —', e.message); console.log(logText(h).split('\n').slice(-20).join('\n')); } finally {
  await stopRimba(h);
  srv.close();
}
