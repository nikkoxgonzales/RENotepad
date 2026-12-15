<#
.SYNOPSIS
  Smart installer and updater for RE:Notepad (Windows 10/11, x64 & ARM64).
.DESCRIPTION
  Automatically detects your CPU architecture and any existing RE:Notepad
  installation, checks the latest GitHub Release (without hitting GitHub API
  rate limits), verifies SHA-256 checksums, and installs or updates cleanly.

  Usage (PowerShell):
    irm https://raw.githubusercontent.com/nikkoxgonzales/RENotepad/main/install.ps1 | iex

  Direct usage with options:
    .\install.ps1 [-Version <ver>] [-Portable] [-InstallDir <dir>] [-Force] [-NoPath]
#>
[CmdletBinding()]
param(
  [string]$Version = $env:RENOTEPAD_VERSION,
  [switch]$Portable,
  [string]$InstallDir = $env:RENOTEPAD_INSTALL_DIR,
  [switch]$Force,
  [switch]$NoPath
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

if (-not $Portable -and $env:RENOTEPAD_PORTABLE -eq '1') { $Portable = $true }
if (-not $Force -and $env:RENOTEPAD_FORCE -eq '1') { $Force = $true }
if (-not $NoPath -and $env:RENOTEPAD_NO_PATH -eq '1') { $NoPath = $true }

$Repo = 'nikkoxgonzales/RENotepad'
$InnoAppId = '{9562D408-3BDB-4707-8F3C-5AD893972561}_is1'
$DefaultDir = Join-Path $env:LOCALAPPDATA 'Programs\RENotepad'

# Ensure TLS 1.2 on Windows PowerShell 5.1
try {
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch {}

function Write-Info([string]$Msg) { Write-Host "[RENotepad] $Msg" -ForegroundColor Cyan }
function Write-Ok([string]$Msg)   { Write-Host "[RENotepad] $Msg" -ForegroundColor Green }
function Write-Warn([string]$Msg) { Write-Host "[RENotepad] $Msg" -ForegroundColor Yellow }

function Get-HostArch {
  try {
    $arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant()
    if ($arch -eq 'arm64') { return 'arm64' }
    if ($arch -eq 'x64')   { return 'x64' }
  } catch {}
  $pa = ($env:PROCESSOR_ARCHITEW6432, $env:PROCESSOR_ARCHITECTURE | Where-Object { $_ } | Select-Object -First 1)
  if ($pa -match 'ARM64') { return 'arm64' }
  return 'x64'
}

function Parse-SemVer([string]$Raw) {
  if (-not $Raw) { return $null }
  $clean = $Raw.Trim().TrimStart('v', 'V')
  if ($clean -match '^(\d+)\.(\d+)\.(\d+)') {
    return [version]::new([int]$Matches[1], [int]$Matches[2], [int]$Matches[3])
  }
  return $null
}

function Find-ExistingInstall([string]$PreferredDir) {
  $candidates = New-Object System.Collections.Generic.List[string]
  if ($PreferredDir) {
    $candidates.Add($PreferredDir)
  } else {
    foreach ($root in @('HKCU:', 'HKLM:')) {
      $key = "$root\Software\Microsoft\Windows\CurrentVersion\Uninstall\$InnoAppId"
      if (Test-Path $key) {
        $loc = (Get-ItemProperty -Path $key -Name InstallLocation -ErrorAction SilentlyContinue).InstallLocation
        if ($loc) { $candidates.Add($loc.TrimEnd('\')) }
      }
    }
    $candidates.Add($DefaultDir)
  }

  foreach ($dir in ($candidates | Select-Object -Unique)) {
    $exe = Join-Path $dir 'RENotepad.exe'
    if (Test-Path $exe) {
      $vi = (Get-Item $exe).VersionInfo
      $verStr = if ($vi.ProductVersion) { $vi.ProductVersion } else { $vi.FileVersion }
      return [pscustomobject]@{
        Dir     = $dir
        Exe     = $exe
        Version = Parse-SemVer $verStr
        RawVer  = $verStr
        IsInno  = (Test-Path (Join-Path $dir 'unins000.exe'))
      }
    }
  }
  return $null
}

function Resolve-TargetTag([string]$RequestedVersion) {
  if ($RequestedVersion) {
    return 'v' + $RequestedVersion.Trim().TrimStart('v', 'V')
  }
  # Follow /releases/latest HTTP redirect directly (avoids GitHub REST API 60/hr IP rate limit)
  $latestUrl = "https://github.com/$Repo/releases/latest"
  $req = [System.Net.HttpWebRequest]::Create($latestUrl)
  $req.Method = 'HEAD'
  $req.AllowAutoRedirect = $false
  $req.UserAgent = 'RENotepad-Installer/1.0'
  $resp = $null
  try {
    $resp = $req.GetResponse()
    $loc = $resp.Headers['Location']
  } catch [System.Net.WebException] {
    if ($_.Exception.Response) {
      $loc = $_.Exception.Response.Headers['Location']
    } else {
      throw
    }
  } finally {
    if ($resp) { $resp.Close() }
  }
  if ($loc -and $loc -match '/releases/tag/([^/?#]+)') {
    return $Matches[1]
  }
  throw "Could not resolve latest release tag from $latestUrl."
}

function Get-ExpectedHash([string]$SumsPath, [string]$AssetName) {
  foreach ($line in (Get-Content -Path $SumsPath)) {
    if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$') {
      if ($Matches[2].Trim() -ieq $AssetName) {
        return $Matches[1].ToUpperInvariant()
      }
    }
  }
  return $null
}

function Add-ToUserPath([string]$Dir) {
  $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
  $parts = @()
  if ($userPath) {
    $parts = $userPath -split ';' | Where-Object { $_.Trim() -ne '' }
  }
  $normTarget = $Dir.TrimEnd('\')
  foreach ($p in $parts) {
    if ($p.TrimEnd('\') -ieq $normTarget) { return $false }
  }
  $newPath = (@($parts) + $normTarget) -join ';'
  [Environment]::SetEnvironmentVariable('Path', $newPath, 'User')
  if (($env:Path -split ';') -notcontains $normTarget) {
    $env:Path = "$env:Path;$normTarget"
  }
  return $true
}

$arch = Get-HostArch
$existing = Find-ExistingInstall $InstallDir

Write-Info "Checking latest release for Windows ($arch)..."
$tag = Resolve-TargetTag $Version
$targetVer = Parse-SemVer $tag
if (-not $targetVer) {
  throw "Could not parse release version from tag '$tag'."
}
$targetStr = $targetVer.ToString()

if ($existing -and $existing.Version -and -not $Force) {
  if ($existing.Version -ge $targetVer) {
    Write-Ok "RE:Notepad v$($existing.Version) is already up to date ($($existing.Exe))."
    return
  }
  Write-Info "Updating RE:Notepad v$($existing.Version) -> v$targetStr ($arch)..."
} elseif ($existing) {
  Write-Info "Reinstalling RE:Notepad v$targetStr ($arch)..."
} else {
  Write-Info "Installing RE:Notepad v$targetStr ($arch)..."
}

$usePortable = $Portable -or ([bool]$InstallDir)
$archSuffix = if ($arch -eq 'arm64') { '-arm64' } else { '' }
$assetName = if ($usePortable) {
  "RENotepad-$targetStr$archSuffix-portable.zip"
} else {
  "RENotepad-$targetStr$archSuffix-setup.exe"
}

$baseUrl = "https://github.com/$Repo/releases/download/$tag"
$assetUrl = "$baseUrl/$assetName"
$sumsUrl  = "$baseUrl/SHA256SUMS.txt"

$tmpDir = Join-Path $env:TEMP ("renotepad-install-" + [Guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Path $tmpDir -Force | Out-Null

try {
  $assetPath = Join-Path $tmpDir $assetName
  Write-Info "Downloading $assetName..."
  Invoke-WebRequest -Uri $assetUrl -OutFile $assetPath -UseBasicParsing

  $sumsPath = Join-Path $tmpDir 'SHA256SUMS.txt'
  try {
    Invoke-WebRequest -Uri $sumsUrl -OutFile $sumsPath -UseBasicParsing
    $expectedHash = Get-ExpectedHash $sumsPath $assetName
    if ($expectedHash) {
      $actualHash = (Get-FileHash -Path $assetPath -Algorithm SHA256).Hash.ToUpperInvariant()
      if ($actualHash -ne $expectedHash) {
        throw "SHA-256 mismatch for $assetName (expected $expectedHash, got $actualHash)."
      }
      Write-Info "SHA-256 verified."
    } else {
      Write-Warn "Checksum entry for $assetName not found in SHA256SUMS.txt; skipping verification."
    }
  } catch {
    if ($_.Exception.Message -like 'SHA-256 mismatch*') { throw }
    Write-Warn "Could not download SHA256SUMS.txt; skipping verification."
  }

  $targetDir = if ($InstallDir) { $InstallDir } elseif ($existing) { $existing.Dir } else { $DefaultDir }

  if ($usePortable) {
    $extractDir = Join-Path $tmpDir 'extract'
    Expand-Archive -Path $assetPath -DestinationPath $extractDir -Force
    $srcExe = Get-ChildItem -Path $extractDir -Filter 'RENotepad.exe' -Recurse | Select-Object -First 1
    if (-not $srcExe) { throw "RENotepad.exe not found inside $assetName." }

    $dstExe = Join-Path $targetDir 'RENotepad.exe'
    $running = Get-Process -Name 'RENotepad' -ErrorAction SilentlyContinue | Where-Object {
      try { $_.Path -ieq $dstExe } catch { $false }
    }
    if ($running) {
      Write-Info "Closing running RENotepad instance at $dstExe..."
      $running | Stop-Process -Force
      Start-Sleep -Milliseconds 400
    }

    New-Item -ItemType Directory -Path $targetDir -Force | Out-Null
    Copy-Item -Path $srcExe.FullName -Destination $dstExe -Force
    $licenseFile = Get-ChildItem -Path $extractDir -Filter 'LICENSE*' -Recurse | Select-Object -First 1
    if ($licenseFile) {
      Copy-Item -Path $licenseFile.FullName -Destination (Join-Path $targetDir $licenseFile.Name) -Force
    }
  } else {
    Write-Info "Running silent installer..."
    $innoArgs = @(
      '/VERYSILENT',
      '/SUPPRESSMSGBOXES',
      '/NORESTART',
      '/SP-',
      '/CLOSEAPPLICATIONS',
      '/RESTARTAPPLICATIONS',
      '/CURRENTUSER'
    )
    $proc = Start-Process -FilePath $assetPath -ArgumentList $innoArgs -Wait -PassThru
    if ($proc.ExitCode -ne 0) {
      throw "Installer exited with code $($proc.ExitCode)."
    }
  }

  $installed = Find-ExistingInstall $InstallDir
  $finalDir = if ($installed) { $installed.Dir } else { $targetDir }
  $finalExe = Join-Path $finalDir 'RENotepad.exe'

  if (-not $NoPath) {
    if (Add-ToUserPath $finalDir) {
      Write-Info "Added $finalDir to user PATH."
    }
  }

  $finalVer = if ($installed -and $installed.Version) { $installed.Version.ToString() } else { $targetStr }
  Write-Ok "RE:Notepad v$finalVer is ready at $finalExe"
  Write-Host "Run 'RENotepad' from a terminal or Win+R to launch."
} finally {
  Remove-Item -Path $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
}
