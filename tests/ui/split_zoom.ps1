# Split panes with a zoom of their own: zoom in one pane leaves the others, also
# Ctrl+wheel over a pane that is not active, the status bar follows the active pane,
# and the panes keep it when the layout changes, the split closes and after a restart.
# Usage: pwsh tests/ui/split_zoom.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"

function Heights { (0..2 | ForEach-Object { Line-Height ([IntPtr](Tab 4 $_)) }) -join ',' }
function Activate($i) { $e = [IntPtr](Tab 4 $i); [Q]::PostMessageW($e, 0x201, [IntPtr]1, [IntPtr]0x100040) | Out-Null; [Q]::PostMessageW($e, 0x202, [IntPtr]::Zero, [IntPtr]0x100040) | Out-Null; Start-Sleep -Milliseconds 300 }
try {
  $f = 'a', 'b', 'c' | ForEach-Object { File "$_.txt" ("text of $_`r`n" * 200) }
  Set-Setting fAutosave 1
  Start-App $f 1400 800; Cmd $main 78
  Cmd $main 83; Cmd $main 88 # columns, and one more pane
  Check 'three panes' (Editors).Count 3
  $h = Line-Height ([IntPtr](Tab 4 0)); Check 'all with one text size' (Heights) "$h,$h,$h"
  Activate 0; Check 'a click makes a pane active' (Tab 0) 0
  1..5 | ForEach-Object { Cmd $main 40 }
  $big = Line-Height ([IntPtr](Tab 4 0))
  Check "zoom changes the active pane only ($h px, then $big px)" "$($big -gt $h * 1.3) $(Heights)" "True $big,$h,$h"
  Check 'the status bar has its zoom' (Zoom) 150
  Activate 1; Check 'and that of the next pane' (Zoom) 100
  Wheel ([IntPtr](Tab 4 2)) -120 3 8; Start-Sleep -Milliseconds 300
  $small = Line-Height ([IntPtr](Tab 4 2))
  Check "Ctrl+wheel over a pane that is not active changes that pane only ($small px)" "$($small -lt $h) $(Heights)" "True $big,$h,$small"
  Check 'the active pane stays active, with its zoom' "$(Tab 0) $(Zoom)" '1 100'
  Activate 2; $z = Zoom; Check "its zoom shows when it gets active ($z %)" ([int]$z -lt 100) $true
  foreach ($c in 84, 85, 87) { Cmd $main $c; Check "layout $($c): each pane keeps its size" (Heights) "$big,$h,$small" }
  Cmd $main 32; Check 'with word wrap too' (Heights) "$big,$h,$small"; Cmd $main 32
  Start-Sleep -Seconds 3; Stop-App
  Start-App @() 1400 800
  Check 'a restart brings back the size of each pane' (Heights) "$big,$h,$small"
  Check 'and the zoom of the active one' (Zoom) $z
  Cmd $main 82; Check 'without the split the tab has its zoom' (Zoom) $z
  Cmd $main 12; Check 'and so has the next' (Zoom) 150

  # One file in two panes has one zoom.
  1..2 | ForEach-Object { Cmd $main 10 }; Check 'one tab stays' (Tab 3) 1
  $one = Line-Height (Editor); Cmd $main 81; $two = Editors
  Check 'one file in two panes' $two.Count 2
  if ($two.Count -eq 2) {
    Check 'both with its zoom' "$(Line-Height $two[0]),$(Line-Height $two[1])" "$one,$one"
    Wheel $two[1] 120 3 8; Start-Sleep -Milliseconds 300
    Check 'Ctrl+wheel in the second pane changes both' "$((Line-Height $two[0]) -gt $one) $((Line-Height $two[0]) -eq (Line-Height $two[1]))" 'True True'
  }
} finally { Clean-Up }
if ($script:failed) { exit 1 }
