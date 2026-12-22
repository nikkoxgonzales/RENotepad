# Ctrl+Backspace, Ctrl+Delete, Alt+Up and Alt+Down, focus-free, with window
# messages only. Ctrl goes into the app through its key state (AttachThreadInput
# and SetKeyboardState), so no real key is pressed.
# It proves:
# - Ctrl+Backspace and Ctrl+Delete take the text to the word stop of Ctrl+Left and
#   Ctrl+Right, join lines at a CR LF, and never type the character 0x7F.
# - Each press is one undo step, and undo and redo put the caret back.
# - Alt+Up and Alt+Down move lines with their selection and their own line breaks.
# - AltGr, a read-only (hex) tab and the Vim normal mode do nothing.
# - The second pane of the same file, also with Tab, Shift+Tab, the Org keys and a
#   typed character, the Edit menu commands and the Vim and Helix keys: each acts
#   at that pane's own caret. And the Find, Go to, Quick open, filter and
#   rename boxes. The saved bytes are right.
# - With word wrap on, 500 KB: the time of a press beside a plain Backspace.
# Usage: pwsh tests/ui/word_keys.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
Add-Type @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Wk {
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, IntPtr pid);
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] keys);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  delegate bool Cb(IntPtr h, IntPtr l);
  /// Send a message while the keys `held` are down in the app's key state. Returns ms.
  public static double Send(IntPtr h, uint m, int w, int l, params int[] held) {
    uint me = GetCurrentThreadId(), app = GetWindowThreadProcessId(h, IntPtr.Zero);
    if (!AttachThreadInput(me, app, true)) throw new Exception("AttachThreadInput");
    try {
      var keys = new byte[256]; foreach (int k in held) keys[k] = 0x80;
      SetKeyboardState(keys);
      var t = System.Diagnostics.Stopwatch.StartNew();
      SendMessageW(h, m, (IntPtr)w, (IntPtr)l);
      return t.Elapsed.TotalMilliseconds;
    } finally { SetKeyboardState(new byte[256]); AttachThreadInput(me, app, false); }
  }
  public static IntPtr[] ByClass(IntPtr main, string cls) {
    var found = new List<IntPtr>();
    EnumChildWindows(main, (h, l) => { var c = new StringBuilder(64); GetClassNameW(h, c, 64); if (c.ToString() == cls) found.Add(h); return true; }, IntPtr.Zero);
    return found.ToArray();
  }
}
'@
$script:failed = $false
$CTRL = 0x11; $SHIFT = 0x10; $ALT = 0x12
$IDM_SAVE = 4; $IDM_UNDO = 16; $IDM_FIND = 21; $IDM_GOTO = 25; $IDM_REDO = 28; $IDM_QUICK_OPEN = 61; $IDM_SPLIT_TABS = 81; $IDM_SPLIT_OFF = 82; $IDM_VIM = 94
$Dir = Join-Path $env:TEMP "renotepad-wordkeys-$([guid]::NewGuid().ToString('N').Substring(0, 8))"
New-Item -ItemType Directory -Force (Join-Path $Dir 'root') | Out-Null
$p = $null

function Set-Sel($h, $s, $t = $s) { [void][Q]::SendMessageW($h, 0xB1, [IntPtr]$s, [IntPtr]$t) }
# As the keyboard does: the key, then the character that TranslateMessage makes of it.
function Ctrl-Back($h) { [void][Wk]::Send($h, 0x100, 0x08, 1, $CTRL); [void][Wk]::Send($h, 0x102, 0x7F, 1, $CTRL) }
function Ctrl-Del($h) { [void][Wk]::Send($h, 0x100, 0x2E, 1, $CTRL) }
function Alt-Key($h, $vk) { [void][Wk]::Send($h, 0x104, $vk, 0x20000001, $ALT) }
function Set-Text($h, $s) { [void][Q]::SendMessageW($h, 0xB1, [IntPtr]0, [IntPtr](-1)); [void][Q]::SendMessageW($h, 0xC2, [IntPtr]1, $s) }
function Show($s) { $s.Replace("`r", '\r').Replace("`n", '\n').Replace([string][char]0x7F, '<7F>') }
function State($h) { "$(Show (Text $h))|$(Sel $h)" }
function Send-Cmd($id) { [void][Q]::SendMessageW($main, $WM_COMMAND, [IntPtr]$id, [IntPtr]::Zero) }
function Start-App([string]$arg) {
  $script:p = Start-Process $Exe -ArgumentList "`"$arg`"" -WindowStyle Hidden -PassThru
  $script:main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 400
  $script:e = [Q]::VisibleEdit($main)
}
function Stop-App { if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force; [void]$p.WaitForExit(3000) } }
# The four checks of a single-line box: back, delete, no 0x7F, the selection only.
function Check-Box($name, $h) {
  Set-Text $h 'alpha beta gamma'; Set-Sel $h 10; Ctrl-Back $h
  Check "$name : Ctrl+Backspace takes the word" (State $h) 'alpha  gamma|6-6'
  Set-Sel $h 0; Ctrl-Del $h
  Check "$name : Ctrl+Delete takes the word and its spaces" (State $h) 'gamma|0-0'
  Set-Sel $h 2 4; Ctrl-Back $h
  Check "$name : a selection goes alone" (State $h) 'gaa|2-2'
}

try {
  $File = Join-Path $Dir 'words.txt'
  [IO.File]::WriteAllText($File, "foo  bar-baz`r`nsecond line`r`nlast")
  Start-App $File

  # The editor, each press with its undo.
  Set-Sel $e 8; Ctrl-Back $e
  Check 'Ctrl+Backspace takes the word before the caret' (State $e) 'foo  -baz\r\nsecond line\r\nlast|5-5'
  Ctrl-Back $e
  Check 'the next one takes the word and the spaces between' (State $e) '-baz\r\nsecond line\r\nlast|0-0'
  Ctrl-Back $e
  Check 'at the start of the text nothing happens' (State $e) '-baz\r\nsecond line\r\nlast|0-0'
  Send-Cmd $IDM_UNDO
  Check 'undo takes back one press and puts the caret back' (State $e) 'foo  -baz\r\nsecond line\r\nlast|5-5'
  Send-Cmd $IDM_UNDO
  Check 'undo takes back the first press' (State $e) 'foo  bar-baz\r\nsecond line\r\nlast|8-8'
  Send-Cmd $IDM_REDO
  Check 'redo does the press again' (State $e) 'foo  -baz\r\nsecond line\r\nlast|5-5'
  Send-Cmd $IDM_UNDO
  Check 'undo after redo puts the caret back too' (State $e) 'foo  bar-baz\r\nsecond line\r\nlast|8-8'
  Set-Sel $e 0; Ctrl-Del $e
  Check 'Ctrl+Delete takes the word and the spaces after it' (State $e) 'bar-baz\r\nsecond line\r\nlast|0-0'
  Send-Cmd $IDM_UNDO
  Check 'undo of Ctrl+Delete puts the caret back' (State $e) 'foo  bar-baz\r\nsecond line\r\nlast|0-0'

  # The CR LF edges.
  Set-Sel $e 9; Ctrl-Del $e
  Check 'Ctrl+Delete stops at the line end' (State $e) 'foo  bar-\r\nsecond line\r\nlast|9-9'
  Ctrl-Del $e
  Check 'at the line end it joins the next line' (State $e) 'foo  bar-second line\r\nlast|9-9'
  Send-Cmd $IDM_UNDO
  Set-Sel $e 11; Ctrl-Back $e
  Check 'at the line start Ctrl+Backspace joins the line above' (State $e) 'foo  bar-second line\r\nlast|9-9'
  Send-Cmd $IDM_UNDO; Send-Cmd $IDM_UNDO
  Check 'undo puts the line break and the word back' (State $e) 'foo  bar-baz\r\nsecond line\r\nlast|9-9'
  $n = (Text $e).Length; Set-Sel $e $n; Ctrl-Del $e
  Check 'at the end of the text nothing happens' (State $e) "foo  bar-baz\r\nsecond line\r\nlast|$n-$n"

  # A selection, one character too: only it goes, as a step of its own.
  Set-Sel $e 1 2; Ctrl-Back $e; Set-Sel $e 1 2; Ctrl-Del $e
  Check 'with a selection only the selection goes' (State $e) 'f  bar-baz\r\nsecond line\r\nlast|1-1'
  Send-Cmd $IDM_UNDO
  Check 'and each press is its own undo step' (State $e) 'fo  bar-baz\r\nsecond line\r\nlast|1-2'
  Send-Cmd $IDM_UNDO
  # Keys that must not start a word delete.
  Set-Sel $e 8
  [void][Wk]::Send($e, 0x100, 0x08, 1, $CTRL, $ALT)
  Check 'AltGr+Backspace takes no word' (Show (Text $e)) 'foo  bar-baz\r\nsecond line\r\nlast'

  # Chinese, Japanese and emoji: each press ends where Ctrl+Left ends.
  $cjk = -join [char[]](0x4F60, 0x597D, 0x4E16, 0x754C, 0x20, 0x30AB, 0x30BF, 0x6F22, 0x5B57, 0x304B) + ' x' + [char]::ConvertFromUtf32(0x1F600) + [char]::ConvertFromUtf32(0x1F680) + 'y'
  Set-Text $e $cjk
  $same = $true; $presses = 0; $at = $cjk.Length
  while ($at -gt 0 -and $presses -lt 40) {
    Set-Sel $e $at; [void][Wk]::Send($e, 0x100, 0x25, 1, $CTRL); $stop = [int]((Sel $e) -split '-')[0]
    Set-Sel $e $at; Ctrl-Back $e; $presses++
    if ((Text $e) -cne $cjk.Substring(0, $stop)) { $same = $false }
    $at = $stop
  }
  Check "Chinese, Japanese and emoji text goes at the stops of Ctrl+Left" "$same $((Text $e).Length) $($presses -gt 8)" 'True 0 True'
  for ($i = 0; $i -lt $presses; $i++) { Send-Cmd $IDM_UNDO }
  Check 'and undo brings it all back' ((Text $e) -ceq $cjk) $true
  Set-Text $e 'x'; $long = 'w' * 300; Set-Text $e "a $long"; Set-Sel $e 302; Ctrl-Back $e
  Check 'a very long word goes in one press' (State $e) 'a |2-2'
  Send-Cmd $IDM_UNDO
  Check 'and in one undo' (State $e) "a $long|302-302"

  # Alt+Up and Alt+Down.
  Set-Text $e "one`r`ntwo`r`nthree"; Set-Sel $e 12
  Alt-Key $e 0x26
  Check 'Alt+Up moves the last line, which has no line break' (State $e) 'one\r\nthree\r\ntwo|7-7'
  Alt-Key $e 0x26; Alt-Key $e 0x26
  Check 'Alt+Up stops at the first line' (State $e) 'three\r\none\r\ntwo|2-2'
  Send-Cmd $IDM_UNDO
  Check 'undo of a move puts the caret back' (State $e) 'one\r\nthree\r\ntwo|7-7'
  Send-Cmd $IDM_REDO
  Check 'redo moves the line and the caret again' (State $e) 'three\r\none\r\ntwo|2-2'
  Set-Sel $e 2 8; Alt-Key $e 0x28
  Check 'Alt+Down moves all lines of the selection' (State $e) 'two\r\nthree\r\none|7-13'
  Alt-Key $e 0x28
  Check 'Alt+Down stops at the last line' (State $e) 'two\r\nthree\r\none|7-13'
  Set-Text $e "same`r`nsame`r`nend"; Set-Sel $e 1; Alt-Key $e 0x28
  Check 'a move past an equal line moves the caret' (State $e) 'same\r\nsame\r\nend|7-7'
  # Alt down, Up, Alt up: the release of Alt must not open the File menu.
  Alt-Key $e 0x12; Alt-Key $e 0x26; [void][Q]::PostMessageW($e, 0x105, [IntPtr]0x12, [IntPtr][int64]0xC0000001); Start-Sleep -Milliseconds 500
  $menu = [Q]::Top($p.Id, '#32768', [NullString]::Value)
  Check 'Alt+Up does not open the menu bar' ($menu -ne [IntPtr]::Zero -and [Q]::IsWindowVisible($menu)) $false

  # The saved bytes, after a word delete, a join and a move.
  Set-Text $e "keep this word`r`nsecond`r`nthird"
  Set-Sel $e 9; Ctrl-Back $e; Set-Sel $e 12; Ctrl-Back $e; Alt-Key $e 0x28
  Cmd $main $IDM_SAVE
  Check 'the saved file has the edits' (Show ([IO.File]::ReadAllText($File))) 'third\r\nkeep  wordsecond'

  # The second pane of the same file.
  Set-Text $e "left pane`r`nright pane`r`nend"; Set-Sel $e 2
  Cmd $main $IDM_SPLIT_TABS
  $clone = [Wk]::ByClass($main, 'Edit') | Where-Object { $_ -ne $e -and (Text $_) -eq (Text $e) } | Select-Object -First 1
  Check 'the split view shows the file in a second pane' ([bool]$clone) $true
  if ($clone) {
    Set-Sel $clone 16; Ctrl-Back $clone
    Check 'Ctrl+Backspace works in the second pane' (State $clone) 'left pane\r\n pane\r\nend|11-11'
    Check 'the first pane shows it and keeps its caret' (State $e) 'left pane\r\n pane\r\nend|2-2'
    Send-Cmd $IDM_UNDO
    Check 'one undo takes it back in both' "$((Text $e) -ceq (Text $clone)) $(Show (Text $clone))" 'True left pane\r\nright pane\r\nend'
    Set-Sel $e 2; Set-Sel $clone 13; Alt-Key $clone 0x28
    Check 'Alt+Down moves the line of the second pane' (State $clone) 'left pane\r\nend\r\nright pane|18-18'
    Check 'and the first pane keeps its caret' (State $e) 'left pane\r\nend\r\nright pane|2-2'
    Set-Sel $clone 11; Ctrl-Del $clone
    Check 'Ctrl+Delete works in the second pane' (State $clone) 'left pane\r\n\r\nright pane|11-11'
    Set-Sel $clone 13; [void][Wk]::Send($clone, 0x100, 0x2E, 1)
    Check 'plain Delete in the second pane deletes at its own caret' (State $clone) 'left pane\r\n\r\night pane|13-13'
    Set-Sel $e 4; Ctrl-Back $e
    Check 'Ctrl+Backspace in the first pane shows in the second' "$(State $e) $((Text $e) -ceq (Text $clone))" ' pane\r\n\r\night pane|0-0 True'
  }
  Cmd $main $IDM_SPLIT_OFF; $e = [Q]::VisibleEdit($main)

  # Vim: only in Insert mode.
  Set-Text $e "one two`r`nlow"; Cmd $main $IDM_VIM; Set-Sel $e 5
  Ctrl-Back $e; Ctrl-Del $e; Alt-Key $e 0x28
  Check 'Vim normal mode: the keys do nothing' (State $e) 'one two\r\nlow|5-5'
  [void][Wk]::Send($e, 0x102, [int][char]'i', 1); Set-Sel $e 7; Ctrl-Back $e; Alt-Key $e 0x28
  Check 'Vim insert mode: they work' (State $e) 'low\r\none |9-9'
  Stop-App

  # The other keys that the editor handles itself, in the second pane of an Org
  # file: each acts at the caret of that pane, and the first pane keeps its caret.
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  $Org = Join-Path $Dir 'plan.org'; $OrgText = "* one`r`n* two`r`n    x`r`n    y"
  [IO.File]::WriteAllText($Org, $OrgText)
  Start-App $Org
  Cmd $main $IDM_SPLIT_TABS
  $clone = [Wk]::ByClass($main, 'Edit') | Where-Object { $_ -ne $e -and (Text $_) -eq (Text $e) } | Select-Object -First 1
  Check 'the Org file shows in a second pane' ([bool]$clone) $true
  $RETURN = 0x0D; $LEFT = 0x25; $RIGHT = 0x27
  foreach ($c in @(
      @{ Name = 'Tab types spaces'; Sel = 26, 26; Key = { [void][Wk]::Send($clone, 0x102, 9, 1) }; Want = '* one\r\n* two\r\n    x\r\n    y   |29-29' }
      @{ Name = 'Tab indents the selected lines'; Sel = 14, 26; Key = { [void][Wk]::Send($clone, 0x102, 9, 1) }; Want = '* one\r\n* two\r\n        x\r\n        y|14-34' }
      @{ Name = 'Shift+Tab outdents the line'; Sel = 22, 22; Key = { [void][Wk]::Send($clone, 0x102, 9, 1, $SHIFT) }; Want = '* one\r\n* two\r\n    x\r\ny|21-21' }
      @{ Name = 'Ctrl+Enter changes TODO'; Sel = 11, 11; Key = { [void][Wk]::Send($clone, 0x100, $RETURN, 1, $CTRL) }; Want = '* one\r\n* TODO two\r\n    x\r\n    y|16-16' }
      @{ Name = 'Shift+Right changes TODO'; Sel = 11, 11; Key = { [void][Wk]::Send($clone, 0x100, $RIGHT, 1, $SHIFT) }; Want = '* one\r\n* TODO two\r\n    x\r\n    y|16-16' }
      @{ Name = 'Alt+Right demotes the heading'; Sel = 11, 11; Key = { Alt-Key $clone $RIGHT }; Want = '* one\r\n** two\r\n    x\r\n    y|12-12' }
      @{ Name = 'Alt+Left promotes the heading'; Sel = 11, 11; Text = "** one`r`n** two"; Key = { Alt-Key $clone $LEFT }; Want = '** one\r\n* two|10-10' }
    )) {
    Set-Text $e $(if ($c.Text) { $c.Text } else { $OrgText }); Set-Sel $e 1; Set-Sel $clone $c.Sel[0] $c.Sel[1]
    & $c.Key
    Check "second pane : $($c.Name)" "$(State $clone) $((Text $e) -ceq (Text $clone)) $(Sel $e)" "$($c.Want) True 1-1"
  }
  # A typed character that also stands at the first pane's caret.
  Set-Text $e 'xax'; Set-Sel $e 1; Set-Sel $clone 3; [void][Wk]::Send($clone, 0x102, [int][char]'a', 1)
  Check 'second pane : a typed character' (State $clone) 'xaxa|4-4'
  Send-Cmd $IDM_UNDO
  Check 'and undo takes that character back' (Text $e) 'xax'
  Stop-App

  # Edit menu commands and the Vim and Helix keys act in the pane with the focus,
  # and the other pane keeps its caret and its view.
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  $Two = Join-Path $Dir 'two.txt'; $TwoText = "one a`r`ntwo b`r`nbbb`r`naaa`r`none z"
  [IO.File]::WriteAllText($Two, $TwoText)
  Start-App $Two
  Cmd $main $IDM_SPLIT_TABS
  $clone = [Wk]::ByClass($main, 'Edit') | Where-Object { $_ -ne $e -and (Text $_) -eq (Text $e) } | Select-Object -First 1
  Check 'the text file shows in a second pane' ([bool]$clone) $true
  function Focus($h) { [void][Q]::SendMessageW($h, 7, [IntPtr]::Zero, [IntPtr]::Zero) } # WM_SETFOCUS: the pane tells the app
  function Vim-Keys($s) { foreach ($c in $s.ToCharArray()) { [void][Wk]::Send($clone, 0x102, [int]$c, 1) } }
  $VIM = $IDM_VIM; $HELIX = 95; $NOKEYS = 93
  foreach ($c in @(
      @{ Name = 'Duplicate line'; Sel = 8, 8; Do = { Send-Cmd 29 }; Want = 'one a\r\ntwo b\r\ntwo b\r\nbbb\r\naaa\r\none z|15-15' }
      @{ Name = 'Delete'; Sel = 14, 19; Do = { Send-Cmd 20 }; Want = 'one a\r\ntwo b\r\naaa\r\none z|14-14' }
      @{ Name = 'Select all'; Sel = 8, 8; Do = { Send-Cmd 26 }; Want = "$(Show $TwoText)|0-29" }
      @{ Name = 'Vim x'; Sel = 7, 7; Mode = $VIM; Do = { Vim-Keys 'x' }; Want = 'one a\r\nwo b\r\nbbb\r\naaa\r\none z|7-7' }
      @{ Name = 'Vim dd'; Sel = 8, 8; Mode = $VIM; Do = { Vim-Keys 'dd' }; Want = 'one a\r\nbbb\r\naaa\r\none z|7-7' }
      @{ Name = 'Vim ddu'; Sel = 8, 8; Mode = $VIM; Do = { Vim-Keys 'ddu' }; Want = "$(Show $TwoText)|*" }
      @{ Name = 'Vim j'; Sel = 7, 7; Mode = $VIM; Do = { Vim-Keys 'j' }; Want = "$(Show $TwoText)|14-14" }
      @{ Name = 'Vim i types'; Sel = 7, 7; Mode = $VIM; Do = { Vim-Keys 'iQ' }; Want = 'one a\r\nQtwo b\r\nbbb\r\naaa\r\none z|8-8' }
      @{ Name = 'Helix x selects the line'; Sel = 8, 8; Mode = $HELIX; Do = { Vim-Keys 'x' }; Want = "$(Show $TwoText)|7-14" }
      @{ Name = 'Helix xd'; Sel = 8, 8; Mode = $HELIX; Do = { Vim-Keys 'xd' }; Want = 'one a\r\nbbb\r\naaa\r\none z|*' }
    )) {
    Send-Cmd $NOKEYS
    Set-Text $e $TwoText; Set-Sel $e 2; Set-Sel $clone $c.Sel[0] $c.Sel[1]; Focus $clone
    if ($c.Mode) { Send-Cmd $c.Mode }
    & $c.Do
    $got = State $clone; if ($c.Want.EndsWith('|*')) { $got = ($got -split '\|')[0] + '|*' }
    Check "second pane : $($c.Name)" "$got $((Text $e) -ceq (Text $clone)) $(Sel $e)" "$($c.Want) True 2-2"
  }
  Send-Cmd $NOKEYS
  Set-Text $e $TwoText; Set-Sel $e 2; Set-Sel $clone 7; Focus $clone; Send-Cmd 27
  $t = Text $clone
  Check 'second pane : Time/Date' "$($t.StartsWith("one a`r`n")) $($t.Substring(7) -match '^\d.*two b') $(Sel $e)" 'True True 2-2'
  Send-Cmd $IDM_UNDO
  Check 'and undo leaves the caret there' (State $clone) "$(Show $TwoText)|7-7"
  Set-Sel $clone 0 3; Focus $clone; Send-Cmd $IDM_FIND
  $find = [Q]::Top($p.Id, '#32770', [NullString]::Value)
  if ($find -ne [IntPtr]::Zero) { [void][Q]::SendMessageW($find, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) }
  Focus $clone; Send-Cmd 22
  Check 'second pane : Find takes its selection and Find next moves there' "$(Sel $clone) $(Sel $e)" '24-27 2-2'
  Focus $e; Set-Sel $e 8; Send-Cmd 29
  Check 'with the focus in the first pane the command acts there' "$(State $e) $(Sel $clone)" 'one a\r\ntwo b\r\ntwo b\r\nbbb\r\naaa\r\none z|15-15 24-27'
  Stop-App

  # The line breaks of a file with mixed ones stay as they are.
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  $Mixed = Join-Path $Dir 'mixed.txt'
  [IO.File]::WriteAllText($Mixed, "a`r`nb`nc`r`nd")
  Start-App $Mixed
  Set-Sel $e 0; Alt-Key $e 0x28; Alt-Key $e 0x28; Cmd $main $IDM_SAVE
  Check 'a move keeps mixed line breaks in the saved file' (Show ([IO.File]::ReadAllText($Mixed))) 'b\r\nc\na\r\nd'
  Stop-App

  # A read-only tab: the hex view of a binary file.
  $Bin = Join-Path $Dir 'data.bin'; $bytes = [byte[]](0..255); [IO.File]::WriteAllBytes($Bin, $bytes)
  Start-App $Bin
  Show-Ghost $main
  $gate = [Wk]::ByClass($main, 'RENotepadGate') | Select-Object -First 1
  if ($gate) { [void][Q]::PostMessageW($main, 0x800B, $gate, [IntPtr]::Zero); Start-Sleep -Milliseconds 500 } # WM_GATE_HEX
  $e = [Q]::VisibleEdit($main)
  $before = Text $e
  Set-Sel $e 12; Ctrl-Back $e; Ctrl-Del $e; Alt-Key $e 0x28; Alt-Key $e 0x26
  Check 'a read-only tab does not change' "$($before.Length -gt 100) $((Text $e) -ceq $before) $([int][Q]::SendMessageW($e, 0xB8, [IntPtr]::Zero, [IntPtr]::Zero))" 'True True 0'
  Stop-App

  # The single-line boxes.
  foreach ($f in 'one.txt', 'two.txt') { Set-Content (Join-Path $Dir "root\$f") 'x' }
  Start-App (Join-Path $Dir 'root')
  Show-Ghost $main 1000 700
  $box = [Wk]::ByClass($main, 'RENotepadFilterEdit')[0]
  Check-Box 'folder filter' $box
  Set-Text $box ''; Start-Sleep -Milliseconds 400
  $tree = [Wk]::ByClass($main, 'SysTreeView32')[0]
  $item = [Q]::SendMessageW($tree, 0x110A, [IntPtr]0, [IntPtr]::Zero) # TVGN_ROOT
  [void][Q]::SendMessageW($tree, 0x110B, [IntPtr]9, $item)
  [void][Q]::PostMessageW($tree, 0x100, [IntPtr]0x71, [IntPtr]1); Start-Sleep -Milliseconds 600 # F2
  $label = [Q]::SendMessageW($tree, 0x110F, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'F2 starts the rename' ($label -ne [IntPtr]::Zero) $true
  if ($label -ne [IntPtr]::Zero) { Check-Box 'rename' $label; [void][Q]::SendMessageW($tree, 0x1116, [IntPtr]1, [IntPtr]::Zero) } # cancel

  Cmd $main $IDM_QUICK_OPEN
  $qo = Wait-Top $p.Id 'RENotepadQuickOpen' ([NullString]::Value); Start-Sleep -Milliseconds 300
  Check-Box 'Quick open' ([Q]::GetDlgItem($qo, 201))
  [void][Q]::PostMessageW($qo, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 300

  Cmd $main $IDM_GOTO
  $go = Wait-Top $p.Id 'RENotepadDialog' ([NullString]::Value)
  $num = [Wk]::ByClass($go, 'Edit')[0]
  Set-Text $num '1234'; Ctrl-Back $num
  Check 'Go to : Ctrl+Backspace takes the number' (State $num) '|0-0'
  Set-Text $num '1234'; Set-Sel $num 0; Ctrl-Del $num
  Check 'Go to : Ctrl+Delete takes the number' (State $num) '|0-0'
  [void][Q]::PostMessageW($go, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 300

  Cmd $main 24 # Replace: both boxes
  $dlg = Wait-Top $p.Id '#32770' ([NullString]::Value)
  Check-Box 'Find' ([Wk]::ByClass([Q]::GetDlgItem($dlg, 1152), 'Edit')[0])
  Check-Box 'Replace' ([Wk]::ByClass([Q]::GetDlgItem($dlg, 1153), 'Edit')[0])
  Set-Text ([Wk]::ByClass([Q]::GetDlgItem($dlg, 1152), 'Edit')[0]) 'word'; Ctrl-Back ([Wk]::ByClass([Q]::GetDlgItem($dlg, 1152), 'Edit')[0])
  Check 'Find next turns grey when the box gets empty' ([Q]::IsWindowEnabled([Q]::GetDlgItem($dlg, 1))) $false
  Stop-App

  # 500 KB with word wrap on. A press deletes 8 characters: it may cost 8 plain
  # Backspaces, not the 130 ms and more of a new wrap of the whole text.
  New-Item $TestKey -Force | Out-Null; Set-ItemProperty $TestKey fWrap 1 -Type DWord
  $Big = Join-Path $Dir 'big.txt'
  [IO.File]::WriteAllText($Big, (('The quick brownfox jumps over the lazy dogs and runs away from everyone else in town today. ' * 3) + "`r`n") * 1800)
  Start-App $Big
  Show-Ghost $main
  $at = (Text $e).IndexOf(' brownfox ', 3000) + 9
  $plain = @(); $word = @(); $del = @()
  for ($i = 0; $i -lt 9; $i++) {
    Set-Sel $e $at; $plain += [Wk]::Send($e, 0x102, 8, 1); Send-Cmd $IDM_UNDO
    Set-Sel $e $at; $word += [Wk]::Send($e, 0x100, 8, 1, $CTRL); Send-Cmd $IDM_UNDO
    Set-Sel $e ($at - 8); $del += [Wk]::Send($e, 0x100, 0x2E, 1, $CTRL); Send-Cmd $IDM_UNDO
  }
  $med = { param($a) [Math]::Round(($a | Sort-Object)[4], 1) }
  $pm = & $med $plain; $wm = & $med $word; $dm = & $med $del
  "INFO 500 KB, word wrap on, median of 9: Backspace $pm ms, Ctrl+Backspace $wm ms, Ctrl+Delete $dm ms"
  Check 'a word delete in 500 KB with word wrap does not wrap the whole text again' ($wm -lt 60 -and $dm -lt 60) $true
} finally {
  Stop-App
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
