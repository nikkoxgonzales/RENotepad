# Large-file in-tab gate, end to end.
param(
  [string]$Exe = (Join-Path $PSScriptRoot "..\..\target\debug\RENotepad.exe")
)
. "$PSScriptRoot\lib.ps1"
$script:failed = $false
$Dir = Join-Path $env:TEMP ("renotepad-gate-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Path $Dir | Out-Null
$Big = Join-Path $Dir "huge.log"
("INFO line of log data for large file gate test`r`n" * 4000) | Set-Content -Path $Big -Encoding UTF8

function Find-Class($main, $cls) {
  $script:found = [IntPtr]::Zero
  [Q]::EnumChildWindows($main, { param($h, $l)
    $c = New-Object Text.StringBuilder 64
    [Q]::GetClassNameW($h, $c, 64) | Out-Null
    if ($c.ToString() -eq $cls) { $script:found = $h; return $false }
    $true
  }, [IntPtr]::Zero) | Out-Null
  $script:found
}

function Is-Vis($h) {
  if ($h -eq [IntPtr]::Zero) { return $false }
  (([Q]::GetWindowLongPtrW($h, -16).ToInt64()) -band 0x10000000) -ne 0
}

try {
  # Set low threshold (64 KB) via env var so test is fast and deterministic
  $env:RENOTEPAD_LARGE_FILE_BYTES = "65536"
  $p = Start-Process $Exe -ArgumentList "`"$Big`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id "RENotepad" ([NullString]::Value)
  Show-Ghost $main
  Start-Sleep -Milliseconds 350
  $gate = Find-Class $main "RENotepadGate"
  Check "large file shows RENotepadGate" (Is-Vis $gate) $true
  # Trigger Open file via WM_GATE_OPEN (WM_APP + 8 = 0x8008)
  [Q]::PostMessageW($main, 0x8008, $gate, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 350
  $gateAfter = Find-Class $main "RENotepadGate"
  $edit = [Q]::VisibleEdit($main)
  Check "Open file dismisses gate" ($gateAfter -eq [IntPtr]::Zero) $true
  Check "Open file loads content into edit" ((Text $edit).StartsWith("INFO line")) $true
} finally {
  Remove-Item Env:RENOTEPAD_LARGE_FILE_BYTES -ErrorAction SilentlyContinue
  if ($p) { Get-Process -Id $p.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }