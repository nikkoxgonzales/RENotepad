# Issue #111: portable mode, for real (portable.ini beside the exe, no test key):
# settings, recent files and the session stay in the folder, two windows lose no
# change of each other, lines that this version does not know stay, and in a folder
# without write access the app says so and still works. The registry key and the
# local app data of the installed app are compared before and after.
# Usage: pwsh tests/ui/portable_ini.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"

# An exe without portable mode would take the real settings of this PC.
if (-not [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($Exe)).Contains('portable.ini')) { 'FAIL this exe has no portable mode'; Clean-Up; exit 1 }
. "$PSScriptRoot\jumplist.ps1"
$env:RENOTEPAD_PINS_TO = "RENotepad.Test.Portable$PID" # else the jump list of the installed app
$key = $env:RENOTEPAD_KEY; Remove-Item env:RENOTEPAD_KEY
function State {
  $k = Get-Item HKCU:\Software\RENotepad -ErrorAction SilentlyContinue
  $v = if ($k) { $k.GetValueNames() | Sort-Object | ForEach-Object { "$_=$($k.GetValue($_) -join '|')" } }
  $f = Get-ChildItem "$env:LOCALAPPDATA\RENotepad" -Recurse -File -ErrorAction SilentlyContinue | Where-Object FullName -NotLike '*\session_*' | ForEach-Object { "$($_.FullName) $($_.Length) $($_.LastWriteTimeUtc.Ticks)" }
  ($v + $f) -join "`n"
}
$before = State
$stick = Join-Path $Dir "USB stick $([char]0xE9)"; New-Item -ItemType Directory $stick | Out-Null
$app = Join-Path $stick 'RENotepad.exe'; Copy-Item $Exe $app
$ini = Join-Path $stick 'portable.ini'
# The app can write the file at this moment: then try again.
function Ini-Lines { for ($i = 0; ; $i++) { try { return [IO.File]::ReadAllLines($ini) } catch { if ($i -ge 40) { throw }; Start-Sleep -Milliseconds 50 } } }
function Ini($name) { foreach ($l in Ini-Lines) { if ($l.StartsWith("$name=")) { return $l.Substring($name.Length + 1) } } }
function Fresh($text = '') { Remove-Item (Join-Path $stick 'session') -Recurse -Force -ErrorAction SilentlyContinue; [IO.File]::WriteAllText($ini, "; my notes`r`nfuture=1`r`nfCheckUpdates=0`r`niLanguage=1`r`n$text") }
try {
  $f = File 'a.txt' "one`r`n"; $g = File 'b.txt' "two`r`n"
  Fresh; Start-App $f -from $app
  Cmd $main 44; Check-Soon 'a change is in portable.ini at once' { Ini fDarkMode } 0
  Check-Soon 'the recent files too' { (Ini RecentFiles) -like '*a.txt*' } $true
  Cmd $main 67; Cmd $main 1; Type-Text (Editor) 'a draft that nobody saved'
  Check-Soon 'the session is beside the exe' { @(Get-ChildItem (Join-Path $stick 'session') -Recurse -Filter '*.utf8' -ErrorAction SilentlyContinue).Count } 1 8
  Stop-App -Kill
  Move-Item $stick "$stick 2"; $stick = "$stick 2"; $app = Join-Path $stick 'RENotepad.exe'; $ini = Join-Path $stick 'portable.ini' # another drive letter, another PC
  Start-App -from $app
  Check 'the moved folder has the draft' ((0..((Tab 3) - 1) | ForEach-Object { Text ([IntPtr](Tab 4 $_)) }) -contains 'a draft that nobody saved') $true
  Check 'and the settings' (Ini fDarkMode) 0
  Check 'lines it does not know stay' ((Get-Content $ini)[0, 1] -join '|') '; my notes|future=1'
  Stop-App -Kill

  # Two windows of one folder.
  Fresh "fOpenInExistingWindow=0`r`n"
  Start-App $f -from $app; $a = $p, $main
  Start-App $g -from $app; $b = $p, $main
  Check 'two windows' ($a[0].HasExited -or $b[0].HasExited) $false
  1..12 | ForEach-Object { # word wrap in one window and dark mode in the other, at the same time
    [Q]::PostMessageW($a[1], $WM_COMMAND, [IntPtr]32, [IntPtr]::Zero) | Out-Null; [Q]::PostMessageW($b[1], $WM_COMMAND, [IntPtr]44, [IntPtr]::Zero) | Out-Null
    if ($_ -lt 12) { Start-Sleep -Milliseconds 150 } }
  Cmd $a[1] 32; Cmd $b[1] 44 # 13 times: turned
  Check-Soon 'the change of each window is there' { "$(Ini fWrap) $(Ini fDarkMode)" } '1 0'
  $script:p, $script:main = $a; Cmd $main 40; Check-Soon 'a later change too' { Ini iZoom } 110
  Stop-App; $script:p, $script:main = $b; Stop-App
  Check 'the window that closes last puts nothing back' "$(Ini fWrap) $(Ini fDarkMode) $(Ini iZoom)" '1 0 110'
  Check 'both files are in the recent files' "$((Ini RecentFiles) -like '*a.txt*') $((Ini RecentFiles) -like '*b.txt*')" 'True True'
  Check 'one line for each value' (@(Get-Content $ini | ForEach-Object { ($_ -split '=')[0] } | Group-Object | Where-Object Count -gt 1).Count) 0
  Check 'no temp file stays' (@(Get-ChildItem $stick -Filter '*.tmp').Count) 0

  # No write access: a message, and the app works from memory.
  foreach ($how in 'the folder', 'the file') {
    Fresh; $text = [IO.File]::ReadAllText($ini)
    if ($how -eq 'the folder') { icacls $stick /deny '*S-1-1-0:(OI)(CI)(WD,AD,WA,DC,DE)' /q | Out-Null } else { (Get-Item $ini).IsReadOnly = $true }
    try {
      $script:p = Start-Process $app "`"$f`"" -WindowStyle Hidden -PassThru; $script:apps += $p; $null = $p.Handle
      $script:main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
      $box = Wait-Top $p.Id 'RENotepadDialog' ([NullString]::Value)
      Check "$($how) is read-only: the app says so" ($box -ne [IntPtr]::Zero) $true
      [Q]::PostMessageW($box, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
      Check-Soon 'the box closes' { [Q]::Top($p.Id, 'RENotepadDialog', [NullString]::Value) -eq [IntPtr]::Zero } $true
      Start-Sleep -Milliseconds 300; Show-Ghost $main
      Check 'the file is open' (Text (Editor)) "one`r`n"
      Cmd $main 40; Cmd $main 1
      Check 'a setting works in this window' (Zoom) 110
      Start-Sleep -Milliseconds 900
      Check 'the window lives' $p.HasExited $false
      Stop-App
      Check 'portable.ini has not changed' ([IO.File]::ReadAllText($ini)) $text
      Check 'no other file is there' ((Get-ChildItem $stick -Force | ForEach-Object Name) -join ',') 'portable.ini,RENotepad.exe'
    } finally { icacls $stick /remove:d '*S-1-1-0' /q | Out-Null; (Get-Item $ini).IsReadOnly = $false }
  }
  Check 'the installed app has the same settings and files as before' ((State) -eq $before) $true
} finally {
  $env:RENOTEPAD_KEY = $key
  $script:apps | Where-Object { -not $_.HasExited } | ForEach-Object { Stop-Process -Id $_.Id -Force }
  try { [Pins.L]::Clear($env:RENOTEPAD_PINS_TO); [Pins.L]::ClearRecent($env:RENOTEPAD_PINS_TO) } catch { }
  foreach ($d in 'Automatic', 'Custom') { Remove-Item "$env:APPDATA\Microsoft\Windows\Recent\$($d)Destinations\$([Pins.L]::FileName($env:RENOTEPAD_PINS_TO)).*" -ErrorAction SilentlyContinue }
  Clean-Up
}
if ($script:failed) { exit 1 }
