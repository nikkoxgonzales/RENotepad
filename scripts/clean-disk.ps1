# Disk use of this project: the build folders and dist of each worktree, and what
# the tests and cargo-mutants left in %TEMP%. It only lists. -Apply removes what it
# lists as "remove".
#
# It keeps, with the reason in the list: a folder with a file that git tracks or
# does not ignore, a build folder that cargo uses, a folder with a running program
# in it, a leftover newer than -MinAgeHours, one of a live process, and each
# renotepad* name that the tests do not make. Drafts of the app
# (%LOCALAPPDATA%\RENotepad, renotepad_session_p*) and its updater files
# (renotepad-update-*, renotepad-install-*) have such names. Of cargo-mutants it takes
# only the copies of this project: named after one of its worktrees, with its Cargo.toml.
#
# Usage: pwsh scripts/clean-disk.ps1 [-Apply] [-MinAgeHours 2] [-SkipBuild] [-SkipTemp]
param([switch]$Apply, [double]$MinAgeHours = 2, [switch]$SkipBuild, [switch]$SkipTemp, [string]$TempDir = [IO.Path]::GetTempPath())
$ErrorActionPreference = 'Stop'

# The names that cargo test, tests/ui, tests/perf and scripts/ make in %TEMP%.
$unit = 'test|session_test|pdf_edit|pdf_view|explorer|imgedit|exif|ec|files|perf_files|same-file|flush|drafts|jl-unit|qo|ini|test_sheets'
$ui = 'ui|perf|probe|readme-shots|install-scripts|setup|arrows|autocomplete|bingate|bookmarks|bm|cmdsearch|drag-panes|editing|ecws|enc-switch|filter|folderpane|gate|gateqa|helix-mode|img|json|languages|layers|org|outline|pdfribbon|pins|preview|recent|reopen-tab|repaint|save-guard|scroll-pacing|scroll-pixels|smoke|smooth|smooth-scroll|split-view|split-viewers|status|syntax|tab-menu|tabwidth|toolbar|ux|v18|viewer|vim|vim-mode|wordkeys'
$known = "^(renotepad[-_]($unit|$ui)([-_.].*)?|renotepad\.test\.scripts\..+)$"

$trees = @(git -C $PSScriptRoot worktree list --porcelain | Where-Object { $_ -like 'worktree *' } | ForEach-Object { [IO.Path]::GetFullPath($_.Substring(9)) })
if ($LASTEXITCODE) { throw 'git worktree list failed' }
# cargo-mutants-<folder>-<random letters and digits>.tmp
$mutants = "^cargo-mutants-($(($trees | ForEach-Object { [regex]::Escape((Split-Path $_ -Leaf)) }) -join '|'))-[a-z0-9]+(\.tmp)?$"

$running = @(Get-CimInstance Win32_Process | Where-Object ProcessId -ne $PID | Select-Object ProcessId, ExecutablePath, CommandLine)
$rows = [Collections.Generic.List[object]]::new()

function Files($path) {
  # Skips links, so a junction never counts or protects files outside.
  Get-ChildItem -LiteralPath $path -Recurse -File -Force -ErrorAction SilentlyContinue
}

function User-Of($path) {
  foreach ($p in $running) {
    foreach ($text in $p.ExecutablePath, $p.CommandLine) {
      if ($text -and ($text.IndexOf("$path\", [StringComparison]::OrdinalIgnoreCase) -ge 0 -or $text.TrimEnd('"', ' ').EndsWith($path, [StringComparison]::OrdinalIgnoreCase))) { return "process $($p.ProcessId) uses it" }
    }
  }
}

function Add-Row($kind, $item, $keep) {
  $files = if ($item.PSIsContainer) { Files $item.FullName } else { $item }
  $mb = [math]::Round(($files | Measure-Object Length -Sum).Sum / 1MB, 1)
  $rows.Add([pscustomobject]@{ Kind = $kind; MB = $mb; Action = $(if ($keep) { "keep: $keep" } else { 'remove' }); Path = $item.FullName })
}

function Is-Link($item) { [bool]($item.Attributes -band [IO.FileAttributes]::ReparsePoint) }

# Cargo holds an open handle on .cargo-lock (or .cargo-build-lock) for the whole build.
function Cargo-Uses($target) {
  foreach ($lock in Get-ChildItem -LiteralPath $target -Recurse -Depth 3 -Force -File -Filter '.cargo*lock' -ErrorAction SilentlyContinue) {
    try { [IO.File]::Open($lock.FullName, 'Open', 'ReadWrite', 'None').Close() } catch { return 'cargo builds in it now' }
  }
}

function Why-Keep-Build($tree, $dir) {
  if (Is-Link $dir) { return 'a link' }
  $tracked = git -C $tree ls-files -- $dir.Name
  if ($LASTEXITCODE -or $tracked) { return 'git tracks a file in it' }
  $new = git -C $tree ls-files --others --exclude-standard -- $dir.Name
  if ($LASTEXITCODE -or $new) { return 'git does not ignore a file in it' }
  $use = User-Of $dir.FullName
  if ($use) { return $use }
  Cargo-Uses $dir.FullName
}

function Why-Keep-Temp($item) {
  if (Is-Link $item) { return 'a link' }
  if ($item.Name -match $mutants) {
    $toml = Join-Path $item.FullName 'Cargo.toml'
    if (-not (Test-Path -LiteralPath $toml) -or -not (Select-String -LiteralPath $toml -Pattern '^name = "renotepad"$' -Quiet)) { return 'not a copy of this project' }
    $use = Cargo-Uses $item.FullName
    if ($use) { return $use }
  } elseif ($item.Name -notmatch $known) { return 'not a name of the tests' }
  $use = User-Of $item.FullName
  if ($use) { return $use }
  foreach ($n in [regex]::Matches($item.Name, '(?<![0-9a-f])\d{3,}(?![0-9a-f])')) {
    if ($running.ProcessId -contains [uint64]$n.Value) { return "process $($n.Value) lives" }
  }
  $last = $item.LastWriteTime
  if ($item.PSIsContainer) { foreach ($f in Files $item.FullName) { if ($f.LastWriteTime -gt $last) { $last = $f.LastWriteTime } } }
  if ($last -gt (Get-Date).AddHours(-$MinAgeHours)) { return "newer than $MinAgeHours h" }
}

if (-not $SkipBuild) {
  foreach ($tree in $trees | Where-Object { Test-Path -LiteralPath $_ }) {
    foreach ($dir in Get-ChildItem -LiteralPath $tree -Directory -Force | Where-Object Name -match '^(target([-_.].*)?|dist)$') {
      Add-Row 'build' $dir (Why-Keep-Build $tree $dir)
    }
  }
}
if (-not $SkipTemp) {
  foreach ($item in Get-ChildItem -LiteralPath $TempDir -Force | Where-Object { $_.Name -match '^\.?renotepad' -or $_.Name -match $mutants }) { Add-Row 'temp' $item (Why-Keep-Temp $item) }
}

$rows | Sort-Object Kind, @{ Expression = 'MB'; Descending = $true } | Format-Table Kind, MB, Action, Path -AutoSize | Out-String -Width 220 | Write-Host
$out = @($rows | Where-Object Action -eq 'remove')
$mb = [math]::Round(($out | Measure-Object MB -Sum).Sum, 1)
if (-not $Apply) { Write-Host "$($out.Count) of $($rows.Count) can go, $mb MB. Run again with -Apply to remove them."; exit 0 }

$removed = $kept = $failed = 0
$freed = 0.0
foreach ($row in $out) {
  # The state can change while the list runs: ask again just before the removal.
  $item = Get-Item -LiteralPath $row.Path -Force -ErrorAction SilentlyContinue
  if (-not $item) { $kept++; Write-Host "gone already $($row.Path)"; continue }
  $why = if ($row.Kind -eq 'build') { Why-Keep-Build (Split-Path $row.Path) $item } else { Why-Keep-Temp $item }
  if ($why) { $kept++; Write-Host "kept $($row.Path): $why"; continue }
  try { Remove-Item -LiteralPath $row.Path -Recurse -Force; $removed++; $freed += $row.MB } catch { $failed++; Write-Host "FAILED $($row.Path): $($_.Exception.Message)" }
}
Write-Host "Removed $removed of $($out.Count), $([math]::Round($freed, 1)) MB. $kept kept or gone already, $failed failed."
exit [int]($failed -gt 0)
