# Install, update and uninstall on a clean Windows, with the real registry, the
# real PATH and no test hook: only for a GitHub runner (.github/workflows/ci.yml).
# The release of this commit does not exist yet, so github.com and
# raw.githubusercontent.com are a server on the runner that gives the files of
# dist\. The scripts and the app run as they are, over HTTPS.
#
# In PowerShell 7 and then in Windows PowerShell 5.1:
#   1. v0.28.0 with its own install.ps1 from the real GitHub
#   2. its own Check for updates > Update now to this build, with unsaved text
#   3. Check for updates > Update now of this build, to a release "99.0.0" with the
#      same exe: the first run of the new updater script
#   4. v0.28.0 again, and irm | iex of the new install.ps1 as the update
#   5. the commands of docs/UNINSTALL.md, a fresh install, the commands again
# Then an install for all users and its command.
# Usage: pwsh scripts/package.ps1; pwsh tests/ui/clean_windows.ps1 [-Part all|7|5.1]
# A part needs its own clean runner, and nothing of the other part. -Part 7 also has the
# install for all users, and the install of v0.28.0 in 5.1 on what PowerShell 7 left.
param([ValidateSet('all', '7', '5.1')][string]$Part = 'all')
# The checks that pass in each part. A new check raises the number: a part that stops early must fail.
$known = @{ all = 134; '7' = 72; '5.1' = 65 }[$Part]
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or -not $env:RUNNER_TEMP) { throw 'This changes hosts, the trusted certificates and the real install: only for a GitHub runner.' }
. "$PSScriptRoot\lib.ps1"
# No test hook, and a console as a user has it.
Get-ChildItem Env: | Where-Object Name -match '^(RENOTEPAD_|CI$|NO_COLOR$|TF_BUILD$)' | ForEach-Object { Remove-Item "Env:$($_.Name)" }
Add-Type -Path "$PSScriptRoot\install_scripts_lib.cs"
$repoDir = (Resolve-Path "$PSScriptRoot\..\..").Path
$work = "$env:RUNNER_TEMP\clean-windows"; New-Item -ItemType Directory $work | Out-Null
$appDir = "$env:LOCALAPPDATA\Programs\RENotepad"; $app = "$appDir\RENotepad.exe"
$cv = 'Microsoft\Windows\CurrentVersion'; $un = "$cv\Uninstall\{9562D408-3BDB-4707-8F3C-5AD893972561}_is1"
$draft = "Not saved yet: caf$([char]0xE9), $([char]0x4E2D)$([char]0x6587)"
$ps51 = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"; $ps7 = (Get-Process -Id $PID).Path
$crlf = "$([char]13)$([char]10)"

$fails = New-Object Collections.Generic.List[string]; $passes = New-Object Collections.Generic.List[string]
# The line of a check goes to the host: in the output it becomes a part of the
# value that a function returns, and nobody sees it.
function T($name, $got, $want) { $line = Check "[$sh] $name" $got $want; Write-Host $line; if ($line -like 'PASS *') { $passes.Add($line) } else { $fails.Add($line) } }
# One part of the test. An error in it is a FAIL, and the next part still runs.
function Part($name, [scriptblock]$body) {
  Write-Host "---- [$sh] $name"
  try { . $body } catch { $line = "FAIL [$sh] $name stopped at line $($_.InvocationInfo.ScriptLineNumber): $_"; Write-Host $line; $fails.Add($line) }
  Close-Apps
}
function Hash($f) { if (Test-Path $f) { (Get-FileHash $f).Hash } else { 'no file' } }
function User-Path {
  $k = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment')
  if ($k.GetValueNames() -notcontains 'Path') { return 'ExpandString ' }
  "$($k.GetValueKind('Path')) $($k.GetValue('Path', '', 'DoNotExpandEnvironmentNames'))"
}
# What an install makes in the registry. An entry of another app does not count.
function Traces([string]$hive = 'HKCU') {
  foreach ($k in 'Classes\RENotepad.txt', 'Classes\Applications\RENotepad.exe', 'Classes\*\shell\RENotepad', 'Nikko Gonzales', "$cv\App Paths\RENotepad.exe", $un) { if (Test-Path -LiteralPath "$($hive):\Software\$k") { $k } }
  if ((Get-Item "$($hive):\Software\RegisteredApplications" -ErrorAction SilentlyContinue).Property -contains 'RENotepad') { 'RegisteredApplications' }
  Get-ChildItem "$($hive):\Software\Classes" -ErrorAction SilentlyContinue | Where-Object PSChildName -like '.*' | ForEach-Object {
    $o = Get-Item -LiteralPath "$($_.PSPath)\OpenWithProgids" -ErrorAction SilentlyContinue
    if ($o -and $o.Property -contains 'RENotepad.txt') { "$($_.PSChildName)\OpenWithProgids" }
  }
}
function Links { foreach ($d in 'Programs', 'Desktop', 'CommonPrograms', 'CommonDesktopDirectory') { if (Test-Path "$([Environment]::GetFolderPath($d))\RENotepad.lnk") { $d } } }
function Leftovers { (Get-ChildItem $env:TEMP | Where-Object Name -match '^renotepad-(install|upd)' | ForEach-Object Name) -join ',' }
# A command as a user types it in a new shell. The answer is the exit code.
function In-Shell($exe, $command) {
  $code = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($command))
  $modules = $env:PSModulePath; if ($exe -eq $ps51) { $env:PSModulePath = $null }
  & $exe -NoProfile -ExecutionPolicy Bypass -OutputFormat Text -EncodedCommand $code 2>&1 | ForEach-Object { Write-Host "    | $_" }
  $env:PSModulePath = $modules; $LASTEXITCODE
}
function Start-Installed {
  # The updater tries pwsh.exe and then powershell.exe: without the folder of 7 in PATH it runs in 5.1.
  # The module path of this PowerShell 7 goes too: a PC without 7 does not have it, and 5.1 finds no Get-FileHash with it.
  $path = $env:Path; $modules = $env:PSModulePath
  if ($sh -eq '5.1') { $env:Path = (($path -split ';') | Where-Object { $_ -notlike '*\PowerShell\*' }) -join ';'; $env:PSModulePath = $null }
  $p = Start-Process $app -PassThru; $env:Path = $path; $env:PSModulePath = $modules
  $w = Wait-Top $p.Id 'RENotepad' $null; Start-Sleep 2; $p, $w
}
# What the console of the updater shows. The last text of it is its log.
$tool = "$work\tool.exe"
& "$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe "/out:$tool" "$PSScriptRoot\install_scripts_tool.cs"
if ($LASTEXITCODE) { throw 'csc failed' }
function Read-Console($id) {
  Remove-Item "$work\now.txt" -ErrorAction SilentlyContinue
  Start-Process $tool 'dump', $id, "$work\now.txt" -Wait
  if ((Test-Path "$work\now.txt") -and (Get-Content "$work\now.txt").Count -gt 1) { Copy-Item "$work\now.txt" "$work\console.txt" -Force }
}
function Running($p) { if ($p -isnot [Diagnostics.Process]) { "no process: $p" } elseif ($p.HasExited) { 'it closed' } else { Hash $p.Path } }
function Draft-In($w) { if ($w -is [IntPtr] -and $w -ne [IntPtr]::Zero) { Text ([Q]::VisibleEdit($w)) } else { 'no window' } }
# This build is there, also when the part before failed.
function Have-New {
  Close-Apps
  if ((Hash $app) -ne $newHash) { Write-Host '    | this build comes from its setup'; Start-Process $setup.FullName '/VERYSILENT', '/SUPPRESSMSGBOXES', '/CURRENTUSER' -Wait }
}
# Settings > Check for updates, then Update now. Returns the app that the script starts.
function Update-InApp($p, $w) {
  $server.Log.Clear()
  Cmd $w 49
  $dlg = Wait-Top $p.Id 'RENotepadDialog' 'Update available'
  T 'the app offers the update' ($dlg -ne [IntPtr]::Zero) $true
  if ($dlg -eq [IntPtr]::Zero) { return }
  Cmd $dlg 1
  # It asks about the text that is in no file. "Don't save": the session has the text.
  $ask = Wait-Top $p.Id 'RENotepadDialog' $null
  T 'the app asks about the unsaved text' ($ask -ne [IntPtr]::Zero) $true
  Cmd $ask 7
  $shells = @{}; $found = $null
  for ($i = 0; $i -lt 900; $i++) {
    Start-Sleep -Milliseconds 100
    Get-Process pwsh, powershell -ErrorAction SilentlyContinue | Where-Object { $_.StartTime -gt $p.StartTime -and $_.Id -ne $PID } | ForEach-Object { $shells[$_.Name] = 1; if ($i % 5 -eq 0) { Read-Console $_.Id } }
    $n = Get-Process RENotepad -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app -and $_.Id -ne $p.Id } | Select-Object -First 1
    if ($n) { $found = $n; break }
  }
  T 'the updater ran in' ($shells.Keys -join ',') $(if ($sh -eq '7') { 'pwsh' } else { 'powershell' })
  Write-Host '    the console of the updater:'; Get-Content "$work\console.txt" -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "    | $_" }
  Remove-Item "$work\console.txt" -ErrorAction SilentlyContinue
  Write-Host '    what the server got:'; @($server.Log) | ForEach-Object { Write-Host "    | $_" }
  if ($found) { $h = Wait-Top $found.Id 'RENotepad' $null; Start-Sleep 3; $found, $h }
}
function Close-Apps {
  Get-Process RENotepad -ErrorAction SilentlyContinue | Where-Object Path -eq $app | ForEach-Object {
    [Q]::PostMessageW([Q]::Top($_.Id, 'RENotepad', [NullString]::Value), $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    if (-not $_.WaitForExit(10000)) { Stop-Process -Id $_.Id -Force }
  }
}
function Check-New($path) {
  T 'exe' (Hash $app) $newHash
  T 'files' ((Get-ChildItem $appDir -Force | Sort-Object Name | ForEach-Object Name) -join ',') 'LICENSE.txt,RENotepad.exe'
  T 'version in Windows Settings' (Get-ItemProperty -LiteralPath "HKCU:\Software\$un").DisplayVersion $new
  T 'user PATH' (User-Path) $path; T 'temp folder' (Leftovers) ''
}
# The code blocks of the page, exactly as they are.
$fence = [string][char]96 * 3
$blocks = @([regex]::Matches((Get-Content "$repoDir\docs\UNINSTALL.md" -Raw), "(?s)$fence(cmd|powershell)\r?\n(.*?)\r?\n$fence") | ForEach-Object { $_.Groups[2].Value })
if ($blocks.Count -ne 3) { throw 'docs/UNINSTALL.md has other commands now: correct this test.' }
function In-Cmd($line) { Set-Content "$work\typed.cmd" "@echo off$crlf$line$($crlf)exit /b %errorlevel%"; cmd.exe /c "$work\typed.cmd" | Out-Host; $LASTEXITCODE }
function Check-Uninstalled($path) {
  T 'app folder' (Test-Path $appDir) $false; T 'shortcuts' ((Links) -join ',') ''; T 'registry' ((Traces) -join ',') ''
  T 'the settings stay' (Test-Path 'HKCU:\Software\RENotepad') $true
  T 'PATH stays as the page says' (User-Path) $path
}

# ---- the release files of this commit
$setup = Get-ChildItem "$repoDir\dist" -Filter '*-setup.exe' | Select-Object -First 1
$new = $setup.VersionInfo.ProductVersion; $newHash = Hash $setup.FullName
$tag = "v$new"
if ($new -eq '0.28.0') { $tag = 'v0.28.1' } # before the version bump: a release that v0.28.0 takes as newer
foreach ($v in $tag, 'v99.0.0') {
  $d = "$work\releases\$v"; New-Item -ItemType Directory $d | Out-Null
  Get-ChildItem "$repoDir\dist" -File | Where-Object Name -ne 'SHA256SUMS.txt' | ForEach-Object { Copy-Item $_.FullName "$d\$($_.Name.Replace($new, $v.Substring(1)))" }
  Get-ChildItem $d -File | ForEach-Object { "$((Hash $_.FullName).ToLower())  $($_.Name)" } | Set-Content "$d\SHA256SUMS.txt" -Encoding utf8NoBOM
}
$old = 'C0F01C141DCBF301F5F93F22D231E1FF1BC762026D7EB72070A054DE1236E7B9'
# These two only prepare the test, so a server with too much work gets 4 tries. A check gets one.
function Get-File($url, $file) {
  foreach ($wait in 5, 15, 30, 0) {
    try { Invoke-WebRequest $url -OutFile $file; return } catch { if (-not $wait) { throw }; Write-Host "    | $url again in $wait s: $_"; Start-Sleep $wait }
  }
}
Get-File 'https://github.com/nikkoxgonzales/RENotepad/releases/download/v0.28.0/RENotepad-0.28.0-setup.exe' "$work\old-setup.exe"
Get-File 'https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/v0.28.0/install.ps1' "$work\old-install.ps1"
$cert = New-SelfSignedCertificate -DnsName 'github.com', 'raw.githubusercontent.com', 'api.github.com' -CertStoreLocation Cert:\LocalMachine\My
Export-Certificate -Cert $cert -FilePath "$work\test.cer" | Out-Null
Import-Certificate -FilePath "$work\test.cer" -CertStoreLocation Cert:\LocalMachine\Root | Out-Null
$hosts = "$env:SystemRoot\System32\drivers\etc\hosts"; $hostsBytes = [IO.File]::ReadAllBytes($hosts)
$server = New-Object ReleaseServer "$work\releases", $tag, 443, $cert
$server.Script = [IO.File]::ReadAllBytes("$repoDir\install.ps1")
function Local-GitHub([bool]$on) {
  [IO.File]::WriteAllBytes($hosts, $hostsBytes)
  if ($on) { [IO.File]::AppendAllText($hosts, "$($crlf)127.0.0.1 github.com raw.githubusercontent.com api.github.com$crlf") }
  Clear-DnsClientCache; Start-Sleep 1
}
$readme = 'irm https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.ps1 | iex'
if (-not (Get-Content "$repoDir\README.md" -Raw).Contains($readme)) { throw 'README.md has another install command now: correct this test.' }

try {
  foreach ($sh in '7', '5.1' | Where-Object { $Part -in 'all', $_ }) {
    $shell = if ($sh -eq '7') { $ps7 } else { $ps51 }
    # A PATH as a new Windows has it, with a variable in it.
    $path0 = 'ExpandString %USERPROFILE%\AppData\Local\Microsoft\WindowsApps;'
    $path1 = "$($path0.TrimEnd(';'));$appDir"

    $first = {
      T 'start: no trace of the app' ((@(Traces) + @(Links)) -join ',') ''
      Set-ItemProperty HKCU:\Environment Path $path0.Substring(13) -Type ExpandString
      Local-GitHub $false
      T 'v0.28.0: install.ps1 exit code' (In-Shell $shell "& '$work\old-install.ps1' -Version 0.28.0 -NoPath") 0
      T 'v0.28.0: exe' (Hash $app) $old
    }
    Part 'v0.28.0 with its own install.ps1' $first

    Part 'the updater of v0.28.0' {
      Local-GitHub $true; $server.Latest = $tag
      $p, $w = Start-Installed; Cmd $w 67; Type-Text ([Q]::VisibleEdit($w)) $draft # Settings > autosave on
      $p, $w = Update-InApp $p $w
      T 'updated by the updater of v0.28.0: the new version runs' (Running $p) $newHash
      T 'with the unsaved text' (Draft-In $w) $draft
      Start-Sleep 3; Check-New $path0
    }

    Part 'the updater of this build' {
      Have-New; $server.Latest = 'v99.0.0'
      $p, $w = Start-Installed; T 'the text is there after a restart' (Draft-In $w) $draft
      $p, $w = Update-InApp $p $w
      T 'updated by the new updater: the app runs' (Running $p) $newHash
      T 'with the unsaved text' (Draft-In $w) $draft
      T 'it downloaded the release' (@($server.Log -like 'GET *blob/v99.0.0/*').Count) 2
      Start-Sleep 5; Check-New $path0
      T 'no updater console stays' (@(Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like '*renotepad-update-*' }).Count) 0
    }

    Part 'install.ps1 as the update, over v0.28.0 and an open app' {
      Close-Apps; $server.Latest = $tag
      $x = Start-Process "$work\old-setup.exe" '/VERYSILENT', '/SUPPRESSMSGBOXES', '/CURRENTUSER', '/MERGETASKS=desktopicon,editwith' -PassThru -Wait
      T 'v0.28.0 again' "$($x.ExitCode) $(Hash $app)" "0 $old"
      $p, $w = Start-Installed
      T 'install.ps1 as the update: exit code' (In-Shell $shell $readme) 0
      Check-New $path1
      T 'the open app stays, with its text' $(if (-not $p.HasExited) { Draft-In $w }) $draft
      T 'it keeps the desktop shortcut' ((Links) -join ',') 'Programs,Desktop'
      T 'install.ps1 again: exit code' (In-Shell $shell $readme) 0
      Check-New $path1
    }

    Part 'uninstall, and a fresh install' {
      Have-New
      T 'uninstall command: exit code' (In-Cmd $blocks[0]) 0
      Check-Uninstalled $path1
      T 'the unsaved text stays' (@(Get-ChildItem "$env:LOCALAPPDATA\RENotepad" -Recurse -File).Count -gt 0) $true
      T 'fresh install: exit code' (In-Shell $shell $readme) 0
      Check-New $path1; T 'Start menu shortcut' ((Links) -join ',') 'Programs'
      $byName = '$env:Path = [Environment]::GetEnvironmentVariable("Path", "User"); if ((Get-Command RENotepad).Source -ne "' + $app + '") { exit 1 }'
      T 'RENotepad starts by name in a new terminal' (In-Shell $shell $byName) 0
      $p, $w = Start-Installed; T 'the new install finds the unsaved text' (Draft-In $w) $draft
    }

    Part 'uninstall, and the settings' {
      Have-New
      T 'uninstall command: exit code' (In-Cmd $blocks[0]) 0
      Check-Uninstalled $path1
      T 'the PowerShell block of the page: exit code' (In-Shell $shell $blocks[2]) 0
      T 'settings and open tabs are gone' ((Test-Path 'HKCU:\Software\RENotepad') -or (Test-Path "$env:LOCALAPPDATA\RENotepad")) $false
    }
  }
  $sh = 'all users'
  if ($Part -ne '5.1') { Part 'an install for all users' {
    $x = Start-Process $setup.FullName '/VERYSILENT', '/SUPPRESSMSGBOXES', '/ALLUSERS' -PassThru -Wait
    T 'install' "$($x.ExitCode) $(Hash "$env:ProgramFiles\RENotepad\RENotepad.exe")" "0 $newHash"
    T 'uninstall command: exit code' (In-Cmd $blocks[1]) 0
    T 'folder' (Test-Path "$env:ProgramFiles\RENotepad") $false; T 'registry and shortcuts' ((@(Traces 'HKLM') + @(Traces) + @(Links)) -join ',') ''
  } }
  # In the whole test the run in 5.1 starts on what the run in 7 left. Its own runner has nothing left.
  if ($Part -eq '7') { $sh = '5.1 after 7'; $shell = $ps51; Part 'v0.28.0 with its own install.ps1' $first }
} finally {
  Local-GitHub $false; $server.Stop()
  Remove-Item "Cert:\LocalMachine\Root\$($cert.Thumbprint)", "Cert:\LocalMachine\My\$($cert.Thumbprint)" -ErrorAction SilentlyContinue
}
"---- part $($Part): $($passes.Count) checks passed, $known expected"
if ($passes.Count -lt $known) { $fails.Add("FAIL $($passes.Count) checks passed, and part $Part has $known") }
if ($fails.Count) { "---- $($fails.Count) failed"; $fails; exit 1 }
'ALL PASS'
exit 0
