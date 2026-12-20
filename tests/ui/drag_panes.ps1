# Split pane headers and the drop targets of a drag, focus-free.
# - closes pane 3 of 4 by a posted click on its header's x: the other 3 panes
#   and all 4 tabs stay; a middle click on a header closes that pane too
# - the x's two-line tooltip in English and Chinese, the red "Closes this pane"
#   preview (held through WM_PANE_HEADER, as the menu item holds it)
# - the drop target per point through WM_DROP_PROBE (no real mouse): each pane,
#   the whole editor with one pane, none on the status bar; a tab dropped on a
#   pane shows there
# -ShotDir dir saves dark and light, English and Chinese screenshots of a
# 4-pane split with headers, the red preview and the "Open here" highlight.
# Usage: pwsh tests/ui/drag_panes.ps1 [-Exe target\release\RENotepad.exe] [-ShotDir dir]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$ShotDir = '')
. "$PSScriptRoot\lib.ps1"

Add-Type -Name PaneHelp -Namespace Z -MemberDefinition @'
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, int[] r);
  [DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr h, int[] pt);
  [DllImport("kernel32.dll", CharSet=CharSet.Unicode)] public static extern uint GlobalGetAtomNameW(ushort a, System.Text.StringBuilder s, int n);
  [DllImport("kernel32.dll")] public static extern ushort GlobalDeleteAtom(ushort a);
  delegate bool Cb(IntPtr h, IntPtr l);
  public static IntPtr[] VisibleByClass(IntPtr main, string cls) {
    var list = new System.Collections.Generic.List<IntPtr>();
    EnumChildWindows(main, (h, l) => {
      var c = new System.Text.StringBuilder(64);
      GetClassNameW(h, c, 64);
      if (c.ToString() == cls && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0) list.Add(h);
      return true;
    }, IntPtr.Zero);
    return list.ToArray();
  }
  public static int[] ClientRectOf(IntPtr main, IntPtr child) {
    var r = new int[4]; GetWindowRect(child, r);
    var p1 = new int[] { r[0], r[1] }; var p2 = new int[] { r[2], r[3] };
    ScreenToClient(main, p1); ScreenToClient(main, p2);
    return new int[] { p1[0], p1[1], p2[0], p2[1] };
  }
'@

$WM_DROP_PROBE = 0x8000 + 63
$WM_PANE_HEADER = 0x8000 + 64
$IDM_DARK = 44
$IDM_BACKDROP_NONE = 68
$IDM_LANG_EN = 78
$IDM_LANG_ZH_CN = 79
$IDM_SPLIT_OFF = 82
$IDM_SPLIT_GRID = 85

function Hdr($main, $pane, $op) { [int64][Q]::SendMessageW($main, $WM_PANE_HEADER, [IntPtr]$pane, [IntPtr]$op) }
function Probe($main, $x, $y, $op) { [int64][Q]::SendMessageW($main, $WM_DROP_PROBE, [IntPtr](($y -shl 16) -bor ($x -band 0xFFFF)), [IntPtr]$op) }
function Unpack($v) { @(([int]($v -band 0xFFFF)), ([int](($v -shr 16) -band 0xFFFF))) }
function Lp($x, $y) { [IntPtr](($y -shl 16) -bor ($x -band 0xFFFF)) }
function AtomText($atom) {
  if ($atom -eq 0) { return '' }
  $sb = New-Object Text.StringBuilder 512
  [Z.PaneHelp]::GlobalGetAtomNameW([uint16]$atom, $sb, 512) | Out-Null
  [Z.PaneHelp]::GlobalDeleteAtom([uint16]$atom) | Out-Null
  $sb.ToString()
}
# The text of each visible editor, and the editor under client point (x, y).
function Shown($main) { ,@([Z.PaneHelp]::VisibleByClass($main, 'Edit') | ForEach-Object { (Text $_).Trim() } | Sort-Object) }
function EditAt($main, $x, $y) {
  foreach ($e in [Z.PaneHelp]::VisibleByClass($main, 'Edit')) {
    $r = [Z.PaneHelp]::ClientRectOf($main, $e)
    if ($x -ge $r[0] -and $x -lt $r[2] -and $y -ge $r[1] -and $y -lt $r[3]) { return $e }
  }
  [IntPtr]::Zero
}
function Shot($main, $name) { if ($ShotDir) { Snap $main (Join-Path $ShotDir $name); Crop-ToFrame $main (Join-Path $ShotDir $name) } }

$Dir = Join-Path $env:TEMP 'renotepad-drag-panes'
New-Item -ItemType Directory -Force $Dir | Out-Null
if ($ShotDir) { New-Item -ItemType Directory -Force $ShotDir | Out-Null }
# In tree order: the tabs open in this order, so tab k is $names[k].
$names = @('alpha.txt', 'beta.txt', 'delta.txt', 'gamma.txt')
$files = @()
foreach ($n in $names) { $f = Join-Path $Dir $n; [IO.File]::WriteAllText($f, "$n pane text`r`nsecond line of $n`r`n"); $files += $f }

$script:failed = $false
$p = $null
try {
  # A folder argument shows the folder pane; its tree opens the 4 files.
  $p = Start-Process $Exe -ArgumentList "`"$Dir`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
  Start-Sleep -Milliseconds 700
  Show-Ghost $main 1300 780
  Cmd $main $IDM_LANG_EN
  Cmd $main $IDM_BACKDROP_NONE
  $tree = [Z.PaneHelp]::VisibleByClass($main, 'SysTreeView32')
  Check 'the folder pane shows' $tree.Count 1
  function Pick-Tree($i) {
    $it = [Q]::SendMessageW($tree[0], 0x110A, [IntPtr]0, [IntPtr]::Zero)        # TVGN_ROOT
    for ($k = 0; $k -lt $i; $k++) { $it = [Q]::SendMessageW($tree[0], 0x110A, [IntPtr]1, $it) } # TVGN_NEXT
    [Q]::SendMessageW($tree[0], 0x110B, [IntPtr]9, $it) | Out-Null              # TVGN_CARET
    Start-Sleep -Milliseconds 150
  }
  Pick-Tree 0; Cmd $main 200 # CMD_OPEN: alpha.txt in the one tab
  Check 'one tab: alpha.txt' (Title $main) 'alpha.txt - RENotepad'

  # One pane: no headers, the whole editor is the drop target.
  Check 'one pane has no header' (Hdr $main 0 0) 0
  Check 'one pane: the folder pane is no target' (Probe $main 100 400 1) 0
  $code = Probe $main 900 400 1
  Check 'one pane: the whole editor is the drop target' $code 1000
  Check 'one pane: the overlay shows "Open here"' ((Hdr $main 0 4) -shr 8) 1
  Shot $main 'open-here-one-pane-dark-en.png'
  Check 'one pane: the status bar is no target' (Probe $main 900 770 1) 0
  Check 'one pane: the overlay goes off the target' ((Hdr $main 0 4) -shr 8) 0
  Probe $main 0 0 0 | Out-Null

  foreach ($i in 1..3) { Pick-Tree $i; Cmd $main 220 } # CMD_SPLIT_NEW_PANE
  Cmd $main $IDM_SPLIT_GRID
  Check 'grid shows 4 editors' ([Z.PaneHelp]::VisibleByClass($main, 'Edit').Count) 4
  Check 'grid: 4 tabs' ([Q]::CountEdits($main)) 4
  $xs = @(0..3 | ForEach-Object { ,(Unpack (Hdr $main $_ 0)) })
  Check 'grid: each pane has an x' (@($xs | Where-Object { $_[0] -gt 0 }).Count) 4
  Check 'no pane 5' (Hdr $main 4 0) 0
  $tip = AtomText (Hdr $main 2 3)
  Check 'x tooltip (EN)' $tip "Close pane`nClose this pane. The file stays open in its tab."

  # Drop target per pane.
  foreach ($i in 0..3) {
    $c = $xs[$i]
    Check "drop target: pane $($i + 1)" (Probe $main ($c[0] - 120) ($c[1] + 120) 1) ($i + 1)
  }
  Check 'drop target: status bar is none' (Probe $main 900 770 1) 0
  Check 'drop target: folder pane is none' (Probe $main 100 400 1) 0
  Probe $main 0 0 0 | Out-Null

  # The red preview, held as the menu item holds it.
  Check 'hold red preview on pane 3' (Hdr $main 2 1) 1
  Check 'red preview on pane 3, close overlay' (Hdr $main 0 4) (3 -bor (2 -shl 8))
  Hdr $main 2 2 | Out-Null
  Check 'red preview off' (Hdr $main 0 4) 0

  # Close pane 3 of 4 by its header's x (posted clicks, no real mouse).
  $c = $xs[2]
  $before = Shown $main
  $closedEdit = EditAt $main ($c[0] - 120) ($c[1] + 120)
  $closedText = (Text $closedEdit).Trim()
  [Q]::PostMessageW($main, 0x0201, [IntPtr]1, (Lp $c[0] $c[1])) | Out-Null
  Start-Sleep -Milliseconds 150
  Check 'pressed x shows the red preview' (Hdr $main 0 4) (3 -bor (2 -shl 8))
  [Q]::PostMessageW($main, 0x0202, [IntPtr]0, (Lp $c[0] $c[1])) | Out-Null
  Start-Sleep -Milliseconds 400
  $after = Shown $main
  Check 'close pane 3: 3 editors stay' $after.Count 3
  Check 'close pane 3: its file left the panes' ($after -contains $closedText) $false
  Check 'close pane 3: the other 3 panes keep their files' ((@($before | Where-Object { $_ -ne $closedText }) -join '|') -eq ($after -join '|')) $true
  Check 'close pane 3: all 4 tabs stay open' ([Q]::CountEdits($main)) 4
  Check 'close pane 3: its editor still exists' ([Q]::IsWindowEnabled($closedEdit)) $true
  Check 'close pane 3: no red preview left' (Hdr $main 0 4) 0

  # Drop the closed file's tab back on pane 1: it shows there.
  $k = [array]::IndexOf($names, ($closedText -split ' ')[0])
  $p1 = Unpack (Hdr $main 0 0)
  $code = Probe $main ($p1[0] - 120) ($p1[1] + 120) (0x100 + $k)
  Check 'tab drop on pane 1 hits pane 1' $code 1
  Check 'tab drop: the tab shows again' ((Shown $main) -contains $closedText) $true
  Check 'tab drop: still 3 panes' ([Z.PaneHelp]::VisibleByClass($main, 'Edit').Count) 3
  Check 'tab drop: still 4 tabs' ([Q]::CountEdits($main)) 4

  # Middle click on a header closes that pane.
  $t = Unpack (Hdr $main 1 5)
  [Q]::PostMessageW($main, 0x0208, [IntPtr]0, (Lp $t[0] $t[1])) | Out-Null
  Start-Sleep -Milliseconds 400
  Check 'middle click on header 2 leaves 2 panes' ([Z.PaneHelp]::VisibleByClass($main, 'Edit').Count) 2
  Check 'middle click: all 4 tabs stay open' ([Q]::CountEdits($main)) 4

  # Screenshots: dark and light, English and Chinese.
  if ($ShotDir) {
    foreach ($theme in @('dark', 'light')) {
      foreach ($lang in @('en', 'zh-cn')) {
        Cmd $main $(if ($lang -eq 'en') { $IDM_LANG_EN } else { $IDM_LANG_ZH_CN })
        Cmd $main $IDM_SPLIT_GRID
        Start-Sleep -Milliseconds 300
        Shot $main "headers-4-panes-$theme-$lang.png"
        Hdr $main 2 1 | Out-Null
        Start-Sleep -Milliseconds 200
        Shot $main "red-preview-$theme-$lang.png"
        Hdr $main 2 2 | Out-Null
        $c = Unpack (Hdr $main 1 0)
        Probe $main ($c[0] - 120) ($c[1] + 120) 1 | Out-Null
        Start-Sleep -Milliseconds 200
        Shot $main "open-here-$theme-$lang.png"
        Probe $main 0 0 0 | Out-Null
        if ($lang -eq 'zh-cn') {
          Check "x tooltip (zh-CN, $theme)" (AtomText (Hdr $main 0 3)) "关闭窗格`n关闭此窗格。文件仍在其标签页中打开。"
        }
      }
      Cmd $main $IDM_DARK
    }
    Cmd $main $IDM_LANG_EN
  }
  Cmd $main $IDM_SPLIT_OFF
  Check 'split off: no headers' (Hdr $main 0 0) 0
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
