# View > Auto-complete, focus-free, with window messages only. The gray text comes
# from WM_HINT_TEST (src/app/hint.rs), and its pixels from the editor's DC.
# It proves:
# - Text files (src/ngram): the rest of a word shows from the first letter at the end of
#   a line, and typing the shown letters keeps the same word and the same pixels.
# - Tab types the word and a space as one undo step, and a sign or a space after it takes
#   the place of that space. Right types only the word. With no gray text Tab indents.
# - Code files (src/complete.rs): after 2 letters, and Tab types no space.
# - Esc hides it until the next word. A caret move, a click, a scroll, a lost focus,
#   an undo and a paste hide it, and no gray pixel stays behind.
# - It is never in the text, the character count, the modified mark or the saved file.
# - The second pane, the live Markdown split, a code file, a .env file, a password in
#   another tab, a read-only hex tab, Vim normal mode, the button, the settings, zh-CN.
# - With word wrap on, 500 KB: the time of a key with and without it (-Perf).
# -ShotDir dir saves dark and light pictures.
# Usage: pwsh tests/ui/autocomplete.ps1 [-Exe target\release\RENotepad.exe] [-ShotDir dir] [-Perf]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$ShotDir, [switch]$Perf)
. "$PSScriptRoot\lib.ps1"
Add-Type @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Ac {
  [DllImport("kernel32.dll", CharSet=CharSet.Unicode)] static extern uint GlobalGetAtomNameW(ushort a, StringBuilder s, int n);
  [DllImport("kernel32.dll")] static extern ushort GlobalDeleteAtom(ushort a);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool UpdateWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool RedrawWindow(IntPtr h, IntPtr r, IntPtr rgn, uint f);
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h, IntPtr dc);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleBitmap(IntPtr dc, int w, int h);
  [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc, IntPtr o);
  [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr o);
  [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint op);
  [DllImport("gdi32.dll")] static extern int GetDIBits(IntPtr dc, IntPtr bmp, uint start, uint lines, int[] bits, int[] info, uint usage);
  delegate bool Cb(IntPtr h, IntPtr l);
  public static string Hint(IntPtr main) {
    long a = SendMessageW(main, 0x8000 + 76, IntPtr.Zero, IntPtr.Zero).ToInt64();
    if (a == 0) return "";
    var s = new StringBuilder(64); GlobalGetAtomNameW((ushort)a, s, 64); GlobalDeleteAtom((ushort)a); return s.ToString();
  }
  /// The pixels of the editor, from its own DC.
  public static int[] Grab(IntPtr h, int w, int hgt) {
    UpdateWindow(h);
    // A round trip: once in about 150 repaints the text was erased but not drawn yet (0.27.0 too).
    SendMessageW(h, 0, IntPtr.Zero, IntPtr.Zero);
    IntPtr dc = GetDC(h), m = CreateCompatibleDC(dc), b = CreateCompatibleBitmap(dc, w, hgt), old = SelectObject(m, b);
    BitBlt(m, 0, 0, w, hgt, dc, 0, 0, 0x00CC0020); SelectObject(m, old);
    var px = new int[w * hgt]; var bi = new int[11]; bi[0] = 40; bi[1] = w; bi[2] = -hgt; bi[3] = 1 | (32 << 16);
    GetDIBits(dc, b, 0, (uint)hgt, px, bi, 0);
    DeleteObject(b); DeleteDC(m); ReleaseDC(h, dc); return px;
  }
  /// How many pixels differ at and right of x (the caret is left of it).
  public static int Diff(int[] a, int[] b, int w, int x) { int n = 0; for (int i = 0; i < a.Length; i++) if (i % w >= x && (a[i] & 0xFFFFFF) != (b[i] & 0xFFFFFF)) n++; return n; }
  public static IntPtr[] Edits(IntPtr main) {
    var found = new List<IntPtr>();
    EnumChildWindows(main, (h, l) => { var c = new StringBuilder(64); GetClassNameW(h, c, 64); if (c.ToString() == "Edit") found.Add(h); return true; }, IntPtr.Zero);
    return found.ToArray();
  }
  /// Type `keys` while a second thread reads the pixels of a box that has gray text all
  /// the time. Returns "samples without it / samples".
  public static string Flicker(IntPtr h, string keys, int x, int y, int w, int hgt) {
    bool stop = false; int bare = 0, all = 0;
    var t = new System.Threading.Thread(() => {
      IntPtr dc = GetDC(h), m = CreateCompatibleDC(dc), b = CreateCompatibleBitmap(dc, w, hgt); var px = new int[w * hgt];
      var bi = new int[11]; bi[0] = 40; bi[1] = w; bi[2] = -hgt; bi[3] = 1 | (32 << 16);
      while (!System.Threading.Volatile.Read(ref stop)) {
        IntPtr old = SelectObject(m, b); BitBlt(m, 0, 0, w, hgt, dc, x, y, 0x00CC0020); SelectObject(m, old);
        GetDIBits(dc, b, 0, (uint)hgt, px, bi, 0);
        int n = 0; foreach (int c in px) if (c != px[0]) n++;
        all++; if (n == 0) bare++;
      }
      DeleteObject(b); DeleteDC(m); ReleaseDC(h, dc);
    });
    t.Start(); System.Threading.Thread.Sleep(20);
    foreach (char c in keys) { SendMessageW(h, 0x102, (IntPtr)c, (IntPtr)1); System.Threading.Thread.Sleep(15); }
    System.Threading.Volatile.Write(ref stop, true); t.Join();
    return all > 80 ? bare + " bare" : "only " + all + " samples";
  }
  /// The time of each key in ms, as the app handles it, with its paint.
  public static double[] Keys(IntPtr h, string s) {
    var t = new double[s.Length];
    for (int i = 0; i < s.Length; i++) { var w = System.Diagnostics.Stopwatch.StartNew(); SendMessageW(h, 0x102, (IntPtr)s[i], (IntPtr)1); UpdateWindow(h); t[i] = w.Elapsed.TotalMilliseconds; }
    return t;
  }
}
'@
# Opens files in the running window as a second start would (WM_COPYDATA):
# more files on one command line all load into one tab.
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
    var n = new CDS(); SendMessageW(h, 0, IntPtr.Zero, ref n); // the app answers first and opens then: wait for that
  }
}
'@
$script:failed = $false
$SAVE = 4; $UNDO = 16; $NEW = 1; $WRAP = 32; $DARK = 44; $PREVIEW = 54; $EN = 78; $ZH = 79; $SPLIT_MD = 80; $SPLIT_TABS = 81; $SPLIT_OFF = 82; $VIM = 94; $VIM_OFF = 93; $AUTO = 170; $AUTO_BTN = 171
$Dir = Join-Path $env:TEMP "renotepad-autocomplete-$([guid]::NewGuid().ToString('N').Substring(0, 8))"
New-Item -ItemType Directory -Force $Dir | Out-Null
$p = $null
$CaretPx = 40 # a caret that blinks between two grabs

function Set-Sel($h, $s, $t = $s) { [void][Q]::SendMessageW($h, 0xB1, [IntPtr]$s, [IntPtr]$t) }
function End-Sel($h) { $n = (Text $h).Length; Set-Sel $h $n }
function Key($h, $vk) { [void][Q]::SendMessageW($h, 0x100, [IntPtr]$vk, [IntPtr]1) }
function Char($h, $c) { [void][Q]::SendMessageW($h, 0x102, [IntPtr]$c, [IntPtr]1) }
function Press($h, $s) { foreach ($c in $s.ToCharArray()) { Char $h ([int]$c) } }
function Tab($h) { Key $h 9; Char $h 9 }
function Esc($h) { Key $h 27; Char $h 27 }
function Hint { [Ac]::Hint($main) }
# The app reads the words 0.8 s after a letter. Between "select all" and "replace" the
# caret is at the start, and a read there takes a half-typed word for a word of the
# tab. So Set-Text waits until no read is due (1.7 s: two reads).
function Set-Text($h, $s) { for ($i = 0; $i -lt 85 -and [Q]::SendMessageW($main, 0x8000 + 76, [IntPtr]2, [IntPtr]::Zero) -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 20 }; Put-Text $h $s }
function Put-Text($h, $s) { [void][Q]::SendMessageW($h, 0xB1, [IntPtr]0, [IntPtr](-1)); [void][Q]::SendMessageW($h, 0xC2, [IntPtr]1, $s) }
function Send-Cmd($id) { [void][Q]::SendMessageW($main, $WM_COMMAND, [IntPtr]$id, [IntPtr]::Zero) }
function Grab($h) { [Ac]::Grab($h, 700, 300) }
# Until the words of all tabs are read: the first letter starts it.
function Wait-Words { for ($i = 0; $i -lt 100; $i++) { if ([Q]::SendMessageW($main, 0x8000 + 76, [IntPtr]2, [IntPtr]::Zero) -ne [IntPtr]::Zero) { return }; Start-Sleep -Milliseconds 50 }; 'FAIL the words were not read'; $script:failed = $true }
function Warm($h) { Press $h 'a'; Start-Sleep -Milliseconds 900; Wait-Words; [void][Q]::SendMessageW($h, 0x102, [IntPtr]8, [IntPtr]1) }
function Start-App([string[]]$files) {
  $script:p = Start-Process $Exe -ArgumentList ($files | ForEach-Object { "`"$_`"" }) -WindowStyle Hidden -PassThru
  $script:main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 400
  Show-Ghost $script:main
  $script:e = [Q]::VisibleEdit($main)
}
function Stop-App { if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force; [void]$p.WaitForExit(3000) } }
function File($name, $text) { $f = Join-Path $Dir $name; [IO.File]::WriteAllText($f, $text); $f }

try {
  $notes = File 'notes.txt' "We went to Zanzibar in spring.`r`n"
  Start-App $notes
  End-Sel $e; Warm $e

  # Show, and type on.
  Press $e 'This is i'
  Check 'the first letter shows a word' ((Hint).Length -gt 0) $true
  Press $e 'mpor'
  Check 'the rest of a common word shows' (Hint) 'tant'
  $gray = Grab $e
  Press $e 't'
  Check 'typing the shown letter keeps the word' (Hint) 'ant'
  $step = Grab $e; [void][Ac]::RedrawWindow($e, [IntPtr]::Zero, [IntPtr]::Zero, 5)
  Check 'and the pixels of a full repaint' ([Ac]::Diff($step, (Grab $e), 700, 0) -le $CaretPx) $true
  Press $e 'an'
  Check 'the last letter shows too' (Hint) 't'
  Press $e 't'
  Check 'the whole word shows nothing' (Hint) ''
  $step = Grab $e; [void][Ac]::RedrawWindow($e, [IntPtr]::Zero, [IntPtr]::Zero, 5)
  Check 'with no gray pixel left' ([Ac]::Diff($step, (Grab $e), 700, 0) -le $CaretPx) $true
  Check 'the text has only what was typed' (Text $e) "We went to Zanzibar in spring.`r`nThis is important"
  Set-Text $e 'This is impor'; End-Sel $e
  $x = [int]([Q]::SendMessageW($e, 0xD6, [IntPtr]12, [IntPtr]::Zero).ToInt64() -band 0xFFFF) + 14
  $bare = Grab $e
  Set-Text $e 'This is impo'; End-Sel $e; Press $e 'r'
  Check 'the gray text comes back' (Hint) 'tant'
  $gray = Grab $e
  Check 'the gray text is drawn after the caret' ([Ac]::Diff($bare, $gray, 700, $x) -gt 40) $true

  # The last letters stay on the screen while the ones before are typed.
  $bareRuns = foreach ($k in 1..6) {
    Set-Text $e 'This is '; End-Sel $e; Press $e 'impo'; $at = [Q]::SendMessageW($e, 0xD6, [IntPtr]0, [IntPtr]::Zero).ToInt64(); $cw = ([Q]::SendMessageW($e, 0xD6, [IntPtr]10, [IntPtr]::Zero).ToInt64() - $at) / 10
    if (-not (Hint)) { 'no hint'; continue }
    [Ac]::Flicker($e, 'rta', [int](($at -band 0xFFFF) + 15 * $cw + 1), [int](($at -shr 16) -band 0xFFFF), [int]($cw * 2 - 2), 16)
  }
  Check 'typing the shown letters never blanks the rest' (($bareRuns | Sort-Object -Unique) -join ',') '0 bare'
  Set-Text $e 'This is '; End-Sel $e; Press $e 'impor'

  # Take it.
  Tab $e
  Check 'Tab types the missing letters and a space' "$(Text $e)|$(Sel $e)" 'This is important |18-18'
  Check 'and the gray text is gone' (Hint) ''
  Send-Cmd $UNDO
  Check 'one undo takes back the whole hint' "$(Text $e)|$(Hint)" 'This is impor|'
  foreach ($next in @(@('.', 'This is important.'), @(' ', 'This is important '), @('x', 'This is important x'), @(')', 'This is important)'))) {
    Set-Text $e 'This is '; End-Sel $e; Press $e 'impor'; Tab $e; Press $e $next[0]
    Check "Tab and then '$($next[0])'" (Text $e) $next[1]
  }
  Set-Text $e 'This is '; End-Sel $e; Press $e 'impor'; Tab $e; Char $e 13
  Check 'Tab and then Enter leaves no space at the end of the line' (Text $e) "This is important$([char]13)$([char]10)"
  Set-Text $e 'This is '; End-Sel $e; Press $e 'impor'; Key $e 0x27
  Check 'Right types the word with no space' "$(Text $e)|$(Sel $e)|$(Hint)" 'This is important|17-17|'
  Send-Cmd $UNDO
  Check 'and one undo takes it back' (Text $e) 'This is impor'
  Set-Text $e 'This is impor'; Set-Sel $e 4; Key $e 0x27
  Check 'Right with no gray text moves the caret' "$(Text $e)|$(Sel $e)" 'This is impor|5-5'
  End-Sel $e; Press $e ' '; Tab $e
  Check 'Tab with no gray text indents as before' ((Text $e) -match '^This is impor (\t| +)$' -and (Text $e).Length -gt 14) $true

  # Each way to hide it leaves the pixels of a line that never had it.
  $ways = [ordered]@{
    'Esc'          = { Esc $e }
    'a caret move' = { Key $e 0x25; Key $e 0x27 }
    'End at the end' = { Key $e 0x23 }
    'a click'      = { [void][Q]::SendMessageW($e, 0x201, [IntPtr]1, [IntPtr]((60 -shl 16) -bor 400)); [void][Q]::SendMessageW($e, 0x202, [IntPtr]0, [IntPtr]((60 -shl 16) -bor 400)) }
    'a scroll'     = { [void][Q]::SendMessageW($e, 0x115, [IntPtr]1, [IntPtr]::Zero) }
    'the wheel'    = { [void][Q]::SendMessageW($e, 0x20A, [IntPtr](-7864320), [IntPtr]::Zero) }
    'a lost focus' = { [void][Q]::SendMessageW($e, 8, [IntPtr]::Zero, [IntPtr]::Zero) }
  }
  foreach ($w in $ways.Keys) {
    Set-Text $e 'This is '; End-Sel $e; Press $e 'impor'
    $had = Hint; & $ways[$w]; Start-Sleep -Milliseconds 60
    Check "$w hides it" "$had|$(Hint)|$(Text $e)" 'tant||This is impor'
    Check "$w leaves no gray pixel" ([Ac]::Diff($bare, (Grab $e), 700, $x)) 0
  }
  Set-Text $e 'This is '; End-Sel $e; Press $e 'impor'; Send-Cmd $UNDO
  Check 'an undo hides it' (Hint) ''
  Set-Text $e 'This is impo'; End-Sel $e; Press $e 'r'; [void][Q]::SendMessageW($e, 0xC2, [IntPtr]1, ' x')
  Check 'a paste hides it' (Hint) ''
  Set-Text $e 'This is impo'; End-Sel $e; Press $e 'r'; Press $e 'x'
  Check 'another letter hides it' (Hint) ''
  $step = Grab $e; [void][Ac]::RedrawWindow($e, [IntPtr]::Zero, [IntPtr]::Zero, 5)
  Check 'and leaves no gray pixel' ([Ac]::Diff($step, (Grab $e), 700, 0) -le $CaretPx) $true

  # Esc: the rest of this word stays quiet, the next word does not.
  Set-Text $e 'This is '; End-Sel $e; Press $e 'impor'; Esc $e; Press $e 't'
  Check 'after Esc the same word shows nothing' (Hint) ''
  Press $e ' impor'
  Check 'the next word shows again' ((Hint).Length -gt 0) $true
  Set-Text $e 'This is '; End-Sel $e; Press $e 'impor'; Esc $e; foreach ($i in 1..5) { Char $e 8 }; Press $e 'impor'
  Check 'a word typed again from its first letter shows' (Hint) 'tant'

  # Where it must not show.
  Set-Text $e 'This is impo and more'; Set-Sel $e 12; Press $e 'r'
  Check 'not with text after the caret' (Hint) ''
  Set-Text $e 'This is impo   '; Set-Sel $e 12; Press $e 'r'
  Check 'with only spaces after the caret' (Hint) 'tant'
  Set-Text $e (-join [char[]](0x91CD, 0x8981, 0x7684)); End-Sel $e; Char $e 0x4E8B; Char $e 0x60C5
  Check 'not in Chinese text' (Hint) ''
  Send-Cmd $WRAP; $e = [Q]::VisibleEdit($main)
  $rc = New-Object int[] 4; [void][Q]::GetClientRect($e, $rc); $seen = @{}
  for ($k = 4; $k -lt 120; $k++) {
    Put-Text $e (('i' * $k) + ' '); End-Sel $e; Press $e 'impor'
    $r = [Q]::SendMessageW($e, 0xD6, [IntPtr]($k + 5), [IntPtr]::Zero).ToInt64()
    $left = $rc[2] - ($r -band 0xFFFF)
    if ($left -gt 90) { $seen["far $(Hint)"] = 1 } elseif ($left -lt 35 -and $left -gt 0) { $seen["near $(Hint)"] = 1 }
  }
  Check 'it shows only where it fits before the right edge' "$($seen.ContainsKey('far tant')) $($seen.ContainsKey('near ')) $($seen.ContainsKey('near tant'))" 'True True False'
  Send-Cmd $WRAP; $e = [Q]::VisibleEdit($main)

  # Never in the count, the modified mark or the file.
  Set-Text $e "This is impo"; End-Sel $e; Press $e 'r'; Cmd $main $SAVE
  Check 'saving keeps the gray text out of the file' "$([IO.File]::ReadAllText($notes))|$(Hint)" 'This is impor|tant'

  # The button and the setting.
  Send-Cmd $AUTO
  Check 'turning it off hides it' (Hint) ''
  Press $e ' impor'
  Check 'off, nothing shows' (Hint) ''
  Set-Text $e 'This is '; End-Sel $e; Send-Cmd $AUTO; Warm $e; Press $e 'impor'
  Check 'on again, it shows' (Hint) 'tant'
  function ButtonAt { $r = [Q]::SendMessageW($main, 0x8000 + 62, [IntPtr]13, [IntPtr]::Zero).ToInt64(); if ($r) { [IntPtr]((($r -shr 32) -band 0xFFFF) -shl 16 -bor (($r -shr 16) -band 0xFFFF)) } else { [IntPtr]::Zero } }
  $at = ButtonAt
  Check 'the toolbar has its button' ($at -ne [IntPtr]::Zero) $true
  [void][Q]::PostMessageW($main, 0x201, [IntPtr]1, $at); [void][Q]::PostMessageW($main, 0x202, [IntPtr]0, $at); Start-Sleep -Milliseconds 200
  Check 'a click on the button turns it off' (Hint) ''
  [void][Q]::PostMessageW($main, 0x201, [IntPtr]1, $at); [void][Q]::PostMessageW($main, 0x202, [IntPtr]0, $at); Start-Sleep -Milliseconds 200
  Send-Cmd $AUTO_BTN
  Check 'Settings > Toolbar buttons hides the button' (ButtonAt) ([IntPtr]::Zero)
  Send-Cmd $AUTO_BTN; Send-Cmd $ZH
  Check 'and shows it again, in Chinese too' ((ButtonAt) -ne [IntPtr]::Zero) $true
  Set-Text $e 'This is '; End-Sel $e; Warm $e; Press $e 'impor'
  Check 'it works with the Chinese menus' (Hint) 'tant'
  Send-Cmd $EN

  # The second pane of the same file.
  Set-Text $e "First line`r`nThis is "; End-Sel $e; Warm $e; Set-Sel $e 3
  Cmd $main $SPLIT_TABS
  $clone = [Ac]::Edits($main) | Where-Object { $_ -ne $e -and (Text $_) -eq (Text $e) } | Select-Object -First 1
  End-Sel $clone; Press $clone 'impor'
  Check 'the second pane shows it' (Hint) 'tant'
  Tab $clone
  Check 'Tab takes it in the second pane' "$(Text $clone)|$(Sel $clone)" "First line`r`nThis is important |30-30"
  Check 'and the first pane follows' "$(Text $e)|$(Sel $e)" "First line`r`nThis is important |3-3"
  Send-Cmd $UNDO
  Check 'one undo takes it back in both' "$((Text $e) -ceq (Text $clone))|$(Text $e)" "True|First line`r`nThis is impor"
  Cmd $main $SPLIT_OFF

  # Vim: insert mode only.
  Set-Text $e 'This is '; End-Sel $e; Warm $e; Send-Cmd $VIM; Press $e 'Aimpor'
  Check 'it shows in Vim insert mode' (Hint) 'tant'
  Esc $e
  Check 'Esc hides it and leaves insert mode' "$(Hint)|$(Text $e)" '|This is impor'
  Press $e 'hl'
  Check 'and a Vim command shows nothing' "$(Hint)|$(Text $e)" '|This is impor'
  Send-Cmd $VIM_OFF
  Stop-App

  # Other tabs: their words, but never a secret.
  $a = File 'a.txt' "We met the people of Quuxford in spring.`r`nThen Quuxford sent us a long letter.`r`nAll of Quuxford came to see it.`r`nwifi: qvilterbosh`r`nThe word is qvilterbosh and qvilterbosh and qvilterbosh.`r`n"
  $v = File '.env' "NAME=Zqorbidas`r`nOTHER=Zqorbidas`r`nTHIRD=Zqorbidas`r`n"
  $r1 = File 'one.rs' "fn parse_header(b: u8) {}`r`n"
  $r2 = File 'two.rs' "fn main() {}`r`n"
  $b = File 'b.txt' "Hello.`r`n"
  Start-App $a
  foreach ($f in $v, $r1, $b) { [Ipc]::Open($main, $f) }
  $e = [Q]::VisibleEdit($main); End-Sel $e; Warm $e
  Press $e 'We saw Quux'
  Check 'a word of another tab shows' (Hint) 'ford'
  Press $e ' and qvilterb'
  Check 'a password of another tab does not' (Hint) ''
  Press $e ' and Zqorb'
  Check 'nothing from a .env file' (Hint) ''
  Press $e ' and parse_he'
  Check 'nothing from a code file in a text file' (Hint) ''
  [Ipc]::Open($main, $r2)
  $e = [Q]::VisibleEdit($main); End-Sel $e; Warm $e
  Press $e 'let x = parse_he'
  Check 'a function of another file of the same language shows' (Hint) 'ader'
  Tab $e
  Check 'Tab types no space in a code file' ((Text $e).EndsWith('let x = parse_header')) $true
  Press $e '; impor'
  Check 'no English words in a code file' (Hint) ''
  Stop-App

  Start-App $v; End-Sel $e; Warm $e
  Press $e 'NAME=Zqorb'
  Check 'no hint in a .env file' (Hint) ''
  Stop-App
  $bin = Join-Path $Dir 'data.bin'; [IO.File]::WriteAllBytes($bin, [byte[]](0..255))
  Start-App $bin; Press $e 'impor'
  Check 'no hint in a read-only tab' (Hint) ''
  Stop-App

  # The live Markdown split.
  $md = File 'live.md' "# Title`r`n`r`nSome text here.`r`n"
  Start-App $md; Cmd $main $SPLIT_MD; $e = [Ac]::Edits($main) | Where-Object { (Text $_) -like '# Title*' } | Select-Object -First 1
  End-Sel $e; Warm $e; Press $e 'This is impor'
  Check 'beside the live preview it shows' (Hint) 'tant'
  Tab $e
  Check 'and Tab takes it' ((Text $e).EndsWith('This is important ')) $true
  [void][Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero); [void]$p.WaitForExit(3000); Stop-App

  if ($ShotDir) {
    New-Item -ItemType Directory -Force $ShotDir | Out-Null
    $s = File 'letter.txt' "Dear Anna,`r`n`r`nThank you for the photos of Zanzibar. The beach looks wonderful.`r`n`r`n"
    Start-App $s; End-Sel $e; Warm $e
    Press $e 'We are planning a trip in the spring. It would be impor'
    foreach ($theme in 'dark', 'light') {
      if ($theme -eq 'light') { Send-Cmd $DARK; Start-Sleep -Milliseconds 400 }
      Snap $main (Join-Path $ShotDir "hint-$theme.png"); Crop-ToFrame $main (Join-Path $ShotDir "hint-$theme.png")
      Check "the gray text shows in the $theme picture" (Hint) 'tant'
    }
    Stop-App
  }

  if ($Perf) {
    $big = File 'big.txt' (((Get-Content -Raw (Join-Path $PSScriptRoot '..\fixtures\autocomplete\emma.txt')) * 32).Substring(0, 500000) + "`r`n")
    Start-App $big
    if ((Get-Item $TestKey).GetValue('fWrap') -eq 0) { Send-Cmd $WRAP; $e = [Q]::VisibleEdit($main) }
    $words = 'important question about something wonderful together because everything '
    $sum = @{ 'on shown' = @(); 'off shown' = @(); 'on other' = @(); 'off other' = @() }
    $before = (Get-Process -Id $p.Id).PrivateMemorySize64; $kept = $null; $at = @{}
    foreach ($round in 1..4) {
      foreach ($on in 'on', 'off') {
        End-Sel $e; if ($on -eq 'on') { Warm $e }
        if (-not $kept) { $kept = "INFO words kept: $([int]([Q]::SendMessageW($main, 0x8000 + 76, [IntPtr]1, [IntPtr]::Zero).ToInt64() / 1KB)) KB, private memory +$([int](((Get-Process -Id $p.Id).PrivateMemorySize64 - $before) / 1KB)) KB"; $kept }
        # A key that finds, moves or takes away the gray text, against the same key with it off.
        for ($i = 0; $i -lt $words.Length; $i++) {
          $was = if ($on -eq 'on') { Hint } else { '' }
          $t = [Ac]::Keys($e, $words[$i])[0]
          if ($on -eq 'on') { $at[$i] = if ($was -or (Hint)) { 'shown' } else { 'other' } }
          $sum["$on $($at[$i])"] += $t
        }
        Send-Cmd $AUTO
      }
    }
    foreach ($k in 'shown', 'other') {
      $m = foreach ($on in 'on', 'off') { $t = @($sum["$on $k"] | Sort-Object); $t[[int][math]::Floor($t.Count / 2)]; $t[[int][math]::Floor($t.Count * 0.9)] }
      "INFO keys with gray text ($k, $($sum["on $k"].Count)): median $([math]::Round($m[0], 2)) ms on, $([math]::Round($m[2], 2)) ms off; 90 % $([math]::Round($m[1], 2)) on, $([math]::Round($m[3], 2)) off"
      Check "a key ($k) in 500 KB costs under 1 ms more" (($m[0] - $m[2]) -lt 1) $true
    }
    Stop-App
  }
} finally {
  Stop-App
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
