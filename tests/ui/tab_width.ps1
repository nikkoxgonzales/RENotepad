# Settings > Tab width (issue #123) and the status bar indent part, in the
# real exe, driven by window messages only (no keystrokes, no focus):
# - a tab draws at the chosen width (2, 4, 8): the x of the character after a
#   tab equals the x after that many spaces, in the editor, a word wrap editor
#   and both editors of a split view;
# - the status bar Col counts a tab to the next stop;
# - the caret (GetGUIThreadInfo) sits at the character's x;
# - the indent label ("Tab: 8", "Spaces: 4", zh-CN), its click menu, its hiding
#   in an image tab, and Convert indentation as one undo step;
# - iTabWidth is saved in the test key.
# Usage: pwsh tests/ui/tab_width.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
Add-Type -Name TW -Namespace Z -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string w);
[DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr m);
[StructLayout(LayoutKind.Sequential)] public struct GTI { public int cb, flags; public IntPtr active, focus, capture, menuOwner, moveSize, caret; public int l, t, r, b; }
[DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint tid, ref GTI g);
[DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
public static int[] Caret(IntPtr e) { uint p; var g = new GTI(); g.cb = Marshal.SizeOf(g); GetGUIThreadInfo(GetWindowThreadProcessId(e, out p), ref g); return new int[] { g.caret.ToInt32(), g.l, g.t }; }
public delegate bool P(IntPtr h, IntPtr l);
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, P cb, IntPtr l);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
public static IntPtr[] VisibleEdits(IntPtr main) {
  var list = new System.Collections.Generic.List<IntPtr>();
  EnumChildWindows(main, (h, l) => { var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64);
    if (c.ToString() == "Edit" && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0) list.Add(h); return true; }, IntPtr.Zero);
  return list.ToArray();
}
'@
$script:failed = $false
$Dir = Join-Path $env:TEMP 'renotepad-tabwidth'
New-Item -ItemType Directory -Force $Dir | Out-Null
$File = Join-Path $Dir 'tabs.txt'
# Line 1: a tab, line 2: 4 spaces, line 3: 8 spaces, line 4: text, a tab, text.
# Lines 5 and 6 start with a tab: the file indents with tabs (3 lines to 2).
$Orig = "`tA`r`n    B`r`n        C`r`nab`tD`r`n`tE`r`n`tF"
[IO.File]::WriteAllText($File, $Orig)
$iA = 1; $iB = 8; $iC = 19; $iD = 25   # offsets of A, B, C, D
$i2 = 6                                  # the third character of line 2: after 2 spaces
$WM_STATUS_PART = 0x8000 + 60
$UNDO = 16; $WRAP = 32; $SPLIT_TABS = 81; $SPLIT_OFF = 82
$TW = @{ 2 = 158; 4 = 159; 8 = 160 }; $SPACES = 161; $TABS = 162; $TO_SPACES = 163; $TO_TABS = 164
$LANG_EN = 78; $LANG_ZH = 79

function X($ed, $i) { [int]([Q]::SendMessageW($ed, 0xD6, [IntPtr]$i, [IntPtr]::Zero).ToInt64() -band 0xFFFF) } # EM_POSFROMCHAR
function Status { $sb = New-Object Text.StringBuilder 1024; [void][Q]::SendMessageW($st, 0x0D, [IntPtr]1024, $sb); $sb.ToString() }
function SetSel($s, $t) { [void][Q]::SendMessageW($e, 0xB1, [IntPtr]$s, [IntPtr]$t); Start-Sleep -Milliseconds 350 }
function Modified { [int][Q]::SendMessageW($e, 0xB8, [IntPtr]::Zero, [IntPtr]::Zero) }
function SendCmd($id) { [void][Q]::SendMessageW($main, $WM_COMMAND, [IntPtr]$id, [IntPtr]::Zero); Start-Sleep -Milliseconds 250 }
# The tab draws $n columns wide: A (after a tab) lines up with the character after $n spaces.
function Check-Width($name, $ed, $n) {
  $after = @{ 2 = $i2; 4 = $iB; 8 = $iC }[$n]
  Check "$name : the character after a tab is at the x of $n spaces" (X $ed $iA) (X $ed $after)
  # "ab<TAB>D": the tab goes from column 2 to the next stop.
  $stop = [Math]::Max($n, 4); $want = @{ 2 = $iB; 4 = $iB; 8 = $iC }[$n]
  Check "$name : a tab after text reaches the next stop ($stop)" (X $ed $iD) (X $ed $want)
}

$p = Start-Process $Exe -ArgumentList "`"$File`"" -WindowStyle Hidden -PassThru
try {
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 400
  Show-Ghost $main
  $e = [Q]::VisibleEdit($main)
  $st = [Z.TW]::FindWindowExW($main, [IntPtr]::Zero, 'RENotepadStatus', [NullString]::Value)
  Check 'the file opened' (Text $e) $Orig

  # Default: 8, as classic Notepad. The file is indented with a tab.
  Check-Width 'default' $e 8
  SetSel 2 2
  Check 'Col counts the tab to column 9 (8 wide)' ((Status) -match 'Ln 1, Col 10') $true
  Check 'the indent label says Tab: 8' ((Status) -match 'Tab: 8') $true

  foreach ($n in 4, 2, 8, 4) {
    SendCmd $TW[$n]
    Check-Width "width $n" $e $n
    SetSel 2 2
    Check "width $n : Col after the tab and A is $($n + 2)" ((Status) -match "Ln 1, Col $($n + 2)\b") $true
    SetSel ($iD) ($iD)
    Check "width $n : Col after 'ab<TAB>' is $([Math]::Max($n, 4) + 1)" ((Status) -match "Ln 4, Col $([Math]::Max($n, 4) + 1)\b") $true
    Check "width $n : the label follows" ((Status) -match "Tab: $n") $true
    # The caret of the control sits where the character is drawn.
    SetSel $iA $iA
    $c = [Z.TW]::Caret($e)
    if ($c[0] -eq $e.ToInt32()) { Check "width $n : the caret x is the x of A" $c[1] (X $e $iA) } else { "SKIP width $n : the editor has no caret (no focus)" }
  }

  # A new editor (word wrap makes one) keeps the width.
  SendCmd $WRAP; Start-Sleep -Milliseconds 300
  $e = [Q]::VisibleEdit($main)
  Check-Width 'word wrap editor, width 4' $e 4
  SendCmd $WRAP; Start-Sleep -Milliseconds 300
  $e = [Q]::VisibleEdit($main)

  # Split view of one tab: both editors draw the tab 4 wide, and a change reaches both.
  SendCmd $SPLIT_TABS; Start-Sleep -Milliseconds 400
  $eds = [Z.TW]::VisibleEdits($main)
  Check 'split view shows two editors' $eds.Count 2
  foreach ($k in 0..($eds.Count - 1)) { Check-Width "split editor $k, width 4" $eds[$k] 4 }
  SendCmd $TW[2]
  foreach ($k in 0..($eds.Count - 1)) { Check-Width "split editor $k, width 2" $eds[$k] 2 }
  SendCmd $TW[4]
  SendCmd $SPLIT_OFF; Start-Sleep -Milliseconds 300
  $e = [Q]::VisibleEdit($main)

  # The label takes a click: the indent menu (2 modes, 3 widths, 2 converts, 2 separators).
  $x = [Q]::SendMessageW($st, $WM_STATUS_PART, [IntPtr]7, [IntPtr]::Zero).ToInt64()
  Check 'the indent part takes a click' ($x -gt 0) $true
  [void][Q]::PostMessageW($st, 0x202, [IntPtr]::Zero, [IntPtr](($x -band 0xFFFF) -bor (8 -shl 16))) # WM_LBUTTONUP
  Start-Sleep -Milliseconds 600
  $pop = [Q]::Top($p.Id, '#32768', [NullString]::Value)
  $items = if ($pop -ne [IntPtr]::Zero) { [Z.TW]::GetMenuItemCount([Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero)) } else { 'none' }
  Check 'a click opens the indent menu (9 items)' $items 9
  [void][Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CANCELMODE closes it
  Start-Sleep -Milliseconds 400

  # Convert indentation to spaces at width 4: leading whitespace only, one undo step.
  SendCmd $TO_SPACES
  Check 'convert to spaces: leading tabs become 4 spaces, the inner tab stays' (Text $e) "    A`r`n    B`r`n        C`r`nab`tD`r`n    E`r`n    F"
  Check 'convert marks the tab modified' (Modified) 1
  Check 'the label says Spaces: 4' ((Status) -match 'Spaces: 4') $true
  SendCmd $UNDO
  Check 'one undo gives the file back' (Text $e) $Orig
  SendCmd $TO_TABS
  Check 'convert to tabs: 4 spaces become a tab' (Text $e) "`tA`r`n`tB`r`n`t`tC`r`nab`tD`r`n`tE`r`n`tF"
  Check 'the label says Tab: 4' ((Status) -match 'Tab: 4') $true
  SendCmd $UNDO
  Check 'undo again gives the file back' (Text $e) $Orig
  # Indent using spaces: the Tab key on lines types 4 spaces.
  SendCmd $SPACES
  Check 'Indent using spaces: the label says Spaces: 4' ((Status) -match 'Spaces: 4') $true
  [void][Q]::SendMessageW($e, 0xB1, [IntPtr]0, [IntPtr]10); [void][Q]::SendMessageW($e, 0x102, [IntPtr]9, [IntPtr]1) # select lines 1-2, WM_CHAR Tab
  Check 'Tab on two lines indents each by 4 spaces' (Text $e).StartsWith("    `tA`r`n        B") $true
  SendCmd $UNDO
  SendCmd $TABS
  Check 'Indent using tabs: the label says Tab: 4' ((Status) -match 'Tab: 4') $true

  # zh-CN label.
  SendCmd $LANG_ZH; Start-Sleep -Milliseconds 300
  Check 'zh-CN label' ((Status) -match '制表符: 4') $true
  SendCmd $SPACES
  Check 'zh-CN spaces label' ((Status) -match '空格: 4') $true
  SendCmd $TABS
  SendCmd $LANG_EN; Start-Sleep -Milliseconds 300
} finally {
  if ($e -and $e -ne [IntPtr]::Zero) { [void][Q]::SendMessageW($e, 0xB9, [IntPtr]0, [IntPtr]0) }
  if ($p -and -not $p.HasExited) {
    [void][Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $p.WaitForExit(5000)) { Stop-Process -Id $p.Id -Force }
  }
}
$saved = (Get-ItemProperty $TestKey -ErrorAction SilentlyContinue).iTabWidth
Check 'iTabWidth 4 is saved in the test key' $saved 4

# An image tab hides the label (a second start, with a picture).
$Png = Join-Path $Dir 'pic.png'
$bmp = New-Object Drawing.Bitmap 40, 30; $bmp.Save($Png); $bmp.Dispose()
$p = Start-Process $Exe -ArgumentList "`"$Png`"" -WindowStyle Hidden -PassThru
try {
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 800
  $st = [Z.TW]::FindWindowExW($main, [IntPtr]::Zero, 'RENotepadStatus', [NullString]::Value)
  Check 'an image tab shows no indent label' ((Status) -match 'Tab: |Spaces: ') $false
  Check 'the image tab has no indent click' ([Q]::SendMessageW($st, $WM_STATUS_PART, [IntPtr]7, [IntPtr]::Zero).ToInt64()) -1
} finally {
  if ($p -and -not $p.HasExited) {
    [void][Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $p.WaitForExit(5000)) { Stop-Process -Id $p.Id -Force }
  }
}
Remove-Item $Dir -Recurse -ErrorAction SilentlyContinue
Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
if ($script:failed) { exit 1 }
