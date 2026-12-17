# Focus-free UI test for Outline Quick-Jump (Ctrl+Shift+O):
# - Lists Markdown headings (skipping fenced code blocks) and jumps to filtered heading
# - Lists Org-mode headings (skipping #+BEGIN_SRC blocks) and jumps to chosen heading
# - Captures Dark and Light screenshots of the Outline palette
# - Verifies zh-CN localization ("大纲")
# Usage: pwsh tests/ui/outline.ps1 [-Exe target\release\RENotepad.exe] [-ShotDir ...]
param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'),
  [string]$ShotDir = (Join-Path $env:TEMP 'renotepad_outline_shots')
)
. "$PSScriptRoot\lib.ps1"
$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName System.Drawing
Add-Type -Name OutlineWin -Namespace Z -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string w);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool SetWindowTextW(IntPtr h, string s);
'@

New-Item -ItemType Directory -Force -Path $ShotDir | Out-Null
$fixtureDir = Join-Path $env:TEMP ("renotepad_outline_" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $fixtureDir | Out-Null

$mdFile = Join-Path $fixtureDir 'guide.md'
$mdText = @(
  '# Overview',
  'Intro paragraph.',
  '',
  '## Architecture',
  'Details about architecture.',
  '```rust',
  '# Not a heading inside fence',
  '## Still inside fence',
  '```',
  '',
  '### Rendering Pipeline',
  'Direct2D and GDI notes.',
  '',
  '## Appendix',
  'Final notes.'
) -join "`r`n"
[System.IO.File]::WriteAllText($mdFile, $mdText, [System.Text.UTF8Encoding]::new($false))

$orgFile = Join-Path $fixtureDir 'plan.org'
$orgText = @(
  '#+TITLE: Plan',
  '* TODO Top Section',
  'Body line.',
  '#+BEGIN_SRC org',
  '* Not a heading inside src',
  '#+END_SRC',
  '** DONE Target Subsection',
  'Done details.'
) -join "`r`n"
[System.IO.File]::WriteAllText($orgFile, $orgText, [System.Text.UTF8Encoding]::new($false))

$IDM_DARK = 44
$IDM_LANG_ZH_CN = 79
$IDM_OUTLINE = 96
$WM_COMMAND = 0x0111
$WM_KEYDOWN = 0x0100
$VK_RETURN = 0x0D
$VK_ESCAPE = 0x1B
$LB_GETCOUNT = 0x018B
$LB_GETITEMHEIGHT = 0x01A1
$WM_LBUTTONDOWN = 0x0201
$WM_LBUTTONUP = 0x0202
$EM_GETSEL = 0x00B0
$EM_GETMODIFY = 0x00B8
$EM_FILELINEFROMCHAR = 0x1513
$script:failed = $false

function Get-Title($h) {
  $sb = New-Object Text.StringBuilder 256
  [void][Z.OutlineWin]::GetWindowTextW($h, $sb, 256)
  $sb.ToString()
}

function Composite-Snap($main, $dlg, $outPath) {
  $back = "$outPath.main.png"
  $front = "$outPath.dlg.png"
  Snap $main $back
  Snap $dlg $front
  $mr = New-Object int[] 4; $dr = New-Object int[] 4
  [Q]::GetWindowRect($main, $mr) | Out-Null
  [Q]::GetWindowRect($dlg, $dr) | Out-Null
  $b = [Drawing.Bitmap]::new($back)
  $f = [Drawing.Bitmap]::new($front)
  $g = [Drawing.Graphics]::FromImage($b)
  $g.DrawImage($f, $dr[0] - $mr[0], $dr[1] - $mr[1])
  $g.Dispose(); $f.Dispose()
  $b.Save($outPath, [Drawing.Imaging.ImageFormat]::Png)
  $b.Dispose()
  Remove-Item $back, $front -ErrorAction SilentlyContinue
}

function Caret-Line($edit) {
  $sel = [Q]::SendMessageW($edit, $EM_GETSEL, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64() -band 0xFFFF
  ([Q]::SendMessageW($edit, $EM_FILELINEFROMCHAR, [IntPtr]$sel, [IntPtr]::Zero).ToInt64()) + 1
}

function Wait-Closed($pid_, $cls) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  while ($sw.ElapsedMilliseconds -lt 5000) {
    if ([Q]::Top($pid_, $cls, [NullString]::Value) -eq [IntPtr]::Zero) { return $true }
    Start-Sleep -Milliseconds 50
  }
  $false
}

$p = $null
$p2 = $null
try {
  # 1) Markdown fixture: list, Dark shot, filter + jump, Light shot, zh-CN title
  $p = Start-Process $Exe -ArgumentList "`"$mdFile`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
  Show-Ghost $main 952 620
  Start-Sleep -Milliseconds 350

  $edit = [Q]::VisibleEdit($main)
  Check 'md editor present' ($edit -ne [IntPtr]::Zero) $true

  [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]$IDM_OUTLINE, [IntPtr]::Zero) | Out-Null
  $dlg = Wait-Top $p.Id 'RENotepadOutline' ([NullString]::Value)
  Check 'outline dialog opened (EN)' ($dlg -ne [IntPtr]::Zero) $true
  Start-Sleep -Milliseconds 250
  Check 'outline title is EN' (Get-Title $dlg) 'Outline'

  $filter = [Z.OutlineWin]::FindWindowExW($dlg, [IntPtr]::Zero, 'EDIT', $null)
  $list = [Z.OutlineWin]::FindWindowExW($dlg, [IntPtr]::Zero, 'LISTBOX', $null)
  $count = [Q]::SendMessageW($list, $LB_GETCOUNT, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64()
  Check 'md heading count skips fenced code' $count 4

  $darkShot = Join-Path $ShotDir 'outline_dark.png'
  Composite-Snap $main $dlg $darkShot
  Check 'dark screenshot written' ((Test-Path $darkShot) -and ((Get-Item $darkShot).Length -gt 5000)) $true
  $db = [Drawing.Bitmap]::new($darkShot)
  $dc = $db.GetPixel([int]($db.Width / 2), [int]($db.Height / 2))
  $db.Dispose()
  Check 'dark screenshot has dark surface' (($dc.R + $dc.G + $dc.B) / 3 -lt 100) $true

  # Filter to "Pipeline" and press Enter
  Type-Text $filter 'Pipeline'
  Start-Sleep -Milliseconds 150
  $filtered = [Q]::SendMessageW($list, $LB_GETCOUNT, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64()
  Check 'filter narrows to 1 heading' $filtered 1

  [Q]::PostMessageW($filter, $WM_KEYDOWN, [IntPtr]$VK_RETURN, [IntPtr]1) | Out-Null
  Check 'outline closes on Enter' (Wait-Closed $p.Id 'RENotepadOutline') $true
  Start-Sleep -Milliseconds 200

  Check 'caret jumped to Rendering Pipeline (line 11)' (Caret-Line $edit) 11
  $mod = [Q]::SendMessageW($edit, $EM_GETMODIFY, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64()
  Check 'zero buffer mutation on jump' $mod 0

  # Light mode screenshot
  Cmd $main $IDM_DARK
  Start-Sleep -Milliseconds 250
  [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]$IDM_OUTLINE, [IntPtr]::Zero) | Out-Null
  $dlg = Wait-Top $p.Id 'RENotepadOutline' ([NullString]::Value)
  Start-Sleep -Milliseconds 250
  $lightShot = Join-Path $ShotDir 'outline_light.png'
  Composite-Snap $main $dlg $lightShot
  Check 'light screenshot written' ((Test-Path $lightShot) -and ((Get-Item $lightShot).Length -gt 5000)) $true
  $lb = [Drawing.Bitmap]::new($lightShot)
  $lc = $lb.GetPixel([int]($lb.Width / 2), [int]($lb.Height / 2))
  $lb.Dispose()
  Check 'light screenshot has light surface' (($lc.R + $lc.G + $lc.B) / 3 -gt 180) $true
  $filter = [Z.OutlineWin]::FindWindowExW($dlg, [IntPtr]::Zero, 'EDIT', $null)
  [Q]::PostMessageW($filter, $WM_KEYDOWN, [IntPtr]$VK_ESCAPE, [IntPtr]1) | Out-Null
  Check 'outline closes on Escape' (Wait-Closed $p.Id 'RENotepadOutline') $true

  # Regression: clicking empty space below the last heading must not accept/jump.
  [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]$IDM_OUTLINE, [IntPtr]::Zero) | Out-Null
  $dlg = Wait-Top $p.Id 'RENotepadOutline' ([NullString]::Value)
  Start-Sleep -Milliseconds 250
  $list = [Z.OutlineWin]::FindWindowExW($dlg, [IntPtr]::Zero, 'LISTBOX', $null)
  $lrc = New-Object int[] 4; [Q]::GetClientRect($list, $lrc) | Out-Null
  $lw = $lrc[2] - $lrc[0]; $lh = $lrc[3] - $lrc[1]
  $emptyLp = [IntPtr]((($lh - 5) -shl 16) -bor 10)
  [Q]::PostMessageW($list, $WM_LBUTTONDOWN, [IntPtr]1, $emptyLp) | Out-Null
  [Q]::PostMessageW($list, $WM_LBUTTONUP, [IntPtr]0, $emptyLp) | Out-Null
  Start-Sleep -Milliseconds 300
  Check 'empty-space click keeps outline open' ([Q]::Top($p.Id, 'RENotepadOutline', [NullString]::Value) -ne [IntPtr]::Zero) $true

  # Clicking an actual heading (2nd item) still jumps and closes.
  $ih = [int][Q]::SendMessageW($list, $LB_GETITEMHEIGHT, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64()
  $itemLp = [IntPtr]((($ih + [int]($ih / 2)) -shl 16) -bor 10)
  [Q]::PostMessageW($list, $WM_LBUTTONDOWN, [IntPtr]1, $itemLp) | Out-Null
  [Q]::PostMessageW($list, $WM_LBUTTONUP, [IntPtr]0, $itemLp) | Out-Null
  Check 'outline closes on heading click' (Wait-Closed $p.Id 'RENotepadOutline') $true
  Start-Sleep -Milliseconds 200
  Check 'caret jumped to Architecture on click (line 4)' (Caret-Line $edit) 4

  # Reopen for the zh-CN check below.

  # zh-CN localization check
  Cmd $main $IDM_LANG_ZH_CN
  Start-Sleep -Milliseconds 250
  [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]$IDM_OUTLINE, [IntPtr]::Zero) | Out-Null
  $dlg = Wait-Top $p.Id 'RENotepadOutline' ([NullString]::Value)
  Start-Sleep -Milliseconds 250
  Check 'outline title localized in zh-CN' (Get-Title $dlg) '大纲'
  $filter = [Z.OutlineWin]::FindWindowExW($dlg, [IntPtr]::Zero, 'EDIT', $null)
  [Q]::PostMessageW($filter, $WM_KEYDOWN, [IntPtr]$VK_ESCAPE, [IntPtr]1) | Out-Null
  [void](Wait-Closed $p.Id 'RENotepadOutline')

  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $p.WaitForExit(5000) | Out-Null

  # 2) Org-mode fixture check
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  $p2 = Start-Process $Exe -ArgumentList "`"$orgFile`"" -WindowStyle Hidden -PassThru
  $main2 = Wait-Top $p2.Id 'RENotepad' ([NullString]::Value)
  Show-Ghost $main2 952 620
  Start-Sleep -Milliseconds 350
  $edit2 = [Q]::VisibleEdit($main2)

  [Q]::PostMessageW($main2, $WM_COMMAND, [IntPtr]$IDM_OUTLINE, [IntPtr]::Zero) | Out-Null
  $dlg2 = Wait-Top $p2.Id 'RENotepadOutline' ([NullString]::Value)
  Start-Sleep -Milliseconds 200
  $filter2 = [Z.OutlineWin]::FindWindowExW($dlg2, [IntPtr]::Zero, 'EDIT', $null)
  $list2 = [Z.OutlineWin]::FindWindowExW($dlg2, [IntPtr]::Zero, 'LISTBOX', $null)
  $orgCount = [Q]::SendMessageW($list2, $LB_GETCOUNT, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64()
  Check 'org heading count skips BEGIN_SRC' $orgCount 2

  Type-Text $filter2 'Target'
  Start-Sleep -Milliseconds 150
  [Q]::PostMessageW($filter2, $WM_KEYDOWN, [IntPtr]$VK_RETURN, [IntPtr]1) | Out-Null
  [void](Wait-Closed $p2.Id 'RENotepadOutline')
  Start-Sleep -Milliseconds 200
  Check 'caret jumped to Org Target Subsection (line 7)' (Caret-Line $edit2) 7

  [Q]::PostMessageW($main2, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $p2.WaitForExit(5000) | Out-Null
} finally {
  if ($p) { Get-Process -Id $p.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
  if ($p2) { Get-Process -Id $p2.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
  Remove-Item $fixtureDir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
