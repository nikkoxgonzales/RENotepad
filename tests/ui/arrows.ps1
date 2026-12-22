# View > Show arrows (src/arrows.rs, paint_arrows) in the real exe, by the editor's
# pixels (BitBlt from its DC): each typed arrow is drawn in its own cells and
# nothing else moves; the caret and the selection show it as typed; paste, typing
# and scrolling leave the same pixels as a full repaint; --> stays typed in .md and
# .html; syntax colors, light mode, zoom, word wrap, a tab before the arrow and
# split view; the saved bytes and the copied text do not change; zh-CN label; fShowArrows.
# The window is a ghost: 1/255 opaque, click-through, never activated. The
# clipboard gets its text, files or picture back after the copy check.
# Usage: pwsh tests/ui/arrows.ps1 [-Exe target\release\RENotepad.exe] [-Shots <folder>]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$Shots = '')
. "$PSScriptRoot\lib.ps1"
$script:failed = $false
$Exe = (Resolve-Path $Exe).Path
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Ar {
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool InvalidateRect(IntPtr h, IntPtr r, bool erase);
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
  [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr m);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetMenuStringW(IntPtr m, uint i, StringBuilder s, int n, uint f);
  delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, P cb, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
  public static IntPtr[] VisibleEdits(IntPtr main) {
    var list = new System.Collections.ArrayList();
    EnumChildWindows(main, (h, l) => { var c = new StringBuilder(64); GetClassNameW(h, c, 64);
      if (c.ToString() == "Edit" && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0) list.Add(h); return true; }, IntPtr.Zero);
    return (IntPtr[])list.ToArray(typeof(IntPtr));
  }
  public static int Width;
  public static int[] Grab(IntPtr e) {
    int[] rc = new int[4]; GetClientRect(e, rc); int w = rc[2], h = rc[3]; Width = w;
    IntPtr wdc = GetDC(e), mdc = CreateCompatibleDC(wdc), bits;
    int[] bmi = new int[11]; bmi[0] = 40; bmi[1] = w; bmi[2] = -h; bmi[3] = 1 | (32 << 16);
    IntPtr bmp = CreateDIBSection(mdc, bmi, 0, out bits, IntPtr.Zero, 0); SelectObject(mdc, bmp);
    BitBlt(mdc, 0, 0, w, h, wdc, 0, 0, 0x00CC0020); GdiFlush();
    int[] px = new int[w * h]; Marshal.Copy(bits, px, 0, px.Length);
    DeleteDC(mdc); DeleteObject(bmp); ReleaseDC(e, wdc);
    return px;
  }
  static bool Off(int a, int b) { // more than 4 in a channel: see editorconfig_whitespace.ps1
    return Math.Abs((a & 255) - (b & 255)) > 4 || Math.Abs((a >> 8 & 255) - (b >> 8 & 255)) > 4 || Math.Abs((a >> 16 & 255) - (b >> 16 & 255)) > 4;
  }
  // Different pixels in [x0,x1) x [y0,y1), without the caret's columns.
  public static int Diff(int[] a, int[] b, int x0, int y0, int x1, int y1, int caret) {
    int n = 0, w = Width;
    if (a.Length != b.Length) return -1;
    for (int y = Math.Max(0, y0); y < Math.Min(a.Length / w, y1); y++) for (int x = Math.Max(0, x0); x < Math.Min(w, x1); x++)
      if (Math.Abs(x - caret) > 1 && Off(a[y * w + x], b[y * w + x])) n++;
    return n;
  }
  // The box of the different pixels: x0, y0, x1, y1.
  public static int[] Box(int[] a, int[] b, int caret) {
    int[] r = { 99999, 99999, -1, -1 };
    for (int i = 0; i < a.Length; i++) if (Math.Abs(i % Width - caret) > 1 && Off(a[i], b[i])) { int x = i % Width, y = i / Width; r[0] = Math.Min(r[0], x); r[1] = Math.Min(r[1], y); r[2] = Math.Max(r[2], x); r[3] = Math.Max(r[3], y); }
    return r;
  }
  public static int Near(int[] a, int x0, int y0, int x1, int y1, int rgb) {
    int n = 0;
    for (int y = y0; y < y1; y++) for (int x = x0; x < x1; x++) if (!Off(a[y * Width + x], rgb)) n++;
    return n;
  }
}
'@
$SAVE = 4; $WRAP = 32; $ZOOM_IN = 40; $ZOOM_RESET = 42; $DARK = 44; $SYNTAX = 59; $LANG_EN = 78; $LANG_ZH = 79; $SPLIT_TABS = 81; $SPLIT_OFF = 82; $ARROWS = 169
$Dir = Join-Path $env:TEMP "renotepad-arrows-$PID"
New-Item -ItemType Directory -Force $Dir | Out-Null
if ($Shots) { New-Item -ItemType Directory -Force $Shots | Out-Null }
$All = '->', '<-', '=>', '<->', '<=>', '-->', '<--', '==>', '<==>'

function Send($m, $w, $l) { [void][Ar]::SendMessageW($e, $m, [IntPtr]$w, [IntPtr]$l) }
function SendCmd($id) { [void][Q]::SendMessageW($main, $WM_COMMAND, [IntPtr]$id, [IntPtr]::Zero); Start-Sleep -Milliseconds 200 }
function Pos($ed, $i) { $r = [Ar]::SendMessageW($ed, 0xD6, [IntPtr]$i, [IntPtr]::Zero).ToInt64(); foreach ($v in ($r -band 0xFFFF), (($r -shr 16) -band 0xFFFF)) { [int]$(if ($v -ge 0x8000) { $v - 0x10000 } else { $v }) } }
function CaretX($ed) { $i = [Ar]::SendMessageW($ed, 0x1512, [IntPtr]0, [IntPtr]0); (Pos $ed $i)[0] }
function Paint($ed) { [void][Ar]::InvalidateRect($ed, [IntPtr]::Zero, $true); [void][Ar]::UpdateWindow($ed); Start-Sleep -Milliseconds 60; [void][Ar]::UpdateWindow($ed); , [Ar]::Grab($ed) }
function Start-App($file) {
  $script:p = Start-Process $Exe -ArgumentList "`"$file`"" -WindowStyle Hidden -PassThru
  $script:main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 400
  Show-Ghost $main
  $script:e = [Q]::VisibleEdit($main)
}
function Stop-App {
  if (-not $p -or $p.HasExited) { return }
  foreach ($x in [Ar]::VisibleEdits($main)) { [void][Q]::SendMessageW($x, 0xB9, [IntPtr]0, [IntPtr]0) }
  [void][Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
  if (-not $p.WaitForExit(5000)) { Stop-Process -Id $p.Id -Force }
}
function File($name, $text) { $f = Join-Path $Dir $name; [IO.File]::WriteAllText($f, $text); $f }
function Shot-Main($name) { if ($Shots) { $f = Join-Path $Shots $name; Snap $main $f; Crop-ToFrame $main $f; "SHOT $f" } }
# The pixels with Show arrows on and off.
function OnOff($ed) { $on = Paint $ed; SendCmd $ARROWS; $off = Paint $ed; SendCmd $ARROWS; [void](Paint $ed); [pscustomobject]@{ On = $on; Off = $off; Caret = (CaretX $ed) } }
function Cell($ed, $i, $n) { $a = Pos $ed $i; $b = Pos $ed ($i + $n); $l = (Pos $ed ([Ar]::SendMessageW($ed, 0xBB, [IntPtr]1, [IntPtr]0)))[1] - (Pos $ed 0)[1]; @($a[0], $a[1], $b[0], ($a[1] + $l)) }
function InCell($s, $c) { [Ar]::Diff($s.On, $s.Off, $c[0], $c[1], $c[2], $c[3], $s.Caret) }
function Total($s) { [Ar]::Diff($s.On, $s.Off, 0, 0, 99999, 99999, $s.Caret) }
# Each (index, length) is drawn, and no other pixel changes.
function Check-Drawn($name, $ed, $cells) {
  $s = OnOff $ed; $sum = 0; $bare = @()
  foreach ($c in $cells) { $d = InCell $s (Cell $ed $c[0] $c[1]); $sum += $d; if ($d -le 0) { $bare += $c[0] } }
  Check "$name : each arrow is drawn" ($bare -join ',') ''
  Check "$name : nothing else changes" ((Total $s) - $sum) 0
}
function Check-Typed($name, $ed) { Check "$name : stays as typed" (Total (OnOff $ed)) 0 }
# What an action left on the screen equals a full repaint.
function Same($name) {
  [void][Ar]::UpdateWindow($e); Start-Sleep -Milliseconds 60; $a = [Ar]::Grab($e); $b = Paint $e
  Check "$name : the pixels equal a full repaint" ([Ar]::Diff($a, $b, 0, 0, 99999, 99999, (CaretX $e))) 0
}
function Caret($i, $j = $i) { Send 0xB1 $i $j }

$Text = "start of the text`r`na -> b <- c => d <-> e <=> f`r`ng --> h <-- i ==> j <==> k`r`nx <= y >= z ---> q <!-- r >=> s`r`n`tt -> u`r`nend"
$cells = foreach ($x in $All) { , @($Text.IndexOf(" $x ") + 1; $x.Length) }
$cells += , @($Text.LastIndexOf('->'); 2)
$one = $Text.IndexOf('->')
try {
  # ---- 1. A plain .txt, dark.
  Start-App (File 'plain.txt' $Text)
  Check-Drawn 'dark' $e $cells
  Shot-Main 'arrows-dark.png'
  # The caret at each edge and inside: typed. One step away: an arrow again.
  foreach ($i in 0..2) { Caret ($one + $i); $s = OnOff $e; Check "caret at $i of -> : typed" (InCell $s (Cell $e $one 2)) 0 }
  foreach ($i in -1, 3) { Caret ($one + $i); $s = OnOff $e; Check "caret at $i of -> : drawn" ((InCell $s (Cell $e $one 2)) -gt 0) $true }
  Caret ($one + 1); Shot-Main 'arrows-caret.png'
  Caret ($one - 1)
  foreach ($k in 1..5) { Send 0x100 0x27 1; Same "Right key $k over the arrow" }
  foreach ($k in 1..3) { Send 0x100 0x25 1; Same "Left key $k over the arrow" }
  $c3 = $cells[7]; Caret $c3[0]; Same 'a jump to an arrow on another line'; Caret 0; Same 'and away from it'
  Caret ($one - 1) ($one + 1); $s = OnOff $e; Check 'a selection that touches the arrow: typed' (InCell $s (Cell $e $one 2)) 0
  Same 'a selection over half the arrow'; Caret 0; Same 'the selection gone'

  # ---- 2. Copy, and the text.
  $had = [Windows.Forms.Clipboard]::GetDataObject(); $back = $null
  if ($had) { foreach ($f in 'UnicodeText', 'FileDrop', 'Bitmap', 'HTML Format', 'Rich Text Format') { if ($had.GetDataPresent($f)) { if (-not $back) { $back = New-Object Windows.Forms.DataObject }; $back.SetData($f, $had.GetData($f)) } } }
  Caret 0 -1; Send 0x301 0 0; Start-Sleep -Milliseconds 200 # WM_COPY
  $got = [Windows.Forms.Clipboard]::GetText()
  if ($back) { [Windows.Forms.Clipboard]::SetDataObject($back, $true) } else { [Windows.Forms.Clipboard]::Clear() }
  Check 'the copied text has the typed characters' $got $Text
  Caret 0
  Check 'the editor text is unchanged' (Text $e) $Text
  Check 'the tab is not modified' ([int][Ar]::SendMessageW($e, 0xB8, [IntPtr]0, [IntPtr]0)) 0

  # ---- 3. Light, zoom, wrap.
  SendCmd $DARK; Check-Drawn 'light' $e $cells; Shot-Main 'arrows-light.png'; SendCmd $DARK
  $s = OnOff $e; $b1 = [Ar]::Box($s.On, $s.Off, $s.Caret)
  foreach ($k in 1..5) { SendCmd $ZOOM_IN }
  $s = OnOff $e; $b2 = [Ar]::Box($s.On, $s.Off, $s.Caret)
  # EM_POSFROMCHAR from this process does not follow the zoom: compare the boxes.
  # Whole pixels for a character (8 to 13 at 96 DPI), so the factor is near 1.5, not on it.
  $r = ($b2[2] - 16) / ($b1[2] - 16)
  Check "zoom 150%: the arrows move with the text (x$([math]::Round($r, 2)))" ($r -gt 1.4 -and $r -lt 1.7) $true
  Same 'zoom 150%'; Shot-Main 'arrows-zoom.png'
  SendCmd $ZOOM_RESET
  SendCmd $WRAP; $e = [Q]::VisibleEdit($main)
  Check-Drawn 'word wrap' $e $cells
  SendCmd $WRAP; $e = [Q]::VisibleEdit($main)

  # ---- 4. Split view: both editors, each with its own caret.
  SendCmd $SPLIT_TABS; Start-Sleep -Milliseconds 400
  $eds = [Ar]::VisibleEdits($main)
  Check 'split view shows two editors' $eds.Count 2
  foreach ($k in 0..($eds.Count - 1)) { Check-Drawn "split editor $k" $eds[$k] $cells }
  foreach ($k in 0..($eds.Count - 1)) {
    $e = $eds[$k]; Caret ($one + 1); Same "split editor $k, caret on the arrow"
    $s = OnOff $e; Check "split editor $k, caret on the arrow: typed" (InCell $s (Cell $e $one 2)) 0
    if ($k -eq 0) { Shot-Main 'arrows-split.png' }
    Caret 0; Same "split editor $k, caret away"
  }
  SendCmd $SPLIT_OFF; Start-Sleep -Milliseconds 300; $e = [Q]::VisibleEdit($main)

  # ---- 5. Save keeps the typed characters.
  Caret 0; Send 0x102 ([int][char]'Z') 1; SendCmd $SAVE
  Check 'the saved bytes are the typed characters' ([Convert]::ToHexString([IO.File]::ReadAllBytes((Join-Path $Dir 'plain.txt')))) ([Convert]::ToHexString([Text.Encoding]::UTF8.GetBytes("Z$Text")))
  Stop-App

  # ---- 6. The first arrow comes into view: typed, pasted, scrolled, by a key.
  $Lines = (1..200 | ForEach-Object { if ($_ % 60) { "line $_ of the text" } else { "line $_ -> here" } }) -join "`r`n"
  Start-App (File 'long.txt' $Lines)
  Check-Typed 'no arrow in view' $e
  Caret 4; foreach ($c in ' -> x'.ToCharArray()) { Send 0x102 ([int]$c) 1 }
  Same 'an arrow typed in a plain file'
  Check-Drawn 'an arrow typed in a plain file' $e @(, @(5; 2))
  Caret ((Text $e).IndexOf('line 2 ') + 6)
  foreach ($c in 'a-> b'.ToCharArray()) { Send 0x102 ([int]$c) 1; Same "typed '$c' under a line with an arrow" }
  Send 0x102 ([int][char]'W') 1; foreach ($k in 1..140) { Send 0x102 ([int][char]'w') 1 }; Same 'typing past the right edge with an arrow in view'
  Caret 0; Send 0xB7 0 0; Same 'and back'
  $x = (Text $e).IndexOf('a-> bW'); Caret $x ($x + 146); Type-Text $e ''; Caret 9
  Send 0x102 8 1; Send 0x102 8 1; Send 0x102 8 1; Same 'Backspace into the arrow'
  Caret 0 ((Text $e).IndexOf(' 1 of')); Type-Text $e 'line'; Same 'the arrow deleted'; Check-Typed 'the arrow deleted' $e
  Caret 0; Type-Text $e "p => q`r`n"; Same 'an arrow pasted'; Check-Drawn 'an arrow pasted' $e @(, @(2; 2))
  Caret 0 8; Type-Text $e ''
  foreach ($k in 1..12) { Send 0x115 1 0; if ($k % 4 -eq 0) { Same "scroll line $k" } } # WM_VSCROLL SB_LINEDOWN
  while ([Ar]::SendMessageW($e, 0xCE, [IntPtr]0, [IntPtr]0).ToInt32() -lt 45) { Send 0x115 1 0 }
  Same 'an arrow scrolled into view'
  $s = OnOff $e; Check 'the scrolled arrow is drawn' ((Total $s) -gt 0) $true
  Caret 0; Send 0xB7 0 0; foreach ($k in 1..3) { Send 0x100 0x22 1; Same "Page Down $k" } # VK_NEXT
  Stop-App

  # ---- 7. --> ends a comment in .md and .html.
  foreach ($n in 'c.md', 'c.html') {
    $t = "top`r`n<!-- note -->`r`na -> b"
    Start-App (File $n $t)
    Check-Drawn "$n : only ->, not -->" $e @(, @($t.IndexOf('-> b'); 2))
    Stop-App
  }

  # ---- 8. Syntax colors: the arrow has the color of its text, and works with colors off.
  $t = "{`r`n  `"key`": `"in -> out`"`r`n}"; $at = $t.IndexOf('->')
  Start-App (File 'c.json' $t)
  Check-Drawn 'json, colors on' $e @(, @($at; 2))
  $c = Cell $e $at 2; $px = Paint $e
  Check 'json: the arrow has the string color' ([Ar]::Near($px, $c[0], $c[1], $c[2], $c[3], 0xA5D6FF) -gt 0) $true
  SendCmd $SYNTAX
  Check-Drawn 'json, colors off' $e @(, @($at; 2))
  $px = Paint $e
  Check 'json, colors off: no string color' ([Ar]::Near($px, $c[0], $c[1], $c[2], $c[3], 0xA5D6FF)) 0
  SendCmd $SYNTAX

  # ---- 9. The menu item: zh-CN label, and the setting is saved.
  SendCmd $LANG_ZH
  [void][Q]::PostMessageW($main, 0x112, [IntPtr]0xF100, [IntPtr][int][char]'v'); Start-Sleep -Milliseconds 500 # Alt+V
  $pop = [Q]::Top($p.Id, '#32768', [NullString]::Value); $m = [Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero)
  $sb = New-Object Text.StringBuilder 128; [void][Ar]::GetMenuStringW($m, $ARROWS, $sb, 128, 0)
  [void][Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 300
  Check 'zh-CN label' $sb.ToString() '显示箭头(&A)'
  SendCmd $LANG_EN; SendCmd $ARROWS
  Stop-App
  Check 'fShowArrows 0 is saved' (Get-ItemProperty $TestKey -ErrorAction SilentlyContinue).fShowArrows 0
  Start-App (File 'off.txt' 'x a -> b')
  $off = Paint $e; SendCmd $ARROWS; $on = Paint $e
  Check 'the next start keeps it off' ([Ar]::Diff($on, $off, 0, 0, 99999, 99999, (CaretX $e)) -gt 0) $true
  Stop-App
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
