# What the user chose is stored a moment after the change, not when the window
# closes: a crash loses nothing. With two windows, each stores only its own change,
# and the one that closes last does not put old values back.
# Usage: pwsh tests/ui/settings_kept.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"

try {
  Set-Setting fOpenInExistingWindow 0
  Start-App (File 'a.txt' "a`r`n")
  # The menu command, the value and what it has after one change.
  $list = @(@(32, 'fWrap', 1), @(43, 'StatusBar', 0), @(44, 'fDarkMode', 0), @(59, 'fSyntaxColors', 0), @(62, 'fLineNumbers', 0), @(90, 'fSmoothScroll', 1), @(165, 'fShowWhitespace', 1),
    @(169, 'fShowArrows', 0), @(170, 'fAutoComplete', 0), @(166, 'fTrimOnSave', 1), @(58, 'fFormatJson', 0), @(50, 'fCheckUpdates', 0), @(158, 'iTabWidth', 2), @(94, 'iModalMode', 1), @(173, 'iLanguage', $null))
  foreach ($c in $list) {
    $old = Setting $c[1]
    [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]$c[0], [IntPtr]::Zero) | Out-Null
    if ($null -ne $c[2]) { Check-Soon "$($c[1]) is stored at once" { Setting $c[1] } $c[2] 3 }
    else { Wait-For { (Setting $c[1]) -ne $old } 3; Check "$($c[1]) is stored at once" ((Setting $c[1]) -ne $old) $true }
  }
  Stop-App -Kill
  Start-App
  Cmd $main 78
  $names = $list | ForEach-Object { $_[1] } | Where-Object { $_ -ne 'iLanguage' }
  Stop-App
  Check 'a killed window lost none of them' (($names | ForEach-Object { "$(Setting $_)" }) -join ',') (($list | Where-Object { $null -ne $_[2] } | ForEach-Object { $_[2] }) -join ',')

  Remove-Item $TestKey -Recurse; Set-Setting fOpenInExistingWindow 0
  Start-App (File 'a.txt' "a`r`n"); $a = $p, $main
  Start-App (File 'b.txt' "b`r`n"); $b = $p, $main
  Check 'two windows' ($a[0].HasExited -or $a[0].Id -eq $b[0].Id) $false
  $script:p, $script:main = $a; Cmd $main 32
  $script:p, $script:main = $b; Cmd $main 62
  Check-Soon 'the change of the first window' { Setting fWrap } 1
  Check-Soon 'the change of the second window' { Setting fLineNumbers } 0
  $script:p, $script:main = $a; 1..2 | ForEach-Object { Cmd $main 40 }
  Check-Soon 'a second change of the first window' { Setting iZoom } 120
  Stop-App
  $script:p, $script:main = $b; Stop-App
  Check 'the window that closes last puts nothing back' "$(Setting fWrap) $(Setting fLineNumbers) $(Setting iZoom)" '1 0 120'
  # Both at the same time.
  Start-App (Join-Path $Dir 'a.txt'); $a = $p, $main
  Start-App (Join-Path $Dir 'b.txt'); $b = $p, $main
  [Q]::PostMessageW($a[1], $WM_COMMAND, [IntPtr]44, [IntPtr]::Zero) | Out-Null
  [Q]::PostMessageW($b[1], $WM_COMMAND, [IntPtr]165, [IntPtr]::Zero) | Out-Null
  Check-Soon 'two changes at one time are both stored' { "$(Setting fDarkMode) $(Setting fShowWhitespace)" } '0 1'
} finally { Clean-Up }
if ($script:failed) { exit 1 }
