# Developer helper: starts the app, captures its own window, closes it.
param([string]$Exe, [string]$Out, [string]$Theme = 'dark', [string]$Lang = 'fr', [string]$Drag = '')
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class W { public struct R { public int L, T, Rt, B; }
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }
"@
[void][W]::SetProcessDPIAware()
$env:OXYVIBE_THEME = $Theme; $env:OXYVIBE_LANG = $Lang
$p = Start-Process $Exe -PassThru
try {
    for ($i = 0; $i -lt 40 -and $p.MainWindowHandle -eq 0; $i++) { Start-Sleep -Milliseconds 250; $p.Refresh() }
    Start-Sleep -Milliseconds 1500
    if ($p.HasExited) { "exited with $($p.ExitCode)"; return }
    # "x1,y1,x2,y2;..." in window pixels
    foreach ($d in $Drag.Split(';', [StringSplitOptions]::RemoveEmptyEntries)) {
        $v = [int[]]$d.Split(',')
        $at = { param($x, $y) [IntPtr](($y -shl 16) -bor $x) }
        [void][W]::PostMessage($p.MainWindowHandle, 0x200, [IntPtr]0, (& $at $v[0] $v[1])); Start-Sleep -Milliseconds 80
        [void][W]::PostMessage($p.MainWindowHandle, 0x201, [IntPtr]1, (& $at $v[0] $v[1])); Start-Sleep -Milliseconds 80
        [void][W]::PostMessage($p.MainWindowHandle, 0x200, [IntPtr]1, (& $at $v[2] $v[3])); Start-Sleep -Milliseconds 80
        [void][W]::PostMessage($p.MainWindowHandle, 0x202, [IntPtr]0, (& $at $v[2] $v[3])); Start-Sleep -Milliseconds 700
    }
    $r = New-Object W+R; [void][W]::GetWindowRect($p.MainWindowHandle, [ref]$r)
    $bmp = New-Object Drawing.Bitmap ($r.Rt - $r.L), ($r.B - $r.T)
    $g = [Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc()
    [void][W]::PrintWindow($p.MainWindowHandle, $dc, 2); $g.ReleaseHdc($dc)
    $bmp.Save($Out); "saved $($bmp.Width)x$($bmp.Height)"
    $c0 = $p.TotalProcessorTime; Start-Sleep -Seconds 3; $p.Refresh()
    "idle CPU: $([math]::Round(($p.TotalProcessorTime - $c0).TotalSeconds / 3 * 100, 1)) % of one core, memory: $([math]::Round($p.WorkingSet64 / 1MB)) MB"
} finally { if (-not $p.HasExited) { Stop-Process -Id $p.Id } }