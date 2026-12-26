# Flexible multi-pane split view & editable Markdown live split, focus-free.
# Section 2b: each command and key for a text works in the live split as in a tab with no
# preview, and none of them changes a text behind the full-page preview. Its Cut and Paste run
# on another window station (station.ps1): the clipboard of the user stays.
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

# A message while the keys "held" are down in the key state of the app: no real key is pressed.
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Lk {
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, IntPtr pid);
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] keys);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetMenuState(IntPtr m, uint id, uint flags);
  public static void Send(IntPtr h, uint m, int w, int l, params int[] held) {
    uint me = GetCurrentThreadId(), app = GetWindowThreadProcessId(h, IntPtr.Zero);
    if (!AttachThreadInput(me, app, true)) throw new Exception("AttachThreadInput");
    try { var keys = new byte[256]; foreach (int k in held) keys[k] = 0x80; SetKeyboardState(keys); SendMessageW(h, m, (IntPtr)w, (IntPtr)l); }
    finally { SetKeyboardState(new byte[256]); AttachThreadInput(me, app, false); }
  }
}
'@
function Set-Sel($h, $s, $t = $s) { [void][Q]::SendMessageW($h, 0xB1, [IntPtr]$s, [IntPtr]$t) }
function Set-Text($h, $s) { Set-Sel $h 0 -1; [void][Q]::SendMessageW($h, 0xC2, [IntPtr]1, $s.Replace('\r', "$([char]13)").Replace('\n', "$([char]10)")) }
function State($h) { "$((Text $h).Replace("$([char]13)", '\r').Replace("$([char]10)", '\n').Replace("$([char]9)", '\t'))|$(Sel $h)" }
function Start-Live {
  $script:p = Start-Process $Exe -ArgumentList "$([char]34)$Md$([char]34)" -WindowStyle Hidden -PassThru
  $script:main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Quiet $main; Show-Ghost $main 1080 680
  Cmd $main $IDM_LANG_EN; Cmd $main $IDM_SPLIT_MARKDOWN
  $script:ed = [Q]::VisibleEdit($main)
}
# The Edit and View items for a text, in the menu now: "-" before a greyed one.
function Text-Items {
  $r = foreach ($k in 'e', 'v') {
    [void][Q]::PostMessageW($main, 0x112, [IntPtr]0xF100, [IntPtr][int][char]$k) # SC_KEYMENU
    for ($i = 0; $i -lt 60; $i++) { $pop = [Q]::Top($p.Id, '#32768', [NullString]::Value); if ($pop -ne [IntPtr]::Zero -and [Q]::IsWindowVisible($pop)) { break }; Start-Sleep -Milliseconds 50 }
    Start-Sleep -Milliseconds 200
    $m = [Q]::SendMessageW($pop, 0x1E1, [IntPtr]::Zero, [IntPtr]::Zero)
    foreach ($id in $(if ($k -eq 'e') { 16, 28, 17, 20, 21, 22, 23, 24, 25, 27, 29, 30 + 130..135 + 140..145 } else { , 96 })) { "$(if ([Lk]::GetMenuState($m, $id, 0) -band 3) { '-' })$id" }
    [void][Q]::PostMessageW($main, 0x100, [IntPtr]0x1B, [IntPtr]::Zero); [void][Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero)
    for ($i = 0; $i -lt 60; $i++) { $x = [Q]::Top($p.Id, '#32768', [NullString]::Value); if ($x -eq [IntPtr]::Zero -or -not [Q]::IsWindowVisible($x)) { break }; Start-Sleep -Milliseconds 50 }
    Start-Sleep -Milliseconds 100
  }
  $r -join ' '
}

$Dir = Join-Path $env:TEMP 'renotepad-split-view'
if ($env:RENOTEPAD_STATION) { $Dir += '-clip' }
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
  if ($env:RENOTEPAD_STATION) { # the clipboard part of section 2b, started by station.ps1
    Add-Type -AssemblyName System.Windows.Forms; [Windows.Forms.Clipboard]::Clear()
    Start-Live; Set-Text $ed 'one two three'
    Set-Sel $ed 4 8; Cmd $main 17
    Check 'live split: Cut takes the selection' "$(State $ed) $([Windows.Forms.Clipboard]::GetText())." 'one three|4-4 two .'
    Set-Sel $ed 0; Cmd $main 19
    Check 'live split: Paste puts it at the caret' (State $ed) 'two one three|4-4'
    Cmd $main $IDM_SPLIT_OFF; Cmd $main 54; Set-Sel $ed 0 3; Cmd $main 17; Cmd $main 19; Cmd $main 20
    Check 'full preview: Cut, Paste and Delete do nothing' "$(Text $ed) $([Windows.Forms.Clipboard]::GetText())." 'two one three two .'
    Stop-Process -Id $p.Id -Force; exit [int]$script:failed
  }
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

  # 2b. Commands and keys beside the live preview.
  Start-Live
  # name, text, selection, command, what is left
  $steps = @(
    @('Delete', 'one two', 0, 4, 20, 'two|0-0'),
    @('Duplicate', 'one\r\ntwo', 1, 1, 29, 'one\r\none\r\ntwo|6-6'),
    @('Format JSON', '{"a":1}', 0, 0, 30, '{\r\n  "a": 1\r\n}|0-0'),
    @('Remove empty lines', 'b\r\n\r\na', 0, 0, 130, 'b\r\na|*'),
    @('Remove blank lines', 'b\r\n  \r\na', 0, 0, 131, 'b\r\na|*'),
    @('Remove duplicate lines', 'b\r\nb\r\na', 0, 0, 132, 'b\r\na|*'),
    @('Sort lines up', 'b\r\nc\r\na', 0, 0, 133, 'a\r\nb\r\nc|*'),
    @('Sort lines down', 'b\r\nc\r\na', 0, 0, 134, 'c\r\nb\r\na|*'),
    @('Trim the ends of lines', 'b  \r\na ', 0, 0, 135, 'b\r\na|*'))
  foreach ($x in $steps) {
    Set-Text $ed $x[1]; Set-Sel $ed $x[2] $x[3]; Cmd $main $x[4]
    $got = State $ed; if ($x[5].EndsWith('*')) { $got = $got -replace '\d+-\d+$', '*' }
    Check "live split: $($x[0])" $got $x[5]
  }
  Set-Text $ed 'one'; Set-Sel $ed 3; foreach ($c in ' two'.ToCharArray()) { [Lk]::Send($ed, 0x102, [int]$c, 1) }
  Cmd $main 16; Check 'live split: Undo takes the typed word back' (Text $ed) 'one '
  Cmd $main 28; Check 'live split: Redo brings it back' (Text $ed) 'one two'
  [void][Q]::SendMessageW($ed, 0x304, [IntPtr]::Zero, [IntPtr]::Zero); Quiet $main # WM_UNDO, from the menu of the editor
  Check 'live split: Undo of the right-click menu' (Text $ed) 'one '
  Set-Text $ed 'x'; Set-Sel $ed 1; Cmd $main 27; Check 'live split: Time/Date' ((Text $ed) -match '^x\d+:\d\d') $true
  Set-Text $ed '# LIVE_DUP_7'; Set-Sel $ed 0; Cmd $main 29; Start-Sleep -Milliseconds 600
  Check 'live split: the preview shows what a command did' ([regex]::Matches((PreviewText ([Z.SplitHelp]::VisibleByClass($main, 'RICHEDIT50W')[0])), 'LIVE_DUP_7').Count) 2

  # Find, Replace, Go to and Outline.
  Set-Text $ed 'cat dog\r\ncat dog\r\n# Head'; Set-Sel $ed 0
  [void][Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]24, [IntPtr]::Zero); $dlg = [IntPtr]::Zero
  for ($i = 0; $i -lt 40 -and $dlg -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 50; $dlg = [Q]::Top($p.Id, '#32770', [NullString]::Value) }
  Check 'live split: Replace opens' ($dlg -ne [IntPtr]::Zero) $true
  if ($dlg -ne [IntPtr]::Zero) {
    foreach ($x in @(1152, 'dog'), @(1153, 'cow')) { $h = [Q]::GetDlgItem($dlg, $x[0]); [void][Q]::SendMessageW($h, 0x0C, [IntPtr]::Zero, $x[1]); [void][Q]::SendMessageW($dlg, $WM_COMMAND, [IntPtr]($x[0] -bor (5 -shl 16)), $h) } # CBN_EDITCHANGE
    $line = ''; for ($i = 0; $i -lt 40 -and $line -notmatch '\d'; $i++) { Start-Sleep -Milliseconds 100; $line = Title ([Q]::GetDlgItem($dlg, 1063)) }
    Check "live split: the dialog counts the matches ($line)" ($line -match '2') $true
    [void][Q]::SendMessageW([Q]::GetDlgItem($dlg, 1), 0xF5, [IntPtr]::Zero, [IntPtr]::Zero); Quiet $main
    Check 'live split: Find next in the dialog' (Sel $ed) '4-7'
    [void][Q]::SendMessageW([Q]::GetDlgItem($dlg, 1025), 0xF5, [IntPtr]::Zero, [IntPtr]::Zero); Quiet $main
    Check 'live split: Replace all' ((State $ed) -replace '\|.*') 'cat cow\r\ncat cow\r\n# Head'
    $h = [Q]::GetDlgItem($dlg, 1152); [void][Q]::SendMessageW($h, 0x0C, [IntPtr]::Zero, 'cat'); [void][Q]::SendMessageW($dlg, $WM_COMMAND, [IntPtr](1152 -bor (5 -shl 16)), $h)
    [void][Q]::PostMessageW($dlg, $WM_COMMAND, [IntPtr]2, [IntPtr]::Zero); Quiet $main
    Set-Sel $ed 0; Cmd $main 22; $a = Sel $ed; Cmd $main 22; $b = Sel $ed; Cmd $main 23
    Check 'live split: Find next and Find previous' "$a $b $(Sel $ed)" '0-3 9-12 0-3'
  }
  [void][Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]25, [IntPtr]::Zero); $go = [IntPtr]::Zero
  for ($i = 0; $i -lt 40 -and $go -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 50; $go = [Q]::Top($p.Id, 'RENotepadDialog', 'Go to line') }
  if ($go -ne [IntPtr]::Zero) { [void][Q]::SendMessageW([Q]::GetDlgItem($go, 258), 0x0C, [IntPtr]::Zero, '3'); Cmd $go 1; Quiet $main }
  Check 'live split: Go to line 3' (Sel $ed) '18-18'
  [void][Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]96, [IntPtr]::Zero); $o = [IntPtr]::Zero
  for ($i = 0; $i -lt 40 -and $o -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 50; $o = [Q]::Top($p.Id, 'RENotepadOutline', [NullString]::Value) }
  Check 'live split: Outline opens' ($o -ne [IntPtr]::Zero) $true
  if ($o -ne [IntPtr]::Zero) { [void][Q]::PostMessageW($o, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero); Quiet $main }

  # Bookmarks, on lines 2 and 4 of 5.
  $five = 'l1\r\nl2\r\nl3\r\nl4\r\nl5'
  Set-Text $ed $five
  Set-Sel $ed 4; [Lk]::Send($ed, 0x100, 0x71, 1, 0x11); Quiet $main # Ctrl+F2
  Set-Sel $ed 12; Cmd $main 140
  Set-Sel $ed 0; [Lk]::Send($ed, 0x100, 0x71, 1); Quiet $main; $a = Sel $ed # F2
  Cmd $main 141; $b = Sel $ed; Cmd $main 142
  Check 'live split: a bookmark by Ctrl+F2 and by the menu, F2, next and previous' "$a $b $(Sel $ed)" '4-4 12-12 4-4'
  Cmd $main 144; Check 'live split: Delete bookmarked lines' ((State $ed) -replace '\|.*') 'l1\r\nl3\r\nl5'
  Cmd $main 16; Cmd $main 145; Check 'live split: Undo, then Remove unbookmarked lines' ((State $ed) -replace '\|.*' -replace '(\\r\\n)+$') 'l2\r\nl4'
  Set-Text $ed $five; Cmd $main 143; Set-Sel $ed 4; Cmd $main 140; Cmd $main 143; Set-Sel $ed 0; Cmd $main 141
  Check 'live split: Clear bookmarks' (Sel $ed) '0-0'

  # The keys that the editor handles itself.
  Set-Text $ed 'one two\r\nthree four'; Set-Sel $ed 7; [Lk]::Send($ed, 0x100, 8, 1, 0x11); [Lk]::Send($ed, 0x102, 0x7F, 1, 0x11)
  Check 'live split: Ctrl+Backspace' (State $ed) 'one \r\nthree four|4-4'
  Set-Sel $ed 6; [Lk]::Send($ed, 0x100, 0x2E, 1, 0x11); Check 'live split: Ctrl+Delete' (State $ed) 'one \r\nfour|6-6'
  [Lk]::Send($ed, 0x104, 0x26, 0x20000001, 0x12); Check 'live split: Alt+Up' (State $ed) 'four\r\none |0-0'
  [Lk]::Send($ed, 0x104, 0x28, 0x20000001, 0x12); Check 'live split: Alt+Down' (State $ed) 'one \r\nfour|6-6'
  Set-Sel $ed 0 10; [Lk]::Send($ed, 0x102, 9, 1); Check 'live split: Tab indents the selected lines' ((State $ed) -replace '\|.*') '  one \r\n  four' # 2 spaces: from Format JSON above
  Cmd $main 94; Set-Text $ed 'abc'; Set-Sel $ed 0; [Lk]::Send($ed, 0x102, [int][char]'x', 1); Check 'live split: Vim x deletes a character' (Text $ed) 'bc'; Cmd $main 93

  # The menu: greyed as in a tab with no preview, and all of it behind the full-page preview.
  Set-Text $ed 'one two'; Set-Sel $ed 0 3; Cmd $main 140; Set-Sel $ed 0 3; $live = Text-Items
  $gut = [Z.SplitHelp]::VisibleByClass($main, 'RENotepadGutter')[0]
  $f = Join-Path $Dir 'gutter.png'; Snap $gut $f; $b = [Drawing.Bitmap]::new($f); $seen = @{}; for ($y = 0; $y -lt 40; $y++) { for ($x = 0; $x -lt $b.Width; $x++) { $seen[$b.GetPixel($x, $y).ToArgb()] = 1 } }; $b.Dispose()
  Check "live split: the line numbers and the bookmark show ($($seen.Count) colors)" ($seen.Count -gt 6) $true
  Snap $main (Join-Path $Shots 'split-md-live-bookmark.png')
  Cmd $main $IDM_SPLIT_OFF; Set-Sel $ed 0 3; $alone = Text-Items
  Check 'live split: the menu greys the same items as with no preview' $live $alone
  Check 'and those with something to do are not grey' (@($alone -split ' ' -match '^-').Count) 1 # Redo
  Cmd $main 54; $full = Text-Items
  Check 'full preview: each of them is grey' (@($full -split ' ' -notmatch '^-').Count) 0
  $t = Text $ed; foreach ($id in 16, 28, 20, 21, 22, 23, 24, 25, 27, 29, 30 + 130..135 + 140..145 + 96) { Cmd $main $id }
  Check 'full preview: no command changes the text or opens a box' "$((Text $ed) -ceq $t) $(@('#32770', 'RENotepadDialog', 'RENotepadOutline' | Where-Object { [Q]::Top($p.Id, $_, [NullString]::Value) -ne [IntPtr]::Zero }).Count)" 'True 0'
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 250
  & "$PSScriptRoot\station.ps1" $PSCommandPath -Exe (Resolve-Path $Exe).Path
  if ($LASTEXITCODE) { $script:failed = $true }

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
  Remove-Dir $Dir
}
if ($script:failed) { exit 1 }
