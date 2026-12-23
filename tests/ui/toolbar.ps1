# Chrome tooltips (issue #124) and Settings > Toolbar buttons (issue #125),
# focus-free. WM_CHROME_TIP (WM_APP+62, src/app/mod.rs) hovers a chrome button
# the way a mouse move does and answers its tooltip text ("title`ntext") in a
# global atom. With lparam 1 it also shows the real tooltip under the button (a
# tracking tool): no real cursor is over the window, so the hover delay never ends.
# The hide-on-menu-open checks open a real File/Edit menu, which flashes near the
# top-left of the screen for about a second. It never takes focus.
# -ShotDir dir saves the tooltip in dark and light, in each language: the
# tooltip is captured from the screen (BitBlt) and put over a PrintWindow of the app.
# Usage: pwsh tests/ui/toolbar.ps1 [-Exe target\release\RENotepad.exe] [-ShotDir dir]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$ShotDir)
. "$PSScriptRoot\lib.ps1"
Add-Type -Name Atom -Namespace Z -MemberDefinition @'
[DllImport("kernel32.dll", CharSet=CharSet.Unicode)] public static extern uint GlobalGetAtomNameW(ushort a, System.Text.StringBuilder s, int n);
[DllImport("kernel32.dll")] public static extern ushort GlobalDeleteAtom(ushort a);
'@
# All tooltip windows that the main window owns: the chrome's and the folder pane filter box's.
Add-Type @'
using System; using System.Collections.Generic; using System.Text; using System.Runtime.InteropServices;
public static class Tips {
  public delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(P cb, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
  public static IntPtr[] Owned(uint pid, IntPtr owner) {
    var list = new List<IntPtr>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); var c = new StringBuilder(64); GetClassNameW(h, c, 64);
      if (p == pid && c.ToString() == "tooltips_class32" && GetWindow(h, 4) == owner) list.Add(h); return true; }, IntPtr.Zero);
    return list.ToArray();
  }
}
'@
$script:failed = $false
$WM_CHROME_TIP = 0x8000 + 62
$Names = 'NewTab', 'TabList', 'TabClose', 'Settings', 'Preview', 'LineNumbers', 'SplitView', 'Pin', 'DefaultApp', 'Pane', 'File', 'Edit', 'View', 'AutoComplete'
$Idx = @{}; for ($k = 0; $k -lt $Names.Count; $k++) { $Idx[$Names[$k]] = $k }
$Dir = Join-Path $env:TEMP 'renotepad-toolbar'
New-Item -ItemType Directory -Force $Dir | Out-Null
$File = Join-Path $Dir 'notes.md'
[IO.File]::WriteAllText($File, "# Notes")
$NL = [char]10

# The tooltip of button $name ("title`ntext"), or '' when it does not show or has
# none now. $show 1 also shows the real tooltip. Sets $script:At to the button's middle.
function Tip($main, $name, $show = 0) {
  $r = [Q]::SendMessageW($main, $WM_CHROME_TIP, [IntPtr]$Idx[$name], [IntPtr]$show).ToInt64()
  if ($r -eq 0) { return '' }
  $script:At = @([int](($r -shr 16) -band 0xFFFF), [int](($r -shr 32) -band 0xFFFF))
  $atom = [uint16]($r -band 0xFFFF)
  $sb = New-Object Text.StringBuilder 256
  [Z.Atom]::GlobalGetAtomNameW($atom, $sb, 256) | Out-Null
  [Z.Atom]::GlobalDeleteAtom($atom) | Out-Null
  $sb.ToString()
}
function Start-App {
  $script:p = Start-Process $Exe -ArgumentList ('"' + $File + '"') -WindowStyle Hidden -PassThru
  $script:main = Wait-Top $script:p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  Show-Ghost $script:main 1200 607
}
# The chrome tooltip: the one owned tooltip that shows after Tip ... 1.
function Find-ChromeTip {
  $v = @([Tips]::Owned($p.Id, $main) | Where-Object { [Q]::IsWindowVisible($_) })
  $script:tip = if ($v.Count -eq 1) { $v[0] } else { [IntPtr]::Zero }
}
function TipVisible { [Q]::IsWindowVisible($script:tip) }
# The open popup menu of the app, or zero.
function OpenMenu {
  Start-Sleep -Milliseconds 400
  $pop = [Q]::Top($p.Id, '#32768', [NullString]::Value)
  if ($pop -ne [IntPtr]::Zero -and [Q]::IsWindowVisible($pop)) { $pop } else { [IntPtr]::Zero }
}
function Key($vk) { [Q]::PostMessageW($main, 0x100, [IntPtr]$vk, [IntPtr]::Zero) | Out-Null }
# Show the tooltip of $name and save it over the app's window to $out.
function Shot($name, $out) {
  Tip $main $name 1 | Out-Null
  Start-Sleep -Milliseconds 700 # past the fade-in
  $tr = New-Object int[] 4; [Q]::GetWindowRect($tip, $tr) | Out-Null
  $wr = New-Object int[] 4; [Q]::GetWindowRect($main, $wr) | Out-Null
  $tw = $tr[2] - $tr[0]; $th = $tr[3] - $tr[1]
  $tipBmp = New-Object Drawing.Bitmap $tw, $th
  $g = [Drawing.Graphics]::FromImage($tipBmp); $g.CopyFromScreen($tr[0], $tr[1], 0, 0, (New-Object Drawing.Size $tw, $th)); $g.Dispose() # BitBlt from the screen
  $app = Join-Path $env:TEMP 'renotepad-toolbar-app.png'; Snap $main $app # not in $Dir: the folder pane lists it
  $src = [Drawing.Bitmap]::FromFile($app)
  $h = [Math]::Max(200, $tr[3] - $wr[1] + 16)
  $bmp = New-Object Drawing.Bitmap ([Math]::Max($wr[2], $tr[2] + 8) - $wr[0]), $h
  $g = [Drawing.Graphics]::FromImage($bmp)
  $g.DrawImage($src, 0, 0)
  $g.DrawImage($tipBmp, $tr[0] - $wr[0], $tr[1] - $wr[1])
  $g.Dispose(); $src.Dispose(); $tipBmp.Dispose(); Remove-Item $app
  $bmp.Save($out); $bmp.Dispose()
  Check "the $name tooltip shows for the screenshot" ((TipVisible) -and $tw -gt 100 -and $th -gt 30) $true
}

try {
Start-App
Check 'no tooltip shows at the start' (@([Tips]::Owned($p.Id, $main) | Where-Object { [Q]::IsWindowVisible($_) }).Count) 0
Tip $main 'NewTab' 1 | Out-Null; Start-Sleep -Milliseconds 300
Find-ChromeTip
Check 'the chrome has a tooltip window that shows' ($tip -ne [IntPtr]::Zero) $true
Check 'with its tool' ([Q]::SendMessageW($tip, 0x040D, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64() -ge 1) $true # TTM_GETTOOLCOUNT

$en = @{}
foreach ($n in $Names) { $en[$n] = Tip $main $n }
foreach ($n in $Names) {
  if ($n -eq 'DefaultApp' -and $en[$n] -eq '') { "SKIP $n : RE:Notepad is the default .txt app on this PC, so the button hides"; continue }
  $lines = $en[$n] -split $NL
  Check "$n has a two-line English tooltip" ($lines.Count -eq 2 -and $lines[0] -ne '' -and $lines[1] -ne '' -and $en[$n] -notmatch '[&\t]') $true
}
Check 'New tab names its shortcut' $en['NewTab'] "New tab (Ctrl+N)$($NL)Open an empty tab for a new document."
Check 'the gear says Settings' $en['Settings'] "Settings$($NL)Theme, language, font, toolbar buttons and more."
Check 'Pin says what a click does' $en['Pin'] "Pin to jump list$($NL)Keep this file in the taskbar jump list, so you can open it fast."
Check 'Line numbers' $en['LineNumbers'] "Line numbers$($NL)Show or hide the numbers at the left of each line."
Check 'Split view' $en['SplitView'] "Split view$($NL)Show panes side by side, to compare or edit two places at once."
Check 'the Markdown button names its shortcut' $en['Preview'] "Preview (Ctrl+Shift+M)$($NL)Show this Markdown file as a formatted page."
Check 'File names its mnemonic' $en['File'] "File (Alt+F)$($NL)New, open, save, print and recent files."
Check 'Edit names its mnemonic' $en['Edit'] "Edit (Alt+E)$($NL)Undo, cut, copy, paste, find and replace, and go to a line."
Check 'View names its mnemonic' $en['View'] "View (Alt+V)$($NL)Zoom, word wrap, line numbers, folder pane and preview."
Cmd $main 54 # View > Markdown preview: the mode button turns into Edit
Check 'the mode button follows its mode' (Tip $main 'Preview') "Edit (Ctrl+Shift+M)$($NL)Go back to editing the text of this file."
Cmd $main 54

# The menus' tooltip goes at once when a menu opens, by the Alt key or by a click.
Tip $main 'File' 1 | Out-Null; Start-Sleep -Milliseconds 300
Check 'the File tooltip shows' (TipVisible) $true
[Q]::PostMessageW($main, 0x112, [IntPtr]0xF100, [IntPtr][int][char]'f') | Out-Null # SC_KEYMENU, Alt+F
Check 'Alt+F opens File' ((OpenMenu) -ne [IntPtr]::Zero) $true
Check 'and hides the tooltip' (TipVisible) $false
Check 'no menu tooltip while a menu is open' "$(Tip $main 'File')|$(Tip $main 'View')|$(Tip $main 'Settings')" '||'
Key 0x1B
Check 'Escape closes the menu' ((OpenMenu) -eq [IntPtr]::Zero) $true
[Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_CANCELMODE, in case
Check 'the File tooltip is back after the menu closes' ((Tip $main 'File') -ne '') $true
Tip $main 'Edit' 1 | Out-Null; Start-Sleep -Milliseconds 300
Check 'the Edit tooltip shows' (TipVisible) $true
$lp = [IntPtr](($At[1] -shl 16) -bor $At[0])
[Q]::PostMessageW($main, 0x201, [IntPtr]1, $lp) | Out-Null # WM_LBUTTONDOWN on Edit
Check 'a click opens Edit' ((OpenMenu) -ne [IntPtr]::Zero) $true
Check 'and hides the tooltip' (TipVisible) $false
Key 0x1B
Check 'Escape closes the menu' ((OpenMenu) -eq [IntPtr]::Zero) $true
[Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
[Q]::PostMessageW($main, 0x202, [IntPtr]::Zero, $lp) | Out-Null # WM_LBUTTONUP

Cmd $main 79 # Settings > Language > Chinese
Check 'Chinese New tab keeps the shortcut' (Tip $main 'NewTab') "新建标签页 (Ctrl+N)$($NL)打开一个空白标签页，用于新文档。"
Check 'Chinese File keeps the mnemonic' (Tip $main 'File') "文件 (Alt+F)$($NL)新建、打开、保存、打印和最近使用的文件。"
foreach ($lang in @($Langs.Keys) -ne 'en') {
  Cmd $main $Langs[$lang]
  foreach ($n in 'NewTab', 'Settings', 'AutoComplete', 'LineNumbers', 'SplitView', 'Pin', 'File', 'Edit', 'View') {
    $lines = (Tip $main $n) -split $NL
    Check "$n has a two-line tooltip in $lang" ($lines.Count -eq 2 -and $lines[0] -ne '' -and $lines[1] -ne '' -and $lines[1] -ne ($en[$n] -split $NL)[1]) $true
  }
  if ($lang -eq 'de') { Check 'German New tab has the German key names' ((Tip $main 'NewTab') -like '*(Strg+N)*') $true }
}
Cmd $main 78 # back to English

if ($ShotDir) {
  New-Item -ItemType Directory -Force $ShotDir | Out-Null
  foreach ($theme in 'dark', 'light') {
    if ($theme -eq 'light') { Cmd $main 44 }
    foreach ($lang in $Langs.Keys) {
      Cmd $main $Langs[$lang]
      Shot 'TabClose' (Join-Path $ShotDir "tip-$theme-$lang-close.png")
      Shot 'File' (Join-Path $ShotDir "tip-$theme-$lang-file.png")
      Shot 'Preview' (Join-Path $ShotDir "tip-$theme-$lang-preview.png")
    }
    Cmd $main 78
    if ($theme -eq 'light') { Cmd $main 44 }
  }
  Tip $main 'NewTab' | Out-Null
}

# Issue #125: each toggle hides its button only; its menu command still works.
foreach ($c in @(@(97, 'Pin'), @(171, 'AutoComplete'), @(98, 'LineNumbers'), @(99, 'SplitView'))) {
  Cmd $main $c[0]
  Check "Toolbar buttons hides $($c[1])" (Tip $main $c[1]) ''
  Check "and leaves Preview" ((Tip $main 'Preview') -ne '') $true
  Cmd $main $c[0]
  Check "and shows $($c[1]) again" ((Tip $main $c[1]) -ne '') $true
}
Cmd $main 98 # hide Line numbers
Cmd $main 62 # View > Line numbers still works
[Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
Check 'the window closes' ($p.WaitForExit(5000)) $true
$k = Get-ItemProperty $TestKey
# Only a changed value is stored, and these buttons are on by default.
Check 'the hidden button is saved' "$($k.fPinButton -ne 0) $($k.fLineNumbersButton) $($k.fSplitViewButton -ne 0)" 'True 0 True'
Check 'View > Line numbers still toggled line numbers' $k.fLineNumbers 0

Start-App
Check 'the hidden button stays hidden after a restart' (Tip $main 'LineNumbers') ''
Check 'the other buttons stay' ("$((Tip $main 'Pin') -ne '') $((Tip $main 'SplitView') -ne '')") 'True True'
Stop-Process -Id $p.Id -Force
} finally {
  if ($p -and -not $p.HasExited) { $p.Kill() }
  Start-Sleep -Milliseconds 300
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
