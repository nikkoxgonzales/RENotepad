# Runs a UI script on a window station of its own, which has its own clipboard: the
# clipboard and the screen of the user stay as they are. Windows gives a logon one such
# station, so the scripts wait for each other. Nothing draws there: a script that
# looks at pixels or at an open menu belongs on a desktop (hidden.ps1).
# The script sees RENOTEPAD_STATION and has a test key of its own.
# Usage: pwsh tests/ui/station.ps1 tests\ui\copy_code.ps1 -Exe target\release\RENotepad.exe
param([Parameter(Mandatory)][string]$Script, [Parameter(ValueFromRemainingArguments)][string[]]$Rest)
Add-Type -Path "$PSScriptRoot\gate.cs"
$log = [IO.Path]::GetTempFileName(); $q = [string][char]34
$words = @("& '$((Resolve-Path $Script).Path)'") + @($Rest | Where-Object { $_ } | ForEach-Object { if ($_ -match '^-\w+$') { $_ } else { "'$($_.Replace("'", "''"))'" } })
$line = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; `$PSStyle.OutputRendering = 'PlainText'; $($words -join ' ') *> '$log'; exit `$LASTEXITCODE"
$e = [Environment]::GetEnvironmentVariables(); $e.RENOTEPAD_STATION = '1'; $e.RENOTEPAD_HIDDEN = '1'
$e.RENOTEPAD_TEST_KEY = if ($env:RENOTEPAD_TEST_KEY) { "$env:RENOTEPAD_TEST_KEY.Clip" } else { "Software\RENotepad.Test.Clip$PID" }
$turn = [Threading.Mutex]::new($false, 'RENotepad.Test.Station'); $child = $null; $code = 1
try {
  try { [void]$turn.WaitOne() } catch [Threading.AbandonedMutexException] { } # its owner was killed: the turn is ours
  $child = [GateJob]::new("RENotepadStation$PID", $true, "$q$((Get-Process -Id $PID).Path)$q -NoProfile -OutputFormat Text -EncodedCommand $([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($line)))", "$PWD", $e, "$log.err", $false)
  while (-not $child.Done) { Start-Sleep -Milliseconds 100 }
  $code = $child.ExitCode
} finally {
  if ($child) { $child.Dispose() }
  $turn.ReleaseMutex(); $turn.Dispose()
  Get-Content $log, "$log.err" -ErrorAction SilentlyContinue; Remove-Item $log, "$log.err" -ErrorAction SilentlyContinue
}
exit $code
