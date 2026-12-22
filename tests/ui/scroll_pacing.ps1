# Smooth-scroll pacing, small wheel deltas and the steady live preview, focus-free:
# - smooth wheel scrolling in the preview takes one step per display frame (the
#   step intervals are logged: mean, 95th percentile, worst);
# - 8 deltas of 15 scroll as far as one notch of 120, a step at a time, in the
#   editor (whole lines) and the preview (pixels), with smooth scrolling on and off;
# - text typed above the live preview's top block leaves that block where it is;
# - the live preview shows the caret's line after a caret move and while typing
#   at the end of the file;
# - the app uses no CPU after a scroll.
# WM_PREVIEW_TEST (WM_APP+74) gives the preview's top block and scroll position.
# -MeasureOnly logs the numbers only, for an exe without that message.
# Usage: pwsh tests/ui/scroll_pacing.ps1 [-Exe target\release\RENotepad.exe] [-ShotDir dir] [-MeasureOnly]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\RENotepad.exe'), [string]$ShotDir, [switch]$MeasureOnly)
. "$PSScriptRoot\lib.ps1"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Diagnostics; using System.Text; using System.Threading; using System.Runtime.InteropServices;
public static class SP {
  [DllImport("user32.dll")] static extern int GetScrollPos(IntPtr h, int bar);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
  [DllImport("dwmapi.dll")] static extern int DwmFlush();
  delegate bool Cb(IntPtr h, IntPtr l);
  public static int Pos(IntPtr h) { return GetScrollPos(h, 1); }
  public static IntPtr Preview(IntPtr main) {
    IntPtr f = IntPtr.Zero;
    EnumChildWindows(main, (h, l) => { var c = new StringBuilder(64); GetClassNameW(h, c, 64);
      if (c.ToString() == "RICHEDIT50W" && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0) { f = h; return false; } return true; }, IntPtr.Zero);
    return f;
  }
  public static void Wheel(IntPtr h, int delta) { PostMessageW(h, 0x20A, (IntPtr)(delta << 16), (IntPtr)((300 << 16) | 400)); }
  /// The display's frame time: the mean of 60 compositions.
  public static double FrameMs() {
    DwmFlush(); var s = Stopwatch.StartNew(); for (int i = 0; i < 60; i++) DwmFlush(); return s.Elapsed.TotalMilliseconds / 60;
  }
  /// Post "notches" wheel notches "gap" ms apart and log the time of each scroll
  /// step (ms) until the last notch. It reads the scroll bar, not the app's thread.
  public static double[] Steps(IntPtr h, int notches, int gap) {
    var at = new List<double>(); var s = Stopwatch.StartNew(); int last = Pos(h), sent = 0;
    Thread.CurrentThread.Priority = ThreadPriority.Highest;
    while (s.Elapsed.TotalMilliseconds < notches * gap) {
      if (s.Elapsed.TotalMilliseconds >= sent * gap) { Wheel(h, -120); sent++; }
      int p = Pos(h); if (p != last) { at.Add(s.Elapsed.TotalMilliseconds); last = p; }
      Thread.SpinWait(200);
    }
    Thread.CurrentThread.Priority = ThreadPriority.Normal;
    return at.ToArray();
  }
}
'@
$script:failed = $false
$IDM_DARK = 44; $IDM_SMOOTH = 90; $IDM_LIVE = 80
$WM_PREVIEW_TEST = 0x8000 + 74
function PT($what, $arg = 0) { [int64][Q]::SendMessageW($main, $WM_PREVIEW_TEST, [IntPtr]$what, [IntPtr]$arg) }
function TopLine { [int][Q]::SendMessageW($edit, 0xCE, [IntPtr]::Zero, [IntPtr]::Zero) }
function Shot($name) { if ($ShotDir) { New-Item -ItemType Directory -Force $ShotDir | Out-Null; $f = Join-Path $ShotDir "$name.png"; Snap $main $f; Crop-ToFrame $main $f } }
function Chars($s) { foreach ($c in $s.ToCharArray()) { [Q]::PostMessageW($edit, 0x102, [IntPtr][int]$c, [IntPtr]1) | Out-Null }; Start-Sleep -Milliseconds 900 } # past the 200 ms render delay
function Caret($line) { $i = [int64][Q]::SendMessageW($edit, 0xBB, [IntPtr]$line, [IntPtr]::Zero); [Q]::SendMessageW($edit, 0xB1, [IntPtr]$i, [IntPtr]$i) | Out-Null; Start-Sleep -Milliseconds 400 }
function Measure-Steps($label) {
  $t = [SP]::Steps($pv, 40, 60)
  $iv = @(for ($i = 1; $i -lt $t.Count; $i++) { $t[$i] - $t[$i - 1] })
  $sorted = @($iv | Sort-Object)
  $script:mean = ($iv | Measure-Object -Average).Average; $script:p95 = $sorted[[int]($sorted.Count * 0.95) - 1]; $script:worst = $sorted[-1]
  "{0}: {1} steps, frame {2:N2} ms, step mean {3:N2} ms, p95 {4:N2} ms, worst {5:N2} ms" -f $label, $t.Count, $frame, $mean, $p95, $worst
}
function Cpu($label, $sec) {
  $p.Refresh(); $a = $p.TotalProcessorTime.TotalMilliseconds; Start-Sleep -Seconds $sec; $p.Refresh()
  $script:cpu = $p.TotalProcessorTime.TotalMilliseconds - $a
  "{0}: {1:N0} ms of CPU in {2} s ({3:N2}% of one core)" -f $label, $cpu, $sec, ($cpu / $sec / 10)
}

$Dir = Join-Path $env:TEMP 'renotepad-scroll-pacing'
New-Item -ItemType Directory -Force $Dir | Out-Null
$Md = Join-Path $Dir 'long.md'
$sb = New-Object Text.StringBuilder
$fence = [string][char]96 * 3
for ($i = 1; $i -le 150; $i++) {
  if ($i % 10 -eq 1) { [void]$sb.Append("## Section $i`r`n`r`n") }
  if ($i % 15 -eq 5) { [void]$sb.Append("> [!NOTE]`r`n> Note $i`r`n`r`n| A | B |`r`n|---|---|`r`n| $i | cell |`r`n`r`n$fence`r`nlet x = $i;`r`n$fence`r`n`r`n") }
  [void]$sb.Append("Paragraph ${i}: the quick brown fox jumps over the lazy dog, again and again.`r`n`r`n")
}
[IO.File]::WriteAllText($Md, $sb.ToString())

try {
  $p = Start-Process $Exe -ArgumentList ('"' + $Md + '"') -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 400
  Show-Ghost $main 1200 760
  Cmd $main $IDM_LIVE
  Start-Sleep -Milliseconds 500
  $edit = [Q]::VisibleEdit($main); $pv = [SP]::Preview($main)
  Check 'the live split shows the preview' ($pv -ne [IntPtr]::Zero) $true
  $frame = [SP]::FrameMs()

  if (-not $MeasureOnly) {
    $scrollLines = [Windows.Forms.SystemInformation]::MouseWheelScrollLines
    foreach ($smooth in $false, $true) {
      $mode = if ($smooth) { 'smooth' } else { 'plain' }
      if ($smooth) { Cmd $main $IDM_SMOOTH }
      $y0 = PT 3; [SP]::Wheel($pv, -120); Start-Sleep -Milliseconds 400; $notch = (PT 3) - $y0
      $y0 = PT 3; $seen = @()
      for ($i = 0; $i -lt 8; $i++) { [SP]::Wheel($pv, -15); Start-Sleep -Milliseconds 250; $seen += (PT 3) - $y0 }
      "  $mode preview: notch $notch px, deltas of 15: $($seen -join ',') px"
      Check "$mode preview: the first delta of 15 moves the view, by less than a notch" ($seen[0] -gt 0 -and $seen[0] -lt $notch) $true
      Check "$mode preview: each small delta moves it" (@($seen | Select-Object -Unique).Count) 8
      if ($smooth) { Check 'smooth preview: 8 deltas of 15 are one notch (within 1 px)' ([Math]::Abs($seen[7] - $notch) -le 1) $true }
      $l0 = TopLine; $seen = @()
      for ($i = 0; $i -lt 8; $i++) { [SP]::Wheel($edit, -15); Start-Sleep -Milliseconds 250; $seen += (TopLine) - $l0 }
      "  $mode editor: deltas of 15: $($seen -join ',') lines"
      Check "$mode editor: 8 deltas of 15 scroll $scrollLines lines" $seen[7] $scrollLines
      Check "$mode editor: a line at a time" (@($seen | Select-Object -Unique).Count) ($scrollLines + 1)
      for ($i = 0; $i -lt 8; $i++) { [SP]::Wheel($edit, 15) }; Start-Sleep -Milliseconds 400
      Check "$mode editor: and back" (TopLine) $l0
    }
  } else { Cmd $main $IDM_SMOOTH }

  for ($i = 0; $i -lt 120; $i++) { [SP]::Wheel($pv, 120) }; Start-Sleep -Milliseconds 600
  Measure-Steps 'preview, warm-up' | Out-Null
  for ($i = 0; $i -lt 120; $i++) { [SP]::Wheel($pv, 120) }; Start-Sleep -Milliseconds 600
  $p.Refresh(); $c0 = $p.TotalProcessorTime.TotalMilliseconds; $sw = [Diagnostics.Stopwatch]::StartNew()
  Measure-Steps 'smooth wheel, preview'
  $p.Refresh(); "while scrolling: {0:N1}% of one core" -f (($p.TotalProcessorTime.TotalMilliseconds - $c0) / $sw.Elapsed.TotalMilliseconds * 100)
  if (-not $MeasureOnly) { Check 'the step interval is the frame time (within 15%)' ([Math]::Abs($mean - $frame) -le $frame * 0.15) $true }
  Start-Sleep -Milliseconds 1500
  Cpu 'idle after a scroll' 10
  if (-not $MeasureOnly) { Check 'no CPU when idle (under 0.5%)' ($cpu -lt 50) $true }

  if (-not $MeasureOnly) {
    foreach ($theme in 'dark', 'light') {
      if ($theme -eq 'light') { Cmd $main $IDM_DARK; Start-Sleep -Milliseconds 500 }
      # The caret at the start, the preview scrolled away: typing there keeps the preview still.
      Caret 40; Caret 0
      for ($i = 0; $i -lt 12; $i++) { [SP]::Wheel($pv, -120) }; Start-Sleep -Milliseconds 600
      $line = PT 0; $y = PT 1; $s = PT 3
      Check "${theme}: the preview is scrolled" ($line -gt 10) $true
      Shot "live-$theme-1-before"
      Chars "New text above.`r`rMore new text above.`r`r"
      Check "${theme}: typing above keeps the top block (source line + 4)" (PT 0) ($line + 4)
      Check "${theme}: at the same y" (PT 1) $y
      Check "${theme}: the scroll position moved with the new text" ((PT 3) -gt $s) $true
      Shot "live-$theme-2-after"
      # Enter and Backspace, again and again.
      $line = PT 0; $drift = 0
      for ($i = 0; $i -lt 4; $i++) { Chars "x`r`r"; Chars "`b`b`b"; $drift += [Math]::Abs((PT 1) - $y) + [Math]::Abs((PT 0) - $line) }
      Check "${theme}: 8 more renders, no drift" $drift 0
    }
    # Caret moves.
    Caret 0; Caret 200
    Check 'a caret move off-screen: the preview shows line 200' (PT 2 200) 1
    $s = PT 3; Caret 202
    Check 'a caret move inside the view: the preview stays' (PT 3) $s
    Shot 'live-light-3-caret-200'
    Caret 0
    Check 'and back to the start' ((PT 2 0), (PT 3) -join ',') '1,0'
    # Typing at the end: the preview shows what is typed.
    $last = [int][Q]::SendMessageW($edit, 0xBA, [IntPtr]::Zero, [IntPtr]::Zero) - 1
    Caret $last
    Check 'the end: the preview shows the last line' (PT 2 $last) 1
    for ($i = 0; $i -lt 6; $i++) { Chars "Typed at the end $i.`r`r" }
    Check 'typing at the end: the preview shows the new last line' (PT 2 ($last + 11)) 1
    Shot 'live-light-4-typed-at-end'
  }
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  Start-Sleep -Milliseconds 300
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
