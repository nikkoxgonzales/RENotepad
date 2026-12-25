# Markdown preview scrolling and tables (issue #126), focus-free:
# - the issue's Chinese table keeps each cell on one line, as the English one does;
# - the padding above and under the text stays clean while the preview scrolls
#   (a mark painted there is gone after a scroll step) with plain and smooth wheel;
# - scrolled to the end, the last block (a code block) ends above a clean 32 px
#   padding, not against the status bar.
# Captures read the window surface with BitBlt: PrintWindow paints the window
# again and hides stale pixels. -ShotDir saves dark and light screenshots.
# Usage: pwsh tests/ui/preview_scroll.ps1 [-Exe target\release\RENotepad.exe] [-ShotDir dir]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$ShotDir)
. "$PSScriptRoot\lib.ps1"
Add-Type -Name PS -Namespace Z -MemberDefinition @'
[DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr h);
[DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr h, IntPtr dc);
[DllImport("user32.dll")] public static extern int FillRect(IntPtr dc, int[] r, IntPtr br);
[DllImport("gdi32.dll")] public static extern IntPtr CreateSolidBrush(uint c);
[DllImport("gdi32.dll")] public static extern bool DeleteObject(IntPtr o);
[DllImport("gdi32.dll")] public static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint rop);
[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
delegate bool Cb(IntPtr h, IntPtr l);
public static IntPtr Preview(IntPtr main) {
  IntPtr f = IntPtr.Zero;
  EnumChildWindows(main, (h, l) => { var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64);
    if (c.ToString() == "RICHEDIT50W" && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0) { f = h; return false; } return true; }, IntPtr.Zero);
  return f;
}
'@
$script:failed = $false
$Dir = Join-Path $env:TEMP 'renotepad-preview-scroll'
New-Item -ItemType Directory -Force $Dir | Out-Null
$Md = Join-Path $Dir 'issue126.md'
$cr_ = [string][char]13; $nl = $cr_ + [char]10; $fence = [string][char]96 * 3
$s = '# Markdown 语法与布局检测样本' + $nl + $nl
$s += '| Term | Definition |' + $nl + '| --- | --- |' + $nl + '| Independence | The ability to live and function without relying on others. |' + $nl + '| Autonomy | The ability to act and make choices according to your own will. |' + $nl + $nl
$s += '| 独立 | 自主 |' + $nl + '| --- | --- |' + $nl + '| 是你能不能不依靠别人生活 | 是你能不能按照自己的意愿生活 |' + $nl + $nl
for ($i = 1; $i -le 10; $i++) { $s += "## $i. 列表与复选框状态区分" + $nl + $nl + "Text of section $i." + $nl + $nl + '| 短标签 | 对齐列 |' + $nl + '| --- | --- |' + $nl + "| ID$i | 居中 |" + $nl + $nl }
$s += 'Last paragraph.' + $nl + $nl + $fence + 'python' + $nl + 'def calc(x: int) -> int:' + $nl + '    return x * x + 1' + $nl + $fence + $nl
[IO.File]::WriteAllText($Md, $s)

try {
$p = Start-Process $Exe -ArgumentList ('"' + $Md + '"') -WindowStyle Hidden -PassThru
$main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
Show-Ghost $main 952 607
Cmd $main 54 # View > Markdown preview
$pv = [Z.PS]::Preview($main)
Check 'the preview shows' ($pv -ne [IntPtr]::Zero) $true
$scale = [Z.PS]::GetDpiForWindow($main) / 96.0
$pad = [int][Math]::Round(32 * $scale)
$cr = New-Object int[] 4; [Q]::GetClientRect($pv, $cr) | Out-Null
$fr = New-Object int[] 4; [Q]::SendMessageW($pv, 0xB2, [IntPtr]::Zero, $fr) | Out-Null # EM_GETRECT
Check 'the text has 32 px padding above it' $fr[1] $pad
Check 'and 32 px padding under it' ($cr[3] - $fr[3]) $pad

# Cell text on one line: some display line holds the whole cell (EM_GETLINECOUNT, EM_GETLINE).
$lines = @()
$count = [int][Q]::SendMessageW($pv, 0xBA, [IntPtr]::Zero, [IntPtr]::Zero)
for ($i = 0; $i -lt $count; $i++) {
  $sb = New-Object Text.StringBuilder 512; [void]$sb.Append([char]511) # EM_GETLINE: the first WORD is the buffer size
  $len = [int][Q]::SendMessageW($pv, 0xC4, [IntPtr]$i, $sb)
  $lines += $sb.ToString().Substring(0, [Math]::Min($len, $sb.Length))
}
function OneLine($cell) { [bool]($lines | Where-Object { $_.Contains($cell) }) }
Check 'the line reader finds a plain paragraph' (OneLine 'Last paragraph.') $true
Check 'the long English cell is on one line' (OneLine 'The ability to act and make choices according to your own will.') $true
foreach ($cell in '独立', '自主', '是你能不能不依靠别人生活', '是你能不能按照自己的意愿生活', '短标签', '对齐列') {
  Check "the cell '$cell' is on one line" (OneLine $cell) $true
}

$script:bg = 0
function Grab {
  $b = New-Object Drawing.Bitmap $cr[2], $cr[3]; $g = [Drawing.Graphics]::FromImage($b); $d = $g.GetHdc(); $src = [Z.PS]::GetDC($pv)
  [Z.PS]::BitBlt($d, 0, 0, $cr[2], $cr[3], $src, 0, 0, 0x00CC0020) | Out-Null; [Z.PS]::ReleaseDC($pv, $src) | Out-Null; $g.ReleaseHdc($d); $g.Dispose(); $b
}
# Pixels in rows [y0, y1) that are not the background (every 2nd column).
function Dirty($b, $y0, $y1) { $k = 0; for ($y = $y0; $y -lt $y1; $y++) { for ($x = 0; $x -lt $cr[2]; $x += 2) { if ($b.GetPixel($x, $y).ToArgb() -ne $script:bg) { $k++ } } }; $k }
function Mark { $dc = [Z.PS]::GetDC($pv); $br = [Z.PS]::CreateSolidBrush(0x0000FF); [Z.PS]::FillRect($dc, [int[]](20, 2, 400, ($pad - 2)), $br) | Out-Null; [Z.PS]::FillRect($dc, [int[]](20, ($cr[3] - $pad + 2), 400, ($cr[3] - 2)), $br) | Out-Null; [Z.PS]::DeleteObject($br) | Out-Null; [Z.PS]::ReleaseDC($pv, $dc) | Out-Null }
function Wheel($delta, $count, $ms) { for ($i = 0; $i -lt $count; $i++) { [Q]::PostMessageW($pv, 0x20A, [IntPtr]($delta -shl 16), [IntPtr]((300 -shl 16) -bor 400)) | Out-Null; Start-Sleep -Milliseconds $ms } }

$b = Grab; $script:bg = $b.GetPixel(2, 2).ToArgb()
Check 'the padding is clean at the start' ((Dirty $b 0 $pad) + (Dirty $b ($cr[3] - $pad) $cr[3])) 0; $b.Dispose()
foreach ($smooth in $false, $true) {
  $mode = if ($smooth) { 'smooth' } else { 'plain' }
  $ms = if ($smooth) { 60 } else { 15 }
  if ($smooth) { Cmd $main 90 } # Settings > Smooth scrolling
  Mark
  Wheel -120 4 ($ms * 3); Start-Sleep -Milliseconds 300
  $b = Grab
  Check "$mode wheel: a mark in the padding is gone after a scroll" ((Dirty $b 0 $pad) + (Dirty $b ($cr[3] - $pad) $cr[3])) 0; $b.Dispose()
  Wheel -120 40 $ms; Wheel 120 50 $ms; Start-Sleep -Milliseconds 400
  $b = Grab
  Check "$mode wheel: down and back to the top leaves the top padding clean" (Dirty $b 0 $pad) 0; $b.Dispose()
}

[Q]::SendMessageW($pv, 0x115, [IntPtr]7, [IntPtr]::Zero) | Out-Null # WM_VSCROLL SB_BOTTOM
# Wait until the preview is there and paints: on a busy PC that takes more than a fixed 300 ms.
for ($i = 0; $i -lt 20; $i++) { Start-Sleep -Milliseconds 300; $b = Grab; if ((Dirty $b ($cr[3] - $pad - 6) ($cr[3] - $pad)) -gt 0) { break }; if ($i -lt 19) { $b.Dispose() } }
Check 'at the end the bottom padding is clean' (Dirty $b ($cr[3] - $pad) $cr[3]) 0
Check 'and the code block ends just above it' ((Dirty $b ($cr[3] - $pad - 6) ($cr[3] - $pad)) -gt 0) $true
$b.Dispose()
if ($ShotDir) {
  New-Item -ItemType Directory -Force $ShotDir | Out-Null
  $f = Join-Path $ShotDir 'issue126-dark-bottom.png'; Snap $main $f; Crop-ToFrame $main $f
  [Q]::SendMessageW($pv, 0x115, [IntPtr]6, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 300 # SB_TOP
  $f = Join-Path $ShotDir 'issue126-dark-top.png'; Snap $main $f; Crop-ToFrame $main $f
  Cmd $main 44 # light
  Start-Sleep -Milliseconds 300
  $f = Join-Path $ShotDir 'issue126-light-top.png'; Snap $main $f; Crop-ToFrame $main $f
  # Twice: RichEdit lays out a new text in the background, so the first bottom can fall short.
  foreach ($t in 1, 2) { [Q]::SendMessageW($pv, 0x115, [IntPtr]7, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 400 }
  $f = Join-Path $ShotDir 'issue126-light-bottom.png'; Snap $main $f; Crop-ToFrame $main $f
}
[Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
Check 'the window closes without a prompt' ($p.WaitForExit(3000)) $true
} finally {
  if ($p -and -not $p.HasExited) { $p.Kill() }
  Start-Sleep -Milliseconds 300
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
