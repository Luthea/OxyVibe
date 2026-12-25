# Developer helper: drives our own window with posted messages and takes pictures.
# Works on throwaway folders, so the real settings and presets are never touched.
# Steps (window pixels): c:x,y click | d:x,y double | r:x,y right | m:x1,y1,x2,y2 drag
#                        w:x,y,n wheel | t:text | k:virtual-key | s:name picture | z:w,h size | q close
param([string]$Exe, [string]$OutDir, [string[]]$Steps, [string]$Theme = 'dark', [string]$Lang = 'fr', [string]$Data, [string]$OpenFile, [string]$MoreArgs, [switch]$Front, [switch]$RealEngine)
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class W { public delegate bool Cb(IntPtr h, IntPtr l);
[DllImport("user32.dll")] static extern bool EnumWindows(Cb c, IntPtr l);
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb c, IntPtr l);
[DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, string l);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
public static string List(int pid) { var s = ""; EnumWindows((h, l) => { uint q; GetWindowThreadProcessId(h, out q); if (q == pid) s += Cls(h) + (IsWindowVisible(h) ? "* " : " "); return true; }, IntPtr.Zero); return s; }
static string Cls(IntPtr h) { var s = new System.Text.StringBuilder(99); GetClassName(h, s, 99); return s.ToString(); }
public static IntPtr FindDialog(int pid) { IntPtr r = IntPtr.Zero; EnumWindows((h, l) => { uint q; GetWindowThreadProcessId(h, out q); if (q == pid && Cls(h) == "#32770") r = h; return true; }, IntPtr.Zero); return r; }
public static IntPtr FindEdit(IntPtr d) { IntPtr r = IntPtr.Zero; EnumChildWindows(d, (h, l) => { if (r == IntPtr.Zero && Cls(h) == "Edit") r = h; return true; }, IntPtr.Zero); return r; } public struct R { public int L, T, Rt, B; } public struct P { public int X, Y; }
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref P p);
[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool p);
[DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }
"@
[void][W]::SetProcessDPIAware()
$env:OXYVIBE_THEME = $Theme; $env:OXYVIBE_LANG = $Lang; $env:OXYVIBE_DATA = "$Data\app"; if (-not $RealEngine) { $env:ProgramData = "$Data\pd" }
New-Item -ItemType Directory -Force "$Data\pd\OxyVibe\engine" | Out-Null
$p = if ($MoreArgs) { Start-Process $Exe -ArgumentList $MoreArgs -PassThru } elseif ($OpenFile) { Start-Process $Exe -ArgumentList "`"$OpenFile`"" -PassThru } else { Start-Process $Exe -PassThru }
$null = $p.Handle
try {
    for ($i = 0; $i -lt 40 -and $p.MainWindowHandle -eq 0; $i++) { Start-Sleep -Milliseconds 200; $p.Refresh() }
    Start-Sleep -Milliseconds 1200
    $h = $p.MainWindowHandle; $r = New-Object W+R; [void][W]::GetWindowRect($h, [ref]$r)
    $o = New-Object W+P; [void][W]::ClientToScreen($h, [ref]$o); $dx = $o.X - $r.L; $dy = $o.Y - $r.T
    function Send($m, $w, $x, $y) { [void][W]::PostMessage($h, $m, [IntPtr]$w, [IntPtr]((($y - $dy) -shl 16) -bor ($x - $dx))); Start-Sleep -Milliseconds 45 }
    if ($Front) { "front: $([W]::SetForegroundWindow($h))" }
    foreach ($s in $Steps) {
        if ($p.HasExited) { "exited ($($p.ExitCode)) before $s"; return }
        $k, $a = $s -split ':', 2; $v = if ($k -in 'c', 'd', 'r', 'm', 'w', 'z', 'p') { [int[]]($a -split ',') }
        switch ($k) {
            'c' { Send 0x200 0 $v[0] $v[1]; Send 0x201 1 $v[0] $v[1]; Send 0x202 0 $v[0] $v[1]; Start-Sleep -Milliseconds 550 }
            'd' { Send 0x200 0 $v[0] $v[1]; 1..2 | ForEach-Object { Send 0x201 1 $v[0] $v[1]; Send 0x202 0 $v[0] $v[1] }; Start-Sleep -Milliseconds 550 }
            'r' { Send 0x200 0 $v[0] $v[1]; Send 0x204 2 $v[0] $v[1]; Send 0x205 0 $v[0] $v[1]; Start-Sleep -Milliseconds 200 }
            'm' { Send 0x200 0 $v[0] $v[1]; Send 0x201 1 $v[0] $v[1]
                  1..4 | ForEach-Object { Send 0x200 1 ([int]($v[0] + ($v[2] - $v[0]) * $_ / 4)) ([int]($v[1] + ($v[3] - $v[1]) * $_ / 4)) }
                  Send 0x202 0 $v[2] $v[3]; Start-Sleep -Milliseconds 550 }
            'w' { Send 0x200 0 $v[0] $v[1]
                  1..[Math]::Abs($v[2]) | ForEach-Object { [void][W]::PostMessage($h, 0x20A, [IntPtr]([Math]::Sign($v[2]) * 120 * 65536), [IntPtr]((($v[1] + $r.T) -shl 16) -bor (($v[0] + $r.L) -band 0xffff))); Start-Sleep -Milliseconds 60 } }
            't' { foreach ($ch in $a.ToCharArray()) { [void][W]::PostMessage($h, 0x102, [IntPtr][int]$ch, [IntPtr]1); Start-Sleep -Milliseconds 25 } }
            'k' { [void][W]::PostMessage($h, 0x100, [IntPtr][int]$a, [IntPtr]1); Start-Sleep -Milliseconds 40; [void][W]::PostMessage($h, 0x101, [IntPtr][int]$a, [IntPtr]1); Start-Sleep -Milliseconds 200 }
            'z' { [void][W]::MoveWindow($h, $r.L, $r.T, $v[0], $v[1], $true); Start-Sleep -Milliseconds 500; [void][W]::GetWindowRect($h, [ref]$r) }
            # f:path  fills the file window opened by the app and accepts it
            'f' { $d = [IntPtr]::Zero; for ($i = 0; $i -lt 40 -and $d -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 200; $d = [W]::FindDialog($p.Id) }
                  Start-Sleep -Milliseconds 900; $ed = [W]::FindEdit($d); "file window: $($d -ne [IntPtr]::Zero), field: $($ed -ne [IntPtr]::Zero), all: $([W]::List($p.Id))"
                  [void][W]::SendMessage($ed, 0xC, [IntPtr]0, $a); Start-Sleep -Milliseconds 300; [void][W]::PostMessage($d, 0x111, [IntPtr]1, [IntPtr]0); Start-Sleep -Milliseconds 1200 }
            'x' { $sw = [Diagnostics.Stopwatch]::StartNew(); [void]$p.WaitForExit(8000); "exited: $($p.HasExited) after $($sw.ElapsedMilliseconds) ms" }
            # p:x1,y1,x2,y2  drag in small moves, still holding the button
            'p' { Send 0x200 0 $v[0] $v[1]; Send 0x201 1 $v[0] $v[1]; 1..4 | ForEach-Object { Send 0x200 1 ([int]($v[0] + ($v[2] - $v[0]) * $_ / 4)) ([int]($v[1] + ($v[3] - $v[1]) * $_ / 4)) } }
            # g:name  what is really on screen there (transparency included)
            'g' { Start-Sleep -Milliseconds 500; $bmp = New-Object Drawing.Bitmap ($r.Rt - $r.L), ($r.B - $r.T); $g = [Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size); $g.Dispose(); $bmp.Save("$OutDir\$a.png"); "grabbed $a" }
            # i:vk,vk  real keys held together, only if our window has the focus
            'i' { if ([W]::GetForegroundWindow() -ne $h) { 'not in front: keys not sent' } else { $ks = [int[]]($a -split ','); foreach ($x in $ks) { [W]::keybd_event($x, 0, 0, [IntPtr]0) }; Start-Sleep -Milliseconds 60; [array]::Reverse($ks); foreach ($x in $ks) { [W]::keybd_event($x, 0, 2, [IntPtr]0) }; Start-Sleep -Milliseconds 400 } }
            'q' { [void][W]::PostMessage($h, 0x10, [IntPtr]0, [IntPtr]0); Start-Sleep -Milliseconds 700; $p.Refresh(); "closed: $($p.HasExited)" }
            's' { Start-Sleep -Milliseconds 250
                  $bmp = New-Object Drawing.Bitmap ($r.Rt - $r.L), ($r.B - $r.T); $g = [Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc()
                  [void][W]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc); $bmp.Save("$OutDir\$a.png"); "saved $a $($bmp.Width)x$($bmp.Height)" }
        }
    }
} finally { if (-not $p.HasExited) { Stop-Process -Id $p.Id } }