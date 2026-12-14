# Image viewer (PNG + SVG) and View hex / View code toggle, end to end.
param(
  [string]$Exe = (Join-Path $PSScriptRoot "..\..\target\debug\RENotepad.exe")
)
. "$PSScriptRoot\lib.ps1"
$script:failed = $false
$Dir = Join-Path $env:TEMP ("renotepad-img-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Path $Dir | Out-Null

# Create a real 64x48 transparent PNG using System.Drawing
Add-Type -AssemblyName System.Drawing
$Png = Join-Path $Dir "sample.png"
$bmp = New-Object System.Drawing.Bitmap 64, 48
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::Transparent)
$g.FillEllipse([System.Drawing.Brushes]::DeepSkyBlue, 8, 6, 48, 36)
$g.Dispose()
$bmp.Save($Png, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()

# Create a real SVG with <style> CSS class
$Svg = Join-Path $Dir "icon.svg"
@'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120" width="120" height="120">
  <style>.accent { fill: #60CDFF; } .ring { fill: none; stroke: #ffffff; stroke-width: 6; }</style>
  <circle class="accent" cx="60" cy="60" r="44"/>
  <circle class="ring" cx="60" cy="60" r="30"/>
</svg>
'@ | Set-Content -Path $Svg -Encoding UTF8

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
  # 1. Open PNG -> image viewer visible
  $p = Start-Process $Exe -ArgumentList "`"$Png`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id "RENotepad" ([NullString]::Value)
  Show-Ghost $main
  Start-Sleep -Milliseconds 400
  $iv = Find-Class $main "RENotepadImageView"
  Check "PNG opens in RENotepadImageView" (Is-Vis $iv) $true
  # Toggle to View hex (IDM_PREVIEW = 54)
  Cmd $main 54
  Start-Sleep -Milliseconds 250
  $ivAfter = Find-Class $main "RENotepadImageView"
  $edit = [Q]::VisibleEdit($main)
  Check "View hex hides image view" ($ivAfter -eq [IntPtr]::Zero) $true
  Check "View hex shows edit control" (Is-Vis $edit) $true
  $hexText = (Text $edit)
  Check "Hex dump starts with PNG magic bytes" ($hexText.StartsWith("00000000  89 50 4E 47")) $true
  # Toggle back to View image
  Cmd $main 54
  Start-Sleep -Milliseconds 250
  $ivBack = Find-Class $main "RENotepadImageView"
  Check "View image restores RENotepadImageView" (Is-Vis $ivBack) $true
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $p.WaitForExit(5000) | Out-Null

  # 2. Open SVG -> image viewer visible, toggle to View code shows editable XML
  $p = Start-Process $Exe -ArgumentList "`"$Svg`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id "RENotepad" ([NullString]::Value)
  Show-Ghost $main
  Start-Sleep -Milliseconds 400
  $iv = Find-Class $main "RENotepadImageView"
  Check "SVG opens in RENotepadImageView" (Is-Vis $iv) $true
  Cmd $main 54
  Start-Sleep -Milliseconds 250
  $edit = [Q]::VisibleEdit($main)
  $svgText = (Text $edit)
  Check "View code shows SVG XML" ($svgText.Contains("<svg")) $true
  Cmd $main 54
  Start-Sleep -Milliseconds 250
  $ivBack = Find-Class $main "RENotepadImageView"
  Check "View image re-renders SVG" (Is-Vis $ivBack) $true
} finally {
  if ($p) { Get-Process -Id $p.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }