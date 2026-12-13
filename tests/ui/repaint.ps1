# How much of a colored editor each action repaints, and whether a frame ever
# shows a text line bare. Word wrap on, dark, a tall ghost window, a .json with
# long lines that wrap. Before an action the script fills the editor's pixels
# with a marker color through its own DC; after it, each pixel that lost the
# marker is one that the app painted. A scroll moves the marked pixels, so only
# the new lines lose it. The caret is a 1 px column and does not count.
# Fails against 0.12.0: an arrow key repainted 4 lines, a typed key with word
# wrap on repainted to the bottom, a drag step repainted the whole selection, a
# key that scrolled one line repainted the view, and each colored paint erased
# its band on the screen 1 to 7 ms before the text came.
# Usage: pwsh tests/ui/repaint.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
$script:failed = $false
$Exe = (Resolve-Path $Exe).Path
$Dir = Join-Path $env:TEMP 'renotepad-repaint'
New-Item -ItemType Directory -Force $Dir | Out-Null
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Threading;
public static class Rp {
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool InvalidateRect(IntPtr h, IntPtr r, bool erase);
  [DllImport("user32.dll")] public static extern bool UpdateWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, int[] p);
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h, IntPtr dc);
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, int[] r);
  [DllImport("user32.dll")] static extern int FillRect(IntPtr dc, int[] r, IntPtr br);
  [DllImport("gdi32.dll")] static extern IntPtr CreateSolidBrush(int c);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
  [DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr dc, int[] bmi, uint usage, out IntPtr bits, IntPtr sec, uint off);
  [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc, IntPtr o);
  [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr o);
  [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint rop);
  [DllImport("gdi32.dll")] static extern bool GdiFlush();
  // The caret rectangle of the window's thread, as the system shows it.
  [StructLayout(LayoutKind.Sequential)] struct GTI { public int cb, flags; public IntPtr act, foc, cap, menu, move, caret; public int l, t, r, b; }
  [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint tid, ref GTI g);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  public static string Caret(IntPtr e) { uint p; var g = new GTI(); g.cb = Marshal.SizeOf(g); GetGUIThreadInfo(GetWindowThreadProcessId(e, out p), ref g); return g.l + "," + g.t; }
  public const int MarkColor = 0xFF00FF;
  public static int Width;
  public static void Mark(IntPtr e) {
    int[] rc = new int[4]; GetClientRect(e, rc);
    IntPtr dc = GetDC(e), br = CreateSolidBrush(0xFF00FF);
    FillRect(dc, rc, br); GdiFlush(); DeleteObject(br); ReleaseDC(e, dc);
  }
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
  // Pixel rows with more than 3 pixels that lost the marker (the caret is 1 px wide).
  public static int Rows(int[] px, int w) {
    int rows = 0;
    for (int y = 0; y < px.Length / w; y++) { int n = 0; for (int x = 0; x < w; x++) if ((px[y * w + x] & 0xFFFFFF) != MarkColor) n++; if (n > 3) rows++; }
    return rows;
  }
  public static int Pixels(int[] px) { int n = 0; foreach (int p in px) if ((p & 0xFFFFFF) != MarkColor) n++; return n; }
  public static int Diff(int[] a, int[] b) {
    if (a.Length != b.Length) return -1;
    int n = 0; for (int i = 0; i < a.Length; i++) if ((a[i] & 0xFFFFFF) != (b[i] & 0xFFFFFF)) n++; return n;
  }
  // Samples one text line on another thread while messages go in. A sample
  // with no pixel off the background shows the line bare.
  static volatile bool stop;
  public static int Samples, Bare;
  static void Sample(IntPtr e, int y, int h, int w, int bg) {
    IntPtr wdc = GetDC(e), mdc = CreateCompatibleDC(wdc), bits;
    int[] bmi = new int[11]; bmi[0] = 40; bmi[1] = w; bmi[2] = -h; bmi[3] = 1 | (32 << 16);
    IntPtr bmp = CreateDIBSection(mdc, bmi, 0, out bits, IntPtr.Zero, 0); SelectObject(mdc, bmp);
    int[] px = new int[w * h];
    while (!stop) {
      BitBlt(mdc, 0, 0, w, h, wdc, 0, y, 0x00CC0020); GdiFlush();
      Marshal.Copy(bits, px, 0, px.Length);
      bool text = false; foreach (int p in px) if ((p & 0xFFFFFF) != bg) { text = true; break; }
      Samples++; if (!text) Bare++;
    }
    DeleteDC(mdc); DeleteObject(bmp); ReleaseDC(e, wdc);
  }
  public static void Watch(IntPtr e, int y, int h, int w, int bg, uint msg, int[] wparams) {
    stop = false; Samples = 0; Bare = 0;
    var t = new Thread(() => Sample(e, y, h, w, bg)); t.Start();
    Thread.Sleep(20);
    foreach (int wp in wparams) { SendMessageW(e, msg, (IntPtr)wp, (IntPtr)1); Thread.Sleep(6); }
    Thread.Sleep(20);
    stop = true; t.Join();
  }
}
'@
function Send($m, $w, $l) { [void][Rp]::SendMessageW($e, $m, [IntPtr]$w, [IntPtr]$l) }
function Settle { [void][Rp]::UpdateWindow($e); Start-Sleep -Milliseconds 40; [void][Rp]::UpdateWindow($e); Start-Sleep -Milliseconds 40 }
function Key($vk) { Send 0x100 $vk 1; Settle; Send 0x101 $vk 0xC0000001; Settle }
function Caret-At($i) { Send 0xB1 $i $i; Send 0xB7 0 0; Settle }
function Line-Of($i) { [int][Rp]::SendMessageW($e, 0xC9, [IntPtr]$i, [IntPtr]::Zero) } # EM_LINEFROMCHAR
function Start-Of($l) { [int][Rp]::SendMessageW($e, 0xBB, [IntPtr]$l, [IntPtr]::Zero) } # EM_LINEINDEX
function First { [int][Rp]::SendMessageW($e, 0xCE, [IntPtr]0, [IntPtr]::Zero) } # EM_GETFIRSTVISIBLELINE
function Y-Of($i) { $r = [long][Rp]::SendMessageW($e, 0xD6, [IntPtr]$i, [IntPtr]::Zero); [int][int16](($r -shr 16) -band 0xFFFF) } # EM_POSFROMCHAR
function Painted { Settle; $px = [Rp]::Grab($e); [pscustomobject]@{ Rows = [Rp]::Rows($px, [Rp]::Width); Pixels = [Rp]::Pixels($px) } }
# The pixels now equal a full repaint: no stale outline, caret or text is left.
function Same($label) {
  Start-Sleep -Milliseconds 200
  $pa = [Rp]::Grab($e)
  [void][Rp]::InvalidateRect($e, [IntPtr]::Zero, $true); [void][Rp]::UpdateWindow($e)
  Start-Sleep -Milliseconds 200
  $pb = [Rp]::Grab($e)
  Check $label ([Rp]::Diff($pa, $pb)) 0
}

$desc = 'lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo'
$sb = New-Object Text.StringBuilder
[void]$sb.Append("{`r`n  `"items`": [`r`n")
for ($i = 0; $i -lt 60; $i++) {
  [void]$sb.Append("    {`r`n      `"id`": $i,`r`n      `"name`": `"user_$i`",`r`n      `"description`": `"$desc`",`r`n      `"nested`": { `"a`": [1, 2, 3], `"b`": null }`r`n    },`r`n")
}
[void]$sb.Append("    {}`r`n  ]`r`n}`r`n")
$Json = $sb.ToString()
$f = Join-Path $Dir 'tall.json'
[IO.File]::WriteAllText($f, $Json)
New-Item $TestKey -Force | Out-Null
Set-ItemProperty $TestKey fWrap 1 -Type DWord
Set-ItemProperty $TestKey fDarkMode 1 -Type DWord
Set-ItemProperty $TestKey fCheckUpdates 0 -Type DWord
try {
  $p = Start-Process $Exe -ArgumentList "`"$f`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
  Show-Ghost $main 1000 1040
  $e = [Q]::VisibleEdit($main)
  # The control makes its caret and sends caret events, as when it has the focus.
  Send 0x7 0 0
  Start-Sleep -Milliseconds 300
  $lh = (Y-Of (Start-Of 1)) - (Y-Of 0)
  Check 'the editor has lines of a known height' ($lh -gt 8) $true

  # Each case runs twice: once over the marker, to count what it repaints,
  # and once more from a clean screen, to compare with a full repaint.
  function Case($name, $limit, [scriptblock]$setup, [scriptblock]$act) {
    & $setup; [Rp]::Mark($e); & $act
    $r = Painted
    "  $($name): $($r.Rows) rows repainted"
    Check "$name (rows <= $limit)" ($r.Rows -le $limit) $true
    [void][Rp]::InvalidateRect($e, [IntPtr]::Zero, $true); Settle
    & $setup; & $act
    Same "$name, then the pixels equal a full repaint"
  }
  $rc = New-Object int[] 4; [void][Q]::GetClientRect($e, $rc)
  $top = Y-Of (Start-Of (First))
  $rows = [int][math]::Floor(($rc[3] - $top) / $lh)

  # An arrow key in a word, with no bracket near: no text pixel changes.
  Case 'arrow keys with no bracket near repaint nothing' 0 { Caret-At ($Json.IndexOf('user_3') + 1) } { foreach ($k in 1..4) { Key 0x27 } }
  # An arrow key next to a bracket repaints only the outline cells.
  Case 'arrow keys over a bracket repaint only the outline cells' $lh { Caret-At ($Json.IndexOf('[1, 2', $Json.IndexOf('user_3'))) } { Key 0x27; Key 0x27 }
  # A typed character with word wrap on repaints its lines, not to the bottom.
  # Each types in front of the text that it searches for, so a second run finds it.
  Case 'a typed key with word wrap on repaints its lines' (4 * $lh) { Caret-At ((Text $e).IndexOf('user_2')) } { Send 0x102 ([int][char]'x') 1 }
  # A typed character in a long wrapped line repaints that paragraph only.
  Case 'a typed key in a wrapped paragraph repaints the paragraph' (6 * $lh) { $t = Text $e; Caret-At ($t.IndexOf('consectetur', $t.IndexOf('user_4'))) } { Send 0x102 ([int][char]'x') 1 }
  # A drag that grows the selection by one line repaints about one line.
  $y0 = $top + 3 * $lh + 4; $y1 = $top + 20 * $lh + 4; $y2 = $y1 + $lh
  Case 'a drag step repaints the line it adds, not the selection' (2 * $lh) {
    Caret-At 0; Send 0x201 1 (($y0 -shl 16) -bor 60); Settle; Send 0x200 1 (($y1 -shl 16) -bor 90); Settle
  } { Send 0x200 1 (($y2 -shl 16) -bor 90); Settle; Send 0x202 0 (($y2 -shl 16) -bor 90) }
  # Keys that scroll by one line move the pixels and paint the new lines.
  $script:scrolled = $false
  Case 'keys that scroll repaint the new lines, not the view' (5 * $lh) {
    Caret-At 0; Caret-At (Start-Of ((First) + $rows - 1)); $script:f0 = First
  } { Key 0x28; Key 0x28; Key 0x28; $script:scrolled = (First) -gt $script:f0 }
  Check 'the view scrolled' $script:scrolled $true

  # The caret ends where the control puts it in a full repaint: with redraw
  # off the control does not move it, so the app places it.
  function Caret-Case($label, [scriptblock]$act) {
    & $act; Start-Sleep -Milliseconds 150
    $a = [Rp]::Caret($e)
    [void][Rp]::InvalidateRect($e, [IntPtr]::Zero, $true); Settle
    Check "the caret after $label is where a full repaint puts it" $a ([Rp]::Caret($e))
  }
  $len = [int][Rp]::SendMessageW($e, 0x0E, [IntPtr]0, [IntPtr]::Zero)
  Caret-Case 'a move to the end of the text' { Send 0xB1 $len $len }
  Caret-Case 'a move into the text' { Send 0xB1 40 40 }
  Caret-Case 'a right-to-left selection' { Send 0xB1 90 50 }
  $t = Text $e; $w = $t.IndexOf('lorem')
  Caret-Case 'End on a wrapped line (a wrap point)' { Caret-At ($w + 2); Key 0x23 }
  Caret-Case 'a click' { Send 0x201 1 ((($top + 2 * $lh + 4) -shl 16) -bor 300); Send 0x202 0 ((($top + 2 * $lh + 4) -shl 16) -bor 300) }
  # A caret set on the line just below the view with no scroll: a full repaint parks it off the
  # screen. Placed at its line, it showed under the last line of the view.
  Caret-Case 'a move below the view with no scroll' { Caret-At 0; Caret-At ((Start-Of 10) + 3); $i = (Start-Of ((First) + $rows + 1)) + 5; Send 0xB1 $i $i }

  # While the control holds the capture, the system's own mouse moves carry no
  # MK_LBUTTON and still extend the selection. Unquieted, the control drew the
  # change plain: the characters before the anchor lost their key color.
  Caret-At 0
  $k = (Text $e).IndexOf('"description"') + 3
  $r = [long][Rp]::SendMessageW($e, 0xD6, [IntPtr]$k, [IntPtr]::Zero)
  $kx = [int][int16]($r -band 0xFFFF); $ky = [int][int16](($r -shr 16) -band 0xFFFF) + 4
  Send 0x201 1 (($ky -shl 16) -bor $kx); Settle
  Send 0x200 0 ((($ky + 5 * $lh) -shl 16) -bor 200); Settle
  $s = Sel $e
  Check 'a move with no button flag during a drag extends the selection' ($s -ne "$k-$k") $true
  Same 'a drag from inside a key with a move that has no button flag, then the pixels equal a full repaint'
  Send 0x202 0 ((($ky + 5 * $lh) -shl 16) -bor 200); Settle

  # A paint that was pending when a key came in still happens: the key
  # paints all of it, so no marked pixel is left.
  Caret-At ((Text $e).IndexOf('user_6'))
  [Rp]::Mark($e)
  [void][Rp]::InvalidateRect($e, [IntPtr]::Zero, $false)
  Send 0x100 0x27 1
  $px = [Rp]::Grab($e)
  Check 'a paint pending before a key still happens (marked pixels left)' ($px.Length - [Rp]::Pixels($px)) 0
  Settle

  # A wheel notch and a scrollbar drag: the pixels end as a full repaint does.
  $pt = @(200, 200); [void][Rp]::ClientToScreen($e, $pt)
  foreach ($k in 1..3) { Send 0x20A ((-120 -band 0xFFFF) -shl 16) ((($pt[1] -band 0xFFFF) -shl 16) -bor ($pt[0] -band 0xFFFF)); Settle }
  Same 'after wheel notches with an outline in view, the pixels equal a full repaint'
  foreach ($k in 1..5) { Send 0x115 ((($k * 7) -shl 16) -bor 5) 0; Settle } # SB_THUMBTRACK
  Send 0x115 8 0; Settle
  Same 'after a scrollbar drag, the pixels equal a full repaint'

  # No frame shows a text line bare while keys go in. The line above the
  # caret holds text and does not change.
  $at = $Json.IndexOf('user_5') + 2
  Caret-At $at
  $line = Line-Of $at
  $y = Y-Of (Start-Of ($line - 1))
  [Rp]::Watch($e, $y + 1, $lh - 2, 400, 0x272727, 0x102, @(1..30 | ForEach-Object { [int][char]'q' }))
  "  typing: $([Rp]::Bare) bare samples in $([Rp]::Samples)"
  Check 'no frame shows the line above the caret bare while typing' ([Rp]::Bare) 0
  [Rp]::Watch($e, $y + 1, $lh - 2, 400, 0x272727, 0x100, @(1..20 | ForEach-Object { 0x25, 0x27 }))
  "  caret moves: $([Rp]::Bare) bare samples in $([Rp]::Samples)"
  Check 'no frame shows the line above the caret bare while the caret moves' ([Rp]::Bare) 0
  Check 'the sampler read the line' ([Rp]::Samples -gt 100) $true
  Same 'after the sampled keys, the pixels equal a full repaint'
} finally {
  if ($p -and -not $p.HasExited) {
    Send 0xB9 0 0
    [void][Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $p.WaitForExit(5000)) { Stop-Process -Id $p.Id -Force }
  }
  Remove-Item $Dir -Recurse -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
