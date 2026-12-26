# Screenshot RENotepad without stealing focus: the window is shown nearly
# transparent and click-through, never activated, and captured with PrintWindow.
# -Dialog save|goto|about opens that dialog and composes it over the dimmed
# window, the way it looks on screen.
# -File opens that file in the first tab (extra tabs are modified Untitled ones).
# The picture is cropped to the visible window.
# -Preview shows the Markdown preview of -File (a .md file).
# -Pane shows the folder pane on the folder of -File, with its folders expanded.
# -Height sets the window height (the README Markdown pair uses 860, so the whole preview shows).
# -TabWidth 2|4|8 picks Settings > Tab width before the capture.
# -Width sets the window width. -More opens more files, each in a tab of its own, after -File.
# -NoPane hides the folder pane. -Dialog command opens Command search with -Query typed.
# -Setup { ... } runs just before the capture, with $main (the window) and $p (the process):
# scripts/readme-shots.ps1 drives the viewers and split panes with it.
# Usage: pwsh tests/ui/shot.ps1 -Out shot.png [-Exe ...] [-Height 860] [-Light] [-Tabs 3] [-Lines 60] [-Dialog save] [-File notes.txt [-Preview] [-Pane]] [-TabWidth 4]
param(
  [Parameter(Mandatory)][string]$Out,
  [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'),
  [int]$Height = 607,
  [switch]$Light,
  [int]$Tabs = 2,
  [int]$Lines = 1,
  [ValidateSet('', 'save', 'goto', 'about', 'find', 'replace', 'opacity', 'command')][string]$Dialog = '',
  [string]$File,
  [string[]]$More = @(), # more files to open after -File
  [int]$Width = 952,
  [switch]$NoPane, # hide the folder pane
  [string]$Query, # typed in the box of -Dialog command
  [scriptblock]$Setup, # runs before the capture
  [switch]$Preview, # show the Markdown preview of -File (a .md file)
  [switch]$Pane, # show the folder pane on the folder of -File
  [string]$Lang, # UI language before capture: en, zh-cn, ja, de, es, pt-br or ar
  [switch]$Split, # open side-by-side split view (Columns) before capture
  [ValidateSet(0, 2, 4, 8)][int]$TabWidth = 0 # Settings > Tab width before capture
)
. "$PSScriptRoot\lib.ps1"

$args_ = if ($File) { @($File) + $More | ForEach-Object { "`"$((Resolve-Path $_).Path)`"" } } else { @() }
$p = Start-Process $Exe -ArgumentList $args_ -WindowStyle Hidden -PassThru
$main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
if ($NoPane) { Cmd $main 56 } # View > Folder pane (it shows at the first start)
if ($Light) { Cmd $main 44 }
if ($Lang) { Cmd $main $Langs[$Lang]; Start-Sleep -Milliseconds 200 }
if ($TabWidth) { Cmd $main @{ 2 = 158; 4 = 159; 8 = 160 }[$TabWidth] }
if ($File) {
  for ($i = 1; $i -lt $Tabs; $i++) { Cmd $main 1; Type-Text ([Q]::VisibleEdit($main)) 'This is RE:Notepad' }
  if ($Tabs -gt 1 -and $Dialog -ne 'save') { Cmd $main 12 } # Ctrl+Tab wraps back to the file (the save prompt needs the modified tab)
  Show-Ghost $main $Width $Height
} else {
  if ($Tabs -gt 1) { Type-Text ([Q]::VisibleEdit($main)) 'This is RE:Notepad' } # a modified tab behind
  for ($i = 1; $i -lt $Tabs; $i++) { Cmd $main 1 }
  Show-Ghost $main $Width $Height
  # The active tab gets $Lines lines (enough of them brings up the scrollbar).
  $text = (1..$Lines | ForEach-Object { if ($_ -eq 1) { 'This is RE:Notepad' } else { "line $_" } }) -join "`r`n"
  Type-Text ([Q]::VisibleEdit($main)) $text
}
if ($Preview) { Cmd $main 54 } # View > Markdown preview
if ($Split) { Cmd $main 83; Start-Sleep -Milliseconds 300 } # View > Split view > Columns
if ($Pane) {
  Add-Type -Name TV -Namespace Shot -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string w);'
  $tree = [Shot.TV]::FindWindowExW($main, [IntPtr]::Zero, 'SysTreeView32', $null)
  # The pane is on by default since 0.14.0 and already roots at -File's folder:
  # View > Folder pane would hide it. Send it only when the tree is not shown.
  $treeShown = $tree -ne [IntPtr]::Zero -and ([Q]::GetWindowLongPtrW($tree, -16).ToInt64() -band 0x10000000) -ne 0
  if (-not $treeShown) {
    Cmd $main 56; Start-Sleep -Milliseconds 800 # View > Folder pane: the root is the file's folder
    $tree = [Shot.TV]::FindWindowExW($main, [IntPtr]::Zero, 'SysTreeView32', $null)
  }
  # Expand each folder under the root: select it (TVM_SELECTITEM), then a posted Right arrow lists it.
  $root = [Q]::SendMessageW($tree, 0x110A, [IntPtr]0, [IntPtr]::Zero)  # TVM_GETNEXTITEM, TVGN_ROOT
  $c = [Q]::SendMessageW($tree, 0x110A, [IntPtr]4, $root)              # TVGN_CHILD
  while ($c -ne [IntPtr]::Zero) {
    [Q]::SendMessageW($tree, 0x110B, [IntPtr]9, $c) | Out-Null           # TVGN_CARET
    [Q]::PostMessageW($tree, 0x100, [IntPtr]0x27, [IntPtr]1) | Out-Null; Start-Sleep -Milliseconds 400
    $c = [Q]::SendMessageW($tree, 0x110A, [IntPtr]1, $c)               # TVGN_NEXT
  }
  [Q]::SendMessageW($tree, 0x110B, [IntPtr]9, [IntPtr]::Zero) | Out-Null # no selection: only the bold file stands out
  Start-Sleep -Milliseconds 300
}
if ($Setup) { . $Setup }
Start-Sleep -Milliseconds 300
if (-not $Dialog) {
  Snap $main $Out
} else {
  Cmd $main @{ save = 10; goto = 25; about = 48; find = 21; replace = 24; opacity = 92; command = 168 }[$Dialog]
  $dlgCls = if ($Dialog -in @('find', 'replace')) { '#32770' } elseif ($Dialog -eq 'command') { 'RENotepadQuickOpen' } else { 'RENotepadDialog' }
  $dlg = Wait-Top $p.Id $dlgCls ([NullString]::Value); Start-Sleep -Milliseconds 300
  if ($Query) { # WM_SETTEXT, then EM_SETSEL to the end
    $box = [Q]::GetDlgItem($dlg, 201)
    [Q]::SendMessageW($box, 0x0C, [IntPtr]::Zero, $Query) | Out-Null
    [Q]::SendMessageW($box, 0xB1, [IntPtr]$Query.Length, [IntPtr]$Query.Length) | Out-Null; Start-Sleep -Milliseconds 300
  }
  $back = "$Out.main.png"; $front = "$Out.dialog.png"
  Snap $main $back; Snap $dlg $front
  $mr = New-Object int[] 4; $dr = New-Object int[] 4
  [Q]::GetWindowRect($main, $mr) | Out-Null; [Q]::GetWindowRect($dlg, $dr) | Out-Null
  if ($Dialog -eq 'command') { Crop-ToFrame $dlg $front; [Q]::DwmGetWindowAttribute($dlg, 9, $dr, 16) | Out-Null } # it has invisible borders
  $bmp = [Drawing.Bitmap]::FromFile($back); $fg = [Drawing.Bitmap]::FromFile($front)
  $g = [Drawing.Graphics]::FromImage($bmp)
  if ($Dialog -ne 'command') { $g.FillRectangle((New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(77, 0, 0, 0))), 0, 0, $bmp.Width, $bmp.Height) } # Command search does not dim its owner
  # DWM rounds the corners (8 px) and draws the border; PrintWindow sees neither.
  $g.SmoothingMode = 'AntiAlias'
  $x = $dr[0] - $mr[0]; $y = $dr[1] - $mr[1]; $w = $fg.Width; $h = $fg.Height; $d = 16 * $fg.HorizontalResolution / 96
  $path = New-Object Drawing.Drawing2D.GraphicsPath
  $path.AddArc($x, $y, $d, $d, 180, 90); $path.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
  $path.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90); $path.AddArc($x, $y + $h - $d, $d, $d, 90, 90); $path.CloseFigure()
  $g.SetClip($path); $g.DrawImage($fg, $x, $y, $w, $h); $g.ResetClip()
  $border = if ($Light) { [Drawing.Color]::FromArgb(202, 202, 202) } else { [Drawing.Color]::FromArgb(61, 61, 61) }
  $g.DrawPath((New-Object Drawing.Pen $border), $path)
  $g.Dispose(); $fg.Dispose(); $bmp.Save("$Out.tmp.png"); $bmp.Dispose()
  Move-Item -Force "$Out.tmp.png" $Out; Remove-Item $back, $front
}
Crop-ToFrame $main $Out
Stop-Process -Id $p.Id -Force
Start-Sleep -Milliseconds 300; Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue # the run adds -File to the recent files
"wrote $Out"
