# The UI gate: runs the scripts of tests/ui side by side.
# Exit code 0: all checks pass. 1: a check fails, a script is missing or ends early, or
# gives fewer checks than tests/ui/gate.csv says. 2: the display is off. Then nothing runs,
# because the checks of time and of repaint fail or prove nothing. Or it went off during the
# run: all checks pass, but run the timing checks again with the display on.
# Usage: pwsh scripts/ui-gate.ps1 -Exe target\release\RENotepad.exe
#   -Lanes n      how many scripts run at the same time
#   -Only names   a part of the scripts, for example -Only smoke,viewer_*
#   -Shard i/n    part i of n of the scripts, for n computers
#   -Old dir      the release files of v0.28.0 for install_scripts, else it downloads them
#   -LogDir dir   keeps the log of each script and results.csv there
# Each script has a hidden desktop, a test key (so also a session folder) and a temp folder
# of its own. The column run of gate.csv: "alone" measures time, or compares
# text pixels that Windows itself draws wrong under load. It runs at the end, with nothing
# beside it. The column parts: the script takes -Shard k/n and runs in n parts side by side. A script that uses the clipboard goes to station.ps1 by itself.
# A new script in tests/ui needs a line in gate.csv.
param(
  [Parameter(Mandatory)][string]$Exe, [int]$Lanes = [Math]::Max(2, [Math]::Min(12, [Environment]::ProcessorCount - 4)),
  [string[]]$Only = '*', [string]$Shard = '1/1', [string]$Old, [string]$LogDir
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot; $ui = Join-Path $repo 'tests\ui'
Add-Type -Path (Join-Path $ui 'gate.cs')
$Exe = (Resolve-Path $Exe).Path; if ($Old) { $Old = (Resolve-Path $Old).Path }
if ($LogDir) { $LogDir = (New-Item -ItemType Directory -Force $LogDir).FullName }
# With the display off Windows shows about 4 frames a second. The refresh rate can read 0 or
# 1 (the default rate, a remote session): take at least 60.
function Test-Display($rate) { $rate -ge [Math]::Max(60, [GateJob]::RefreshRate()) / 3 }
[GateJob]::Awake($true) # the display does not go off in the middle of a run
$rate = [GateJob]::FrameRate()
if (-not (Test-Display $rate)) {
  [GateJob]::Awake($false)
  "GATE NOT RUN, THE DISPLAY IS OFF: the desktop shows $([Math]::Round($rate, 1)) frames a second, the display is set to $([GateJob]::RefreshRate()) Hz. Wake the display and run the gate again."; exit 2
}
$all = @(Import-Csv (Join-Path $ui 'gate.csv')); $bad = @()

# Every script of the folder has its line, and every line its script.
$helpers = 'app_lib', 'clean_windows', 'hidden', 'install_scripts_run', 'jumplist', 'lib', 'save_guard_shot', 'shot', 'station', 'viewer_lib'
$here = @(Get-ChildItem $ui -Filter *.ps1 | ForEach-Object BaseName | Where-Object { $_ -notin $helpers })
$bad += $here | Where-Object { $_ -notin $all.script } | ForEach-Object { "tests/ui/$_.ps1 has no line in tests/ui/gate.csv" }
$bad += $all.script | Where-Object { $_ -notin $here } | ForEach-Object { "tests/ui/$_.ps1 is missing" }
$names = @($Only | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
$bad += $names | Where-Object { $n = $_; -not ($all.script -like $n) } | ForEach-Object { "-Only $_ names no script" }

# The scripts of this shard: the longest first, each to the shard with the least time so far.
$at, $of = $Shard -split '/' | ForEach-Object { [int]$_ }; if ($at -lt 1 -or $at -gt $of) { throw "-Shard is i/n, not $Shard" }
$sum = [double[]]::new($of)
$rows = foreach ($r in $all | Where-Object { $s = $_.script; $s -in $here -and ($names | Where-Object { $s -like $_ }) } | Sort-Object { [int]$_.seconds } -Descending -Stable) {
  $to = [Array]::IndexOf($sum, ($sum | Measure-Object -Minimum).Minimum); $sum[$to] += [int]$r.seconds; if ($to -eq $at - 1) { $r }
}
$jobs = @(foreach ($r in $rows) { foreach ($k in 1..[int]$r.parts) { [pscustomobject]@{ Script = $r.script; Part = $k; Of = [int]$r.parts; Run = $r.run; Seconds = [int]$r.seconds / [int]$r.parts } } }) | Sort-Object Seconds -Descending -Stable

$prefix = 'Software\RENotepad.Test.Gate'; $root = [IO.Path]::GetTempPath()
$sessions = Join-Path $env:LOCALAPPDATA 'RENotepad'
# What a run left: this one, or one that was killed.
function Remove-Run($id) {
  Get-ChildItem HKCU:\Software | Where-Object PSChildName -like "RENotepad.Test.Gate$id.*" | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
  Get-ChildItem $sessions -Directory -ErrorAction SilentlyContinue | Where-Object Name -like "session_Software_RENotepad_Test_Gate$($id)_*" | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
  $dir = Join-Path $root "rngate-$id"
  for ($i = 0; $i -lt 20 -and (Test-Path $dir); $i++) { Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue; if (Test-Path $dir) { Start-Sleep -Milliseconds 250 } }
  if (Test-Path $dir) { "NOTE this folder stays: $dir" }
}
Get-ChildItem $root -Directory -Filter 'rngate-*' | ForEach-Object { $id = $_.Name.Substring(7); if (-not (Get-Process -Id $id -ErrorAction SilentlyContinue)) { Remove-Run $id } }

$work = (New-Item -ItemType Directory (Join-Path $root "rngate-$PID")).FullName
$app = Join-Path $work 'RENotepad.exe'; Copy-Item $Exe $app # a build can replace $Exe meanwhile
$pwsh = (Get-Process -Id $PID).Path; $q = [string][char]34
$clock = [Diagnostics.Stopwatch]::StartNew(); $running = [Collections.Generic.List[object]]::new(); $count = 0

function Start-Gate($j) {
  $script:count++; $dir = (New-Item -ItemType Directory (Join-Path $work $count)).FullName
  $name = "$($j.Script)$(if ($j.Of -gt 1) { "-$($j.Part)" })"
  $j | Add-Member Name $name; $j | Add-Member Log (Join-Path $work "$name.log"); $j | Add-Member Errors (Join-Path $work "$name.err"); $j | Add-Member Dir $dir
  $a = switch ($j.Script) {
    'installer' { '-Setup', $setup }
    'install_scripts' { '-Inner', '-Exe', $app, '-Old', $Old }
    default { '-Exe', $app }
  }
  if ($j.Of -gt 1) { $a += '-Shard', "$($j.Part)/$($j.Of)" }
  $words = $a | ForEach-Object { if ($_ -match '^-[A-Z]\w+$') { $_ } else { "'$($_.Replace("'", "''"))'" } }
  $line = "`$PSStyle.OutputRendering = 'PlainText'; & '$ui\$($j.Script).ps1' $words *> '$($j.Log)'; exit `$LASTEXITCODE"
  $e = [Environment]::GetEnvironmentVariables()
  foreach ($k in @($e.Keys)) { if ($k -like 'RENOTEPAD_*') { $e.Remove($k) } }
  $e.TEMP = $e.TMP = $dir; $e.RENOTEPAD_HIDDEN = '1'; $e.RENOTEPAD_TEST_KEY = "$prefix$PID.$($name -replace '\W|_', '')"
  $cmd = "$q$pwsh$q -NoProfile -OutputFormat Text -EncodedCommand $([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($line)))"
  $j | Add-Member Began $clock.Elapsed.TotalSeconds
  $j | Add-Member Process ([GateJob]::new("RENotepadGate$PID-$count", $false, $cmd, $repo, $e, $j.Errors, $j.Run -ne 'alone'))
  $running.Add($j)
}
function End-Job($j, $late) {
  $code = if ($late) { "no end after $([int]$late) s" } else { $j.Process.ExitCode }
  $j.Process.Dispose()
  $log = @(Get-Content $j.Log -ErrorAction SilentlyContinue)
  $j | Add-Member Took ($clock.Elapsed.TotalSeconds - $j.Began); $j | Add-Member Code $code
  $j | Add-Member Checks @($log -match '^PASS ').Count; $j | Add-Member Fails @($log -match '^FAIL ').Count
  $j | Add-Member Text (@($log) + @(Get-Content $j.Errors -ErrorAction SilentlyContinue))
  if ($LogDir) { $j.Text | Set-Content (Join-Path $LogDir "$($j.Name).log") }
  Remove-Item $j.Dir -Recurse -Force -ErrorAction SilentlyContinue
}
function Run-All($list, $lanes) {
  $wait = [Collections.Generic.List[object]]::new(); $list | ForEach-Object { $wait.Add($_) }
  while ($wait.Count -or $running.Count) {
    foreach ($j in @($running)) {
      $late = $clock.Elapsed.TotalSeconds - $j.Began; $limit = [Math]::Max(300, 5 * $j.Seconds)
      if ($j.Process.Done) { End-Job $j } elseif ($late -gt $limit) { End-Job $j $late } else { continue }
      [void]$running.Remove($j)
    }
    while ($wait.Count -and $running.Count -lt $lanes) {
      $next = $wait[0]; $wait.RemoveAt(0); Start-Gate $next
    }
    Start-Sleep -Milliseconds 100
  }
}
try {
  if ('installer' -in $jobs.Script) { $setup = Join-Path $work "RENotepad-$((Get-Item $app).VersionInfo.ProductVersion)-setup.exe"; Copy-Item $app $setup }
  if ('install_scripts' -in $jobs.Script -and -not $Old) {
    $Old = (New-Item -ItemType Directory (Join-Path $work 'old')).FullName
    foreach ($f in 'RENotepad-0.28.0-setup.exe', 'RENotepad-0.28.0-portable.zip', 'SHA256SUMS.txt') { Invoke-WebRequest "https://github.com/nikkoxgonzales/RENotepad/releases/download/v0.28.0/$f" -OutFile "$Old\$f" }
  }
  Run-All @($jobs | Where-Object Run -ne 'alone') $Lanes
  $rate = [Math]::Min($rate, [GateJob]::FrameRate())
  Run-All @($jobs | Where-Object Run -eq 'alone') 1
  $rate = [Math]::Min($rate, [GateJob]::FrameRate()); $refresh = [GateJob]::RefreshRate() # also when the display goes off in between
  $table = foreach ($r in $rows | Sort-Object script) {
    $mine = @($jobs | Where-Object Script -eq $r.script); $sum = @{}; foreach ($k in 'Checks', 'Fails') { $sum[$k] = [int]($mine | Measure-Object $k -Sum).Sum }
    if ($sum.Fails) { $bad += "$($r.script): $($sum.Fails) checks fail" }
    $mine | Where-Object { "$($_.Code)" -ne '0' } | ForEach-Object { $bad += "$($_.Name): exit code $($_.Code)" }
    if ($sum.Checks + $sum.Fails -lt [int]$r.checks) { $bad += "$($r.script): $($sum.Checks + $sum.Fails) checks, $($r.checks) are known" }
    [pscustomobject]@{ script = $r.script; checks = $sum.Checks; known = [int]$r.checks; fails = $sum.Fails; seconds = [int](($mine | Measure-Object Took -Maximum).Maximum); parts = $mine.Count }
  }
  foreach ($j in $jobs | Where-Object { "$($_.Code)" -ne '0' -or $_.Fails }) { "---- $($j.Name)"; $j.Text }
  foreach ($r in $table | Where-Object { $_.checks + $_.fails -lt $_.known }) { foreach ($j in $jobs | Where-Object { $_.Script -eq $r.script -and "$($_.Code)" -eq '0' -and -not $_.Fails }) { "---- $($j.Name)"; $j.Text } }
  $table | Format-Table script, checks, known, fails, seconds, parts | Out-String -Width 120
  if ($LogDir) { $table | Export-Csv (Join-Path $LogDir 'results.csv') }
  "The desktop shows $([Math]::Round($rate, 1)) frames a second, the display is set to $refresh Hz"
  $again = @($rows.script | Where-Object { $_ -in 'scroll_pacing', 'smooth_scroll', 'smooth_lists', 'scroll_pixels', 'wheel_scroll' })
  if (Test-Display $rate) { $again = @() }
  "$(@($table).Count) scripts, $(($table | Measure-Object checks -Sum).Sum) checks pass, $(($table | Measure-Object fails -Sum).Sum) fail, $([int]$clock.Elapsed.TotalSeconds) s with $Lanes lanes"
} finally {
  foreach ($j in $running) { $j.Process.Dispose() }
  [GateJob]::Awake($false)
  Remove-Run $PID
}
if ($bad) {
  ''; $bad | ForEach-Object { "GATE FAIL $_" }
  if (-not (Test-Display $rate)) { 'The display went off during the run: a check of time or repaint can fail for that alone.' }
  exit 1
}
if ($again) { "GATE NOT PROVEN, THE DISPLAY WENT OFF: all checks pass, but the timing checks prove nothing about a normal frame rate. Run them again with the display on: -Only $($again -join ',')"; exit 2 }
'GATE PASS'
exit 0
