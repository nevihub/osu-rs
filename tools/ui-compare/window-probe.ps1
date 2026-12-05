# Starts one ui-tree --pixels run and watches the top-level windows of that process (by its own PID):
# how long each is visible, its size and position. Used to report what "--window hidden" really does.
# usage: powershell -File tools/ui-compare/window-probe.ps1 <window mode: hidden|visible> <out json>
param([string]$Mode = "hidden", [string]$Out = "reference/golden/ui/probe.json")
$env:DOTNET_ROOT = "C:/Users/nevi/Documents/osu-rs/.tools/dotnet"
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic;
public static class Win {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  public static List<string> Of(uint pid) {
    var l = new List<string>();
    EnumWindows((h, _) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid) { RECT r; GetWindowRect(h, out r); var s = new StringBuilder(256); GetWindowText(h, s, 256);
      l.Add(string.Format("{0}|visible={1}|iconic={2}|{3}x{4}@{5},{6}", s, IsWindowVisible(h), IsIconic(h), r.R - r.L, r.B - r.T, r.L, r.T)); } return true; }, IntPtr.Zero);
    return l;
  }
}
"@
$exe = "V:/cargo-target/ui-shot-bin/lazer-oracle.exe"
$p = Start-Process -FilePath $exe -ArgumentList @("ui-tree", "player", "--map", "reference/maps/linear.osu", "--only-present", "--skin", "argon", "--pixels", "--window", $Mode, "--times", "3000,6000,10000", "-o", $Out) -PassThru -NoNewWindow
$seen = @{}
$first = $null
$start = Get-Date
while (-not $p.HasExited) {
  foreach ($w in [Win]::Of([uint32]$p.Id)) {
    if (-not $seen.ContainsKey($w)) { $seen[$w] = @{ first = ((Get-Date) - $start).TotalSeconds; n = 0 } }
    $seen[$w].n++; $seen[$w].last = ((Get-Date) - $start).TotalSeconds
  }
  Start-Sleep -Milliseconds 20
}
"exit code $($p.ExitCode), ran $([math]::Round(((Get-Date) - $start).TotalSeconds,1)) s (pid $($p.Id))"
foreach ($k in $seen.Keys) { "{0}  first seen {1:N2} s, last {2:N2} s, samples {3} (20 ms apart)" -f $k, $seen[$k].first, $seen[$k].last, $seen[$k].n }
