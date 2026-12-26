# Starts the built Windows application again after each way a session can end, and fails when a
# start shows no window. Usage: start_again.ps1 <archbuilder.exe> <directory for logs and pictures>
param([string]$Exe, [string]$Out)
$ErrorActionPreference = 'Continue'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win {
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int how);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
}
'@
New-Item -ItemType Directory -Force $Out | Out-Null
$script:failed = 0

function Open-App([string]$name, [string[]]$files) {
  $start = @{ FilePath = $Exe; PassThru = $true; RedirectStandardError = "$Out/$name.err" }
  if ($files) { $start.ArgumentList = $files }
  $p = Start-Process @start
  $null = $p.Handle
  $until = (Get-Date).AddSeconds(40)
  do { Start-Sleep -Milliseconds 500; $p.Refresh() } until ($p.HasExited -or $p.MainWindowHandle -ne 0 -or (Get-Date) -gt $until)
  Start-Sleep -Seconds 6
  $p.Refresh()
  $ok = $false
  if ($p.HasExited) { $what = "ended with code $($p.ExitCode)" }
  elseif ($p.MainWindowHandle -eq 0) { $what = 'runs without a window' }
  else {
    $r = New-Object Win+Rect
    $null = [Win]::GetWindowRect($p.MainWindowHandle, [ref]$r)
    $screen = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $ok = $p.Responding -and [Win]::IsWindowVisible($p.MainWindowHandle) -and -not [Win]::IsIconic($p.MainWindowHandle) -and
      $r.L -lt $screen.Right -and $r.T -lt $screen.Bottom -and $r.R -gt $screen.Left -and $r.B -gt $screen.Top
    $what = "'$($p.MainWindowTitle)' at $($r.L),$($r.T) to $($r.R),$($r.B), responding $($p.Responding)"
  }
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $picture = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen(0, 0, 0, 0, $picture.Size)
  $picture.Save("$Out/$name.png")
  if (-not $ok) { $script:failed++ }
  Write-Host "$(if ($ok) {'ok  '} else {'FAIL'}) ${name}: $what"
  Get-Content "$Out/$name.err" -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "     $_" }
  $p
}

function Close-App($p, [string]$how) {
  if ($p.HasExited) { return }
  switch ($how) {
    'maximized' { $null = [Win]::ShowWindow($p.MainWindowHandle, 3); Start-Sleep 2 }
    'minimized' { $null = [Win]::ShowWindow($p.MainWindowHandle, 6); Start-Sleep 2 }
  }
  if ($how -eq 'killed') { $p.Kill() } else { $null = $p.CloseMainWindow() }
  if (-not $p.WaitForExit(20000)) {
    Write-Host "FAIL the application still runs 20 s after it was closed ($how)"
    $script:failed++
    $p.Kill()
  }
}

# A start that died before its window showed: the next one says so and still opens.
$env:ARCHBUILDER_DATA = "$Out\data-died"
New-Item -ItemType Directory -Force "$Out\data-died\logs" | Out-Null
$version = (& $Exe --version | Out-String).Trim().Split(' ')[-1]
"0 version $version`n1 graphics: trying directx12`n" | Set-Content -NoNewline "$Out\data-died\logs\start.log"
Close-App (Open-App 'died-2') 'closed'
Close-App (Open-App 'died-3') 'closed'

foreach ($how in 'closed', 'maximized', 'minimized', 'killed') {
  $env:ARCHBUILDER_DATA = "$Out\data-$how"
  $p = Open-App "$how-1"
  Close-App $p $how
  $p = Open-App "$how-2"
  Close-App $p 'closed'
  $p = Open-App "$how-3"
  Close-App $p 'closed'
}
Get-ChildItem $Out -Recurse -Include *.toml, *.log | ForEach-Object { Write-Host "== $($_.FullName)"; Get-Content $_ }
Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Level = 2 } -MaxEvents 5 -ErrorAction SilentlyContinue |
  Where-Object Message -like '*archbuilder*' | Format-List TimeCreated, Message
exit $script:failed
