# .editorconfig, View > Show whitespace and Settings > Trim trailing whitespace
# on save, in the real exe, driven by window messages only (no keystrokes, no
# focus, hidden or ghost windows, the test key):
# - .editorconfig: indent_style/indent_size win over the detector, the label
#   shows the mark and the indent menu its line, a user choice wins over it,
#   a reload (Follow tail) reads the file again, end_of_line and charset for a
#   new (empty) file, insert_final_newline and trim_trailing_whitespace at save;
# - Trim on save: one undo step, the caret keeps its line and column, a
#   Markdown hard line break stays, .editorconfig false wins over the setting;
# - Show whitespace: marks in the tab and space cells, none on the glyphs, at
#   tab widths 2, 4 and 8, after a zoom, in light mode and in both split
#   editors; the text does not change; fShowWhitespace and fTrimOnSave saved.
# Screenshots (-Shots folder): Show whitespace at tab width 4 in dark and
# light, EN and zh-CN, and the indent label sourced from .editorconfig.
# Usage: pwsh tests/ui/editorconfig_whitespace.ps1 [-Exe target\release\RENotepad.exe] [-Shots <folder>]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$Shots = '')
. "$PSScriptRoot\lib.ps1"
Add-Type -Name EC -Namespace Z -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string w);
[DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr m);
[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, int[] r);
[DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr h);
[DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr h, IntPtr dc);
[DllImport("user32.dll")] public static extern bool UpdateWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool InvalidateRect(IntPtr h, IntPtr r, bool erase);
[DllImport("gdi32.dll")] public static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint rop);
public delegate bool P(IntPtr h, IntPtr l);
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, P cb, IntPtr l);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
public static IntPtr[] VisibleEdits(IntPtr main) {
  var list = new System.Collections.ArrayList();
  EnumChildWindows(main, (h, l) => { var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64);
    if (c.ToString() == "Edit" && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0) list.Add(h); return true; }, IntPtr.Zero);
  return (IntPtr[])list.ToArray(typeof(IntPtr));
}
'@
# The editor's pixels after a full repaint (BitBlt from its DC, as syntax.ps1).
function EdShot($ed) {
  [void][Z.EC]::InvalidateRect($ed, [IntPtr]::Zero, $false); [void][Z.EC]::UpdateWindow($ed); Start-Sleep -Milliseconds 150
  $r = New-Object int[] 4; [void][Q]::GetClientRect($ed, $r)
  $b = New-Object Drawing.Bitmap ([Math]::Max(1, $r[2])), ([Math]::Max(1, $r[3]))
  $g = [Drawing.Graphics]::FromImage($b); $dc = $g.GetHdc(); $src = [Z.EC]::GetDC($ed)
  [void][Z.EC]::BitBlt($dc, 0, 0, $r[2], $r[3], $src, 0, 0, 0x00CC0020) # SRCCOPY
  [void][Z.EC]::ReleaseDC($ed, $src); $g.ReleaseHdc($dc); $g.Dispose()
  $b
}
# Pixels that differ between two shots inside [x0,x1) x [y0,y1), by more than
# 4 in a channel: in light mode the double-buffered paint moves ClearType
# fringe values by 1 (143 to 144); a mark moves white to gray 179.
function PixDiff($a, $b, $x0, $y0, $x1, $y1) {
  $n = 0
  for ($y = [Math]::Max(0, $y0); $y -lt [Math]::Min($a.Height, $y1); $y++) {
    for ($x = [Math]::Max(0, $x0); $x -lt [Math]::Min($a.Width, $x1); $x++) {
      $c1 = $a.GetPixel($x, $y); $c2 = $b.GetPixel($x, $y)
      if ([Math]::Max([Math]::Max([Math]::Abs($c1.R - $c2.R), [Math]::Abs($c1.G - $c2.G)), [Math]::Abs($c1.B - $c2.B)) -gt 4) { $n++; if ($env:EC_DUMP) { Write-Host "  px $x,$y on=$($a.GetPixel($x, $y)) off=$($b.GetPixel($x, $y))" } }
    }
  }
  $n
}
$script:failed = $false
$SAVE = 4; $UNDO = 16; $ZOOM_IN = 40; $ZOOM_RESET = 42; $DARK = 44; $FOLLOW_TAIL = 60; $LANG_EN = 78; $LANG_ZH = 79
$SPLIT_TABS = 81; $SPLIT_OFF = 82; $TW = @{ 2 = 158; 4 = 159; 8 = 160 }; $TABS = 162; $SHOW_WS = 165; $TRIM = 166
$WM_STATUS_PART = 0x8000 + 60
$Root = Join-Path $env:TEMP 'renotepad-ecws'
Remove-Item $Root -Recurse -ErrorAction SilentlyContinue
$Dir = Join-Path $Root 'proj'; $Plain = Join-Path $Root 'plain'
New-Item -ItemType Directory -Force (Join-Path $Dir 'new'), $Plain | Out-Null
if ($Shots) { New-Item -ItemType Directory -Force $Shots | Out-Null }
$EcText = "root = true`n[*]`ntrim_trailing_whitespace = false`n[*.py]`nindent_style = space`nindent_size = 2`n[*.md]`ntrim_trailing_whitespace = true`n[new/*.txt]`nend_of_line = lf`ncharset = utf-16le`ninsert_final_newline = true`n"
[IO.File]::WriteAllText((Join-Path $Dir '.editorconfig'), $EcText)
[IO.File]::WriteAllText((Join-Path $Plain '.editorconfig'), "root = true`n")

function Status { $sb = New-Object Text.StringBuilder 1024; [void][Q]::SendMessageW($st, 0x0D, [IntPtr]1024, $sb); $sb.ToString() }
function SetSel($s, $t) { [void][Q]::SendMessageW($e, 0xB1, [IntPtr]$s, [IntPtr]$t); Start-Sleep -Milliseconds 250 }
function Modified { [int][Q]::SendMessageW($e, 0xB8, [IntPtr]::Zero, [IntPtr]::Zero) }
function SendCmd($id) { [void][Q]::SendMessageW($main, $WM_COMMAND, [IntPtr]$id, [IntPtr]::Zero); Start-Sleep -Milliseconds 300 }
function Pos($ed, $i) { $r = [Q]::SendMessageW($ed, 0xD6, [IntPtr]$i, [IntPtr]::Zero).ToInt64(); @([int][int16]($r -band 0xFFFF), [int][int16](($r -shr 16) -band 0xFFFF)) }
function Start-App($file) {
  $script:p = Start-Process $Exe -ArgumentList "`"$file`"" -WindowStyle Hidden -PassThru
  $script:main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 500
  Show-Ghost $main
  $script:e = [Q]::VisibleEdit($main)
  $script:st = [Z.EC]::FindWindowExW($main, [IntPtr]::Zero, 'RENotepadStatus', [NullString]::Value)
}
function Stop-App {
  if ($e -and $e -ne [IntPtr]::Zero) { foreach ($x in [Z.EC]::VisibleEdits($main)) { [void][Q]::SendMessageW($x, 0xB9, [IntPtr]0, [IntPtr]0) } }
  if ($p -and -not $p.HasExited) {
    [void][Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $p.WaitForExit(5000)) { Stop-Process -Id $p.Id -Force }
  }
}
function Shot-Main($name) { if ($Shots) { $f = Join-Path $Shots $name; Snap $main $f; Crop-ToFrame $main $f; "SHOT $f" } }
function Menu-Items($shot) {
  $x = [Q]::SendMessageW($st, $WM_STATUS_PART, [IntPtr]7, [IntPtr]::Zero).ToInt64()
  [void][Q]::PostMessageW($st, 0x202, [IntPtr]::Zero, [IntPtr](($x -band 0xFFFF) -bor (8 -shl 16))) # WM_LBUTTONUP on the indent part
  Start-Sleep -Milliseconds 600
  $pop = [Q]::Top($p.Id, '#32768', [NullString]::Value)
  $n = if ($pop -ne [IntPtr]::Zero) { [Z.EC]::GetMenuItemCount([Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero)) } else { 'none' }
  if ($pop -ne [IntPtr]::Zero -and $shot -and $Shots) { $f = Join-Path $Shots $shot; Snap $pop $f; Write-Host "SHOT $f" }
  [void][Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 400 # WM_CANCELMODE
  $n
}

# ---- 1. .editorconfig indent: spaces 2 over a file that the detector reads as tabs.
$Py = Join-Path $Dir 'a.py'
[IO.File]::WriteAllText($Py, "def f():`r`n`tpass`r`n")
Start-App $Py
try {
  Check '.editorconfig: the label says Spaces: 2 with the mark' ((Status) -match 'Spaces: 2 \*') $true
  [void][Q]::SendMessageW($e, 0xB1, [IntPtr]10, [IntPtr]10); [void][Q]::SendMessageW($e, 0x102, [IntPtr]9, [IntPtr]1) # caret at line 2 start, WM_CHAR Tab
  Start-Sleep -Milliseconds 200
  Check '.editorconfig: the Tab key types 2 spaces' ((Text $e).StartsWith("def f():`r`n  `tpass")) $true
  SendCmd $UNDO
  Check '.editorconfig: the indent menu has its line and a separator (11 items)' (Menu-Items 'ec-indent-menu-en.png') 11
  Shot-Main 'ec-indent-label-en.png'
  SendCmd $LANG_ZH; Start-Sleep -Milliseconds 300
  Check '.editorconfig: zh-CN label with the mark' ((Status) -match '空格: 2 \*') $true
  [void](Menu-Items 'ec-indent-menu-zh.png')
  Shot-Main 'ec-indent-label-zh.png'
  SendCmd $LANG_EN; Start-Sleep -Milliseconds 300
  # A reload reads .editorconfig again: Follow tail reloads the changed file.
  [void][Q]::SendMessageW($e, 0xB9, [IntPtr]0, [IntPtr]0)
  [IO.File]::WriteAllText((Join-Path $Dir '.editorconfig'), $EcText.Replace("indent_size = 2", "indent_size = 4"))
  SendCmd $FOLLOW_TAIL
  [IO.File]::AppendAllText($Py, "x = 1`r`n")
  Start-Sleep -Milliseconds 1800
  Check 'a reload reads .editorconfig again (Spaces: 4 *)' ((Status) -match 'Spaces: 4 \*') $true
  SendCmd $FOLLOW_TAIL
  [IO.File]::WriteAllText((Join-Path $Dir '.editorconfig'), $EcText)
  # The user's choice wins over .editorconfig.
  SendCmd $TABS
  Check 'a user choice wins: Tab: 8' ((Status) -match 'Tab: 8') $true
  Check 'no mark after the user choice' ((Status) -match '\*') $false
} finally { Stop-App }

# ---- 2. A new (empty) file: end_of_line and charset; insert_final_newline at save.
$New = Join-Path $Dir 'new\n.txt'
[IO.File]::WriteAllBytes($New, [byte[]]@())
Start-App $New
try {
  Check 'new file: the status shows Unix (LF) from .editorconfig' ((Status) -match 'Unix \(LF\)') $true
  Check 'new file: the status shows UTF-16 LE from .editorconfig' ((Status) -match 'UTF-16 LE') $true
  Type-Text $e 'a'
  SendCmd $SAVE
  $b = [IO.File]::ReadAllBytes($New)
  Check 'save: UTF-16 LE with BOM, and a final LF (insert_final_newline)' (($b | ForEach-Object { '{0:X2}' -f $_ }) -join ' ') 'FF FE 61 00 0A 00'
  Check 'save: the editor has the final line break too' (Text $e) "a`n"
} finally { Stop-App }

# ---- 3. Markdown: .editorconfig trim = true (the setting is off); a hard break stays.
$Md = Join-Path $Dir 'notes.md'
$MdText = "hard break  `r`nplain `r`n`ttabbed`t`r`n"
[IO.File]::WriteAllText($Md, $MdText)
Start-App $Md
try {
  SendCmd $SAVE
  Check '.md save: trailing spaces go, the two-space hard break stays' ([IO.File]::ReadAllText($Md)) "hard break  `r`nplain`r`n`ttabbed`r`n"
  Check '.md save: the editor shows the trimmed text' (Text $e) "hard break  `r`nplain`r`n`ttabbed`r`n"
  Check '.md save: the tab is not modified after the save' (Modified) 0
  SendCmd $UNDO
  Check '.md save: one undo step gives the text back' (Text $e) $MdText
} finally { Stop-App }

# ---- 4. Settings > Trim on save is on, but .editorconfig says false: no trim.
$Txt = Join-Path $Dir 'keep.txt'
[IO.File]::WriteAllText($Txt, "x  `r`ny`t`r`n")
Start-App $Txt
try {
  SendCmd $TRIM
  SendCmd $SAVE
  Check '.editorconfig trim = false wins over the setting' ([IO.File]::ReadAllText($Txt)) "x  `r`ny`t`r`n"
} finally { Stop-App }
Check 'fTrimOnSave 1 is saved in the test key' ((Get-ItemProperty $TestKey -ErrorAction SilentlyContinue).fTrimOnSave) 1

# ---- 5. The setting alone (no .editorconfig says anything): trim, caret kept, one undo.
$T = Join-Path $Plain 't.txt'
$TText = "a  `r`nbb `r`nc"
[IO.File]::WriteAllText($T, $TText)
Start-App $T
try {
  SetSel 8 8   # after "bb " on line 2
  SendCmd $SAVE
  Check 'trim on save: the file is trimmed' ([IO.File]::ReadAllText($T)) "a`r`nbb`r`nc"
  Check 'trim on save: the caret keeps line 2 and clamps to its end' (Sel $e) '5-5'
  Check 'trim on save: the status shows Ln 2, Col 3' ((Status) -match 'Ln 2, Col 3\b') $true
  SendCmd $UNDO
  Check 'trim on save: one undo step' (Text $e) $TText
  SendCmd $TRIM   # back off
} finally { Stop-App }

# ---- 6. Show whitespace: marks in the whitespace cells only.
$Ws = Join-Path $Plain 'ws.txt'
$WsText = "`tA`r`n    B`r`nab`tC"
[IO.File]::WriteAllText($Ws, $WsText)
# Cells: the tab (0..1), A (1..2), the first space of line 2 (index 4), B (index 8).
function Check-Marks($name, $ed, $want) {
  # The control measures its zoomed font at its next paint: paint before reading positions.
  [void][Z.EC]::InvalidateRect($ed, [IntPtr]::Zero, $false); [void][Z.EC]::UpdateWindow($ed); Start-Sleep -Milliseconds 150
  $tab0 = Pos $ed 0; $tab1 = Pos $ed 1; $a1 = Pos $ed 2; $s0 = Pos $ed 4; $s1 = Pos $ed 5; $b0 = Pos $ed 8; $b1 = Pos $ed 9
  $lh = $s0[1] - $tab0[1]
  SendCmd $SHOW_WS
  $on = EdShot $ed
  SendCmd $SHOW_WS
  $off = EdShot $ed
  $dTab = PixDiff $on $off $tab0[0] $tab0[1] $tab1[0] ($tab0[1] + $lh)
  $dSp = PixDiff $on $off $s0[0] $s0[1] $s1[0] ($s0[1] + $lh)
  $dA = PixDiff $on $off $tab1[0] $tab1[1] $a1[0] ($tab1[1] + $lh)
  $dB = PixDiff $on $off $b0[0] $b0[1] $b1[0] ($b0[1] + $lh)
  $on.Dispose(); $off.Dispose()
  if ($want) {
    Check "$name : an arrow in the tab cell ($($tab1[0] - $tab0[0]) px wide)" ($dTab -gt 0) $true
    Check "$name : a dot in the space cell" ($dSp -gt 0) $true
  } else {
    Check "$name : no mark" ($dTab + $dSp) 0
  }
  Check "$name : the glyphs A and B are untouched" ($dA + $dB) 0
}
Start-App $Ws
try {
  foreach ($n in 2, 4, 8) { SendCmd $TW[$n]; Check-Marks "dark, tab width $n" $e $true }
  SendCmd $TW[4]
  SendCmd $ZOOM_IN; SendCmd $ZOOM_IN
  Check-Marks 'dark, zoom 120%' $e $true
  SendCmd $ZOOM_RESET
  SendCmd $DARK
  Check-Marks 'light, tab width 4' $e $true
  SendCmd $DARK
  SendCmd $SPLIT_TABS; Start-Sleep -Milliseconds 400
  $eds = [Z.EC]::VisibleEdits($main)
  Check 'split view shows two editors' $eds.Count 2
  foreach ($k in 0..($eds.Count - 1)) { Check-Marks "split editor $k" $eds[$k] $true }
  SendCmd $SPLIT_OFF; Start-Sleep -Milliseconds 300
  $e = [Q]::VisibleEdit($main)
  SendCmd $SHOW_WS
  Check 'show whitespace changes no text' (Text $e) $WsText
  Check 'show whitespace does not mark the tab modified' (Modified) 0
  # Screenshots at tab width 4: dark and light, EN and zh-CN.
  foreach ($lang in 'en', 'zh') {
    if ($lang -eq 'zh') { SendCmd $LANG_ZH; Start-Sleep -Milliseconds 300 }
    Shot-Main "whitespace-tab4-dark-$lang.png"
    SendCmd $DARK; Start-Sleep -Milliseconds 300
    Shot-Main "whitespace-tab4-light-$lang.png"
    SendCmd $DARK; Start-Sleep -Milliseconds 300
  }
  SendCmd $LANG_EN
} finally { Stop-App }
Check 'fShowWhitespace 1 is saved in the test key' ((Get-ItemProperty $TestKey -ErrorAction SilentlyContinue).fShowWhitespace) 1

Remove-Item $Root -Recurse -ErrorAction SilentlyContinue
Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
if ($script:failed) { exit 1 }
