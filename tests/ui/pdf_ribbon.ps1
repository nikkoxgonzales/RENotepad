# PDF ribbon (Windows 11 Paint look) end to end, focus-free: open a temp
# two-page PDF, click ribbon buttons (tools, shapes, stroke, palette, pages,
# undo/redo), draw ink, an arrow, a rectangle and text with mouse messages,
# erase, undo and redo (ribbon and Edit menu), save, and check the saved
# file's content stream. Narrow windows must scroll the ribbon.
# The view is driven by mouse messages and its WM_PDF_CMD automation message
# (test_cmd in src/pdf_view.rs).
# -ShotDir saves dark, light and narrow-window screenshots of the ribbon there.
# Usage: pwsh tests/ui/pdf_ribbon.ps1 [-Exe target\debug\RENotepad.exe] [-ShotDir dir]
param(
  [string]$Exe = (Join-Path $PSScriptRoot "..\..\target\debug\RENotepad.exe"),
  [string]$ShotDir = ""
)
. "$PSScriptRoot\lib.ps1"
$script:failed = $false
$Dir = Join-Path $env:TEMP ("renotepad-pdfribbon-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Path $Dir | Out-Null

# A two-page Letter PDF with one line of Helvetica on each page.
function New-TestPdf($path) {
  $page = { param($c) "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents $c 0 R /Resources << /Font << /F1 7 0 R >> >> >>" }
  $stream = { param($s) "<< /Length $($s.Length) >>`nstream`n$s`nendstream" }
  $objs = @(
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>',
    (& $page 4),
    (& $stream 'BT /F1 24 Tf 72 720 Td (RE:Notepad PDF ribbon test, page 1) Tj ET'),
    (& $page 6),
    (& $stream 'BT /F1 24 Tf 72 720 Td (Page 2) Tj ET'),
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>'
  )
  $sb = New-Object Text.StringBuilder
  [void]$sb.Append("%PDF-1.4`n")
  $offs = @()
  for ($i = 0; $i -lt $objs.Count; $i++) {
    $offs += $sb.Length
    [void]$sb.Append("$($i + 1) 0 obj`n$($objs[$i])`nendobj`n")
  }
  $x = $sb.Length
  [void]$sb.Append("xref`n0 $($objs.Count + 1)`n0000000000 65535 f `n")
  foreach ($o in $offs) { [void]$sb.Append(('{0:D10} 00000 n ' -f $o) + "`n") }
  [void]$sb.Append("trailer`n<< /Size $($objs.Count + 1) /Root 1 0 R >>`nstartxref`n$x`n%%EOF`n")
  [IO.File]::WriteAllText($path, $sb.ToString(), [Text.Encoding]::ASCII)
}

$Pdf = Join-Path $Dir "doc.pdf"
New-TestPdf $Pdf

$WM_PDF_CMD = 0x8000 + 52
# Ribbon button numbers of test_hit in src/pdf_view.rs.
$R = @{ Hand = 0; Text = 1; Draw = 2; Highlight = 3; Eraser = 4; Shapes = 5; Line = 6; Arrow = 7; Rect = 8; Oval = 9; Check = 10
        Stroke2 = 11; Stroke4 = 12; Stroke8 = 13; Undo = 14; Redo = 15; Save = 16; ZoomIn = 18; ZoomOut = 19; FitWidth = 20
        Next = 21; Prev = 22; Red = 24; Blue = 25; ScrollLeft = 33; ScrollRight = 34 }

function Find-Class($parent, $cls) {
  $script:found = [IntPtr]::Zero
  [Q]::EnumChildWindows($parent, { param($h, $l)
    $c = New-Object Text.StringBuilder 64
    [Q]::GetClassNameW($h, $c, 64) | Out-Null
    if ($c.ToString() -eq $cls) { $script:found = $h; return $false }
    $true
  }, [IntPtr]::Zero) | Out-Null
  $script:found
}
function PCmd($cmd, [Int64]$arg = 0) { [Q]::SendMessageW($script:pv, $WM_PDF_CMD, [IntPtr]$cmd, [IntPtr]$arg).ToInt64() }
function Mouse($msg, $wp, $lp) { [Q]::SendMessageW($script:pv, $msg, [IntPtr]$wp, [IntPtr]$lp) | Out-Null }
# Client point of a page-1 point in page DIPs.
function At($x, $y) { PCmd 10 ($x -bor ($y -shl 16)) }
function Click-Ribbon($name) {
  $c = PCmd 11 $R[$name]
  if ($c -lt 0) { "FAIL ribbon button $name is not visible"; $script:failed = $true; return }
  Mouse 0x201 1 $c; Mouse 0x202 0 $c       # WM_LBUTTONDOWN, WM_LBUTTONUP
  Start-Sleep -Milliseconds 120
}
function Drag($x0, $y0, $x1, $y1) {
  $a = At $x0 $y0; $m = At ([int](($x0 + $x1) / 2)) ([int](($y0 + $y1) / 2)); $b = At $x1 $y1
  Mouse 0x201 1 $a; Mouse 0x200 1 $m; Mouse 0x200 1 $b; Mouse 0x202 0 $b
  Start-Sleep -Milliseconds 120
}
function Hex($v) { "{0:X6}" -f $v }

try {
  $p = Start-Process $Exe -ArgumentList "`"$Pdf`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id "RENotepad" ([NullString]::Value)
  # Wide enough for the whole ribbon at 150% scaling; the narrow case comes later.
  Show-Ghost $main 1400 700
  Start-Sleep -Milliseconds 500
  $script:pv = Find-Class $main "RENotepadPdfView"
  Check "PDF opens in the PDF view" ($script:pv -ne [IntPtr]::Zero) $true
  Check "starts in Hand, no edits, unmodified" "$(PCmd 14) $(PCmd 6) $(PCmd 15)" "0 0 0"
  Check "a wide window fits the whole ribbon" (PCmd 13) 0

  # Navigate group: next and previous page.
  Click-Ribbon Next
  Check "Next page goes to page 2" (PCmd 21) 1
  Click-Ribbon Prev
  Check "Previous page goes back to page 1" (PCmd 21) 0

  # Annotate + Style + Colors: Draw, 8 px, red, then an ink stroke.
  Click-Ribbon Draw
  Check "ribbon Draw selects the Draw tool" (PCmd 14) 2
  Click-Ribbon Stroke8
  Check "ribbon 8 px selects the third stroke" (PCmd 22) 2
  Click-Ribbon Red
  Check "palette red is the active color" (Hex (PCmd 19)) "D93025"
  Drag 100 60 300 120
  Check "a drag draws one ink stroke" "$(PCmd 6) $(PCmd 12 -1)" "1 2"
  Check "the ink is red and 8 px" "$(Hex (PCmd 16 -1)) $(PCmd 17 -1)" "D93025 80"
  Check "an edit marks the PDF modified" (PCmd 15) 1
  Check "the title shows the unsaved mark" (Title $main) "*doc.pdf - RENotepad"

  # Shapes: an arrow, then a 2 px blue rectangle.
  Click-Ribbon Arrow
  Check "ribbon Arrow selects the Shapes tool" (PCmd 14) 5
  Drag 100 150 300 220
  Check "a drag draws an arrow" "$(PCmd 6) $(PCmd 12 -1)" "2 11"
  Click-Ribbon Rect
  Click-Ribbon Stroke2
  Click-Ribbon Blue
  Drag 400 60 600 200
  Check "a drag draws a rectangle" "$(PCmd 6) $(PCmd 12 -1) $(PCmd 17 -1) $(Hex (PCmd 16 -1))" "3 12 20 1A73E8"
  $tiny = At 610 300
  Mouse 0x201 1 $tiny; Mouse 0x202 0 $tiny
  Check "a click without a drag adds no shape" (PCmd 6) 3

  # Text tool at 18 pt: click, type, Enter.
  Click-Ribbon Text
  PCmd 4 3 | Out-Null
  $c = At 100 260
  Mouse 0x201 1 $c; Mouse 0x202 0 $c
  Start-Sleep -Milliseconds 150
  $edit = Find-Class $script:pv "Edit"
  Check "the Text tool opens a text box" ($edit -ne [IntPtr]::Zero) $true
  if ($edit -ne [IntPtr]::Zero) {
    [Q]::SendMessageW($edit, 0x0C, [IntPtr]::Zero, "Signed: RE") | Out-Null   # WM_SETTEXT
    [Q]::SendMessageW($edit, 0x100, [IntPtr]0x0D, [IntPtr]::Zero) | Out-Null  # WM_KEYDOWN VK_RETURN
    Start-Sleep -Milliseconds 300
  }
  Check "Enter commits an 18 pt text" "$(PCmd 6) $(PCmd 12 -1) $(PCmd 18 -1)" "4 1 18"

  # Undo and redo: ribbon buttons and Edit menu (Ctrl+Z / Ctrl+Y).
  Click-Ribbon Undo
  Check "ribbon Undo takes back the text" (PCmd 6) 3
  Cmd $main 16 # Edit > Undo
  Check "Edit > Undo takes back the rectangle" (PCmd 6) 2
  Check "undo and redo are both possible" (PCmd 9) 3
  Cmd $main 28 # Edit > Redo
  Check "Edit > Redo puts the rectangle back" "$(PCmd 6) $(PCmd 12 -1)" "3 12"
  Click-Ribbon Redo
  Check "ribbon Redo puts the text back" "$(PCmd 6) $(PCmd 12 -1)" "4 1"
  Check "nothing is left to redo" (PCmd 9) 1

  # Eraser on the rectangle's left edge, then undo the erase.
  Click-Ribbon Eraser
  $e = At 400 130
  Mouse 0x201 1 $e; Mouse 0x202 0 $e
  Check "the eraser takes the rectangle" (PCmd 6) 3
  $in = At 500 130
  Mouse 0x201 1 $in; Mouse 0x202 0 $in
  Check "a click inside an empty box erases nothing" (PCmd 6) 3
  Cmd $main 16
  Check "undo brings the erased rectangle back" "$(PCmd 6) $(PCmd 12 2)" "4 12"

  # Narrow window (as with the folder pane open): the ribbon scrolls.
  Show-Ghost $main 560 607
  Start-Sleep -Milliseconds 300
  $max = PCmd 13
  Check "a narrow window scrolls the ribbon" ($max -gt 0) $true
  if ($ShotDir) {
    New-Item -ItemType Directory -Force $ShotDir | Out-Null
    $narrow = Join-Path $ShotDir "pdf_ribbon_narrow.png"; Snap $main $narrow; Crop-ToFrame $main $narrow
  }
  $vr = New-Object int[] 4; [Q]::GetWindowRect($script:pv, $vr) | Out-Null
  $at = [Int64](($vr[0] + 200) -band 0xFFFF) -bor ([Int64](($vr[1] + 30) -band 0xFFFF) -shl 16)
  for ($i = 0; $i -lt 30; $i++) { Mouse 0x20A ([Int64]0xFF880000) $at } # WM_MOUSEWHEEL, one notch down
  Start-Sleep -Milliseconds 200
  Check "the wheel over the ribbon scrolls it to the end" (PCmd 20) $max
  Check "Save shows at the scrolled end" ((PCmd 11 $R.Save) -ge 0) $true
  if ($ShotDir) {
    $end = Join-Path $ShotDir "pdf_ribbon_narrow_end.png"; Snap $main $end; Crop-ToFrame $main $end
  }
  Click-Ribbon ScrollLeft
  Check "the left arrow scrolls back" ((PCmd 20) -lt $max) $true
  Show-Ghost $main 1400 700
  Start-Sleep -Milliseconds 300

  if ($ShotDir) {
    Click-Ribbon Rect
    Start-Sleep -Milliseconds 300
    $dark = Join-Path $ShotDir "pdf_ribbon_dark.png"; Snap $main $dark; Crop-ToFrame $main $dark
    Cmd $main 44 # gear > Dark mode off
    Start-Sleep -Milliseconds 500
    $light = Join-Path $ShotDir "pdf_ribbon_light.png"; Snap $main $light; Crop-ToFrame $main $light
    Cmd $main 44
    Start-Sleep -Milliseconds 300
    "SHOTS $dark $light $narrow $end"
  }

  # Save (Ctrl+S) bakes the annotations into the file.
  Cmd $main 4
  Start-Sleep -Milliseconds 800
  Check "Save clears the edits and the modified mark" "$(PCmd 6) $(PCmd 15) $(PCmd 9)" "0 0 0"
  Check "the title drops the unsaved mark" (Title $main) "doc.pdf - RENotepad"
  $bytes = [IO.File]::ReadAllText($Pdf, [Text.Encoding]::GetEncoding(28591))
  Check "saved: red 8 px ink (6 pt on Letter)" ($bytes -match "0\.851 0\.188 0\.145 RG 6\.00 w 1 J 1 j [0-9.]+ [0-9.]+ m") $true
  Check "saved: the arrow is a shaft and a head" ([regex]::Matches($bytes, "0\.851 0\.188 0\.145 RG 6\.00 w 1 J 1 j [0-9. ml]+ l S [0-9. ml]+ l S Q").Count) 1
  Check "saved: blue 2 px rectangle" ($bytes -match "0\.102 0\.451 0\.910 RG 1\.50 w 1 J 1 j [0-9.]+ [0-9.]+ 1(49|50)\.\d\d 10[45]\.\d\d re S Q") $true
  Check "saved: the text" ($bytes -match "\(Signed: RE\) Tj") $true
  $leftover = @(Get-ChildItem $Dir -Force -Filter ".renotepad_pdf_tmp_*").Count
  Check "save leaves no temp file" $leftover 0

  # Saved and unmodified: closing does not ask.
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Check "the window closes without a prompt" ($p.WaitForExit(5000)) $true
} finally {
  if ($p) { Get-Process -Id $p.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
