# Command search in the Quick open box, focus-free: View › Command search
# opens it with ">" typed; the rows are the menu commands (no & marks, the
# menu path, the shortcut), a greyed command shows greyed and does not run,
# Enter runs a command (Select all, New tab), Ctrl+Shift+P with no folder
# still opens the box with the ">" hint, the file search still works, and the
# list follows the language (zh-CN). In the test key the box opens as a
# 1/255-opaque ghost, so nothing shows on the screen.
# Usage: pwsh tests/ui/command_search.ps1 [-Exe target\release\RENotepad.exe] [-ShotDir dir]
param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'),
  [string]$ShotDir = (Join-Path $env:TEMP 'renotepad-cmdsearch-shots')
)
. "$PSScriptRoot\lib.ps1"
$script:failed = $false

$WM_TAB_TEST = 0x8000 + 71
$IDM_NEXT_TAB = 12; $IDM_DARK = 44; $IDM_QUICK_OPEN = 61; $IDM_LANG_EN = 78; $IDM_LANG_ZH_CN = 79; $IDM_COMMAND_SEARCH = 168
$WM_KEYDOWN = 0x100; $VK_RETURN = 0x0D; $VK_ESCAPE = 0x1B
function T($what, $tab = 0) { [int64][Q]::SendMessageW($main, $WM_TAB_TEST, [IntPtr]$what, [IntPtr]$tab) }
function Open-Box($id) {
  [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]$id, [IntPtr]::Zero) | Out-Null
  $script:box = Wait-Top $p.Id 'RENotepadQuickOpen' ([NullString]::Value)
  Start-Sleep -Milliseconds 300
  $script:qe = [Q]::GetDlgItem($script:box, 201)
  $script:ql = [Q]::GetDlgItem($script:box, 202)
  $script:box -ne [IntPtr]::Zero
}
function Count { [int][Q]::SendMessageW($script:ql, 0x18B, [IntPtr]::Zero, [IntPtr]::Zero) }
function Row($i) {
  $n = [int][Q]::SendMessageW($script:ql, 0x18A, [IntPtr]$i, [IntPtr]::Zero)
  if ($n -lt 0) { return '' }
  $sb = New-Object Text.StringBuilder ($n + 1)
  [Q]::SendMessageW($script:ql, 0x189, [IntPtr]$i, $sb) | Out-Null
  $sb.ToString()
}
function Enabled($i) { [int][Q]::SendMessageW($script:ql, 0x199, [IntPtr]$i, [IntPtr]::Zero) }
function Query($s) { [Q]::SendMessageW($script:qe, 0x0C, [IntPtr]::Zero, $s) | Out-Null; Start-Sleep -Milliseconds 200 }
# The ">" hint is the edit's cue banner. EM_GETCUEBANNER is not marshaled
# between processes (the app would write into a pointer of this one), so the
# hint is checked in the screenshots qo-hint-en.png and qo-hint-zh.png.
function Key($vk) { [Q]::PostMessageW($script:qe, $WM_KEYDOWN, [IntPtr]$vk, [IntPtr]1) | Out-Null; Start-Sleep -Milliseconds 300 }
function Box-Open { [Q]::Top($p.Id, 'RENotepadQuickOpen', [NullString]::Value) -ne [IntPtr]::Zero }
function Wait-Closed {
  for ($i = 0; $i -lt 50; $i++) { if (-not (Box-Open)) { return $true }; Start-Sleep -Milliseconds 100 }
  $false
}
# The box over the window: PrintWindow of each, the box drawn at its place.
# The box picture is cut to its visible frame (DWM's extended frame bounds).
function Composite-Snap($outPath) {
  Start-Sleep -Milliseconds 500
  $back = "$outPath.main.png"; $front = "$outPath.box.png"
  Snap $main $back; Snap $script:box $front
  $mr = New-Object int[] 4; $dr = New-Object int[] 4; $fr = New-Object int[] 4
  [Q]::GetWindowRect($main, $mr) | Out-Null; [Q]::GetWindowRect($script:box, $dr) | Out-Null
  [Q]::DwmGetWindowAttribute($script:box, 9, $fr, 16) | Out-Null
  $b = [Drawing.Bitmap]::new($back); $f = [Drawing.Bitmap]::new($front)
  $src = New-Object Drawing.Rectangle ($fr[0] - $dr[0]), ($fr[1] - $dr[1]), ($fr[2] - $fr[0]), ($fr[3] - $fr[1])
  $g = [Drawing.Graphics]::FromImage($b)
  $g.DrawImage($f, (New-Object Drawing.Rectangle ($fr[0] - $mr[0]), ($fr[1] - $mr[1]), $src.Width, $src.Height), $src, [Drawing.GraphicsUnit]::Pixel)
  $g.Dispose(); $f.Dispose(); $b.Save($outPath, [Drawing.Imaging.ImageFormat]::Png); $b.Dispose()
  Remove-Item $back, $front -ErrorAction SilentlyContinue
}
function Zh([int[]]$codes) { -join ($codes | ForEach-Object { [char]$_ }) }
$sep = [char]0x203A

New-Item -ItemType Directory -Force $ShotDir | Out-Null
$Dir = Join-Path $env:TEMP 'renotepad-cmdsearch'
Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $Dir | Out-Null
$File = Join-Path $Dir 'notes.txt'
[IO.File]::WriteAllText($File, "hello world`r`nline two`r`n")

$p = Start-Process $Exe -ArgumentList "`"$File`"" -WindowStyle Hidden -PassThru
try {
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 600
  Show-Ghost $main 1000 680
  Cmd $main $IDM_LANG_EN

  Check 'Command search opens the box' (Open-Box $IDM_COMMAND_SEARCH) $true
  Check 'it starts with > typed' (Text $script:qe) '>'
  $n = Count
  Check 'it lists the menu commands (more than 80)' ($n -gt 80) $true
  $rows = @(0..($n - 1) | ForEach-Object { Row $_ })
  Check 'no row has a & mark' (@($rows | Where-Object { ($_ -split "`t")[0] -match '&' }).Count) 0
  Check 'every row has name, path and shortcut parts' (@($rows | Where-Object { ($_ -split "`t").Count -ne 3 }).Count) 0
  Check 'Command search is not in its own list' (@($rows | Where-Object { $_ -like 'Command search*' }).Count) 0
  Check 'File › Recent files is not in the list' (@($rows | Where-Object { $_ -like "*Recent files*" }).Count) 0
  Check 'gear items have the Settings path' (@($rows | Where-Object { $_ -like "Dark mode`tSettings`t" }).Count) 1

  Query '>columns'
  Check 'a submenu item shows its menu path' (Row 0) "Columns`tView $sep Split view`t"
  Query '>reopen closed tab'
  Check 'Reopen closed tab row, with its shortcut' (Row 0) "Reopen closed tab`tFile`tCtrl+Shift+T"
  Check 'Reopen closed tab is greyed (empty stack)' (Enabled 0) 0
  Key $VK_RETURN
  Check 'Enter on a greyed command: the box stays' (Box-Open) $true
  Check 'and no tab opened' (T 3) 1

  Query '>split'
  Check '>split: split view first' (Row 0) "Split view (side by side)`tView`tCtrl+Alt+S"
  Check '>split: the toolbar toggle has its own name' (@($rows | Where-Object { $_ -eq "Show Split view button`tSettings $sep Toolbar buttons`t" }).Count) 1
  Composite-Snap (Join-Path $ShotDir 'cmd-dark-en.png')
  Composite-Snap (Join-Path $ShotDir 'cmd-split-dark-en.png')

  Query '>select all'
  Check 'Select all row' (Row 0) "Select all`tEdit`tCtrl+A"
  Check 'Select all is enabled' (Enabled 0) 1
  Key $VK_RETURN
  Check 'Enter closes the box' (Wait-Closed) $true
  Start-Sleep -Milliseconds 300
  $e = [IntPtr](T 4 (T 0))
  Check 'command 1 ran: all text selected' (Sel $e) "0-$((Text $e).Length)"

  Open-Box $IDM_COMMAND_SEARCH | Out-Null
  Query '>new tab'
  Check 'New tab row' (Row 0) "New tab`tFile`tCtrl+N"
  Key $VK_RETURN
  Check 'Enter closes the box again' (Wait-Closed) $true
  Start-Sleep -Milliseconds 300
  Check 'command 2 ran: a new tab' (T 3) 2

  # Ctrl+Shift+P on the Untitled tab (the folder pane keeps the file's folder).
  Check 'Quick open on the Untitled tab opens the box' (Open-Box $IDM_QUICK_OPEN) $true
  Check 'it starts empty' (Text $script:qe) ''
  Query '' # a repaint: PrintWindow of the ghost box can miss its first paint
  Composite-Snap (Join-Path $ShotDir 'qo-hint-en.png')
  Query '>'
  Check 'typing > lists the commands' ((Count) -gt 80) $true
  Key $VK_ESCAPE
  Check 'Esc closes the box' (Wait-Closed) $true

  # The file search still works on the file's tab.
  Cmd $main $IDM_NEXT_TAB
  Open-Box $IDM_QUICK_OPEN | Out-Null
  Check 'Quick open lists the folder files' (Row 0) 'notes.txt'
  Key $VK_ESCAPE; Wait-Closed | Out-Null

  Cmd $main $IDM_DARK
  Open-Box $IDM_COMMAND_SEARCH | Out-Null
  Query '>split'
  Composite-Snap (Join-Path $ShotDir 'cmd-light-en.png')
  Key $VK_ESCAPE; Wait-Closed | Out-Null

  # zh-CN: the same menus, in Chinese.
  Cmd $main $IDM_LANG_ZH_CN
  Open-Box $IDM_COMMAND_SEARCH | Out-Null
  Check 'zh-CN box title' (Title $script:box) (Zh 0x5FEB,0x901F,0x6253,0x5F00)
  $wrap = Zh 0x81EA,0x52A8,0x6362,0x884C
  $view = Zh 0x67E5,0x770B
  Query ">$wrap"
  Check 'zh-CN row: name and path' (Row 0) "$wrap`t$view`t"
  Query ''
  Composite-Snap (Join-Path $ShotDir 'qo-hint-zh.png')
  Query ">$(Zh 0x5206,0x5C4F)"
  Composite-Snap (Join-Path $ShotDir 'cmd-light-zh.png')
  Key $VK_ESCAPE; Wait-Closed | Out-Null
  Cmd $main $IDM_DARK
  Open-Box $IDM_COMMAND_SEARCH | Out-Null
  Query ">$(Zh 0x5206,0x5C4F)"
  Composite-Snap (Join-Path $ShotDir 'cmd-dark-zh.png')
  Key $VK_ESCAPE; Wait-Closed | Out-Null
  Cmd $main $IDM_LANG_EN
  foreach ($s in 'cmd-dark-en', 'cmd-split-dark-en', 'cmd-light-en', 'cmd-dark-zh', 'cmd-light-zh', 'qo-hint-en', 'qo-hint-zh') {
    $f = Join-Path $ShotDir "$s.png"
    Check "screenshot $s written" ((Test-Path $f) -and ((Get-Item $f).Length -gt 5000)) $true
  }
  Stop-Process -Id $p.Id -Force; Start-Sleep -Milliseconds 300

  # No file and no folder: Ctrl+Shift+P opens the box with no files (it used
  # to refuse with a message), and ">" lists the commands.
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  $p = Start-Process $Exe -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 600
  Show-Ghost $main 1000 680
  Check 'no folder: Quick open opens the box' (Open-Box $IDM_QUICK_OPEN) $true
  Check 'no folder: no files to list' (Count) 0
  Query '>'
  Check 'no folder: > lists the commands' ((Count) -gt 80) $true
  Key $VK_ESCAPE
  Check 'no folder: Esc closes the box' (Wait-Closed) $true
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
