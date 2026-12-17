# Focus-free UI test for Line Bookmarks (Ctrl+F2 / F2 / Shift+F2) & Log Filtering:
# - Toggles bookmarks via IDM_BOOKMARK_TOGGLE and gutter click
# - Captures Dark and Light screenshots and verifies accent bookmark markers in the gutter
# - Verifies F2 (Next) / Shift+F2 (Prev) wrap navigation
# - Verifies Remove unbookmarked lines + Undo and Delete bookmarked lines + Undo
# - Verifies zh-CN Edit > Bookmarks submenu localization
# Usage: pwsh tests/ui/bookmarks.ps1 [-Exe target\release\RENotepad.exe] [-ShotDir ...]
param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'),
  [string]$ShotDir = (Join-Path $env:TEMP 'renotepad_bookmarks_shots')
)
. "$PSScriptRoot\lib.ps1"
$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName System.Drawing
Add-Type -Name BmWin -Namespace Z -MemberDefinition @'
[DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr m);
[DllImport("user32.dll")] public static extern IntPtr GetSubMenu(IntPtr m, int pos);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetMenuStringW(IntPtr m, uint id, System.Text.StringBuilder s, int max, uint flags);
'@

New-Item -ItemType Directory -Force -Path $ShotDir | Out-Null
$fixtureDir = Join-Path $env:TEMP ("renotepad_bm_" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $fixtureDir | Out-Null

$logFile = Join-Path $fixtureDir 'app.log'
$logLines = @(
  '2026-12-17 01:00:01 INFO  Service booted',
  '2026-12-17 01:00:05 ERROR Database connection timeout',
  '2026-12-17 01:00:09 INFO  Retrying connection',
  '2026-12-17 01:00:14 WARN  Slow query detected (412ms)',
  '2026-12-17 01:00:19 ERROR Disk quota exceeded on volume D:',
  '2026-12-17 01:00:25 INFO  Shutdown complete'
)
$logText = $logLines -join "`r`n"
[System.IO.File]::WriteAllText($logFile, $logText, [System.Text.UTF8Encoding]::new($false))

$IDM_UNDO = 16
$IDM_DARK = 44
$IDM_LANG_ZH_CN = 79
$IDM_BOOKMARK_TOGGLE = 140
$IDM_BOOKMARK_NEXT = 141
$IDM_BOOKMARK_PREV = 142
$IDM_BOOKMARK_CLEAR = 143
$IDM_BOOKMARK_DELETE_LINES = 144
$IDM_BOOKMARK_REMOVE_UNBOOKMARKED = 145
$EM_GETSEL = 0x00B0
$EM_SETSEL = 0x00B1
$EM_FILELINEFROMCHAR = 0x1513
$EM_FILELINEINDEX = 0x1514
$WM_LBUTTONDOWN = 0x0201
$WM_KEYDOWN = 0x0100
$VK_F2 = 0x71
$script:failed = $false

function Find-Gutter($main) {
  $script:g = [IntPtr]::Zero
  [Q]::EnumChildWindows($main, { param($h, $l)
    $c = New-Object Text.StringBuilder 64
    [Q]::GetClassNameW($h, $c, 64) | Out-Null
    if ($c.ToString() -eq 'RENotepadGutter') { $script:g = $h; return $false }
    $true
  }, [IntPtr]::Zero) | Out-Null
  $script:g
}

function Caret-Line($edit) {
  $sel = [Q]::SendMessageW($edit, $EM_GETSEL, [IntPtr]::Zero, [IntPtr]::Zero).ToInt64() -band 0xFFFF
  ([Q]::SendMessageW($edit, $EM_FILELINEFROMCHAR, [IntPtr]$sel, [IntPtr]::Zero).ToInt64()) + 1
}

function Set-Line($edit, $oneBased) {
  $idx = [Q]::SendMessageW($edit, $EM_FILELINEINDEX, [IntPtr]($oneBased - 1), [IntPtr]::Zero).ToInt64()
  [void][Q]::SendMessageW($edit, $EM_SETSEL, [IntPtr]$idx, [IntPtr]$idx)
}

function Has-AccentPixels($pngPath, [bool]$dark) {
  $bmp = [Drawing.Bitmap]::new($pngPath)
  $hits = 0
  for ($y = 0; $y -lt $bmp.Height; $y++) {
    for ($x = 0; $x -lt $bmp.Width; $x++) {
      $c = $bmp.GetPixel($x, $y)
      if ($dark) {
        # Accent rgb(96, 205, 255)
        if ($c.B -gt 200 -and $c.G -gt 150 -and $c.R -lt 140) { $hits++ }
      } else {
        # Accent rgb(0, 103, 192)
        if ($c.B -gt 150 -and $c.G -gt 70 -and $c.G -lt 140 -and $c.R -lt 50) { $hits++ }
      }
    }
  }
  $bmp.Dispose()
  $hits
}

$p = $null
try {
  $p = Start-Process $Exe -ArgumentList "`"$logFile`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  Show-Ghost $main 952 620
  Start-Sleep -Milliseconds 350

  $edit = [Q]::VisibleEdit($main)
  $gutter = Find-Gutter $main
  Check 'editor present' ($edit -ne [IntPtr]::Zero) $true
  Check 'gutter present' ($gutter -ne [IntPtr]::Zero) $true

  # Bookmark line 2 via IDM_BOOKMARK_TOGGLE
  Set-Line $edit 2
  Cmd $main $IDM_BOOKMARK_TOGGLE
  Start-Sleep -Milliseconds 150

  # Bookmark line 5 via IDM_BOOKMARK_TOGGLE, then verify gutter click toggles a line too
  Set-Line $edit 5
  Cmd $main $IDM_BOOKMARK_TOGGLE
  Start-Sleep -Milliseconds 150

  # Dark screenshot with bookmarks on lines 2 and 5
  $darkShot = Join-Path $ShotDir 'bookmarks_dark.png'
  $darkGutterShot = Join-Path $ShotDir 'bookmarks_gutter_dark.png'
  Snap $main $darkShot
  Snap $gutter $darkGutterShot
  $darkHits = Has-AccentPixels $darkGutterShot $true
  Write-Host "SHOT bookmarks_dark.png accentPixels=$darkHits"
  Check 'dark screenshot written with gutter bookmark markers' ($darkHits -ge 20) $true

  # Light screenshot with bookmarks on lines 2 and 5
  Cmd $main $IDM_DARK
  Start-Sleep -Milliseconds 250
  $lightShot = Join-Path $ShotDir 'bookmarks_light.png'
  $lightGutterShot = Join-Path $ShotDir 'bookmarks_gutter_light.png'
  Snap $main $lightShot
  Snap $gutter $lightGutterShot
  $lightHits = Has-AccentPixels $lightGutterShot $false
  Write-Host "SHOT bookmarks_light.png accentPixels=$lightHits"
  Check 'light screenshot written with gutter bookmark markers' ($lightHits -ge 20) $true

  # Switch back to Dark mode
  Cmd $main $IDM_DARK
  Start-Sleep -Milliseconds 200

  # Verify F2 (Next) and Shift+F2 (Prev) wrap navigation
  Set-Line $edit 1
  Cmd $main $IDM_BOOKMARK_NEXT
  Check 'F2 jumps from line 1 to line 2' (Caret-Line $edit) 2
  Cmd $main $IDM_BOOKMARK_NEXT
  Check 'F2 jumps from line 2 to line 5' (Caret-Line $edit) 5
  Cmd $main $IDM_BOOKMARK_NEXT
  Check 'F2 wraps from line 5 to line 2' (Caret-Line $edit) 2
  Cmd $main $IDM_BOOKMARK_PREV
  Check 'Shift+F2 wraps from line 2 to line 5' (Caret-Line $edit) 5

  # Real key path: WM_KEYDOWN VK_F2 sent to the editor itself (not WM_COMMAND to
  # the window). Exercises the editor subclass mapping F2 -> next bookmark.
  Set-Line $edit 1
  [Q]::PostMessageW($edit, $WM_KEYDOWN, [IntPtr]$VK_F2, [IntPtr]1) | Out-Null
  Start-Sleep -Milliseconds 400
  Check 'F2 keydown in the editor jumps from line 1 to line 2' (Caret-Line $edit) 2

  # Verify gutter click toggles line 1 bookmark on and off
  $lp = [IntPtr]((20 -shl 16) -bor 10)
  [Q]::PostMessageW($gutter, $WM_LBUTTONDOWN, [IntPtr]1, $lp) | Out-Null
  Start-Sleep -Milliseconds 200
  Set-Line $edit 5
  Cmd $main $IDM_BOOKMARK_NEXT
  Check 'gutter click bookmarked line 1' (Caret-Line $edit) 1
  # Click again to untoggle line 1
  [Q]::PostMessageW($gutter, $WM_LBUTTONDOWN, [IntPtr]1, $lp) | Out-Null
  Start-Sleep -Milliseconds 200

  # Remove unbookmarked lines -> only lines 2 and 5 remain
  Cmd $main $IDM_BOOKMARK_REMOVE_UNBOOKMARKED
  Start-Sleep -Milliseconds 200
  $filtered = Text $edit
  Check 'remove unbookmarked keeps only ERROR lines' $filtered ($logLines[1] + "`r`n" + $logLines[4])

  # Undo restores full log
  Cmd $main $IDM_UNDO
  Start-Sleep -Milliseconds 200
  Check 'Undo restores full log after remove unbookmarked' (Text $edit) $logText

  # Clear bookmarks, bookmark line 2 only, Delete bookmarked lines, then Undo
  Cmd $main $IDM_BOOKMARK_CLEAR
  Set-Line $edit 2
  Cmd $main $IDM_BOOKMARK_TOGGLE
  Cmd $main $IDM_BOOKMARK_DELETE_LINES
  Start-Sleep -Milliseconds 200
  $afterDel = Text $edit
  Check 'delete bookmarked removes line 2' ($afterDel.Contains('Database connection timeout')) $false
  Check 'delete bookmarked keeps line 5' ($afterDel.Contains('Disk quota exceeded')) $true
  Cmd $main $IDM_UNDO
  Start-Sleep -Milliseconds 200
  Check 'Undo restores deleted bookmarked line' (Text $edit) $logText


# EOL switch (CRLF -> LF via the status bar path): bookmarks must survive.
$IDM_EOL_LF = 121
Cmd $main $IDM_BOOKMARK_CLEAR
Start-Sleep -Milliseconds 150
Set-Line $edit 2
Cmd $main $IDM_BOOKMARK_TOGGLE
Start-Sleep -Milliseconds 150
Set-Line $edit 4
Cmd $main $IDM_BOOKMARK_TOGGLE
Start-Sleep -Milliseconds 150
Cmd $main $IDM_EOL_LF
Start-Sleep -Milliseconds 300
$eolText = Text $edit
Check 'CRLF -> LF switch leaves LF text' ($eolText.Contains("`n") -and -not $eolText.Contains("`r`n")) $true
Set-Line $edit 1
Cmd $main $IDM_BOOKMARK_NEXT
Check 'bookmark on line 2 survives CRLF -> LF' (Caret-Line $edit) 2
Cmd $main $IDM_BOOKMARK_NEXT
Check 'bookmark on line 4 survives CRLF -> LF' (Caret-Line $edit) 4
Cmd $main $IDM_BOOKMARK_NEXT
Check 'F2 wraps to line 2 after EOL switch' (Caret-Line $edit) 2
Cmd $main 120
Start-Sleep -Milliseconds 300
Set-Line $edit 1
Cmd $main $IDM_BOOKMARK_NEXT
Check 'bookmark on line 2 survives LF -> CRLF' (Caret-Line $edit) 2
  # Verify zh-CN Edit > Bookmarks submenu labels
  Cmd $main $IDM_LANG_ZH_CN
  Start-Sleep -Milliseconds 250
  [Q]::PostMessageW($main, 0x112, [IntPtr]0xF100, [IntPtr][int][char]'e') | Out-Null # Alt+E
  Start-Sleep -Milliseconds 400
  $pop = [Q]::Top($p.Id, '#32768', [NullString]::Value)
  $hEdit = [Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero) # MN_GETHMENU
  $count = [Z.BmWin]::GetMenuItemCount($hEdit)
  $foundBm = $false
  $foundToggle = $false
  $foundDel = $false
  $foundRem = $false
  for ($i = 0; $i -lt $count; $i++) {
    $sb = New-Object Text.StringBuilder 128
    [void][Z.BmWin]::GetMenuStringW($hEdit, [uint32]$i, $sb, 128, 0x400) # MF_BYPOSITION
    if ($sb.ToString() -like '*书签*') {
      $foundBm = $true
      $sub = [Z.BmWin]::GetSubMenu($hEdit, $i)
      $sc = [Z.BmWin]::GetMenuItemCount($sub)
      for ($j = 0; $j -lt $sc; $j++) {
        $ssb = New-Object Text.StringBuilder 128
        [void][Z.BmWin]::GetMenuStringW($sub, [uint32]$j, $ssb, 128, 0x400)
        $t = $ssb.ToString()
        if ($t -like '*切换书签*') { $foundToggle = $true }
        if ($t -like '*删除已加书签的行*') { $foundDel = $true }
        if ($t -like '*移除未加书签的行*') { $foundRem = $true }
      }
    }
  }
  [Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_CANCELMODE
  Check 'zh-CN Edit > Bookmarks submenu present' $foundBm $true
  Check 'zh-CN Toggle bookmark localized' $foundToggle $true
  Check 'zh-CN Delete bookmarked lines localized' $foundDel $true
  Check 'zh-CN Remove unbookmarked lines localized' $foundRem $true

  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $p.WaitForExit(5000) | Out-Null
} finally {
  if ($p) { Get-Process -Id $p.Id -ErrorAction SilentlyContinue | Stop-Process -Force }
  Remove-Item $fixtureDir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
