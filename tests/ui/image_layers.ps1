# Image editor layers end to end, focus-free: open a temp PNG, open the Layers
# panel from the ribbon, add a layer, draw on it, hide and show it, merge it
# down, undo, delete a layer, close the panel, save, and check the saved
# (flattened) pixels. Buttons are clicked with mouse messages at the points
# that the editor reports (WM_IMAGE_CMD 32), so the real hit testing runs.
# -ShotDir saves dark, light and narrow screenshots of the open Layers panel.
# Usage: pwsh tests/ui/image_layers.ps1 [-Exe target\debug\RENotepad.exe] [-ShotDir dir]
param(
  [string]$Exe = (Join-Path $PSScriptRoot "..\..\target\debug\RENotepad.exe"),
  [string]$ShotDir = ""
)
. "$PSScriptRoot\lib.ps1"
$script:failed = $false
$Dir = Join-Path $env:TEMP ("renotepad-layers-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Path $Dir | Out-Null

$Png = Join-Path $Dir "layers.png"
$bmp = New-Object System.Drawing.Bitmap 64, 48
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::White)
$g.Dispose()
$bmp.Save($Png, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()

$WM_IMAGE_CMD = 0x8000 + 50
$RED = 0xFFFF0000
$BLUE = 0xFF0000FF
$WHITE = 0xFFFFFFFF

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
function ICmd($cmd, [Int64]$arg = 0) { [Q]::SendMessageW($script:iv, $WM_IMAGE_CMD, [IntPtr]$cmd, [IntPtr]$arg).ToInt64() }
function Px($x, $y) { $v = ICmd 14 ($x -bor ($y -shl 16)); if ($v -lt 0) { -1 } else { "{0:X8}" -f [uint32]($v -band 0xFFFFFFFF) } }
# 0xFFFFFFFF literals are Int32 in PowerShell: format them as they are.
function Hex($c) { "{0:X8}" -f $c }
function Client($x, $y) { ICmd 17 ($x -bor ($y -shl 16)) }
function Mouse($msg, $wp, $lp) { [Q]::SendMessageW($script:iv, $msg, [IntPtr]$wp, [IntPtr]$lp) | Out-Null }
function Drag($x0, $y0, $x1, $y1) {
  $a = Client $x0 $y0; $b = Client $x1 $y1
  Mouse 0x201 1 $a; Mouse 0x200 1 $b; Mouse 0x202 0 $b
  Start-Sleep -Milliseconds 100
}
# Layers state: "count/active/visible-flags".
function Layers() { $v = ICmd 30; "$($v -band 0xFF)/$(($v -shr 8) -band 0xFF)/$(($v -shr 16) -band 0xFFFF)" }
# Where a ribbon or panel button is (0 Layers, 1 Add, 2 Close, 3 Eye, 4 Card, 5 Up, 6 Down,
# 7 Duplicate, 8 Merge, 9 Delete, 10 Opacity; the layer index in bits 8..15); -1 = not shown.
function At($code, $i = 0) { ICmd 32 ($code -bor ($i -shl 8)) }
function Click($code, $i = 0) {
  $pt = At $code $i
  if ($pt -lt 0) { "FAIL click $code : the button is not shown"; $script:failed = $true; return }
  Mouse 0x200 0 $pt; Mouse 0x201 1 $pt; Mouse 0x202 0 $pt
  Start-Sleep -Milliseconds 150
}

try {
  $p = Start-Process $Exe -ArgumentList "`"$Png`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id "RENotepad" ([NullString]::Value)
  Show-Ghost $main
  Start-Sleep -Milliseconds 300
  $script:iv = Find-Class $main "RENotepadImageView"
  Check "PNG opens in the image view" ($script:iv -ne [IntPtr]::Zero) $true
  Check "one visible layer at the start" (Layers) "1/0/1"
  Check "the Layers panel is closed by default" (At 1) -1
  Check "the Layers button is on the ribbon" ((At 0) -ge 0) $true

  # The ribbon's Layers button opens the panel; its + adds a layer above.
  Click 0
  Check "the Layers button opens the panel" ((At 1) -ge 0) $true
  Click 1
  Check "+ adds a second layer and makes it active" (Layers) "2/1/3"
  Check "a new layer is transparent: the image looks the same" (Px 20 10) (Hex $WHITE)

  # Draw on the new layer.
  ICmd 1 2 | Out-Null
  ICmd 7 $RED | Out-Null
  Drag 10 10 30 10
  Check "the pencil draws on the new layer" (Px 20 10) (Hex $RED)
  Check "an edit marks the image modified" (ICmd 16) 1

  # The eye hides and shows the layer; a hidden layer takes no paint.
  Click 3 1
  Check "the eye hides the layer" "$(Layers) $(Px 20 10)" "2/1/1 $(Hex $WHITE)"
  Drag 10 20 30 20
  Check "a hidden layer takes no paint" (Px 20 20) (Hex $WHITE)
  Click 3 1
  Check "the eye shows it again" "$(Layers) $(Px 20 10)" "2/1/3 $(Hex $RED)"
  Cmd $main 16 # Edit > Undo
  Check "Undo hides it again" (Layers) "2/1/1"
  Cmd $main 28 # Edit > Redo
  Check "Redo shows it" (Layers) "2/1/3"

  # Opacity 50 %: red over white.
  ICmd 29 (1 -bor (128 -shl 16)) | Out-Null
  $c = [Convert]::ToUInt32((Px 20 10), 16)
  $gr = ($c -shr 8) -band 0xFF
  Check "opacity 50% blends red over white" ((($c -shr 16) -band 0xFF) -eq 255 -and $gr -ge 124 -and $gr -le 130) $true
  ICmd 29 (1 -bor (255 -shl 16)) | Out-Null

  # Merge down: one layer with the red line; Undo splits them again.
  Click 8
  Check "Merge down leaves one layer" "$(Layers) $(Px 20 10)" "1/0/1 $(Hex $RED)"
  Cmd $main 16
  Check "Undo brings the merged layer back" (Layers) "2/1/3"
  Cmd $main 28
  Check "Redo merges again" "$(Layers) $(Px 20 10)" "1/0/1 $(Hex $RED)"

  # A new layer with a blue rectangle; Delete layer drops it, Undo brings it back.
  Click 1
  ICmd 1 9 | Out-Null
  ICmd 8 3 | Out-Null
  ICmd 18 3 | Out-Null
  ICmd 7 $BLUE | Out-Null
  ICmd 19 $BLUE | Out-Null
  Drag 40 25 55 40
  Check "the rectangle draws on the new layer" "$(Layers) $(Px 48 32)" "2/1/3 $(Hex $BLUE)"
  Click 9
  Check "Delete layer drops it" "$(Layers) $(Px 48 32)" "1/0/1 $(Hex $WHITE)"
  Cmd $main 16
  Check "Undo brings the deleted layer back" "$(Layers) $(Px 48 32)" "2/1/3 $(Hex $BLUE)"
  Click 6
  Check "Move down puts it under the merged layer" (Layers) "2/0/3"
  Click 5
  Check "Move up puts it back on top" (Layers) "2/1/3"

  if ($ShotDir) {
    New-Item -ItemType Directory -Force $ShotDir | Out-Null
    ICmd 1 0 | Out-Null
    Start-Sleep -Milliseconds 300
    $dark = Join-Path $ShotDir "image_layers_dark.png"
    Snap $main $dark; Crop-ToFrame $main $dark
    Cmd $main 44 # gear > Dark mode off
    Start-Sleep -Milliseconds 500
    $light = Join-Path $ShotDir "image_layers_light.png"
    Snap $main $light; Crop-ToFrame $main $light
    Cmd $main 44
    Start-Sleep -Milliseconds 300
    Show-Ghost $main 700 607
    Start-Sleep -Milliseconds 300
    $narrow = Join-Path $ShotDir "image_layers_narrow.png"
    Snap $main $narrow; Crop-ToFrame $main $narrow
    Check "Layers stays on the ribbon in a narrow window" ((At 0) -ge 0) $true
    Show-Ghost $main
    Start-Sleep -Milliseconds 300
    "SHOTS $dark $light $narrow"
  }

  # The panel's x closes it.
  Click 2
  Check "x closes the panel" (At 1) -1

  # Save (Ctrl+S) flattens the visible layers into the PNG; the layers stay.
  Cmd $main 4
  Start-Sleep -Milliseconds 300
  Check "Save clears the modified mark" "$(ICmd 16) $(Title $main)" "0 layers.png - RENotepad"
  Check "Save keeps the layers" (Layers) "2/1/3"
  $saved = [System.Drawing.Bitmap]::FromFile($Png)
  Check "saved file keeps the size" "$($saved.Width)x$($saved.Height)" "64x48"
  Check "saved file has the merged red line" (Hex ($saved.GetPixel(20, 10).ToArgb() -band 0xFFFFFFFF)) (Hex $RED)
  Check "saved file has the blue rectangle of the upper layer" (Hex ($saved.GetPixel(48, 32).ToArgb() -band 0xFFFFFFFF)) (Hex $BLUE)
  Check "saved file has white elsewhere" (Hex ($saved.GetPixel(5, 40).ToArgb() -band 0xFFFFFFFF)) (Hex $WHITE)
  $saved.Dispose()
  $leftover = @(Get-ChildItem $Dir -Force -Filter "*.renotepad-tmp").Count
  Check "atomic save leaves no temp file" $leftover 0
} finally {
  if ($p) { Get-Process -Id $p.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
