# Status bar segments and the contextual File / Edit / View commands on
# image, PDF, table, text and large-file tabs, end to end and focus-free.
# Reads the real status bar (WM_GETTEXT joins the parts with " | "), clicks its
# Page and Zoom parts with mouse messages at the points that the bar reports
# (WM_APP+60), and drives File > New image, File > Properties, Edit > Go to
# (PDF), Edit > Clear canvas, View > Zoom, Fit to window and Layers panel.
# Not covered here: the clipboard commands (New image from clipboard, Paste as
# new layer), Reveal in File Explorer and Print. They would change the user's
# clipboard or show a window on the user's screen.
# -ShotDir saves dark and light screenshots of the image and PDF tabs.
# Usage: pwsh tests/ui/status_and_menus.ps1 [-Exe target\debug\RENotepad.exe] [-ShotDir dir]
param(
  [string]$Exe = (Join-Path $PSScriptRoot "..\..\target\debug\RENotepad.exe"),
  [string]$ShotDir = ""
)
. "$PSScriptRoot\lib.ps1"
$script:failed = $false
$Dir = Join-Path $env:TEMP ("renotepad-status-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Path $Dir | Out-Null

$WM_IMAGE_CMD = 0x8000 + 50
$WM_PDF_CMD = 0x8000 + 52
$WM_STATUS_PART = 0x8000 + 60
$POS = 0; $ZOOM = 3; $EOL = 4; $ENCODING = 5

# Test files: a 64x48 white PNG, a two-page Letter PDF, a CSV, a text file, a big log.
$Png = Join-Path $Dir "pic.png"
$bmp = New-Object System.Drawing.Bitmap 64, 48
$g = [System.Drawing.Graphics]::FromImage($bmp); $g.Clear([System.Drawing.Color]::White); $g.Dispose()
$bmp.Save($Png, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
function New-TestPdf($path) {
  $page = { param($c) "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents $c 0 R /Resources << /Font << /F1 7 0 R >> >> >>" }
  $stream = { param($s) "<< /Length $($s.Length) >>`nstream`n$s`nendstream" }
  $objs = @('<< /Type /Catalog /Pages 2 0 R >>', '<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>', (& $page 4),
    (& $stream 'BT /F1 24 Tf 72 720 Td (Page 1) Tj ET'), (& $page 6), (& $stream 'BT /F1 24 Tf 72 720 Td (Page 2) Tj ET'),
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>')
  $sb = New-Object Text.StringBuilder
  [void]$sb.Append("%PDF-1.4`n")
  $offs = @()
  for ($i = 0; $i -lt $objs.Count; $i++) { $offs += $sb.Length; [void]$sb.Append("$($i + 1) 0 obj`n$($objs[$i])`nendobj`n") }
  $x = $sb.Length
  [void]$sb.Append("xref`n0 $($objs.Count + 1)`n0000000000 65535 f `n")
  foreach ($o in $offs) { [void]$sb.Append(('{0:D10} 00000 n ' -f $o) + "`n") }
  [void]$sb.Append("trailer`n<< /Size $($objs.Count + 1) /Root 1 0 R >>`nstartxref`n$x`n%%EOF`n")
  [IO.File]::WriteAllText($path, $sb.ToString(), [Text.Encoding]::ASCII)
}
$Pdf = Join-Path $Dir "doc.pdf"; New-TestPdf $Pdf
$Csv = Join-Path $Dir "data.csv"
[IO.File]::WriteAllText($Csv, "name,city`r`nAna,Manila`r`nBo,Cebu`r`nCy,Davao`r`n")
$Txt = Join-Path $Dir "note.txt"
[IO.File]::WriteAllText($Txt, "hello`r`nworld")
$Big = Join-Path $Dir "huge.log"
("INFO line of log data for the status bar test`r`n" * 4000) | Set-Content -Path $Big -Encoding UTF8

function Find-Visible($main, $cls) {
  $script:found = [IntPtr]::Zero
  [Q]::EnumChildWindows($main, { param($h, $l)
    $c = New-Object Text.StringBuilder 64
    [Q]::GetClassNameW($h, $c, 64) | Out-Null
    if ($c.ToString() -eq $cls -and (([Q]::GetWindowLongPtrW($h, -16).ToInt64()) -band 0x10000000) -ne 0) { $script:found = $h; return $false }
    $true
  }, [IntPtr]::Zero) | Out-Null
  $script:found
}
function Bar() { Start-Sleep -Milliseconds 250; Text $script:status }
function Part($i) { [Q]::SendMessageW($script:status, $WM_STATUS_PART, [IntPtr]$i, [IntPtr]::Zero).ToInt64() }
# Clicks a status bar part where the bar says it is (the real hit test runs).
function Click-Part($i) {
  $x = Part $i
  if ($x -lt 0) { "FAIL click part $i : it takes no click"; $script:failed = $true; return }
  [Q]::SendMessageW($script:status, 0x202, [IntPtr]::Zero, [IntPtr]($x -bor (10 -shl 16))) | Out-Null # WM_LBUTTONUP
  Start-Sleep -Milliseconds 400
}
function Has($name, $text, $want) {
  if ($text.Contains($want)) { "PASS $name" } else { "FAIL $name : [$text] has no [$want]"; $script:failed = $true }
}
function ICmd($cmd, [Int64]$arg = 0) { [Q]::SendMessageW($script:iv, $WM_IMAGE_CMD, [IntPtr]$cmd, [IntPtr]$arg).ToInt64() }
function PCmd($cmd, [Int64]$arg = 0) { [Q]::SendMessageW($script:pv, $WM_PDF_CMD, [IntPtr]$cmd, [IntPtr]$arg).ToInt64() }
function Start-App($file) {
  if ($script:p) { Get-Process -Id $script:p.Id -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Milliseconds 300 }
  $script:p = Start-Process $Exe -ArgumentList "`"$file`"" -WindowStyle Hidden -PassThru
  $script:main = Wait-Top $script:p.Id "RENotepad" ([NullString]::Value)
  Show-Ghost $script:main
  Start-Sleep -Milliseconds 400
  $script:status = Find-Visible $script:main "RENotepadStatus"
}
function Shot($name) {
  if (-not $ShotDir) { return }
  New-Item -ItemType Directory -Force $ShotDir | Out-Null
  $dark = Join-Path $ShotDir "$($name)_dark.png"; Snap $script:main $dark; Crop-ToFrame $script:main $dark
  Cmd $script:main 44; Start-Sleep -Milliseconds 400
  $light = Join-Path $ShotDir "$($name)_light.png"; Snap $script:main $light; Crop-ToFrame $script:main $light
  Cmd $script:main 44; Start-Sleep -Milliseconds 300
  "SHOTS $dark $light"
}

try {
  # ---------------------------------------------------------------- image tab
  Start-App $Png
  $script:iv = Find-Visible $main "RENotepadImageView"
  Check "the PNG opens in the image view" ($script:iv -ne [IntPtr]::Zero) $true
  $s = Bar
  Has "image: canvas size" $s "64 x 48 px"
  Has "image: format and depth" $s "PNG · 32-bit"
  Has "image: layer and tool" $s "Layer 1 · View (drag to pan)"
  Check "image: file size on disk" ($s -match '\| \d+(\.\d)? (B|KB) \|') $true
  Check "image: zoom percent" ($s -match '\| \d+% \|') $true
  Check "image: Ln/Col and line endings are gone" ($s.Contains("Ln ") -or $s.Contains("CRLF")) $false
  Check "image: the pixel position is not a button" (Part $POS) -1
  Check "image: size and format open no menu" "$(Part $EOL) $(Part $ENCODING)" "-1 -1"

  # A selection drag shows its size while the button is down, then the pixel under
  # the mouse. A plain hover cannot be tested here: the real mouse is not over the
  # window, so Windows sends WM_MOUSELEAVE at once (a drag does not track the leave).
  ICmd 1 1 | Out-Null # Select tool
  $a = ICmd 17 (10 -bor (10 -shl 16)); $b = ICmd 17 (30 -bor (25 -shl 16))
  [Q]::SendMessageW($script:iv, 0x201, [IntPtr]1, [IntPtr]$a) | Out-Null # WM_LBUTTONDOWN
  [Q]::SendMessageW($script:iv, 0x200, [IntPtr]1, [IntPtr]$b) | Out-Null # WM_MOUSEMOVE
  $s = Bar
  Check "image: a drag shows its size" ($s -match '^Sel: 2\d x 1\d px \|') $true
  Has "image: the Select tool" $s "Layer 1 · Rectangular selection"
  [Q]::SendMessageW($script:iv, 0x202, [IntPtr]0, [IntPtr]$b) | Out-Null # WM_LBUTTONUP
  Check "image: then the pixel under the mouse" ((Bar) -match '^30, 25 px \|') $true
  [Q]::SendMessageW($script:iv, 0x2A3, [IntPtr]0, [IntPtr]0) | Out-Null # WM_MOUSELEAVE
  Check "image: off the image the selection size shows" ((Bar) -match '^Sel: 2\d x 1\d px \|') $true
  ICmd 1 0 | Out-Null # Hand again

  # Zoom: the status part toggles Fit / 100 %; Ctrl+0 is 100 %; View > Fit to window fits.
  $fit0 = (ICmd 34) -shr 16
  Click-Part $ZOOM
  $z = ICmd 34
  Check "image: a zoom click leaves Fit for 100 %" "$($fit0) $($z -shr 16) $($z -band 0xFFFF)" "1 0 100"
  Has "image: the bar shows 100%" (Bar) "| 100% |"
  Click-Part $ZOOM
  Check "image: a second zoom click fits again" ((ICmd 34) -shr 16) 1
  Cmd $main 42
  $z = ICmd 34
  Check "image: Ctrl+0 is 100 %" "$($z -shr 16) $($z -band 0xFFFF)" "0 100"
  Cmd $main 40
  Check "image: Ctrl+Plus zooms in" ((ICmd 34) -band 0xFFFF) 125
  Cmd $main 41
  Check "image: Ctrl+Minus zooms out" ((ICmd 34) -band 0xFFFF) 100
  Cmd $main 156
  Check "image: View > Fit to window fits" ((ICmd 34) -shr 16) 1

  # View > Layers panel opens and closes the panel.
  Cmd $main 157
  Check "image: View > Layers panel opens the panel" ((ICmd 32 1) -ge 0) $true
  Cmd $main 157
  Check "image: a second click closes it" (ICmd 32 1) -1

  # Edit > Clear canvas erases the layer (PNG: transparent); Undo brings it back.
  Cmd $main 155
  $c = [uint32]((ICmd 33 (5 -bor (5 -shl 16))) -band 0xFFFFFFFF)
  Check "image: Clear canvas makes the PNG layer transparent" (($c -shr 24) -band 0xFF) 0
  Check "image: Clear canvas marks the image modified" (ICmd 16) 1
  Cmd $main 16
  $c = [uint32]((ICmd 33 (5 -bor (5 -shl 16))) -band 0xFFFFFFFF)
  Check "image: Undo brings the white back" ("{0:X8}" -f $c) "FFFFFFFF"
  Check "image: Undo clears the modified mark" (ICmd 16) 0

  # File > Properties opens a dialog for the tab, with Resize for an image.
  Cmd $main 153
  $props = Wait-Top $p.Id 'RENotepadDialog' 'Properties - pic.png'
  Check "image: File > Properties opens" ($props -ne [IntPtr]::Zero) $true
  if ($ShotDir -and $props -ne [IntPtr]::Zero) { $f = Join-Path $ShotDir "properties_image.png"; Snap $props $f; "SHOTS $f" }
  Cmd $props 1
  Check "image: OK closes Properties" ([Q]::Top($p.Id, 'RENotepadDialog', [NullString]::Value) -eq [IntPtr]::Zero) $true

  Shot "status_image"

  # File > New image: a refused size, then a transparent 80 x 40 canvas in a new tab.
  Cmd $main 150
  $dlg = Wait-Top $p.Id 'RENotepadDialog' 'New image'
  Check "File > New image opens its dialog" ($dlg -ne [IntPtr]::Zero) $true
  [Q]::SendMessageW([Q]::GetDlgItem($dlg, 258), 0x0C, [IntPtr]::Zero, '0 x 40') | Out-Null
  Cmd $dlg 1
  $err = [Q]::Owned($p.Id, 'RENotepadDialog', $dlg)
  Check "New image refuses a zero width" ($err -ne [IntPtr]::Zero) $true
  Cmd $err 1
  [Q]::SendMessageW([Q]::GetDlgItem($dlg, 258), 0x0C, [IntPtr]::Zero, '80 x 40') | Out-Null
  Cmd $dlg 1002 # Transparent
  Start-Sleep -Milliseconds 300
  $script:iv = Find-Visible $main "RENotepadImageView"
  $wh = ICmd 15
  Check "New image makes an 80 x 40 canvas" "$($wh -band 0xFFFF)x$($wh -shr 16)" "80x40"
  $c = [uint32]((ICmd 33 0) -band 0xFFFFFFFF)
  Check "Transparent makes a transparent canvas" (($c -shr 24) -band 0xFF) 0
  $s = Bar
  Has "new image: canvas size" $s "80 x 40 px"
  Has "new image: not on disk" $s "Unsaved"
  Has "new image: PNG" $s "PNG · 32-bit"
  Check "new image: not modified until an edit" (ICmd 16) 0
  Check "new image: its own tab" ((Title $main) -like "Untitled*") $true

  # ---------------------------------------------------------------- PDF tab
  Start-App $Pdf
  $script:pv = Find-Visible $main "RENotepadPdfView"
  Check "the PDF opens in the PDF view" ($script:pv -ne [IntPtr]::Zero) $true
  $s = Bar
  Has "pdf: page of pages" $s "Page 1 of 2"
  Has "pdf: tool" $s "Hand"
  Has "pdf: page size" $s "612 x 792 pt"
  Has "pdf: zoom mode" $s "| Fit width |"
  Has "pdf: format" $s "| PDF"
  Check "pdf: file size on disk" ($s -match '\| \d+(\.\d)? (B|KB) \|') $true
  Check "pdf: size and format open no menu" "$(Part $EOL) $(Part $ENCODING)" "-1 -1"

  # A click on "Page 1 of 2" opens Go to page.
  Click-Part $POS
  $go = Wait-Top $p.Id 'RENotepadDialog' 'Go to page'
  Check "pdf: a click on the page opens Go to page" ($go -ne [IntPtr]::Zero) $true
  [Q]::SendMessageW([Q]::GetDlgItem($go, 258), 0x0C, [IntPtr]::Zero, '2') | Out-Null
  Cmd $go 1
  Start-Sleep -Milliseconds 300
  Check "pdf: Go to page 2 shows page 2" (PCmd 21) 1
  Has "pdf: the bar follows" (Bar) "Page 2 of 2"
  # Ctrl+G: a page past the end is refused, then page 1 works.
  Cmd $main 25
  $go = Wait-Top $p.Id 'RENotepadDialog' 'Go to page'
  Check "pdf: Ctrl+G opens Go to page" ($go -ne [IntPtr]::Zero) $true
  [Q]::SendMessageW([Q]::GetDlgItem($go, 258), 0x0C, [IntPtr]::Zero, '5') | Out-Null
  Cmd $go 1
  $err = [Q]::Owned($p.Id, 'RENotepadDialog', $go)
  Check "pdf: page 5 of 2 is refused" ($err -ne [IntPtr]::Zero) $true
  Cmd $err 1
  [Q]::SendMessageW([Q]::GetDlgItem($go, 258), 0x0C, [IntPtr]::Zero, '1') | Out-Null
  Cmd $go 1
  Start-Sleep -Milliseconds 300
  Check "pdf: Go to page 1" (PCmd 21) 0

  # Zoom: the status part toggles Fit width / 100 %; Ctrl+0 is 100 %; Fit to window is Fit width.
  Click-Part $ZOOM
  $z = PCmd 23
  Check "pdf: a zoom click goes to 100 %" "$($z -band 0xFF) $($z -shr 8)" "2 100"
  Has "pdf: the bar shows 100%" (Bar) "| 100% |"
  Click-Part $ZOOM
  Check "pdf: a second zoom click is Fit width" ((PCmd 23) -band 0xFF) 0
  Cmd $main 42
  $z = PCmd 23
  Check "pdf: Ctrl+0 is 100 %" "$($z -band 0xFF) $($z -shr 8)" "2 100"
  Cmd $main 40
  Check "pdf: Ctrl+Plus zooms in" ((PCmd 23) -shr 8) 125
  Cmd $main 156
  Check "pdf: View > Fit to window is Fit width" ((PCmd 23) -band 0xFF) 0

  Cmd $main 153
  $props = Wait-Top $p.Id 'RENotepadDialog' 'Properties - doc.pdf'
  Check "pdf: File > Properties opens" ($props -ne [IntPtr]::Zero) $true
  if ($ShotDir -and $props -ne [IntPtr]::Zero) { $f = Join-Path $ShotDir "properties_pdf.png"; Snap $props $f; "SHOTS $f" }
  Cmd $props 1

  Shot "status_pdf"

  # ---------------------------------------------------------------- table tab
  Start-App $Csv
  $s = Bar
  Has "csv: rows and columns" $s "3 rows x 2 cols"
  Has "csv: columns" $s "2 columns"
  Has "csv: format" $s "| CSV"
  Check "csv: file size on disk" ($s -match '\| \d+ B \|') $true
  $lv = Find-Visible $main "SysListView32"
  [Q]::SendMessageW($lv, 0x100, [IntPtr]0x24, [IntPtr]::Zero) | Out-Null # WM_KEYDOWN Home
  [Q]::SendMessageW($lv, 0x101, [IntPtr]0x24, [IntPtr]::Zero) | Out-Null
  Has "csv: the selected row" (Bar) "Row 1 of 3"
  Check "csv: nothing in the bar takes a click" "$(Part $POS) $(Part $ZOOM) $(Part $EOL) $(Part $ENCODING)" "-1 -1 -1 -1"

  # ---------------------------------------------------------------- text tab
  Start-App $Txt
  $s = Bar
  Has "text: Ln/Col" $s "Ln 1, Col 1"
  Has "text: characters" $s "11 characters"
  Has "text: line endings" $s "Windows (CRLF)"
  Has "text: encoding" $s "UTF-8"
  Check "text: line endings and encoding take a click, Ln/Col and zoom do not" "$((Part $EOL) -ge 0) $((Part $ENCODING) -ge 0) $(Part $POS) $(Part $ZOOM)" "True True -1 -1"

  # ---------------------------------------------------------------- large-file gate
  $env:RENOTEPAD_LARGE_FILE_BYTES = "65536"
  Start-App $Big
  Remove-Item Env:RENOTEPAD_LARGE_FILE_BYTES -ErrorAction SilentlyContinue
  $s = Bar
  Has "gate: large file" $s "Large file"
  Has "gate: read-only" $s "Read-only gate"
  Check "gate: size on disk" ($s -match '\| \d+(\.\d)? KB \|') $true
} finally {
  Remove-Item Env:RENOTEPAD_LARGE_FILE_BYTES -ErrorAction SilentlyContinue
  if ($script:p) { Get-Process -Id $script:p.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
