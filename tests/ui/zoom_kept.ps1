# Issue #141: the zoom stays after a restart and new tabs start with it. Also for
# Ctrl+wheel, the limits, a wrong value in the settings, and tabs with a zoom of
# their own that the session brings back.
# Usage: pwsh tests/ui/zoom_kept.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"

try {
  $f = File 'a.txt' ("one`r`ntwo`r`nthree`r`n" * 40); $f2 = File 'b.txt' ("four`r`nfive`r`n" * 40)
  Start-App $f
  Check 'a new user has 100 %' (Zoom) 100
  $h100 = Line-Height (Editor)
  1..5 | ForEach-Object { Cmd $main 40 }
  Check 'Zoom in, five times' (Zoom) 150
  $h150 = Line-Height (Editor)
  Check "the text is larger ($h100 px, then $h150 px)" ([Math]::Abs($h150 / $h100 - 1.5) -lt 0.12) $true
  Cmd $main 1
  Check 'a new tab has the zoom' (Zoom) 150
  Type-Text (Editor) "x`r`ny`r`nz"
  Check 'its text is as large' (Line-Height (Editor)) $h150
  [Q]::SendMessageW((Editor), 0xC, [IntPtr]::Zero, '') | Out-Null; Msg (Editor) 0xB9 0 | Out-Null
  Check-Soon 'the settings have it before the window closes' { Setting iZoom } 150
  Stop-App -Kill
  Start-App $f
  Check 'a restart keeps it' (Zoom) 150
  Check 'and shows the text as large' (Line-Height (Editor)) $h150
  Wheel (Editor) 120 1 8; Start-Sleep -Milliseconds 200
  $z = Zoom; Check "Ctrl+wheel zooms in ($z %)" ([int]$z -gt 150) $true
  Cmd $main 1; Check 'a new tab has the zoom of the wheel' (Zoom) $z
  Check-Soon 'the settings have it' { Setting iZoom } $z
  Cmd $main 42; Check 'Reset' (Zoom) 100
  Check-Soon 'the settings have the reset' { Setting iZoom } 100
  1..60 | ForEach-Object { [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]40, [IntPtr]::Zero) | Out-Null }; Start-Sleep -Milliseconds 800
  Check 'the largest zoom' (Zoom) 500
  1..60 | ForEach-Object { [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]41, [IntPtr]::Zero) | Out-Null }; Start-Sleep -Milliseconds 800
  Check 'the smallest zoom' (Zoom) 10
  Stop-App
  foreach ($bad in 0, 9, 501, 99999) { Set-Setting iZoom $bad; Start-App; Check "a stored zoom of $bad is not used" (Zoom) 100; Stop-App -Kill }

  # Each tab keeps the zoom it had.
  Set-Setting iZoom 100; Set-Setting fAutosave 1
  Start-App $f, $f2
  Check 'two tabs' (Tab 3) 2
  1..3 | ForEach-Object { Cmd $main 40 }
  $active = Title $main; Check 'one tab has 130 %' (Zoom) 130
  Cmd $main 12; Check 'the other tab keeps 100 %' (Zoom) 100
  Cmd $main 12; Start-Sleep -Seconds 3; Stop-App
  Start-App
  Check 'the session brings the tabs back' (Tab 3) 2
  Check 'the same tab is active' (Title $main) $active
  Check 'with its zoom' (Zoom) 130
  Cmd $main 12; Check 'and the other with its own' (Zoom) 100
  Stop-App
} finally { Clean-Up }
if ($script:failed) { exit 1 }
