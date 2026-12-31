# Builds Rimba for Windows and lays out a folder that runs: target\Rimba-windows-x64.
# Needs MSVC's environment (cl, link), the pinned Rust, Python, CEF_PATH (tools\cef.py fetch) and a built
# ui\dist. Unsigned.
#   -Installer   also makes target\setup\Rimba-Setup-x64.exe (Inno Setup 6)
#   -UpdateTest  also makes target\update-test\rimba.dll: an older Rimba that takes its updates from
#                tools\e2e\g111-update.mjs, for that check only
param([switch]$Installer, [switch]$UpdateTest)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot '..\..')
$target = 'x86_64-pc-windows-msvc'
$cef = $env:CEF_PATH
$out = 'target\Rimba-windows-x64'

# CEF's sandbox wants the application as a DLL that its own bootstrap.exe loads. The library
# target is added for this build only: in the manifest it would make every Linux build compile
# Rimba twice.
$manifest = 'crates\rimba\Cargo.toml'
$original = [IO.File]::ReadAllText("$PWD\$manifest")
# The C runtime is linked in: a PC without Microsoft's redistributable runs it.
$env:RUSTFLAGS = '-C target-feature=+crt-static'
# Chromium's sandboxed processes may not load the window system's libraries: they are loaded at
# their first use, which only the browser process gets to.
$link = @('-C', 'link-arg=delayimp.lib')
foreach ($d in 'user32', 'gdi32', 'shell32', 'shlwapi', 'shcore', 'comctl32', 'ole32', 'oleaut32',
  'winmm', 'propsys', 'setupapi', 'powrprof', 'version', 'imm32', 'dwmapi') { $link += '-C', "link-arg=/DELAYLOAD:$d.dll" }
# The DLL cargo made last.
function Newest {
  Get-ChildItem "target\$target\release" -Recurse -Filter rimba.dll | Sort-Object LastWriteTime | Select-Object -Last 1
}
try {
  [IO.File]::WriteAllText("$PWD\$manifest",
    $original + "`n[lib]`nname = `"rimba`"`ncrate-type = [`"cdylib`"]`npath = `"src/main.rs`"`n")
  if ($UpdateTest) {
    Get-Content tools\e2e\update-test.env | ForEach-Object { $n, $v = $_ -split '=', 2; Set-Item "env:$n" $v }
    cargo rustc --release --locked -p rimba --lib --target $target --features update-test -- @link
    New-Item -ItemType Directory target\update-test -Force | Out-Null
    Copy-Item (Newest) target\update-test\rimba.dll
  }
  cargo rustc --release --locked -p rimba --lib --target $target -- @link
} finally {
  [IO.File]::WriteAllText("$PWD\$manifest", $original)
}
$dll = Newest
if (-not $dll) { throw 'cargo made no rimba DLL' }

if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory "$out\licenses" | Out-Null
Copy-Item "$cef\bootstrap.exe" "$out\rimba.exe"
$version = [regex]::Match([IO.File]::ReadAllText("$PWD\Cargo.toml"), '(?m)^version = "([\d.]+)"').Groups[1].Value
python -I tools\windows\resources.py "$out\rimba.exe" assets\icons\rimba.ico $version
Copy-Item $dll.FullName "$out\rimba.dll"
Copy-Item "$cef\*" $out -Include *.dll, *.pak, *.bin, *.dat, vk_swiftshader_icd.json
Copy-Item "$cef\locales" $out -Recurse
# The bindings can fall back to an older CEF of their own without a word (tools\cef.py).
python -I tools\cef.py check $cef
python -I tools\cef.py check $out --built
Copy-Item ui\dist "$out\ui" -Recurse

# Ad blocking works out of the box, with the lists the Linux bundle ships (justfile).
New-Item -ItemType Directory "$out\filters" | Out-Null
foreach ($l in 'easylist', 'easyprivacy', 'fanboy-annoyance') {
  $list = "$out\filters\$l.txt"
  Invoke-WebRequest "https://easylist.to/easylist/$l.txt" -OutFile $list -MaximumRetryCount 4 -RetryIntervalSec 5
  if ((Get-Item $list).Length -lt 100KB -or (Get-Content $list -TotalCount 1) -notmatch '^\[Adblock') {
    throw "$l.txt is not a filter list"
  }
}

# Rimba Vault, as on Linux (justfile): Bitwarden's open-source extension, checked, with the public key
# that gives it the same id in every install; and Vaultwarden for its Local storage
# (tools\windows\vaultwarden.ps1 builds it).
$pin = @{}; Get-Content tools\vault.env | ForEach-Object { $n, $v = $_ -split '=', 2; $pin[$n] = $v }
$get = 'third_party\bitwarden\' + $pin.BW_VER
New-Item -ItemType Directory $get -Force | Out-Null
$zipUrl = "https://github.com/bitwarden/clients/releases/download/browser-v$($pin.BW_VER)/oss-dist-chrome-$($pin.BW_VER).zip"
foreach ($f in @(@('dist.zip', $zipUrl, $pin.BW_ZIP_SHA),
    @('LICENSE_GPL.txt', "https://raw.githubusercontent.com/bitwarden/clients/browser-v$($pin.BW_VER)/LICENSE_GPL.txt", $pin.BW_LIC_SHA))) {
  if (-not (Test-Path "$get\$($f[0])")) { Invoke-WebRequest $f[1] -OutFile "$get\$($f[0])" -MaximumRetryCount 4 -RetryIntervalSec 5 }
  if ((Get-FileHash "$get\$($f[0])" -Algorithm SHA256).Hash -ne $f[2]) { throw "$($f[0]) of Bitwarden is not the pinned one" }
}
$ext = "$out\extensions\rimba-vault"
Expand-Archive "$get\dist.zip" $ext
python -I -c 'import json,sys; p=sys.argv[1]; m=json.load(open(p,encoding=''utf-8'')); m[''key'']=open(sys.argv[2]).read().strip(); json.dump(m,open(p,''w'',encoding=''utf-8''),indent=2)' "$ext\manifest.json" assets\extensions\rimba-vault.pubkey
Copy-Item "$get\LICENSE_GPL.txt" $ext
@"
Rimba Vault is Bitwarden's browser extension $($pin.BW_VER), unmodified except for the
"key" in manifest.json (a fixed extension id). Bitwarden is a trademark of Bitwarden Inc.
Licence: GPL-3.0, see LICENSE_GPL.txt. Source: https://github.com/bitwarden/clients/tree/browser-v$($pin.BW_VER)
(and $zipUrl).
"@ | Set-Content "$ext\NOTICE-RIMBA.txt"
$vw = 'third_party\vaultwarden\' + $pin.VW_VER
New-Item -ItemType Directory "$out\vaultwarden" | Out-Null
Copy-Item "$vw\bin\vaultwarden.exe", "$vw\LICENSE.txt" "$out\vaultwarden"
@"
Vaultwarden $($pin.VW_VER) (AGPL-3.0, see LICENSE.txt), unmodified, built with --features sqlite,vendored_openssl.
Source: https://github.com/dani-garcia/vaultwarden/tree/$($pin.VW_REV)
Rimba runs it for Rimba Vault's Local storage, on 127.0.0.1 only.
"@ | Set-Content "$out\vaultwarden\NOTICE-RIMBA.txt"

# Notices of what is shipped. tools\cef.py leaves CEF's own licence out.
Copy-Item "$cef\CREDITS.html" "$out\licenses\Chromium-CREDITS.html"
Invoke-WebRequest 'https://raw.githubusercontent.com/chromiumembedded/cef/ee5e2fa/LICENSE.txt' `
  -OutFile "$out\licenses\CEF-LICENSE.txt"
python -I tools\windows\notices.py $target "$out\licenses\third-party.txt"
@'
Rimba for Windows 10 and 11 (64-bit).
Not signed, so Windows may warn before it runs: More info, then Run anyway.

Start:  rimba.exe  (or: rimba.exe https://example.com)
Data and logs:  %LOCALAPPDATA%\Rimba
Licences of what it is built from:  the licenses folder

WORKS
  Tabs, favorites, spaces, the Ctrl+Tab list, the command bar (Ctrl+T, Ctrl+L), Settings, the page
  menu, the Box (Ctrl+D or the page menu saves the page), ad blocking, bookmarks from Chrome and Firefox (Settings,
  Search and Box), downloads that can be stopped or moved to the Recycle Bin, and all of it again
  after a restart. Rimba Vault (passwords), in Bitwarden's cloud or on this PC, once
  it is turned on in Settings, Extensions. Dragging inside the
  sidebar, and a tab onto the Save zone. Dragging text, pictures and links from a page, and files from Explorer, onto the Save zone. Settings, About looks
  for a new version and installs it, in a Rimba that came with the installer.

NOT YET
  - Several windows (Ctrl+N), a tab dragged out of the window, split view: these do nothing for now.
  - Opening a saved or downloaded file in its program: Rimba shows it in its folder.
  - "Save page as" and "Screenshot to a file": Rimba says that there is no file dialog.
  - H.264, AAC and protected video.
  - Esc does not close the Ctrl+Tab list: Windows opens the Start menu for Ctrl+Esc.
  - The window layouts Windows 11 offers when the pointer rests on the maximise button.

PLEASE TRY ON YOUR PC (the test machine cannot show these)
  1. The window's corners are round and it has a shadow (Windows 11; Windows 10 stays square).
  2. Sliding the sidebar in, dragging a tab and moving the window look smooth.
  3. Scrolling with a touchpad: in a page, in the sidebar, in Settings.
  4. With a screen at 125% or 150%: nothing is too small, too large or blurred.
  5. With two screens of different scale: drag the window from one to the other.
  6. Typing Japanese, Chinese or Korean in the command bar: the text shows as you compose it and
     the list of candidates opens under it.
  7. Win+arrow keys, dragging the window to a screen edge, Alt+Tab, Alt+F4.
  8. With your antivirus, screen recorder or overlay running: Rimba starts and stays usable.
'@ | Set-Content "$out\README-TEST.txt"

$mb = (Get-ChildItem $out -Recurse -File | Measure-Object Length -Sum).Sum / 1MB
Write-Host ('laid out {0}: {1:N0} MB' -f $out, $mb)
Get-ChildItem $out | Format-Table Name, Length

if ($Installer) {
  $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
  & $iscc /Qp "/DVersion=$version" tools\windows\installer.iss
  Get-Item target\setup\Rimba-Setup-x64.exe | Format-Table Name, Length
}
