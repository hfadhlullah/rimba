// G-05, G-06, G-08 (phase 3): history. Starts from a copy of a phase 2 database (schema 1, three
// saved tabs): the tabs come back and the schema becomes the current one (3 since the favorites table was added). Pages are visited and one retitles
// itself after loading; after a restart on the same data directory the bar finds it by title and
// by host with the title it finally had. Pages that are not history are checked against the
// `history` table: rimba:, about:, data:, file:, chrome:, a sign-in popup, a page that failed to
// load, an HTTP error page. Also: a newer-schema file is not touched, a corrupt one is moved aside.
// Usage: OUT=<dir> node g21-history.mjs     (see run.sh)
import { execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, readdirSync, writeFileSync, statSync, existsSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { join } from 'node:path';
import { sleep, cdp, sh, geometry, click, bridge, check, startRimba, stopRimba, logText, until, serve, webPages, sidebarTabs, targets, ROOT, TMP } from './lib.mjs';

const page = (title, body = '', script = '') => (req, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end(`<!doctype html><meta charset=utf-8><title>${title}</title>${body}<script>${script}</script>`); };
const srv = serve(8141, {
  '/a.html': page('Early', '<p>a</p>', "setTimeout(() => { document.title = 'Final Title A'; }, 700)"),
  '/b.html': page('Plain B'),
  '/typed.html': page('Typed page'),
  '/pop.html': page('Pop opener', '<button id="o" style="font:24px sans-serif;padding:20px" onclick="window.open(\'/popped.html\', \'p\', \'popup,width=400,height=300\')">open</button>'),
  '/popped.html': page('POPPED SIGNIN'),
  '/nothere.html': (req, res) => { res.writeHead(404, { 'content-type': 'text/html' }); res.end('<!doctype html><title>Missing page</title>nope'); },
});
const py = (db, sql) => JSON.parse(execFileSync('python3', ['-I', '-c', 'import sqlite3,sys,json; c=sqlite3.connect("file:"+sys.argv[1]+"?mode=ro", uri=True); print(json.dumps(c.execute(sys.argv[2]).fetchall()))', db, sql], { encoding: 'utf8' }));
const migration = (n) => readFileSync(join(ROOT, 'crates/rimba-store/migrations', n), 'utf8');
const sleepUntilGone = async (h) => { for (let i = 0; i < 100 && h.proc.exitCode === null && h.proc.signalCode === null; i++) await sleep(100); };

// A phase 2 database: schema 1, three tabs (the middle one active) and the pinned state.
const data = mkdtempSync(join(TMP, 'rimba-hist-'));
mkdirSync(join(data, 'rimba'));
const db = join(data, 'rimba/rimba.db');
execFileSync('python3', ['-I', '-c', `
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.executescript(sys.argv[2])
for i, n in enumerate(['P1', 'P2', 'P3']):
    c.execute("insert into tabs (position, url, title, favicon, active) values (?, ?, ?, '', ?)", (i, 'http://localhost:8141/tab-page.html?name=' + n, 'Tab ' + n, int(n == 'P2')))
c.execute("insert into ui_state values ('pinned', '0')")
c.execute('pragma user_version = 1')
c.commit()
`, db, migration('0001_tabs.sql')]);
check('setup: a phase 2 database (schema 1, 3 tabs)', JSON.stringify(py(db, 'pragma user_version')) === '[[1]]' && JSON.stringify(py(db, 'select count(*) from tabs')) === '[[3]]');

const barOpen = () => sh('xdotool search --onlyvisible --name "Rimba command bar" 2>/dev/null || true').split('\n').filter(Boolean)[0];
const bar = (expr) => cdp('#cmdbar', expr);
const type = (t) => sh(`xdotool type --delay 12 -- "${t}"`);
const barRows = () => bar(`Array.from(document.querySelectorAll('.cmd__row')).map(r => ({ kind: r.dataset.kind, t: r.querySelector('.cmd__t').textContent, m: r.querySelector('.cmd__m')?.textContent ?? '' }))`);
const mainWin = () => {
  for (const id of sh('xdotool search --onlyvisible --name .').split('\n').filter(Boolean)) {
    if (/^Rimba (command bar|sidebar|drop zone)$/.test(sh(`xdotool getwindowname ${id} 2>/dev/null || true`))) continue;
    const m = /Geometry: (\d+)x(\d+)/.exec(sh(`xdotool getwindowgeometry ${id}`));
    if (m && +m[1] > 400 && +m[2] > 300 && /IsViewable/.test(sh(`xwininfo -id ${id} 2>&1 || true`))) return id;
  }
  throw new Error('no Rimba window');
};
const nav = async (url, wait = 1800) => { await bridge('nav.go', { url }); await sleep(wait); };
let h;
try {
  // ===== G-08: the upgrade keeps the tabs =====
  h = startRimba({ data });
  await until(async () => (await sidebarTabs()).length === 3, 'the three saved tabs', 15000);
  await until(async () => (await sidebarTabs()).some((t) => t.active), 'the active row', 15000);
  check('G-08 a phase 2 database opens: all three tabs are restored, the middle one active', (await sidebarTabs()).map((t) => t.title + (t.active ? '*' : '')).join() === 'Tab P1,Tab P2*,Tab P3', JSON.stringify((await sidebarTabs()).map((t) => t.title)));
  await sleep(1500);
  check('G-08 the schema is now 4, with the history table', JSON.stringify(py(db, 'pragma user_version')) === '[[4]]' && py(db, "select count(*) from sqlite_master where name in ('history','history_fts')")[0][0] === 2);
  check('G-08 the saved tabs are still in the file', py(db, 'select count(*) from tabs')[0][0] === 3, JSON.stringify(py(db, 'select position, url from tabs')));

  // ===== G-05 / G-06: visit pages =====
  await nav('http://localhost:8141/a.html', 2500);
  await nav('http://localhost:8141/b.html');
  // not history
  await nav('data:text/html,<title>DATA PAGE</title>hello');
  await nav('about:blank');
  await nav('file:///etc/hostname');
  await nav('chrome://version/', 2500);
  await nav('rimba://ui/index.html#typed');
  await nav('http://localhost:1/', 2500);          // connection refused: an error page
  await nav('http://localhost:8141/nothere.html'); // an HTTP 404 page
  // a sign-in popup
  await nav('http://localhost:8141/pop.html', 2000);
  const r = await cdp('pop.html', `(() => { const r = document.getElementById('o').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  const g = geometry(mainWin());
  sh(`xdotool mousemove ${g.x + r[0] - 30} ${g.y + r[1] - 20}`); await sleep(150); await click(g.x + r[0], g.y + r[1]); await sleep(2500);
  const popped = (await targets()).filter((t) => t.url.includes('popped.html'));
  check('setup: the sign-in popup opened', popped.length === 1, popped.map((t) => t.url).join());
  await cdp('popped.html', 'window.close()').catch(() => {}); await sleep(1000);
  // a typed address through the bar
  await click(g.x + 900, g.y + 500);
  sh('xdotool key ctrl+l'); await until(() => barOpen(), 'the bar', 4000); type('http://localhost:8141/typed.html');
  await sleep(300); sh('xdotool key Return'); await sleep(2500);

  const rows = py(db, 'select url, title, visit_count, typed_count from history order by url');
  console.log('   history rows:', JSON.stringify(rows));
  const row = (needle) => rows.find((x) => x[0].includes(needle));
  check('G-05 a visited page is recorded with the title it finally had (it retitled itself after loading)', row('/a.html')?.[1] === 'Final Title A', JSON.stringify(row('/a.html')));
  check('G-05 a plain page is recorded with its title', row('/b.html')?.[1] === 'Plain B', JSON.stringify(row('/b.html')));
  check('G-05 an address typed in the bar is marked typed', row('/typed.html')?.[3] === 1 && row('/typed.html')?.[1] === 'Typed page', JSON.stringify(row('/typed.html')));
  check('G-05 a page opened by a plain navigation is not marked typed', row('/a.html')?.[3] === 0);
  const bad = rows.filter((x) => !/^https?:\/\/localhost:8141\//.test(x[0]) || /nothere|popped/.test(x[0]));
  check('G-06 nothing but http(s) pages is in the table (no rimba:, about:, data:, file:, chrome:)', rows.every((x) => /^https?:\/\//.test(x[0])), JSON.stringify(rows.map((x) => x[0])));
  check('G-06 the sign-in popup is not recorded', !rows.some((x) => /popped/.test(x[0]) || /POPPED/.test(x[1])), JSON.stringify(rows.map((x) => x[0])));
  check('G-06 the page that failed to load (connection refused) is not recorded', !rows.some((x) => x[0].includes('localhost:1/')));
  check('G-06 the HTTP 404 page is not recorded', !rows.some((x) => x[0].includes('nothere')));
  check('G-06 the overlays are not recorded', !rows.some((x) => x[0].startsWith('rimba')), '');
  check('G-06 the table holds exactly the pages that should be there', bad.length === 0, JSON.stringify(bad));
  // The data directory and the database files are for the owner only (review finding 5).
  {
    const mode = (p) => (statSync(p).mode & 0o777).toString(8);
    const modes = { dir: mode(join(data, 'rimba')), db: mode(db), ...Object.fromEntries(['-wal', '-shm'].filter((e) => existsSync(db + e)).map((e) => [e, mode(db + e)])) };
    check('G-08 the data directory is 700 and the database files 600 (db, -wal, -shm)', modes.dir === '700' && modes.db === '600' && Object.keys(modes).length === 4 && Object.entries(modes).every(([k, v]) => k === 'dir' || v === '600'), JSON.stringify(modes));
  }
  await stopRimba(h); await sleepUntilGone(h); await sleep(1500);

  check('G-06 the error page that replaced a recorded page did not change its title', row('/pop.html')?.[1] === 'Pop opener', JSON.stringify(row('/pop.html')));

  // ===== G-05: after a restart on the same data directory =====
  h = startRimba({ data });
  await until(async () => (await sidebarTabs()).length >= 3, 'tabs after the restart', 15000);
  await sleep(1500);
  // A restart, and a reload, are not visits (review finding 3): the counts did not move.
  const counts = () => JSON.stringify(py(db, 'select url, visit_count from history order by url'));
  check('G-05 a restart does not count the restored tabs as visits again', counts() === JSON.stringify(rows.map((x) => [x[0], x[2]])), `${counts()} vs ${JSON.stringify(rows.map((x) => [x[0], x[2]]))}`);
  await bridge('nav.reload'); await sleep(2500);
  check('G-05 a reload (the reload button) is not a visit', counts() === JSON.stringify(rows.map((x) => [x[0], x[2]])), counts());
  const g2 = geometry(mainWin());
  await click(g2.x + 900, g2.y + 500); await sleep(300);
  sh('xdotool key ctrl+t'); await until(() => barOpen(), 'the bar after the restart', 4000);
  type('final title'); await sleep(500);
  let br = await barRows();
  const byTitle = br.find((x) => x.kind === 'history' && x.t === 'Final Title A');
  check('G-05 after a restart the bar finds the page by its title (the one it finally had)', !!byTitle && byTitle.m === 'localhost', JSON.stringify(br.filter((x) => x.kind === 'history')));
  sh('xdotool key ctrl+a'); type('localhost'); await sleep(500);
  br = await barRows();
  const hist = br.filter((x) => x.kind === 'history');
  check('G-05 and by its host', hist.length >= 1 && hist.every((x) => x.m === 'localhost'), JSON.stringify(hist));
  sh('xdotool key ctrl+a'); type('typed pa'); await sleep(500);
  br = await barRows();
  check('G-05 a longer query uses the index and finds the typed page ("Typed page")', br.some((x) => x.kind === 'history' && x.t === 'Typed page'), JSON.stringify(br.filter((x) => x.kind === 'history')));
  sh('xdotool key ctrl+a'); type('pl'); await sleep(500);
  br = await barRows();
  check('G-05 a two-letter query finds a title that starts with it ("Plain B")', br.some((x) => x.kind === 'history' && x.t === 'Plain B'), JSON.stringify(br.filter((x) => x.kind === 'history')));
  sh('xdotool key Escape'); await sleep(400);
  const countBefore = py(db, 'select visit_count from history where url like "%b.html"')[0][0];
  await stopRimba(h); await sleepUntilGone(h); await sleep(1000);

  // ===== G-08: newer schema untouched, corrupt file moved aside =====
  const newer = mkdtempSync(join(TMP, 'rimba-newer-')); mkdirSync(join(newer, 'rimba'));
  const ndb = join(newer, 'rimba/rimba.db');
  execFileSync('python3', ['-I', '-c', 'import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.executescript(sys.argv[2]); c.execute("insert into tabs (position,url,title,favicon,active) values (0,\'http://localhost:8141/b.html\',\'x\',\'\',1)"); c.execute("pragma user_version = 9"); c.commit()', ndb, migration('0001_tabs.sql')]);
  const sha = (f) => createHash('sha256').update(readFileSync(f)).digest('hex');
  const shaBefore = sha(ndb);
  h = startRimba({ data: newer, args: ['http://localhost:8141/b.html'] });
  await sleep(6000);
  const nlog = logText(h);
  await stopRimba(h); await sleepUntilGone(h); await sleep(800);
  check('G-08 a database from a newer Rimba is refused, with a note in the log', /schema version 9/.test(nlog), (nlog.match(/\[store\][^\n]*/) || ['no [store] line'])[0]);
  check('G-08 ...and the file is byte-for-byte what it was (no history written either)', sha(ndb) === shaBefore && py(ndb, 'pragma user_version')[0][0] === 9);
  const bad2 = mkdtempSync(join(TMP, 'rimba-bad-')); mkdirSync(join(bad2, 'rimba'));
  writeFileSync(join(bad2, 'rimba/rimba.db'), 'this is not a database, padding padding padding padding padding padding padding');
  h = startRimba({ data: bad2, args: ['http://localhost:8141/b.html'] });
  await sleep(6000);
  const aside = readdirSync(join(bad2, 'rimba')).filter((f) => f.includes('.damaged-'));
  check('G-08 a corrupt file is moved aside, not deleted, and a fresh database with history is made', aside.length === 1 && readFileSync(join(bad2, 'rimba', aside[0]), 'utf8').startsWith('this is not') && py(join(bad2, 'rimba/rimba.db'), 'pragma user_version')[0][0] === 4, aside.join());
  check('G-05 the fresh database already records the page that loaded', py(join(bad2, 'rimba/rimba.db'), 'select count(*) from history')[0][0] >= 1);
  await stopRimba(h);
  void countBefore;
} catch (e) {
  console.log('FAIL script error —', e.message, e.stack?.split('\n')[1]);
} finally {
  if (h) await stopRimba(h);
  srv.close();
  console.log('data:', data);
}
