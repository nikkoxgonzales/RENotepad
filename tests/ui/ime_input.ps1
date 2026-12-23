# Text of an input method (IME) by its messages: the composition starts, characters
# come as WM_IME_CHAR, the composition ends. No gray word in between, one undo step
# at a time, the bytes in the file, and Enter, Esc and the arrows go to the input
# method while it composes in Quick open. A real input method is not in this test.
# Usage: pwsh tests/ui/ime_input.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"

$start, $end, $char = 0x10D, 0x10E, 0x286
function Compose($h, $s) { Msg $h $start | Out-Null; foreach ($c in $s.ToCharArray()) { Msg $h $char ([int]$c) 1 | Out-Null }; Msg $h $end | Out-Null; Start-Sleep -Milliseconds 200 }
function Hint { $r = Msg $main (0x8000 + 76) 0; if ($r) { [Lib.Atoms]::GlobalDeleteAtom([uint16]$r) | Out-Null; $true } else { $false } }
$ja = -join [char[]](0x65E5, 0x672C, 0x8A9E); $zh = -join [char[]](0x4F60, 0x597D); $smile = [char]::ConvertFromUtf32(0x1F600)
try {
  $f = File 'ime.txt' ''
  Start-App $f; Cmd $main 78; $e = Editor
  Compose $e $ja; Check 'Japanese text is in the tab' (Text $e) $ja
  Check 'the tab is not saved now' (Title $main).StartsWith('*') $true
  Compose $e "$zh$smile"; Check 'Chinese and an emoji after it' (Text $e) "$ja$zh$smile"
  Cmd $main 16; Check 'Undo takes text of the input method away' ((Text $e).Length -lt "$ja$zh$smile".Length) $true
  while ((Msg $e 0xE) -gt 0 -and $n++ -lt 20) { Cmd $main 16 }; Check 'Undo goes back to the empty file' (Text $e) ''
  1..20 | ForEach-Object { Cmd $main 28 }; Check 'and Redo brings all of it back' (Text $e) "$ja$zh$smile"
  Cmd $main 4; Check-Soon 'Save writes it as UTF-8' { [IO.File]::ReadAllText($f) } "$ja$zh$smile"
  # A selection is replaced.
  Msg $e 0xB1 0 3 | Out-Null; Compose $e $zh; Check 'it replaces the selection' (Text $e) "$zh$zh$smile"

  # No gray word while it composes.
  Msg $e 0xB1 0 -1 | Out-Null; Type-Text $e "information about the information`r`n"
  Wait-For { (Msg $main (0x8000 + 76) 2) -eq 1 }
  Type-Keys $e 'informa'
  Check-Soon 'typing shows the gray rest of a word' { Hint } $true
  Msg $e $start | Out-Null; Start-Sleep -Milliseconds 200
  Check 'a composition hides it' (Hint) $false
  Type-Keys $e 't'; Check 'and none shows during the composition' (Hint) $false
  Msg $e $end | Out-Null; Type-Keys $e 'i'; Check-Soon 'after it the gray text is back' { Hint } $true

  # The colors of a code file stop during the composition and come back.
  $c = File 'a.json' '{ "key": 12, "other": true }'
  Stop-App -Kill; Start-App $c; $e = Editor
  $full = (Colors $e).Count
  Msg $e 0xB1 1 1 | Out-Null; Compose $e $ja; Check 'the window lives with colors on' $p.HasExited $false
  Check 'the text is in the code file' (Text $e).Contains($ja) $true
  Check 'and the colors are back' ((Colors $e).Count -ge $full * 0.8) $true

  Cmd $main 61; $box = Wait-Top $p.Id 'RENotepadQuickOpen' ([NullString]::Value); $q = [Q]::GetDlgItem($box, 201)
  $open = { [Q]::Top($p.Id, 'RENotepadQuickOpen', [NullString]::Value) -ne [IntPtr]::Zero }
  Msg $q $start | Out-Null; Key $q 0x0D; Check 'Quick open: Enter during a composition does not open a file' (& $open) $true
  Key $q 0x1B; Check 'nor does Esc close the box' (& $open) $true
  Msg $q $char ([int]$ja[0]) 1 | Out-Null; Msg $q $end | Out-Null; Check 'its text is in the box' (Text $q) "$($ja[0])"
  Key $q 0x1B; Check-Soon 'after it Esc closes the box' $open $false
} finally { Clean-Up }
if ($script:failed) { exit 1 }
