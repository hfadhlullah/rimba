// Navigate the page view to rimba://ui/index.html through the sidebar's own nav.go; read what the page shows.
import { sleep, cdp, targets } from './lib.mjs';
await cdp('#sidebar', "fetch('rimba://ui/_bridge/nav.go?url=' + encodeURIComponent('rimba://ui/index.html'), {method:'POST'}).then(()=>1)");
await sleep(2000);
const t = (await targets()).filter((x) => x.type === 'page').map((x) => x.url);
console.log('targets', JSON.stringify(t));
const txt = await cdp('rimba://ui/index.html', "document.title + ' | ' + document.body.innerText").catch((e) => 'ERR ' + e.message);
console.log((txt.startsWith('Not available | ') && !txt.includes('<p') ? 'PASS' : 'FAIL') + ' typed rimba:// shows the explanation — ' + txt);
