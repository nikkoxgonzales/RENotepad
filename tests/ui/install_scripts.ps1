# install.ps1 and the script of the in-app updater, run for real in Windows
# PowerShell 5.1 and PowerShell 7 against a local release server.
#
# What runs is the text of install.ps1 and the text that src/update.rs writes
# (its template, filled in as build_ps1_script and build_cmd_script do). These are
# the only differences from what a user runs:
#   1. https://github.com/ is the address of the local server.
#   2. HKCU:\Software\...\Uninstall is HKCU:\User\...\Uninstall: Setup writes there
#      with RENOTEPAD_SETUP_ROOT. HKEY_CURRENT_USER of the PowerShell process is a
#      test key (RegOverridePredefKey), so the PATH lines need no change.
#   3. TEMP and LOCALAPPDATA are test folders. Setup asks Windows for its default
#      folder and not LOCALAPPDATA, so a fresh install finds an InstallLocation
#      that names the (missing) test folder.
#   4. The updater's release page is a program that writes a mark, not a browser.
#   5. An exe with the version of the last release gets the text of the next one.
# The commands of docs/UNINSTALL.md run as the page has them, in the same test places.
# HKEY_LOCAL_MACHINE is read as it is. All windows open on a desktop of their own,
# so nothing shows and nothing takes the focus.
#
# Usage: pwsh tests/ui/install_scripts.ps1 [-Exe path] [-Only name] [-Shell 5.1|7]
#          [-Old folder with the v0.28.0 release files] [-LogDir dir] [-Dump dir] [-Shard 2/8]
# -Shard k/n: part k of n of the cases, for parts that run side by side.
# -Dump: the scripts that the app wrote (cargo test dump_updater), to compare with the
# ones made here. Exits 1 on any FAIL. Without -Old it downloads v0.28.0.
param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\RENotepad.exe'),
  [string]$Old, [string]$Only = '*', [string]$Shell = '*', [string]$LogDir, [string]$Dump, [string]$Shard = '1/1', [switch]$Inner
)
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) { throw 'Run this with pwsh.' }
Add-Type -Path "$PSScriptRoot\install_scripts_lib.cs"
if (-not $LogDir) { $LogDir = Join-Path ([IO.Path]::GetTempPath()) 'renotepad-install-scripts' }
New-Item -ItemType Directory $LogDir -Force | Out-Null

if (-not $Inner) {
  $log = Join-Path $LogDir 'run.log'
  Remove-Item $log -ErrorAction SilentlyContinue
  $line = "& '$PSCommandPath' -Inner -Exe '$((Resolve-Path $Exe).Path)' -Only '$Only' -Shell '$Shell' -LogDir '$LogDir' -Shard '$Shard'"
  if ($Old) { $line += " -Old '$((Resolve-Path $Old).Path)'" }
  if ($Dump) { $line += " -Dump '$((Resolve-Path $Dump).Path)'" }
  $line += " *> '$log'; exit " + '$LASTEXITCODE'
  $code64 = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($line))
  $id = [Desk]::Start("RENotepadTest$PID", "$([char]34)$((Get-Process -Id $PID).Path)$([char]34) -NoProfile -OutputFormat Text -EncodedCommand $code64")
  $child = Get-Process -Id $id; $null = $child.Handle
  $seen = 0
  do {
    $done = $child.WaitForExit(500)
    $now = @(Get-Content $log -ErrorAction SilentlyContinue)
    if ($now.Count -gt $seen) { $now[$seen..($now.Count - 1)]; $seen = $now.Count }
  } until ($done)
  exit $child.ExitCode
}

. "$PSScriptRoot\lib.ps1"
[Desk]::AllowCtrlC()
$PSStyle.OutputRendering = 'PlainText'
$script:failed = $false
$stamp = "$PID"
$root = "Software\RENotepad.Test.Scripts.$stamp"
$work = Join-Path ([IO.Path]::GetTempPath()) "RENotepad.Test.Scripts.$stamp"
$app = 'RENotepad.exe'
$innoKey = 'Microsoft\Windows\CurrentVersion\Uninstall\{9562D408-3BDB-4707-8F3C-5AD893972561}_is1'
$startPath = '%USERPROFILE%\AppData\Local\Microsoft\WindowsApps;C:\Tools\bin'
$shells = [ordered]@{ '5.1' = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"; '7' = (Get-Process -Id $PID).Path }
New-Item -ItemType Directory "$work\releases" | Out-Null
$utf8 = New-Object Text.UTF8Encoding $false
$q2 = [string][char]34

# ---- the two releases
function New-Release($tag, $exe) {
  $v = $tag.TrimStart('v'); $dir = "$work\releases\$tag"
  New-Item -ItemType Directory "$dir\p" | Out-Null
  Copy-Item $exe "$dir\p\$app"; Copy-Item "$PSScriptRoot\..\..\LICENSE" "$dir\p\LICENSE.txt"
  Compress-Archive -Path "$dir\p\*" -DestinationPath "$dir\RENotepad-$v-portable.zip"
  Remove-Item "$dir\p" -Recurse
  Copy-Item $exe "$dir\RENotepad-$v-setup.exe"
  Get-ChildItem $dir -File | Sort-Object Name | ForEach-Object { "$((Get-FileHash $_.FullName).Hash.ToLower())  $($_.Name)" } | Set-Content "$dir\SHA256SUMS.txt" -Encoding utf8NoBOM
}
$oldDir = "$work\releases\v0.28.0"
New-Item -ItemType Directory $oldDir | Out-Null
if ($Old) { Copy-Item "$Old\*" $oldDir } else {
  foreach ($file in 'RENotepad-0.28.0-setup.exe', 'RENotepad-0.28.0-portable.zip', 'SHA256SUMS.txt') { Invoke-WebRequest "https://github.com/nikkoxgonzales/RENotepad/releases/download/v0.28.0/$file" -OutFile "$oldDir\$file" }
}
$oldHash = (Get-FileHash "$oldDir\RENotepad-0.28.0-setup.exe").Hash
if ($oldHash -ne 'C0F01C141DCBF301F5F93F22D231E1FF1BC762026D7EB72070A054DE1236E7B9') { throw 'This is not the setup exe of v0.28.0.' }
$new = (Get-Item $Exe).VersionInfo.ProductVersion
if ($new -eq '0.28.0') {
  # Same length, so it is a change of a few bytes: the version strings.
  $new = '0.29.0'; $latin = [Text.Encoding]::Latin1; $wide = { param($s) $latin.GetString([Text.Encoding]::Unicode.GetBytes($s)) }
  $text = $latin.GetString([IO.File]::ReadAllBytes($Exe)).Replace('0.28.0', $new).Replace((& $wide '0.28.0'), (& $wide $new))
  $Exe = "$work\$app"; [IO.File]::WriteAllBytes($Exe, $latin.GetBytes($text))
  "NOTE the exe says 0.28.0: a copy with the version text 0.29.0 stands for the new release"
}
New-Release "v$new" $Exe
$newHash = (Get-FileHash "$work\releases\v$new\RENotepad-$new-setup.exe").Hash
$server = New-Object ReleaseServer "$work\releases", "v$new"
$site = "http://127.0.0.1:$($server.Port)"
$tool = "$work\tool.exe"
& "$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe "/out:$tool" "$PSScriptRoot\install_scripts_tool.cs"
if ($LASTEXITCODE) { throw 'csc failed' }

# ---- the script texts
$installText = [IO.File]::ReadAllText("$PSScriptRoot\..\..\install.ps1")
function Swap($text, $from, $to) { if (-not $text.Contains($from)) { throw "The script has no '$from' now: correct this test." }; $text.Replace($from, $to) }
function Install-Text($how) {
  $t = Swap $installText 'https://github.com/' "$site/$how/"
  Swap $t '\Software\Microsoft\Windows\CurrentVersion\Uninstall\' '\User\Microsoft\Windows\CurrentVersion\Uninstall\'
}
$server.Script = $utf8.GetBytes((Install-Text 'ok'))
$rust = [IO.File]::ReadAllText("$PSScriptRoot\..\..\src\update.rs").Replace("$([char]13)$([char]10)", "$([char]10)")
$region = [regex]::Match($installText, '(?s)#region progress display.*?#endregion progress display').Value
$trusted = [regex]::Match($rust, 'TRUSTED_REPO_PREFIX: &str = "(.+?)"').Groups[1].Value
# build_ps1_script and build_cmd_script of src/update.rs: format!(r#"..."#, ...).
function Updater-Text($function, $values) {
  $t = [regex]::Match($rust, "(?s)pub fn $function\(.*?r#$q2(.*?)$q2#,").Groups[1].Value
  if (-not $t) { throw "src/update.rs has no $function now: correct this test." }
  [regex]::Replace($t, '\{\{|\}\}|\{(\w+)\}', { param($x)
    $name = $x.Groups[1].Value
    if ($x.Value -eq '{{') { '{' } elseif ($x.Value -eq '}}') { '}' } elseif ($values.ContainsKey($name)) { "$($values[$name])" } else { throw "src/update.rs has a new value '$name': correct this test." } }.GetNewClosure())
}
function Updater-Scripts($u) {
  $q = { param($s) "'" + $s.Replace("'", "''") + "'" }
  Updater-Text 'build_ps1_script' @{ pid = $u.Pid; mode_str = $u.Mode; ver_q = & $q $u.Version; exe_q = & $q $u.Exe; asset_q = & $q $u.Asset; asset_url_q = & $q $u.AssetUrl; sums_url_q = & $q $u.SumsUrl; rel_url_q = & $q $u.Page; cmd_q = & $q $u.Cmd; trusted_q = & $q $u.Trusted; progress = $region }
  $e = { param($s) $s.Replace('%', '%%') }
  Updater-Text 'build_cmd_script' @{ pid = $u.Pid; mode_str = $u.Mode; ver = & $e $u.Version; asset = & $e $u.Asset; asset_url = & $e $u.AssetUrl; sums_url = & $e $u.SumsUrl; rel_url = & $e $u.Page; trusted = $u.Trusted }
}

# ---- one test place
$n = 0
function New-Place {
  $script:n++
  $d = "$work\RENotepad.Test.$n"; $h = "$root\$n"
  $pl = [pscustomobject]@{ Dir = $d; Temp = "$d\temp"; Local = "$d\local"; App = "$d\local\Programs\RENotepad"; Links = "$d\links"; Hive = $h; Key = "$root.K$n"; User = "HKCU:\$h\User"; Log = "$n $case" }
  New-Item -ItemType Directory $pl.Temp, $pl.Local, $pl.Links | Out-Null
  New-Item "HKCU:\$h\Environment" -Force | Out-Null
  New-ItemProperty "HKCU:\$h\Environment" Path -Value $startPath -PropertyType ExpandString | Out-Null
  New-ItemProperty "HKCU:\$h\Environment" RENOTEPAD_TEST_CANARY -Value $h | Out-Null
  New-Item "$($pl.User)\$innoKey" -Force | Out-Null
  New-ItemProperty -LiteralPath "$($pl.User)\$innoKey" InstallLocation -Value "$($pl.App)\" | Out-Null
  New-Item "HKCU:\$($pl.Key)" -Force | Out-Null
  New-ItemProperty "HKCU:\$($pl.Key)" fNotepadPinsImported -Value 1 | Out-Null # no jump list work
  New-ItemProperty "HKCU:\$($pl.Key)" fCheckUpdates -Value 0 | Out-Null
  $pl
}
function Autosave($pl, $on) { New-ItemProperty "HKCU:\$($pl.Key)" fAutosave -Value $on -Force | Out-Null }
function Start-In($pl, $file, [string]$arguments, $more, [switch]$Redirect) {
  # Without its test key Setup would take the real folder.
  if (-not (Get-ItemProperty -LiteralPath "$($pl.User)\$innoKey").InstallLocation.StartsWith($work)) { throw 'NOT ISOLATED: the test key changed' }
  $i = New-Object Diagnostics.ProcessStartInfo $file, $arguments
  $i.UseShellExecute = $false; $i.CreateNoWindow = [bool]$Redirect; $i.WorkingDirectory = $pl.Dir
  $e = $i.Environment
  foreach ($k in @($e.Keys)) { if ($k -match '^(RENOTEPAD_|CI$|TF_BUILD$|NO_COLOR$|WT_|PSModulePath$)') { [void]$e.Remove($k) } }
  $e['TEMP'] = $pl.Temp; $e['TMP'] = $pl.Temp; $e['LOCALAPPDATA'] = $pl.Local
  $e['RENOTEPAD_KEY'] = $pl.Key; $e['RENOTEPAD_SETUP_ROOT'] = $pl.Hive; $e['RENOTEPAD_SETUP_LINKS'] = $pl.Links; $e['RENOTEPAD_ASSOC_ROOT'] = "$($pl.Hive)\User"
  $e['RENOTEPAD_PINS_FROM'] = 'RENotepad.Test.NoSuchList'
  if ($more) { foreach ($k in $more.Keys) { $e[$k] = $more[$k] } }
  if ($Redirect) { $i.RedirectStandardOutput = $true; $i.RedirectStandardError = $true }
  [Diagnostics.Process]::Start($i)
}
function Install-Old($pl, $portableDir) {
  if ($portableDir) { Expand-Archive "$oldDir\RENotepad-0.28.0-portable.zip" $portableDir; return }
  $setup = Start-In $pl "$oldDir\RENotepad-0.28.0-setup.exe"  "/VERYSILENT /SUPPRESSMSGBOXES /CURRENTUSER $q2/DIR=$($pl.App)$q2"
  $setup.WaitForExit(30000) | Out-Null
  if ($setup.ExitCode -or (Get-FileHash "$($pl.App)\$app").Hash -ne $oldHash) { throw 'The install of v0.28.0 failed.' }
}
function Tool([string]$arguments) { (Start-Process $tool $arguments -PassThru -Wait).ExitCode }
# Run a script. Without -Pipe: in a console window that stays open, and Screen is
# what it shows at the end. -During runs beside the script.
function Run-Script($pl, $how, $values = @{}, $Text, $Path, $Width = 100, $Height = 34, $Env_, $Redirect, $During, $Seconds = 60, [switch]$Iex, [switch]$Pipe, [switch]$Broken) {
  $file = if ($Path) { $Path } else { "$($pl.Dir)\install.ps1" }
  if ($Text) { [IO.File]::WriteAllText($file, $Text, (New-Object Text.UTF8Encoding $true)) } else { [IO.File]::WriteAllText($file, (Install-Text $how), $utf8) }
  $result = "$($pl.Dir)\result.json"
  Remove-Item "$result*" -ErrorAction SilentlyContinue
  @{ Hive = $pl.Hive; Script = $file; Args = $values; Result = $result; Width = $(if (-not $Pipe) { $Width }); Height = $Height; Iex = $(if ($Iex) { "$site/ok/install.ps1" }); Redirect = $Redirect; Throw = [bool]$Pipe; ExitCode = [bool]$Text } | ConvertTo-Json | Set-Content "$($pl.Dir)\case.json" -Encoding utf8BOM
  $line = "-NoProfile -ExecutionPolicy Bypass $(if (-not $Pipe) { '-NoExit' }) -File $q2$PSScriptRoot\install_scripts_run.ps1$q2 $q2$($pl.Dir)\case.json$q2"
  $out = [pscustomobject]@{ Ok = $null; Error = ''; Screen = ''; Exit = $null; ErrorAction = ''; Progress = ''; EnvPath = '' }
  if ($Pipe) {
    $shellProcess = Start-In $pl $shells[$sh] $line $Env_ -Redirect
    $o = $shellProcess.StandardOutput.ReadToEndAsync(); $err = $shellProcess.StandardError.ReadToEndAsync()
    if (-not $shellProcess.WaitForExit(60000)) { $shellProcess.Kill() }
    $out.Exit = $shellProcess.ExitCode; $out.Screen = $o.Result + $err.Result
  } else {
    # conhost by name: else Windows Terminal could open the window on the user's desktop.
    $console = Start-In $pl "$env:SystemRoot\System32\conhost.exe" "$q2$($shells[$sh])$q2 $line" $Env_
    $shellPid = 0; $until = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $until -and -not $console.HasExited -and -not (Test-Path $result)) {
      if (-not $shellPid -and (Test-Path "$result.pid")) {
        $shellPid = [int](Get-Content "$result.pid")
        if ($During) { & $During $shellPid }
        if ($Broken) { break }
      }
      Start-Sleep -Milliseconds 50
    }
    if (-not $shellPid -and (Test-Path "$result.pid")) { $shellPid = [int](Get-Content "$result.pid") }
    if (-not $shellPid) { if (-not $console.HasExited) { $console.Kill($true) }; throw 'The shell did not start.' }
    Start-Sleep -Milliseconds $(if ($Broken) { 1500 } else { 400 })
    $null = Tool "dump $shellPid $q2$($pl.Dir)\screen.txt$q2"
    $out.Screen = "$(Get-Content "$($pl.Dir)\screen.txt" -Raw -ErrorAction SilentlyContinue)"
    if (Get-Process -Id $shellPid -ErrorAction SilentlyContinue) { Stop-Process -Id $shellPid -Force }
    $console.WaitForExit(5000) | Out-Null
  }
  if (Test-Path $result) { $j = Get-Content $result -Raw | ConvertFrom-Json; foreach ($k in 'Ok', 'Error', 'ErrorAction', 'Progress', 'EnvPath') { $out.$k = $j.$k } }
  [IO.File]::WriteAllText("$LogDir\$($pl.Log -replace '[^\w.-]+', '_')-$sh.txt", "ok=$($out.Ok) exit=$($out.Exit) error=$($out.Error)$([char]10)$($out.Screen)")
  $out
}
function T($name, $got, $want) { Check "[$sh] $($case): $name" $got $want }
function Exe-State($path) {
  if (-not (Test-Path -LiteralPath $path)) { return 'no exe' }
  $h = (Get-FileHash -LiteralPath $path).Hash
  "$(if ($h -eq $newHash) { 'new' } elseif ($h -eq $oldHash) { 'old' } else { "other $h" }) $((Get-Item -LiteralPath $path).VersionInfo.ProductVersion)"
}
function User-Path($pl) { $k = Get-Item "HKCU:\$($pl.Hive)\Environment"; "$($k.GetValueKind('Path')) $($k.GetValue('Path', '', 'DoNotExpandEnvironmentNames'))" }
function Leftovers($pl) { (@(Get-ChildItem $pl.Temp -Force | Where-Object Name -NotLike '__PSScriptPolicyTest*') | ForEach-Object Name) -join ',' }
function Files($dir) { (@(Get-ChildItem -LiteralPath $dir -Force -ErrorAction SilentlyContinue) | Sort-Object Name | ForEach-Object Name) -join ',' }
function Registered($pl) { (Get-ItemProperty -LiteralPath "$($pl.User)\$innoKey" -ErrorAction SilentlyContinue).DisplayVersion }
function Cursor($r) { $r.Screen.Split(' ')[0] }
$newState = "new $new"
$ready = "RE:Notepad v$([regex]::Escape($new)) is ready"
function Check-Installed($pl, $r, $dir, $state = $newState, [switch]$Portable) {
  T 'no error' "$($r.Ok) $($r.Error)" 'True '
  T 'exe' (Exe-State "$dir\$app") $state
  T 'files' (Files $dir) "LICENSE.txt,$app"
  if (-not $Portable) { T 'version in Windows Settings' (Registered $pl) $state.Split(' ')[1] }
  T 'user PATH' (User-Path $pl) "ExpandString $startPath;$dir"
  T 'temp folder' (Leftovers $pl) ''
}
function Check-Untouched($pl, $dir, $state) {
  T 'exe' (Exe-State "$dir\$app") $state
  T 'files' (Files $dir) $(if ($state -eq 'no exe') { '' } else { "LICENSE.txt,$app" })
  T 'user PATH' (User-Path $pl) "ExpandString $startPath"
  T 'temp folder' (Leftovers $pl) ''
}

# ---- the app on this desktop
function Start-App($pl, $exe) {
  $a = Start-In $pl $exe ''
  $w = Wait-Top $a.Id 'RENotepad' $null
  if ($w -eq [IntPtr]::Zero) { throw 'The app did not start.' }
  Start-Sleep -Milliseconds 700
  $a, $w
}
function Our-Apps { @(Get-Process RENotepad -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$work\*" }) }
function Stop-Apps { Our-Apps | ForEach-Object { Stop-Process -Id $_.Id -Force; $_.WaitForExit(5000) | Out-Null } }
function Wait-App($exe) {
  for ($i = 0; $i -lt 100; $i++) {
    $a = Our-Apps | Where-Object Path -eq $exe | Select-Object -First 1
    if ($a) { $w = Wait-Top $a.Id 'RENotepad' $null; Start-Sleep -Milliseconds 700; return $a, $w }
    Start-Sleep -Milliseconds 100
  }
  $null, [IntPtr]::Zero
}
function Close-App($a, $w) { [Q]::PostMessageW($w, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; $a.WaitForExit(10000) | Out-Null }
function App-Text($a, $w) { if ($a -and -not $a.HasExited) { Text ([Q]::VisibleEdit($w)) } else { 'the app is gone' } }
$draft = "Not saved yet: caf$([char]0xE9), $([char]0x4E2D)$([char]0x6587)"

# ---- the cases. $f is the data of the case.
$cases = [ordered]@{}
function Case($name, $run, $data) { $cases[$name] = @{ Run = $run; Data = $data } }
Case 'fresh install' {
  $pl = New-Place; $r = Run-Script $pl 'ok'
  Check-Installed $pl $r $pl.App
  T 'cursor' (Cursor $r) 'cursor=visible'
  T 'logo with the version' ($r.Screen -match "(?m)^  RE:Notepad v$([regex]::Escape($new))\r?$") $true
  T 'the end says ready' ($r.Screen -match $ready) $true
  T 'Start menu entry' (Test-Path "$($pl.Links)\Programs\RENotepad.lnk") $true
  T 'PATH of this shell' (($r.EnvPath -split ';') -contains $pl.App) $true
}
Case 'update from v0.28.0' {
  $pl = New-Place; Install-Old $pl; $r = Run-Script $pl 'ok'
  Check-Installed $pl $r $pl.App
  T 'the end says ready' ($r.Screen -match $ready) $true
}
Case 'already up to date, then -Force' {
  $pl = New-Place; $r = Run-Script $pl 'ok'
  T 'first install' "$($r.Ok) $(Exe-State "$($pl.App)\$app")" "True $newState"
  $server.Log.Clear(); $r = Run-Script $pl 'ok'
  T 'no download' (@($server.Log -match 'blob').Count) 0
  T 'says up to date' ($r.Screen -match 'already up to date') $true
  T 'cursor' (Cursor $r) 'cursor=visible'
  $r = Run-Script $pl 'ok' @{ Force = $true }
  T '-Force downloads' (@($server.Log -match 'blob').Count) 2
  Check-Installed $pl $r $pl.App
}
Case '-Portable' { $pl = New-Place; $r = Run-Script $pl 'ok' @{ Portable = $true }; Check-Installed $pl $r $pl.App -Portable }
Case '-InstallDir with a space and a non-ASCII letter' {
  $pl = New-Place; $dir = "$($pl.Dir)\My Tools $([char]0xE9)\RE"
  $r = Run-Script $pl 'ok' @{ InstallDir = $dir }; Check-Installed $pl $r $dir -Portable
  T 'the default folder stays empty' (Files $pl.App) ''
}
Case '-InstallDir as a relative path' { $pl = New-Place; $r = Run-Script $pl 'ok' @{ InstallDir = '.\rel' }; Check-Installed $pl $r "$($pl.Dir)\rel" -Portable }
Case '-Version' {
  $pl = New-Place; $r = Run-Script $pl 'ok' @{ Version = '0.28.0' }; Check-Installed $pl $r $pl.App 'old 0.28.0'
  $r = Run-Script $pl 'ok' @{ Version = "v$new" }; Check-Installed $pl $r $pl.App
  $r = Run-Script $pl 'ok' @{ Version = '0.28.0'; Force = $true }; Check-Installed $pl $r $pl.App 'old 0.28.0'
}
Case 'irm and iex' {
  $pl = New-Place; $r = Run-Script $pl 'ok' -Iex; Check-Installed $pl $r $pl.App
  T 'the settings of the shell stay' "$($r.ErrorAction) $($r.Progress)" 'Continue Continue'
}
foreach ($d in @(@('wrong checksum', 'badsum', 'SHA-256 mismatch'), @('no SHA256SUMS.txt', 'nosums', 'Could not download SHA256SUMS.txt'), @('file missing on the server', 'noasset', '404'), @('server stops in the middle', 'drop', '.'))) {
  Case "$($d[0]), fresh" { $pl = New-Place; $r = Run-Script $pl $f[1]; T 'fails' $r.Ok $false; T 'says why' ($r.Error -match $f[2]) $true; T 'cursor' (Cursor $r) 'cursor=visible'; Check-Untouched $pl $pl.App 'no exe' } $d
  Case "$($d[0]), over v0.28.0" { $pl = New-Place; Install-Old $pl; $r = Run-Script $pl $f[1]; T 'fails' $r.Ok $false; T 'says why' ($r.Error -match $f[2]) $true; Check-Untouched $pl $pl.App 'old 0.28.0' } $d
}
Case 'server goes silent' {
  $pl = New-Place; $clock = [Diagnostics.Stopwatch]::StartNew(); $r = Run-Script $pl 'stall' -Seconds 130
  T 'says why' ($r.Error -match 'did not answer for 100 seconds') $true; T 'ends soon after 100 s' ($clock.Elapsed.TotalSeconds -lt 120) $true; Check-Untouched $pl $pl.App 'no exe'
}
Case 'app open with unsaved text, setup' {
  $pl = New-Place; Autosave $pl 1; Install-Old $pl; $a1, $w1 = Start-App $pl "$($pl.App)\$app"
  $r = Run-Script $pl 'ok' -During { Type-Text ([Q]::VisibleEdit($w1)) $draft }
  Check-Installed $pl $r $pl.App
  T 'the text is in the open app' (App-Text $a1 $w1) $draft
  if (-not $a1.HasExited) { Close-App $a1 $w1 }
  $a1, $w1 = Start-App $pl "$($pl.App)\$app"
  T 'the new version has the text' (App-Text $a1 $w1) $draft
}
foreach ($d in 1, 0) {
  Case "app open with unsaved text, -InstallDir, autosave $d" {
    $pl = New-Place; $dir = "$($pl.Dir)\tools"; Install-Old $pl $dir
    Autosave $pl $f
    $a1, $w1 = Start-App $pl "$dir\$app"
    $r = Run-Script $pl 'ok' @{ InstallDir = $dir } -During { Type-Text ([Q]::VisibleEdit($w1)) $draft }
    T 'no error' "$($r.Ok) $($r.Error)" 'True '
    T 'exe' (Exe-State "$dir\$app") $newState
    T 'the text is in the open app' (App-Text $a1 $w1) $draft
    if ($f) {
      if (-not $a1.HasExited) { Close-App $a1 $w1 }
      $a1, $w1 = Start-App $pl "$dir\$app"
      T 'the new version has the text' (App-Text $a1 $w1) $draft
    }
    Stop-Apps
    $r = Run-Script $pl 'ok' @{ InstallDir = $dir; Force = $true }
    T 'files after the next run' (Files $dir) "LICENSE.txt,$app"
  } $d
}
# Ctrl+C when a part of the file is there.
$interrupt = { param($shellPid)
  for ($i = 0; $i -lt 400 -and -not ($server.Log -match 'slow/blob'); $i++) { Start-Sleep -Milliseconds 25 }
  Start-Sleep -Milliseconds 1200
  $null = Tool "dump $shellPid $q2$($pl.Dir)\mid.txt$q2"
  $script:mid = "$(Get-Content "$($pl.Dir)\mid.txt" -Raw)"
  $null = Tool "ctrlc $shellPid"
}
$inSwap = { param($shellPid)
  for ($i = 0; $i -lt 600 -and (Test-Path "$dir\$app"); $i++) { Start-Sleep -Milliseconds 25 }
  $script:between = Exe-State "$dir\$app"; $null = Tool "ctrlc $shellPid"
}
foreach ($d in 'setup', 'portable') {
  Case "Ctrl+C in the download, $d" {
    $pl = New-Place; $dir = $pl.App; $values = @{}
    if ($f -eq 'portable') { $dir = "$($pl.Dir)\tools"; $values.InstallDir = $dir; Install-Old $pl $dir } else { Install-Old $pl }
    $server.Log.Clear(); $r = Run-Script $pl 'slow' $values -Broken -During $interrupt
    T 'the bar was running' ($mid -match 'Downloading .* of .* MB') $true
    T 'it stopped' ($null -eq $r.Ok) $true
    T 'cursor before' ($mid.Split(' ')[0]) 'cursor=hidden'
    T 'cursor after' (Cursor $r) 'cursor=visible'
    T 'no half bar' ($r.Screen -match 'Downloading') $false
    T 'back at the prompt' ($r.Screen.Trim() -match '>$') $true
    Check-Untouched $pl $dir 'old 0.28.0'
  } $d
}
Case 'output to a file' {
  $pl = New-Place; $r = Run-Script $pl 'ok' -Pipe
  Check-Installed $pl $r $pl.App; T 'exit code' $r.Exit 0
  T 'plain ASCII, no escape codes' ([regex]::Matches($r.Screen, '[^\x20-\x7E\r\n]').Count) 0
  $want = '[RENotepad] Checking latest release for Windows (x64)...', "[RENotepad] Installing RE:Notepad v$new (x64)...", "[RENotepad] Downloading RENotepad-$new-setup.exe...", '[RENotepad] SHA-256 verified.', '[RENotepad] Running silent installer...', "[RENotepad] Added $($pl.App) to user PATH.", "[RENotepad] RE:Notepad v$new is ready at $($pl.App)\$app"
  T 'text' (($r.Screen -split '\r?\n' | Where-Object { $_.StartsWith('[RENotepad]') }) -join '|') ($want -join '|')
}
Case 'output to a file, *> in the shell' {
  $pl = New-Place; $file = "$($pl.Dir)\out.txt"; $r = Run-Script $pl 'ok' -Redirect $file
  Check-Installed $pl $r $pl.App; T 'plain ASCII, no escape codes' ([regex]::Matches((Get-Content $file -Raw), '[^\x20-\x7E\r\n]').Count) 0
}
Case 'exit code of a failure' { $pl = New-Place; $r = Run-Script $pl 'badsum' -Pipe; T 'exit code' $r.Exit 1; Check-Untouched $pl $pl.App 'no exe' }
Case 'RENOTEPAD_NO_ANIMATION=1' {
  $pl = New-Place; $r = Run-Script $pl 'ok' -Env_ @{ RENOTEPAD_NO_ANIMATION = '1' }; Check-Installed $pl $r $pl.App
  T 'plain lines' ($r.Screen -match '\[RENotepad\] Downloading') $true; T 'no logo' ($r.Screen -match 'The classic Notepad') $false; T 'cursor' (Cursor $r) 'cursor=visible'
}
foreach ($d in @(@(60, 15), @(71, 18), @(72, 18), @(140, 40))) {
  Case "console of $($d[0]) x $($d[1])" {
    $pl = New-Place; $r = Run-Script $pl 'ok' -Width $f[0] -Height $f[1]; Check-Installed $pl $r $pl.App
    $animated = $f[0] -ge 72
    T 'size' ($r.Screen -match "window=$($f[0])x$($f[1])") $true
    T 'animation' ($r.Screen -match 'The classic Notepad') $animated; T 'cursor' (Cursor $r) 'cursor=visible'
    if ($animated) { T 'each step has one line, in order' (([regex]::Matches($r.Screen, '(?m)^  \S+ (Checking for the latest version|Downloading|Verifying|Installing|Checking PATH)') | ForEach-Object { $_.Groups[1].Value }) -join ',') 'Checking for the latest version,Downloading,Verifying,Installing,Checking PATH' }
  } $d
}

# ---- the updater
function New-Update($pl, $mode, $exe, $id, $how) {
  $asset = if ($mode -eq 'portable') { "RENotepad-$new-portable.zip" } else { "RENotepad-$new-setup.exe" }
  $base = "$site/$how/nikkoxgonzales/RENotepad/releases/download/v$new"
  Copy-Item $tool "$($pl.Dir)\page.exe"
  $u = @{ Pid = $id; Mode = $mode; Version = $new; Exe = $exe; Asset = $asset; AssetUrl = "$base/$asset"; SumsUrl = "$base/SHA256SUMS.txt"; Page = "$($pl.Dir)\page.exe"; Ps1 = "$($pl.Temp)\renotepad-update-$id.ps1"; Cmd = "$($pl.Temp)\renotepad-update-$id.cmd"; Trusted = (Swap $trusted 'https://github.com/' "$site/$how/") }
  $u.Text, $cm = Updater-Scripts $u
  $server.Log.Clear()
  [IO.File]::WriteAllText($u.Cmd, $cm, $utf8)
  $u
}
function Place-Old($pl, $mode, $name) { if ($mode -eq 'portable') { $script:dir = "$($pl.Dir)\$name"; Install-Old $pl $dir } else { $script:dir = $pl.App; Install-Old $pl } }
foreach ($mode in 'per-user', 'portable') {
  Case "updater, $mode, unsaved text" {
    $pl = New-Place; Autosave $pl 1; Place-Old $pl $f "caf$([char]0xE9) it's 100%"
    $a1, $w1 = Start-App $pl "$dir\$app"; Type-Text ([Q]::VisibleEdit($w1)) $draft
    $u = New-Update $pl $f "$dir\$app" $a1.Id 'slow'
    # The app closes itself right after it starts the script.
    $r = Run-Script $pl '' -Text $u.Text -Path $u.Ps1 -During { Close-App $a1 $w1 }
    T 'no error' "$($r.Ok) $($r.Error)" 'True '
    T 'exe' (Exe-State "$dir\$app") $newState
    T 'files' (Files $dir) "LICENSE.txt,$app"
    if ($f -ne 'portable') { T 'version in Windows Settings' (Registered $pl) $new }
    T 'the end says ready' ($r.Screen -match $ready) $true
    T 'cursor' (Cursor $r) 'cursor=visible'
    T 'scripts and temp folder gone' (Leftovers $pl) ''
    T 'no browser page' (Test-Path "$($pl.Dir)\opened.txt") $false
    $a2, $w2 = Wait-App "$dir\$app"
    T 'the new version started' ($null -ne $a2 -and $a2.Id -ne $a1.Id) $true
    T 'it has the unsaved text' (App-Text $a2 $w2) $draft
  } $mode
  foreach ($d in @(@($mode, 'wrong checksum', 'badsum', 'verification failed'), @($mode, 'no SHA256SUMS.txt', 'nosums', '404'), @($mode, 'server stops in the middle', 'drop', '.'))) {
    Case "updater, $mode, $($d[1])" {
      $pl = New-Place; Place-Old $pl $f[0] 'tools'
      $u = New-Update $pl $f[0] "$dir\$app" 999999 $f[2]
      $r = Run-Script $pl '' -Text $u.Text -Path $u.Ps1 -Pipe
      T 'exit code' $r.Exit 1; T 'says why' ($r.Screen -match "ERROR: .*$($f[3])") $true; T 'opens the release page' (Test-Path "$($pl.Dir)\opened.txt") $true
      T 'exe' (Exe-State "$dir\$app") 'old 0.28.0'; T 'files' (Files $dir) "LICENSE.txt,$app"; T 'temp folder' (Leftovers $pl) ''
    } $d
  }
  Case "updater, $mode, Ctrl+C" {
    $pl = New-Place; Place-Old $pl $f 'tools'
    $u = New-Update $pl $f "$dir\$app" 999999 'slow'
    $r = Run-Script $pl '' -Text $u.Text -Path $u.Ps1 -Broken -During $interrupt
    T 'the bar was running' ($mid -match 'Downloading .* of .* MB') $true
    T 'it stopped' ($null -eq $r.Ok) $true; T 'cursor' (Cursor $r) 'cursor=visible'
    T 'exe' (Exe-State "$dir\$app") 'old 0.28.0'; T 'files' (Files $dir) "LICENSE.txt,$app"; T 'scripts and temp folder gone' (Leftovers $pl) ''
  } $mode
}
# Ctrl+C between the two moves of the exe. The text gets a wait there: 6th difference.
Case 'updater, portable, Ctrl+C in the swap' {
  $pl = New-Place; Place-Old $pl 'portable' 'tools'
  $u = New-Update $pl 'portable' "$dir\$app" 999999 'ok'
  $r = Run-Script $pl '' -Text (Swap $u.Text '        $movedToBak = $true' '        $movedToBak = $true; Start-Sleep -Seconds 30') -Path $u.Ps1 -Broken -During $inSwap
  T 'it was in the swap' $between 'no exe'; T 'cursor' (Cursor $r) 'cursor=visible'
  T 'exe' (Exe-State "$dir\$app") 'old 0.28.0'; T 'files' (Files $dir) "LICENSE.txt,$app"; T 'scripts and temp folder gone' (Leftovers $pl) ''
}
Case 'updater, portable, an error in the swap' {
  $pl = New-Place; Place-Old $pl 'portable' 'tools'
  $u = New-Update $pl 'portable' "$dir\$app" 999999 'ok'
  $r = Run-Script $pl '' -Text (Swap $u.Text '        $movedToBak = $true' '        $movedToBak = $true; Remove-Item -LiteralPath $srcExe.FullName') -Path $u.Ps1 -During { param($shellPid)
    # At once: the script waits 6 s before its end.
    for ($i = 0; $i -lt 300 -and -not (Test-Path "$($pl.Dir)\opened.txt"); $i++) { Start-Sleep -Milliseconds 50 }
    $script:between = Exe-State "$dir\$app" }
  T 'the old exe is back at once' $between 'old 0.28.0'; T 'files' (Files $dir) "LICENSE.txt,$app"; T 'temp folder' (Leftovers $pl) ''
}
Case '-InstallDir, Ctrl+C in the swap' {
  $pl = New-Place; Place-Old $pl 'portable' 'tools'
  $line = 'Move-Item -LiteralPath $dstExe -Destination $oldExe'
  $r = Run-Script $pl 'ok' @{ InstallDir = $dir } -Text (Swap (Install-Text 'ok') $line "$line; Start-Sleep -Seconds 30") -Broken -During $inSwap
  T 'it was in the swap' $between 'no exe'; T 'cursor' (Cursor $r) 'cursor=visible'; Check-Untouched $pl $dir 'old 0.28.0'
}
# The .cmd is for a PC where neither PowerShell starts, so it runs one time.
foreach ($mode in 'per-user', 'portable') { foreach ($how in 'ok', 'badsum') {
  Case "updater .cmd, $mode, $how" {
    if ($sh -ne '5.1') { return }
    $pl = New-Place; Place-Old $pl $f[0] "caf$([char]0xE9) (x) 100%"
    $u = New-Update $pl $f[0] "$dir\$app" 999999 $f[1]
    $console = Start-In $pl "$env:SystemRoot\System32\conhost.exe" "cmd.exe /c $q2$q2$($u.Cmd)$q2 > $q2$LogDir\updater-cmd-$($f -join '-').txt$q2 2>&1$q2" @{ RENOTEPAD_UPDATE_EXE = "$dir\$app"; RENOTEPAD_UPDATE_PS1 = $u.Ps1 }
    if (-not $console.WaitForExit(40000)) { $console.Kill($true) }
    T 'exe' (Exe-State "$dir\$app") $(if ($f[1] -eq 'ok') { $newState } else { 'old 0.28.0' }); T 'files' (Files $dir) "LICENSE.txt,$app"
    T 'opens the release page' (Test-Path "$($pl.Dir)\opened.txt") ($f[1] -ne 'ok'); T 'temp folder' (Leftovers $pl) ''
    if ($f[1] -eq 'ok') { $a1, $w1 = Wait-App "$dir\$app"; T 'the new version started' ($null -ne $a1) $true }
  } @($mode, $how)
} }

# ---- docs/UNINSTALL.md: its three code blocks, exactly as they are. The variables in
# them name the test folders, and HKCU: is the test key.
$fence = [string][char]96 * 3
$blocks = @([regex]::Matches((Get-Content "$PSScriptRoot\..\..\docs\UNINSTALL.md" -Raw), "(?s)$fence(cmd|powershell)\r?\n(.*?)\r?\n$fence") | ForEach-Object { $_.Groups[2].Value })
if ($blocks.Count -ne 3) { throw 'docs/UNINSTALL.md has other commands now: correct this test.' }
function Run-Cmd($pl, $line) {
  Set-Content "$($pl.Dir)\typed.cmd" "@echo off$([char]13)$([char]10)set $($q2)ProgramFiles=$($pl.Dir)\pf$q2$([char]13)$([char]10)$line$([char]13)$([char]10)exit /b %errorlevel%"
  $typed = Start-In $pl "$env:SystemRoot\System32\cmd.exe" "/c $q2$($pl.Dir)\typed.cmd$q2" -Redirect
  if (-not $typed.WaitForExit(30000)) { $typed.Kill($true); return 'no end after 30 s' }
  $typed.ExitCode
}
function Run-Setup($pl, $arguments) { $setup = Start-In $pl "$work\releases\v$new\RENotepad-$new-setup.exe" "/VERYSILENT /SUPPRESSMSGBOXES $arguments"; $setup.WaitForExit(30000) | Out-Null; $setup.ExitCode }
# What Setup wrote, without what another program has beside it.
function Traces($pl, $scope) {
  $top = "HKCU:\$($pl.Hive)\$scope"
  @(Get-ChildItem $top -Recurse -ErrorAction SilentlyContinue | Where-Object { $_.Name -match 'RENotepad\.(txt|exe)|Nikko Gonzales|9562D408|shell\\RENotepad' -or @($_.Property | Where-Object { $_ -match '^RENotepad' }).Count } | ForEach-Object { $_.Name.Substring($_.Name.IndexOf($scope)) }) -join ','
}
Case 'uninstall, one user' {
  if ($sh -ne '5.1') { return }
  $pl = New-Place
  New-Item "$($pl.User)\Classes\.txt\OpenWithProgids" -Force | Out-Null; New-ItemProperty "$($pl.User)\Classes\.txt\OpenWithProgids" Other.txt -Value '' | Out-Null
  T 'install' (Run-Setup $pl "/CURRENTUSER /MERGETASKS=desktopicon,editwith $q2/DIR=$($pl.App)$q2") 0
  T 'there is something to remove' ((Traces $pl 'User').Length -gt 0) $true
  $a1, $w1 = Start-App $pl "$($pl.App)\$app"; Autosave $pl 1; Close-App $a1 $w1
  New-Item "$($pl.Local)\RENotepad\session\p1" -ItemType Directory -Force | Out-Null; Set-Content "$($pl.Local)\RENotepad\session\p1\tab_1.utf8" $draft
  $settings = (Get-Item "HKCU:\$($pl.Key)").Property.Count
  T 'exit code' (Run-Cmd $pl $blocks[0]) 0
  T 'app folder' (Test-Path $pl.App) $false
  T 'Start menu and desktop shortcuts' (@(Get-ChildItem $pl.Links -Recurse -File).Count) 0
  T 'Open with, Default apps, Edit with RENotepad, Installed apps' (Traces $pl 'User') ''
  T 'the entry of another app stays' ((Get-Item "$($pl.User)\Classes\.txt\OpenWithProgids").Property -join ',') 'Other.txt'
  T 'the settings stay' ($settings -gt 5 -and (Get-Item "HKCU:\$($pl.Key)").Property.Count -eq $settings) $true
  T 'the unsaved text stays' (Get-Content "$($pl.Local)\RENotepad\session\p1\tab_1.utf8") $draft
}
Case 'uninstall, all users' {
  if ($sh -ne '5.1') { return }
  $pl = New-Place; $dir = "$($pl.Dir)\pf\RENotepad"
  T 'install' (Run-Setup $pl "/ALLUSERS $q2/DIR=$dir$q2") 0
  T 'there is something to remove' ((Traces $pl 'Machine').Length -gt 0) $true
  T 'exit code' (Run-Cmd $pl $blocks[1]) 0
  T 'app folder' (Test-Path $dir) $false; T 'shortcuts' (@(Get-ChildItem $pl.Links -Recurse -File).Count) 0
  T 'registry' (Traces $pl 'Machine') ''
}
Case 'uninstall, a copy that is not installed' {
  if ($sh -ne '5.1') { return }
  $pl = New-Place; New-Item -ItemType Directory $pl.App | Out-Null; Copy-Item $Exe "$($pl.App)\$app"
  $lone = Start-In $pl "$($pl.App)\$app" '/Uninstall /VERYSILENT /SUPPRESSMSGBOXES /ALLUSERS'; $lone.WaitForExit(15000) | Out-Null
  T 'exit code' $lone.ExitCode 1; T 'the copy stays' (Exe-State "$($pl.App)\$app") $newState
}
Case 'uninstall, the block that deletes the settings' {
  $pl = New-Place
  New-Item "HKCU:\$($pl.Hive)\Software\RENotepad\Sub" -Force | Out-Null; New-Item "HKCU:\$($pl.Hive)\Software\Other" -Force | Out-Null
  New-Item "$($pl.Local)\RENotepad\session\p1" -ItemType Directory -Force | Out-Null; Set-Content "$($pl.Local)\RENotepad\session\p1\tab_1.utf8" $draft
  $r = Run-Script $pl '' -Text $blocks[2]
  T 'no error' "$($r.Ok) $($r.Error)" 'True '; T 'no question' ($r.Screen -match 'Confirm') $false
  T 'settings' (Test-Path "HKCU:\$($pl.Hive)\Software\RENotepad") $false; T 'open tabs' (Test-Path "$($pl.Local)\RENotepad") $false
  T 'the rest stays' (Test-Path "HKCU:\$($pl.Hive)\Software\Other") $true
}

try {
  if ($Dump) {
    $case = 'the scripts that the app writes'; $sh = 'app'
    $ps, $cm = Updater-Scripts (Get-Content "$Dump\plan.json" -Raw | ConvertFrom-Json)
    $lf = { param($t) $t.Replace([string][char]13, '').TrimStart([char]0xFEFF) }
    T '.ps1 is the one tested here' ((& $lf $ps) -ceq (& $lf ([IO.File]::ReadAllText("$Dump\updater.ps1")))) $true
    T '.cmd is the one tested here' ((& $lf $cm) -ceq (& $lf ([IO.File]::ReadAllText("$Dump\updater.cmd")))) $true
  }
  $at, $of = $Shard -split '/' | ForEach-Object { [int]$_ }; $i = 0
  foreach ($case in @($cases.Keys | Where-Object { $_ -like $Only })) {
    foreach ($sh in @($shells.Keys | Where-Object { $_ -like $Shell })) {
      if ($i++ % $of -ne $at - 1) { continue }
      $f = $cases[$case].Data
      try { & $cases[$case].Run } catch { "FAIL [$sh] $($case): $($_.Exception.Message) at line $($_.InvocationInfo.ScriptLineNumber)"; $script:failed = $true }
      Stop-Apps
    }
  }
} finally {
  # A shell that a broken case left.
  Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like "*$work\*" -and $_.ProcessId -ne $PID } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  Stop-Apps; $server.Stop()
  Get-ChildItem HKCU:\Software | Where-Object PSChildName -like "RENotepad.Test.Scripts.$stamp*" | Remove-Item -Recurse -Force
  for ($i = 0; $i -lt 20 -and (Test-Path $work); $i++) { Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 250 }
  if (Test-Path $work) { "FAIL the test folder stays: $work"; $script:failed = $true }
}
if ($script:failed) { exit 1 }
'ALL PASS'
exit 0
