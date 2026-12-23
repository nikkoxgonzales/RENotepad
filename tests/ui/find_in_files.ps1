# Issue #108: Edit > Find in files. The matches with their lines and counts, match
# case and regular expressions (Alt+C, Alt+R), a wrong expression, no match, the text
# of a tab that is not saved, .git and binary files left out, Enter opens the file at
# the match, Esc brings the tree back, and the choice stays after a restart.
# Usage: pwsh tests/ui/find_in_files.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"

$dot = [char]0xB7
function Results { (Kids 'SysTreeView32')[0] }
function Show { $t = Results; (Items $t | ForEach-Object { $r = Row $t $_; $k = @(Items $t $_ | ForEach-Object { Row $t $_ }); if ($k) { "$r[$($k -join '|')]" } else { $r } }) -join ' / ' }
function Search($s) { [Q]::SendMessageW($box, 0xC, [IntPtr]::Zero, $s) | Out-Null }
function Alt($c) { [Q]::PostMessageW($box, 0x104, [IntPtr][int][char]$c, [IntPtr]0x20000001) | Out-Null; [Q]::PostMessageW($box, 0x106, [IntPtr][int][char][char]::ToLower($c), [IntPtr]0x20000001) | Out-Null; Start-Sleep -Milliseconds 300 }
try {
  $root = Join-Path $Dir 'root'
  $a = File 'root\alpha.txt' "first line`r`nThe Needle is here`r`nneedle needle`r`n"
  File 'root\sub\beta.md' "# Title`r`n`r`nNEEDLE 42`r`n" | Out-Null
  File 'root\.git\config' 'needle' | Out-Null
  [IO.File]::WriteAllBytes((Join-Path $root 'blob.bin'), [byte[]](0, 1, 2) + [Text.Encoding]::ASCII.GetBytes('needle') + [byte[]](0, 0))
  [IO.File]::WriteAllText((File 'root\utf16.txt' ''), "ein needle $([char]0xE4)", [Text.Encoding]::Unicode)
  Start-App $root; Cmd $main 78
  Cmd $main 180
  $box = [W]::Kids($main, 'RENotepadFilterEdit', $true)[0]
  Check 'Find in files shows the box' ([W]::Shown($box)) $true
  Search 'needle'
  Check-Soon 'the counts of all files' { Row (Results) @(Items (Results))[0] } 'Matches: 5, files: 3'
  $s = Show
  Check 'a file row has its count, and a row for each match' ($s.Contains('alpha.txt (3)') -and $s.Contains('The Needle is here')) $true
  Check "a file of a subfolder names it" $s.Contains("beta.md (1)  $dot  sub") $true
  Check 'a UTF-16 file is read' $s.Contains('utf16.txt (1)') $true
  Check '.git and the binary file are not in it' ($s -match 'config|blob') $false
  Alt 'C'; Check-Soon 'Alt+C: match case' { Row (Results) @(Items (Results))[0] } 'Matches: 3, files: 2'
  Alt 'C'; Check-Soon 'and off' { Row (Results) @(Items (Results))[0] } 'Matches: 5, files: 3'
  Search 'needle \d+'; Check-Soon 'a pattern is plain text' { (Show) -like 'Nothing found.*' } $true
  Alt 'R'; Check-Soon 'Alt+R: a regular expression' { Row (Results) @(Items (Results))[0] } 'Matches: 1, files: 1'
  Search '(needle'; Start-Sleep -Milliseconds 700; Check 'a wrong expression says so, with no file' (@(Items (Results)).Count) 1
  Check 'and the window lives' $p.HasExited $false
  Alt 'R'; Search 'needle'; Check-Soon 'plain text again' { Row (Results) @(Items (Results))[0] } 'Matches: 5, files: 3'

  # Enter opens the first match. The second match of the file: from its row.
  $t = Results
  $file = @(Items $t | Where-Object { (Row $t $_) -like 'alpha.txt*' })[0]; $hits = @(Items $t $file)
  Msg $t 0x110B 9 $hits[2].ToInt64() | Out-Null; Key $t 0x0D
  Check-Soon 'Enter on a match opens its file' { Title $main } 'alpha.txt - RENotepad'
  $e = Editor; $x = (Sel $e) -split '-'
  Check 'with the match selected' "$($x[0]) $((Text $e).Substring($x[0], $x[1] - $x[0]))" "39 needle"
  # Text that is not saved counts, not the file.
  Msg $e 0xB1 0 -1 | Out-Null; Type-Text $e "needle`r`nonly in the tab`r`n"
  Search 'only in the tab'; Check-Soon 'the search reads the tab that is not saved' { Row (Results) @(Items (Results))[0] } 'Matches: 1, files: 1'
  Check 'the file on the disk is as it was' ([IO.File]::ReadAllText($a)).Contains('only in the tab') $false
  Search 'zzzz'; Check-Soon 'no match says how many files it read' { Show } 'Nothing found. Files searched: 3'
  Key $box 0x1B
  Check-Soon 'Esc clears the box' { Text $box } ''
  Check 'and the tree is back' ((Items (Results) | ForEach-Object { Row (Results) $_ }) -join ',') 'sub,alpha.txt,blob.bin,utf16.txt'

  # The selection goes into the box.
  Msg $e 0xB1 0 6 | Out-Null; [Q]::SendMessageW($main, 0x7, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Check-Soon 'the choice of text search is stored' { Setting fFilesText } 1
  Stop-App -Kill
  Start-App $root
  $box = [W]::Kids($main, 'RENotepadFilterEdit', $true)[0]; Search 'needle'
  Check-Soon 'after a restart the box finds text' { Row (Results) @(Items (Results))[0] } 'Matches: 5, files: 3'
  # A big folder: the counts are right and the window answers in between.
  1..400 | ForEach-Object { File "root\many\f$_.txt" ("needle row`r`n" * 20) | Out-Null }
  Search 'needle row'
  $worst = 0; $t = [Diagnostics.Stopwatch]::StartNew()
  while ((Row (Results) @(Items (Results))[0]) -notlike 'Matches: 8,000*' -and $t.Elapsed.TotalSeconds -lt 20) { $q = [Diagnostics.Stopwatch]::StartNew(); Msg $main 0 | Out-Null; $worst = [Math]::Max($worst, $q.ElapsedMilliseconds); Start-Sleep -Milliseconds 20 }
  Check '8,000 matches in 400 files' (Row (Results) @(Items (Results))[0]) 'Matches: 8,000, files: 400'
  Check "the window answers while it searches (worst $worst ms)" ($worst -lt 500) $true
} finally { Clean-Up }
if ($script:failed) { exit 1 }
