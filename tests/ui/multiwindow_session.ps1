# Multi-window session isolation regression (Wave 3 finding A4).
#
# Two --test-instance processes share one test session root. Each must write
# only into its own p{pid} subdirectory: closing Window A cleanly (or pruning
# its session) must leave Window B's unsaved buffers intact, and a fresh
# launch after both exit must restore the surviving drafts.
#
# Usage: pwsh tests/ui/multiwindow_session.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"

$script:failed = $false
$Key = $TestKey
$SessionRoot = Join-Path $env:LOCALAPPDATA "RENotepad\session_$($env:RENOTEPAD_KEY -replace '[^A-Za-z0-9_-]', '_')"
$procs = @()
function Start-Win {
  $p = Start-Process $Exe -ArgumentList '--test-instance' -WindowStyle Hidden -PassThru
  $script:procs += $p
  $h = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
  if ($h -eq [IntPtr]::Zero) { throw "window never appeared for pid $($p.Id)" }
  Start-Sleep -Milliseconds 500
  return @($p, $h)
}
function Stop-Win($p) {
  $p.WaitForExit(8000) | Out-Null
  if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
}
try {
  Remove-Item $SessionRoot -Recurse -Force -ErrorAction SilentlyContinue
  New-Item $Key -Force | Out-Null
  Set-ItemProperty $Key fAutosave 1 -Type DWord
  Set-ItemProperty $Key fDarkMode 1 -Type DWord
  $a = Start-Win; $pa = $a[0]; $ha = $a[1]
  $b = Start-Win; $pb = $b[0]; $hb = $b[1]
  $ea = [Q]::VisibleEdit($ha); $eb = [Q]::VisibleEdit($hb)
  Type-Text $ea 'window A draft keepme'
  Type-Text $eb 'window B draft keepme'
  Start-Sleep -Seconds 3
  $dirA = Join-Path $SessionRoot ('p' + $pa.Id)
  $dirB = Join-Path $SessionRoot ('p' + $pb.Id)
  Check 'A wrote its own manifest' (Test-Path (Join-Path $dirA 'session.dat')) $true
  Check 'B wrote its own manifest' (Test-Path (Join-Path $dirB 'session.dat')) $true
  $bufA = Get-Content (Join-Path $dirA 'tab_1.utf8') -Raw -ErrorAction SilentlyContinue
  $bufB = Get-Content (Join-Path $dirB 'tab_1.utf8') -Raw -ErrorAction SilentlyContinue
  Check 'A buffer holds A draft' ($bufA -like '*window A draft*') $true
  Check 'B buffer holds B draft' ($bufB -like '*window B draft*') $true
  $shotDir = Join-Path $PSScriptRoot '..\..\.claude_temp\fix-session-iso'
  New-Item $shotDir -ItemType Directory -Force | Out-Null
  Show-Ghost $ha; Show-Ghost $hb
  Snap $ha (Join-Path $shotDir 'window-a-dark.png')
  Snap $hb (Join-Path $shotDir 'window-b-dark.png')
  [Q]::PostMessageW($ha, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 800
  Check 'B buffer survives A close' ((Get-Content (Join-Path $dirB 'tab_1.utf8') -Raw -ErrorAction SilentlyContinue) -like '*window B draft*') $true
  Check 'B manifest survives A close' (Test-Path (Join-Path $dirB 'session.dat')) $true
  Check 'A process exited' $pa.HasExited $true
  [Q]::PostMessageW($hb, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 800
  Check 'B process exited' $pb.HasExited $true
  $c = Start-Win; $pc = $c[0]; $hc = $c[1]
  $ec = [Q]::VisibleEdit($hc)
  $t1 = Text $ec
  Cmd $hc 12
  $t2 = Text ([Q]::VisibleEdit($hc))
  $both = ($t1 + '|' + $t2)
  Check 'relaunch restores B draft' ($both -like '*window B draft*') $true
  Check 'relaunch restores A draft via adoption' ($both -like '*window A draft*') $true
  Show-Ghost $hc
  Snap $hc (Join-Path $shotDir 'restored-dark.png')
  [Q]::PostMessageW($hc, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 800
  Stop-Win $pc
  Set-ItemProperty $Key fDarkMode 0 -Type DWord
  $d = Start-Win; $pd = $d[0]; $hd = $d[1]
  Show-Ghost $hd
  Snap $hd (Join-Path $shotDir 'restored-light.png')
  [Q]::PostMessageW($hd, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 800
  Stop-Win $pd
} finally {
  foreach ($p in $script:procs) { if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
  Remove-Item $Key -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $SessionRoot -Recurse -Force -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
