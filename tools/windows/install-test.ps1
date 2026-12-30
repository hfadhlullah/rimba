# Installs Rimba on GitHub's Windows machine as a person would, over itself, and removes it: no
# administrator, the data unchanged, the program starting each time. Then "Update now" from an older
# test build to this installer (tools/e2e/g111-update.mjs).
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\..')
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'this installs and removes Rimba: GitHub only' }
$setup = Resolve-Path 'target\setup\Rimba-Setup-x64.exe'
$app = "$env:LOCALAPPDATA\Programs\Rimba"
$data = "$env:LOCALAPPDATA\Rimba"
$out = "$PWD\target\install-test"
New-Item -ItemType Directory $out -Force | Out-Null
$failed = 0
function Check($what, $ok, $detail) {
  $line = '{0} {1} - {2}' -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $what, $detail
  if (-not $ok) { $script:failed++ }
  Write-Host $line
  $line | Add-Content "$out\summary.txt"
}
function Install($log, $more) {
  $p = Start-Process $setup -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- $more /LOG=`"$out\$log.txt`"" -PassThru
  $null = $p.Handle
  if (-not $p.WaitForExit(180000)) { $p.Kill(); return 'time limit' }
  $p.ExitCode
}
function Run {
  $p = Start-Process "$app\rimba.exe" -PassThru
  $null = $p.Handle
  $end = (Get-Date).AddSeconds(40)
  do { Start-Sleep -Milliseconds 500; $p.Refresh() } until ($p.MainWindowHandle -ne 0 -or $p.HasExited -or (Get-Date) -gt $end)
  Start-Sleep 3
  $p.Refresh()
  $p
}
function Close($p) {
  $null = $p.CloseMainWindow()
  $done = $p.WaitForExit(20000)
  Get-Process rimba -ErrorAction SilentlyContinue | Wait-Process -Timeout 15 -ErrorAction SilentlyContinue
  $done
}

Check 'it asks for no administrator' ((Get-Content $setup -Raw -Encoding latin1) -match 'level="asInvoker"') $setup
$code = Install 'first'
Check 'it installs' ($code -eq 0 -and (Test-Path "$app\rimba.exe")) "exit code $code"
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Rimba.lnk"
Check 'Rimba is in the Start menu, not on the desktop' ((Test-Path $link) -and -not (Test-Path "$env:USERPROFILE\Desktop\Rimba.lnk")) $link
$entry = Get-ChildItem HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall | Get-ItemProperty | Where-Object DisplayName -eq 'Rimba'
Check 'Windows lists it as an app of this person' ([bool]$entry) "$($entry.DisplayName) $($entry.DisplayVersion)"

$p = Run
Check 'it starts' ($p.MainWindowHandle -ne 0) "window $($p.MainWindowHandle)"
$busy = Start-Process $setup -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /LOG=`"$out\open.txt`"" -PassThru
$null = $busy.Handle
Start-Sleep 8
Check 'over an open Rimba it waits' (-not $busy.HasExited -and -not $p.HasExited) "installer ended $($busy.HasExited), Rimba ended $($p.HasExited)"
'mark' | Set-Content "$data\mark.txt"
New-Item -ItemType Directory "$app\ui" -Force | Out-Null
'old' | Set-Content "$app\ui\left-from-an-old-version.js"
$closed = Close $p
$db = (Get-FileHash "$data\rimba.db").Hash
$done = $busy.WaitForExit(120000)
Check 'Rimba closed, it goes on' ($closed -and $done -and $busy.ExitCode -eq 0) "exit code $($busy.ExitCode)"
Check 'the data is as it was' ((Get-FileHash "$data\rimba.db").Hash -eq $db -and (Test-Path "$data\mark.txt")) $data
Check 'files of the old version are gone' (-not (Test-Path "$app\ui\left-from-an-old-version.js")) "$app\ui"
$p = Run
Check 'it starts after that too' ($p.MainWindowHandle -ne 0) "window $($p.MainWindowHandle)"
$null = Close $p

$u = Start-Process "$app\unins000.exe" -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -PassThru -Wait
Start-Sleep 5
Check 'it can be removed' (-not (Test-Path "$app\rimba.exe") -and -not (Test-Path $link)) "exit code $($u.ExitCode)"
Check 'and the data stays' ((Test-Path "$data\rimba.db") -and (Test-Path "$data\mark.txt")) $data
Remove-Item $data -Recurse -Force

# ---- "Update now": the installed program with an older build's DLL, updated by the real installer
$code = Install 'again'
Copy-Item target\update-test\rimba.dll "$app\rimba.dll" -Force
$env:E2E_APP = $app
$env:NEW = $setup
$env:E2E_SIZE = '1440x900'
try { & tools\windows\e2e.ps1 g111-update.mjs; $ok = $true } catch { $ok = $false; Write-Host $_ }
Check 'an update from an older Rimba (g111)' $ok 'see g111-update.log'
if ($failed) { throw "$failed failed" }
