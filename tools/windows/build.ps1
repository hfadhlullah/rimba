# Builds Rimba for Windows and lays out a folder that runs: target\Rimba-windows-x64.
# Needs MSVC's environment (cl, link), the pinned Rust, Python, CEF_PATH (export-cef-dir) and a built
# ui\dist. A test build: unsigned, and phase 1 of the port only.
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
try {
  [IO.File]::WriteAllText("$PWD\$manifest",
    $original + "`n[lib]`nname = `"rimba`"`ncrate-type = [`"cdylib`"]`npath = `"src/main.rs`"`n")
  cargo rustc --release --locked -p rimba --lib --target $target -- @link
} finally {
  [IO.File]::WriteAllText("$PWD\$manifest", $original)
}
$dll = Get-ChildItem "target\$target\release" -Recurse -Filter rimba.dll |
  Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $dll) { throw 'cargo made no rimba DLL' }

if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory "$out\licenses" | Out-Null
Copy-Item "$cef\bootstrap.exe" "$out\rimba.exe"
Copy-Item $dll.FullName "$out\rimba.dll"
Copy-Item "$cef\*" $out -Include *.dll, *.pak, *.bin, *.dat, vk_swiftshader_icd.json
Copy-Item "$cef\locales" $out -Recurse
Copy-Item ui\dist "$out\ui" -Recurse

# Notices of what is shipped. export-cef-dir leaves CEF's own licence out.
Copy-Item "$cef\CREDITS.html" "$out\licenses\Chromium-CREDITS.html"
Invoke-WebRequest 'https://raw.githubusercontent.com/chromiumembedded/cef/e603d97/LICENSE.txt' `
  -OutFile "$out\licenses\CEF-LICENSE.txt"
python -I tools\windows\notices.py $target "$out\licenses\third-party.txt"
@'
Rimba for Windows: a test build. One window with one web page; the sidebar, tabs and panels are
not here yet. Not signed, so Windows may warn before it runs.

Start:  rimba.exe https://example.com
Data and logs:  %LOCALAPPDATA%\Rimba
Licences of what it is built from:  the licenses folder
'@ | Set-Content "$out\README-TEST.txt"

$mb = (Get-ChildItem $out -Recurse -File | Measure-Object Length -Sum).Sum / 1MB
Write-Host ('laid out {0}: {1:N0} MB' -f $out, $mb)
Get-ChildItem $out | Format-Table Name, Length
