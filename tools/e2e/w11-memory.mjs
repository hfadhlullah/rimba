// Windows: what Rimba takes with one tab, by process, as Task Manager counts it (the private
// working set). It prints; it fails only when a number cannot be had.
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { execFileSync, spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { sleep, until, startRimba, stopRimba, sidebarTabs, check, results, TMP } from './lib.mjs';

const PORT = 8434;
const server = createServer((_q, res) => { res.writeHead(200, { 'content-type': 'text/html' }); res.end('<title>Page</title><h1>Hello</h1>'); }).listen(PORT, '127.0.0.1');
const script = join(TMP, 'processes.ps1');
writeFileSync(script, `param($exe)
$m = @{}; Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | ForEach-Object { $m[[int]$_.IDProcess] = $_ }
Get-CimInstance Win32_Process -Filter "Name='$exe'" | ForEach-Object { $p = $m[[int]$_.ProcessId]; @{ line = $_.CommandLine; own = $p.WorkingSetPrivate; commit = $p.PrivateBytes } } | ConvertTo-Json -Compress`);
const processes = (exe) => [].concat(JSON.parse(execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script, exe], { encoding: 'utf8' })));
const measure = (what, exe) => {
  const all = processes(exe).map((p) => ({ type: [/--type=([\w-]+)/.exec(p.line)?.[1] ?? 'browser', /--utility-sub-type=\w+\.mojom\.(\w+)/.exec(p.line)?.[1], /--extension-process/.exec(p.line)?.[0]].filter(Boolean).join(' '), own: p.own / 2 ** 20 }));
  const sum = all.reduce((a, p) => a + p.own, 0);
  check(`${what}: measured`, sum > 50, `${sum.toFixed(0)} MB in ${all.length} processes`);
  console.log('   ' + all.sort((a, b) => b.own - a.own).map((p) => `${p.type} ${p.own.toFixed(0)}`).join(', '));
};
// The same page in the Chrome of this machine, to compare with.
const chrome = join(process.env.ProgramFiles, 'Google/Chrome/Application/chrome.exe');
const c = spawn(chrome, [`--user-data-dir=${mkdtempSync(join(TMP, 'chrome-w11-'))}`, '--no-first-run', '--no-default-browser-check', `http://localhost:${PORT}/`], { stdio: 'ignore' });
await sleep(15000);
measure('Chrome', 'chrome.exe');
try { execFileSync('taskkill', ['/F', '/T', '/PID', String(c.pid)], { stdio: 'ignore' }); } catch {}
for (const [what, off] of [['Rimba, as it comes', ''], ['Rimba with the vault', '+rimba-vault\n']]) {
  const data = mkdtempSync(join(TMP, 'rimba-w11-'));
  mkdirSync(join(data, 'rimba')); writeFileSync(join(data, 'rimba', 'extensions-off'), off);
  const h = startRimba({ data, args: [`http://localhost:${PORT}/`] });
  try {
    await until(async () => (await sidebarTabs())?.length === 1, 'the first tab', 40000);
    await sleep(15000);
    measure(what, 'rimba.exe');
  } catch (e) { check(`${what}: measured`, false, e.message); } finally { await stopRimba(h); }
}
server.close();
process.exit(results.some((r) => !r.ok) ? 1 : 0);
