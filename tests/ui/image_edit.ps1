# Image editor (Paint-style ribbon) end to end, focus-free: open a temp PNG,
# draw with the pencil, select and delete, draw a rectangle, fill it, crop,
# resize, undo, save, and check the saved file's pixels. Then an unsaved edit
# must ask before the window closes.
# The editor is driven by mouse messages to the image view and by its
# WM_IMAGE_CMD automation message (image_view/editor.rs test_cmd).
# -ShotDir saves dark and light screenshots of the ribbon there.
# Usage: pwsh tests/ui/image_edit.ps1 [-Exe target\debug\RENotepad.exe] [-ShotDir dir]
param(
  [string]$Exe = (Join-Path $PSScriptRoot "..\..\target\debug\RENotepad.exe"),
  [string]$ShotDir = ""
)
. "$PSScriptRoot\lib.ps1"
$script:failed = $false
$Dir = Join-Path $env:TEMP ("renotepad-imgedit-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Path $Dir | Out-Null

$Png = Join-Path $Dir "edit.png"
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
function Px($x, $y) { $v = ICmd 14 ($x -bor ($y -shl 16)); if ($v -lt 0) { -1 } else { [uint32]($v -band 0xFFFFFFFF) } }
function Size() { $v = ICmd 15; "$($v -band 0xFFFF)x$(($v -shr 16) -band 0xFFFF)" }
function Client($x, $y) { ICmd 17 ($x -bor ($y -shl 16)) }
function Mouse($msg, $wp, $lp) { [Q]::SendMessageW($script:iv, $msg, [IntPtr]$wp, [IntPtr]$lp) | Out-Null }
# A left-button drag between two image pixels, through the window procedure.
function Drag($x0, $y0, $x1, $y1) {
  $a = Client $x0 $y0; $b = Client $x1 $y1
  Mouse 0x201 1 $a          # WM_LBUTTONDOWN
  Mouse 0x200 1 $b          # WM_MOUSEMOVE
  Mouse 0x202 0 $b          # WM_LBUTTONUP
  Start-Sleep -Milliseconds 100
}
function Wait-Dialog($pid_) {
  for ($i = 0; $i -lt 50; $i++) {
    $d = [Q]::Top($pid_, 'RENotepadDialog', [NullString]::Value)
    if ($d -ne [IntPtr]::Zero) { return $d }
    Start-Sleep -Milliseconds 100
  }
  [IntPtr]::Zero
}

try {
  $p = Start-Process $Exe -ArgumentList "`"$Png`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id "RENotepad" ([NullString]::Value)
  Show-Ghost $main
  Start-Sleep -Milliseconds 300
  $script:iv = Find-Class $main "RENotepadImageView"
  Check "PNG opens in the image view" ($script:iv -ne [IntPtr]::Zero) $true
  Check "opens unmodified, 64x48" "$(ICmd 16) $(Size)" "0 64x48"
  Check "starts in the view (hand) tool" (ICmd 21) 0

  # Pencil, red, a line from (10,10) to (30,10).
  ICmd 1 2 | Out-Null
  ICmd 7 $RED | Out-Null
  Drag 10 10 30 10
  Check "pencil draws red" ("{0:X8}" -f (Px 20 10)) ("{0:X8}" -f $RED)
  Check "pencil leaves the rest" ("{0:X8}" -f (Px 20 20)) ("{0:X8}" -f $WHITE)
  Check "an edit marks the image modified" (ICmd 16) 1
  Check "the title shows the unsaved mark" (Title $main) "*edit.png - RENotepad"

  # Rectangle select by mouse, then Delete: a PNG gets transparent pixels.
  ICmd 1 1 | Out-Null
  Drag 5 5 15 15
  [Q]::SendMessageW($script:iv, 0x100, [IntPtr]0x2E, [IntPtr]::Zero) | Out-Null # WM_KEYDOWN VK_DELETE
  Check "Delete clears the selection to transparent" (Px 10 10) 0
  Check "Delete keeps pixels outside" ("{0:X8}" -f (Px 20 10)) ("{0:X8}" -f $RED)
  Cmd $main 16 # Edit > Undo
  Check "Undo brings the deleted pixels back" ("{0:X8}" -f (Px 10 10)) ("{0:X8}" -f $RED)
  Cmd $main 28 # Edit > Redo
  Check "Redo deletes them again" (Px 10 10) 0

  # Rectangle shape (outline only), then Fill inside it with blue.
  ICmd 1 9 | Out-Null
  ICmd 8 3 | Out-Null
  ICmd 18 1 | Out-Null
  Drag 30 20 50 40
  Check "rectangle outline is red" ("{0:X8}" -f (Px 30 30)) ("{0:X8}" -f $RED)
  Check "rectangle inside stays white" ("{0:X8}" -f (Px 40 30)) ("{0:X8}" -f $WHITE)
  ICmd 1 3 | Out-Null
  ICmd 7 $BLUE | Out-Null
  $c = Client 40 30
  Mouse 0x201 1 $c; Mouse 0x202 0 $c
  Check "Fill paints inside the rectangle" ("{0:X8}" -f (Px 40 30)) ("{0:X8}" -f $BLUE)
  Check "Fill stops at the outline" ("{0:X8}" -f (Px 55 45)) ("{0:X8}" -f $WHITE)

  # Crop to a selection, resize, undo the resize.
  ICmd 6 ([Int64]40 -shl 32 -bor ([Int64]30 -shl 48)) | Out-Null
  Check "crop to selection" "$(ICmd 4) $(Size)" "1 40x30"
  Check "resize to 80x60" "$(ICmd 5 (80 -bor (60 -shl 16))) $(Size)" "1 80x60"
  Cmd $main 16
  Check "Undo restores the size" (Size) "40x30"

  if ($ShotDir) {
    New-Item -ItemType Directory -Force $ShotDir | Out-Null
    ICmd 1 2 | Out-Null
    ICmd 6 (5 -bor (5 -shl 16) -bor ([Int64]20 -shl 32) -bor ([Int64]15 -shl 48)) | Out-Null
    ICmd 1 1 | Out-Null
    Start-Sleep -Milliseconds 300
    $dark = Join-Path $ShotDir "image_edit_dark.png"
    Snap $main $dark; Crop-ToFrame $main $dark
    Cmd $main 44 # gear > Dark mode off
    Start-Sleep -Milliseconds 500
    $light = Join-Path $ShotDir "image_edit_light.png"
    Snap $main $light; Crop-ToFrame $main $light
    Cmd $main 44
    Start-Sleep -Milliseconds 300
    # Narrow window (as with the folder pane open): the ribbon shows scroll arrows.
    Show-Ghost $main 700 607
    Start-Sleep -Milliseconds 300
    $narrow = Join-Path $ShotDir "image_edit_narrow.png"
    Snap $main $narrow; Crop-ToFrame $main $narrow
    $vr = New-Object int[] 4; [Q]::GetWindowRect($script:iv, $vr) | Out-Null
    $at = [Int64](($vr[0] + 300) -band 0xFFFF) -bor ([Int64](($vr[1] + 20) -band 0xFFFF) -shl 16)
    for ($i = 0; $i -lt 12; $i++) { Mouse 0x20A ([Int64]0xFF880000) $at } # WM_MOUSEWHEEL, one notch down
    Start-Sleep -Milliseconds 300
    $scrolled = Join-Path $ShotDir "image_edit_narrow_end.png"
    Snap $main $scrolled; Crop-ToFrame $main $scrolled
    Show-Ghost $main
    Start-Sleep -Milliseconds 300
    ICmd 6 0 | Out-Null
    "SHOTS $dark $light $narrow $scrolled"
  }

  # Save (Ctrl+S) writes the PNG in place.
  Cmd $main 4
  Start-Sleep -Milliseconds 300
  Check "Save clears the modified mark" "$(ICmd 16) $(Title $main)" "0 edit.png - RENotepad"
  $saved = [System.Drawing.Bitmap]::FromFile($Png)
  Check "saved file has the cropped size" "$($saved.Width)x$($saved.Height)" "40x30"
  Check "saved file keeps the red line" ($saved.GetPixel(20, 10).ToArgb() -band 0xFFFFFFFF) $RED
  Check "saved file keeps the blue fill" ($saved.GetPixel(35, 25).ToArgb() -band 0xFFFFFFFF) $BLUE
  Check "saved file keeps the transparent hole" $saved.GetPixel(10, 10).A 0
  $saved.Dispose()
  $leftover = @(Get-ChildItem $Dir -Force -Filter "*.renotepad-tmp").Count
  Check "atomic save leaves no temp file" $leftover 0

  # An unsaved edit asks before the window closes; Don't save keeps the file.
  ICmd 1 2 | Out-Null
  Drag 1 25 1 25
  Check "a new edit is unsaved" (ICmd 16) 1
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $dlg = Wait-Dialog $p.Id
  Check "closing with unsaved image edits asks" ($dlg -ne [IntPtr]::Zero) $true
  if ($dlg -ne [IntPtr]::Zero) {
    [Q]::PostMessageW($dlg, $WM_COMMAND, [IntPtr]7, [IntPtr]::Zero) | Out-Null # IDNO = Don't save
  }
  Check "the window closes after Don't save" ($p.WaitForExit(5000)) $true
  $after = [System.Drawing.Bitmap]::FromFile($Png)
  Check "Don't save leaves the file as saved" ($after.GetPixel(1, 25).ToArgb() -band 0xFFFFFFFF) $WHITE
  $after.Dispose()
} finally {
  if ($p) { Get-Process -Id $p.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
