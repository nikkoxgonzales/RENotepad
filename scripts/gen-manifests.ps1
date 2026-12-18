# Generates Scoop and Winget package manifests from Cargo.toml and dist\SHA256SUMS.txt.
# Usage: pwsh scripts/gen-manifests.ps1 [-SumsPath dist\SHA256SUMS.txt] [-OutDir dist\manifests]
param(
  [string]$SumsPath = 'dist\SHA256SUMS.txt',
  [string]$OutDir = 'dist\manifests'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (-not (Test-Path $SumsPath)) { throw "Checksums file not found: $SumsPath (run scripts/package.ps1 first)" }

$hashes = @{}
foreach ($line in Get-Content $SumsPath) {
  if ($line -match '^([0-9a-fA-F]{64})\s+(.+)$') { $hashes[$Matches[2].Trim()] = $Matches[1].ToLower() }
}

$repo = 'https://github.com/nikkoxgonzales/RENotepad'
$baseUrl = "$repo/releases/download/v$version"
$x64Zip = "RENotepad-$version-portable.zip"
$x64Setup = "RENotepad-$version-setup.exe"
$arm64Zip = "RENotepad-$version-arm64-portable.zip"
$arm64Setup = "RENotepad-$version-arm64-setup.exe"
if (-not $hashes[$x64Zip] -or -not $hashes[$x64Setup]) { throw "Expected $x64Zip and $x64Setup in $SumsPath" }

$scoopDir = Join-Path $OutDir 'scoop'
$wingetDir = Join-Path $OutDir 'winget'
New-Item -ItemType Directory -Force $scoopDir, $wingetDir | Out-Null

$scoopArch = [ordered]@{ '64bit' = [ordered]@{ url = "$baseUrl/$x64Zip"; hash = $hashes[$x64Zip] } }
$scoopAutoArch = [ordered]@{ '64bit' = [ordered]@{ url = "$repo/releases/download/v`$version/RENotepad-`$version-portable.zip" } }
if ($hashes[$arm64Zip]) {
  $scoopArch['arm64'] = [ordered]@{ url = "$baseUrl/$arm64Zip"; hash = $hashes[$arm64Zip] }
  $scoopAutoArch['arm64'] = [ordered]@{ url = "$repo/releases/download/v`$version/RENotepad-`$version-arm64-portable.zip" }
}
$scoop = [ordered]@{
  version      = $version
  description  = "Windows 10's Notepad, reverse-engineered and rebuilt in Rust, wearing Windows 11's look."
  homepage     = $repo
  license      = 'MIT'
  architecture = $scoopArch
  bin          = 'RENotepad.exe'
  shortcuts    = @(, @('RENotepad.exe', 'RE:Notepad'))
  checkver     = 'github'
  autoupdate   = [ordered]@{
    architecture = $scoopAutoArch
    hash         = [ordered]@{ url = "$repo/releases/download/v`$version/SHA256SUMS.txt" }
  }
}
$scoop | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $scoopDir 'renotepad.json') -Encoding utf8NoBOM

$id = 'NikkoGonzales.RENotepad'
$date = (Get-Date).ToString('yyyy-MM-dd')
"# yaml-language-server: `$schema=https://aka.ms/winget-manifest.version.1.6.0.schema.json`nPackageIdentifier: $id`nPackageVersion: $version`nDefaultLocale: en-US`nManifestType: version`nManifestVersion: 1.6.0" | Set-Content (Join-Path $wingetDir "$id.yaml") -Encoding utf8NoBOM

$installers = "  - Architecture: x64`n    InstallerUrl: $baseUrl/$x64Setup`n    InstallerSha256: $($hashes[$x64Setup].ToUpper())"
if ($hashes[$arm64Setup]) {
  $installers += "`n  - Architecture: arm64`n    InstallerUrl: $baseUrl/$arm64Setup`n    InstallerSha256: $($hashes[$arm64Setup].ToUpper())"
}
"# yaml-language-server: `$schema=https://aka.ms/winget-manifest.installer.1.6.0.schema.json`nPackageIdentifier: $id`nPackageVersion: $version`nInstallerType: exe`nScope: user`nInstallerSwitches:`n  Silent: /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CURRENTUSER`n  SilentWithProgress: /SILENT /SUPPRESSMSGBOXES /NORESTART /CURRENTUSER`n  InstallLocation: /DIR=`"<INSTALLPATH>`"`nProductCode: '{9562D408-3BDB-4707-8F3C-5AD893972561}_is1'`nUpgradeBehavior: install`nReleaseDate: $date`nInstallers:`n$installers`nManifestType: installer`nManifestVersion: 1.6.0" | Set-Content (Join-Path $wingetDir "$id.installer.yaml") -Encoding utf8NoBOM

"# yaml-language-server: `$schema=https://aka.ms/winget-manifest.defaultLocale.1.6.0.schema.json`nPackageIdentifier: $id`nPackageVersion: $version`nPackageLocale: en-US`nPublisher: Nikko Gonzales`nPublisherUrl: $repo`nPublisherSupportUrl: $repo/issues`nPackageName: RE:Notepad`nPackageUrl: $repo`nLicense: MIT`nLicenseUrl: $repo/blob/main/LICENSE`nShortDescription: Windows 10's Notepad, reverse-engineered and rebuilt in Rust, wearing Windows 11's look.`nTags:`n  - editor`n  - markdown`n  - notepad`n  - rust`n  - text-editor`nManifestType: defaultLocale`nManifestVersion: 1.6.0" | Set-Content (Join-Path $wingetDir "$id.locale.en-US.yaml") -Encoding utf8NoBOM

Write-Output "Generated Scoop and Winget manifests in $OutDir for v$version"
