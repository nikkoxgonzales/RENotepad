# Viewer benchmark: how fast RE:Notepad shows each file type it views.
# For each fixture (scripts/gen-viewer-fixtures.ps1 makes them) and each run:
#   1. Start the exe hidden, with the fixture as the only recent file.
#   2. Show the window as a ghost (1/255 opaque, click-through, never activated).
#   3. open_ms: File > Recent files > the fixture, then the paint of all pending
#      windows (RedrawWindow RDW_UPDATENOW | RDW_ALLCHILDREN). Both calls return
#      when the work is done, so this is the time from the open command to the
#      first paint of the view. A Markdown case also clicks Preview in it.
#   4. step_ms: one Page Down and its paint in the view (mean of 20). An image
#      gets one zoom step of the mouse wheel. A gate card has no step.
#   5. peak_mb: the peak working set of the process after steps 3 and 4.
# Each case runs in a new process, -Runs times. The script prints the median.
# Usage: pwsh tests/perf/viewers.ps1 [-Exe target\release\RENotepad.exe] [-Runs 5] [-Only csv] [-Json out.json] [-Markdown]
param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\RENotepad.exe'),
  [int]$Runs = 5,
  [string]$Only,
  [string]$Json,
  [switch]$Markdown
)
. "$PSScriptRoot\..\ui\lib.ps1"
$Exe = (Resolve-Path $Exe).Path
$Fix = Join-Path $PSScriptRoot '..\fixtures\viewers'
& (Join-Path $PSScriptRoot '..\..\scripts\gen-viewer-fixtures.ps1') -Out $Fix | Out-Null
$Fix = (Resolve-Path $Fix).Path

Add-Type -Name V -Namespace Bench -MemberDefinition @'
[DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool RedrawWindow(IntPtr h, IntPtr r, IntPtr rgn, uint f);
[DllImport("user32.dll")] public static extern bool UpdateWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, int[] p);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
public delegate bool P(IntPtr h, IntPtr l);
[DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr parent, P cb, IntPtr l);
/// The visible view of the active tab: the first class of the list that has a visible window.
public static IntPtr View(IntPtr main, string[] classes) {
  var found = new System.Collections.Generic.Dictionary<string, IntPtr>();
  EnumChildWindows(main, (h, l) => {
    var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64);
    string k = c.ToString();
    if (IsWindowVisible(h) && !found.ContainsKey(k)) found[k] = h;
    return true; }, IntPtr.Zero);
  foreach (var k in classes) if (found.ContainsKey(k)) return found[k];
  return IntPtr.Zero;
}
'@
$ViewClasses = 'RENotepadGate', 'RENotepadPdfView', 'SysListView32', 'RICHEDIT50W', 'RENotepadImageView', 'Edit'
$sw = [Diagnostics.Stopwatch]

# Type, size, fixture, and a command to send after the open (54 = Markdown preview).
$Cases = @(
  @{ T = 'Plain text'; S = 'small'; F = 'text-small.txt' }, @{ T = 'Plain text'; S = 'typical'; F = 'text-typical.txt' }, @{ T = 'Plain text'; S = 'large'; F = 'text-large.txt' },
  @{ T = 'Large file gate'; S = '40 MB'; F = 'text-huge.txt' },
  @{ T = 'Markdown preview'; S = 'small'; F = 'markdown-small.md'; Then = 54 }, @{ T = 'Markdown preview'; S = 'typical'; F = 'markdown-typical.md'; Then = 54 }, @{ T = 'Markdown preview'; S = 'large'; F = 'markdown-large.md'; Then = 54 },
  @{ T = 'JSON (formats on open)'; S = 'small'; F = 'json-small.json' }, @{ T = 'JSON (formats on open)'; S = 'typical'; F = 'json-typical.json' }, @{ T = 'JSON (formats on open)'; S = 'large'; F = 'json-large.json' },
  @{ T = 'JSONL'; S = 'typical'; F = 'jsonl-typical.jsonl' },
  @{ T = '.env colors'; S = 'small'; F = 'env-small.env' }, @{ T = '.ini colors'; S = 'typical'; F = 'ini-typical.ini' },
  @{ T = 'CSV table'; S = 'small'; F = 'csv-small.csv' }, @{ T = 'CSV table'; S = 'typical'; F = 'csv-typical.csv' }, @{ T = 'CSV table'; S = 'large'; F = 'csv-large.csv' },
  @{ T = 'TSV table'; S = 'typical'; F = 'tsv-typical.tsv' },
  @{ T = 'Spreadsheet (XLSX)'; S = 'small'; F = 'xlsx-small.xlsx' }, @{ T = 'Spreadsheet (XLSX)'; S = 'typical'; F = 'xlsx-typical.xlsx' }, @{ T = 'Spreadsheet (XLSX)'; S = 'large'; F = 'xlsx-large.xlsx' },
  @{ T = 'ZIP listing'; S = 'small'; F = 'zip-small.zip' }, @{ T = 'ZIP listing'; S = 'typical'; F = 'zip-typical.zip' }, @{ T = 'ZIP listing'; S = 'large'; F = 'zip-large.zip' },
  @{ T = 'RTF'; S = 'small'; F = 'rtf-small.rtf' }, @{ T = 'RTF'; S = 'typical'; F = 'rtf-typical.rtf' }, @{ T = 'RTF'; S = 'large'; F = 'rtf-large.rtf' },
  @{ T = 'Word (DOCX)'; S = 'small'; F = 'docx-small.docx' }, @{ T = 'Word (DOCX)'; S = 'typical'; F = 'docx-typical.docx' }, @{ T = 'Word (DOCX)'; S = 'large'; F = 'docx-large.docx' },
  @{ T = 'PDF'; S = 'small'; F = 'pdf-small.pdf' }, @{ T = 'PDF'; S = 'typical'; F = 'pdf-typical.pdf' }, @{ T = 'PDF'; S = 'large'; F = 'pdf-large.pdf' },
  @{ T = 'Image'; S = 'PNG 640x400'; F = 'image-small.png' }, @{ T = 'Image'; S = 'JPEG 1920x1080'; F = 'image-typical.jpg' }, @{ T = 'Image'; S = 'JPEG 6000x4000'; F = 'image-large.jpg' },
  @{ T = 'Image'; S = 'GIF'; F = 'image-small.gif' }, @{ T = 'Image'; S = 'BMP'; F = 'image-small.bmp' },
  @{ T = 'SVG'; S = 'small'; F = 'svg-small.svg' }, @{ T = 'SVG'; S = 'typical'; F = 'svg-typical.svg' },
  @{ T = 'Binary gate'; S = '256 KB'; F = 'binary-typical.bin' }
)
if ($Only) { $Cases = @($Cases | ? { $_.F -like "*$Only*" -or $_.T -like "*$Only*" }) }

function Run-Case($c) {
  $path = Join-Path $Fix $c.F
  # Not New-Item -Force on a key that is there: that drops its values.
  if (-not (Test-Path $TestKey)) { New-Item $TestKey | Out-Null }
  Set-ItemProperty $TestKey fRecentImported 1 -Type DWord
  New-ItemProperty $TestKey RecentFiles -PropertyType MultiString -Value @($path) -Force | Out-Null
  $p = Start-Process $Exe -WindowStyle Hidden -PassThru
  try {
    [void]$p.WaitForInputIdle(30000)
    $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
    Show-Ghost $main 952 607
    $t = $sw::StartNew()
    [void][Bench.V]::SendMessageW($main, $WM_COMMAND, [IntPtr]100, [IntPtr]::Zero) # File > Recent files > 1
    if ($c.Then) { [void][Bench.V]::SendMessageW($main, $WM_COMMAND, [IntPtr]$c.Then, [IntPtr]::Zero) }
    [void][Bench.V]::RedrawWindow($main, [IntPtr]::Zero, [IntPtr]::Zero, 0x0100 -bor 0x0080) # RDW_UPDATENOW | RDW_ALLCHILDREN
    $open = $t.Elapsed.TotalMilliseconds
    $view = [Bench.V]::View($main, $ViewClasses)
    $cls = New-Object Text.StringBuilder 64; [void][Bench.V]::GetClassNameW($view, $cls, 64); $cls = $cls.ToString()
    $step = [double]::NaN
    if ($cls -eq 'RENotepadImageView') {
      $pt = @(200, 200); [void][Bench.V]::ClientToScreen($view, $pt)
      $t = $sw::StartNew()
      for ($i = 0; $i -lt 20; $i++) {
        $d = if ($i % 2) { -120 } else { 120 }
        [void][Bench.V]::SendMessageW($view, 0x20A, [IntPtr](($d -band 0xFFFF) -shl 16), [IntPtr]((($pt[1] -band 0xFFFF) -shl 16) -bor ($pt[0] -band 0xFFFF))); [void][Bench.V]::UpdateWindow($view)
      }
      $step = $t.Elapsed.TotalMilliseconds / 20
    } elseif ($view -ne [IntPtr]::Zero -and $cls -ne 'RENotepadGate') {
      $t = $sw::StartNew()
      for ($i = 0; $i -lt 20; $i++) { [void][Bench.V]::SendMessageW($view, 0x115, [IntPtr]3, [IntPtr]::Zero); [void][Bench.V]::UpdateWindow($view) } # WM_VSCROLL SB_PAGEDOWN
      $step = $t.Elapsed.TotalMilliseconds / 20
    }
    $p.Refresh()
    [pscustomobject]@{ Open = $open; Step = $step; Peak = $p.PeakWorkingSet64 / 1MB; View = $cls; Title = (Title $main) }
  } finally {
    $e = [Q]::VisibleEdit($main)
    if ($e -ne [IntPtr]::Zero) { [void][Bench.V]::SendMessageW($e, 0xB9, [IntPtr]0, [IntPtr]0) } # EM_SETMODIFY 0: no save prompt
    [void][Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]0, [IntPtr]0)
    if (-not $p.WaitForExit(5000)) { Stop-Process -Id $p.Id -Force }
  }
}
function Median($v) { $v = @($v | ? { -not [double]::IsNaN($_) } | Sort-Object); if (-not $v.Count) { return $null }; $v[[int][math]::Floor($v.Count / 2)] }

# One warm-up run, so the first measured run does not pay for a cold disk cache.
[void](Run-Case $Cases[0])
$rows = foreach ($c in $Cases) {
  $r = @(1..$Runs | % { Run-Case $c })
  $o = Median ($r.Open); $s = Median ($r.Step)
  [pscustomobject]@{
    type = $c.T; size = $c.S; file = $c.F; bytes = (Get-Item (Join-Path $Fix $c.F)).Length; view = $r[0].View
    open_ms = [math]::Round($o, 1); step_ms = $(if ($null -ne $s) { [math]::Round($s, 2) } else { $null }); peak_mb = [math]::Round((Median ($r.Peak)), 1); runs = $Runs
  }
  Write-Host ("{0,-24} {1,-15} open {2,8:N1} ms  step {3,7} ms  peak {4,6:N1} MB  [{5}]" -f $c.T, $c.S, $o, $(if ($null -ne $s) { '{0:N2}' -f $s } else { '-' }), (Median ($r.Peak)), $r[0].View)
}
Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
if ($Json) { $rows | ConvertTo-Json | Set-Content -Encoding utf8 $Json }
if ($Markdown) {
  '| Type | Size | File | Open to first paint | Page step | Peak memory |'
  '|---|---|---:|---:|---:|---:|'
  foreach ($r in $rows) { "| $($r.type) | $($r.size) | $([math]::Round($r.bytes / 1KB)) KB | $($r.open_ms) ms | $(if ($null -ne $r.step_ms) { "$($r.step_ms) ms" } else { '—' }) | $($r.peak_mb) MB |" }
}
