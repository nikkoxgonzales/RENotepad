# Flexible multi-pane split view & editable Markdown live split, focus-free.
# Usage: pwsh tests/ui/split_view.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"

Add-Type -Name SplitHelp -Namespace Z -MemberDefinition @'
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, int[] r);
  [DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr h, int[] pt);
  [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr m);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetMenuStringW(IntPtr m, uint id, System.Text.StringBuilder s, int max, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr GetSubMenu(IntPtr m, int pos);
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

function Assert-NoOverlap($name, $rects) {
  $overlap = $false
  for ($i = 0; $i -lt $rects.Count; $i++) {
    $a = $rects[$i]
    if (([int]$a[2] - [int]$a[0]) -lt 40 -or ([int]$a[3] - [int]$a[1]) -lt 40) { $overlap = $true }
    for ($j = $i + 1; $j -lt $rects.Count; $j++) {
      $b = $rects[$j]
      $ix = [Math]::Min([int]$a[2], [int]$b[2]) - [Math]::Max([int]$a[0], [int]$b[0])
      $iy = [Math]::Min([int]$a[3], [int]$b[3]) - [Math]::Max([int]$a[1], [int]$b[1])
      if ($ix -gt 0 -and $iy -gt 0) { $overlap = $true }
    }
  }
  Check $name ($overlap) $false
}

function Get-Rects($main, $handles, $sortIdx = -1) {
  $list = New-Object System.Collections.ArrayList
  foreach ($h in $handles) { [void]$list.Add([Z.SplitHelp]::ClientRectOf($main, $h)) }
  if ($sortIdx -ge 0) {
    $arr = $list.ToArray()
    [Array]::Sort($arr, [Comparison[object]]{ param($x,$y) ([int]$x[$sortIdx]).CompareTo([int]$y[$sortIdx]) })
    return ,$arr
  }
  return ,$list.ToArray()
}

function Drag-Point($main, $x1, $y1, $x2, $y2) {
  $lp1 = [IntPtr](($y1 -shl 16) -bor ($x1 -band 0xFFFF))
  $lp2 = [IntPtr](($y2 -shl 16) -bor ($x2 -band 0xFFFF))
  [Q]::PostMessageW($main, 0x0201, [IntPtr]1, $lp1) | Out-Null
  Start-Sleep -Milliseconds 80
  [Q]::PostMessageW($main, 0x0200, [IntPtr]1, $lp2) | Out-Null
  Start-Sleep -Milliseconds 120
  [Q]::PostMessageW($main, 0x0202, [IntPtr]0, $lp2) | Out-Null
  Start-Sleep -Milliseconds 250
}

function PreviewText($h) {
  $sb = New-Object Text.StringBuilder 4096
  [Q]::SendMessageW($h, 0x0D, [IntPtr]4096, $sb) | Out-Null
  $sb.ToString()
}

$Dir = Join-Path $env:TEMP 'renotepad-split-view'
$Shots = Join-Path $env:TEMP 'renotepad-split-view-shots'
New-Item -ItemType Directory -Force $Dir | Out-Null
New-Item -ItemType Directory -Force $Shots | Out-Null

$Md = Join-Path $Dir 'notes.md'
$F1 = Join-Path $Dir 'alpha.txt'
$F2 = Join-Path $Dir 'beta.txt'
$F3 = Join-Path $Dir 'gamma.txt'
$F4 = Join-Path $Dir 'delta.txt'
[IO.File]::WriteAllText($Md, "# Live Split`r`n`r`nInitial **markdown** body.`r`n")
[IO.File]::WriteAllText($F1, "Alpha pane 1`r`n")
[IO.File]::WriteAllText($F2, "Beta pane 2`r`n")
[IO.File]::WriteAllText($F3, "Gamma pane 3`r`n")
[IO.File]::WriteAllText($F4, "Delta pane 4`r`n")

$script:failed = $false
$IDM_DARK = 44
$IDM_BACKDROP_NONE = 68
$IDM_BACKDROP_MICA = 69
$IDM_LANG_EN = 78
$IDM_LANG_ZH_CN = 79
$IDM_SPLIT_MARKDOWN = 80
$IDM_SPLIT_OFF = 82
$IDM_SPLIT_COLUMNS = 83
$IDM_SPLIT_ROWS = 84
$IDM_SPLIT_GRID = 85
$IDM_SPLIT_BSP = 86
$IDM_SPLIT_MAIN_STACK = 87
$IDM_SPLIT_ADD_PANE = 88
$IDM_SPLIT_CLOSE_PANE = 89

$p = $null
try {
  # 1 & 2. Markdown Preview/Edit button + Editable Markdown Live Split
  $p = Start-Process $Exe -ArgumentList "`"$Md`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
  Start-Sleep -Milliseconds 400
  Show-Ghost $main 1080 680

  Cmd $main $IDM_LANG_EN
  Cmd $main $IDM_BACKDROP_NONE
  Snap $main (Join-Path $Shots 'md-tab-dark-classic.png')
  Cmd $main $IDM_BACKDROP_MICA
  Snap $main (Join-Path $Shots 'md-tab-dark-mica.png')

  Cmd $main $IDM_SPLIT_MARKDOWN
  Start-Sleep -Milliseconds 400
  $edits = [Z.SplitHelp]::VisibleByClass($main, 'Edit')
  $prevs = [Z.SplitHelp]::VisibleByClass($main, 'RICHEDIT50W')
  Check 'md live split has 1 visible Edit' $edits.Count 1
  Check 'md live split has 1 visible RichEdit' $prevs.Count 1
  if ($edits.Count -eq 1 -and $prevs.Count -eq 1) {
    $er = [Z.SplitHelp]::ClientRectOf($main, $edits[0])
    $pr = [Z.SplitHelp]::ClientRectOf($main, $prevs[0])
    Assert-NoOverlap 'md live split panes non-overlapping' @($er, $pr)
    Check 'md live split edit left of preview' ($er[2] -le $pr[0]) $true

    [Q]::SendMessageW($edits[0], 0xB1, [IntPtr]9999, [IntPtr]9999) | Out-Null
    Type-Text $edits[0] "`r`nLIVE_SYNC_TOKEN_42"
    Start-Sleep -Milliseconds 500
    $ptxt = PreviewText $prevs[0]
    Check 'md live split updates preview text' ($ptxt -match 'LIVE_SYNC_TOKEN_42') $true
    Check 'md live split marks tab modified' ((Title $main).StartsWith('*')) $true
    Snap $main (Join-Path $Shots 'split-md-live-dark.png')

    Cmd $main $IDM_DARK
    Start-Sleep -Milliseconds 300
    Snap $main (Join-Path $Shots 'split-md-live-light.png')
    Cmd $main $IDM_DARK
  }

  Cmd $main $IDM_SPLIT_OFF
  Check 'split off hides preview' ([Z.SplitHelp]::VisibleByClass($main, 'RICHEDIT50W').Count) 0

  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 250

  # 3. All 5 Nanobot Split Layouts + vertical & horizontal splitter dragging
  $p = Start-Process $Exe -ArgumentList "`"$F1`" `"$F2`" `"$F3`" `"$F4`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
  Start-Sleep -Milliseconds 450
  Show-Ghost $main 1120 720

  Cmd $main $IDM_SPLIT_COLUMNS
  $ed = [Z.SplitHelp]::VisibleByClass($main, 'Edit')
  Check 'columns visible panes' $ed.Count 2
  $rs = Get-Rects $main $ed 0
  Assert-NoOverlap 'columns non-overlapping' $rs
  Check 'columns side-by-side' ($rs[0][2] -lt $rs[1][0]) $true
  Snap $main (Join-Path $Shots 'split-columns.png')

  $sx = [int](($rs[0][2] + $rs[1][0]) / 2)
  $sy = [int](($rs[0][1] + $rs[0][3]) / 2)
  Drag-Point $main $sx $sy ($sx + 120) $sy
  $rs2 = Get-Rects $main ([Z.SplitHelp]::VisibleByClass($main, 'Edit')) 0
  Assert-NoOverlap 'columns post-drag non-overlapping' $rs2
  Check 'columns vertical drag widened left pane' (($rs2[0][2] - $rs2[0][0]) -gt ($rs[0][2] - $rs[0][0]) + 40) $true

  Cmd $main $IDM_SPLIT_ROWS
  $ed = [Z.SplitHelp]::VisibleByClass($main, 'Edit')
  Check 'rows visible panes' $ed.Count 2
  $rs = Get-Rects $main $ed 1
  Assert-NoOverlap 'rows non-overlapping' $rs
  Check 'rows stacked vertically' ($rs[0][3] -lt $rs[1][1]) $true
  Snap $main (Join-Path $Shots 'split-rows.png')

  $hx = [int](($rs[0][0] + $rs[0][2]) / 2)
  # The handle sits above the lower pane's header (28 px) and frame (2 px) at 96 DPI.
  $hy = [int]($rs[1][1] - (28 + 2 + 3) * [Lib.Dpi]::GetDpiForWindow($main) / 96.0)
  Drag-Point $main $hx $hy $hx ($hy + 90)
  $rs2 = Get-Rects $main ([Z.SplitHelp]::VisibleByClass($main, 'Edit')) 1
  Assert-NoOverlap 'rows post-drag non-overlapping' $rs2
  Check 'rows horizontal drag heightened top pane' (($rs2[0][3] - $rs2[0][1]) -gt ($rs[0][3] - $rs[0][1]) + 30) $true

  Cmd $main $IDM_SPLIT_ADD_PANE
  Check 'add pane reaches 3' ([Z.SplitHelp]::VisibleByClass($main, 'Edit').Count) 3
  Cmd $main $IDM_SPLIT_ADD_PANE
  Check 'add pane reaches 4' ([Z.SplitHelp]::VisibleByClass($main, 'Edit').Count) 4

  Cmd $main $IDM_SPLIT_GRID
  $ed = [Z.SplitHelp]::VisibleByClass($main, 'Edit')
  Check 'grid visible panes' $ed.Count 4
  $rs = Get-Rects $main $ed
  Assert-NoOverlap 'grid non-overlapping' $rs
  Snap $main (Join-Path $Shots 'split-grid.png')

  Cmd $main $IDM_SPLIT_BSP
  $ed = [Z.SplitHelp]::VisibleByClass($main, 'Edit')
  Check 'bsp visible panes' $ed.Count 4
  $rs = Get-Rects $main $ed
  Assert-NoOverlap 'bsp non-overlapping' $rs
  Snap $main (Join-Path $Shots 'split-bsp.png')

  Cmd $main $IDM_SPLIT_MAIN_STACK
  $ed = [Z.SplitHelp]::VisibleByClass($main, 'Edit')
  Check 'main+stack visible panes' $ed.Count 4
  $rs = Get-Rects $main $ed 0
  Assert-NoOverlap 'main+stack non-overlapping' $rs
  Check 'main+stack left pane wider than stack' (($rs[0][2] - $rs[0][0]) -gt ($rs[1][2] - $rs[1][0])) $true
  Snap $main (Join-Path $Shots 'split-mainstack.png')

  Cmd $main $IDM_SPLIT_CLOSE_PANE
  Check 'close pane reduces to 3' ([Z.SplitHelp]::VisibleByClass($main, 'Edit').Count) 3

  # 4. zh-CN localization check on View > Split view submenu
  Cmd $main $IDM_LANG_ZH_CN
  Start-Sleep -Milliseconds 300
  Snap $main (Join-Path $Shots 'split-zh-cn.png')
  [Q]::PostMessageW($main, 0x112, [IntPtr]0xF100, [IntPtr][int][char]'v') | Out-Null
  Start-Sleep -Milliseconds 400
  $pop = [Q]::Top($p.Id, '#32768', [NullString]::Value)
  $zhOk = $false
  if ($pop -ne [IntPtr]::Zero -and [Q]::IsWindowVisible($pop)) {
    $hm = [Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero)
    $cnt = [Z.SplitHelp]::GetMenuItemCount($hm)
    for ($i = 0; $i -lt $cnt; $i++) {
      $sb = New-Object Text.StringBuilder 128
      [Z.SplitHelp]::GetMenuStringW($hm, [uint32]$i, $sb, 128, 0x400) | Out-Null
      if ($sb.ToString() -match '\u5206\u5C4F\u89C6\u56FE') {
        $sub = [Z.SplitHelp]::GetSubMenu($hm, $i)
        if ($sub -ne [IntPtr]::Zero) {
          $sc = [Z.SplitHelp]::GetMenuItemCount($sub)
          $allZh = ($sc -ge 8)
          for ($j = 0; $j -lt $sc; $j++) {
            $ssb = New-Object Text.StringBuilder 128
            $len = [Z.SplitHelp]::GetMenuStringW($sub, [uint32]$j, $ssb, 128, 0x400)
            if ($len -gt 0 -and -not ($ssb.ToString() -match '[\u4E00-\u9FFF]')) { $allZh = $false }
          }
          $zhOk = $allZh
        }
      }
    }
    [Q]::PostMessageW($main, 0x1B, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    [Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  }
  Check 'zh-CN split submenu has localized CJK labels' $zhOk $true

  Cmd $main $IDM_SPLIT_OFF
  Check 'split off returns to 1 edit' ([Z.SplitHelp]::VisibleByClass($main, 'Edit').Count) 1
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 250

  # 5. Folder pane > Display in split view (v0.22.0 regressions). Starts from
  #    one untouched Untitled tab, the way a folder argument opens.
  #    - one tab + "Pane 2" made [a, a]: the left pane stayed blank
  #    - 3-4 panes split 50/25/12.5/12.5
  #    - the title kept the closed pane's file
  #    - a table/image viewer covered every pane
  $Dir2 = Join-Path $Dir 'tree'
  New-Item -ItemType Directory -Force $Dir2 | Out-Null
  foreach ($n in 1..3) { [IO.File]::WriteAllText((Join-Path $Dir2 "p$n.txt"), "pane file $n`r`n") }
  [IO.File]::WriteAllText((Join-Path $Dir2 't.csv'), "name,qty`r`napple,3`r`n")
  $p = Start-Process $Exe -ArgumentList "`"$Dir2`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
  Start-Sleep -Milliseconds 700
  Show-Ghost $main 1300 720
  $tree = [Z.SplitHelp]::VisibleByClass($main, 'SysTreeView32')
  Check 'display in split: folder argument shows the tree' $tree.Count 1
  # Tree order: p1.txt, p2.txt, p3.txt, t.csv (top-level items; the root is the header).
  function Pick-Tree($i) {
    $it = [Q]::SendMessageW($tree[0], 0x110A, [IntPtr]0, [IntPtr]::Zero)        # TVGN_ROOT
    for ($k = 0; $k -lt $i; $k++) { $it = [Q]::SendMessageW($tree[0], 0x110A, [IntPtr]1, $it) } # TVGN_NEXT
    [Q]::SendMessageW($tree[0], 0x110B, [IntPtr]9, $it) | Out-Null              # TVGN_CARET
    Start-Sleep -Milliseconds 150
  }
  # The width of each pane: an Edit plus the gutter at its left, if any.
  function Pane-Widths() {
    $g = [Z.SplitHelp]::VisibleByClass($main, 'RENotepadGutter')
    $gr = if ($g.Count -eq 1) { [Z.SplitHelp]::ClientRectOf($main, $g[0]) } else { $null }
    $rs = Get-Rects $main ([Z.SplitHelp]::VisibleByClass($main, 'Edit')) 0
    ,@($rs | ForEach-Object { $w = $_[2] - $_[0]; if ($gr -and $gr[2] -eq $_[0]) { $w += $gr[2] - $gr[0] }; $w })
  }
  $CMD_SPLIT_PANE_2 = 217; $CMD_SPLIT_PANE_4 = 219; $CMD_SPLIT_NEW_PANE = 220

  Pick-Tree 0; Cmd $main $CMD_SPLIT_PANE_2
  $ed = [Z.SplitHelp]::VisibleByClass($main, 'Edit')
  Check 'display in split: one tab + Pane 2 shows 2 editors (no blank pane)' $ed.Count 2
  $rs = Get-Rects $main $ed 0
  Assert-NoOverlap 'display in split: Pane 2 non-overlapping' $rs
  Check 'display in split: Pane 2 title' (Title $main) 'p1.txt - RENotepad'

  Pick-Tree 1; Cmd $main $CMD_SPLIT_PANE_4
  $ed = [Z.SplitHelp]::VisibleByClass($main, 'Edit')
  Check 'display in split: Pane 4 with 3 tabs shows 3 editors, no repeat' $ed.Count 3
  Assert-NoOverlap 'display in split: Pane 4 non-overlapping' (Get-Rects $main $ed 0)

  Pick-Tree 2; Cmd $main $CMD_SPLIT_NEW_PANE
  $ed = [Z.SplitHelp]::VisibleByClass($main, 'Edit')
  Check 'display in split: new pane reaches 4 editors' $ed.Count 4
  $w = Pane-Widths
  $spread = ($w | Measure-Object -Maximum).Maximum - ($w | Measure-Object -Minimum).Minimum
  Check "display in split: 4 columns share the width equally ($($w -join '/'))" ($spread -le 3) $true
  Snap $main (Join-Path $Shots 'split-display-in-split-4.png')

  Check 'display in split: title follows p3' (Title $main) 'p3.txt - RENotepad'
  Cmd $main $IDM_SPLIT_CLOSE_PANE
  Check 'display in split: close pane leaves 3 editors' ([Z.SplitHelp]::VisibleByClass($main, 'Edit').Count) 3
  Check 'display in split: title leaves the closed p3' ((Title $main) -ne 'p3.txt - RENotepad') $true
  $w = Pane-Widths
  $spread = ($w | Measure-Object -Maximum).Maximum - ($w | Measure-Object -Minimum).Minimum
  Check "display in split: 3 columns equal after close ($($w -join '/'))" ($spread -le 3) $true

  Pick-Tree 3; Cmd $main $CMD_SPLIT_NEW_PANE
  $tv = [Z.SplitHelp]::VisibleByClass($main, 'RENotepadTableView')
  Check 'display in split: the CSV table shows' $tv.Count 1
  if ($tv.Count -eq 1) {
    $tr = [Z.SplitHelp]::ClientRectOf($main, $tv[0])
    $er = Get-Rects $main ([Z.SplitHelp]::VisibleByClass($main, 'Edit')) 0
    Check 'display in split: 3 editors beside the table' $er.Count 3
    Assert-NoOverlap 'display in split: the table stays in its pane' (@($er) + ,$tr)
  }
  Snap $main (Join-Path $Shots 'split-display-in-split-table.png')
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
