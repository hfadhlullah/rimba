// Security: web content must not reach the Rust bridge. A page at
// http://localhost:8124/bridge-attack.html calls rimba://ui/_bridge/... with <img> and a no-cors
// fetch (log, nav.go to a file: URL, window.min, sidebar.pin). All must be refused, while the
// sidebar's own call still works. Start Rimba on http://localhost:8124/bridge-attack.html
// (python3 -m http.server 8124 in tools/adblock-test) with RIMBA_LOG pointing at its stderr log.
import { sleep, cdp, pageUrl, windowId, sh, check } from './lib.mjs';
import { readFileSync } from 'node:fs';

const log = () => readFileSync(process.env.RIMBA_LOG || '/tmp/claude-1000/rimba.log', 'utf8');
const wid = windowId();
await sleep(2500); // the page ran its attack on load
await cdp('#sidebar', "fetch('rimba://ui/_bridge/log?msg=FROM_SIDEBAR_OK', { method: 'POST' }).then(() => 1)");
await sleep(500);
const l = log();
check('sidebar bridge call still works', l.includes('[ui] FROM_SIDEBAR_OK'));
check('web <img> call to the bridge is refused', !l.includes('BRIDGE_FROM_WEB_IMG'));
check('web no-cors fetch to the bridge is refused', !l.includes('BRIDGE_FROM_WEB_FETCH'));
check('refusals are logged', l.includes('[bridge] refused'));
check('web page could not navigate (nav.go file:)', (await pageUrl()).startsWith('http://localhost:8124/'), await pageUrl());
check('web page could not minimise the window', !sh(`xprop -id ${wid} _NET_WM_STATE`).includes('HIDDEN'));
check('web page could not pin the sidebar', !l.includes('[sidebar] pinned=true'));
