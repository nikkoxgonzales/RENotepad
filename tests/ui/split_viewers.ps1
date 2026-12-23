# Split view with a PDF, a Markdown page, a table and a picture in the panes: each shows
# in its own place in each layout, none covers another, text goes to the editor beside
# them, and the panes change, close and come back without a crash.
# Usage: pwsh tests/ui/split_viewers.ps1 [-Exe target\release\RENotepad.exe] [-ShotDir dir]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$ShotDir = (Join-Path $env:TEMP 'renotepad-split-viewers'))
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe -ShotDir $ShotDir; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"

$classes = 'Edit', 'RICHEDIT50W', 'RENotepadPdfView', 'RENotepadTableView', 'RENotepadImageView'
function Panes { $script:panes = @(foreach ($c in $classes) { foreach ($h in (Kids $c)) { $r = [W]::Rect($main, $h); if ($r[2] - $r[0] -gt 100 -and $r[3] - $r[1] -gt 100) { [pscustomobject]@{ Class = $c -replace 'RENotepad|View'; Hwnd = $h; Rect = $r } } } }); ($script:panes | ForEach-Object Class | Sort-Object) -join ',' }
function Covered { Panes | Out-Null; Overlap @($script:panes | ForEach-Object { , $_.Rect }) }
function Shot($n) { Snap $main (Join-Path $ShotDir "$n.png") }
function Pane-Of($class) { Panes | Out-Null; ($script:panes | Where-Object Class -eq $class | Select-Object -First 1).Hwnd }
New-Item -ItemType Directory -Force $ShotDir | Out-Null
try {
  $txt = File 'notes.txt' ("a line of text`r`n" * 100); $md = File 'page.md' ("# Page`r`n`r`nSome **bold** text.`r`n`r`n" * 30)
  $pdf = Fixture 'pdf-small.pdf'; $png = Fixture 'image-small.png'; $csv = File 'table.csv' ("name,count`r`n" + ("lamp,42`r`n" * 50))

  Start-App $txt, $pdf 1400 800; Cmd $main 78
  Wait-For { (Kids 'RENotepadPdfView').Count -eq 1 }
  Cmd $main 83; Start-Sleep -Milliseconds 700
  Check 'a text and a PDF side by side' (Panes) 'Edit,Pdf'
  Check 'none covers the other' (Covered) 'none'
  Check 'the PDF pane has a page in it' ((Colors (Pane-Of 'Pdf')).Count -gt 5) $true
  Shot 'text-pdf'
  $e = [IntPtr](Tab 4 0); Type-Text $e 'typed beside a PDF '
  Check 'text goes to the editor beside it' (Text $e).StartsWith('typed beside a PDF ') $true
  Wheel (Pane-Of 'Pdf') -120 5; Start-Sleep -Milliseconds 300
  Check 'the wheel over the PDF leaves the text' (Top-Line $e) 0
  foreach ($c in 84, 85, 86, 87) { Cmd $main $c; Start-Sleep -Milliseconds 300; Check "layout $($c): both show" (Panes) 'Edit,Pdf'; Check "layout $($c): none covers the other" (Covered) 'none' }
  Cmd $main 89; Start-Sleep -Milliseconds 300; Check 'closing a pane leaves one view' ((Panes) -split ',').Count 1
  Cmd $main 82; Check 'the tabs are still there' (Tab 3) 2
  Check 'the window lives' $p.HasExited $false
  Stop-App -Kill

  # A Markdown page in a pane.
  Start-App $txt, $md 1400 800; Cmd $main 78
  Check 'the Markdown tab' (Title $main) 'page.md - RENotepad'
  Cmd $main 54; Check 'its page shows' (Panes) 'RICHEDIT50W'
  Cmd $main 83; Start-Sleep -Milliseconds 500
  Check 'a page and a text side by side' (Panes) 'Edit,RICHEDIT50W'
  Check 'none covers the other' (Covered) 'none'
  Shot 'page-text'
  Cmd $main 40; Check 'zoom in the page' (Zoom) 110
  Cmd $main 54; Start-Sleep -Milliseconds 300; Check 'Preview off: two editors' (Panes) 'Edit,Edit'
  Cmd $main 54; Start-Sleep -Milliseconds 300; Check 'and on again' (Panes) 'Edit,RICHEDIT50W'
  Cmd $main 82; Cmd $main 54; Cmd $main 80; Start-Sleep -Milliseconds 700 # the live Markdown split, from one pane
  Check 'the live split has the editor and the page' (Panes) 'Edit,RICHEDIT50W'
  Check 'none covers the other there' (Covered) 'none'
  Cmd $main 82; Stop-App -Kill

  # Four views at one time, dark and light.
  Start-App $txt, $pdf, $png, $csv 1500 900; Cmd $main 78
  Cmd $main 85; Start-Sleep -Seconds 1
  foreach ($theme in 'dark', 'light') {
    Check "$($theme): four panes with four views" (Panes) 'Edit,Image,Pdf,Table'
    Check "$($theme): none covers another" (Covered) 'none'
    Shot "four-$theme"
    foreach ($x in $script:panes) { Check "$($theme): $($x.Class) shows something" ((Colors $x.Hwnd).Count -gt 3) $true }
    Cmd $main 44; Start-Sleep -Milliseconds 500
  }
  [Q]::SetWindowPos($main, [IntPtr]::Zero, 0, 0, 900, 600, 0x16) | Out-Null; Start-Sleep -Milliseconds 500
  Check 'a smaller window: none covers another' (Covered) 'none'
  1..3 | ForEach-Object { Cmd $main 89 }
  Check 'the window lives with one pane' "$($p.HasExited) $(Tab 3)" 'False 4'
} finally { Clean-Up }
if ($script:failed) { exit 1 }
