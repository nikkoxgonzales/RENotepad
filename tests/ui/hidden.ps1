# Runs a UI script on a desktop of its own, so no window, menu or console of it
# shows on the screen or takes the focus. PrintWindow works there too.
# Usage: pwsh tests/ui/hidden.ps1 tests\ui\menus.ps1 -Exe target\release\RENotepad.exe
param([Parameter(Mandatory)][string]$Script, [Parameter(ValueFromRemainingArguments)][string[]]$Rest)
Add-Type -Path "$PSScriptRoot\install_scripts_lib.cs"
$log = [IO.Path]::GetTempFileName()
$words = @("& '$((Resolve-Path $Script).Path)'") + @($Rest | Where-Object { $_ } | ForEach-Object { if ($_ -match '^-\w+$') { $_ } else { "'$($_.Replace("'", "''"))'" } })
$line = "`$env:RENOTEPAD_HIDDEN = 1; Set-Location '$PWD'; `$PSStyle.OutputRendering = 'PlainText'; $($words -join ' ') *> '$log'; exit `$LASTEXITCODE"
$child = Get-Process -Id ([Desk]::Start("RENotepadTest$PID", "$([char]34)$((Get-Process -Id $PID).Path)$([char]34) -NoProfile -EncodedCommand $([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($line)))"))
$null = $child.Handle; $seen = 0
do {
  $done = $child.WaitForExit(500); $now = @(Get-Content $log -ErrorAction SilentlyContinue)
  if ($now.Count -gt $seen) { $now[$seen..($now.Count - 1)]; $seen = $now.Count }
} until ($done)
Remove-Item $log -ErrorAction SilentlyContinue
exit $child.ExitCode
