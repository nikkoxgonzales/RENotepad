# After a scroll, the pixels of the window equal a full repaint. A scroll moves the pixels
# that stay, and only the lines that it brings in are painted: a wrong pixel would stay on the
# screen. Each layout (plain, word wrap, line numbers, smooth scrolling, light) scrolls with no selection, with a long selection, with the marks of a selected word,
# with a bracket outline, sideways, and at the end of the text, over right-to-left text, tabs
# and wide characters. A ghost window: it never takes the focus.
# It runs alone: while many windows draw at the same time, Windows (GDI) leaves a strip of
# 4 wrong pixels at the start of a text line, also in a window without any code of the app.
# View > Show whitespace is not here: 0.28.0 and later leave a few wrong pixels in it.
# Usage: pwsh tests/ui/scroll_pixels.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
$script:failed = $false
$Exe = (Resolve-Path $Exe).Path
$Dir = Join-Path $env:TEMP 'renotepad-scroll-pixels'
New-Item -ItemType Directory -Force $Dir | Out-Null
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Sp {
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool UpdateWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool RedrawWindow(IntPtr h, IntPtr r, IntPtr rgn, uint f);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, int[] p);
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
  public static int[] Grab(IntPtr win) {
    int[] rc = new int[4]; GetClientRect(win, rc); int w = rc[2], h = rc[3];
    IntPtr wdc = GetDC(win), mdc = CreateCompatibleDC(wdc), bits;
    int[] bmi = new int[11]; bmi[0] = 40; bmi[1] = w; bmi[2] = -h; bmi[3] = 1 | (32 << 16);
    IntPtr bmp = CreateDIBSection(mdc, bmi, 0, out bits, IntPtr.Zero, 0); SelectObject(mdc, bmp);
    BitBlt(mdc, 0, 0, w, h, wdc, 0, 0, 0x00CC0020); GdiFlush();
    int[] px = new int[w * h]; Marshal.Copy(bits, px, 0, px.Length);
    DeleteDC(mdc); DeleteObject(bmp); ReleaseDC(win, wdc);
    return px;
  }
  public static int Diff(int[] a, int[] b) {
    if (a.Length != b.Length) return -1;
    int n = 0; for (int i = 0; i < a.Length; i++) if (((a[i] ^ b[i]) & 0xFFFFFF) != 0) n++; return n;
  }
}
'@
$tab = [string][char]9
$rtl = -join [char[]](0x5E9, 0x5DC, 0x5D5, 0x5DD, 32, 0x5E2, 0x5D5, 0x5DC, 0x5DD)
$wide = -join [char[]](0x65E5, 0x672C, 0x8A9E, 0xD83D, 0xDE00)
$sb = New-Object Text.StringBuilder
foreach ($i in 0..400) {
  $row = switch ($i % 8) {
    0 { "$i the market opens (early) in the morning" } 1 { '' } 2 { $tab + $i + $tab + 'tab' + $tab + 'x ' } 3 { "$i " + 'the market sells bread ' * 14 }
    4 { "$i $rtl market $rtl" } 5 { "$rtl $rtl" } 6 { "$i $wide ok" } 7 { 'x' }
  }
  [void]$sb.Append($row + [char]13 + [char]10)
}
$text = $sb.ToString()
$f = Join-Path $Dir 'lines.txt'
[IO.File]::WriteAllText($f, $text)

function S($m, $w, $l = 0) { [Sp]::SendMessageW($e, $m, [IntPtr]$w, [IntPtr]$l) }
function Settle { Start-Sleep -Milliseconds 40; [void][Sp]::RedrawWindow($main, [IntPtr]::Zero, [IntPtr]::Zero, 0x180) } # UPDATENOW | ALLCHILDREN
function Repaint { [void][Sp]::RedrawWindow($main, [IntPtr]::Zero, [IntPtr]::Zero, 0x185); Settle } # and INVALIDATE | ERASE
# The pixels of the editor and the line numbers that a full repaint changes.
function Wrong {
  Settle; $wins = @($e) + @($gutter | Where-Object { $_ -ne [IntPtr]::Zero })
  $a = @($wins | ForEach-Object { , [Sp]::Grab($_) }); Repaint; $n = 0
  # The caret can be on in one picture and off in the other: look again for one blink.
  for ($try = 0; $try -lt 15; $try++) {
    $n = 0; for ($i = 0; $i -lt $wins.Count; $i++) { $n += [Sp]::Diff($a[$i], [Sp]::Grab($wins[$i])) }
    if ($n -eq 0) { break }; Start-Sleep -Milliseconds 90
  }
  $n
}
function Notch($down, $n) {
  $w = if ($down) { (-120 -band 0xFFFF) -shl 16 } else { 120 -shl 16 }
  foreach ($k in 1..$n) { [void](S 0x20A $w $at); [void][Sp]::UpdateWindow($e) }
  if ($smooth) { Start-Sleep -Milliseconds 500; Frames 4 }
}
function First { [int](S 0xCE 0) } # EM_GETFIRSTVISIBLELINE
function Line-Of($i) { [int](S 0xC9 $i) } # EM_LINEFROMCHAR
# Down, up and by the scroll bar, from a clean screen: after each, compare.
function Case($name, $start, $end, $from) {
  [void](S 0xB1 $start $end); [void](S 0xB6 0 ($from - (First))); Repaint
  $was = First; $bad = @()
  Notch $true 4; $moved = (First) - $was; $bad += Wrong
  Notch $false 2; $bad += Wrong
  foreach ($k in 1..3) { [void](S 0x115 1); [void][Sp]::UpdateWindow($e) }; $bad += Wrong
  [void](S 0x115 0); $bad += Wrong
  Check "$layout, $name" "moved $($moved -gt 0), wrong pixels $($bad -join ' ')" 'moved True, wrong pixels 0 0 0 0'
}

$word = $text.IndexOf('market', 3000)
$bracket = $text.IndexOf('(early)', 1500)
$layouts = [ordered]@{
  'plain' = @{}; 'word wrap' = @{ fWrap = 1 }; 'line numbers' = @{ fLineNumbers = 1 }; 'line numbers and word wrap' = @{ fWrap = 1; fLineNumbers = 1 }
  'light' = @{ fDarkMode = 0 }; 'smooth scrolling' = @{ fSmoothScroll = 1 }
}
try {
  foreach ($layout in $layouts.Keys) {
    Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue; New-Item $TestKey -Force | Out-Null
    $set = @{ fDarkMode = 1; fCheckUpdates = 0; fSmoothScroll = 0; fRecentImported = 1 }
    foreach ($k in $layouts[$layout].Keys) { $set[$k] = $layouts[$layout][$k] }
    foreach ($k in $set.Keys) { Set-ItemProperty $TestKey $k $set[$k] -Type DWord }
    $smooth = $set.fSmoothScroll
    $p = Start-Process $Exe -ArgumentList ('"' + $f + '"') -WindowStyle Hidden -PassThru
    $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
    Show-Ghost $main 900 700
    $e = [Q]::VisibleEdit($main); $gutter = [IntPtr]::Zero
    if ($set.fLineNumbers) {
      $script:g = [IntPtr]::Zero
      [void][Q]::EnumChildWindows($main, { param($h, $l) $c = New-Object Text.StringBuilder 64; [void][Q]::GetClassNameW($h, $c, 64); if ("$c" -match 'gutter') { $script:g = $h }; $true }, [IntPtr]::Zero)
      $gutter = $script:g; Check "$layout, they show" ($gutter -ne [IntPtr]::Zero) $true
    }
    $pt = @(200, 200); [void][Sp]::ClientToScreen($e, $pt)
    $at = (($pt[1] -band 0xFFFF) -shl 16) -bor ($pt[0] -band 0xFFFF)
    Case 'no selection' 0 0 0
    Case 'a long selection' 200 6000 0
    Case 'the marks of a selected word' $word ($word + 6) ([Math]::Max(0, (Line-Of $word) - 14))
    Case 'a bracket outline' ($bracket + 1) ($bracket + 1) ([Math]::Max(0, (Line-Of $bracket) - 14))
    if (-not $set.fWrap) {
      [void](S 0xB1 0 0); [void](S 0xB6 0 (-(First))); Repaint
      foreach ($k in 1..6) { [void](S 0x114 1); [void][Sp]::UpdateWindow($e) } # SB_LINERIGHT
      $n = @(Wrong); Notch $true 4; $n += Wrong; Notch $false 2; $n += Wrong
      Check "$layout, sideways, then down and up" ($n -join ' ') '0 0 0'
      [void](S 0x114 6)
    }
    [void](S 0xB1 0 0); Repaint; Notch $true 230
    Check "$layout, the end of the text" (Wrong) 0
    [void][Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $p.WaitForExit(5000)) { Stop-Process -Id $p.Id -Force }
  }
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  Remove-Item $Dir -Recurse -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
