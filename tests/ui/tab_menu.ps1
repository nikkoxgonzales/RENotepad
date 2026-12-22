# The right-click menu of a tab (src/app/mod.rs show_tab_menu), focus-free: a posted
# WM_RBUTTONUP on a tab opens it, a posted letter picks an item. Its labels and
# greyed items, each close command from a tab that is not active, Cancel in the
# middle of a run, Close all with unsaved tabs, Reopen, split view, zh-CN.
# A real popup menu opens near the top-left of the screen for about half a second
# each time. It never takes focus.
# Usage: pwsh tests/ui/tab_menu.ps1 [-Exe target\release\RENotepad.exe] [-Shots <folder>]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$Shots = '')
. "$PSScriptRoot\lib.ps1"
$script:failed = $false
$Exe = (Resolve-Path $Exe).Path
Add-Type -Name TM -Namespace Z -MemberDefinition @'
[DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr m);
[DllImport("user32.dll")] public static extern uint GetMenuState(IntPtr m, uint i, uint f);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetMenuStringW(IntPtr m, uint i, System.Text.StringBuilder s, int n, uint f);
[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
'@
# Opens files in the running window as a second start would (WM_COPYDATA), as reopen_tab.ps1.
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Ipc {
  [StructLayout(LayoutKind.Sequential)] struct CDS { public IntPtr dwData; public int cbData; public IntPtr lpData; }
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, ref CDS l);
  public static void Open(IntPtr h, string[] paths) {
    var ms = new System.IO.MemoryStream(); ms.WriteByte(1); ms.WriteByte(0);
    ms.Write(BitConverter.GetBytes((uint)paths.Length), 0, 4);
    foreach (var p in paths) { var b = System.Text.Encoding.UTF8.GetBytes(p); ms.Write(BitConverter.GetBytes((uint)b.Length), 0, 4); ms.Write(b, 0, b.Length); }
    var bytes = ms.ToArray(); var mem = Marshal.AllocHGlobal(bytes.Length); Marshal.Copy(bytes, 0, mem, bytes.Length);
    var c = new CDS { dwData = (IntPtr)0x52454E50, cbData = bytes.Length, lpData = mem };
    SendMessageW(h, 0x4A, IntPtr.Zero, ref c); Marshal.FreeHGlobal(mem);
    var n = new CDS(); SendMessageW(h, 0, IntPtr.Zero, ref n);
  }
}
'@
$WM_TAB_TEST = 0x8000 + 71; $LANG_EN = 78; $LANG_ZH = 79; $SPLIT_COLUMNS = 83; $YES = 6; $NO = 7; $CANCEL = 2
function T($what, $tab = 0) { [int64][Q]::SendMessageW($main, $WM_TAB_TEST, [IntPtr]$what, [IntPtr]$tab) }
function Ed($k) { [IntPtr](T 4 $k) }
function Names { (0..((T 3) - 1) | ForEach-Object { (Text (Ed $_)).Substring(0, 1) }) -join '' }
function Active { (Text (Ed (T 0))).Substring(0, 1) }
$Dir = Join-Path $env:TEMP "renotepad-tab-menu-$PID"
New-Item -ItemType Directory -Force $Dir | Out-Null
$files = foreach ($n in 'a', 'b', 'c', 'd', 'e') { $f = Join-Path $Dir "$n.txt"; [IO.File]::WriteAllText($f, "$n text"); $f }

# Five tabs a to e; the active tab is e.
function Start-App {
  $script:p = Start-Process $Exe -ArgumentList "`"$($files[0])`"" -WindowStyle Hidden -PassThru
  $script:main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 500
  Show-Ghost $main 1500 600
  [Ipc]::Open($main, [string[]]($files | Select-Object -Skip 1)); Start-Sleep -Milliseconds 400
  $script:scale = [Z.TM]::GetDpiForWindow($main) / 96.0
}
function Stop-App { if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force; [void]$p.WaitForExit(3000) } }
function RightClick($x, $y) {
  $l = [IntPtr](([int]($y * $scale) -shl 16) -bor [int]($x * $scale))
  [void][Q]::PostMessageW($main, 0x204, [IntPtr]2, $l); [void][Q]::PostMessageW($main, 0x205, [IntPtr]0, $l)
  Start-Sleep -Milliseconds 400
}
function Popup { $h = [Q]::Top($p.Id, '#32768', [NullString]::Value); if ($h -ne [IntPtr]::Zero -and [Q]::IsWindowVisible($h)) { $h } else { [IntPtr]::Zero } }
function Open-Menu($k) { RightClick (48 + 240 * $k + 60) 26; Popup }
function Close-Menu { [void][Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 300 } # WM_CANCELMODE
function Items($pop) {
  $m = [Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero) # MN_GETHMENU
  foreach ($i in 0..([Z.TM]::GetMenuItemCount($m) - 1)) {
    $sb = New-Object Text.StringBuilder 128; [void][Z.TM]::GetMenuStringW($m, $i, $sb, 128, 0x400)
    $st = [Z.TM]::GetMenuState($m, $i, 0x400)
    if ($st -band 0x800) { '-' } else { $sb.ToString() + $(if ($st -band 3) { ' (grey)' }) }
  }
}
function Pick($k, $letter) {
  if ((Open-Menu $k) -eq [IntPtr]::Zero) { "FAIL the menu of tab $k did not open"; $script:failed = $true; return }
  [void][Q]::PostMessageW($main, 0x102, [IntPtr][int][char]$letter, [IntPtr]1); Start-Sleep -Milliseconds 600
}
function Answer($id) {
  $ask = Wait-Top $p.Id 'RENotepadDialog' 'RENotepad'
  if ($ask -eq [IntPtr]::Zero) { 'FAIL no save question'; $script:failed = $true; return }
  [void][Q]::PostMessageW($ask, $WM_COMMAND, [IntPtr]$id, [IntPtr]::Zero); Start-Sleep -Milliseconds 600
}
function Asking { [Q]::Top($p.Id, 'RENotepadDialog', 'RENotepad') -ne [IntPtr]::Zero }
# The window with the open menu over it (PrintWindow sees one window at a time).
function Shot($pop, $name) {
  if (-not $Shots) { return }
  New-Item -ItemType Directory -Force $Shots | Out-Null
  $f = Join-Path $Shots $name; $g = "$f.menu.png"; Snap $main $f; Snap $pop $g
  $a = New-Object int[] 4; $b = New-Object int[] 4; [void][Q]::GetWindowRect($main, $a); [void][Q]::GetWindowRect($pop, $b)
  $x = [Drawing.Bitmap]::FromFile($f); $out = New-Object Drawing.Bitmap $x; $x.Dispose(); $m = [Drawing.Bitmap]::FromFile($g)
  $gr = [Drawing.Graphics]::FromImage($out); $gr.DrawImage($m, $b[0] - $a[0], $b[1] - $a[1], $m.Width, $m.Height); $gr.Dispose(); $m.Dispose()
  $out.Save($f); $out.Dispose(); Remove-Item $g; Crop-ToFrame $main $f; "SHOT $f"
}

try {
  # ---- 1. Labels, greyed items, no tab switch, the empty strip.
  Start-App
  Check 'five tabs, e active' "$(Names) $(Active)" 'abcde e'
  $pop = Open-Menu 1
  Check 'the menu of a middle tab' ((Items $pop) -join '|') "&Close tab`tCtrl+W|Close &other tabs|Close tabs to the &right|Close tabs to the &left|Close &all tabs|-|Reopen closed &tab`tCtrl+Shift+T (grey)"
  Check 'opening the menu does not switch tabs' (Active) 'e'
  Shot $pop 'tab-menu-dark.png'
  Close-Menu
  Check 'closing the menu closes no tab' (Names) 'abcde'
  Check 'first tab: nothing to the left' ((Items (Open-Menu 0))[3] -like '*(grey)') $true; Close-Menu
  Check 'last tab: nothing to the right' ((Items (Open-Menu 4))[2] -like '*(grey)') $true; Close-Menu
  RightClick (48 + 240 * 5 + 90) 26
  Check 'no tab menu on the empty strip' (Popup) ([IntPtr]::Zero)
  Cmd $main $LANG_ZH
  $pop = Open-Menu 1
  Check 'zh-CN labels' ((Items $pop) -join '|') "关闭标签页(&C)`tCtrl+W|关闭其他标签页(&O)|关闭右侧标签页(&R)|关闭左侧标签页(&L)|关闭所有标签页(&A)|-|重新打开关闭的标签页(&T)`tCtrl+Shift+T (grey)"
  Shot $pop 'tab-menu-zh.png'
  Close-Menu; Cmd $main $LANG_EN

  # ---- 2. Each command acts on the clicked tab, not on the active one.
  Pick 1 'c'; Check 'Close tab closes the clicked tab' "$(Names) $(Active)" 'acde e'
  Pick 0 't'; Check 'Reopen brings it back at its place' "$(Names) $(Active)" 'abcde b'
  Pick 3 'r'; Check 'Close tabs to the right' "$(Names) $(Active)" 'abcd b'
  Pick 2 'l'; Check 'Close tabs to the left' "$(Names) $(Active)" 'cd c'
  Pick 1 'o'; Check 'Close other tabs, from a tab that is not active' "$(Names) $(Active)" 'd d'
  Check 'one tab: others, right and left are grey' (@(Items (Open-Menu 0))[1..3] -like '*(grey)').Count 3; Close-Menu
  foreach ($k in 1..3) { Pick 0 't' }
  Check 'three times Reopen: the last closed come back in order' (Names) 'abcd'
  Stop-App

  # ---- 3. Cancel in the middle of a run keeps all remaining tabs.
  Start-App
  foreach ($k in 1, 3) { Type-Text (Ed $k) ((Text (Ed $k)).Substring(0, 1) + ' changed ') }
  Pick 2 'a'
  Check 'Close all closed a, then asks about b' "$(Names) $(Active)" 'bcde b'
  Answer $NO
  Check 'and then asks about d' "$(Names) $(Active) $(Asking)" 'de d True'
  Answer $CANCEL
  Check 'Cancel keeps d and e, d active' "$(Names) $(Active)" 'de d'
  Check 'Cancel asks nothing more' (Asking) $false
  Check 'd keeps its changed text' ((Text (Ed 0)) -like 'd changed*') $true
  Check 'the file of b is as it was (not saved)' ([IO.File]::ReadAllText($files[1])) 'b text'
  # A close of the window during the question must not ask a second time.
  Pick 0 'a'
  [void][Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 400
  Answer $CANCEL
  Check 'a window close during the question: one Cancel ends all' "$(Names) $(Asking) $($p.HasExited)" 'de False False'
  # ---- 4. Close all with unsaved tabs ends like closing the last tab: the window closes.
  Type-Text (Ed 1) 'e changed '
  Pick 1 'a'; Answer $YES; Answer $NO
  Check 'Close all ends the app' $p.WaitForExit(4000) $true
  Check 'Save in the run saved d' ([IO.File]::ReadAllText($files[3]) -like 'd changed*') $true
  Check "Don't save in the run left e" ([IO.File]::ReadAllText($files[4])) 'e text'
  [IO.File]::WriteAllText($files[3], 'd text')

  # ---- 5. Split view.
  Start-App
  Cmd $main $SPLIT_COLUMNS
  $shown = @(0..4 | Where-Object { (T 2 $_) -ge 0 })
  Check 'two panes' $shown.Count 2
  $keep = $shown[0]; $n = (Text (Ed $keep)).Substring(0, 1)
  Pick $keep 'o'
  Check 'split view: Close other tabs keeps the clicked tab' "$(Names) $(Active)" "$n $n"
  Check 'split view: its editor shows' ([Q]::VisibleEdit($main)) (Ed 0)
  Stop-App
} finally {
  Stop-App
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
