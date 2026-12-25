# Issue #149: with Mica or Acrylic, Windows drew its own minimize, maximize and
# close buttons under ours. For each backdrop, dark and light, maximized and
# restored: the picture of the buttons is the same as when Windows cannot draw
# its own (the test takes WS_SYSMENU away). Then what must still work without
# WS_SYSMENU: the hit test for Snap Layouts, the styles for snapping, our
# buttons, and the system menu by Alt+Space, a right click on the title bar and
# the taskbar. All by messages, on a desktop of its own.
# Usage: pwsh tests/ui/caption_buttons.ps1 [-Exe target\release\RENotepad.exe] [-ShotDir dir]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$ShotDir)
if (-not $env:RENOTEPAD_HIDDEN) {
  $more = @(); if ($ShotDir) { $more = '-ShotDir', $ShotDir }
  & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe (Resolve-Path $Exe).Path @more; exit $LASTEXITCODE
}
if (-not $env:RENOTEPAD_TEST_KEY) { $env:RENOTEPAD_TEST_KEY = "Software\RENotepad.Test.Caption$PID" }
. "$PSScriptRoot\app_lib.ps1"
Add-Type -Name Cap -Namespace Z -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
[DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
[DllImport("user32.dll")] public static extern uint GetMenuState(IntPtr m, uint id, uint f);
'@
if ($ShotDir) { New-Item -ItemType Directory -Force $ShotDir | Out-Null }
$SysMenu = 0x80000
function Style { [Q]::GetWindowLongPtrW($main, -16).ToInt64() }
function Set-Style($v) { [Q]::SetWindowLongPtrW($main, -16, [IntPtr]$v) | Out-Null; [Q]::SetWindowPos($main, [IntPtr]::Zero, 0, 0, 0, 0, 0x37) | Out-Null; Start-Sleep -Milliseconds 600 } # NOSIZE|NOMOVE|NOZORDER|NOACTIVATE|FRAMECHANGED
# The pixels of the caption buttons, as text.
function Buttons($shot) {
  $png = if ($shot) { $shot } else { Join-Path $Dir 'buttons.png' }
  Snap $main $png; Crop-ToFrame $main $png
  $b = [Drawing.Bitmap]::new($png); $w = [int](150 * $scale); $h = [int](32 * $scale)
  $px = for ($y = 0; $y -lt $h; $y++) { for ($x = $b.Width - $w; $x -lt $b.Width - 2; $x++) { $b.GetPixel($x, $y).ToArgb() } }
  $b.Dispose(); $px -join ','
}
# lParam of a point on the title bar, in screen coordinates, from the right and top of the frame.
function At-Bar($right, $y) { $f = New-Object int[] 4; [Q]::DwmGetWindowAttribute($main, 9, $f, 16) | Out-Null; [IntPtr]((($f[1] + [int]($y * $scale)) -shl 16) -bor (($f[2] - [int]($right * $scale)) -band 0xFFFF)) }
function Hit($right) { [Q]::SendMessageW($main, 0x84, [IntPtr]::Zero, (At-Bar $right 16)).ToInt64() }
function Click-Bar($ht, $right) { $l = At-Bar $right 16; foreach ($m in 0xA1, 0xA2) { [Q]::PostMessageW($main, $m, [IntPtr]$ht, $l) | Out-Null }; Start-Sleep -Milliseconds 700 }
# Open the system menu, tell which items are gray, and close it.
function Sys-Menu([scriptblock]$open) {
  & $open | Out-Null
  $menu = [IntPtr]::Zero; Wait-For { ($script:pop = [Q]::Top($p.Id, '#32768', [NullString]::Value)) -ne [IntPtr]::Zero } 3
  if ($pop -eq [IntPtr]::Zero) { return 'no menu' }
  $menu = [Q]::SendMessageW($pop, 0x1E1, [IntPtr]::Zero, [IntPtr]::Zero) # MN_GETHMENU
  $gray = foreach ($i in @(@('restore', 0xF120), @('move', 0xF010), @('size', 0xF000), @('min', 0xF020), @('max', 0xF030), @('close', 0xF060))) { if ([Z.Cap]::GetMenuState($menu, $i[1], 0) -band 3) { $i[0] } }
  [Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_CANCELMODE
  Wait-For { [Q]::Top($p.Id, '#32768', [NullString]::Value) -eq [IntPtr]::Zero } 3
  "gray: $($gray -join ' ')"
}
$ways = [ordered]@{
  'Alt+Space' = { [Q]::PostMessageW($main, 0x112, [IntPtr]0xF100, [IntPtr]32) }
  'a right click on the title bar' = { $l = At-Bar 200 16; [Q]::PostMessageW($main, 0xA4, [IntPtr]2, $l); [Q]::PostMessageW($main, 0xA5, [IntPtr]2, $l) }
  'the taskbar' = { [Q]::PostMessageW($main, 0x313, [IntPtr]::Zero, (At-Bar 300 100)) }
}
$names = 'off', 'mica', 'acrylic'
try {
  foreach ($dark in 1, 0) {
    foreach ($back in 0, 1, 2) {
      Set-Setting 'fDarkMode' $dark; Set-Setting 'iBackdrop' $back
      Start-App @() 900 600
      $scale = [Z.Cap]::GetDpiForWindow($main) / 96.0
      $what = "$($names[$back]), $(('light', 'dark')[$dark])"
      foreach ($state in 'maximized', 'restored') {
        [Z.Cap]::ShowWindow($main, $(if ($state -eq 'maximized') { 3 } else { 4 })) | Out-Null; Start-Sleep -Milliseconds 800
        $was = Style
        $a = Buttons $(if ($ShotDir) { Join-Path $ShotDir "$($names[$back])-$(('light', 'dark')[$dark])-$state.png" })
        Set-Style ($was -band (-bnot [int64]$SysMenu)); $b = Buttons; Set-Style $was
        Check "$what, $($state): only our buttons show" ($a -eq $b) $true
        Check "$what, $($state): Snap Layouts finds the maximize button" "$(Hit 69) $(Hit 115) $(Hit 23)" '9 8 20'
        Check "$what, $($state): the window can snap and resize" (((Style) -band 0x50000) -eq 0x50000) $true
      }
      if ($dark -eq 1) {
        # Windows itself takes only Alt+Space as a message; the others need the real mouse.
        foreach ($w in $ways.GetEnumerator() | Where-Object { $back -or $_.Key -eq 'Alt+Space' }) { Check "$($what): $($w.Key) opens the system menu" (Sys-Menu $w.Value) 'gray: restore' }
        Check "$($what): the top edge resizes" (Hit 400 | ForEach-Object { [Q]::SendMessageW($main, 0x84, [IntPtr]::Zero, (At-Bar 400 1)).ToInt64() }) 12
        Click-Bar 9 69; Check "$($what): our button maximizes" ([Z.Cap]::IsZoomed($main)) $true
        Check "$($what): the menu of a maximized window" (Sys-Menu $ways['Alt+Space']) 'gray: move size max'
        Click-Bar 9 69; Check "$($what): and restores" ([Z.Cap]::IsZoomed($main)) $false
        Click-Bar 8 115; Check "$($what): our button minimizes" ([Z.Cap]::IsIconic($main)) $true
        [Z.Cap]::ShowWindow($main, 4) | Out-Null; Start-Sleep -Milliseconds 500
        Click-Bar 20 23; Check "$($what): our button closes" ($p.WaitForExit(5000)) $true
      } else { Stop-App }
    }
  }
  # Turning the backdrop off gives the window its style back.
  Set-Setting 'iBackdrop' 1; Start-App @() 900 600
  Cmd $main 68; Check-Soon 'backdrop off: WS_SYSMENU is back' { ((Style) -band $SysMenu) -ne 0 } $true
  Cmd $main 70; Check-Soon 'the menu item for Acrylic takes it away' { ((Style) -band $SysMenu) -eq 0 } $true
  Stop-App
} finally { Clean-Up }
if ($script:failed) { exit 1 }
