# Line numbers gutter and quick toggle button, end to end.
# - On by default: gutter visible with positive width, editor shifted right.
# - Clicking the menu-bar quick toggle turns it off: gutter hides.
# - Persists across restart via fLineNumbers = 0.
# - View > Line numbers (IDM_LINE_NUMBERS = 62) turns it back on.
# Usage: pwsh tests/ui/line_numbers.ps1 [-Exe ...]
param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe')
)
. "$PSScriptRoot\lib.ps1"
Add-Type -Name DpiLN -Namespace Z -MemberDefinition '[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);'
$script:failed = $false

function Find-Gutter($main) {
  $script:g = [IntPtr]::Zero
  [Q]::EnumChildWindows($main, { param($h, $l)
    $c = New-Object Text.StringBuilder 64
    [Q]::GetClassNameW($h, $c, 64) | Out-Null
    if ($c.ToString() -eq 'RENotepadGutter') { $script:g = $h; return $false }
    $true
  }, [IntPtr]::Zero) | Out-Null
  $script:g
}

function Is-ChildVisible($h) {
  if ($h -eq [IntPtr]::Zero) { return $false }
  (([Q]::GetWindowLongPtrW($h, -16).ToInt64()) -band 0x10000000) -ne 0
}

function Rel-Rect($main, $child) {
  $mr = New-Object int[] 4; $cr = New-Object int[] 4
  [Q]::GetWindowRect($main, $mr) | Out-Null
  [Q]::GetWindowRect($child, $cr) | Out-Null
  @(($cr[0] - $mr[0]), ($cr[1] - $mr[1]), ($cr[2] - $cr[0]), ($cr[3] - $cr[1]))
}

function Launch() {
  $p = Start-Process $Exe -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
  Show-Ghost $main
  Start-Sleep -Milliseconds 300
  $p, $main
}

try {
  $p, $main = Launch
  $gutter = Find-Gutter $main
  $edit = [Q]::VisibleEdit($main)
  Check 'gutter exists' ($gutter -ne [IntPtr]::Zero) $true
  Check 'on by default' (Is-ChildVisible $gutter) $true
  $gr = Rel-Rect $main $gutter
  $er = Rel-Rect $main $edit
  Check 'gutter has positive width' ($gr[2] -gt 20) $true
  Check 'editor shifted right of gutter' ($er[0] -ge ($gr[0] + $gr[2])) $true

  # Click the menu-bar quick toggle button (left of SplitView and the settings gear).
  $cr = New-Object int[] 4
  [Q]::GetClientRect($main, $cr) | Out-Null
  $scale = [Z.DpiLN]::GetDpiForWindow($main) / 96.0
  $bx = [int]($cr[2] - 108 * $scale)
  $by = [int](58 * $scale)
  $lp = [IntPtr](($by -shl 16) -bor ($bx -band 0xFFFF))
  [Q]::PostMessageW($main, 0x201, [IntPtr]1, $lp) | Out-Null # WM_LBUTTONDOWN
  Start-Sleep -Milliseconds 100
  [Q]::PostMessageW($main, 0x202, [IntPtr]0, $lp) | Out-Null # WM_LBUTTONUP
  Start-Sleep -Milliseconds 300

  Check 'quick toggle hides gutter' (Is-ChildVisible $gutter) $false

  # Close cleanly so settings save, then relaunch to confirm persistence.
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $p.WaitForExit(5000) | Out-Null
  $saved = (Get-ItemProperty $TestKey -ErrorAction SilentlyContinue).fLineNumbers
  Check 'fLineNumbers saved to registry' $saved 0

  $p, $main = Launch
  $gutter = Find-Gutter $main
  Check 'persists across restart' (Is-ChildVisible $gutter) $false

  # View > Line numbers command turns it back on.
  Cmd $main 62
  Check 'menu command shows gutter' (Is-ChildVisible $gutter) $true
} finally {
  if ($p) { Get-Process -Id $p.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
