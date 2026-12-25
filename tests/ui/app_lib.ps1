# lib.ps1 plus what a script needs to drive whole sessions of the app: start and
# stop it, the status bar, child windows, tree rows, lists, the wheel and tabs.
# Dot-source it. The scripts that use it run on a desktop of their own (hidden.ps1).
. "$PSScriptRoot\lib.ps1"
Add-Type @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class W {
  delegate bool Cb(IntPtr h, IntPtr l);
  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32.dll")] static extern IntPtr VirtualAllocEx(IntPtr p, IntPtr a, IntPtr size, uint type, uint protect);
  [DllImport("kernel32.dll")] static extern bool VirtualFreeEx(IntPtr p, IntPtr a, IntPtr size, uint type);
  [DllImport("kernel32.dll")] static extern bool WriteProcessMemory(IntPtr p, IntPtr a, byte[] b, IntPtr n, out IntPtr done);
  [DllImport("kernel32.dll")] static extern bool ReadProcessMemory(IntPtr p, IntPtr a, byte[] b, IntPtr n, out IntPtr done);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Cb cb, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, int[] r);
  [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr h, int[] pt);
  [DllImport("user32.dll")] static extern bool SystemParametersInfoW(uint a, uint w, out uint v, uint f);
  public static string Cls(IntPtr h) { var c = new StringBuilder(64); GetClassNameW(h, c, 64); return c.ToString(); }
  public static bool Shown(IntPtr h) { return h != IntPtr.Zero && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0; }
  public static bool ReadOnly(IntPtr h) { return (GetWindowLongPtrW(h, -16).ToInt64() & 0x0800) != 0; }
  // The child windows of a class, from left to right and top to bottom.
  public static IntPtr[] Kids(IntPtr main, string cls, bool shown) {
    var list = new List<IntPtr>();
    EnumChildWindows(main, (h, l) => { if (Cls(h) == cls && (!shown || Shown(h))) list.Add(h); return true; }, IntPtr.Zero);
    list.Sort((a, b) => { var x = Rect(main, a); var y = Rect(main, b); return x[0] != y[0] ? x[0].CompareTo(y[0]) : x[1].CompareTo(y[1]); });
    return list.ToArray();
  }
  static readonly HashSet<string> boxes = new HashSet<string> { "RENotepadDialog", "#32770", "RENotepadQuickOpen", "RENotepadOutline" };
  // The visible dialogs and boxes of a process.
  public static IntPtr[] Tops(uint pid) {
    var list = new List<IntPtr>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h) && boxes.Contains(Cls(h))) list.Add(h); return true; }, IntPtr.Zero);
    return list.ToArray();
  }
  public static int[] Rect(IntPtr main, IntPtr h) {
    var r = new int[4]; GetWindowRect(h, r); var a = new[] { r[0], r[1] }; var b = new[] { r[2], r[3] };
    ScreenToClient(main, a); ScreenToClient(main, b); return new[] { a[0], a[1], b[0], b[1] };
  }
  public static uint WheelLines() { uint v; return SystemParametersInfoW(0x68, 0, out v, 0) ? v : 3; }
  public static IntPtr Next(IntPtr tree, IntPtr item, int code) { return SendMessageW(tree, 0x110A, (IntPtr)code, item); }
  // The pixels of a bitmap, each fifth one: how many colors, and the mean brightness.
  public static int[] Colors(int[] px, int w) {
    var set = new HashSet<int>(); long sum = 0, n = 0;
    for (int y = 4; y < px.Length / w; y += 5) for (int x = 4; x < w; x += 5) { int c = px[y * w + x]; set.Add(c); sum += (((c >> 16) & 255) + ((c >> 8) & 255) + (c & 255)) / 3; n++; }
    return new[] { set.Count, (int)(sum / Math.Max(1, n)) };
  }
  // The text of a tree row (TVM_GETITEMW needs memory of the app).
  public static string Row(IntPtr tree, uint pid, IntPtr item) {
    IntPtr p = OpenProcess(0x38, false, pid), done;
    IntPtr mem = VirtualAllocEx(p, IntPtr.Zero, (IntPtr)4096, 0x3000, 0x04);
    var tv = new byte[56];
    BitConverter.GetBytes(0x11).CopyTo(tv, 0); BitConverter.GetBytes(item.ToInt64()).CopyTo(tv, 8);
    BitConverter.GetBytes(mem.ToInt64() + 64).CopyTo(tv, 24); BitConverter.GetBytes(260).CopyTo(tv, 32);
    WriteProcessMemory(p, mem, tv, (IntPtr)56, out done); SendMessageW(tree, 0x113E, IntPtr.Zero, mem);
    var buf = new byte[520]; ReadProcessMemory(p, mem + 64, buf, (IntPtr)520, out done);
    VirtualFreeEx(p, mem, IntPtr.Zero, 0x8000); CloseHandle(p);
    var s = Encoding.Unicode.GetString(buf); int z = s.IndexOf('\0'); return z < 0 ? s : s.Substring(0, z);
  }
}
'@
$script:failed = $false
$script:apps = @()
$SessionRoot = Join-Path $env:LOCALAPPDATA "RENotepad\session_$($env:RENOTEPAD_KEY -replace '[^A-Za-z0-9_-]', '_')"
$Dir = Join-Path $env:TEMP "renotepad-ui-$PID"
New-Item -ItemType Directory -Force $Dir | Out-Null
Remove-Item $SessionRoot -Recurse -Force -ErrorAction SilentlyContinue
$Exe = (Resolve-Path $Exe).Path

function Wait-For([scriptblock]$cond, $seconds = 5) { $t = [Diagnostics.Stopwatch]::StartNew(); while (-not (& $cond) -and $t.Elapsed.TotalSeconds -lt $seconds) { Start-Sleep -Milliseconds 50 } }
# Like Check, for a value that comes a moment later.
function Check-Soon($name, [scriptblock]$get, $want, $seconds = 5) { Wait-For { "$(& $get)" -eq "$want" } $seconds; Check $name (& $get) $want }
function Set-Setting($name, $v) { if (-not (Test-Path $TestKey)) { New-Item $TestKey -Force | Out-Null }; Set-ItemProperty $TestKey $name $v }
function Setting($name) { (Get-ItemProperty $TestKey -ErrorAction SilentlyContinue).$name }
# Sets $p and $main, the window that the helpers below act on.
function Start-App([string[]]$files = @(), $w = 1000, $h = 700, $from = $Exe) {
  $a = @{ FilePath = $from; WindowStyle = 'Hidden'; PassThru = $true }
  if ($files) { $a.ArgumentList = @($files | ForEach-Object { "`"$_`"" }) }
  $script:p = Start-Process @a; $script:apps += $p; $null = $p.Handle
  $script:main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
  if ($main -eq [IntPtr]::Zero) { throw "No window of $from" }
  Start-Sleep -Milliseconds 500; Show-Ghost $main $w $h
}
function Stop-App([switch]$Kill) {
  if ($Kill) { Stop-Process -Id $p.Id -Force } else { [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }
  if (-not $p.WaitForExit(8000)) { Check 'the window closes' $false $true; Stop-Process -Id $p.Id -Force; $p.WaitForExit(5000) | Out-Null }
}
# For the finally block: windows, settings, session and files of this run.
function Clean-Up {
  $script:apps | Where-Object { -not $_.HasExited } | ForEach-Object { Stop-Process -Id $_.Id -Force; $_.WaitForExit(5000) | Out-Null }
  Remove-Item $TestKey, $SessionRoot, $Dir -Recurse -Force -ErrorAction SilentlyContinue
}
function File($name, $text) { $f = Join-Path $Dir $name; New-Item -ItemType Directory -Force (Split-Path $f) | Out-Null; [IO.File]::WriteAllText($f, $text); $f }
function Status { Text ([W]::Kids($main, 'RENotepadStatus', $false)[0]) }
function Zoom { if ((Status) -match '(\d+)\s?%') { $Matches[1] } }
function Kids($cls, $of = $main) { , [W]::Kids($of, $cls, $true) }
# WM_TAB_TEST of src/app/reopen.rs: 0 the active tab, 3 the tab count, 4 the editor of a tab.
function Tab($what, $tab = 0) { [Q]::SendMessageW($main, 0x8000 + 71, [IntPtr]$what, [IntPtr]$tab).ToInt64() }
function Editor { [IntPtr](Tab 4 (Tab 0)) }
function Msg($h, $m, $w = 0, $l = 0) { [Q]::SendMessageW($h, $m, [IntPtr]$w, [IntPtr]$l).ToInt64() }
function Key($h, $vk) { [Q]::PostMessageW($h, 0x100, [IntPtr]$vk, [IntPtr]1) | Out-Null; Start-Sleep -Milliseconds 200 }
function Type-Keys($h, $s) { foreach ($c in $s.ToCharArray()) { [Q]::PostMessageW($h, 0x102, [IntPtr][int]$c, [IntPtr]1) | Out-Null }; Start-Sleep -Milliseconds 200 }
# $delta 120 is one notch up. $keys 8: with Ctrl.
function Wheel($h, $delta, $times = 1, $keys = 0) { for ($i = 0; $i -lt $times; $i++) { Msg $h 0x20A (([int64]($delta -band 0xFFFF) -shl 16) -bor $keys) | Out-Null } }
function Top-Line($e) { Msg $e 0xCE }
# Wait until a value stands still, for a glide.
function Settled([scriptblock]$get) { $old = $null; for ($i = 0; $i -lt 60; $i++) { $v = & $get; if ($v -eq $old) { return $v }; $old = $v; Start-Sleep -Milliseconds 120; Frames 3 }; $old }
# The height of a text line of an Edit in px (EM_POSFROMCHAR), so its real zoom.
function Line-Height($e) { $y = { param($l) $r = Msg $e 0xD6 (Msg $e 0xBB $l); [int][int16](($r -shr 16) -band 0xFFFF) }; $t = Top-Line $e; (& $y ($t + 1)) - (& $y $t) }
function Items($tree, $of = [IntPtr]::Zero) { $c = [W]::Next($tree, $of, $(if ($of -eq [IntPtr]::Zero) { 0 } else { 4 })); while ($c -ne [IntPtr]::Zero) { $c; $c = [W]::Next($tree, $c, 1) } }
function Row($tree, $item) { [W]::Row($tree, $p.Id, $item) }
# Panes do not cover each other, and each has a real size.
function Overlap($rects) {
  for ($i = 0; $i -lt $rects.Count; $i++) {
    $a = $rects[$i]; if ($a[2] - $a[0] -lt 40 -or $a[3] - $a[1] -lt 40) { return "pane $i is $($a -join ',')" }
    for ($j = $i + 1; $j -lt $rects.Count; $j++) { $b = $rects[$j]
      if ([Math]::Min($a[2], $b[2]) -gt [Math]::Max($a[0], $b[0]) -and [Math]::Min($a[3], $b[3]) -gt [Math]::Max($a[1], $b[1])) { return "$($a -join ',') over $($b -join ',')" } }
  }
  'none'
}
# A file of scripts/gen-viewer-fixtures.ps1, for example 'pdf-small.pdf'.
function Fixture($name) { & "$PSScriptRoot\..\..\scripts\gen-viewer-fixtures.ps1" -Out $Dir -Only $name 6>$null | Out-Null; Join-Path $Dir $name }
# The editors of the panes, from left to right.
function Editors { , @(Kids 'Edit' | ForEach-Object { $_ } | Where-Object { $r = [W]::Rect($main, $_); $r[2] - $r[0] -gt 100 -and $r[3] - $r[1] -gt 100 }) }
# How many colors a window shows, and the mean brightness of its pixels.
function Colors($h) {
  $f = Join-Path $Dir 'colors.png'; Snap $h $f; $b = [Drawing.Bitmap]::new($f)
  $d = $b.LockBits((New-Object Drawing.Rectangle 0, 0, $b.Width, $b.Height), 'ReadOnly', 'Format32bppArgb'); $px = New-Object int[] ($b.Width * $b.Height)
  [Runtime.InteropServices.Marshal]::Copy($d.Scan0, $px, 0, $px.Length); $b.UnlockBits($d)
  $r = [W]::Colors($px, $b.Width); $b.Dispose(); Remove-Item $f; [pscustomobject]@{ Count = $r[0]; Light = $r[1] }
}
