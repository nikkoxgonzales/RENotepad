# Syntax colors in the real exe: a .json and a .jsonl tab show the JSON colors
# (keys, strings, numbers) in dark and light mode; .env, .ini, .toml and
# .properties tabs show their colors (keys, sections, export, ${VAR});
# a .txt tab with the same text, and a .json tab with View > Syntax colors off,
# show none. Typing, a click, a
# selection and a zoom leave the same pixels as a full repaint, and typing past
# the right edge scrolls to the caret (the editor types with redraw off).
# The window is a ghost: 1/255 opaque, click-through, never activated.
# Usage: pwsh tests/ui/syntax.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
$script:failed = $false
$Exe = (Resolve-Path $Exe).Path
$Dir = Join-Path $env:TEMP 'renotepad-syntax'
New-Item -ItemType Directory -Force $Dir | Out-Null
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Px {
  [DllImport("user32.dll")] public static extern int GetScrollPos(IntPtr h, int bar);
  [DllImport("user32.dll")] public static extern bool InvalidateRect(IntPtr h, IntPtr r, bool erase);
  [DllImport("user32.dll")] public static extern bool UpdateWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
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
  public static int Width;
  // The editor's pixels as the screen shows them: a BitBlt from its DC reads the
  // window's surface. (PrintWindow repaints the window into its own bitmap and
  // came back blank 1 time in 40.)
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
  public static int Near(int[] px, int rgb, int tol) {
    int n = 0, r = (rgb >> 16) & 255, g = (rgb >> 8) & 255, b = rgb & 255;
    foreach (int p in px) {
      if (Math.Abs(((p >> 16) & 255) - r) <= tol && Math.Abs(((p >> 8) & 255) - g) <= tol && Math.Abs((p & 255) - b) <= tol) n++;
    }
    return n;
  }
  public static string Box(int[] a, int[] b, int w) {
    int x0 = int.MaxValue, y0 = int.MaxValue, x1 = -1, y1 = -1;
    for (int i = 0; i < a.Length; i++) if ((a[i] & 0xFFFFFF) != (b[i] & 0xFFFFFF)) { int x = i % w, y = i / w; x0 = Math.Min(x0, x); y0 = Math.Min(y0, y); x1 = Math.Max(x1, x); y1 = Math.Max(y1, y); }
    return x1 < 0 ? "none" : x0 + "," + y0 + "-" + x1 + "," + y1;
  }
  // Pixels in the box [x0,x1) x [y0,y1) that are not the color rgb.
  public static int Off(int[] px, int w, int x0, int x1, int y0, int y1, int rgb) {
    int n = 0, h = px.Length / w;
    for (int y = y0; y < Math.Min(y1, h); y++) for (int x = x0; x < Math.Min(x1, w); x++) if ((px[y * w + x] & 0xFFFFFF) != rgb) n++;
    return n;
  }
  public static int Diff(int[] a, int[] b) {
    if (a.Length != b.Length) return -1;
    int n = 0;
    for (int i = 0; i < a.Length; i++) if ((a[i] & 0xFFFFFF) != (b[i] & 0xFFFFFF)) n++;
    return n;
  }
}
'@
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
// Reads the editor's pixels from another thread while keys go in: a typed
// character that shows in the plain text color, even for a moment, is a hit.
public static class Flash {
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h, IntPtr dc);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
  [DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr dc, int[] bmi, uint usage, out IntPtr bits, IntPtr sec, uint off);
  [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc, IntPtr o);
  [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr o);
  [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint rop);
  [DllImport("gdi32.dll")] static extern bool GdiFlush();
  static volatile int cx, cy, cw, ch;
  static volatile bool stop;
  public static int Samples, Hits;
  static void Sample(IntPtr e, int plain) {
    IntPtr wdc = GetDC(e), mdc = CreateCompatibleDC(wdc), bits;
    int[] bmi = new int[11]; bmi[0] = 40; bmi[1] = 64; bmi[2] = -64; bmi[3] = 1 | (32 << 16);
    IntPtr bmp = CreateDIBSection(mdc, bmi, 0, out bits, IntPtr.Zero, 0);
    SelectObject(mdc, bmp);
    int[] px = new int[64 * 64];
    while (!stop) {
      int x = cx, y = cy, w = cw, h = ch;
      if (w == 0) { Thread.Yield(); continue; }
      BitBlt(mdc, 0, 0, w, h, wdc, x, y, 0x00CC0020); GdiFlush();
      Marshal.Copy(bits, px, 0, px.Length);
      bool hit = false;
      for (int j = 0; j < h; j++) for (int i = 0; i < w; i++) if ((px[j * 64 + i] & 0xFFFFFF) == plain) hit = true;
      Samples++; if (hit) Hits++;
    }
    DeleteDC(mdc); DeleteObject(bmp); ReleaseDC(e, wdc);
  }
  public static void Run(IntPtr e, int keys, int plain, int key, int w, int h) {
    stop = false; Samples = 0; Hits = 0; cw = 0;
    var t = new Thread(() => Sample(e, plain)); t.Start();
    for (int k = 0; k < keys; k++) {
      int s = (int)SendMessageW(e, 0xB0, IntPtr.Zero, IntPtr.Zero) & 0xFFFF; // EM_GETSEL: start
      long p = (long)SendMessageW(e, 0xD6, (IntPtr)s, IntPtr.Zero); // EM_POSFROMCHAR
      cx = (short)(p & 0xFFFF); cy = (short)((p >> 16) & 0xFFFF); ch = h; cw = w;
      SendMessageW(e, 0x102, (IntPtr)key, (IntPtr)1); // WM_CHAR
      Thread.Sleep(8);
    }
    stop = true; t.Join();
  }
}
'@
$DARK_KEY = 0x7EE787; $DARK_STRING = 0xA5D6FF; $DARK_NUMBER = 0x79C0FF; $LIGHT_KEY = 0x116329
$DARK_COMMENT = 0x9198A1; $DARK_KEYWORD = 0xFF7B72; $DARK_ENTITY = 0xD2A8FF; $DARK_VARIABLE = 0xFFA657; $LIGHT_ENTITY = 0x6639BA
$ZOOM_IN = 40; $ZOOM_RESET = 42; $DARK = 44; $SYNTAX = 59; $WRAP = 32
Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue

function Count($rgb, $save) {
  Start-Sleep -Milliseconds 300
  if ($save) { Snap $main (Join-Path $Dir $save) } # for the eye only
  [Px]::Near([Px]::Grab($e), $rgb, 24)
}
# The pixels now equal a full repaint: no plain or stale text is left.
function Same($label) {
  Start-Sleep -Milliseconds 250
  $pa = [Px]::Grab($e)
  [void][Px]::InvalidateRect($e, [IntPtr]::Zero, $true); [void][Px]::UpdateWindow($e)
  Start-Sleep -Milliseconds 250
  $pb = [Px]::Grab($e)
  $n = [Px]::Diff($pa, $pb)
  # The caret can be on in one picture and off in the other: look again for one blink.
  for ($i = 0; $n -ne 0 -and $i -lt 14; $i++) { Start-Sleep -Milliseconds 90; $pb = [Px]::Grab($e); $n = [Px]::Diff($pa, $pb) }
  if ($n -ne 0) { "  differing box in the editor: $([Px]::Box($pa, $pb, [Px]::Width))" }
  Check $label $n 0
}
# The 16 px text inset (left strip and top band) shows only the editor background.
function Inset($label, $bg) {
  Start-Sleep -Milliseconds 250
  $px = [Px]::Grab($e); $w = [Px]::Width; $h = $px.Length / $w
  $n = [Px]::Off($px, $w, 0, 12, 0, $h, $bg) + [Px]::Off($px, $w, 0, $w, 0, 12, $bg)
  Check $label $n 0
}
function Send($m, $w, $l) { [void][Px]::SendMessageW($e, $m, [IntPtr]$w, [IntPtr]$l) }
function Launch($name, $content) {
  $f = Join-Path $Dir $name
  [IO.File]::WriteAllText($f, $content)
  $script:p = Start-Process $Exe -ArgumentList "`"$f`"" -WindowStyle Hidden -PassThru
  $script:main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
  Show-Ghost $main
  $script:e = [Q]::VisibleEdit($main)
}
function Quit {
  Send 0xB9 0 0 # EM_SETMODIFY: no save prompt
  [void][Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
  if (-not $p.WaitForExit(5000)) { Stop-Process -Id $p.Id -Force }
}

$Json = "{`r`n  // settings`r`n  `"name`": `"renotepad`",`r`n  `"version`": `"0.10.0`",`r`n  `"count`": 42,`r`n  `"ratio`": -0.5,`r`n  `"private`": true,`r`n  `"empty`": null,`r`n  `"list`": [1, 2, 3, `"four`"],`r`n  `"nested`": { `"deep`": { `"key`": `"value`" } }`r`n}`r`n"
$Rows = (0..20 | ForEach-Object { "{`"id`":$_,`"user`":`"user_$_`",`"active`":true,`"score`":$_.5}" }) -join "`r`n"
try {
  Launch 'a.json' $Json
  $k = Count $DARK_KEY 'syntax-dark.png'
  Check 'a .json tab shows the key color (dark)' ($k -ge 20) $true
  Check 'a .json tab shows the string color (dark)' ((Count $DARK_STRING) -ge 20) $true
  Check 'a .json tab shows the number color (dark)' ((Count $DARK_NUMBER) -ge 5) $true
  Same 'the first paint equals a full repaint'
  Inset 'the text inset shows the editor background (dark)' 0x272727

  $at = $Json.IndexOf('renotepad') + 4
  Send 0xB1 $at $at # EM_SETSEL inside a string
  foreach ($c in 'xyz12'.ToCharArray()) { Send 0x102 ([int]$c) 1 } # WM_CHAR
  Same 'typed characters paint as a full repaint does'

  # The caret after the first { outlines it and the last } eleven lines down.
  # A typed character ends the match: the far outline must go too.
  Send 0xB1 1 1
  Start-Sleep -Milliseconds 250
  Send 0x102 ([int][char]'x') 1
  Same 'typing next to a bracket clears the outline of its far partner'

  # A paint that was pending when a key came in still happens.
  [void][Px]::InvalidateRect($e, [IntPtr]::Zero, $false)
  Send 0xB1 1 1
  Send 0x102 ([int][char]'q') 1
  Same 'a paint pending before a key still happens'

  Send 0x201 1 ((60 -shl 16) -bor 120) # WM_LBUTTONDOWN at (120, 60)
  Send 0x202 0 ((60 -shl 16) -bor 120) # WM_LBUTTONUP
  Same 'a click paints as a full repaint does'

  $s = $Json.IndexOf('"version"')
  Send 0xB1 ($s + 2) ($s + 20)
  Same 'a selection over colored text paints as a full repaint does'

  $end = $Json.IndexOf("`r`n", $Json.IndexOf('"count"'))
  Send 0xB1 $end $end
  # Consolas 11 pt at 96 DPI: 8 x 15 px cells.
  [Flash]::Run($e, 40, 0xE6E6E6, [int][char]'7', 8, 15)
  Check 'no typed character shows in the plain color, even for a moment' "$([Flash]::Hits) hits in $([Flash]::Samples) samples" "0 hits in $([Flash]::Samples) samples"
  Check 'the sampler read the typed cells' ([Flash]::Samples -gt 100) $true
  for ($i = 0; $i -lt 210; $i++) { Send 0x102 ([int][char]'7') 1 }
  Start-Sleep -Milliseconds 300
  Check 'typing past the right edge scrolls to the caret' (([Px]::GetScrollPos($e, 0)) -gt 0) $true
  Same 'after typing past the edge, the pixels equal a full repaint'
  Send 0xB1 0 0
  Send 0xB7 0 0 # EM_SCROLLCARET

  Cmd $main $ZOOM_IN; Cmd $main $ZOOM_IN
  Check 'zoomed in, the key color shows' ((Count $DARK_KEY) -ge 20) $true
  Same 'zoomed in, the pixels equal a full repaint'
  Cmd $main $ZOOM_RESET

  # Word wrap on: a selected space replaced by a letter joins two words, the
  # wrap moves on the lines below, and the text length stays the same.
  $words = (1..300 | ForEach-Object { 'word' }) -join ' '
  Send 0x0C 0 0
  $sb = "{`"long`": `"$words`"}"
  [void][Q]::SendMessageW($e, 0x0C, [IntPtr]::Zero, $sb) # WM_SETTEXT
  Cmd $main $WRAP
  $e = [Q]::VisibleEdit($main)
  Start-Sleep -Milliseconds 300
  # The space where the first line wraps: the joined word moves down, and
  # each line below gives its last word to the next.
  $sp = [int][Px]::SendMessageW($e, 0xBB, [IntPtr]1, [IntPtr]::Zero) - 1 # EM_LINEINDEX
  Send 0xB1 $sp ($sp + 1)
  Send 0x102 ([int][char]'x') 1
  Same 'word wrap on: a reflow below the typed line paints'
  Cmd $main $WRAP
  $e = [Q]::VisibleEdit($main)

  Cmd $main $DARK
  Check 'after a switch to light mode, the light key color shows' ((Count $LIGHT_KEY 'syntax-light.png') -ge 20) $true
  Check 'after a switch to light mode, no dark key color is left' ((Count $DARK_KEY) -lt 5) $true
  Inset 'the text inset shows the editor background (light)' 0xFFFFFF
  Cmd $main $DARK
  Check 'back in dark mode, the key color shows' ((Count $DARK_KEY) -ge 20) $true
  Quit

  Launch 'a.txt' $Json
  Check 'a .txt tab with the same text shows no key color' (Count $DARK_KEY) 0
  Check 'a .txt tab shows no string color' (Count $DARK_STRING 'syntax-txt.png') 0
  Quit

  Launch 'rows.jsonl' $Rows
  Check 'a .jsonl tab shows the key color' ((Count $DARK_KEY) -ge 20) $true
  Cmd $main $SYNTAX
  Check 'View > Syntax colors off: no key color' (Count $DARK_KEY) 0
  Cmd $main $SYNTAX
  Check 'View > Syntax colors on again: the key color shows' ((Count $DARK_KEY) -ge 20) $true
  Quit

  # The line family: .env, INI, TOML, .properties.
  $Env_ = (0..6 | ForEach-Object { "# service $_`r`nexport API_KEY_$_=`"secret-`${HOST}-$_`" # note`r`nDATABASE_URL_$_=postgres://u:p@`${DB_HOST}:5432/db?a=b`r`nEMPTY_$_=" }) -join "`r`n"
  Launch '.env.local' $Env_
  Check 'a .env tab shows the key color' ((Count $DARK_KEY 'syntax-env.png') -ge 20) $true
  Check 'a .env tab shows the string color' ((Count $DARK_STRING) -ge 20) $true
  Check 'a .env tab shows export in the keyword color' ((Count $DARK_KEYWORD) -ge 20) $true
  Check 'a .env tab shows ${VAR} in the variable color' ((Count $DARK_VARIABLE) -ge 20) $true
  Check 'a .env tab shows the comment color' ((Count $DARK_COMMENT) -ge 20) $true
  Same 'a .env tab: the first paint equals a full repaint'
  $at = $Env_.IndexOf('secret') + 2
  Send 0xB1 $at $at
  foreach ($c in '${X}'.ToCharArray()) { Send 0x102 ([int]$c) 1 }
  Same 'a .env tab: typed characters paint as a full repaint does'
  Cmd $main $DARK
  # Not the orange variable colors: in light mode, ClearType's edges of plain
  # black text hit #953800 exactly and come near #FFA657.
  Check 'a .env tab in light mode shows the light key color' ((Count $LIGHT_KEY) -ge 20) $true
  Inset 'a .env tab: the text inset shows the editor background (light)' 0xFFFFFF
  Cmd $main $DARK
  Quit

  $Ini = (0..6 | ForEach-Object { "; section $_`r`n[server_$_]`r`nhost = example.com`r`nport = 8080`r`nenabled = true`r`nname = `"main server`" ; c" }) -join "`r`n"
  Launch 'app.ini' $Ini
  Check 'an .ini tab shows the key color' ((Count $DARK_KEY 'syntax-ini.png') -ge 20) $true
  Check 'an .ini tab shows [section] in the entity color' ((Count $DARK_ENTITY) -ge 20) $true
  Check 'an .ini tab shows numbers and true in the constant color' ((Count $DARK_NUMBER) -ge 20) $true
  Check 'an .ini tab shows the string color' ((Count $DARK_STRING) -ge 20) $true
  Same 'an .ini tab: the first paint equals a full repaint'
  Inset 'an .ini tab: the text inset shows the editor background (dark)' 0x272727
  Cmd $main $DARK
  Check 'an .ini tab in light mode shows the light entity color' ((Count $LIGHT_ENTITY) -ge 20) $true
  Cmd $main $DARK
  Cmd $main $SYNTAX
  Check 'an .ini tab with View > Syntax colors off shows no entity color' (Count $DARK_ENTITY) 0
  Cmd $main $SYNTAX
  Quit

  Launch 'Cargo.toml' "[package]`r`nname = `"renotepad`"`r`nversion = `"0.11.0`"`r`n`r`n[dependencies]`r`npulldown-cmark = { version = `"0.13`", default-features = false }`r`n"
  Check 'a .toml tab shows [table] in the entity color' ((Count $DARK_ENTITY) -ge 20) $true
  Check 'a .toml tab shows the key color' ((Count $DARK_KEY) -ge 20) $true
  Quit

  Launch 'app.properties' "# comment`r`napp.name=RENotepad`r`napp.title: Editor`r`nlong.value = one \`r`n    two`r`n"
  Check 'a .properties tab shows the key color' ((Count $DARK_KEY) -ge 20) $true
  Check 'a .properties tab shows the comment color' ((Count $DARK_COMMENT) -ge 20) $true
  Quit

  # A tab inside a line, and no line on the screen that starts with a tab:
  # the control gives the x after each tab.
  Launch 'tabs.ini' ((0..9 | ForEach-Object { "name_$_`t= value`r`nport_$_`t`t= 80" }) -join "`r`n")
  Check 'an .ini tab with key<TAB>= value shows the key color' ((Count $DARK_KEY 'syntax-tabs.png') -ge 20) $true
  Check 'an .ini tab with key<TAB>= value shows the constant color' ((Count $DARK_NUMBER) -ge 20) $true
  Same 'an .ini tab with tabs: the first paint equals a full repaint'
  Quit

  Launch '.gitconfig' "[user]`r`n`tname = Nikko`r`n`temail = a@b.c`r`n[core]`r`n`tautocrlf = true`r`n"
  Check 'a .gitconfig tab (lines start with a tab) shows the key color' ((Count $DARK_KEY) -ge 20) $true
  Same 'a .gitconfig tab: the first paint equals a full repaint'
  Quit

  Launch 'env.txt' $Env_
  Check 'a .txt tab with .env text shows no key color' (Count $DARK_KEY) 0
  Check 'a .txt tab with .env text shows no variable color' (Count $DARK_VARIABLE) 0
  Quit

  New-Item $TestKey -Force | Out-Null
  Set-ItemProperty $TestKey fSyntaxColors 0 -Type DWord
  Launch 'off.json' $Json
  Check 'with the saved setting off, a .json tab shows no key color' (Count $DARK_KEY) 0
  Quit
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  Get-ChildItem $Dir -Exclude 'syntax-*.png' | Remove-Item -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
