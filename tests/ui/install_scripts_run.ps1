# One run of an install script for install_scripts.ps1, in Windows PowerShell 5.1
# or PowerShell 7. HKEY_CURRENT_USER of this process points to a test key, so the
# script's own lines for the registry and the user PATH run as they are and reach
# only that key. Nothing starts when an isolation is missing.
param([string]$Case)
$RunCase = Get-Content -LiteralPath $Case -Raw -Encoding UTF8 | ConvertFrom-Json
Remove-Variable Case
foreach ($name in 'RENOTEPAD_KEY', 'RENOTEPAD_SETUP_ROOT', 'RENOTEPAD_SETUP_LINKS', 'RENOTEPAD_ASSOC_ROOT', 'RENOTEPAD_PINS_FROM', 'TEMP', 'LOCALAPPDATA') {
  if ([Environment]::GetEnvironmentVariable($name) -notlike '*RENotepad.Test*') { Write-Host "NOT ISOLATED: $name"; exit 97 }
}
Add-Type -Namespace Iso -Name Reg -MemberDefinition '[DllImport("advapi32.dll")] public static extern int RegOverridePredefKey(IntPtr k, IntPtr n);'
$hive = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($RunCase.Hive, $true)
$hkcu = New-Object IntPtr -2147483647 # HKEY_CURRENT_USER
if (-not $hive -or [Iso.Reg]::RegOverridePredefKey($hkcu, $hive.Handle.DangerousGetHandle())) { Write-Host 'NOT ISOLATED: registry'; exit 97 }
if ([Environment]::GetEnvironmentVariable('RENOTEPAD_TEST_CANARY', 'User') -ne $RunCase.Hive) { Write-Host 'NOT ISOLATED: user environment'; exit 97 }
if ((Get-ItemProperty 'HKCU:\Environment').RENOTEPAD_TEST_CANARY -ne $RunCase.Hive) { Write-Host 'NOT ISOLATED: HKCU:'; exit 97 }
if ($RunCase.Width) {
  [Console]::SetWindowSize(1, 1); [Console]::SetBufferSize($RunCase.Width, 300); [Console]::SetWindowSize($RunCase.Width, $RunCase.Height)
}
$RunOut = [ordered]@{ Ok = $true; Error = ''; ErrorAction = ''; Progress = ''; EnvPath = '' }
[IO.File]::WriteAllText("$($RunCase.Result).pid", "$PID")
$global:ErrorActionPreference = 'Continue'
try {
  if ($RunCase.Iex) {
    Invoke-RestMethod $RunCase.Iex | Invoke-Expression
  } else {
    $RunArgs = @{}
    foreach ($RunArg in $RunCase.Args.PSObject.Properties) { $RunArgs[$RunArg.Name] = $RunArg.Value }
    if ($RunCase.Redirect) { & $RunCase.Script @RunArgs *> $RunCase.Redirect } else { & $RunCase.Script @RunArgs }
  }
  if ($RunCase.ExitCode -and $LASTEXITCODE) { $RunOut.Ok = $false; $RunOut.Error = "exit code $LASTEXITCODE" }
} catch { $RunOut.Ok = $false; $RunOut.Error = $_.Exception.Message }
$RunOut.ErrorAction = "$ErrorActionPreference"; $RunOut.Progress = "$ProgressPreference"; $RunOut.EnvPath = $env:Path
[IO.File]::WriteAllText($RunCase.Result, ($RunOut | ConvertTo-Json), (New-Object Text.UTF8Encoding $true))
if (-not $RunOut.Ok -and $RunCase.Throw) { exit 1 }
