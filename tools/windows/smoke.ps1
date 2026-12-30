# Starts the laid-out Rimba on a throwaway data folder and checks it: the page loads, the desktop
# shows it (screenshot), the renderer is sandboxed, and closing the window ends every process.
# Writes screenshot.png and the logs to target\smoke.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\..')
$app = (Resolve-Path 'target\Rimba-windows-x64').Path
$out = Join-Path $PWD 'target\smoke'
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory $out | Out-Null
$data = Join-Path ([IO.Path]::GetTempPath()) ('rimba-smoke-' + [guid]::NewGuid())
$env:RIMBA_DATA_DIR = $data
$port = 9222
$failed = @()
function Check($name, $ok, $detail) {
  Write-Host ('{0} {1} - {2}' -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $detail)
  if (-not $ok) { $script:failed += $name }
}

Add-Type -ReferencedAssemblies System.Runtime.InteropServices -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Win {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr w);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr w, uint m, IntPtr a, IntPtr b);
  [DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr w, int i);
  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("advapi32.dll")] static extern bool OpenProcessToken(IntPtr p, uint access, out IntPtr t);
  [DllImport("advapi32.dll")] static extern bool GetTokenInformation(IntPtr t, int c, IntPtr b, int n, out int need);
  [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthority(IntPtr sid, uint i);
  [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthorityCount(IntPtr sid);
  [DllImport("advapi32.dll")] static extern bool IsTokenRestricted(IntPtr t);
  // "<integrity level> <restricted>", or null when the process cannot be asked.
  public static string Token(uint pid) {
    IntPtr p = OpenProcess(0x1000, false, pid), t;
    if (p == IntPtr.Zero) return null;
    try {
      if (!OpenProcessToken(p, 8, out t)) return null;
      IntPtr b = Marshal.AllocHGlobal(256);
      try {
        int need;
        if (!GetTokenInformation(t, 25, b, 256, out need)) return null;
        IntPtr sid = Marshal.ReadIntPtr(b);
        uint last = (uint)Marshal.ReadByte(GetSidSubAuthorityCount(sid)) - 1;
        return Marshal.ReadInt32(GetSidSubAuthority(sid, last)) + " " + IsTokenRestricted(t);
      } finally { Marshal.FreeHGlobal(b); CloseHandle(t); }
    } finally { CloseHandle(p); }
  }
}
'@
[Win]::SetProcessDPIAware() | Out-Null
function Mine { @(Get-CimInstance Win32_Process -Filter "Name='rimba.exe'") }

$p = Start-Process "$app\rimba.exe" -PassThru -RedirectStandardError "$out\rimba.log" `
  -ArgumentList "--remote-debugging-port=$port", 'https://example.com/'
$null = $p.Handle # keeps the exit code readable
try {
  $page = $null
  for ($i = 0; $i -lt 90 -and -not $page -and -not $p.HasExited; $i++) {
    Start-Sleep 1
    try {
      $page = Invoke-RestMethod "http://127.0.0.1:$port/json" -TimeoutSec 3 |
        Where-Object { $_.type -eq 'page' -and $_.url -eq 'https://example.com/' -and $_.title -eq 'Example Domain' }
    } catch { }
  }
  Check 'the page loaded (DevTools)' ([bool]$page) "$($page.title) $($page.url) after $i s"
  $version = try { (Invoke-RestMethod "http://127.0.0.1:$port/json/version").Browser } catch { 'no answer' }
  Write-Host "engine: $version"

  Start-Sleep 5
  $p.Refresh()
  $window = if ($p.HasExited) { [IntPtr]::Zero } else { $p.MainWindowHandle }
  Check 'a window is shown' ($window -ne [IntPtr]::Zero) "handle $window, title '$($p.MainWindowTitle)'"
  # WS_THICKFRAME, WS_MINIMIZEBOX and WS_MAXIMIZEBOX.
  $style = [Win]::GetWindowLongW($window, -16) -band 0x70000
  Check 'it can be resized, minimised and maximised' ($style -eq 0x70000) ('style 0x{0:x}' -f $style)
  [Win]::SetForegroundWindow($window) | Out-Null
  Start-Sleep 2
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $screen = [Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = [Drawing.Bitmap]::new($screen.Width, $screen.Height)
  $g = [Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($screen.Location, [Drawing.Point]::Empty, $screen.Size)
  $bmp.Save("$out\screenshot.png")
  Write-Host "screenshot: $($screen.Width) x $($screen.Height)"

  # The sandbox, from the processes' own tokens: integrity 0 is untrusted, 4096 low, 8192 medium
  # (a normal program), 12288 high (an administrator's).
  $rows = Mine | ForEach-Object {
    $type = if ($_.CommandLine -match '--type=([\w-]+)') { $Matches[1] } else { 'browser' }
    $token = [Win]::Token($_.ProcessId)
    [pscustomobject]@{
      Type = $type; Token = $token; NoSandbox = $_.CommandLine -match '--no-sandbox'
      Integrity = if ($token) { [int]($token -split ' ')[0] } else { -1 }
    }
  }
  $rows | Format-Table | Out-String | Tee-Object "$out\processes.txt" | Write-Host
  $renderers = @($rows | Where-Object Type -EQ 'renderer')
  $on = $renderers.Count -gt 0 -and -not ($rows | Where-Object NoSandbox) -and
    -not ($renderers | Where-Object { $_.Integrity -lt 0 -or $_.Integrity -gt 4096 })
  Check 'the sandbox is ON for page processes' $on "$($renderers.Count) renderers"

  Check 'still running' (-not $p.HasExited) "after $([int]((Get-Date) - $p.StartTime).TotalSeconds) s"
  [Win]::PostMessageW($window, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_CLOSE
  $ended = $p.WaitForExit(20000)
  Check 'closing the window ends Rimba' ($ended -and $p.ExitCode -eq 0) "ended $ended, exit code $($p.ExitCode)"
  Start-Sleep 3
  Check 'no process is left' ((Mine).Count -eq 0) "$((Mine).Count) left"
} finally {
  Get-Process rimba -ErrorAction SilentlyContinue | Stop-Process -Force
  Start-Sleep 1
  Copy-Item "$data\cef.log" $out -ErrorAction SilentlyContinue
  $dumps = @(Get-ChildItem $data -Recurse -Filter *.dmp -ErrorAction SilentlyContinue)
  Check 'no crash dump' ($dumps.Count -eq 0) "$($dumps.Count) found"
  foreach ($f in 'rimba.log', 'cef.log') {
    if (Test-Path "$out\$f") { Write-Host "--- $f"; Get-Content "$out\$f" -Tail 60 | Write-Host }
  }
  Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue
}
if ($failed) { throw "failed: $($failed -join '; ')" }
