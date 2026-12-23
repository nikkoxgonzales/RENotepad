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

  Set RENOTEPAD_NO_ANIMATION=1 for plain text.
#>
[CmdletBinding()]
param(
  [string]$Version = $env:RENOTEPAD_VERSION,
  [switch]$Portable,
  [string]$InstallDir = $env:RENOTEPAD_INSTALL_DIR,
  [switch]$Force,
  [switch]$NoPath
)

# With "irm | iex" these two are the ones of the user's shell: the end puts them back.
$shellPreferences = $ErrorActionPreference, $ProgressPreference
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

#region progress display
# The logo and the live line. src/update.rs puts this region into the updater
# script as it is, so it needs nothing from the rest of this file. ASCII only:
# Windows PowerShell 5.1 reads a file without a BOM in the old code page. The
# blocks and the bar are spaces with a background color, so any font shows them.

function New-Progress([string]$Version) {
  $ui = @{
    On = $false; Ended = $false; Logo = $true; Esc = [string][char]27; Mark = 'ok'
    Clock = [Diagnostics.Stopwatch]::StartNew(); Last = -1000.0
    # Lines from the live line up to the top of the logo.
    Up = 13; Width = 0; Height = 0
    Version = $Version; Step = ''; Detail = ''; Part = -1.0; Blocks = @()
  }
  try {
    $style = Get-Variable PSStyle -ValueOnly -ErrorAction Ignore
    $ui.Width = [Console]::WindowWidth
    $ui.Height = [Console]::WindowHeight
    $ui.On = [bool]$Host.UI.SupportsVirtualTerminal -and -not [Console]::IsOutputRedirected -and
      $ui.Width -ge 72 -and $ui.Height -ge 18 -and $env:RENOTEPAD_NO_ANIMATION -ne '1' -and
      -not $env:CI -and -not $env:TF_BUILD -and -not $env:NO_COLOR -and
      -not ($style -and $style.OutputRendering -eq 'PlainText')
  } catch { $ui.On = $false }
  if (-not $ui.On) { return $ui }

  # The East Asian code pages draw the check mark two columns wide.
  $enc = [Console]::OutputEncoding
  $mark = [string][char]0x221A
  if (($env:WT_SESSION -or (932, 936, 949, 950 -notcontains $enc.CodePage)) -and $enc.GetString($enc.GetBytes($mark)) -eq $mark) { $ui.Mark = $mark }

  $rows = '####. #### ..', '#...# #... ##', '#...# #... ##', '####. ###. ..', '#.#.. #... ##', '#..#. #... ##', '#...# #### ..'
  $ui.Blocks = @(for ($r = 0; $r -lt 7; $r++) {
    for ($c = 0; $c -lt 13; $c++) {
      if ($rows[$r][$c] -ne '#') { continue }
      # The bottom rows fall first, the colon last.
      $at = (6 - $r) * 105 + (($c * 7 + $r * 3) % 5) * 28
      if ($c -ge 11) { $at += 120 }
      @{ Row = $r + 1; Col = $c + 2; At = $at; Colon = $c -ge 11 }
    }
  })
  $Host.UI.Write("$($ui.Esc)[?25l" + ("`r`n" * 14))
  return $ui
}

# "r;g;b" between two colors.
function Get-MixedColor([double]$Part, [int[]]$From, [int[]]$To) {
  '{0};{1};{2}' -f [int]($From[0] + ($To[0] - $From[0]) * $Part), [int]($From[1] + ($To[1] - $From[1]) * $Part), [int]($From[2] + ($To[2] - $From[2]) * $Part)
}

# The logo and the two lines below it, $Ms after the start (complete at 1500).
function Get-LogoText($Ui, [double]$Ms) {
  $e = $Ui.Esc
  $flash = if ($Ms -gt 1180 -and $Ms -lt 1500) { [Math]::Sin(($Ms - 1180) / 320 * [Math]::PI) } else { 0 }
  $light = 236, 242, 250
  $blue = 56, 176, 255
  $cells = @{}
  foreach ($b in $Ui.Blocks) {
    $t = [Math]::Min(1.0, ($Ms - $b.At) / 380)
    if ($t -lt 0) { continue }
    $own = if ($b.Colon) { $blue } else { $light }
    $row = [int][Math]::Floor($b.Row * $t * $t)
    $cells[$row * 17 + $b.Col] = if ($t -lt 1) { Get-MixedColor $t $blue $own } else { Get-MixedColor $flash $own (255, 255, 255) }
  }
  $out = New-Object Text.StringBuilder
  [void]$out.Append("$e[$($Ui.Up)A")
  for ($r = 0; $r -lt 9; $r++) {
    $tile = Get-MixedColor (0.6 * $flash) (48 - 3 * $r), (70 - 4 * $r), (106 - 6 * $r) (120, 165, 220)
    $last = ''
    [void]$out.Append("`r  ")
    for ($c = 0; $c -lt 17; $c++) {
      $color = $cells[$r * 17 + $c]
      if (-not $color) { $color = $tile }
      if (($r -eq 0 -or $r -eq 8) -and ($c -eq 0 -or $c -eq 16)) { $color = 'none' }
      if ($color -ne $last) {
        [void]$out.Append($(if ($color -eq 'none') { "$e[0m" } else { "$e[48;2;${color}m" }))
        $last = $color
      }
      [void]$out.Append('  ')
    }
    [void]$out.Append("$e[0m$e[K$e[1B")
  }
  $ver = if ($Ui.Version) { " v$($Ui.Version)" } else { '' }
  [void]$out.Append("$e[1B`r  $e[1mRE:Notepad$e[0m$ver$e[K$e[1B`r  $e[90mThe classic Notepad with the Windows 11 look.$e[0m$e[K$e[1B")
  [void]$out.Append("$e[$($Ui.Up - 12)B`r")
  return $out.ToString()
}

# Draw the next frame. It returns at once when the last one is under 30 ms old.
function Update-Progress($Ui) {
  if (-not $Ui.On) { return }
  $ms = $Ui.Clock.Elapsed.TotalMilliseconds
  if ($ms - $Ui.Last -lt 30) { return }
  $Ui.Last = $ms
  $e = $Ui.Esc
  $out = New-Object Text.StringBuilder
  if ($Ui.Logo) {
    [void]$out.Append((Get-LogoText $Ui $ms))
    if ($ms -ge 1500) { $Ui.Logo = $false }
  }
  if ($Ui.Step) {
    [void]$out.Append("`r  ")
    $cells = 24
    for ($i = 0; $i -lt $cells; $i++) {
      if ($Ui.Part -ge 0) {
        $on = $i -lt [int]($Ui.Part * $cells)
        $glow = 0.5 + 0.5 * [Math]::Sin($ms / 160 - $i * 0.45)
      } else {
        # No amount known: a comet runs through the bar.
        $behind = ($ms / 40) % ($cells + 9) - $i
        $on = $behind -ge 0 -and $behind -lt 9
        $glow = 1 - $behind / 9
      }
      $color = if ($on) { Get-MixedColor $glow (38, 100, 190) (90, 205, 255) } else { '62;74;94' }
      [void]$out.Append("$e[48;2;${color}m ")
    }
    $text = "$($Ui.Step)  $($Ui.Detail)"
    $room = $Ui.Width - 32
    if ($text.Length -gt $room) { $text = $text.Substring(0, $room) }
    [void]$out.Append("$e[0m  $text$e[K")
  }
  $Host.UI.Write($out.ToString())
}

# The step in progress becomes a line with a check mark.
function Complete-Step($Ui) {
  if (-not $Ui.On -or -not $Ui.Step) { return }
  $e = $Ui.Esc
  if ($Ui.Logo -and $Ui.Up + 2 -ge $Ui.Height) {
    # Its top leaves the window: complete it now.
    $Host.UI.Write((Get-LogoText $Ui 1500))
    $Ui.Logo = $false
  }
  $Host.UI.Write("`r  $e[92m$($Ui.Mark)$e[0m $($Ui.Step)  $e[90m$($Ui.Detail)$e[0m$e[K`r`n")
  $Ui.Up++
  $Ui.Step = ''
}

# Start a step. Without the animation: print the line $Plain instead.
function Set-Step($Ui, [string]$Step, [string]$Plain, [string]$Color = 'Cyan') {
  if (-not $Ui.On) {
    if ($Plain) { Write-Host "[RENotepad] $Plain" -ForegroundColor $Color }
    return
  }
  if ($Ui.Step -eq $Step) { return }
  Complete-Step $Ui
  $Ui.Step = $Step
  $Ui.Detail = ''
  $Ui.Part = -1.0
  $Ui.Last = -1000.0
  Update-Progress $Ui
}

# The end: complete the logo and the last step, or show $Failure in red.
function Stop-Progress($Ui, [string]$Failure) {
  if (-not $Ui.On -or $Ui.Ended) { return }
  $e = $Ui.Esc
  if ($Ui.Logo) {
    $Host.UI.Write((Get-LogoText $Ui 1500))
    $Ui.Logo = $false
  }
  if ($Failure) {
    $what = if ($Ui.Step) { "$($Ui.Step): " } else { '' }
    $Host.UI.Write("`r$e[K  $e[91mx $what$Failure$e[0m`r`n")
  } else {
    Complete-Step $Ui
  }
  $Ui.Step = ''
  $Host.UI.Write("$e[?25h")
  $Ui.Ended = $true
}

# For a finally block, also after Ctrl+C: no half bar, and the cursor is back.
function Restore-Console($Ui) {
  if (-not $Ui.On -or $Ui.Ended) { return }
  $Ui.Ended = $true
  [Console]::Write("`r$($Ui.Esc)[K$($Ui.Esc)[0m$($Ui.Esc)[?25h")
  try { [Console]::CursorVisible = $true } catch {}
}

function Set-Amount($Ui, [double]$Done, [double]$Total) {
  if ($Total -gt 0) {
    $Ui.Part = $Done / $Total
    $Ui.Detail = '{0:N1} of {1:N1} MB, {2:N0}%' -f ($Done / 1MB), ($Total / 1MB), (100 * $Done / $Total)
  } else {
    $Ui.Detail = '{0:N1} MB' -f ($Done / 1MB)
  }
}

# Wait for a .NET task and draw. The work runs beside this loop, so a frame
# never delays it. $File: a stream that the task fills, for the amount.
function Wait-Work($Ui, $Task, $Request, $File, [double]$Total) {
  $quiet = [Diagnostics.Stopwatch]::StartNew()
  $done = 0
  while (-not $Task.IsCompleted) {
    if ($File -and $File.Position -ne $done) {
      $done = $File.Position
      $quiet.Restart()
      Set-Amount $Ui $done $Total
    }
    if ($quiet.Elapsed.TotalSeconds -gt 100) {
      $Request.Abort()
      throw 'The server did not answer for 100 seconds.'
    }
    Update-Progress $Ui
    try { [void]$Task.Wait(20) } catch {} # a failed task: below
  }
  if ($Task.IsFaulted) { throw $Task.Exception.InnerException }
  if ($Task.IsCanceled) { throw 'The connection was cancelled.' }
}

function Save-Download($Ui, [string]$Url, [string]$Path, [switch]$ShowAmount) {
  $request = [Net.WebRequest]::Create($Url)
  $request.UserAgent = 'RENotepad-Installer/1.0'
  $response = $null
  $file = $null
  try {
    $task = $request.GetResponseAsync()
    Wait-Work $Ui $task $request
    $response = $task.Result
    $file = [IO.File]::Create($Path)
    $copy = $response.GetResponseStream().CopyToAsync($file, 81920)
    if ($ShowAmount) {
      Wait-Work $Ui $copy $request $file $response.ContentLength
      $Ui.Detail = '{0:N1} MB' -f ($file.Position / 1MB)
    } else {
      Wait-Work $Ui $copy $request
    }
  } finally {
    if ($file) { $file.Dispose() }
    if ($response) { $response.Dispose() }
  }
}

# Run a setup exe and draw until it ends. Returns its exit code.
function Invoke-Setup($Ui, [hashtable]$Start) {
  $process = Start-Process @Start -PassThru
  $null = $process.Handle # without it, ExitCode stays empty in 5.1
  try {
    while (-not $process.WaitForExit(20)) { Update-Progress $Ui }
  } finally {
    # After Ctrl+C Setup runs on: let it finish, and then its temp folder can go.
    if (-not $process.HasExited) { [void]$process.WaitForExit(15000) }
  }
  return $process.ExitCode
}
#endregion progress display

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

function Resolve-TargetTag($Ui, [string]$RequestedVersion) {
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
    $task = $req.GetResponseAsync()
    Wait-Work $Ui $task $req
    $resp = $task.Result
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
  # As the registry has it: a %USERPROFILE% in it stays, and so does the type of the value.
  $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
  $userPath = $key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
  $kind = if ($key.GetValueNames() -contains 'Path') { $key.GetValueKind('Path') } else { 'ExpandString' }
  $parts = @()
  if ($userPath) {
    $parts = $userPath -split ';' | Where-Object { $_.Trim() -ne '' }
  }
  $normTarget = $Dir.TrimEnd('\')
  foreach ($p in $parts) {
    if ([Environment]::ExpandEnvironmentVariables($p).TrimEnd('\') -ieq $normTarget) { return $false }
  }
  $key.SetValue('Path', ((@($parts) + $normTarget) -join ';'), $kind)
  $key.Close()
  # This removes a variable that does not exist: Windows tells the open programs to read the variables again.
  [Environment]::SetEnvironmentVariable('RENOTEPAD_PATH_CHANGED', $null, 'User')
  if (($env:Path -split ';') -notcontains $normTarget) {
    $env:Path = "$env:Path;$normTarget"
  }
  return $true
}

$ui = New-Progress
$tmpDir = $null
try {
  # A full path: PATH gets it, and .NET has another current folder than PowerShell.
  if ($InstallDir) { $InstallDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($InstallDir) }
  $arch = Get-HostArch
  Set-Step $ui 'Checking for the latest version' "Checking latest release for Windows ($arch)..."
  $existing = Find-ExistingInstall $InstallDir
  $tag = Resolve-TargetTag $ui $Version
  $targetVer = Parse-SemVer $tag
  if (-not $targetVer) {
    throw "Could not parse release version from tag '$tag'."
  }
  $targetStr = $targetVer.ToString()
  $ui.Version = $targetStr
  $ui.Logo = $true # draw the line with the version

  if ($existing -and $existing.Version -and -not $Force) {
    if ($existing.Version -ge $targetVer) {
      $ui.Version = "$($existing.Version)"
      Stop-Progress $ui
      Write-Ok "RE:Notepad v$($existing.Version) is already up to date ($($existing.Exe))."
      return
    }
    $ui.Detail = "v$($existing.Version) -> v$targetStr"
    $plain = "Updating RE:Notepad v$($existing.Version) -> v$targetStr ($arch)..."
  } elseif ($existing) {
    $ui.Detail = "v$targetStr"
    $plain = "Reinstalling RE:Notepad v$targetStr ($arch)..."
  } else {
    $ui.Detail = "v$targetStr"
    $plain = "Installing RE:Notepad v$targetStr ($arch)..."
  }
  if (-not $ui.On) { Write-Info $plain }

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

  $assetPath = Join-Path $tmpDir $assetName
  Set-Step $ui 'Downloading' "Downloading $assetName..."
  Save-Download $ui $assetUrl $assetPath -ShowAmount

  # No checksum, no install: a file that nobody can check does not run.
  Set-Step $ui 'Verifying'
  $sumsPath = Join-Path $tmpDir 'SHA256SUMS.txt'
  try {
    Save-Download $ui $sumsUrl $sumsPath
  } catch {
    throw "Could not download SHA256SUMS.txt, so $assetName cannot be verified. Nothing was installed. ($($_.Exception.Message))"
  }
  $expectedHash = Get-ExpectedHash $sumsPath $assetName
  if (-not $expectedHash) {
    throw "SHA256SUMS.txt has no checksum for $assetName, so it cannot be verified. Nothing was installed."
  }
  $actualHash = (Get-FileHash -Path $assetPath -Algorithm SHA256).Hash.ToUpperInvariant()
  if ($actualHash -ne $expectedHash) {
    throw "SHA-256 mismatch for $assetName (expected $expectedHash, got $actualHash)."
  }
  $ui.Detail = 'SHA-256'
  if (-not $ui.On) { Write-Info "SHA-256 verified." }

  $targetDir = if ($InstallDir) { $InstallDir } elseif ($existing) { $existing.Dir } else { $DefaultDir }

  $open = Get-Process -Name 'RENotepad' -ErrorAction SilentlyContinue | Where-Object {
    try { $_.Path -ieq (Join-Path $targetDir 'RENotepad.exe') } catch { $false }
  }

  if ($usePortable) {
    $dstExe = Join-Path $targetDir 'RENotepad.exe'
    Set-Step $ui 'Installing'
    $extractDir = Join-Path $tmpDir 'extract'
    Expand-Archive -Path $assetPath -DestinationPath $extractDir -Force
    $srcExe = Get-ChildItem -Path $extractDir -Filter 'RENotepad.exe' -Recurse | Select-Object -First 1
    if (-not $srcExe) { throw "RENotepad.exe not found inside $assetName." }

    # An open RE:Notepad can hold text that is in no file, so it stays open. A
    # running exe takes no new content, but it takes a new name.
    New-Item -ItemType Directory -Path $targetDir -Force | Out-Null
    Get-ChildItem -LiteralPath $targetDir -Filter 'RENotepad.exe.old-*' | Remove-Item -Force -ErrorAction SilentlyContinue
    $newExe = "$dstExe.new"
    $oldExe = "$dstExe.old-" + [Guid]::NewGuid().ToString('N').Substring(0, 8)
    try {
      Copy-Item -LiteralPath $srcExe.FullName -Destination $newExe -Force
      if (Test-Path -LiteralPath $dstExe) { Move-Item -LiteralPath $dstExe -Destination $oldExe }
      Move-Item -LiteralPath $newExe -Destination $dstExe
    } finally {
      # Also after an error or Ctrl+C between the two moves: one exe is there.
      if ((Test-Path -LiteralPath $oldExe) -and -not (Test-Path -LiteralPath $dstExe)) { Move-Item -LiteralPath $oldExe -Destination $dstExe }
      Remove-Item -LiteralPath $oldExe, $newExe -Force -ErrorAction SilentlyContinue
    }
    $licenseFile = Get-ChildItem -Path $extractDir -Filter 'LICENSE*' -Recurse | Select-Object -First 1
    if ($licenseFile) {
      Copy-Item -Path $licenseFile.FullName -Destination (Join-Path $targetDir $licenseFile.Name) -Force
    }
  } else {
    Set-Step $ui 'Installing' 'Running silent installer...'
    $innoArgs = @(
      '/VERYSILENT',
      '/SUPPRESSMSGBOXES',
      '/NORESTART',
      '/SP-',
      '/CLOSEAPPLICATIONS',
      '/RESTARTAPPLICATIONS',
      '/CURRENTUSER'
    )
    $code = Invoke-Setup $ui @{ FilePath = $assetPath; ArgumentList = $innoArgs }
    if ($code -ne 0) {
      throw "Installer exited with code $code."
    }
  }

  $installed = Find-ExistingInstall $InstallDir
  $finalDir = if ($installed) { $installed.Dir } else { $targetDir }
  $finalExe = Join-Path $finalDir 'RENotepad.exe'

  if (-not $NoPath) {
    Set-Step $ui 'Checking PATH'
    if (Add-ToUserPath $finalDir) {
      $ui.Detail = "added $finalDir"
      if (-not $ui.On) { Write-Info "Added $finalDir to user PATH." }
    }
  }

  $finalVer = if ($installed -and $installed.Version) { $installed.Version.ToString() } else { $targetStr }
  Stop-Progress $ui
  if ($ui.On) {
    Write-Host ''
    Write-Host "  RE:Notepad v$finalVer is ready." -ForegroundColor Green
    Write-Host "  Place: $finalExe"
    if ($NoPath -and $usePortable) {
      Write-Host '  Start: open that file.'
    } else {
      Write-Host '  Start: press Win+R, type RENotepad and press Enter. It also works in a new terminal.'
    }
  } else {
    Write-Ok "RE:Notepad v$finalVer is ready at $finalExe"
    Write-Host "Run 'RENotepad' from a terminal or Win+R to launch."
  }
  if ($open) { Write-Warn 'RE:Notepad is still open in the old version. Close it and start it again.' }
} catch {
  Stop-Progress $ui $_.Exception.Message
  throw
} finally {
  Restore-Console $ui
  if ($tmpDir) { Remove-Item -Path $tmpDir -Recurse -Force -ErrorAction SilentlyContinue }
  $ErrorActionPreference, $ProgressPreference = $shellPreferences
}
