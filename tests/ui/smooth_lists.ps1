# The lists of Quick open, Command search and the Outline scroll by pixel: a small
# step of a touchpad moves less than a row, a notch moves by the lines of the Windows
# setting, both ends stop, the arrow keys keep the selected row in view, and new rows
# start at the top. The position comes from the list's scrollbar (SBM_GETPOS).
# Usage: pwsh tests/ui/smooth_lists.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"

$lines = [W]::WheelLines(); if ($lines -gt 100) { $lines = 0 }
function Pos { Msg $bar 0xE1 }
function At-Rest { Settled { Pos } }
function In-View { $c = Msg $list 0x188; $rc = New-Object int[] 4; [Q]::GetClientRect($list, $rc) | Out-Null; $y = $c * $row - (At-Rest); $y -ge 0 -and $y + $row -le $rc[3] }
function Test-List($n) {
  $script:list = (Kids 'ListBox' $box)[0]; $script:edit = (Kids 'Edit' $box)[0]
  $script:row = Msg $list 0x1A1; $count = Msg $list 0x18B
  $rc = New-Object int[] 4; [Q]::GetClientRect($list, $rc) | Out-Null; $max = $count * $row - $rc[3]
  $script:bar = [W]::Kids($list, 'ScrollBar', $false)[0]
  Check "$($n): more rows than fit ($count)" ($max -gt 3 * $row) $true
  Check "$($n): the scrollbar shows" ([W]::Shown($bar)) $true
  Check "$($n): starts at the top" (At-Rest) 0
  Wheel $list -12; $s = At-Rest
  Check "$($n): a small step moves less than a row ($s px)" ($s -gt 0 -and $s -lt $row) $true
  Wheel $list 120; Check "$($n): up stops at the top" (At-Rest) 0
  if ($lines) { Wheel $list -120; Check "$($n): one notch" (At-Rest) ([Math]::Min($max, $lines * $row)); Wheel $list 120; Check "$($n): and back" (At-Rest) 0 }
  Wheel $edit -120; Check "$($n): the wheel over the text box too" ((At-Rest) -gt 0) $true
  Wheel $list -120 300; Check "$($n): down stops at the last row" (At-Rest) $max
  Wheel $list 120 300; Check "$($n): and up at the first" (At-Rest) 0
  1..($count + 3) | ForEach-Object { [Q]::PostMessageW($edit, 0x100, [IntPtr]0x28, [IntPtr]1) | Out-Null }; Start-Sleep -Milliseconds 300
  Check "$($n): Down goes to the last row" (Settled { Msg $list 0x188 }) ($count - 1)
  Check "$($n): and it shows in full" (In-View) $true
  Key $edit 0x21; Check "$($n): Page up shows its row in full" (In-View) $true
  Msg $list 0x186 0 | Out-Null; Check "$($n): the first row shows again" (At-Rest) 0
  Wheel $list -12 3; At-Rest | Out-Null
}
function Open-Box($id, $class) { Cmd $main $id; $script:box = Wait-Top $p.Id $class ([NullString]::Value); Start-Sleep -Milliseconds 400 }
function Close-Box($class) { Key $edit 0x1B; Check-Soon 'Esc closes the box' { [Q]::Top($p.Id, $class, [NullString]::Value) -eq [IntPtr]::Zero } $true }
try {
  1..150 | ForEach-Object { File ('root\file_{0:D3}.txt' -f $_) 'x' | Out-Null }
  $md = File 'root\doc.md' ((1..120 | ForEach-Object { "## Heading $_`r`n`r`ntext`r`n" }) -join '')
  Start-App $md; Cmd $main 78
  Open-Box 61 'RENotepadQuickOpen'; Test-List 'Quick open'
  $script:oldPos = Pos; [Q]::SendMessageW($edit, 0xC, [IntPtr]::Zero, 'file') | Out-Null; Start-Sleep -Milliseconds 300
  Check "Quick open: new rows start at the top (it was at $oldPos px)" (Pos) 0
  Close-Box 'RENotepadQuickOpen'
  Open-Box 168 'RENotepadQuickOpen'; Test-List 'Command search'
  [Q]::SendMessageW($edit, 0xC, [IntPtr]::Zero, '>zoom in') | Out-Null; Start-Sleep -Milliseconds 300
  Check 'Command search: no scrollbar when all rows fit' ([W]::Shown($bar)) $false
  Close-Box 'RENotepadQuickOpen'
  Open-Box 96 'RENotepadOutline'; Test-List 'Outline'
  # A click on a row that shows in part takes that row.
  Msg $list 0x186 0 | Out-Null; At-Rest | Out-Null; Wheel $list -30; $at = At-Rest
  $y = 3 * $row + [int]($row / 2) - $at
  foreach ($m in 0x201, 0x202) { [Q]::PostMessageW($list, $m, [IntPtr][int]($m -eq 0x201), [IntPtr](($y -shl 16) -bor 20)) | Out-Null }
  Check-Soon 'Outline: a click after a small step goes to the heading under the pointer' { (Status) -match 'Ln 10,' } $true
} finally { Clean-Up }
if ($script:failed) { exit 1 }
