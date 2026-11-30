// G-76: a first start with no session and no address opens no page (no Wikipedia): the new-tab
// state with the command bar.
import { sleep, startRimba, stopRimba, webPages, sidebarTabs, targets, check, results } from './lib.mjs';

const h = startRimba({ env: { RIMBA_START_URL: '' } });
try {
  await sleep(6000);
  const pages = await webPages();
  const tabs = await sidebarTabs();
  const cmd = (await targets()).some((t) => /#cmdbar/.test(t.url));
  check('G-76 no page is opened', pages.length === 0, JSON.stringify(pages.map((p) => p.url)));
  check('G-76 the tab list is empty', tabs.length === 0, JSON.stringify(tabs));
  check('G-76 the command bar is there to type an address', cmd);
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  await stopRimba(h);
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
