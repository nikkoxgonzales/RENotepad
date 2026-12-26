# View > Right-to-left text.
# - The keys, the undo of the context menu, the wheel, the zoom and the bookmarks of the
#   editor work with it on: in one editor, in both panes of a split and in the preview.
#   These checks fail on the first version of the setting (6b6bade).
# - The line numbers are at the right edge, also after a zoom, and no pane covers another.
# - The gray auto-complete text is off, so Tab and Right type nothing that nobody sees.
# - The switch turns all tabs at once and keeps text, selection, caret end, scroll place,
#   undo, bookmarks, the unsaved mark, the line ending and the font. It holds after a restart.
# - The popup menus of the Arabic interface have the right-to-left reading order (U+202B and
#   U+202C around the name). The access keys, the shortcuts, Command search, the names of
#   files and the menus of other languages stay as they are.
# Ctrl, Shift and Alt go into the app through its key state, so no real key is pressed.
# -ShotDir gets the pictures. Usage: pwsh tests/ui/rtl.ps1 [-Exe target\release\RENotepad.exe] [-ShotDir dir]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$ShotDir = 'none')
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe -ShotDir $ShotDir; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class Rk {
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, IntPtr pid);
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] keys);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern int GetMenuItemCount(IntPtr m);
  [DllImport("user32.dll")] public static extern IntPtr GetSubMenu(IntPtr m, int pos);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetMenuStringW(IntPtr m, uint id, StringBuilder s, int max, uint flags);
  [DllImport("user32.dll")] static extern uint GetMenuState(IntPtr m, uint id, uint flags);
  // A message while the keys "held" are down in the key state of the app.
  public static void Send(IntPtr h, uint m, int w, int l, params int[] held) {
    uint me = GetCurrentThreadId(), app = GetWindowThreadProcessId(h, IntPtr.Zero);
    if (!AttachThreadInput(me, app, true)) throw new Exception("AttachThreadInput");
    try { var keys = new byte[256]; foreach (int k in held) keys[k] = 0x80; SetKeyboardState(keys); SendMessageW(h, m, (IntPtr)w, (IntPtr)l); }
    finally { SetKeyboardState(new byte[256]); AttachThreadInput(me, app, false); }
  }
  // Each item of a menu: "+" checked, "-" greyed, and its text.
  public static string[] Items(IntPtr m) {
    var r = new string[Math.Max(0, GetMenuItemCount(m))];
    for (int i = 0; i < r.Length; i++) { var s = new StringBuilder(200); GetMenuStringW(m, (uint)i, s, 200, 0x400); uint f = GetMenuState(m, (uint)i, 0x400); r[i] = ((f & 8) != 0 ? "+" : "") + ((f & 3) != 0 ? "-" : "") + s; }
    return r;
  }
}
'@
$RTL = 182; $CTRL = 0x11; $SHIFT = 0x10; $ALT = 0x12
$ar = -join [char[]](0x0645, 0x0631, 0x062D, 0x0628, 0x0627) # an Arabic word
function Show($s) { $s.Replace("$([char]13)", '\r').Replace("$([char]10)", '\n').Replace("$([char]9)", '\t') }
function State($h) { "$(Show (Text $h))|$(Sel $h)" }
function Set-Sel($h, $s, $t = $s) { [void](Msg $h 0xB1 $s $t) }
function Set-Text($h, $s) { Set-Sel $h 0 -1; [void][Q]::SendMessageW($h, 0xC2, [IntPtr]1, $s) }
function Ctrl-Back($h) { [Rk]::Send($h, 0x100, 8, 1, $CTRL); [Rk]::Send($h, 0x102, 0x7F, 1, $CTRL) }
function Ctrl-Del($h) { [Rk]::Send($h, 0x100, 0x2E, 1, $CTRL) }
function Alt-Key($h, $vk) { [Rk]::Send($h, 0x104, $vk, 0x20000001, $ALT) }
function Chars($h, $s) { foreach ($c in $s.ToCharArray()) { [Rk]::Send($h, 0x102, [int]$c, 1) } }
function Is-Rtl($h) { $x = [Q]::GetWindowLongPtrW($h, -20).ToInt64(); $s = [Q]::GetWindowLongPtrW($h, -16).ToInt64(); ($x -band 0x2000) -ne 0 -and ($s -band 2) -ne 0 } # WS_EX_RTLREADING, ES_RIGHT
function Client { $c = New-Object int[] 4; [void][Q]::GetClientRect($main, $c); $c }
# "right edge": the numbers end where the area of the editor ends, and the editor ends where they start.
function Numbers($e, $edge) { $g = [W]::Rect($main, (Kids 'RENotepadGutter')[0]); $r = [W]::Rect($main, $e); if ($g[2] -eq $edge -and $r[2] -eq $g[0] -and $g[2] -gt $g[0]) { 'right edge' } else { "numbers $g editor $r edge $edge" } }
function Number-Width { $g = [W]::Rect($main, (Kids 'RENotepadGutter')[0]); $g[2] - $g[0] }
function Hint { $r = Msg $main (0x8000 + 76) 0; if ($r) { [void][Lib.Atoms]::GlobalDeleteAtom([uint16]$r); 'gray text' } else { 'none' } }
function Caret($h) { Msg $h 0x1512 } # EM_GETCARETINDEX
function Shot($name) { if ($ShotDir -ne 'none') { $f = Join-Path $ShotDir "$name.png"; Snap $main $f; Crop-ToFrame $main $f } }
# Opens a menu of the menu bar: 10 File, 11 Edit, 12 View, 3 settings.
function Open-Menu($button) {
  $at = Button-At $main $button; [void][Q]::PostMessageW($main, 0x201, [IntPtr]1, $at)
  Wait-For { $script:pop = [Q]::Top($p.Id, '#32768', [NullString]::Value); $pop -ne [IntPtr]::Zero -and [Q]::IsWindowVisible($pop) } 3; Start-Sleep -Milliseconds 250
  [void][Q]::PostMessageW($main, 0x202, [IntPtr]::Zero, $at)
  $script:menu = [Q]::SendMessageW($pop, 0x1E1, [IntPtr]::Zero, [IntPtr]::Zero)
}
function View-Menu { Open-Menu 12; [Rk]::Items($menu) }
# The items of a menu and of its submenus, but not of Recent files (its item is 7).
function All-Items($m, $skip) { $t = [Rk]::Items($m); $t | Where-Object { $_ }; for ($i = 0; $i -lt $t.Count; $i++) { $x = [Rk]::GetSubMenu($m, $i); if ($x -ne [IntPtr]::Zero -and $i -ne $skip) { All-Items $x -1 } } }
# The window with its open menu, at the place of the screen.
function Shot-Menu($name) {
  if ($ShotDir -eq 'none') { return }
  $f = Join-Path $ShotDir "$name.png"; $m = Join-Path $Dir 'menu.png'; Snap $main $f; Snap $pop $m
  $a = New-Object int[] 4; $b = New-Object int[] 4; [void][Q]::GetWindowRect($main, $a); [void][Q]::GetWindowRect($pop, $b)
  $one = [Drawing.Bitmap]::new($f); $two = [Drawing.Bitmap]::new($m); $all = [Drawing.Bitmap]::new($one.Width, [Math]::Max($one.Height, $b[3] - $a[1])); $g = [Drawing.Graphics]::FromImage($all)
  $g.DrawImage($one, 0, 0, $one.Width, $one.Height); $g.DrawImage($two, $b[0] - $a[0], $b[1] - $a[1], $two.Width, $two.Height); $g.Dispose(); $one.Dispose(); $two.Dispose(); $all.Save($f); $all.Dispose()
}
function Close-Menu { [void][Q]::PostMessageW($main, 0x100, [IntPtr]0x1B, [IntPtr]::Zero); [void][Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero); Wait-For { $x = [Q]::Top($p.Id, '#32768', [NullString]::Value); $x -eq [IntPtr]::Zero -or -not [Q]::IsWindowVisible($x) } 3; Start-Sleep -Milliseconds 100 }
function Fresh { Remove-Item $TestKey, $SessionRoot -Recurse -Force -ErrorAction SilentlyContinue; Set-Setting iLanguage 1; Set-Setting fFolderPane 0 }
# The keys that the editor handles itself. $undo: how a step goes back.
function Check-Keys($n, $h) {
  Set-Text $h "one two$([char]13)$([char]10)$ar low"; Set-Sel $h 7; Ctrl-Back $h
  Check "$($n): Ctrl+Backspace takes the word" (State $h) "one \r\n$ar low|4-4"
  Set-Sel $h 6; Ctrl-Del $h
  Check "$($n): Ctrl+Delete takes the Arabic word" (State $h) 'one \r\nlow|6-6'
  Set-Sel $h 7; Alt-Key $h 0x26
  Check "$($n): Alt+Up moves the line" (State $h) 'low\r\none |1-1'
  Alt-Key $h 0x28
  Check "$($n): Alt+Down moves it back" (State $h) 'one \r\nlow|7-7'
  Set-Sel $h 0 9; [Rk]::Send($h, 0x102, 9, 1)
  Check "$($n): Tab indents the selected lines" (Show (Text $h)) '\tone \r\n\tlow'
  Set-Sel $h 0 11; [Rk]::Send($h, 0x102, 9, 1, $SHIFT)
  Check "$($n): Shift+Tab takes the indent away" (Show (Text $h)) 'one \r\nlow'
}

try {
  if ($ShotDir -ne 'none') { $ShotDir = (New-Item -ItemType Directory -Force $ShotDir).FullName }
  $long = ((1..300 | ForEach-Object { "$ar line $_" }) -join "$([char]13)$([char]10)")

  # The setting on from the start.
  Fresh; Set-Setting fRtl 1; Set-Setting fLineNumbers 1
  Start-App (File 'keys.txt' 'text'); $e = Editor
  Check 'the text runs from the right' (Is-Rtl $e) $true
  Check-Keys 'one editor' $e
  $mixed = "$ar one, $ar$([char]13)$([char]10)two 12 $ar x"
  # What is left after each press, until the text is empty.
  function Words($h, $back) { Set-Text $h $mixed; $r = for ($i = 0; $i -lt 20 -and (Text $h); $i++) { if ($back) { Set-Sel $h (Text $h).Length; Ctrl-Back $h } else { Set-Sel $h 0; Ctrl-Del $h }; $t = Text $h; if ($back -and $mixed.StartsWith($t) -or -not $back -and $mixed.EndsWith($t)) { $t.Length } else { 'wrong' } }; $r -join ' ' }
  $back = Words $e $true; $del = Words $e $false; Cmd $main $RTL; $e = Editor
  Check "Ctrl+Backspace takes the words of mixed text as with the switch off" $back (Words $e $true)
  Check 'and Ctrl+Delete' $del (Words $e $false)
  Check 'down to an empty text' "$($back[-1])$($del[-1]) $(($back -split ' ').Count -lt 12)" '00 True'
  Cmd $main $RTL; $e = Editor; if (-not (Is-Rtl $e)) { Cmd $main $RTL; $e = Editor }
  Set-Text $e 'abc'; Set-Sel $e 3; Chars $e "$ar"
  Check 'typed text goes in' (Text $e) "abc$ar"
  [void](Msg $e 0x304); Quiet $main # WM_UNDO: Undo of the context menu
  Check 'Undo of the context menu is the undo of the app' (Text $e) 'abc'
  Cmd $main 28; Check 'and Redo brings the text back' (Text $e) "abc$ar"
  Set-Text $e "l1$([char]13)$([char]10)l2$([char]13)$([char]10)l3"; Set-Sel $e 4
  [Rk]::Send($e, 0x100, 0x71, 1, $CTRL); Quiet $main; Set-Sel $e 0; [Rk]::Send($e, 0x100, 0x71, 1); Quiet $main
  Check 'Ctrl+F2 sets a bookmark and F2 goes to it' (Sel $e) '4-4'
  Cmd $main 94; Set-Sel $e 0; Chars $e 'x'
  Check 'Vim: x deletes a character' (Show (Text $e)) '1\r\nl2\r\nl3'
  Chars $e 'dd'; Check 'Vim: dd deletes the line' (Show (Text $e)) 'l2\r\nl3'
  Cmd $main 95; Set-Sel $e 0; Chars $e 'xd'
  Check 'Helix: xd deletes the line' (Show (Text $e)) 'l3'
  Cmd $main 93

  # The gray text: nothing shows, so no key may take one.
  Set-Text $e 'x'; Wait-For { (Msg $main (0x8000 + 76) 2) -eq 1 }
  Set-Text $e 'Please send me the '; Set-Sel $e 19; Chars $e 'inform'; Start-Sleep -Milliseconds 500
  Check 'no gray text' (Hint) 'none'
  [Rk]::Send($e, 0x100, 0x27, 1); Check 'Right types nothing' (Text $e) 'Please send me the inform'
  Set-Sel $e 25; [Rk]::Send($e, 0x102, 9, 1); Check 'Tab types only a tab' (Show (Text $e)) 'Please send me the inform\t'

  # The wheel, the zoom and the line numbers.
  Set-Text $e $long; Set-Sel $e 0; [void](Msg $e 0xB7); Quiet $main
  Check 'the line numbers' (Numbers $e (Client)[2]) 'right edge'
  Wheel $e -30 4; $lines = [W]::WheelLines(); Check 'four small wheel steps make one notch' (Settled { Top-Line $e }) $lines
  $h0 = Line-Height $e; $w0 = Number-Width; Shot 'rtl-line-numbers-dark'
  Wheel $e 120 3 8; Start-Sleep -Milliseconds 300
  Check 'Ctrl+wheel: the status bar has the zoom' ([int](Zoom) -gt 100) $true
  Check 'Ctrl+wheel: the line numbers grow with the text' "$((Line-Height $e) -gt $h0) $((Number-Width) -gt $w0)" 'True True'
  Check 'and stay at' (Numbers $e (Client)[2]) 'right edge'
  Cmd $main 42; Check 'the zoom goes back' "$(Zoom) $(Line-Height $e) $(Number-Width)" "100 $h0 $w0"
  Cmd $main 32; $e = Editor; Check 'with word wrap the text still runs from the right' "$(Is-Rtl $e) $(Numbers $e (Client)[2])" 'True right edge'; Cmd $main 32; $e = Editor
  # A short text has no scrollbar beside it (the folder pane is off).
  Set-Text $e 'short'; Quiet $main; Check 'an unneeded scrollbar is past the edge of the window' (([W]::Rect($main, $e))[0] -lt 0) $true
  Stop-App -Kill

  # One file in two panes.
  Fresh; Set-Setting fRtl 1; Set-Setting fLineNumbers 1
  Start-App (File 'split.txt' $long) 1200 700; $e = Editor; Cmd $main 81; $two = Editors
  Check 'one file in two panes, both from the right' "$($two.Count) $(($two | ForEach-Object { Is-Rtl $_ }) -join ',')" '2 True,True'
  if ($two.Count -eq 2) {
    $clone = $two | Where-Object { $_ -ne $e } | Select-Object -First 1
    Check 'no pane covers another' (Overlap @(($two + (Kids 'RENotepadGutter')) | ForEach-Object { , [W]::Rect($main, $_) })) 'none'
    $edge = ([W]::Rect($main, (Kids 'RENotepadGutter')[0]))[2]
    Check 'the line numbers of the first pane' "$(Numbers $e $edge) $($edge -lt ([W]::Rect($main, $clone))[0])" 'right edge True'
    Shot 'rtl-split-view-dark'
    Wheel $clone -30 4; Check 'four small wheel steps in the second pane' "$(Settled { Top-Line $clone }) $(Top-Line $e)" "$lines 0"
    Wheel $clone 120 3 8; Start-Sleep -Milliseconds 300
    Check 'Ctrl+wheel in the second pane changes both' "$((Line-Height $e) -gt $h0) $((Line-Height $e) -eq (Line-Height $clone))" 'True True'
    Check-Keys 'first pane' $e
    Check-Keys 'second pane' $clone
    Check 'both panes have the same text' ((Text $e) -ceq (Text $clone)) $true
    Set-Sel $clone 2; [void](Msg $clone 0x304); Quiet $main
    Check 'undo from the second pane, in both' "$(Show (Text $e)) $((Text $e) -ceq (Text $clone))" '\tone \r\n\tlow True'
  }
  Stop-App -Kill

  # Two files in columns, and the preview.
  Fresh; Set-Setting fRtl 1
  Start-App @((File 'left.txt' $long), (File 'right.txt' $long)) 1200 700; Cmd $main 83
  $a = [IntPtr](Tab 4 0); $b = [IntPtr](Tab 4 1)
  Check 'two files in columns, both from the right' "$((Editors).Count) $(Is-Rtl $a) $(Is-Rtl $b) $(Overlap @((Editors) | ForEach-Object { , [W]::Rect($main, $_) }))" '2 True True none'
  Check-Keys 'active column' (Editor)
  $h1 = Line-Height $a; Wheel $a 120 3 8; Start-Sleep -Milliseconds 300
  foreach ($m in 0x201, 0x202) { [void][Q]::PostMessageW($a, $m, [IntPtr][int]($m -eq 0x201), [IntPtr]0x100040) }; Start-Sleep -Milliseconds 300
  Check 'Ctrl+wheel over the other column: its zoom shows when it gets active' "$(Tab 0) $((Line-Height $a) -gt $h1) $([int](Zoom) -gt 100)" '0 True True'
  Stop-App -Kill
  Fresh; Set-Setting fRtl 1
  Start-App (File 'page.md' ("# Page$([char]10)$([char]10)$ar text$([char]10)$([char]10)" * 80)) 1200 700; Cmd $main 54; $v = (Kids 'RICHEDIT50W')[0]
  Check 'the preview shows' ([bool]$v) $true
  Wheel $v 120 2 8; Start-Sleep -Milliseconds 300; Check 'Ctrl+wheel in the preview: the status bar has the zoom' ([int](Zoom) -gt 100) $true
  Cmd $main 42; Key $v 0x1B; Check 'Esc goes back to the text' (Kids 'RICHEDIT50W').Count 0
  Cmd $main 80; $e = Editor; Check 'the live split: the text from the right beside its preview' "$(Is-Rtl $e) $((Kids 'RICHEDIT50W').Count)" 'True 1'
  Set-Text $e 'abc'; Set-Sel $e 3; Chars $e $ar # the word keys are off beside a live preview, also from the left
  Check 'the live split: typed text goes in' (Text $e) "abc$ar"
  Stop-App -Kill

  # The switch.
  Fresh; Set-Setting fAutosave 1; Set-Setting lfFaceName 'Courier New'; Set-Setting fLineNumbers 1; Set-Setting fSyntaxColors 1
  $lf = (1..300 | ForEach-Object { "$ar line $_" }) -join "$([char]10)"; $ini = File 'a.ini' $lf
  Start-App @($ini, (File 'b.txt' $long), (File 'c.txt' 'one line')) 1000 700
  $m = View-Menu; $at = [array]::IndexOf($m, 'Ri&ght-to-left text')
  Check 'the item is in the View menu after Word wrap' "$($at -gt 0) $($m[$at - 1])" 'True &Word wrap'; Close-Menu
  # The gray text shows with the switch off, as the same keys showed none above.
  $c = [IntPtr](Tab 4 2); Set-Text $c 'x'; Wait-For { (Msg $main (0x8000 + 76) 2) -eq 1 }
  Set-Text $c 'Please send me the '; Set-Sel $c 19; Chars $c 'inform'; Wait-For { $script:hint = Hint; $hint -ne 'none' } 3
  Check 'off: the gray text shows' $hint 'gray text'
  Cmd $main 121; $eol = Msg $c 0x150D # Unix (LF) in a text with no line break
  Cmd $main 13; Cmd $main 12; Wait-For { (Tab 0) -eq 0 } 1 # a place in each of the other tabs
  foreach ($i in 1, 0) { while ((Tab 0) -ne $i) { Cmd $main 12 }; $e = Editor; Set-Sel $e (Msg $e 0xBB (100 + $i)) (Msg $e 0xBB (90 + $i)); [void](Msg $e 0xB6 0 (95 + $i - (Top-Line $e))); Quiet $main }
  $e = Editor; Set-Sel $e (Msg $e 0xBB 96); Cmd $main 140 # a bookmark
  Set-Sel $e (Msg $e 0xBB 98); Chars $e 'Q'; $script:dirty = Text $e; Set-Sel $e (Msg $e 0xBB 98) (Msg $e 0xBB 96); [void](Msg $e 0xB6 0 (95 - (Top-Line $e))); Quiet $main
  function Tabs { (0..2 | ForEach-Object { $t = [IntPtr](Tab 4 $_); "$((Text $t).Length)/$((Text $t).GetHashCode()) sel $(Sel $t) caret $(Caret $t) top $(if ($_ -lt 2) { Top-Line $t }) eol $(Msg $t 0x150D) changed $(Msg $t 0xB8) height $(Line-Height $e)" }) -join "; " }
  function Tops { $r = foreach ($i in 1, 0) { while ((Tab 0) -ne $i) { Cmd $main 12 }; Top-Line (Editor) }; $r -join ',' }
  $was = Tabs; $tops = Tops; $title = Title $main
  Check 'the two tabs are scrolled' $tops '96,95'
  Cmd $main $RTL
  Check 'on: all three tabs run from the right' ((0..2 | ForEach-Object { Is-Rtl ([IntPtr](Tab 4 $_)) }) -join ',') 'True,True,True'
  $e = Editor; Check 'on: the scroll place of each tab' (Tops) $tops
  Check 'on: text, selection, caret end, line ending and unsaved mark of each tab, and the line height' (Tabs) $was
  Check 'on: the title still has the unsaved mark' (Title $main) $title
  Check 'on: no gray text' (Hint) 'none'
  Check 'on: the line numbers' (Numbers (Editor) (Client)[2]) 'right edge'
  $m = View-Menu
  Check 'on: checked, and what cannot show is greyed' (($m -match 'Ri&ght|S&yntax|w&hitespace|a&rrows|uto-comp' | ForEach-Object { ($_ -replace '[^+-].*') }) -join ' ') '+ +- - +- +-'
  Close-Menu
  $e = Editor; Set-Sel $e 0; Cmd $main 141; Check 'on: the bookmark is still there' (Msg $e 0xC9 ([int]((Sel $e) -split '-')[0])) 96
  Cmd $main 16; Check 'on: undo takes the letter from before the switch away' (Text $e) $lf
  Cmd $main 28; Check 'on: and redo brings it back' (Text $e) $dirty
  Cmd $main $RTL; $e = Editor
  Check 'off: all three tabs run from the left' ((0..2 | ForEach-Object { Is-Rtl ([IntPtr](Tab 4 $_)) }) -join ',') 'False,False,False'
  Check 'off: the texts are the same' ((0..2 | ForEach-Object { (Text ([IntPtr](Tab 4 $_))).Length }) -join ',') (([regex]::Matches($was, '(\d+)/') | ForEach-Object { $_.Groups[1].Value }) -join ',')
  Cmd $main 16; Check 'off: undo still works' (Text $e) $lf
  Start-Sleep -Milliseconds 1500; Check 'the font that the user chose stays' (Setting 'lfFaceName') 'Courier New'
  Cmd $main 81; $two = Editors; $clone = $two | Where-Object { $_ -ne $e } | Select-Object -First 1
  Set-Sel $clone (Msg $clone 0xBB 60) (Msg $clone 0xBB 50); [void](Msg $clone 0xB6 0 (48 - (Top-Line $clone))); $s = "$(Sel $clone) $(Caret $clone) $(Top-Line $clone)"
  Cmd $main $RTL; $e = Editor; $clone = (Editors) | Where-Object { $_ -ne $e } | Select-Object -First 1
  Check 'one file in two panes: the second pane keeps its selection and its place' "$(Is-Rtl $clone) $(Sel $clone) $(Caret $clone) $(Top-Line $clone)" "True $s"
  Cmd $main 82
  while ((Tab 0) -ne 2) { Cmd $main 12 }; $c = Editor; Type-Text $c '!'; $draft = Text ([IntPtr](Tab 4 2))
  Start-Sleep -Seconds 3; Stop-App
  Start-App @() 1000 700
  Check 'a restart keeps it, for each tab of the session' "$(Setting 'fRtl') $((0..2 | ForEach-Object { Is-Rtl ([IntPtr](Tab 4 $_)) }) -join ',')" '1 True,True,True'
  Check 'with the text that nobody saved' (Text ([IntPtr](Tab 4 2))) $draft
  Check 'and the files on the disk are as they were' ([IO.File]::ReadAllText($ini) -ceq $lf) $true
  Stop-App -Kill

  # No font chosen: on and off leave the default.
  Fresh; Start-App (File 'font.txt' $long); $e = Editor; $h = Line-Height $e; $x = Msg $e 0xD6 12
  Cmd $main $RTL; Cmd $main $RTL; $e = Editor
  Check 'with no font chosen, on and off give the font from before' "$(Line-Height $e) $(Msg $e 0xD6 12)" "$h $x"
  Stop-App; Check 'and no other font is stored' ("$(Setting 'lfFaceName')" -in '', 'Consolas') $true
  Fresh; Start-App (File 'font.txt' $long)
  Stop-App -Kill

  # The popup menus of the Arabic interface.
  Fresh; Start-App (File 'one two.txt' 'text') 1000 700
  $latin = foreach ($b in 10, 11, 12, 3) { Open-Menu $b; All-Items $menu -1; Close-Menu }
  Check 'English: no mark in a menu text' @($latin -match '[\u202A-\u202E]').Count 0
  Cmd $main $Langs['ar']
  $all = foreach ($b in 10, 11, 12, 3) { Open-Menu $b; All-Items $menu $(if ($b -eq 10) { 7 } else { -1 }); if ($b -eq 10) { $x = [Rk]::GetSubMenu($menu, 7); [void](Msg $main 0x117 $x.ToInt64()); $recent = [Rk]::Items($x) }; Close-Menu }
  $names = @($all -match '[\u0600-\u06FF]')
  Check 'Arabic: each menu text has the right-to-left order around its name, and the shortcut after it' "$(@($names -notmatch '^[+-]*\u202B[^\t\u202B\u202C]+\u202C(\t[ -~]+)?$') -join '; ') $($names.Count -gt 90)" ' True'
  Check 'Arabic: a name with no Arabic letter has no mark' "$(@(@($all -notmatch '[\u0600-\u06FF]') -match '[\u202A-\u202E]').Count) $(@($all -match 'English|Helix').Count)" '0 2'
  Check 'Arabic: the shortcuts are the same' (($all -match '\t' | ForEach-Object { ($_ -split '\t')[1] }) -join ' ') (($latin -match '\t' | ForEach-Object { ($_ -split '\t')[1] }) -join ' ')
  Check 'Arabic: the name of a recent file has no mark, the command below it has' "$($recent[0] -replace '^&1  .*(one two.txt)$', '$1') $($recent[-1][0] -eq [char]0x202B)" 'one two.txt True'
  Open-Menu 12; [void][Q]::PostMessageW($main, 0x102, [IntPtr][int][char]'w', [IntPtr]1); Quiet $main; Start-Sleep -Milliseconds 300
  Check 'Arabic: the access key W of the View menu turns word wrap on' "$([Q]::Top($p.Id, '#32768', [NullString]::Value) -eq [IntPtr]::Zero) $(([Q]::GetWindowLongPtrW((Editor), -16).ToInt64() -band 0x100000) -eq 0)" 'True True' # no WS_HSCROLL
  [void][Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]168, [IntPtr]::Zero); $box = Wait-Top $p.Id 'RENotepadQuickOpen' ([NullString]::Value); Start-Sleep -Milliseconds 300; $list = [Q]::GetDlgItem($box, 202)
  $rows = for ($i = 0; $i -lt (Msg $list 0x18B); $i++) { $sb = New-Object Text.StringBuilder 400; [void][Q]::SendMessageW($list, 0x189, [IntPtr]$i, $sb); $sb.ToString() }
  Check 'Arabic: Command search lists the commands with no mark and no access letter' "$($rows.Count -gt 50) $(@($rows -match '[\u202A-\u202E&]').Count)" 'True 0'
  [void][Q]::SendMessageW([Q]::GetDlgItem($box, 201), 0x0C, [IntPtr]::Zero, ('>' + -join [char[]](0x0627, 0x0644, 0x062A, 0x0641, 0x0627, 0x0641))); Start-Sleep -Milliseconds 300 # the first word of Word wrap
  [void][Q]::PostMessageW([Q]::GetDlgItem($box, 201), 0x100, [IntPtr]0x0D, [IntPtr]1); Quiet $main; Start-Sleep -Milliseconds 500
  Check 'Arabic: and runs the one that is typed: word wrap is off again' (([Q]::GetWindowLongPtrW((Editor), -16).ToInt64() -band 0x100000) -ne 0) $true
  Stop-App -Kill

  if ($ShotDir -ne 'none') {
    $page = File 'arabic.txt' ("$ar$([char]13)$([char]10)" * 12)
    foreach ($lang in 'ar', 'en', 'zh-cn') {
      Fresh; if ($lang -eq 'ar') { Set-Setting fRtl 1 }
      Start-App $page 1000 760; Cmd $main $Langs[$lang]
      if ($lang -eq 'ar') { Shot 'arabic-interface-dark'; Open-Menu 10; Shot-Menu 'arabic-file-menu-dark'; Close-Menu; Open-Menu 12; Shot-Menu 'arabic-view-menu-dark'; Close-Menu; Cmd $main 44; Shot 'arabic-interface-light' }
      else { if ($lang -eq 'en') { Shot 'english-rtl-off' }; [void](View-Menu); Shot-Menu "view-menu-$lang"; Close-Menu }
      Stop-App -Kill
    }
  }
} finally { Clean-Up }
if ($script:failed) { exit 1 }
