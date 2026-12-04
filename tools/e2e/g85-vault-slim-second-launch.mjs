// G-85 (run 2026-12-03-lighter-faster, review finding 1): Rimba Vault is loaded from a slim copy
// in extensions-slim/ (English and the system language). A second launch, which hands its URL to
// the running Rimba, must never delete the copy the running Rimba loaded, even in another
// language: with Rimba running in English, a launch in German on the same profile leaves the
// English copy in place and the vault still serves its own pages. Old copies go only at the next
// start of the Rimba that owns the profile.
import { readdirSync } from 'node:fs';
import { join } from 'node:path';
import { mkdtempSync } from 'node:fs';
import { sleep, cdp, check, startRimba, stopRimba, until, serve, webPages, targets, TMP, results } from './lib.mjs';

const ID = 'gagabdjcheiaogihddpjjkcgdkhnkegp';
const PORT = 8985;
const srv = serve(PORT, { '/a.html': (_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<!doctype html><title>A</title>a'); } });
const data = mkdtempSync(join(TMP, 'rimba-g85-'));
const slim = () => { try { return readdirSync(join(data, 'rimba/extensions-slim')).sort(); } catch { return []; } };
const vaultServes = () => cdp('sidepanel-disabled', `fetch('/popup/index.html').then(r => r.ok, () => false)`);
const en = { LANG: 'en_US.UTF-8', LANGUAGE: '', LC_ALL: '', LC_MESSAGES: '' };
const de = { LANG: 'de_DE.UTF-8', LANGUAGE: '', LC_ALL: '', LC_MESSAGES: '' };
let a, b, c;
try {
  a = startRimba({ data, env: en, args: [`http://localhost:${PORT}/a.html`] });
  await until(async () => (await webPages()).some((p) => p.url.includes('/a.html')), 'page', 30000);
  await until(async () => (await targets()).some((t) => t.url.startsWith(`chrome-extension://${ID}/sidepanel-disabled.html`)), 'vault helper', 20000);
  const before = slim();
  check('the running Rimba loaded an English copy', before.some((n) => n.endsWith('-en-en')), JSON.stringify(before));
  // The helper is listed before its document commits (a relative fetch fails then): wait for it.
  const servesBefore = await until(async () => (await vaultServes()) === true, 'the vault serving', 5000).then(() => true, () => false);
  check('the vault serves its pages before', servesBefore);

  // A second launch in German: it hands over and ends.
  b = startRimba({ data, env: de, args: [`http://localhost:${PORT}/a.html?second`] });
  for (let i = 0; i < 100; i++) { try { process.kill(b.proc.pid, 0); } catch { break; } await sleep(100); }
  await sleep(1000);
  const after = slim();
  check('Finding 1: after a second launch in German the English copy is still there', after.some((n) => n.endsWith('-en-en')), JSON.stringify(after));
  check('Finding 1: the running Rimba\'s vault still serves its pages', (await vaultServes()) === true);
  await stopRimba(a); a = null;

  // The owner's next start (in German) keeps only its own copy.
  c = startRimba({ data, env: de, args: [`http://localhost:${PORT}/a.html`] });
  await until(async () => (await webPages()).some((p) => p.url.includes('/a.html')), 'page again', 30000);
  await sleep(2000);
  const owner = slim();
  check('the next start of the profile owner keeps only its own copy', owner.length === 1 && owner[0].endsWith('-en-de'), JSON.stringify(owner));
} catch (e) {
  check('ran to the end', false, String(e));
} finally {
  for (const h of [a, b, c]) if (h) await stopRimba(h);
  srv.close();
}
process.exit(results.every((r) => r.ok) ? 0 : 1);
