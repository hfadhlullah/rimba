# Runs checks of tools/e2e on GitHub's Windows machine against the laid-out Rimba
# (target\Rimba-windows-x64), one after the other: they share one desktop.
#   tools\windows\e2e.ps1 w01-panels.mjs g10-tabs.mjs ...
# Logs, screenshots and summary.txt go to target\e2e. Fails when a check fails.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\..')
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'this takes over the mouse and the keyboard: GitHub only' }
$out = Join-Path $PWD 'target\e2e'
$bin = Join-Path $PWD 'target\e2e-bin'
New-Item -ItemType Directory $out, $bin -Force | Out-Null

# The X tools the checks call, answered for Windows (it goes by the name it is started with).
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /optimize /platform:x64 `
  /r:System.Drawing.dll,System.Windows.Forms.dll "/out:$bin\xdotool.exe" tools\windows\xdotool.cs
if ($LASTEXITCODE) { throw 'xdotool.cs does not compile' }
Copy-Item "$bin\xdotool.exe" "$bin\xprop.exe"
Copy-Item "$bin\xdotool.exe" "$bin\xwininfo.exe"
# The checks call Python by its Linux name.
$python = (Get-Command python).Source
$python3 = Join-Path (Split-Path $python) 'python3.exe'
if (-not (Test-Path $python3)) { Copy-Item $python $python3 }
$env:PATH = "$(Split-Path $python);$env:PATH"
$env:PATH = "$bin;$env:PATH"
$env:E2E_TMP = Join-Path $env:RUNNER_TEMP 'e2e'
New-Item -ItemType Directory $env:E2E_TMP -Force | Out-Null

$size = if ($env:E2E_SIZE) { $env:E2E_SIZE -split 'x' } else { '1440', '900' }
xdotool resolution $size[0] $size[1]
xdotool resolution $size[0] $size[1]

# The runner's own windows out of the way.
(New-Object -ComObject Shell.Application).MinimizeAll()

$failed = @()
foreach ($check in $args | ForEach-Object { $_ }) {
  $name = [IO.Path]::GetFileNameWithoutExtension($check)
  Write-Host "::group::$check"
  $env:SHOTS = Join-Path $out $name
  New-Item -ItemType Directory $env:SHOTS -Force | Out-Null
  $log = "$out\$name.log"
  # One that hangs is ended, so that the others run.
  $p = Start-Process node -ArgumentList "tools\e2e\$check" -PassThru -NoNewWindow `
    -RedirectStandardOutput $log -RedirectStandardError "$out\$name.err"
  $null = $p.Handle
  $limit = if ($env:E2E_LIMIT) { [int]$env:E2E_LIMIT } else { 600 }
  $done = $p.WaitForExit($limit * 1000)
  if (-not $done) { $p.Kill(); 'FAIL ended by the time limit' | Add-Content $log }
  Get-Content $log | Write-Host
  Get-Content "$out\$name.err" -Tail 30 | Write-Host
  Get-ChildItem $env:E2E_TMP -Recurse -Filter rimba.log -ErrorAction SilentlyContinue |
    ForEach-Object { Copy-Item $_.FullName "$out\$name-$($_.Directory.Name).log" -Force }
  $panics = @(Get-ChildItem $env:E2E_TMP -Recurse -Filter *.log -ErrorAction SilentlyContinue |
    Select-String -Pattern 'panicked at')
  $dumps = @(Get-ChildItem $env:E2E_TMP -Recurse -Filter *.dmp -ErrorAction SilentlyContinue)
  Get-Process rimba -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep 1
  $lines = Get-Content $log
  $bad = @($lines | Where-Object { $_ -match '^FAIL' }).Count
  $line = '{0}: {1} passed, {2} failed, {3} skipped, exit code {4}, {5} panics, {6} crash dumps' -f $check,
    @($lines | Where-Object { $_ -match '^PASS' }).Count, $bad,
    @($lines | Where-Object { $_ -match '^SKIP' }).Count, $(if ($done) { $p.ExitCode } else { 'none' }), $panics.Count, $dumps.Count
  $line | Add-Content "$out\summary.txt"
  $panics | Select-Object -First 5 | Out-String | Write-Host
  if ($bad -or -not $done -or $p.ExitCode -or $panics.Count -or $dumps.Count) { $failed += $check }
  Get-ChildItem $env:E2E_TMP | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
  Write-Host '::endgroup::'
  Write-Host $line
}
if ($failed) { throw "failed: $($failed -join ', ')" }
