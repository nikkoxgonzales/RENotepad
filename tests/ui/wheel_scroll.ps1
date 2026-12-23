# The mouse wheel in long plain text: one notch moves by the lines of the Windows
# setting, up again is the same way back, both ends stop, small touchpad steps add
# up, and it is the same with word wrap, with smooth scrolling, over the line
# numbers and in the second pane of a split.
# Usage: pwsh tests/ui/wheel_scroll.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"

$lines = [W]::WheelLines()
if ($lines -eq 0 -or $lines -gt 100) { "SKIP: the wheel of this PC moves $lines lines"; Clean-Up; exit 0 }
try {
  $sb = New-Object Text.StringBuilder
  for ($i = 1; $i -le 60000; $i++) { [void]$sb.Append("line $i of a long plain text file, with some words in it`r`n") }
  $f = File 'long.txt' $sb.ToString()
  foreach ($smooth in 0, 1) {
    Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
    Set-Setting fSmoothScroll $smooth
    $n = if ($smooth) { 'smooth' } else { 'plain' }
    Start-App $f; $e = Editor
    $top = { Settled { Top-Line $e } }
    Check "${n}: starts at the top" (& $top) 0
    Wheel $e -120; Check "${n}: one notch down" (& $top) $lines
    Wheel $e 120; Check "${n}: one notch up" (& $top) 0
    Wheel $e 120 3; Check "${n}: up at the top stays" (& $top) 0
    Wheel $e -120 20; Check "${n}: 20 notches down" (& $top) (20 * $lines)
    Wheel $e 120 20; Check "${n}: 20 notches up" (& $top) 0
    Wheel $e -30 8; Check "${n}: eight quarter notches are two" (& $top) (2 * $lines)
    Msg $e 0xB6 0 60000 | Out-Null; $end = & $top # EM_LINESCROLL: as far as it goes
    Check "${n}: the end is near the last line" ($end -gt 59900) $true
    Wheel $e -120 5; Check "${n}: down at the end stays" (& $top) $end
    Wheel $e 120 10; Check "${n}: up from the end" (& $top) ($end - 10 * $lines)
    Msg $e 0xB6 0 -70000 | Out-Null
    $t = [Diagnostics.Stopwatch]::StartNew(); Wheel $e -120 200; $at = & $top
    Check "${n}: 200 notches, no line lost" $at (200 * $lines)
    Check "${n}: 200 notches in less than 5 s ($($t.ElapsedMilliseconds) ms)" ($t.ElapsedMilliseconds -lt 5000) $true
    $g = (Kids 'RENotepadGutter')[0]
    Wheel $g -120 2; Check "${n}: over the line numbers" (& $top) (202 * $lines)
    Check "${n}: the wheel leaves the caret" (Sel $e) '0-0'
    Check "${n}: the wheel leaves the text" (Msg $e 0xB8) 0
    Cmd $main 32 # Word wrap: the editor is a new window
    $e = Editor; Msg $e 0xB6 0 -70000 | Out-Null; & $top | Out-Null
    Wheel $e -120 4; Check "${n}: with word wrap" (& $top) (4 * $lines)
    Cmd $main 32; $e = Editor
    Cmd $main 81 # two panes of one file
    $two = Kids 'Edit' | ForEach-Object { $_ } | Where-Object { [W]::Rect($main, $_)[3] - [W]::Rect($main, $_)[1] -gt 100 }
    Check "${n}: two panes" @($two).Count 2
    if (@($two).Count -eq 2) {
      foreach ($x in $two) { Msg $x 0xB6 0 -70000 | Out-Null }; Start-Sleep -Milliseconds 300
      Wheel $two[1] -120 3
      Check "${n}: the wheel moves the pane under the pointer" (Settled { Top-Line $two[1] }) (3 * $lines)
      Check "${n}: and not the other pane" (Settled { Top-Line $two[0] }) 0
    }
    Stop-App -Kill
  }
} finally { Clean-Up }
if ($script:failed) { exit 1 }
