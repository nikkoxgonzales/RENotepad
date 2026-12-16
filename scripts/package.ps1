# Builds the release assets into dist\:
#   RENotepad-<version>[-arm64]-setup.exe     installer (Inno Setup)
#   RENotepad-<version>[-arm64]-portable.zip  the exe + license, no install
#   SHA256SUMS.txt
# Inno Setup is fetched on first run (pinned version, hash-checked) and kept
# in .tools\innosetup-<version> in portable mode: nothing is installed system-wide.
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

# ---- Inno Setup
$innoVersion = '7.2.0-preview-1'
$innoTag = 'is-7_2_0_0'
$innoSha256 = '41B5B3D89C5E03A35EDCF5A576E5E7813AC63A584BF6CE4C34B0263972B6BDAA'
$iscc = if ($env:ISCC) { $env:ISCC } else { Join-Path $root ".tools\innosetup-$innoVersion\ISCC.exe" }
if (-not (Test-Path $iscc)) {
  $dl = Join-Path $root '.tools\inno-dl'
  New-Item -ItemType Directory -Force $dl | Out-Null
  $setup = Join-Path $dl "innosetup-$innoVersion-x64.exe"
  Invoke-WebRequest "https://github.com/jrsoftware/issrc/releases/download/$innoTag/innosetup-$innoVersion-x64.exe" -OutFile $setup
  if ((Get-FileHash $setup -Algorithm SHA256).Hash -ne $innoSha256) { Remove-Item $setup; throw 'Inno Setup download hash mismatch' }
  $p = Start-Process $setup -ArgumentList '/PORTABLE=1', '/VERYSILENT', '/SUPPRESSMSGBOXES', '/CURRENTUSER', '/NORESTART', "/DIR=$(Split-Path $iscc)" -PassThru -Wait
  if ($p.ExitCode -ne 0 -or -not (Test-Path $iscc)) { throw "Inno Setup install failed ($($p.ExitCode))" }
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

& $iscc /Q "/DAppVersion=$version" "/DArch=$Arch" "/DExePath=$exe" installer\RENotepad.iss
if ($LASTEXITCODE) { throw 'Inno Setup compile failed' }

Get-ChildItem $dist -File | Where-Object Name -ne 'SHA256SUMS.txt' | Sort-Object Name | ForEach-Object {
  "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)"
} | Set-Content (Join-Path $dist 'SHA256SUMS.txt') -Encoding utf8NoBOM
Get-ChildItem $dist -File | ForEach-Object { '{0,10:N0}  {1}' -f $_.Length, $_.Name }
