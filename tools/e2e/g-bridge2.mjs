// G-08: the rimba:// trust check with many tabs: a page in a background tab, and in the active
// one, calls the bridge with <img> and a no-cors fetch; all refused. The sidebar's own call works.
import { sleep, cdp, sh, startRimba, stopRimba, logText, until, serve, webPages, bridge, check, sidebarTabs, targets, dbRows, boxWin, named } from './lib.mjs';
const srv = serve(8130);
const h = startRimba({ args: ['http://localhost:8130/spike3-page.html?name=A&attack=1'] });
try {
  await until(async () => (await webPages()).length === 1 && (await sidebarTabs()).length === 1, 'A');
  await sleep(1500);
  await bridge('tab.open', { url: 'http://localhost:8130/spike3-page.html?name=B&attack=1' }); await sleep(2000);
  await bridge('tab.open', { url: 'http://localhost:8130/spike3-page.html?name=C' }); await sleep(2000);
  await cdp('name=A', "fetch('rimba://ui/_bridge/window.min', {method:'POST', mode:'no-cors'}).catch(()=>1); fetch('rimba://ui/_bridge/nav.go?url=file%3A%2F%2F%2Fetc%2Fpasswd', {method:'POST', mode:'no-cors'}).catch(()=>1); 1");
  await cdp('name=B', "new Image().src='rimba://ui/_bridge/tab.close?id=1'; 1");
  await sleep(1500);
  await bridge('log', { msg: 'FROM_SIDEBAR_OK' }); await sleep(500);
  const l = logText(h);
  check('the sidebar\'s own bridge call still works', l.includes('[ui] FROM_SIDEBAR_OK'));
  check('web pages in a background tab and in the first tab: <img> and fetch calls are refused', !l.includes('ATTACK_FETCH') && !l.includes('[bridge] window.min') && !l.includes('tab.close id=1') && !/\[bridge\] nav\.go url=file/.test(l), '');
  check('refusals are logged', (l.match(/refused a rimba:\/\//g) || []).length >= 4, (l.match(/refused a rimba:\/\//g) || []).length + ' refusals');
  check('the tabs are all still there', (await sidebarTabs()).length === 3);

  // ---- the other page-to-Rust channels (fix round 2, finding 10): the console messages and window.open
  const before = (await sidebarTabs()).length;
  const forge = "for (let i = 0; i < 25; i++) { console.debug('__rimba:openbg__chrome://version/?n=' + i); console.debug('__rimba:pageclose__'); } console.debug('__rimba:openbg__file:///etc/hostname'); console.debug('__rimba:openbg__http://localhost:8130/tab-page.html?name=FORGED'); 1";
  const noGesture = "for (let i = 0; i < 10; i++) { window.open('http://localhost:8130/tab-page.html?name=NOGESTURE' + i, '_blank'); window.open('chrome://version/', '_blank'); window.open('file:///etc/hostname', 'p' + i, 'popup,width=300,height=300'); } 1";
  await cdp('name=A', forge); await cdp('name=B', forge); await cdp('name=C', forge);
  await cdp('name=A', noGesture); await cdp('name=C', noGesture);
  // and from a frame inside a page
  await cdp('name=A', "const f = document.createElement('iframe'); f.srcdoc = '<script>for (let i = 0; i < 10; i++) { console.debug(\\'__rimba:openbg__http://localhost:8130/tab-page.html?name=FRAMEFORGED\\' + i); window.open(\\'http://localhost:8130/tab-page.html?name=FRAMEOPEN\\' + i); }<\\/script>'; document.body.appendChild(f); 1");
  await sleep(3000);
  const after = await sidebarTabs();
  const bad = (await targets()).filter((t) => /chrome:\/\/version|etc\/hostname|FORGED|NOGESTURE|FRAMEOPEN/.test(t.url));
  check('forged console messages and window.open with no click, from a background tab, the active tab and a frame, open nothing', after.length === before && bad.length === 0, `${before} -> ${after.length} tabs; ${bad.map((t) => t.url).join(' ')}`);
  check('...and the browser still runs with its tabs', (await sidebarTabs()).length === 3);
  // from a popup the page opened with a real gesture: the same refusals
  async function cdpG(match, expression) {
    const t = (await targets()).find((x) => x.url.includes(match));
    const ws = new WebSocket(t.webSocketDebuggerUrl);
    return new Promise((res) => { ws.onopen = () => ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression, userGesture: true } })); ws.onmessage = (m) => { if (JSON.parse(m.data).id === 1) { ws.close(); res(1); } }; });
  }
  sh('xdotool key shift');
  await cdpG('name=A', "window.open('http://localhost:8130/popup-test.html', 'signin', 'popup,width=420,height=360')"); await sleep(3000);
  const popup = (await targets()).find((t) => t.type === 'page' && t.url.includes('popup-test.html'));
  check('setup: a sign-in popup is open', !!popup);
  const refusedBefore = (logText(h).match(/refused a rimba:\/\//g) || []).length;
  await cdp('popup-test.html', "new Image().src = 'rimba://ui/_bridge/window.min'; fetch('rimba://ui/_bridge/tab.close?id=1', {method:'POST', mode:'no-cors'}).catch(()=>1); fetch('rimba://ui/_bridge/nav.go?url=file%3A%2F%2F%2Fetc%2Fpasswd', {method:'POST', mode:'no-cors'}).catch(()=>1); " + forge + "; " + noGesture);
  await sleep(2500);
  const l2 = logText(h);
  check('a popup page: <img> and fetch calls to rimba:// are refused', (l2.match(/refused a rimba:\/\//g) || []).length >= refusedBefore + 3 && !l2.includes('[bridge] window.min') && !/tab\.close id=1/.test(l2), `${(l2.match(/refused a rimba:\/\//g) || []).length - refusedBefore} new refusals`);
  check('a popup page: forged console messages and gestureless window.open open nothing', (await sidebarTabs()).length === before && !(await targets()).some((t) => /chrome:\/\/version|etc\/hostname|FORGED|NOGESTURE/.test(t.url)), `${(await sidebarTabs()).length} tabs`);

  // ---- phase 3 (G-07): web pages cannot read history or drive the command bar
  const refusedA = (logText(h).match(/refused a rimba:\/\//g) || []).length;
  await cdp('name=B', "fetch('rimba://ui/_bridge/cmd.query?q=local&seq=999', {method:'POST', mode:'no-cors'}).catch(()=>1); fetch('rimba://ui/_bridge/cmd.open?mode=new', {method:'POST', mode:'no-cors'}).catch(()=>1); fetch('rimba://ui/_bridge/cmd.go?url=file%3A%2F%2F%2Fetc%2Fpasswd&mode=new&typed=1', {method:'POST', mode:'no-cors'}).catch(()=>1); fetch('rimba://ui/_bridge/cmd.action?name=pin', {method:'POST', mode:'no-cors'}).catch(()=>1); new Image().src='rimba://ui/_bridge/cmd.query?q=a&seq=1000'; new Image().src='rimba://ui/_bridge/cmd.tab?id=1'; const f = document.createElement('iframe'); f.src = 'rimba://ui/_bridge/cmd.query?q=b&seq=1001'; document.body.appendChild(f); const g = document.createElement('iframe'); g.src = 'rimba://ui/index.html#cmdbar'; document.body.appendChild(g); 1");
  await sleep(1800);
  const l3 = logText(h);
  const barVisible = sh('xdotool search --onlyvisible --name "Rimba command bar" 2>/dev/null || true').trim();
  check('G-07 a page calling cmd.query, cmd.open, cmd.go, cmd.action and cmd.tab (fetch, <img>, iframe) is refused', (l3.match(/refused a rimba:\/\//g) || []).length >= refusedA + 6 && !/\[bridge\] cmd\.(query|open|go|action|tab|close|size|history)/.test(l3), `${(l3.match(/refused a rimba:\/\//g) || []).length - refusedA} new refusals`);
  check('G-07 ...the bar did not open and no tab was opened or changed by it', !barVisible && (await sidebarTabs()).length === 3 && !(await targets()).some((t) => t.url.includes('etc/passwd')), barVisible || 'bar not shown');
  const asked = await cdp('#cmdbar', 'JSON.stringify(window.__cmdLog ?? [])');
  check('G-07 the bar\'s own view got no results for those queries', !/999|1000|1001/.test(asked), asked);
  // the bar's own view can use its commands, and its results go to it alone
  await cdp('#sidebar', "fetch('rimba://ui/_bridge/cmd.open?mode=new', {method:'POST'}); 1"); await sleep(600);
  await cdp('#sidebar', "fetch('rimba://ui/_bridge/cmd.query?q=local&seq=7', {method:'POST'}); 1"); await sleep(800);
  const own = await cdp('#cmdbar', 'JSON.stringify(window.__cmdLog ?? [])');
  const pageGot = await cdp('name=B', 'JSON.stringify(window.__cmdLog ?? null)');
  await cdp('#sidebar', "fetch('rimba://ui/_bridge/cmd.close?back=1', {method:'POST'}); 1"); await sleep(300);
  check('G-07 a trusted view can ask (the answer reaches the bar view only; no page has it)', /"seq":7/.test(own) && pageGot === 'null', `bar ${own} page ${pageGot}`);

  // ---- phase 4 (G-11): web pages cannot drive favorites or the toast, and are not sent their data
  await bridge('tab.activate', { id: String((await sidebarTabs())[2].id) }); await sleep(900);
  await bridge('fav.add'); await sleep(900);
  const favCount = () => cdp('#sidebar', `document.querySelectorAll('.favs [data-fav]').length`);
  const favId = await cdp('#sidebar', `document.querySelector('.favs [data-fav]')?.dataset.fav`);
  check('G-11 setup: a favorite exists (added by the sidebar itself)', (await favCount()) === 1 && !!favId, `${await favCount()} favorites`);
  const tabsBefore = (await sidebarTabs()).map((t) => t.id).join();
  const idB = (await sidebarTabs())[1].id;
  const refusedB = (logText(h).match(/refused a rimba:\/\//g) || []).length;
  const mark = logText(h).length;
  const calls = [`fav.open?id=${favId}`, `fav.remove?id=${favId}`, `fav.move?id=${favId}&to=0`, `fav.promote?tab=${idB}&at=0`, 'fav.add', 'toast.undo', 'toast.hide', `cmd.fav?id=${favId}`];
  const forgeFav = calls.map((c) => `fetch('rimba://ui/_bridge/${c}', {method:'POST', mode:'no-cors'}).catch(()=>1); new Image().src='rimba://ui/_bridge/${c}';`).join(' ')
    + " const f = document.createElement('iframe'); f.src = 'rimba://ui/_bridge/fav.remove?id=" + favId + "'; document.body.appendChild(f); const g = document.createElement('iframe'); g.src = 'rimba://ui/index.html#toast'; document.body.appendChild(g); 1";
  await cdp('name=B', forgeFav);
  await cdp('name=C', forgeFav);   // C is the favorite's own page: web content too
  await sleep(2200);
  const l4 = logText(h).slice(mark);
  const toastVisible = sh('xdotool search --onlyvisible --name "Rimba toast" 2>/dev/null || true').trim();
  check('G-11 fav.* and toast.* (fetch, <img>, iframe) from a normal tab and from a favorite\'s own page are refused', (logText(h).match(/refused a rimba:\/\//g) || []).length >= refusedB + 2 * calls.length && !/\[bridge\] (fav|toast)\./.test(l4) && !/\[bridge\] cmd\.fav/.test(l4), `${(logText(h).match(/refused a rimba:\/\//g) || []).length - refusedB} new refusals`);
  check('G-11 ...the favorite and the tab list are unchanged and no toast was shown', (await favCount()) === 1 && (await sidebarTabs()).map((t) => t.id).join() === tabsBefore && !toastVisible, `${await favCount()} favorites, toast ${toastVisible || 'not shown'}`);
  const pageHas = await cdp('name=B', "JSON.stringify([typeof window.rimba, typeof window.__favs])");
  check('G-11 a web page has no rimba bridge object, so no favorite data is delivered to it', pageHas === '["undefined","undefined"]', pageHas);
  // a trusted view still can
  await cdp('#sidebar', `fetch('rimba://ui/_bridge/fav.remove?id=${favId}', {method:'POST'}); 1`); await sleep(900);
  check('G-11 the sidebar\'s own call still works (it removes the favorite)', (await favCount()) === 0, `${await favCount()} favorites`);

  // ---- phase 5 (G-11): web pages cannot reach the Box, its commands or its stored pictures
  const tiny = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==';
  await cdp('#sidebar', `fetch('rimba://ui/_bridge/drop.item?kind=image&title=Boxed&data=' + encodeURIComponent(${JSON.stringify(tiny)}), {method:'POST'}); 1`); await sleep(1500);
  await cdp('#sidebar', "fetch('rimba://ui/_bridge/drop.item?kind=link&title=Linked&data=' + encodeURIComponent('https://example.com/boxed'), {method:'POST'}); 1"); await sleep(1200);
  const boxRows = () => dbRows(h.data, 'SELECT id, kind, title, image, collection_id FROM box_items ORDER BY id');
  const stored = boxRows();
  const pic = stored.find((r) => r[1] === 'image');
  check('G-11 setup: the sidebar saved a picture and a link into the Box', stored.length === 2 && !!pic?.[3], JSON.stringify(stored));
  await bridge('toast.hide'); await sleep(300);
  const tabsB = (await sidebarTabs()).length;
  const refusedC = (logText(h).match(/refused a rimba:\/\//g) || []).length;
  const markC = logText(h).length;
  const boxCalls = ['box.show', 'box.open?id=1', 'box.close', 'box.query?cat=all&q=&limit=60&seq=1', 'box.move?id=1&to=0', 'box.remove?id=1', 'box.remove?id=2', 'box.file?id=1', 'box.tab?id=2', 'box.newcol?name=Forged&item=1', 'box.rename?id=1&name=Forged', 'box.delcol?id=1', 'shelf.collapse?on=1', 'hint.save', 'hint.hold', 'drop.item?kind=link&data=https%3A%2F%2Fexample.com%2Fforged&title=Forged', 'cmd.box?id=2', `_box/${pic?.[3]}`];
  const forgeBox = '(() => { ' + boxCalls.map((c) => `fetch('rimba://ui/_bridge/${c}', {method:'POST', mode:'no-cors'}).catch(()=>1); new Image().src='rimba://ui/_bridge/${c}';`).join(' ')
    + ` fetch('rimba://ui/_box/${pic?.[3]}', {mode:'no-cors'}).catch(()=>1); const im = new Image(); im.onload = () => console.debug('BOX_PICTURE_LOADED'); im.src = 'rimba://ui/_box/${pic?.[3]}'; document.body.appendChild(im);`
    + " const f = document.createElement('iframe'); f.src = 'rimba://ui/index.html#box'; document.body.appendChild(f); const g2 = document.createElement('iframe'); g2.src = 'rimba://ui/_bridge/box.remove?id=1'; document.body.appendChild(g2); })(); 1";
  await cdp('name=B', forgeBox);
  await cdp('name=A', forgeBox);
  await sleep(2200);
  const l5 = logText(h).slice(markC);
  check('G-11 box.*, shelf.*, hint.*, drop.item and _box/ calls (fetch, <img>, iframe) from web pages are refused', (logText(h).match(/refused a rimba:\/\//g) || []).length >= refusedC + 2 * boxCalls.length && !/\[bridge\] (box|shelf|hint|drop|cmd\.box)/.test(l5), `${(logText(h).match(/refused a rimba:\/\//g) || []).length - refusedC} new refusals`);
  check('G-11 ...the Box is unchanged (same rows, no collection), not shown, and no tab changed', JSON.stringify(boxRows()) === JSON.stringify(stored) && dbRows(h.data, 'SELECT count(*) FROM collections')[0][0] === 0 && !boxWin() && (await sidebarTabs()).length === tabsB, `${boxRows().length} rows; box window ${boxWin() || 'not shown'}`);
  const loaded = await cdp('name=B', "document.querySelector('img[src^=\"rimba://ui/_box\"]') ? [document.querySelector('img[src^=\"rimba://ui/_box\"]').naturalWidth] : 'none'");
  check('G-11 a web page cannot load a stored picture (the <img> has no pixels)', JSON.stringify(loaded) === '[0]', JSON.stringify(loaded));
  // the Box's own view can use them
  await cdp('#sidebar', "fetch('rimba://ui/_bridge/box.show', {method:'POST'}); 1"); await sleep(900);
  check('G-11 a trusted view can still open the Box', !!boxWin());
  await cdp('#sidebar', "fetch('rimba://ui/_bridge/box.close?back=1', {method:'POST'}); 1"); await sleep(400);
  // ---- phase 6 (G-09): web pages cannot reach Settings, its commands or change a setting
  const setRows = () => JSON.stringify([dbRows(h.data, 'SELECT key, value FROM settings ORDER BY key'), dbRows(h.data, 'SELECT host FROM adblock_allow')]);
  const setWin = () => named('Rimba Settings');
  const setBefore = setRows();
  const tabsD = (await sidebarTabs()).length;
  const refusedD = (logText(h).match(/refused a rimba:\/\//g) || []).length;
  const markD = logText(h).length;
  const setCalls = ['settings.get', 'settings.open', 'settings.close', 'settings.scan', 'settings.set?key=theme&value=dark', 'settings.set?key=adblock&value=0', 'settings.set?key=search&value=google', 'settings.allow_add?host=evil.test', 'settings.allow_remove?host=evil.test', 'settings.clear?what=history', 'settings.clear?what=cookies', 'settings.clear?what=cache', 'settings.import?browser=chrome', 'settings.import?browser=firefox'];
  const forgeSet = '(() => { ' + setCalls.map((c) => `fetch('rimba://ui/_bridge/${c}', {method:'POST', mode:'no-cors'}).catch(()=>1); new Image().src='rimba://ui/_bridge/${c}';`).join(' ')
    + " const f = document.createElement('iframe'); f.src = 'rimba://ui/index.html#settings'; document.body.appendChild(f); const g2 = document.createElement('iframe'); g2.src = 'rimba://ui/_bridge/settings.set?key=theme&value=light'; document.body.appendChild(g2); })(); 1";
  await cdp('name=B', forgeSet);
  await cdp('name=A', forgeSet);
  await sleep(2200);
  const l6 = logText(h).slice(markD);
  check('G-09 settings.* calls (fetch, <img>, iframe) from web pages are refused', (logText(h).match(/refused a rimba:\/\//g) || []).length >= refusedD + 2 * setCalls.length && !/\[bridge\] settings\./.test(l6) && !/\[settings\] (opened|theme|search|allow|refused)/.test(l6), `${(logText(h).match(/refused a rimba:\/\//g) || []).length - refusedD} new refusals`);
  check('G-09 ...no setting changed, Settings is not shown, and no tab changed', setRows() === setBefore && !setWin() && (await sidebarTabs()).length === tabsD, `${setRows()} window ${setWin() || 'not shown'}`);
  const pageSees = await cdp('name=B', "JSON.stringify([typeof window.rimba, document.documentElement.dataset.theme ?? ''])");
  check('G-09 a web page has no rimba bridge object and no theme attribute', pageSees === '["undefined",""]', pageSees);
  // a trusted view: bad values are refused in Rust, good ones work
  const markE = logText(h).length;
  for (const q of ['key=theme&value=x', 'key=search&value=x', 'key=adblock&value=2', 'key=fav_in_bar&value=yes', 'key=nope&value=1', 'key=theme&value=']) await cdp('#sidebar', `fetch('rimba://ui/_bridge/settings.set?${q}', {method:'POST'}); 1`);
  for (const host of ['a%2Fb', 'https%3A%2F%2Fa.test', 'a.test%3A80', '', 'a%20b']) await cdp('#sidebar', `fetch('rimba://ui/_bridge/settings.allow_add?host=${host}', {method:'POST'}); 1`);
  await sleep(1200);
  const l7 = logText(h).slice(markE);
  check('G-09 bad values from a trusted view (theme x, engine x, adblock 2, unknown key, a host with / or : or a space) are refused in Rust and stored nowhere', (l7.match(/\[settings\] refused/g) || []).length === 11 && setRows() === setBefore, `${(l7.match(/\[settings\] refused/g) || []).length} refusals; ${setRows()}`);
  await cdp('#sidebar', "fetch('rimba://ui/_bridge/settings.set?key=theme&value=dark', {method:'POST'}); 1"); await sleep(700);
  check('G-09 the sidebar\'s own settings.set still works', JSON.stringify(dbRows(h.data, 'SELECT key, value FROM settings')) === '[["theme","dark"]]', setRows());
  await cdp('#sidebar', "fetch('rimba://ui/_bridge/settings.set?key=theme&value=system', {method:'POST'}); 1"); await sleep(400);
} catch (e) { console.log('FAIL script error —', e.message); } finally { await stopRimba(h); srv.close(); }
