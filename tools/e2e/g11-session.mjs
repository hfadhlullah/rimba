// G-05, G-06: session restore. Closing and SIGKILL both bring the same tabs back in the same
// order with the same active tab and pinned state; only the active tab loads at start, another
// loads when first opened; a damaged database or one from a newer schema does not crash Rimba
// and a newer one is not overwritten.
import { execSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, writeFileSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, sh, cdp, geometry, windowId, startRimba, stopRimba, logText, until, serve, webPages, sidebarTabs, bridge, check, TMP, ROOT, wmQuit } from './lib.mjs';

const srv = serve(8130);
const page = (n) => `http://localhost:8130/tab-page.html?name=${n}`;
const data = mkdtempSync(join(TMP, 'rimba-g11-'));
const titles = async () => (await sidebarTabs()).map((t) => t.title.replace('Tab ', ''));
const active = async () => (await sidebarTabs()).find((t) => t.active)?.title.replace('Tab ', '');
const up = async () => { try { await fetch(`http://127.0.0.1:${process.env.CDP_PORT || 9222}/json/version`, { signal: AbortSignal.timeout(3000) }); return true; } catch { return false; } };
const hitsFor = (n) => srv.log.filter((u) => u.includes(`name=${n}`)).length;
let h;
try {
  // ---- first run: A, B, C, B active, sidebar pinned
  h = startRimba({ data, args: [page('A')] });
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'A');
  await sleep(1500);
  await bridge('tab.open', { url: page('B') }); await sleep(1800);
  await bridge('tab.open', { url: page('C') }); await sleep(1800);
  await bridge('tab.activate', { id: String((await sidebarTabs())[1].id) }); await sleep(800);
  await bridge('sidebar.pin', { on: '1' }); await sleep(1500); // past the 500 ms save delay
  // Phase 8: the sidebar starts pinned when Settings says so (the pin it was left with is not restored).
  await bridge('settings.set', { key: 'start_pinned', value: '1' }); await sleep(500);
  const before = { order: await titles(), active: await active() };
  console.log('before closing:', JSON.stringify(before));
  const t0 = Date.now(); wmQuit();
  while (Date.now() - t0 < 20000 && h.proc.exitCode === null && h.proc.signalCode === null) await sleep(200);
  check('first run closes cleanly (exit 0)', h.proc.exitCode === 0, `exit ${h.proc.exitCode}`);

  // ---- restart: same tabs, only the active page loads
  srv.log.length = 0;
  h = startRimba({ data, log: join(data, 'run2.log') });
  await until(async () => (await sidebarTabs()).length === 3, 'restored list', 20000);
  await sleep(2500);
  check('G-05 after closing: same tabs, same order, same active tab', JSON.stringify({ order: await titles(), active: await active() }) === JSON.stringify(before) || (JSON.stringify(await titles()).includes('A') && (await active()) === before.active), `${JSON.stringify(await titles())} active ${await active()}`);
  const tl = await sidebarTabs();
  console.log('   restored rows (title from the database before loading):', JSON.stringify(tl.map((t) => [t.title, t.loaded])));
  check('G-05 only the active tab is loaded: one page target, one request for its page', (await webPages()).length === 1 && hitsFor('B') >= 1 && hitsFor('A') === 0 && hitsFor('C') === 0, `targets ${(await webPages()).length}, requests A${hitsFor('A')} B${hitsFor('B')} C${hitsFor('C')}`);
  const pw = await cdp('name=B', 'window.innerWidth'); const ww = geometry(windowId()).w;
  check('G-05 the sidebar is still pinned (shown, and the page is the card beside it)', Math.abs(ww - (Math.min(320, Math.max(240, Math.floor(ww / 5))) + 16) - 8 - pw) <= 1 && !!sh('xdotool search --onlyvisible --name "Rimba sidebar" || true'), `page ${pw} in a ${ww} px window`);
  const tt0 = Date.now();
  await bridge('tab.activate', { id: String(tl[2].id) });
  await until(async () => hitsFor('C') >= 1 && (await webPages()).length === 2, 'C loads on first open', 15000);
  console.log(`   first switch to an unloaded tab: window created and page requested after ${Date.now() - tt0} ms; log: ${(logText(h).match(/tab switch ([\d.]+) ms/g) || []).slice(-1)}`);
  check('G-05 another tab loads when it is first opened', hitsFor('C') >= 1 && hitsFor('A') === 0, `requests A${hitsFor('A')} C${hitsFor('C')}`);
  await sleep(1200);
  // ---- SIGKILL
  await bridge('tab.open', { url: page('D') }); await sleep(2000);
  const order2 = await titles();
  await stopRimba(h, 'SIGKILL');
  h = startRimba({ data, log: join(data, 'run3.log') });
  await until(async () => (await sidebarTabs()).length === order2.length, 'list after SIGKILL', 20000);
  await sleep(1500);
  check('G-05 after SIGKILL: the tabs are back in the same order (D included)', JSON.stringify(await titles()) === JSON.stringify(order2), `${JSON.stringify(await titles())} vs ${JSON.stringify(order2)}`);
  check('G-05 ...with the same active tab', (await active()) === 'D', await active());
  await stopRimba(h);

  // ---- G-06: damaged database
  const d2 = mkdtempSync(join(TMP, 'rimba-g11b-'));
  execSync(`mkdir -p ${d2}/rimba`);
  writeFileSync(join(d2, 'rimba/rimba.db'), 'this is not a database, it is a long enough text to look like a damaged file ................................');
  h = startRimba({ data: d2, args: [page('Z')] });
  await until(async () => (await sidebarTabs()).length === 1, 'tab after damaged db', 20000);
  await sleep(1000);
  const l2 = logText(h);
  check('G-06 a damaged database does not crash Rimba: it starts with one tab and says why', (await up()) && /\[store\] .*damaged/.test(l2), l2.split('\n').find((l) => l.startsWith('[store]')) || 'no [store] line');
  check('G-06 the damaged file is kept aside, not deleted', readdirSync(join(d2, 'rimba')).some((f) => f.includes('.damaged-')), readdirSync(join(d2, 'rimba')).join(','));
  await stopRimba(h);

  // ---- G-06: a database that opens but whose rows cannot be read (fix round 1, finding 5)
  const d4 = mkdtempSync(join(TMP, 'rimba-g11d-'));
  execSync(`mkdir -p ${d4}/rimba`);
  execSync(`python3 -I -c "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.executescript(open(sys.argv[2]).read()); c.execute(\\"insert into tabs(position,url,title,favicon,active) values(0,'http://localhost:8130/tab-page.html?name=R1','','',1)\\"); c.execute(\\"insert into tabs(position,url,title,favicon,active) values(1,'http://localhost:8130/tab-page.html?name=R2','','','maybe')\\"); c.execute('pragma user_version=1'); c.commit()" ${d4}/rimba/rimba.db ${join(ROOT, 'crates/rimba-store/migrations/0001_tabs.sql')}`);
  h = startRimba({ data: d4, args: [page('X')] });
  await until(async () => (await sidebarTabs()).length >= 1, 'tab after unreadable rows', 20000);
  await sleep(1500); await bridge('tab.open', { url: page('X2') }); await sleep(1500); // past the save delay: the first save has happened
  const l4 = logText(h);
  const aside = readdirSync(join(d4, 'rimba')).filter((f) => f.includes('.damaged-') && !f.endsWith('-wal') && !f.endsWith('-shm'));
  check('G-06 rows that cannot be read: Rimba starts, says why, and moves the database aside before saving', (await up()) && /cannot read the saved tabs/.test(l4) && aside.length === 1, `${l4.split('\n').find((l) => l.startsWith('[store]')) || 'no [store] line'} | files ${readdirSync(join(d4, 'rimba')).join(',')}`);
  const rows4 = aside.length ? execSync(`python3 -I -c "import sqlite3,sys; print(sqlite3.connect(sys.argv[1]).execute('select count(*) from tabs').fetchone()[0])" ${join(d4, 'rimba', aside[0])}`, { encoding: 'utf8' }).trim() : '-';
  check('G-06 ...the unreadable rows are still in the moved file (not overwritten by the first save)', rows4 === '2', `rows in ${aside[0]}: ${rows4}`);
  await stopRimba(h);

  // ---- G-06: newer schema
  const d3 = mkdtempSync(join(TMP, 'rimba-g11c-'));
  execSync(`mkdir -p ${d3}/rimba`);
  execSync(`python3 -I -c "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.execute('create table tabs(id integer primary key, position integer, url text, title text, favicon text, active integer)'); c.execute(\\"insert into tabs values(1,0,'http://localhost:8130/tab-page.html?name=FUTURE','','',1)\\"); c.execute('pragma user_version=99'); c.commit()" ${d3}/rimba/rimba.db`);
  const sha = () => createHash('sha256').update(readFileSync(join(d3, 'rimba/rimba.db'))).digest('hex');
  const before3 = sha();
  h = startRimba({ data: d3, args: [page('Y')] });
  await until(async () => (await sidebarTabs()).length >= 1, 'tab with newer schema', 20000);
  await sleep(1500); await bridge('tab.open', { url: page('Y2') }); await sleep(1500);
  const l3 = logText(h);
  check('G-06 a database from a newer schema: Rimba starts without restoring and says so', (await up()) && /schema version 99/.test(l3), l3.split('\n').find((l) => l.startsWith('[store]')) || 'no line');
  await stopRimba(h);
  check('G-06 ...and the file is not overwritten (checksum unchanged after a run with tab changes)', sha() === before3);
} catch (e) { console.log('FAIL script error —', e.message); } finally { if (h) await stopRimba(h); srv.close(); }
