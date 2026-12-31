# Builds Vaultwarden, the server of Rimba Vault's Local storage, from its pinned source
# (tools\vault.env) into third_party\vaultwarden, once. OpenSSL is built in: needs Perl and MSVC.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot '..\..')
$pin = @{}; Get-Content tools\vault.env | ForEach-Object { $n, $v = $_ -split '=', 2; $pin[$n] = $v }
$to = "$PWD\third_party\vaultwarden\$($pin.VW_VER)"
if ((Test-Path "$to\bin\vaultwarden.exe") -and (Test-Path "$to\LICENSE.txt")) { return }
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo install --git https://github.com/dani-garcia/vaultwarden --rev $pin.VW_REV --features sqlite,vendored_openssl --locked --root $to
Invoke-WebRequest "https://raw.githubusercontent.com/dani-garcia/vaultwarden/$($pin.VW_REV)/LICENSE.txt" -OutFile "$to\LICENSE.txt" -MaximumRetryCount 4 -RetryIntervalSec 5
