# The hex view of a binary file and of a picture: offsets, bytes and characters, the
# note on a file that is longer than the view, no key, paste or command changes the
# text or the file, Find works in it, and zoom, word wrap and closing.
# binary_gate.ps1 has the card before it.
# Usage: pwsh tests/ui/hex_view.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"

function Hash($f) { (Get-FileHash $f).Hash }
function Open-Hex($f) { Start-App $f; Cmd $main 78; $g = (Kids 'RENotepadGate')[0]; if ($g) { [Q]::PostMessageW($main, 0x8000 + 11, $g, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 500 }; $script:e = Editor }
try {
  $bin = Join-Path $Dir 'all.bin'; [IO.File]::WriteAllBytes($bin, [byte[]](0..255) + [byte[]](0, 0, 0)); $was = Hash $bin
  Open-Hex $bin
  $t = Text $e; $l = $t -split "`r?`n"
  Check 'the first row' ($l[0] -match '^00000000  00 01 02 03 04 05 06 07\s+08 09 0A 0B 0C 0D 0E 0F') $true
  Check 'row 5 has its characters' ($l[4] -match '^00000040  40 41 .*@ABCDEFGHIJKLMNO') $true
  Check 'the last row is short' ($l[16] -match '^00000100  00 00 00\s') $true
  Check 'it is read-only' ([W]::ReadOnly($e)) $true
  Type-Keys $e 'abc'; Key $e 0x2E; Key $e 8
  foreach ($c in 27, 29, 30, 130, 131, 132, 133, 134, 135, 144, 163, 164, 20, 17, 19, 16) { Cmd $main $c; foreach ($d in [W]::Tops($p.Id)) { [Q]::PostMessageW($d, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null } }
  Check 'no key or command changes its text' ((Text $e) -eq $t) $true
  Check 'the tab is not marked as changed' (Title $main).StartsWith('*') $false
  Cmd $main 4; Start-Sleep -Milliseconds 300
  Check 'Save leaves the file as it is' (Hash $bin) $was
  Cmd $main 40; Check 'zoom works' (Zoom) 110; Cmd $main 42
  Cmd $main 32; $e = Editor; Check 'word wrap keeps the text' ((Text $e) -eq $t) $true
  Check 'and keeps it read-only' ([W]::ReadOnly($e)) $true; Cmd $main 32; $e = Editor
  Msg $e 0xB1 0 0 | Out-Null
  Cmd $main 21; $d = Wait-Top $p.Id '#32770' ([NullString]::Value)
  $box = (Kids 'Edit' $d)[0]; [Q]::SendMessageW($box, 0xC, [IntPtr]::Zero, '40 41 42') | Out-Null
  [Q]::PostMessageW($d, $WM_COMMAND, [IntPtr]1, [IntPtr]::Zero) | Out-Null
  Check-Soon 'Find finds bytes' { $s = (Sel $e) -split '-'; (Text $e).Substring($s[0], $s[1] - $s[0]) } '40 41 42'
  [Q]::PostMessageW($d, $WM_COMMAND, [IntPtr]2, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 300
  Stop-App; Check 'the window closes with no question' $p.ExitCode 0

  # Longer than the view: it says so.
  $big = Join-Path $Dir 'big.bin'; $b = New-Object byte[] 3000000; $b[70000] = 65; [IO.File]::WriteAllBytes($big, $b)
  Open-Hex $big; $t = Text $e; $l = $t.TrimEnd() -split "`r?`n"
  Check 'a long file shows its first 64 KB' "$(@($l -like '0000FFF0  *').Count) $(@($l -like '00010000  *').Count)" '1 0'
  Check "and says that there is more: $($l[-1])" ($l[-1] -notmatch '^[0-9A-F]{8}  ' -and $l[-1] -match '3') $true
  Stop-App

  # A picture: Preview turns to the hex view and back.
  $png = Fixture 'image-small.png'; $was = Hash $png
  Start-App $png; Cmd $main 78; Wait-For { (Kids 'RENotepadImageView').Count -eq 1 }
  Check 'the picture shows' (Kids 'RENotepadImageView').Count 1
  Cmd $main 54; $e = Editor
  Check 'its hex view has the PNG mark' ((Text $e) -match '^00000000  89 50 4E 47 0D 0A 1A 0A') $true
  Type-Keys $e 'x'; Check 'it takes no text' ((Text $e) -match '^00000000  89 50') $true
  Cmd $main 54; Check 'and back to the picture' (Kids 'RENotepadImageView').Count 1
  Cmd $main 4; Check 'the file is as it was' (Hash $png) $was
  Stop-App
} finally { Clean-Up }
if ($script:failed) { exit 1 }
