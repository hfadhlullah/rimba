// Windows: what Rimba takes with one tab, by process, as Task Manager counts it (the private
// working set). It prints; it fails only when a number cannot be had.
import { mkdtempSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, until, startRimba, stopRimba, sidebarTabs, targets, check, results, TMP } from './lib.mjs';

const PORT = 8434;
const server = createServer((_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>Page</title><h1>Hello</h1>'); }).listen(PORT, '127.0.0.1');
const script = join(TMP, 'processes.ps1');
writeFileSync(script, `$m = @{}; Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | ForEach-Object { $m[[int]$_.IDProcess] = $_ }
Get-CimInstance Win32_Process -Filter "Name='rimba.exe'" | ForEach-Object { $p = $m[[int]$_.ProcessId]; @{ line = $_.CommandLine; own = $p.WorkingSetPrivate; commit = $p.PrivateBytes } } | ConvertTo-Json -Compress`);
const processes = () => [].concat(JSON.parse(execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script], { encoding: 'utf8' })));
for (const [what, args] of [['as shipped', []], ['no spare renderer', ['--disable-features=SpareRendererForSitePerProcess']]]) {
  const h = startRimba({ data: mkdtempSync(join(TMP, 'rimba-w11-')), args: [...args, `http://localhost:${PORT}/`] });
  try {
    await until(async () => (await sidebarTabs())?.length === 1, 'the first tab', 40000);
    await sleep(12000);
    const all = processes().map((p) => ({ type: [/--type=([\w-]+)/.exec(p.line)?.[1] ?? 'browser', /--utility-sub-type=\w+\.mojom\.(\w+)/.exec(p.line)?.[1], /--extension-process/.exec(p.line)?.[0]].filter(Boolean).join(' '), own: p.own / 2 ** 20, commit: p.commit / 2 ** 20 }));
    for (const p of all.sort((a, b) => b.own - a.own)) console.log(`   ${p.own.toFixed(0).padStart(5)} MB (commit ${p.commit.toFixed(0)}) ${p.type}`);
    if (what === 'as shipped') for (const t of await targets()) console.log(`   ${t.type} ${t.url.slice(0, 80)}`);
    const sum = all.reduce((a, p) => a + p.own, 0);
    check(`${what}: measured`, sum > 50, `${sum.toFixed(0)} MB in ${all.length} processes`);
  } catch (e) { check(`${what}: measured`, false, e.message); } finally { await stopRimba(h); }
}
server.close();
process.exit(results.some((r) => !r.ok) ? 1 : 0);
