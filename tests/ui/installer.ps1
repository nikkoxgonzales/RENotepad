# The self-installing setup (src/setup.rs), end to end, isolated from a real
# install: RENOTEPAD_SETUP_ROOT moves its registry entries under
# HKCU\Software\RENotepad.Test.Setup.<stamp>, RENOTEPAD_SETUP_LINKS its
# shortcuts and /DIR the app into a temp folder, and RENOTEPAD_KEY (lib.ps1) the
# pins marker. Notepad's pins come from a made-up jump list (RENOTEPAD_PINS_FROM
# / RENOTEPAD_PINS_TO), never the real ones. So it runs also where RENotepad is
# installed, and shows no window.
# - An upgrade over an Inno Setup install removes unins000.* and keeps its tasks.
# - Setup imports the pins once; a reinstall doesn't offer it again, also after
#   the user declined it.
# - The Start menu shortcut and the RENotepad.txt ProgID carry the app ID.
# - A reinstall over a running RENotepad.exe works and keeps the chosen tasks.
# - RENotepad.exe /Uninstall /VERYSILENT removes the app folder (the running
#   uninstaller included), the shortcuts and every registry entry Setup made;
#   another app's entry under a file type stays.
# Usage: pwsh tests/ui/installer.ps1 [-Setup dist\RENotepad-x.y.z-setup.exe]
param([string]$Setup = (Get-ChildItem (Join-Path $PSScriptRoot '..\..\dist') -Filter 'RENotepad-*-setup.exe' -ErrorAction SilentlyContinue | Select-Object -First 1).FullName)
. "$PSScriptRoot\lib.ps1"
. "$PSScriptRoot\jumplist.ps1"
$script:failed = $false
if (-not $Setup -or -not (Test-Path $Setup)) { Write-Host 'No setup found: run scripts/package.ps1 first.'; exit 2 }

$stamp = [guid]::NewGuid().ToString('N').Substring(0, 8)
$root = "Software\RENotepad.Test.Setup.$stamp"
$reg = "HKCU:\$root\User"
$un = "$reg\Microsoft\Windows\CurrentVersion\Uninstall\{9562D408-3BDB-4707-8F3C-5AD893972561}_is1"
$work = Join-Path ([IO.Path]::GetTempPath()) "renotepad-setup-$stamp"
$app = Join-Path $work 'app'
$links = Join-Path $work 'links'
$env:RENOTEPAD_SETUP_ROOT = $root
$env:RENOTEPAD_SETUP_LINKS = $links
$from = "RENotepad.Test.SetupFrom.$stamp"; $to = "RENotepad.Test.SetupTo.$stamp"
New-Item -ItemType Directory $work | Out-Null
$f1 = Join-Path $work 'pin one.txt'; $f2 = Join-Path $work 'pin two.md'; Set-Content $f1 x; Set-Content $f2 x
$editor = $null

function Install([string[]]$More = @()) {
  $p = Start-Process $Setup -ArgumentList (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/CURRENTUSER', '/NORESTART', ('"/DIR={0}"' -f $app)) + $More) -PassThru -Wait
  $p.ExitCode
}
function Marker { (Get-ItemProperty $TestKey -ErrorAction SilentlyContinue).fNotepadPinsImported }
function AppId($lnk) {
  $item = (New-Object -ComObject Shell.Application).Namespace((Split-Path $lnk)).ParseName((Split-Path $lnk -Leaf))
  if ($item) { $item.ExtendedProperty('System.AppUserModel.ID') }
}

try {
  # Another app's entry under .txt: uninstall must leave it.
  New-Item "$reg\Classes\.txt\OpenWithProgids" -Force | Out-Null
  New-ItemProperty "$reg\Classes\.txt\OpenWithProgids" -Name 'Other.txt' -Value '' | Out-Null
  [Pins.L]::Pin($from, $f1); [Pins.L]::Pin($from, $f2)
  $env:RENOTEPAD_PINS_FROM = $from; $env:RENOTEPAD_PINS_TO = $to

  # An Inno Setup install of an older version: its uninstaller files and values.
  New-Item -ItemType Directory $app | Out-Null
  Set-Content "$app\unins000.exe" x; Set-Content "$app\unins000.dat" x
  New-Item $un -Force | Out-Null
  Set-ItemProperty -LiteralPath $un -Name InstallLocation -Value "$app\"
  Set-ItemProperty -LiteralPath $un -Name UninstallString -Value ('"{0}\unins000.exe"' -f $app)
  Set-ItemProperty -LiteralPath $un -Name 'Inno Setup: Selected Tasks' -Value 'editwith'

  Check 'declined install exit code' (Install '/MERGETASKS="!importpins"') 0
  Check 'the Inno Setup uninstaller is gone' ((Test-Path "$app\unins000.exe") -or (Test-Path "$app\unins000.dat")) $false
  Check "Inno Setup's values are gone" ((Get-ItemProperty -LiteralPath $un).'Inno Setup: Selected Tasks') $null
  Check "Inno Setup's tasks carry over" (Test-Path -LiteralPath "$reg\Classes\*\shell\RENotepad") $true
  Check 'a declined import pins nothing' ([Pins.L]::Pinned($to).Count) 0
  Check 'a declined import still writes the marker' (Marker) 1
  Remove-ItemProperty $TestKey -Name fNotepadPinsImported

  Check 'install exit code' (Install '/MERGETASKS="importpins,desktopicon,editwith"') 0
  Check 'setup imported the pins' (([Pins.L]::Pinned($to) | Split-Path -Leaf) -join ',') 'pin one.txt,pin two.md'
  Check 'import marker written' (Marker) 1
  Check 'exe version' ((Get-Item "$app\RENotepad.exe").VersionInfo.ProductVersion) ((Get-Item $Setup).VersionInfo.ProductVersion)
  Check 'license installed' (Test-Path "$app\LICENSE.txt") $true
  Check 'Start menu shortcut app ID' (AppId "$links\Programs\RENotepad.lnk") 'NikkoGonzales.RENotepad'
  Check 'desktop shortcut app ID' (AppId "$links\Desktop\RENotepad.lnk") 'NikkoGonzales.RENotepad'
  Check 'ProgID app ID' ((Get-ItemProperty "$reg\Classes\RENotepad.txt").AppUserModelID) 'NikkoGonzales.RENotepad'
  Check 'edit-with menu' ((Get-ItemProperty -LiteralPath "$reg\Classes\*\shell\RENotepad").'(default)') 'Edit with RENotepad'
  $u = Get-ItemProperty -LiteralPath $un
  Check 'uninstall key version' $u.DisplayVersion ((Get-Item $Setup).VersionInfo.ProductVersion)
  Check 'uninstall key location' $u.InstallLocation "$app\"
  Check 'uninstall string' $u.UninstallString ('"{0}\RENotepad.exe" /Uninstall' -f $app)
  Check 'quiet uninstall string' $u.QuietUninstallString ('"{0}\RENotepad.exe" /Uninstall /VERYSILENT' -f $app)
  Check '17 file types' (@((Get-Item "$reg\Nikko Gonzales\RENotepad\Capabilities\FileAssociations").Property).Count) 17

  # A reinstall over a running copy: the running exe moves aside.
  [Pins.L]::Clear($to)
  $editor = Start-Process "$app\RENotepad.exe" -WindowStyle Hidden -WorkingDirectory $work -PassThru
  Start-Sleep -Milliseconds 1500
  Check 'the installed copy runs' $editor.HasExited $false
  Check 'reinstall over a running copy exit code' (Install) 0
  Check 'reinstall does not import again' ([Pins.L]::Pinned($to).Count) 0
  Check 'reinstall keeps the desktop shortcut' (Test-Path "$links\Desktop\RENotepad.lnk") $true
  Check 'reinstall keeps the edit-with menu' (Test-Path -LiteralPath "$reg\Classes\*\shell\RENotepad") $true
  Check 'no .new file left' (Test-Path "$app\RENotepad.exe.new") $false
  Check 'the moved-aside running copy is deleted' (@(Get-ChildItem $app -Filter 'RENotepad.exe.old*').Count) 0
  Stop-Process -Id $editor.Id -Force -ErrorAction SilentlyContinue; $editor.WaitForExit(5000) | Out-Null

  # The installed exe uninstalls itself, and deletes itself while it runs.
  $p = Start-Process "$app\RENotepad.exe" -ArgumentList '/Uninstall', '/VERYSILENT', '/SUPPRESSMSGBOXES' -WorkingDirectory $app -PassThru -Wait
  Check 'uninstall exit code' $p.ExitCode 0
} finally {
  if ($editor -and -not $editor.HasExited) { Stop-Process -Id $editor.Id -Force -ErrorAction SilentlyContinue }
  $env:RENOTEPAD_PINS_FROM = $null; $env:RENOTEPAD_PINS_TO = $null
  [Pins.L]::Clear($from); [Pins.L]::Clear($to)
  $ad = Join-Path $env:APPDATA 'Microsoft\Windows\Recent\AutomaticDestinations'
  foreach ($id in $from, $to) { Remove-Item (Join-Path $ad "$([Pins.L]::FileName($id)).automaticDestinations-ms") -ErrorAction SilentlyContinue }
}
Check 'uninstall removed the app folder' (Test-Path $app) $false
Check 'uninstall removed the shortcuts' ((Test-Path "$links\Programs\RENotepad.lnk") -or (Test-Path "$links\Desktop\RENotepad.lnk")) $false
foreach ($k in 'Classes\RENotepad.txt', 'Classes\Applications\RENotepad.exe', 'Nikko Gonzales', 'Microsoft\Windows\CurrentVersion\App Paths\RENotepad.exe', 'Classes\.md', 'Microsoft\Windows\CurrentVersion\Uninstall\{9562D408-3BDB-4707-8F3C-5AD893972561}_is1') {
  Check "uninstall removed $k" (Test-Path -LiteralPath "$reg\$k") $false
}
Check 'uninstall removed the edit-with menu' (Test-Path -LiteralPath "$reg\Classes\*\shell\RENotepad") $false
Check "another app's file type entry stays" ((Get-Item "$reg\Classes\.txt\OpenWithProgids").Property -join ',') 'Other.txt'
Remove-Item "HKCU:\$root" -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
$env:RENOTEPAD_SETUP_ROOT = $null; $env:RENOTEPAD_SETUP_LINKS = $null
if ($script:failed) { exit 1 }
