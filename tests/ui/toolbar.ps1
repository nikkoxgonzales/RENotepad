# Chrome tooltips (issue #124) and Settings > Toolbar buttons (issue #125),
# focus-free. WM_CHROME_TIP (WM_APP+62, src/app/mod.rs) hovers a chrome button
# the way a mouse move does and answers its tooltip text in a global atom.
# The tooltip window itself never shows: no real cursor is over the window.
# Usage: pwsh tests/ui/toolbar.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
Add-Type -Name Atom -Namespace Z -MemberDefinition @'
[DllImport("kernel32.dll", CharSet=CharSet.Unicode)] public static extern uint GlobalGetAtomNameW(ushort a, System.Text.StringBuilder s, int n);
[DllImport("kernel32.dll")] public static extern ushort GlobalDeleteAtom(ushort a);
'@
$script:failed = $false
$WM_CHROME_TIP = 0x8000 + 62
$Names = 'NewTab', 'TabList', 'TabClose', 'Settings', 'Preview', 'LineNumbers', 'SplitView', 'Pin', 'DefaultApp', 'Pane'
$Dir = Join-Path $env:TEMP 'renotepad-toolbar'
New-Item -ItemType Directory -Force $Dir | Out-Null
$File = Join-Path $Dir 'notes.md'
[IO.File]::WriteAllText($File, "# Notes")

# The tooltip of button $k, or '' when the button does not show.
function Tip($main, $k) {
  $r = [Q]::SendMessageW($main, $WM_CHROME_TIP, [IntPtr]$k, [IntPtr]::Zero).ToInt64()
  if ($r -eq 0) { return '' }
  $atom = [uint16]($r -band 0xFFFF)
  $sb = New-Object Text.StringBuilder 256
  [Z.Atom]::GlobalGetAtomNameW($atom, $sb, 256) | Out-Null
  [Z.Atom]::GlobalDeleteAtom($atom) | Out-Null
  $sb.ToString()
}
function Start-App {
  $script:p = Start-Process $Exe -ArgumentList ('"' + $File + '"') -WindowStyle Hidden -PassThru
  $script:main = Wait-Top $script:p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  Show-Ghost $script:main 1200 607
}

try {
Start-App
$tip = [Q]::Owned($p.Id, 'tooltips_class32', $main)
Check 'the chrome has a tooltip window' ($tip -ne [IntPtr]::Zero) $true
Check 'with its tool' ([Q]::SendMessageW($tip, 0x040D, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64() -ge 1) $true # TTM_GETTOOLCOUNT

$en = @{}
for ($k = 0; $k -lt $Names.Count; $k++) { $en[$Names[$k]] = Tip $main $k }
foreach ($n in $Names) {
  if ($n -eq 'DefaultApp' -and $en[$n] -eq '') { "SKIP $n : RE:Notepad is the default .txt app on this PC, so the button hides"; continue }
  Check "$n has an English tooltip" ($en[$n] -ne '' -and $en[$n] -notmatch '[&\t]') $true
}
Check 'New tab names its shortcut' $en['NewTab'] 'New tab (Ctrl+N)'
Check 'the gear says Settings' $en['Settings'] 'Settings'
Check 'Pin says what a click does' $en['Pin'] 'Pin to taskbar jump list'
Check 'Line numbers' $en['LineNumbers'] 'Line numbers'
Check 'Split view' $en['SplitView'] 'Split view'
Check 'the Markdown button names its shortcut' $en['Preview'] 'Markdown preview (Ctrl+Shift+M)'

Cmd $main 79 # Settings > Language > Chinese
foreach ($k in 0, 3, 5, 6, 7) {
  $t = Tip $main $k
  Check "$($Names[$k]) has a Chinese tooltip" ($t -match '[\u4e00-\u9fff]') $true
}
Check 'Chinese New tab keeps the shortcut' (Tip $main 0) "新建标签页 (Ctrl+N)"
Cmd $main 78 # back to English

# Issue #125: each toggle hides its button only; its menu command still works.
foreach ($c in @(@(97, 7, 'Pin'), @(98, 5, 'LineNumbers'), @(99, 6, 'SplitView'))) {
  Cmd $main $c[0]
  Check "Toolbar buttons hides $($c[2])" (Tip $main $c[1]) ''
  Check "and leaves Preview" ((Tip $main 4) -ne '') $true
  Cmd $main $c[0]
  Check "and shows $($c[2]) again" ((Tip $main $c[1]) -ne '') $true
}
Cmd $main 98 # hide Line numbers
Cmd $main 62 # View > Line numbers still works
[Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
Check 'the window closes' ($p.WaitForExit(5000)) $true
$k = Get-ItemProperty $TestKey
Check 'the hidden button is saved' "$($k.fPinButton) $($k.fLineNumbersButton) $($k.fSplitViewButton)" '1 0 1'
Check 'View > Line numbers still toggled line numbers' $k.fLineNumbers 0

Start-App
Check 'the hidden button stays hidden after a restart' (Tip $main 5) ''
Check 'the other buttons stay' ("$((Tip $main 7) -ne '') $((Tip $main 6) -ne '')") 'True True'
Stop-Process -Id $p.Id -Force
} finally {
  if ($p -and -not $p.HasExited) { $p.Kill() }
  Start-Sleep -Milliseconds 300
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
