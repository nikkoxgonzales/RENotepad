# Issue #142: the Command search button and the optional buttons Word wrap, Folder
# pane and Preview: what a new user has, what a click does, that Settings > Toolbar
# buttons hides and shows each one, that the choice stays after a restart, and that
# each has a tooltip in each language. toolbar.ps1 has the other buttons.
# Usage: pwsh tests/ui/toolbar_buttons.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"

Add-Type -Name Atom -Namespace Z -MemberDefinition '[DllImport("kernel32.dll", CharSet=CharSet.Unicode)] public static extern uint GlobalGetAtomNameW(ushort a, System.Text.StringBuilder s, int n);'
$B = [ordered]@{ 'Command search' = @(14, 176, 'fCommandSearchButton'); 'Word wrap' = @(15, 177, 'fWordWrapButton'); 'Folder pane' = @(9, 178, 'fFolderPaneButton'); 'Preview' = @(4, 179, 'fPreviewButton') }
function Shows($n) { (Button-At $main $B[$n][0]) -ne [IntPtr]::Zero }
function Click($n) {
  $at = Button-At $main $B[$n][0]
  foreach ($m in 0x200, 0x201, 0x202) { [Q]::PostMessageW($main, $m, [IntPtr][int]($m -eq 0x201), $at) | Out-Null }
  Start-Sleep -Milliseconds 500
}
function Tip($n) {
  $r = [Q]::SendMessageW($main, 0x8000 + 62, [IntPtr]$B[$n][0], [IntPtr]::Zero).ToInt64(); if (-not $r) { return '' }
  $sb = New-Object Text.StringBuilder 256; [Z.Atom]::GlobalGetAtomNameW([uint16]($r -band 0xFFFF), $sb, 256) | Out-Null
  [Lib.Atoms]::GlobalDeleteAtom([uint16]($r -band 0xFFFF)) | Out-Null; $sb.ToString()
}
function Wrapped { (Msg (Editor) 0xBA) -gt 4 } # the long line of notes.md takes more lines
function Pane { (Kids 'SysTreeView32').Count -gt 0 }
try {
  $f = File 'notes.md' "# Notes`r`n`r`n$('Some text. ' * 80)`r`n"
  Start-App $f 1200 700; Cmd $main 78
  Check 'a new user has Command search, Folder pane and Preview, not Word wrap' (($B.Keys | Where-Object { Shows $_ }) -join ',') 'Command search,Folder pane,Preview'

  Click 'Command search'
  $box = Wait-Top $p.Id 'RENotepadQuickOpen' ([NullString]::Value)
  Check 'Command search opens its box' (Text ([Q]::GetDlgItem($box, 201))) '>'
  Key ([Q]::GetDlgItem($box, 201)) 0x1B
  Check-Soon 'Esc closes it' { [Q]::Top($p.Id, 'RENotepadQuickOpen', [NullString]::Value) -eq [IntPtr]::Zero } $true

  $had = Pane; Click 'Folder pane'; Check 'Folder pane hides or shows the pane' (Pane) (-not $had)
  Click 'Folder pane'; Check 'and back' (Pane) $had
  Click 'Preview'; Check 'Preview shows the page' (Kids 'RICHEDIT50W').Count 1
  Click 'Preview'; Check 'and the text again' (Kids 'RICHEDIT50W').Count 0
  Cmd $main 177; Check 'Settings shows Word wrap' (Shows 'Word wrap') $true
  $had = Wrapped; Click 'Word wrap'; Check 'Word wrap turns' (Wrapped) (-not $had)
  Check-Soon 'and is stored' { Setting fWrap } ([int](-not $had))
  Click 'Word wrap'; Check 'and back' (Wrapped) $had

  foreach ($n in $B.Keys) {
    $others = { ($B.Keys | Where-Object { $_ -ne $n -and (Shows $_) }).Count }
    Cmd $main $B[$n][1]; Check "$($n): Settings hides it" (Shows $n) $false
    Check "$($n): and no other" (& $others) 3
    Check-Soon "$($n): stored at once" { Setting $B[$n][2] } 0
    Cmd $main $B[$n][1]; Check "$($n): and shows it again" (Shows $n) $true
  }
  # The commands stay without their buttons.
  foreach ($n in $B.Keys) { Cmd $main $B[$n][1] }
  Check 'all four are hidden' (($B.Keys | Where-Object { Shows $_ }) -join ',') ''
  $had = Wrapped; Cmd $main 32; Check 'View > Word wrap works with its button hidden' (Wrapped) (-not $had); Cmd $main 32
  Cmd $main 54; Check 'View > Markdown preview too' (Kids 'RICHEDIT50W').Count 1; Cmd $main 54
  Cmd $main 176; Cmd $main 177; Start-Sleep -Milliseconds 900
  Stop-App -Kill
  Start-App $f 1200 700
  Check 'a restart keeps the choice' (($B.Keys | Where-Object { Shows $_ }) -join ',') 'Command search,Word wrap'
  Cmd $main 178; Cmd $main 179
  $en = @{}; Cmd $main 78; foreach ($n in $B.Keys) { $en[$n] = Tip $n }
  Check 'English names its shortcut' ($en['Command search'].Split([char]10)[0]) 'Command search (Ctrl+Shift+P, >)'
  foreach ($lang in $Langs.Keys) {
    Cmd $main $Langs[$lang]
    foreach ($n in $B.Keys) { $l = @((Tip $n) -split [char]10); Check "$($lang): $n has a tooltip of two lines" ($l.Count -eq 2 -and $l[0] -and $l[1] -and ($lang -eq 'en' -or $l[1] -ne ($en[$n] -split [char]10)[1])) $true }
  }
  Stop-App -Kill
  # A tab that is not Markdown has no Preview button, whatever the setting.
  Start-App (File 'plain.txt' 'x') 1200 700
  Check 'plain text has no Preview button' (Shows 'Preview') $false
} finally { Clean-Up }
if ($script:failed) { exit 1 }
