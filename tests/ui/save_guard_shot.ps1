# Visual QA for the save guard prompt (tests/ui/save_guard.ps1 proves the
# behaviour; this only captures the dialog as it looks). Each capture:
# open one file, make it dirty, change it on disk behind the app's back,
# press Save, and snap the prompt over the dimmed window (printed grey
# here: the app never comes to the foreground). Variants: dark (default),
# light (gear Dark mode off, command 44), zh-CN instead of light. A
# -Deleted capture loses the Reload button. Shots land in
# .claude_temp/fix-save-guard/ by default.
# Usage: pwsh tests/ui/save_guard_shot.ps1 [-Exe ...] [-OutDir ...] [-Variant dark|light|zh|deleted]
param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'),
  [string]$OutDir = (Join-Path $PSScriptRoot '..\..\.claude_temp\fix-save-guard'),
  [ValidateSet('dark', 'light', 'zh', 'deleted')][string]$Variant = 'dark'
)
. "$PSScriptRoot\lib.ps1"
New-Item -ItemType Directory -Force $OutDir | Out-Null
$Dir = Join-Path $env:TEMP ('renotepad-save-guard-shot-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $Dir | Out-Null
$File = Join-Path $Dir 'guard.txt'
[IO.File]::WriteAllText($File, "alpha$BT`r$BT`n")
$Out = Join-Path $OutDir "save-guard-$Variant.png"

$p = Start-Process $Exe -ArgumentList "`"$File`"" -WindowStyle Hidden -PassThru
try {
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  if ($Variant -eq 'light') { Cmd $main 44; Start-Sleep -Milliseconds 300 } # gear: Dark mode off
  if ($Variant -eq 'zh') { Cmd $main 79; Start-Sleep -Milliseconds 500 } # gear: language Simplified Chinese
  $e = [Q]::VisibleEdit($main)
  Type-Text $e 'MY EDIT'
  if ($Variant -eq 'deleted') {
    Remove-Item $File -Force
  } else {
    [IO.File]::WriteAllText($File, "disk version$BT`r$BT`n")
    (Get-Item $File).LastWriteTime = (Get-Date).AddSeconds(2)
  }
  Show-Ghost $main 952 607; Start-Sleep -Milliseconds 400
  [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]4, [IntPtr]::Zero) | Out-Null
  $dlg = [IntPtr]::Zero
  for ($i = 0; $i -lt 50; $i++) {
    $dlg = [Q]::Top($p.Id, 'RENotepadDialog', [NullString]::Value)
    if ($dlg -ne [IntPtr]::Zero) { break }
    Start-Sleep -Milliseconds 100
  }
  if ($dlg -eq [IntPtr]::Zero) { throw 'the save prompt never appeared' }
  Start-Sleep -Milliseconds 500
  $back = "$Out.main.png"; $front = "$Out.dialog.png"
  Snap $main $back; Snap $dlg $front
  $mr = New-Object int[] 4; $dr = New-Object int[] 4
  [Q]::GetWindowRect($main, $mr) | Out-Null; [Q]::GetWindowRect($dlg, $dr) | Out-Null
  $bmp = [Drawing.Bitmap]::FromFile($back); $fg = [Drawing.Bitmap]::FromFile($front)
  $g = [Drawing.Graphics]::FromImage($bmp)
  $g.FillRectangle((New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(77, 0, 0, 0))), 0, 0, $bmp.Width, $bmp.Height)
  $g.SmoothingMode = 'AntiAlias'
  $x = $dr[0] - $mr[0]; $y = $dr[1] - $mr[1]; $w = $fg.Width; $h = $fg.Height; $d = 16 * $fg.HorizontalResolution / 96
  $path = New-Object Drawing.Drawing2D.GraphicsPath
  $path.AddArc($x, $y, $d, $d, 180, 90); $path.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
  $path.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 90, 90); $path.AddArc($x, $y + $h - $d, $d, $d, 90, 90); $path.CloseFigure()
  $g.SetClip($path); $g.DrawImage($fg, $x, $y, $w, $h); $g.ResetClip()
  $border = if ($Variant -eq 'light') { [Drawing.Color]::FromArgb(202, 202, 202) } else { [Drawing.Color]::FromArgb(61, 61, 61) }
  $g.DrawPath((New-Object Drawing.Pen $border), $path)
  $g.Dispose(); $fg.Dispose(); $bmp.Save("$Out.tmp.png"); $bmp.Dispose()
  Move-Item -Force "$Out.tmp.png" $Out; Remove-Item $back, $front
  Crop-ToFrame $main $Out
  "wrote $Out"
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  Start-Sleep -Milliseconds 300
  Remove-Item $Dir -Recurse -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
