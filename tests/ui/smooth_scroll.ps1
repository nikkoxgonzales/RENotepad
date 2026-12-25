# Hidden UI test for optional smooth scrolling (Issue #43):
# (a) Settings toggle + zh-CN menu label + registry persistence
# (b) WM_MOUSEWHEEL progressive eased scroll when enabled vs instant jump when disabled
# (c) Screenshot capture & pixel validation of a scrolled long file
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"

Add-Type -Name SmoothWin -Namespace Z -MemberDefinition @'
  [DllImport("user32.dll", CharSet=CharSet.Unicode)]
  public static extern int GetMenuStringW(IntPtr hMenu, uint uIDItem, System.Text.StringBuilder lpString, int cchMax, uint flags);
  [DllImport("user32.dll")]
  public static extern uint GetMenuState(IntPtr hMenu, uint uId, uint uFlags);
'@

$script:failed = $false
$tmpFile = Join-Path $env:TEMP "renotepad_smooth_test_$([guid]::NewGuid().ToString('N').Substring(0,8)).txt"
$lines = 1..200 | ForEach-Object { "Line {0:D3}: Smooth scrolling verification text for RE:Notepad viewport repaint check." -f $_ }
Set-Content -Path $tmpFile -Value $lines -Encoding UTF8

$shotDir = Join-Path $env:TEMP 'renotepad-smooth-scroll-shots'
New-Item -ItemType Directory -Path $shotDir -Force | Out-Null
$shotOut = Join-Path $shotDir 'smooth_scroll_scrolled.png'

try {
  # (a) Verify zh-CN menu label & persistence
  New-Item -Path $TestKey -Force | Out-Null
  Set-ItemProperty -Path $TestKey -Name 'iLanguage' -Value 2 -Type DWord # zh-CN

  $p = Start-Process $Exe -ArgumentList @("`"$tmpFile`"") -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 350
  Show-Ghost $main

  # Open Settings menu (Alt+F then Left wraps to Settings gear)
  [Q]::PostMessageW($main, 0x112, [IntPtr]0xF100, [IntPtr][int][char]'f') | Out-Null
  Start-Sleep -Milliseconds 350
  [Q]::PostMessageW($main, 0x100, [IntPtr]0x25, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 400
  $pop = [Q]::Top($p.Id, '#32768', [NullString]::Value)
  $hMenu = [Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero)
  $sb = New-Object System.Text.StringBuilder 256
  [Z.SmoothWin]::GetMenuStringW($hMenu, 90, $sb, 256, 0) | Out-Null
  $zhLabel = $sb.ToString()
  $stateOff = [Z.SmoothWin]::GetMenuState($hMenu, 90, 0)
  [Q]::PostMessageW($main, 0x100, [IntPtr]0x1B, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 150

  Check 'zh-CN settings label contains 平滑滚动' ($zhLabel.Contains('平滑滚动')) $true
  Check 'Smooth scrolling defaults unchecked' (($stateOff -band 0x8) -eq 0) $true

  $edit = [Q]::VisibleEdit($main)
  $EM_GETFIRSTVISIBLELINE = 0x00CE
  $EM_LINESCROLL = 0x00B6
  $WM_MOUSEWHEEL = 0x020A
  $wheelDown = [IntPtr]([int](-120 -shl 16))

  # (b1) Disabled: instant jump on WM_MOUSEWHEEL
  [Q]::SendMessageW($edit, $EM_LINESCROLL, [IntPtr]::Zero, [IntPtr](-500)) | Out-Null
  Start-Sleep -Milliseconds 50
  for ($i = 0; $i -lt 3; $i++) {
    [Q]::SendMessageW($edit, $WM_MOUSEWHEEL, $wheelDown, [IntPtr]::Zero) | Out-Null
  }
  $instantPos = [int][Q]::SendMessageW($edit, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'Disabled smooth scroll jumps immediately (>= 6 lines)' ($instantPos -ge 6) $true

  # (b2) Enable Smooth scrolling (IDM_SMOOTH_SCROLL = 90)
  Cmd $main 90
  Start-Sleep -Milliseconds 100
  [Q]::SendMessageW($edit, $EM_LINESCROLL, [IntPtr]::Zero, [IntPtr](-500)) | Out-Null
  Start-Sleep -Milliseconds 80
  $startLine = [int][Q]::SendMessageW($edit, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'Reset to top line 0' $startLine 0

  $samples = New-Object System.Collections.Generic.List[int]; $jumped = 0
  $clock = [Diagnostics.Stopwatch]::StartNew(); Frames 4
  if ($clock.ElapsedMilliseconds -gt 200) {
    # The display is off: a frame takes longer than the glide of a notch (140 ms). So
    # notches come without a pause. Without smooth scrolling the view is at the last
    # notch at each of the 24 looks; with it, only when a frame came just now.
    for ($s = 1; $s -le 24; $s++) {
      [Q]::PostMessageW($edit, $WM_MOUSEWHEEL, $wheelDown, [IntPtr]::Zero) | Out-Null
      Start-Sleep -Milliseconds 40
      $samples.Add([int][Q]::SendMessageW($edit, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero))
      if ($samples[-1] -ge 3 * $s) { $jumped++ }
    }
    Frames 4; $samples.Add([int][Q]::SendMessageW($edit, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero))
  } else {
    # Send 5 downward notches (15 lines target) and sample progressively
    for ($i = 0; $i -lt 5; $i++) {
      [Q]::PostMessageW($edit, $WM_MOUSEWHEEL, $wheelDown, [IntPtr]::Zero) | Out-Null
    }
    for ($s = 0; $s -lt 22; $s++) {
      Start-Sleep -Milliseconds 12
      $samples.Add([int][Q]::SendMessageW($edit, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero))
    }
  }
  $finalLine = $samples[$samples.Count - 1]
  $distinct = ($samples | Select-Object -Unique).Count
  Write-Host "  smooth_samples=$($samples -join ',') distinct=$distinct jumped=$jumped final=$finalLine"
  Check 'Enabled smooth scroll reaches target (>= 12 lines)' ($finalLine -ge 12) $true
  Check 'Enabled smooth scroll produces progressive intermediate positions (>= 3 distinct)' ($distinct -ge 3 -and $jumped -lt 12) $true

  # (c) Capture screenshot of scrolled long file and validate pixels
  Snap $main $shotOut
  Crop-ToFrame $main $shotOut
  $bmp = [System.Drawing.Bitmap]::FromFile($shotOut)
  $w = $bmp.Width; $h = $bmp.Height
  $blackRows = 0
  $nonBgPixels = 0
  $bg = $bmp.GetPixel([int]($w * 0.8), [int]($h * 0.5))
  for ($y = [int]($h * 0.18); $y -lt [int]($h * 0.88); $y += 4) {
    $allBlack = $true
    for ($x = [int]($w * 0.05); $x -lt [int]($w * 0.92); $x += 8) {
      $c = $bmp.GetPixel($x, $y)
      if ($c.R -gt 4 -or $c.G -gt 4 -or $c.B -gt 4) { $allBlack = $false }
      if ([Math]::Abs($c.R - $bg.R) + [Math]::Abs($c.G - $bg.G) + [Math]::Abs($c.B - $bg.B) -gt 24) {
        $nonBgPixels++
      }
    }
    if ($allBlack) { $blackRows++ }
  }
  $bmp.Dispose()
  Write-Host ("  shot=$shotOut size={0}x{1} bg=({2},{3},{4}) blackRows=$blackRows nonBgPixels=$nonBgPixels" -f $w, $h, $bg.R, $bg.G, $bg.B)
  Check 'Screenshot captured with valid dimensions' ($w -gt 400 -and $h -gt 300) $true
  Check 'Screenshot has zero pure-black margin/tearing bands' ($blackRows -eq 0) $true
  Check 'Screenshot contains rendered scrolled text pixels' ($nonBgPixels -gt 50) $true

  # Close cleanly via WM_CLOSE so Settings::save() runs and persists fSmoothScroll=1
  [Q]::PostMessageW($main, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $p.WaitForExit(3000) | Out-Null
  if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  $saved = (Get-ItemProperty -Path $TestKey -Name 'fSmoothScroll' -ErrorAction SilentlyContinue).fSmoothScroll
  Check 'fSmoothScroll persisted as 1 in registry' $saved 1
} finally {
  Remove-Item $tmpFile -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}

if ($script:failed) { exit 1 }
