# Builds the release assets into dist\:
#   RENotepad-<version>[-arm64]-setup.exe     installer: a copy of RENotepad.exe,
#                                             which installs itself when its file
#                                             name contains "-setup" (src/setup.rs)
#   RENotepad-<version>[-arm64]-portable.zip  the exe + license, no install
#   SHA256SUMS.txt
# No setup engine, no payload, no download: the installer is the editor (#101).
# The release workflow (.github/workflows/release.yml) runs this same script.
# Usage: pwsh scripts/package.ps1 [-Arch x64|arm64] [-SkipBuild] [-KeepDist]
param(
  [ValidateSet('x64', 'arm64')][string]$Arch = 'x64',
  [switch]$SkipBuild,
  [switch]$KeepDist
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($env:GITHUB_REF_TYPE -eq 'tag' -and $env:GITHUB_REF_NAME -ne "v$version") {
  throw "Tag $env:GITHUB_REF_NAME doesn't match Cargo.toml version $version"
}

# ---- build
$target = if ($Arch -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { $null }
if (-not $SkipBuild) {
  $cargo = if (Get-Command cargo -ErrorAction SilentlyContinue) { 'cargo' } else { Join-Path $HOME '.cargo\bin\cargo.exe' }
  if ($target) {
    & $cargo build --release --target $target
  } else {
    & $cargo build --release
  }
  if ($LASTEXITCODE) { throw 'cargo build failed' }
}
$exe = if ($target) { Join-Path $root "target\$target\release\RENotepad.exe" } else { Join-Path $root 'target\release\RENotepad.exe' }
$exeVersion = (Get-Item $exe).VersionInfo.ProductVersion
if ($exeVersion -ne $version) { throw "exe says $exeVersion, Cargo.toml says ${version}: rebuild" }

# ---- assets
$dist = Join-Path $root 'dist'
if (-not $KeepDist -and (Test-Path $dist)) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Force $dist | Out-Null

$suffix = if ($Arch -eq 'arm64') { '-arm64' } else { '' }
$stage = Join-Path $dist "portable-$Arch"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory $stage | Out-Null
Copy-Item $exe $stage
Copy-Item LICENSE (Join-Path $stage 'LICENSE.txt')
$zip = Join-Path $dist "RENotepad-$version$suffix-portable.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path "$stage\*" -DestinationPath $zip
Remove-Item $stage -Recurse

$setup = Join-Path $dist "RENotepad-$version$suffix-setup.exe"
Copy-Item $exe $setup -Force
if ((Get-FileHash $setup).Hash -ne (Get-FileHash $exe).Hash) { throw 'setup copy differs from the built exe' }

Get-ChildItem $dist -File | Where-Object Name -ne 'SHA256SUMS.txt' | Sort-Object Name | ForEach-Object {
  "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)"
} | Set-Content (Join-Path $dist 'SHA256SUMS.txt') -Encoding utf8NoBOM
Get-ChildItem $dist -File | ForEach-Object { '{0,10:N0}  {1}' -f $_.Length, $_.Name }
