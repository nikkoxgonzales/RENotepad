# Hidden-window UI automation for upgraded Find/Replace dialog:
# - Extended mode (\r\n, \t) Replace All
# - Regex mode with capture groups + invalid regex error handling (no crash)
# - Count button & In-Selection bounds for Count and Replace All
# - Search history ComboBox persistence
# - zh-CN localization of Find/Replace dialog controls
# - What people know from other editors, one part for each letter (steps A to I)
# Usage: pwsh tests/ui/find_modes.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
$script:failed = $false

$IDM_FIND = 21
$IDM_REPLACE = 24
$IDM_LANG_ZH = 79
$IDM_SPLIT_TABS = 81
$IDM_SPLIT_OFF = 82
$IDM_LANG_EN = 78

$IDC_FIND_TEXT = 1152
$IDC_REPLACE_TEXT = 1153
$IDC_MATCH_CASE = 1041
$IDC_IN_SELECTION = 1043
$IDC_DOT_NEWLINE = 1044
$IDC_MODE_NORMAL = 1060
$IDC_MODE_EXTENDED = 1061
$IDC_MODE_REGEX = 1062
$IDC_FIND_STATUS = 1063
$IDC_REPLACE_ALL = 1025
$IDC_COUNT = 1026
$IDC_ALL = 1055
$IDC_UP = 1056
$IDC_DOWN = 1057
$IDC_WRAP = 1042
$IDC_REPLACE_ONE = 1024
$IDC_WHOLE_WORD = 1045
$IDCANCEL = 2
$LABEL_OFFSET = 100

$WM_SETTEXT = 0x000C
$BM_CLICK = 0x00F5
$CB_GETCOUNT = 0x0146
$EM_SETSEL = 0x00B1

function Set-Ctrl($dlg, $id, $val) {
  $h = [Q]::GetDlgItem($dlg, $id)
  [Q]::SendMessageW($h, $WM_SETTEXT, [IntPtr]::Zero, $val) | Out-Null
  # Notify dialog of edit change so buttons enable.
  $wp = [IntPtr](($id -band 0xFFFF) -bor (5 -shl 16)) # CBN_EDITCHANGE = 5
  [Q]::SendMessageW($dlg, $WM_COMMAND, $wp, $h) | Out-Null
  Start-Sleep -Milliseconds 80
}
function Click-Ctrl($dlg, $id) {
  $h = [Q]::GetDlgItem($dlg, $id)
  [Q]::SendMessageW($h, $BM_CLICK, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 120
}
function Ctrl-Text($dlg, $id) {
  $h = [Q]::GetDlgItem($dlg, $id)
  Title $h
}
# A posted key goes through the message loop of the app, as a real one does. The held keys
# go into its key state, so no real key is pressed.
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Fk {
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, IntPtr pid);
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] keys);
  public static void Hold(IntPtr h, int[] held) {
    if (!AttachThreadInput(GetCurrentThreadId(), GetWindowThreadProcessId(h, IntPtr.Zero), true)) throw new Exception("AttachThreadInput");
    var keys = new byte[256]; foreach (int k in held) keys[k] = 0x80;
    SetKeyboardState(keys);
  }
  public static void Release(IntPtr h) { SetKeyboardState(new byte[256]); AttachThreadInput(GetCurrentThreadId(), GetWindowThreadProcessId(h, IntPtr.Zero), false); }
}
'@
function Key($h, $vk, [int[]]$held = @()) {
  [Fk]::Hold($h, $held)
  try { [Q]::PostMessageW($h, 0x100, [IntPtr]$vk, [IntPtr]1) | Out-Null; Quiet $main } finally { [Fk]::Release($main) }
}
# The frames of one color in the pixels of an editor, as the screen shows them.
Add-Type @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Mk {
  [DllImport("user32.dll")] public static extern bool UpdateWindow(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h, IntPtr dc);
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, int[] r);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
  [DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr dc, int[] bmi, uint usage, out IntPtr bits, IntPtr sec, uint off);
  [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc, IntPtr o);
  [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr o);
  [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint rop);
  [DllImport("gdi32.dll")] static extern bool GdiFlush();
  // "left,top,right,bottom" of each frame, from the top left. Right and bottom are not in it.
  // The frames of two rows touch: top and height say where a row starts and ends.
  public static string[] Boxes(IntPtr e, int rgb, int top, int height) {
    var rc = new int[4]; GetClientRect(e, rc); int w = rc[2], h = rc[3];
    IntPtr wdc = GetDC(e), mdc = CreateCompatibleDC(wdc), bits;
    var bmi = new int[11]; bmi[0] = 40; bmi[1] = w; bmi[2] = -h; bmi[3] = 1 | (32 << 16);
    IntPtr bmp = CreateDIBSection(mdc, bmi, 0, out bits, IntPtr.Zero, 0), old = SelectObject(mdc, bmp);
    BitBlt(mdc, 0, 0, w, h, wdc, 0, 0, 0x00CC0020); GdiFlush();
    var px = new int[w * h]; Marshal.Copy(bits, px, 0, px.Length);
    SelectObject(mdc, old); DeleteDC(mdc); DeleteObject(bmp); ReleaseDC(e, wdc);
    var found = new List<int[]>(); var todo = new Stack<int>();
    for (int i = 0; i < px.Length; i++) {
      if ((px[i] & 0xFFFFFF) != rgb) continue;
      var b = new int[] { w, h, 0, 0 }; todo.Push(i); px[i] = -1 ^ rgb;
      while (todo.Count > 0) {
        int p = todo.Pop(), x = p % w, y = p / w;
        b[0] = Math.Min(b[0], x); b[1] = Math.Min(b[1], y); b[2] = Math.Max(b[2], x + 1); b[3] = Math.Max(b[3], y + 1);
        int row = (y - top) % height; // 0 is the first line of a row
        foreach (int q in new[] { x > 0 ? p - 1 : p, x < w - 1 ? p + 1 : p, y > 0 && row != 0 ? p - w : p, y < h - 1 && row != height - 1 ? p + w : p })
          if ((px[q] & 0xFFFFFF) == rgb) { px[q] = -1 ^ rgb; todo.Push(q); }
      }
      found.Add(b);
    }
    found.Sort((a, b) => a[1] != b[1] ? a[1] - b[1] : a[0] - b[0]);
    return found.ConvertAll(b => string.Join(",", b)).ToArray();
  }
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  static long Ask(IntPtr e, uint m, long w) { return SendMessageW(e, m, (IntPtr)w, IntPtr.Zero).ToInt64(); }
  // The frames as "start-end" of the text that lies in each one, by EM_POSFROMCHAR.
  public static string Marks(IntPtr e, int rgb, int top, int height) {
    var boxes = Boxes(e, rgb, top, height); if (boxes.Length == 0) return "";
    var places = new Dictionary<string, long>(); long first = Ask(e, 0xBB, Ask(e, 0xCE, 0)), len = Ask(e, 0x0E, 0);
    for (long i = first; i < Math.Min(len, first + 2500); i++) {
      long r = Ask(e, 0xD6, i); if ((int)r == -1) continue;
      places.TryAdd((short)r + "," + (short)(r >> 16), i);
    }
    Func<string, string> at = p => { long i; return places.TryGetValue(p, out i) ? "" + i : "?" + p; };
    return string.Join(" ", Array.ConvertAll(boxes, b => { var c = b.Split(','); return at(c[0] + "," + c[1]) + "-" + at(c[2] + "," + c[1]); }));
  }
}
'@
$SHIFT = 0x10; $CTRL = 0x11; $ENTER = 0x0D; $F3 = 0x72
Add-Type -Name Child -Namespace Lib -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string w); [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, [In, Out] int[] p); [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);'
function Checked($dlg, $id) { [Q]::SendMessageW([Q]::GetDlgItem($dlg, $id), 0x00F0, [IntPtr]::Zero, [IntPtr]::Zero) -eq [IntPtr]1 } # BM_GETCHECK
function Set-Sel($s, $t = $s) { [Q]::SendMessageW($e, $EM_SETSEL, [IntPtr]$s, [IntPtr]$t) | Out-Null }
function Set-Doc($s) { Set-Sel 0 -1; Type-Text $e $s }
function Box($dlg, $id = $IDC_FIND_TEXT) { [Q]::GetWindow([Q]::GetDlgItem($dlg, $id), 5) } # the text box of a combo box
function Box-Sel($dlg, $id = $IDC_FIND_TEXT) { $s = [Q]::SendMessageW([Q]::GetDlgItem($dlg, $id), 0x0140, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64(); "$(Text ([Q]::GetDlgItem($dlg, $id))) $($s -band 0xFFFF)-$(($s -shr 16) -band 0xFFFF)" } # CB_GETEDITSEL
function Set-BoxSel($dlg, $s, $t, $id = $IDC_FIND_TEXT) { [Q]::SendMessageW((Box $dlg $id), $EM_SETSEL, [IntPtr]$s, [IntPtr]$t) | Out-Null }
function Open-Dlg($cmd) { Cmd $main $cmd; Wait-Top $p.Id '#32770' $(if ($cmd -eq $IDM_FIND) { 'Find' } else { 'Replace' }) }

$p = Start-Process $Exe -ArgumentList '--test-instance' -WindowStyle Hidden -PassThru
try {
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  $e = [Q]::VisibleEdit($main)

  # 1. Extended mode: replace "," with "\r\n\t"
  Type-Text $e 'one,two,three'
  Cmd $main $IDM_REPLACE
  $dlg = Wait-Top $p.Id '#32770' ([NullString]::Value)
  Check 'Replace dialog opens' ($dlg -ne [IntPtr]::Zero) $true

  Set-Ctrl $dlg $IDC_FIND_TEXT ','
  Set-Ctrl $dlg $IDC_REPLACE_TEXT '\r\n\t'
  Click-Ctrl $dlg $IDC_MODE_EXTENDED

  # The dot-newline label is painted gray, not disabled: Windows draws a disabled label with broken letters.
  $dot = [Q]::GetDlgItem($dlg, $IDC_DOT_NEWLINE)
  $dotLabel = [Q]::GetDlgItem($dlg, $IDC_DOT_NEWLINE + $LABEL_OFFSET)
  function Click-Label { [Q]::SendMessageW($dlg, $WM_COMMAND, [IntPtr]($IDC_DOT_NEWLINE + $LABEL_OFFSET), $dotLabel) | Out-Null; [int][Q]::SendMessageW($dot, 0x00F0, [IntPtr]::Zero, [IntPtr]::Zero) }
  Check 'Dot-newline box is off outside regex mode' ([Q]::IsWindowEnabled($dot)) $false
  Check 'its label is not a disabled control' ([Q]::IsWindowEnabled($dotLabel)) $true
  $was = [int][Q]::SendMessageW($dot, 0x00F0, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'a click on the gray label does nothing' (Click-Label) $was
  Click-Ctrl $dlg $IDC_MODE_REGEX
  Check 'a click on the label works in regex mode' (Click-Label) (1 - $was)
  Check 'a second click sets it back' (Click-Label) $was
  Click-Ctrl $dlg $IDC_MODE_EXTENDED

  Click-Ctrl $dlg $IDC_COUNT
  Check 'Count reports 2 matches' (Ctrl-Text $dlg $IDC_FIND_STATUS) '2 matches'

  Click-Ctrl $dlg $IDC_REPLACE_ALL
  Check 'Extended Replace All inserts CRLF+Tab' (Text $e) "one`r`n`ttwo`r`n`tthree"
  Check 'Replace All reports count' (Ctrl-Text $dlg $IDC_FIND_STATUS) 'Replaced 2 occurrences'

  # 2. Search history populated in ComboBox
  $histCount = [int][Q]::SendMessageW([Q]::GetDlgItem($dlg, $IDC_FIND_TEXT), $CB_GETCOUNT, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'Find history has entries' ($histCount -ge 1) $true

  # 3. Regex mode with capture group + invalid regex error handling
  [Q]::SendMessageW($e, $EM_SETSEL, [IntPtr]0, [IntPtr]-1) | Out-Null
  Type-Text $e "item=10`r`nitem=20`r`nitem=30"
  Click-Ctrl $dlg $IDC_MODE_REGEX
  Set-Ctrl $dlg $IDC_FIND_TEXT '[bad('
  Click-Ctrl $dlg $IDC_COUNT
  Check 'Invalid regex shows error without crash' ((Ctrl-Text $dlg $IDC_FIND_STATUS).StartsWith('Invalid regex:')) $true

  Set-Ctrl $dlg $IDC_FIND_TEXT 'item=(\d+)'
  Set-Ctrl $dlg $IDC_REPLACE_TEXT 'val:$1'
  Click-Ctrl $dlg $IDC_COUNT
  Check 'Regex count finds 3 matches' (Ctrl-Text $dlg $IDC_FIND_STATUS) '3 matches'

  # 4. In-Selection bounds: select only line 2 ("item=20")
  $doc = Text $e
  $s2 = $doc.IndexOf('item=20')
  [Q]::SendMessageW($e, $EM_SETSEL, [IntPtr]$s2, [IntPtr]($s2 + 7)) | Out-Null
  Click-Ctrl $dlg $IDC_IN_SELECTION
  Click-Ctrl $dlg $IDC_COUNT
  Check 'In-Selection count finds only 1 match' (Ctrl-Text $dlg $IDC_FIND_STATUS) '1 match'

  Click-Ctrl $dlg $IDC_REPLACE_ALL
  Check 'In-Selection Replace All only edits selection' (Text $e) "item=10`r`nval:20`r`nitem=30"

  # Close dialog, switch to zh-CN, reopen Replace dialog and verify localized labels
  Click-Ctrl $dlg $IDCANCEL
  Start-Sleep -Milliseconds 200
  Cmd $main $IDM_LANG_ZH
  Start-Sleep -Milliseconds 300
  Cmd $main $IDM_REPLACE
  $dlgZh = Wait-Top $p.Id '#32770' ([NullString]::Value)
  Check 'zh-CN Replace dialog opens' ($dlgZh -ne [IntPtr]::Zero) $true
  Check 'zh-CN dialog title' (Title $dlgZh) '替换'
  Check 'zh-CN Count button' (Ctrl-Text $dlgZh $IDC_COUNT) '计数(&O)'
  Check 'zh-CN In-Selection label' (Ctrl-Text $dlgZh ($IDC_IN_SELECTION + $LABEL_OFFSET)) '在选区中(&S)'
  Check 'zh-CN Regex mode label' (Ctrl-Text $dlgZh ($IDC_MODE_REGEX + $LABEL_OFFSET)) '正则表达式(&E)'
  Check 'zh-CN Dot-newline label' (Ctrl-Text $dlgZh ($IDC_DOT_NEWLINE + $LABEL_OFFSET)) '. 匹配换行符(&W)'

  Set-Ctrl $dlgZh $IDC_FIND_TEXT 'item=(\d+)'
  Click-Ctrl $dlgZh $IDC_IN_SELECTION # uncheck In Selection
  Click-Ctrl $dlgZh $IDC_COUNT
  Check 'zh-CN Count output' (Ctrl-Text $dlgZh $IDC_FIND_STATUS) '2 个匹配'

  # 5. Regression (#57): ranged regex keeps true line anchors.
  # Selection starts mid-line at "wo" of "two": ^wo must not match the slice edge.
  Click-Ctrl $dlgZh $IDCANCEL
  Start-Sleep -Milliseconds 200
  Cmd $main $IDM_REPLACE
  $dlg = Wait-Top $p.Id '#32770' ([NullString]::Value)
  Check 'Replace dialog reopens after zh-CN' ($dlg -ne [IntPtr]::Zero) $true
  [Q]::SendMessageW($e, $EM_SETSEL, [IntPtr]0, [IntPtr]-1) | Out-Null
  Type-Text $e "one`r`ntwox`r`nthree"
  Click-Ctrl $dlg $IDC_MODE_REGEX
  Set-Ctrl $dlg $IDC_FIND_TEXT '^wo'
  Set-Ctrl $dlg $IDC_REPLACE_TEXT 'WO'
  $doc = Text $e
  $woPos = $doc.IndexOf('wox')
  [Q]::SendMessageW($e, $EM_SETSEL, [IntPtr]($woPos + 1), [IntPtr]($woPos + 3)) | Out-Null
  Click-Ctrl $dlg $IDC_IN_SELECTION
  Click-Ctrl $dlg $IDC_COUNT
  Check 'In-Selection ^wo mid-line counts 0' ((Ctrl-Text $dlg $IDC_FIND_STATUS) -match '^0\s') $true
  [Q]::PostMessageW($dlg, $WM_COMMAND, [IntPtr]$IDC_REPLACE_ALL, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 400
  Check 'In-Selection ^wo Replace All changes nothing' (Text $e) "one`r`ntwox`r`nthree"
  Check 'and the dialog says so, with no box' "$(Ctrl-Text $dlg $IDC_FIND_STATUS) $([Q]::Top($p.Id, 'RENotepadDialog', [NullString]::Value) -eq [IntPtr]::Zero)" '找不到 "^wo" True'

  # 6. Regression (#57): upward empty-match regex advances instead of sticking.
  Click-Ctrl $dlg $IDCANCEL
  Start-Sleep -Milliseconds 200
  [Q]::SendMessageW($e, $EM_SETSEL, [IntPtr]0, [IntPtr]-1) | Out-Null
  Type-Text $e 'abx'
  Cmd $main $IDM_FIND
  $dlg = Wait-Top $p.Id '#32770' ([NullString]::Value)
  Check 'Find dialog opens for upward search' ($dlg -ne [IntPtr]::Zero) $true
  Click-Ctrl $dlg $IDC_MODE_REGEX
  Click-Ctrl $dlg $IDC_UP
  $upChecked = [Q]::SendMessageW([Q]::GetDlgItem($dlg, $IDC_UP), 0x00F0, [IntPtr]::Zero, [IntPtr]::Zero) # BM_GETCHECK
  Check 'Up radio is checked in Find dialog' ($upChecked -eq [IntPtr]1) $true
  Set-Ctrl $dlg $IDC_FIND_TEXT 'x*'
  [Q]::SendMessageW($e, $EM_SETSEL, [IntPtr]3, [IntPtr]3) | Out-Null
  Click-Ctrl $dlg 1 # IDOK = Find Next (up)
  Check 'Upward x* from end finds x' (Sel $e) '2-3'
  [Q]::SendMessageW($dlg, $WM_COMMAND, [IntPtr]1, [IntPtr]0) | Out-Null
  Start-Sleep -Milliseconds 150
  Check 'Upward x* next steps to 1-1' (Sel $e) '1-1'
  Click-Ctrl $dlg $IDCANCEL
  Start-Sleep -Milliseconds 200
  # 7. Regression (#57): Extended \0 replacement keeps the tail after the NUL.
  # Language is still zh-CN from step 4; switch back to English, then reopen.
  Click-Ctrl $dlg $IDCANCEL
  Start-Sleep -Milliseconds 200
  Cmd $main $IDM_LANG_EN
  Start-Sleep -Milliseconds 300
  [Q]::SendMessageW($e, $EM_SETSEL, [IntPtr]0, [IntPtr]-1) | Out-Null
  Type-Text $e 'one two'
  Cmd $main $IDM_REPLACE
  Start-Sleep -Milliseconds 600
  $dlg = Wait-Top $p.Id '#32770' ([NullString]::Value)
  Check 'Replace dialog reopens for Extended NUL' (Title $dlg) 'Replace'
  Check 'Replace text control exists' ([Q]::GetDlgItem($dlg, $IDC_REPLACE_TEXT) -ne [IntPtr]::Zero) $true
  # Mode radios live in the same group; click Extended by id where present.
  $ext = [Q]::GetDlgItem($dlg, $IDC_MODE_EXTENDED)
  if ($ext -ne [IntPtr]::Zero) { Click-Ctrl $dlg $IDC_MODE_EXTENDED }
  $extChecked = [Q]::SendMessageW($ext, 0x00F0, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'Extended radio checked' ($extChecked -eq [IntPtr]1) $true
  # In-Selection may still be on from step 5 (saved by step 6's Find clicks); turn it off.
  $inSel = [Q]::SendMessageW([Q]::GetDlgItem($dlg, $IDC_IN_SELECTION), 0x00F0, [IntPtr]::Zero, [IntPtr]::Zero)
  if ($inSel -eq [IntPtr]1) { Click-Ctrl $dlg $IDC_IN_SELECTION }
  # Pattern 'o' (not ' ': a lone space does not survive the combo edit).
  Set-Ctrl $dlg $IDC_FIND_TEXT 'o'
  Set-Ctrl $dlg $IDC_REPLACE_TEXT '0\0Z'
  Click-Ctrl $dlg $IDC_COUNT
  Check 'Extended o count is 2' (Ctrl-Text $dlg $IDC_FIND_STATUS) '2 matches'
  [Q]::PostMessageW($dlg, $WM_COMMAND, [IntPtr]$IDC_REPLACE_ALL, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 500
  Check 'Extended \0 Replace All keeps tail' (Text $e) '0Zne tw0Z'

  # ---- The second part: a new app with the settings of an older version.
  Stop-Process -Id $p.Id -Force; $p.WaitForExit()
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  New-Item $TestKey -Force | Out-Null
  Set-ItemProperty $TestKey fReverse 1 -Type DWord # an older version searched up
  $p = Start-Process $Exe -ArgumentList '--test-instance' -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  $e = [Q]::VisibleEdit($main)

  # Searches go by Cmd, which posts: an exe with a "Cannot find" box fails here and does not hang.
  # A. Direction: All, Up, Down in both dialogs.
  Set-Doc 'beta one beta two'; Set-Sel 6
  $dlg = Open-Dlg $IDM_FIND
  Check 'A: All is the default, not the old fReverse' (Checked $dlg $IDC_ALL) $true
  Check 'A: All shows Wrap around ticked and gray' "$(Checked $dlg $IDC_WRAP) $([Q]::IsWindowEnabled([Q]::GetDlgItem($dlg, $IDC_WRAP)))" 'True False'
  Set-Ctrl $dlg $IDC_FIND_TEXT 'beta'
  Cmd $dlg 1; $first = Sel $e; Cmd $dlg 1
  Check 'A: All goes down, then on from the top' "$first $(Sel $e)" '9-13 0-4'
  Click-Ctrl $dlg $IDC_DOWN
  Check 'A: Down gives the own choice of Wrap around back' "$(Checked $dlg $IDC_WRAP) $([Q]::IsWindowEnabled([Q]::GetDlgItem($dlg, $IDC_WRAP)))" 'False True'
  Click-Ctrl $dlg $IDC_ALL
  Click-Ctrl $dlg $IDCANCEL
  Set-Sel 9 13; Cmd $main 22; $next = Sel $e; Cmd $main 23
  Check 'A: F3 and Shift+F3 wrap, also with the dialog closed' "$next $(Sel $e)" '0-4 9-13'
  Set-Doc 'a b a'; Set-Sel 5
  $dlg = Open-Dlg $IDM_REPLACE
  Check 'A: Replace has the three directions' "$(Checked $dlg $IDC_ALL) $(Checked $dlg $IDC_UP) $(Checked $dlg $IDC_DOWN)" 'True False False'
  Click-Ctrl $dlg $IDC_UP
  Set-Ctrl $dlg $IDC_FIND_TEXT 'a'; Set-Ctrl $dlg $IDC_REPLACE_TEXT 'aa'
  Cmd $dlg 1; Cmd $dlg $IDC_REPLACE_ONE
  Check 'A: Replace goes up, and not into its own new text' "$(Text $e) $(Sel $e)" 'a b aa 0-1'
  Click-Ctrl $dlg $IDC_ALL
  Click-Ctrl $dlg $IDCANCEL

  # B. The text of the box is highlighted: typing replaces it.
  Set-Doc 'beta one beta two'; Set-Sel 0
  $dlg = Open-Dlg $IDM_FIND
  Set-Ctrl $dlg $IDC_FIND_TEXT 'beta'; Click-Ctrl $dlg $IDCANCEL
  foreach ($cmd in $IDM_FIND, $IDM_REPLACE) {
    $name = if ($cmd -eq $IDM_FIND) { 'Find' } else { 'Replace' }
    $dlg = Open-Dlg $cmd
    Check "B: $name opens with the old text highlighted" (Box-Sel $dlg) 'beta 0-4'
    Set-BoxSel $dlg 2 2; Cmd $main $cmd
    Check "B: the key of $name highlights the text of the open dialog" (Box-Sel $dlg) 'beta 0-4'
    Set-BoxSel $dlg 2 2; Cmd $dlg 1
    Check "B: $name highlights the text after a search" (Box-Sel $dlg) 'beta 0-4'
    [Q]::PostMessageW((Box $dlg), 0x102, [IntPtr][int][char]'x', [IntPtr]1) | Out-Null; Quiet $dlg
    Check "B: a letter typed in $name replaces the text" (Text (Box $dlg)) 'x'
    Set-Ctrl $dlg $IDC_FIND_TEXT 'beta'; Click-Ctrl $dlg $IDCANCEL
  }

  # C. Whole word, in both dialogs.
  Set-Doc 'cat catalog cat_1 bobcat cat.'; Set-Sel 0
  $dlg = Open-Dlg $IDM_FIND
  Set-Ctrl $dlg $IDC_FIND_TEXT 'cat'
  Click-Ctrl $dlg $IDC_WHOLE_WORD; Cmd $dlg $IDC_COUNT
  Check 'C: Count takes the whole words only' (Ctrl-Text $dlg $IDC_FIND_STATUS) '2 matches'
  Cmd $dlg 1; $first = Sel $e; Cmd $dlg 1
  Check 'C: Find next goes from word to word' "$first $(Sel $e)" '0-3 25-28'
  Click-Ctrl $dlg $IDCANCEL
  $dlg = Open-Dlg $IDM_REPLACE
  Check 'C: Replace keeps the choice' (Checked $dlg $IDC_WHOLE_WORD) $true
  Set-Ctrl $dlg $IDC_REPLACE_TEXT 'dog'; Cmd $dlg $IDC_REPLACE_ALL
  Check 'C: Replace all leaves the parts of words' (Text $e) 'dog catalog cat_1 bobcat dog.'
  Click-Ctrl $dlg $IDC_WHOLE_WORD
  Click-Ctrl $dlg $IDCANCEL

  # D. Enter in the search box searches in the chosen direction, Shift+Enter the other way.
  Set-Doc 'cat dog cat dog cat'
  $dlg = Open-Dlg $IDM_FIND
  Set-Ctrl $dlg $IDC_FIND_TEXT 'cat'
  foreach ($way in @($IDC_ALL, 'All', '16-19 8-11'), @($IDC_DOWN, 'Down', '16-19 8-11'), @($IDC_UP, 'Up', '0-3 8-11')) {
    Click-Ctrl $dlg $way[0]; Set-Sel 8 11
    Key (Box $dlg) $ENTER; $go = Sel $e; Key (Box $dlg) $ENTER $SHIFT
    Check "D: $($way[1]): Enter, then Shift+Enter goes back" "$go $(Sel $e)" $way[2]
  }
  Click-Ctrl $dlg $IDC_ALL; Click-Ctrl $dlg $IDCANCEL

  # E. "3 of 12" while the user types, and the editor stays where it is.
  function Status-Soon($want) { for ($i = 0; $i -lt 60 -and (Ctrl-Text $dlg $IDC_FIND_STATUS) -ne $want; $i++) { Start-Sleep -Milliseconds 50 }; Ctrl-Text $dlg $IDC_FIND_STATUS }
  Set-Doc 'cat dog cat dog cat cow'; Set-Sel 5
  $dlg = Open-Dlg $IDM_FIND
  Set-Ctrl $dlg $IDC_FIND_TEXT ''
  foreach ($c in 'cat'.ToCharArray()) { [Q]::PostMessageW((Box $dlg), 0x102, [IntPtr][int]$c, [IntPtr]1) | Out-Null }
  Check 'E: the line shows the next match and the count while typing' "$(Status-Soon '2 of 3') $(Sel $e)" '2 of 3 5-5'
  Cmd $dlg 1; Cmd $dlg 1
  Check 'E: after a search it shows the place of the match' "$(Status-Soon '3 of 3') $(Sel $e)" '3 of 3 16-19'
  Cmd $dlg 1
  Check 'E: and that the search went on from the top' (Status-Soon "1 of 3 $([char]0xB7) Found next from the top") "1 of 3 $([char]0xB7) Found next from the top"
  Click-Ctrl $dlg $IDC_UP
  Check 'E: another direction counts again' (Status-Soon '1 of 3') '1 of 3'
  Click-Ctrl $dlg $IDC_ALL
  Set-Ctrl $dlg $IDC_FIND_TEXT 'dogs'
  Check 'E: no match' (Status-Soon '0 matches') '0 matches'
  Click-Ctrl $dlg $IDC_MODE_REGEX; Set-Ctrl $dlg $IDC_FIND_TEXT 'c(at'
  Status-Soon 'x' | Out-Null
  Check 'E: a pattern that is not ready says so' ((Ctrl-Text $dlg $IDC_FIND_STATUS).StartsWith('Invalid regex:')) $true
  Set-Sel 0 -1; [Q]::SendMessageW($e, 0xC2, [IntPtr]1, 'cat dog ' * 300000) | Out-Null # 2.4 million characters
  Set-Ctrl $dlg $IDC_FIND_TEXT 'cat'; Start-Sleep -Milliseconds 1500
  $regex = Ctrl-Text $dlg $IDC_FIND_STATUS
  Click-Ctrl $dlg $IDC_MODE_NORMAL
  Check 'E: a long text has no count for a regex, and one for a plain text' "[$regex] $(Status-Soon '1 of 300000')" '[] 1 of 300000'
  Click-Ctrl $dlg $IDC_COUNT
  Start-Sleep -Milliseconds 400
  Check 'E: the answer of Count stays' (Ctrl-Text $dlg $IDC_FIND_STATUS) '300000 matches'
  Click-Ctrl $dlg $IDCANCEL

  # F. "Cannot find" is no box that must be closed.
  function Boxes { [Q]::Top($p.Id, 'RENotepadDialog', [NullString]::Value) }
  Set-Doc 'cat dog'; Set-Sel 0
  foreach ($cmd in $IDM_FIND, $IDM_REPLACE) {
    $name = if ($cmd -eq $IDM_FIND) { 'Find' } else { 'Replace' }
    $dlg = Open-Dlg $cmd
    Set-Ctrl $dlg $IDC_FIND_TEXT 'R&D'; Set-BoxSel $dlg 1 1
    if ($cmd -eq $IDM_FIND) { Cmd $dlg 1 } else { Cmd $dlg $IDC_REPLACE_ALL }
    Start-Sleep -Milliseconds 400
    Check "F: $name says so in its line, with no box, and the text is highlighted" "$(Ctrl-Text $dlg $IDC_FIND_STATUS) $((Boxes) -eq [IntPtr]::Zero) $(Box-Sel $dlg)" 'Cannot find "R&D" True R&D 0-3'
    [Q]::PostMessageW((Box $dlg), 0x102, [IntPtr][int][char]'x', [IntPtr]1) | Out-Null; Quiet $dlg
    Check "F: a letter typed after it in $name goes into the box" (Text (Box $dlg)) 'x'
    Set-Ctrl $dlg $IDC_FIND_TEXT 'R&D'; Click-Ctrl $dlg $IDCANCEL
  }
  $status = [Lib.Child]::FindWindowExW($main, [IntPtr]::Zero, 'RENotepadStatus', [NullString]::Value)
  Set-Sel 2; Cmd $main 22
  Check 'F: with the dialog closed the status bar says so' "$((Text $status) -like '*Cannot find "R&D"*') $((Boxes) -eq [IntPtr]::Zero) $(Sel $e)" 'True True 2-2'
  Cmd $main 43; Cmd $main 22; $box = Boxes
  Check 'F: with no status bar a box says so' ($box -ne [IntPtr]::Zero) $true
  Cmd $box 1; Cmd $main 43

  # G. In selection keeps its range, and Find next stays in it.
  Set-Doc 'cat cat cat cat'; Set-Sel 0
  $dlg = Open-Dlg $IDM_REPLACE
  Set-Ctrl $dlg $IDC_FIND_TEXT 'cat'; Set-Ctrl $dlg $IDC_REPLACE_TEXT 'tiger'
  Set-Sel 4 11; Click-Ctrl $dlg $IDC_IN_SELECTION
  $went = foreach ($i in 1..3) { Cmd $dlg 1; Sel $e }
  Check 'G: Find next goes round in the selection' "$went" '4-7 8-11 4-7'
  Check 'G: the count is the one of the selection' (Status-Soon "1 of 2 $([char]0xB7) Found next from the top") "1 of 2 $([char]0xB7) Found next from the top"
  Cmd $dlg $IDC_REPLACE_ONE
  Check 'G: Replace lets the range grow' "$(Text $e) $(Sel $e)" 'cat tiger cat cat 10-13'
  Cmd $dlg $IDC_REPLACE_ALL
  Check 'G: Replace all takes the rest of the range only' "$(Text $e) $(Sel $e)" 'cat tiger tiger cat 4-15'
  Cmd $main 16
  Check 'G: and is one step of undo' (Text $e) 'cat tiger cat cat'
  Set-Sel 17; Type-Text $e '!'; Set-Sel 14 17; Cmd $dlg $IDC_COUNT
  $now = Ctrl-Text $dlg $IDC_FIND_STATUS
  Set-Ctrl $dlg $IDC_FIND_TEXT 'tiger'; Cmd $dlg $IDC_COUNT
  Check 'G: another change drops the range, the selection of now counts' "$now, $(Ctrl-Text $dlg $IDC_FIND_STATUS)" '1 match, 0 matches'
  Click-Ctrl $dlg $IDCANCEL
  Cmd $main 22
  Check 'G: with the dialog closed F3 searches everywhere' (Sel $e) '4-9'
  $dlg = Open-Dlg $IDM_REPLACE
  Click-Ctrl $dlg $IDCANCEL; Set-Doc 'cat cat'; $dlg = Open-Dlg $IDM_REPLACE
  Check 'G: a dialog that opens with nothing selected searches everywhere' (Checked $dlg $IDC_IN_SELECTION) $false
  Click-Ctrl $dlg $IDCANCEL

  # H. The dialog goes out of the way of the match, and opens where the user left it.
  function Rect($h) { $r = New-Object int[] 4; [Q]::GetWindowRect($h, $r) | Out-Null; $r }
  function Match-At { # the middle of the selected match on the screen
    $s = [int]((Sel $e) -split '-')[0] + 1; $at = [Q]::SendMessageW($e, 0xD6, [IntPtr]$s, [IntPtr]::Zero).ToInt64() # EM_POSFROMCHAR
    [int[]]$pt = @(($at -band 0xFFFF), ((($at -shr 16) -band 0xFFFF) + 8)); [Lib.Child]::ClientToScreen($e, $pt) | Out-Null; $pt
  }
  function Covers { $r = Rect $dlg; $m = Match-At; $m[0] -ge $r[0] -and $m[0] -lt $r[2] -and $m[1] -ge $r[1] -and $m[1] -lt $r[3] }
  function Put-Dlg($x, $y) { [Q]::SetWindowPos($dlg, [IntPtr]::Zero, $x, $y, 0, 0, 0x15) | Out-Null; Quiet $dlg } # NOSIZE | NOZORDER | NOACTIVATE
  Set-Doc ((1..14 | ForEach-Object { if ($_ -in 4, 5) { "row $_ cat" } else { "row $_" } }) -join "`r`n"); Set-Sel 0
  $dlg = Open-Dlg $IDM_FIND
  Set-Ctrl $dlg $IDC_FIND_TEXT 'cat'; Cmd $dlg 1
  $m = Match-At; Put-Dlg ($m[0] - 60) ($m[1] - 60); $was = Covers
  Cmd $dlg 1
  $now = Covers; $r = Rect $dlg
  Check 'H: the dialog goes out of the way of the match' "$was $now" 'True False'
  Cmd $dlg 1
  Check 'H: and stays where it is when it covers nothing' "$(Covers) $((Rect $dlg) -join ',')" "False $($r -join ',')"
  Put-Dlg 300 420; [Q]::SendMessageW($dlg, 0x232, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_EXITSIZEMOVE: the end of a drag
  $dragged = (Rect $dlg)[0..1] -join ','
  Click-Ctrl $dlg $IDCANCEL; $dlg = Open-Dlg $IDM_FIND; $again = (Rect $dlg)[0..1] -join ','
  Click-Ctrl $dlg $IDCANCEL; $dlg = Open-Dlg $IDM_REPLACE
  Check 'H: after a drag both dialogs open there again' "$again $((Rect $dlg)[0..1] -join ',')" "$dragged $dragged"
  Put-Dlg -30000 -30000; [Q]::SendMessageW($dlg, 0x232, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Click-Ctrl $dlg $IDCANCEL; $dlg = Open-Dlg $IDM_FIND; $r = Rect $dlg
  $screen = 76..79 | ForEach-Object { [Lib.Child]::GetSystemMetrics($_) } # the box around all screens
  Check 'H: but always on a screen' ($r[0] -ge $screen[0] -and $r[1] -ge $screen[1] -and $r[2] -le $screen[0] + $screen[2] -and $r[3] -le $screen[1] + $screen[3]) $true
  Click-Ctrl $dlg $IDCANCEL

  # I. The keys while the dialog has the focus.
  Set-Doc 'cat dog cow dog cat'; Set-Sel 0
  $dlg = Open-Dlg $IDM_FIND
  Set-Ctrl $dlg $IDC_FIND_TEXT 'cat'; Cmd $dlg 1
  Set-Ctrl $dlg $IDC_FIND_TEXT 'dog'
  Key (Box $dlg) $F3; $go = Sel $e; Key (Box $dlg) $F3; $go += " $(Sel $e)"
  Set-Ctrl $dlg $IDC_FIND_TEXT 'cow'; Key (Box $dlg) $F3 $SHIFT
  Check 'I: F3 and Shift+F3 take the text that is in the box now' "$go $(Sel $e)" '4-7 12-15 8-11'
  Set-Ctrl $dlg $IDC_FIND_TEXT ''; Key (Box $dlg) $F3
  Check 'I: F3 with an empty box searches nothing' "$(Sel $e) $(Text (Box $dlg))|" '8-11 |'
  function Top-Dlg($title) { [Q]::Top($p.Id, '#32770', $title) }
  Set-Ctrl $dlg $IDC_FIND_TEXT 'dog'; Click-Ctrl $dlg $IDC_MATCH_CASE; Set-BoxSel $dlg 1 1 # "cow" is selected in the editor
  Key (Box $dlg) 0x48 $CTRL
  $dlg = Top-Dlg 'Replace'
  Check 'I: Ctrl+H in Find opens Replace with the text, highlighted, and the choices' "$((Top-Dlg 'Find') -eq [IntPtr]::Zero) $(Box-Sel $dlg) $(Checked $dlg $IDC_MATCH_CASE)" 'True dog 0-3 True'
  Set-Ctrl $dlg $IDC_REPLACE_TEXT 'bird'; Set-BoxSel $dlg 1 1
  Key (Box $dlg $IDC_REPLACE_TEXT) 0x48 $CTRL
  Check 'I: Ctrl+H in Replace highlights the text' "$((Top-Dlg 'Replace') -eq $dlg) $(Box-Sel $dlg)" 'True dog 0-3'
  Key (Box $dlg) 0x46 $CTRL
  $dlg = Top-Dlg 'Find'
  Check 'I: Ctrl+F in Replace opens Find with the text, highlighted' "$((Top-Dlg 'Replace') -eq [IntPtr]::Zero) $(Box-Sel $dlg)" 'True dog 0-3'
  Key (Box $dlg) 0x48 $CTRL; $dlg = Top-Dlg 'Replace'
  Check 'I: and the text of Replace with is still there' (Text (Box $dlg $IDC_REPLACE_TEXT)) 'bird'
  Set-Ctrl $dlg $IDC_REPLACE_TEXT 'fish'; Cmd $main $IDM_REPLACE
  Check 'I: Ctrl+H in the editor takes the selection, and keeps the text of Replace with' "$(Text (Box $dlg)) $(Text (Box $dlg $IDC_REPLACE_TEXT))" 'cow fish'
  Click-Ctrl $dlg $IDC_MATCH_CASE; Click-Ctrl $dlg $IDCANCEL
  foreach ($mode in @(94, 'Vim'), @(95, 'Helix')) {
    Cmd $main $mode[0]
    [Q]::PostMessageW($e, 0x102, [IntPtr][int][char]'/', [IntPtr]1) | Out-Null; Quiet $main
    $dlg = Top-Dlg 'Find'
    Check "I: / in $($mode[1]) opens Find" ($dlg -ne [IntPtr]::Zero) $true
    if ($dlg -ne [IntPtr]::Zero) { Click-Ctrl $dlg $IDCANCEL }
  }
  Cmd $main 93

  # The second pane of the same file: the search works on that pane.
  Set-Doc 'cat dog cat cat dog cat'; Set-Sel 1; Cmd $main $IDM_SPLIT_TABS
  $two = [IntPtr]::Zero
  while (($two = [Lib.Child]::FindWindowExW($main, $two, 'Edit', [NullString]::Value)) -ne [IntPtr]::Zero) { if ($two -ne $e -and (Text $two) -eq (Text $e)) { break } }
  Check 'pane: the file shows in a second pane' ($two -ne [IntPtr]::Zero) $true
  function Two-Sel($s, $t) { [Q]::SendMessageW($two, $EM_SETSEL, [IntPtr]$s, [IntPtr]$t) | Out-Null }
  Two-Sel 5 5; [Q]::SendMessageW($two, 7, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_SETFOCUS: the pane tells the app
  $dlg = Open-Dlg $IDM_REPLACE
  Set-Ctrl $dlg $IDC_FIND_TEXT 'cat'; Set-Ctrl $dlg $IDC_REPLACE_TEXT 'tiger'
  Check 'pane: the count starts at its caret' (Status-Soon '2 of 4') '2 of 4'
  Key (Box $dlg) $F3; $went = Sel $two; Key (Box $dlg) $ENTER; $went += " $(Sel $two)"; Key (Box $dlg) $ENTER $SHIFT
  Check 'pane: F3, Enter and Shift+Enter move there only' "$went $(Sel $two) $(Sel $e)" '8-11 12-15 8-11 1-1'
  Two-Sel 8 15; Click-Ctrl $dlg $IDC_IN_SELECTION; Cmd $dlg 1; Cmd $dlg 1; Cmd $dlg 1; $went = Sel $two
  Cmd $dlg $IDC_REPLACE_ALL
  Check 'pane: In selection is the one of that pane' "$went $(Text $two)" '8-11 cat dog tiger tiger dog cat'
  Cmd $main 16
  Check 'pane: and Replace all is one step of undo' "$(Text $two) $((Text $e) -ceq (Text $two))" 'cat dog cat cat dog cat True'
  Click-Ctrl $dlg $IDC_IN_SELECTION; Click-Ctrl $dlg $IDCANCEL; Cmd $main $IDM_SPLIT_OFF

  # J. While a dialog is open, the editor marks each match that shows, but the selected one:
  # an orange frame from the start to the end of its text. Read from the pixels of the editor.
  $ORANGE = 0xB0622C; $ORANGE_LIGHT = 0xD6783C; $BLUE = 0x489BC8 # find mark in dark and light, and the marks of a selected word
  function At($ed, $i) { $r = [Q]::SendMessageW($ed, 0xD6, [IntPtr]$i, [IntPtr]::Zero).ToInt64(); if ([int]($r -band 0xFFFFFFFF) -eq -1) { return '' }; "$([int16]("0x{0:X4}" -f ($r -band 0xFFFF))),$([int16]("0x{0:X4}" -f (($r -shr 16) -band 0xFFFF)))" } # EM_POSFROMCHAR
  function Row-Size($ed) { # the top of the first visible row, and the height of a row
    $row = [Q]::SendMessageW($ed, 0xCE, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64(); $r = New-Object int[] 4; [Q]::SendMessageW($ed, 0xB2, [IntPtr]::Zero, $r) | Out-Null
    $tops = foreach ($k in 0, 1) { $i = [Q]::SendMessageW($ed, 0xBB, [IntPtr]($row + $k), [IntPtr]::Zero); if ($i.ToInt64() -ge 0) { $at = At $ed $i; if ($at) { [int]($at -split ',')[1] } } }
    if (@($tops).Count -eq 2) { $tops[0]; $tops[1] - $tops[0] } else { $r[1]; $r[3] - $r[1] }
  }
  # "0-3 8-11": the text that lies in each frame, from the top. "?" is a place with no text.
  function Marks($ed = $e, $rgb = $ORANGE) { $y, $lh = Row-Size $ed; [Mk]::Marks($ed, $rgb, $y, $lh) }
  function Marks-Soon($want, $ed = $e, $rgb = $ORANGE) { for ($i = 0; $i -lt 40; $i++) { $got = Marks $ed $rgb; if ($got -eq $want) { break }; Start-Sleep -Milliseconds 50 }; $got }
  $status = [Lib.Child]::FindWindowExW($main, [IntPtr]::Zero, 'RENotepadStatus', [NullString]::Value)
  Show-Ghost $main 1000 700; $e = [Q]::VisibleEdit($main)
  Set-Doc 'cat dog cat dog cat cow.'; Set-Sel 0
  $dlg = Open-Dlg $IDM_FIND
  Set-Ctrl $dlg $IDC_FIND_TEXT 'cat'
  Check 'J: each match has a mark while the user types' "$(Marks-Soon '0-3 8-11 16-19') $(Sel $e)" '0-3 8-11 16-19 0-0'
  Cmd $dlg 1
  Check 'J: the selected match has the color of the selection' (Marks-Soon '8-11 16-19') '8-11 16-19'
  Cmd $dlg 1; $two = Marks-Soon '0-3 16-19'
  Check 'J: and the marks change with it' $two '0-3 16-19'
  Check 'J: the marks of the selected word do not show beside them' (Marks $e $BLUE) ''
  Set-Ctrl $dlg $IDC_FIND_TEXT 'dog'
  Check 'J: another text, other marks' (Marks-Soon '4-7 12-15') '4-7 12-15'
  Set-Ctrl $dlg $IDC_FIND_TEXT 'dogs'
  Check 'J: no match, no mark' (Marks-Soon '') ''

  Set-Doc 'Cat cat cats a.t a\tb.'; Set-Sel 0; Set-Ctrl $dlg $IDC_FIND_TEXT 'cat'; $all = Marks-Soon '0-3 4-7 8-11'
  Click-Ctrl $dlg $IDC_MATCH_CASE; $case = Marks-Soon '4-7 8-11'
  Click-Ctrl $dlg $IDC_WHOLE_WORD
  Check 'J: they follow Match case and Match whole word only' "$all, $case, $(Marks-Soon '4-7')" '0-3 4-7 8-11, 4-7 8-11, 4-7'
  Click-Ctrl $dlg $IDC_MATCH_CASE; Click-Ctrl $dlg $IDC_WHOLE_WORD
  Set-Ctrl $dlg $IDC_FIND_TEXT 'a.t'; $plain = Marks-Soon '13-16'
  Click-Ctrl $dlg $IDC_MODE_REGEX; Set-Ctrl $dlg $IDC_FIND_TEXT 'c.t\b|a\\t'; $regex = Marks-Soon '0-3 4-7 17-20'
  Set-Ctrl $dlg $IDC_FIND_TEXT 'c.t('; $bad = Marks-Soon ''
  Click-Ctrl $dlg $IDC_MODE_EXTENDED; Set-Ctrl $dlg $IDC_FIND_TEXT 'a\\t'
  Check 'J: and the three modes' "$plain, $regex, [$bad], $(Marks-Soon '17-20')" '13-16, 0-3 4-7 17-20, [], 17-20'
  Click-Ctrl $dlg $IDC_MODE_NORMAL; Set-Ctrl $dlg $IDC_FIND_TEXT 'cat'
  Set-Doc 'cat cat cat cat.'; Set-Sel 4 11; Click-Ctrl $dlg $IDC_IN_SELECTION; $in = Marks-Soon '4-7 8-11'
  Cmd $dlg 1; $went = Marks-Soon '8-11'
  Click-Ctrl $dlg $IDC_IN_SELECTION
  Check 'J: In selection marks its range only' "$in, $went, $(Marks-Soon '0-3 8-11 12-15')" '4-7 8-11, 8-11, 0-3 8-11 12-15'

  # An edit moves them at once (nobody waited for a search here), and the next search finds the rest.
  Set-Doc 'cat dog cat.'; Set-Sel 4; $before = Marks-Soon '0-3 8-11'
  [Q]::SendMessageW($e, 0xC2, [IntPtr]1, 'my cat ') | Out-Null; [Mk]::UpdateWindow($e) | Out-Null; $now = Marks
  Check 'J: they follow an edit' "$before, $(if ($now -in '0-3 15-18', '0-3 7-10 15-18') { 'at once' } else { $now }), $(Marks-Soon '0-3 7-10 15-18')" '0-3 8-11, at once, 0-3 7-10 15-18'
  Cmd $main 16
  Check 'J: and undo' (Marks-Soon '0-3 8-11') '0-3 8-11'

  # Rows, scrolling, zoom, word wrap and tabs: each frame starts and ends where the control has its text.
  $rows = (1..120 | ForEach-Object { "row $_ $([char]9)has a cat$(if ($_ % 3 -eq 0) { ", $([char]9)and one more cat, far behind" }) in it." }) -join "$([char]13)$([char]10)"
  Set-Doc $rows; $doc = Text $e; Set-Sel 0
  function Shown($ed = $e) { # the whole matches in the view
    $r = New-Object int[] 4; [Q]::SendMessageW($ed, 0xB2, [IntPtr]::Zero, $r) | Out-Null; $top, $lh = Row-Size $ed
    $all = foreach ($m in [regex]::Matches((Text $ed), 'cat')) { $a = At $ed $m.Index; $b = At $ed ($m.Index + 3); if ($a -and $b) { $x, $y = [int[]]($a -split ','); $x2 = [int]($b -split ',')[0]; if ($y -ge $r[1] -and $y + $lh -le $r[3] -and $x -ge $r[0] -and $x2 -le $r[2]) { "$($m.Index)-$($m.Index + 3)" } } }
    "$all"
  }
  function Check-Shown($name, $least) {
    Start-Sleep -Milliseconds 350 # a glide ends, and the search after a pause
    $want = (Shown) -split ' '
    for ($i = 0; $i -lt 20; $i++) { $got = (Marks) -split ' '; $missing = @($want | Where-Object { $_ -notin $got }); if (-not $missing) { break }; Start-Sleep -Milliseconds 50 }
    # The row at the bottom edge shows a part of itself: its frame is cut.
    $cut = @($got | Where-Object { $_ -and $_ -notin $want })
    Check $name "$($missing -join ' ')|$(@($want).Count -ge $least)|$($cut.Count -le 2)" '|True|True'
  }
  Check-Shown 'J: all rows of the view have their marks, behind tabs too' 20
  [Q]::SendMessageW($e, 0xB6, [IntPtr]::Zero, [IntPtr]41) | Out-Null # EM_LINESCROLL
  Check-Shown 'J: also after scrolling' 20
  Cmd $main 40; Cmd $main 40
  Check-Shown 'J: and zoom' 10
  Cmd $main 32; $style = [Q]::GetWindowLongPtrW([Q]::VisibleEdit($main), -16).ToInt64(); $e = [Q]::VisibleEdit($main)
  Check-Shown 'J: and with word wrap the other way' 10
  Cmd $main 32; Cmd $main 42; $e = [Q]::VisibleEdit($main)
  Set-Doc ((1..14 | ForEach-Object { "$('0123456 ' * 16)cat $_ $('0123456 ' * 4)cat." }) -join "$([char]13)$([char]10)"); $wide = [regex]::Matches((Text $e), 'cat')[1].Index
  if (([Q]::GetWindowLongPtrW($e, -16).ToInt64() -band 0x100000) -eq 0) { Cmd $main 32; $e = [Q]::VisibleEdit($main); $wrapped = $true } # WS_HSCROLL: no word wrap
  Set-Sel $wide; [Q]::SendMessageW($e, 0xB7, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # EM_SCROLLCARET
  Check-Shown 'J: and scrolled sideways' 5
  if ($wrapped) { Cmd $main 32; $e = [Q]::VisibleEdit($main) }

  # The second pane, another tab, the other dialog, the end.
  Set-Doc 'cat dog cat.'; Set-Sel 4
  Cmd $main $IDM_SPLIT_TABS; $two = [IntPtr]::Zero
  while (($two = [Lib.Child]::FindWindowExW($main, $two, 'Edit', [NullString]::Value)) -ne [IntPtr]::Zero) { if ($two -ne $e -and (Text $two) -eq (Text $e)) { break } }
  Check 'J: both panes of a file show them' "$(Marks-Soon '0-3 8-11'), $(Marks-Soon '0-3 8-11' $two)" '0-3 8-11, 0-3 8-11'
  Two-Sel 4 4; [Q]::SendMessageW($two, 0xC2, [IntPtr]1, 'cat ') | Out-Null
  Check 'J: also after an edit in the second one' "$(Marks-Soon '0-3 4-7 12-15'), $(Marks-Soon '0-3 4-7 12-15' $two)" '0-3 4-7 12-15, 0-3 4-7 12-15'
  Cmd $main $IDM_SPLIT_OFF; $e = [Q]::VisibleEdit($main); Set-Sel 8
  Set-Doc 'cat dog cat.'; Set-Sel 4; $first = Marks-Soon '0-3 8-11'
  $one = $e; Cmd $main 1; $e = [Q]::VisibleEdit($main); Type-Text $e 'my cat.'; $new = Marks-Soon '3-6'
  Cmd $main 13; $e = [Q]::VisibleEdit($main)
  Check 'J: they follow a tab change' "$first, $new, $($e -eq $one) $(Marks-Soon '0-3 8-11')" '0-3 8-11, 3-6, True 0-3 8-11'
  Set-Doc 'cat cat dog cat.'; Set-Sel 8
  Key (Box $dlg) 0x48 $CTRL; $dlg = Top-Dlg 'Replace'
  Check 'J: Replace has them too' (Marks-Soon '0-3 4-7 12-15') '0-3 4-7 12-15'
  Cmd $main 44; $light = Marks-Soon '0-3 4-7 12-15' $e $ORANGE_LIGHT; Cmd $main 44
  Check 'J: light mode has its own color' $light '0-3 4-7 12-15'
  Cmd $main 69; $mica = Marks-Soon '0-3 4-7 12-15'; Cmd $main 68
  Check 'J: they show with the Mica backdrop' $mica '0-3 4-7 12-15'
  Set-Sel 0 3; $with = "$(Marks-Soon '4-7 12-15') [$(Marks $e $BLUE)]"
  Click-Ctrl $dlg $IDCANCEL
  Check 'J: they go with the dialog, and the marks of the selected word come back' "$with, [$(Marks-Soon '')] $(Marks-Soon '4-7 12-15' $e $BLUE)" '4-7 12-15 [], [] 4-7 12-15'

  # K. The status bar and the line of the dialog.
  function Ln { if ((Text $status) -match 'Ln \d+, Col \d+') { $Matches[0] } else { Text $status } }
  Set-Doc "cat dog$([char]13)$([char]10)dog cat."; Set-Sel 0
  $dlg = Open-Dlg $IDM_FIND; Set-Ctrl $dlg $IDC_FIND_TEXT 'dog'
  Key (Box $dlg) $ENTER; $at = Ln; Key (Box $dlg) $ENTER
  Check 'K: Ln, Col is the place of the match, with the focus in Find' "$at; $(Ln)" 'Ln 1, Col 8; Ln 2, Col 4'
  Key (Box $dlg) $ENTER; $note = "1 of 2 $([char]0xB7) Found next from the top"; $said = Status-Soon $note
  $x, $y = [int[]]((At $e 2) -split ','); $click = [IntPtr]((($y + 3) -shl 16) -bor $x)
  [Q]::SendMessageW($e, 0x201, [IntPtr]1, $click) | Out-Null; [Q]::SendMessageW($e, 0x202, [IntPtr]::Zero, $click) | Out-Null; Cmd $main $IDM_FIND
  Check 'K: "Found next from the top" goes when the user comes back from the editor' "$said; $(Status-Soon '1 of 2')" "$note; 1 of 2"

  # L. No key waits for the search: the longest answer of the window while a slow search runs
  # and 300,000 marks move.
  function Longest($ms, $do) { $t = [Diagnostics.Stopwatch]::StartNew(); $most = 0; $i = 0; while ($t.ElapsedMilliseconds -lt $ms) { $a = $t.ElapsedMilliseconds; & $do ($i++); $most = [Math]::Max($most, $t.ElapsedMilliseconds - $a) }; $most }
  Set-Sel 0 -1; [Q]::SendMessageW($e, 0xC2, [IntPtr]1, 'cat dog ' * 230000) | Out-Null # 1.8 million characters
  Click-Ctrl $dlg $IDC_MODE_REGEX; Click-Ctrl $dlg $IDC_WHOLE_WORD
  $slow = Longest 2500 { param($i) if ($i % 40 -eq 0) { [Q]::SendMessageW((Box $dlg), 0x0C, [IntPtr]::Zero, "([a-z ]+)+$($i)$") | Out-Null }; [Q]::SendMessageW($main, 0, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 5 }
  Check "L: the window answers while a slow regex searches ($slow ms)" ($slow -lt 250) $true
  Click-Ctrl $dlg $IDC_MODE_NORMAL; Click-Ctrl $dlg $IDC_WHOLE_WORD; Set-Ctrl $dlg $IDC_FIND_TEXT 'cat'; $line = Status-Soon '1 of 230000'
  $step = Longest 1500 { param($i) [Q]::SendMessageW($e, 0xB6, [IntPtr]::Zero, [IntPtr]1) | Out-Null; [Mk]::UpdateWindow($e) | Out-Null }
  Check "L: a scroll step in $line does not wait ($step ms)" "$line $($step -lt 100)" '1 of 230000 True'
  Click-Ctrl $dlg $IDCANCEL
} finally {
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 200
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
