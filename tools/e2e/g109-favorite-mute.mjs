// A favorite that plays sound has a small speaker on its tile: a click mutes it, another gives
// the sound back, and its right-click menu does the same. Mute goes with the page when it moves
// between the favorites and the tabs.
//   SHOTS=<dir> tools/e2e/run.sh g109-favorite-mute.mjs
import { mkdtempSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, bridge, check, results, startRimba, stopRimba, until, serve, sidebarTabs, inSidebar, favTiles, click, move, shot, geometry, mainWin, TMP } from './lib.mjs';

const srv = serve(8209);
const SHOTS = process.env.SHOTS || join(TMP, 'g109');
mkdirSync(SHOTS, { recursive: true });
const h = startRimba({ data: mkdtempSync(join(TMP, 'rimba-g109-')), args: ['--autoplay-policy=no-user-gesture-required', 'http://localhost:8209/audio-page.html'] });
const page = (e) => cdp('audio-page', e);
const sound = async () => (await favTiles())[0]?.sound;
const is = (want) => until(async () => (await sound()) === want, want, 5000).then(() => true, () => false);
const snap = (name) => { const g = geometry(mainWin()); const f = join(SHOTS, 'full.png').replaceAll('\\', '/'); shot(join(SHOTS, 'full.png')); sh(`magick "${f}" -crop 340x420+${g.x}+${g.y} +repage "${f.replace('full', name)}"`); };
const menuItem = async (label) => {
  const p = await inSidebar('.favs [data-fav] .fav__b', 0.4, 0.4); move(p.x, p.y); await sleep(200); sh('xdotool click 3'); await sleep(600);
  return cdp('#sidebar', `(() => { const b = [...document.querySelectorAll('.menu [role=menuitem]')].find((b) => b.textContent === ${JSON.stringify(label)}); b?.click(); return !!b; })()`);
};
try {
  await until(async () => (await sidebarTabs()).length === 1, 'the audio page', 30000);
  await sleep(1500);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1000);
  await bridge('tab.open', { url: 'http://localhost:8209/tab-page.html?name=Quiet' }); await sleep(1500);
  await bridge('fav.promote', { tab: String((await sidebarTabs()).find((t) => t.title === 'Audio page').id), at: '0' }); await sleep(900);
  check('a silent favorite has no speaker', (await sound()) === 'none', await sound());
  await page('player.play(), 1');
  check('playing in the background, its tile shows the speaker', await is('on'), await sound());
  snap('playing');
  let p = await inSidebar('.fav__snd'); await click(p.x, p.y);
  check('a click on the speaker mutes it', await is('muted'), await sound());
  check('the page plays on, and the click did not open it', (await page('player.paused')) === false && !(await favTiles())[0].active);
  snap('muted');
  await page('player.pause(), 1'); await sleep(700);
  check('paused, the muted speaker stays, to unmute it', (await sound()) === 'muted');
  await page('player.play(), 1'); await sleep(500);
  p = await inSidebar('.fav__snd'); await click(p.x, p.y);
  check('a second click gives the sound back', await is('on'), await sound());
  check('its menu has Mute', await menuItem('Mute'));
  check('...which mutes it', await is('muted'), await sound());
  const id = String((await favTiles())[0].id);
  await bridge('fav.demote', { id, at: '0' }); await sleep(900);
  check('moved to the tabs it is still muted', (await cdp('#sidebar', `document.querySelector('.tabs [data-tab] .tab__snd')?.classList.contains('is-muted')`)) === true);
  await bridge('toast.undo'); await sleep(900);
  check('and back as a favorite too', await is('muted'), await sound());
  check('its menu has Unmute', await menuItem('Unmute'));
  check('...which gives the sound back', await is('on'), await sound());
  await page('player.pause(), 1');
  check('silent again, the speaker goes', await is('none'), await sound());
} catch (e) { check('g109 ran to the end', false, e.message); } finally {
  await stopRimba(h);
  srv.close();
}
process.exit(results.some((r) => !r.ok) ? 1 : 0);
