# Hidden-window UI automation for Notepad++ power-user utilities:
# - Clickable status-bar EOL & Encoding switchers
# - Edit > Line operations (remove empty, remove blank, dedupe, sort asc/desc, trim trailing) + Undo
# - Smart Word Highlighting match count in status bar (EN + zh-CN)
# - Enhanced Session Restore preserving caret/selection range and scroll offset across restarts
# - zh-CN localization for Line operations submenu & status bar match count
# Usage: pwsh tests/ui/npp_utils.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
Add-Type -Name NppU -Namespace Z -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string w);
[DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr m);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetMenuStringW(IntPtr m, uint id, System.Text.StringBuilder s, int max, uint flags);
'@
$script:failed = $false

$IDM_UNDO = 16
$IDM_AUTOSAVE = 67
$IDM_LANG_ZH = 79
$IDM_EOL_CRLF = 120
$IDM_EOL_LF = 121
$IDM_EOL_CR = 122
$IDM_ENC_UTF8 = 123
$IDM_ENC_UTF8_BOM = 124
$IDM_ENC_UTF16_LE = 125
$IDM_LINE_REMOVE_EMPTY = 130
$IDM_LINE_REMOVE_BLANK = 131
$IDM_LINE_REMOVE_DUPES = 132
$IDM_LINE_SORT_ASC = 133
$IDM_LINE_SORT_DESC = 134
$IDM_LINE_TRIM_TRAILING = 135

$EM_SETSEL = 0x00B1
$EM_GETMODIFY = 0x00B8
$EM_GETFIRSTVISIBLELINE = 0x00CE
$EM_LINESCROLL = 0x00B6

function StatusText($main) {
  $st = [Z.NppU]::FindWindowExW($main, [IntPtr]::Zero, 'RENotepadStatus', $null)
  if ($st -eq [IntPtr]::Zero) { return '' }
  Text $st
}
function SetSel($e, $s, $t) {
  [Q]::SendMessageW($e, $EM_SETSEL, [IntPtr]$s, [IntPtr]$t) | Out-Null
  Start-Sleep -Milliseconds 150
}
function SetContent($e, $txt) {
  SetSel $e 0 -1
  Type-Text $e $txt
}

$p = Start-Process $Exe -ArgumentList '--test-instance' -WindowStyle Hidden -PassThru
try {
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  Show-Ghost $main 952 607
  $e = [Q]::VisibleEdit($main)

  # 1. Status-bar EOL & Encoding switchers
  SetContent $e "one`r`ntwo`r`nthree"
  $wantTop = [int][Q]::SendMessageW($e, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  Cmd $main $IDM_EOL_LF
  Check 'EOL switched to Unix (LF)' ((StatusText $main).Contains('Unix (LF)')) $true
  Check 'EOL switch marks modified' ([int][Q]::SendMessageW($e, $EM_GETMODIFY, [IntPtr]::Zero, [IntPtr]::Zero)) 1
  Cmd $main $IDM_EOL_CR
  Check 'EOL switched to Classic Mac (CR)' ((StatusText $main).Contains('Classic Mac (CR)')) $true
  Cmd $main $IDM_EOL_CRLF
  Check 'EOL switched back to Windows (CRLF)' ((StatusText $main).Contains('Windows (CRLF)')) $true

  Cmd $main $IDM_ENC_UTF16_LE
  Check 'Encoding switched to UTF-16 LE' ((StatusText $main).Contains('UTF-16 LE')) $true
  Cmd $main $IDM_ENC_UTF8_BOM
  Check 'Encoding switched to UTF-8 with BOM' ((StatusText $main).Contains('UTF-8 with BOM')) $true
  Cmd $main $IDM_ENC_UTF8
  Check 'Encoding switched back to UTF-8' ((StatusText $main).Contains('UTF-8')) $true

  # Encoding switch on an unmodified tab marks it modified; same-encoding is a no-op.
  # The tab above is dirty from typing, so use a second --test-instance process.
  $encFile = Join-Path $env:TEMP 'renotepad-enc-switch.txt'
  [IO.File]::WriteAllText($encFile, "enc-switch`r`nsecond")
  # --test-instance never forwards (ipc::should_forward), so this is an
  # independent window; capture its PID from Start-Process -PassThru.
  $pEnc = Start-Process $Exe -ArgumentList @('--test-instance', $encFile) -WindowStyle Hidden -PassThru
  Start-Sleep -Milliseconds 900
  $mainEnc = Wait-Top $pEnc.Id 'RENotepad' ([NullString]::Value)
  if ($mainEnc -ne [IntPtr]::Zero) {
    Show-Ghost $mainEnc 952 607
    $eEnc = [Q]::VisibleEdit($mainEnc)
    Check 'Encoding switch file opens unmodified' ([int][Q]::SendMessageW($eEnc, $EM_GETMODIFY, [IntPtr]::Zero, [IntPtr]::Zero)) 0
    Cmd $mainEnc $IDM_ENC_UTF8
    Check 'Same-encoding switch keeps unmodified tab clean' ([int][Q]::SendMessageW($eEnc, $EM_GETMODIFY, [IntPtr]::Zero, [IntPtr]::Zero)) 0
    Cmd $mainEnc $IDM_ENC_UTF16_LE
    Check 'Encoding switch on unmodified tab marks modified' ([int][Q]::SendMessageW($eEnc, $EM_GETMODIFY, [IntPtr]::Zero, [IntPtr]::Zero)) 1
    Check 'Encoding switch shows * in title' ((Title $mainEnc).StartsWith('*')) $true
    Check 'Encoding switch updates status bar' ((StatusText $mainEnc).Contains('UTF-16 LE')) $true
    [Q]::PostMessageW($mainEnc, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    Start-Sleep -Milliseconds 500
    if (!$pEnc.HasExited) { Stop-Process -Id $pEnc.Id -Force -ErrorAction SilentlyContinue }
  } else {
    Check 'Encoding switch file window found' $false $true
  }
  Remove-Item $encFile -ErrorAction SilentlyContinue

  # 2. Line Operations + Undo
  $srcLines = "cherry   `r`n`r`n   `r`napple`r`ncherry   `r`nbanana	"
  SetContent $e $srcLines

  Cmd $main $IDM_LINE_TRIM_TRAILING
  Check 'Trim trailing whitespace' (Text $e) "cherry`r`n`r`n`r`napple`r`ncherry`r`nbanana"
  Cmd $main $IDM_UNDO
  Check 'Undo trim trailing whitespace' (Text $e) $srcLines

  Cmd $main $IDM_LINE_REMOVE_EMPTY
  Check 'Remove empty lines keeps whitespace line' (Text $e) "cherry   `r`n   `r`napple`r`ncherry   `r`nbanana	"
  Cmd $main $IDM_UNDO

  Cmd $main $IDM_LINE_REMOVE_BLANK
  Check 'Remove blank lines strips empty + whitespace' (Text $e) "cherry   `r`napple`r`ncherry   `r`nbanana	"

  Cmd $main $IDM_LINE_REMOVE_DUPES
  Check 'Remove duplicate lines preserves order' (Text $e) "cherry   `r`napple`r`nbanana	"

  Cmd $main $IDM_LINE_TRIM_TRAILING
  Cmd $main $IDM_LINE_SORT_ASC
  Check 'Sort lines ascending' (Text $e) "apple`r`nbanana`r`ncherry"
  Cmd $main $IDM_LINE_SORT_DESC
  Check 'Sort lines descending' (Text $e) "cherry`r`nbanana`r`napple"
  Cmd $main $IDM_UNDO
  Check 'Undo sort descending' (Text $e) "apple`r`nbanana`r`ncherry"

  # 5. Whole-doc ops preserve caret + scroll (bug #59/#63): caret on line 40,
  # scroll to line 40, then EOL conversion and Trim must not jump to line 1.
  $many2 = (1..60 | ForEach-Object { "line_$_   " }) -join "`r`n"
  SetContent $e $many2
  $t0 = Text $e
  $i40 = $t0.IndexOf('line_40') + 3
  SetSel $e $i40 $i40
  $curTop = [int][Q]::SendMessageW($e, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  [Q]::SendMessageW($e, $EM_LINESCROLL, [IntPtr]::Zero, [IntPtr](45 - $curTop)) | Out-Null
  $wantTop = [int][Q]::SendMessageW($e, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'Scrolled viewport before whole-doc ops' ($wantTop -ge 30) $true
  Start-Sleep -Milliseconds 200
  Cmd $main $IDM_EOL_LF
  Start-Sleep -Milliseconds 200
  $topAfterEol = [int][Q]::SendMessageW($e, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'EOL conversion keeps viewport near line 40 (top>=35 if control scrolls caret into view)' ($topAfterEol -ge $wantTop - 2 -and $topAfterEol -le $wantTop + 2) $true
  Check 'EOL conversion keeps caret on line 40' ((StatusText $main) -match 'Ln 40') $true
  $selAfterEol = Sel $e
  $wantAfterEol = $i40 - 39
  Check 'EOL conversion keeps caret column on line 40' $selAfterEol "$wantAfterEol-$wantAfterEol"
  Cmd $main $IDM_LINE_TRIM_TRAILING
  Start-Sleep -Milliseconds 200
  $topAfterTrim = [int][Q]::SendMessageW($e, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'Trim trailing keeps viewport near line 40 (top>=35 if control scrolls caret into view)' ($topAfterTrim -ge $wantTop - 2 -and $topAfterTrim -le $wantTop + 2) $true
  Check 'Trim trailing keeps caret on line 40' ((StatusText $main) -match 'Ln 40') $true
  # 3. Smart Word Highlighting match count (EN + zh-CN)
  SetContent $e "alpha beta alpha`r`ngamma alpha_2 alpha`r`ndelta alpha"
  SetSel $e 0 5
  Check 'Smart word count shows 4 matches (EN)' ((StatusText $main).Contains('4 matches')) $true
  SetSel $e 0 0
  Check 'Clearing selection clears match count' ((StatusText $main).Contains('4 matches')) $false

  # Switch to zh-CN and verify localized match count + Line Operations submenu label
  Cmd $main $IDM_LANG_ZH
  Start-Sleep -Milliseconds 300
  SetSel $e 0 5
  Check 'Smart word count shows 4 matches (zh-CN)' ((StatusText $main).Contains('4 个匹配')) $true

  # Open Edit menu via Alt+E (SC_KEYMENU) or Alt+F then Right and inspect Line operations label
  [Q]::PostMessageW($main, 0x112, [IntPtr]0xF100, [IntPtr][int][char]'f') | Out-Null
  Start-Sleep -Milliseconds 300
  [Q]::PostMessageW($main, 0x100, [IntPtr]0x27, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 350
  $pop = [Q]::Top($p.Id, '#32768', [NullString]::Value)
  $foundZhLineOps = $false
  if ($pop -ne [IntPtr]::Zero) {
    $hm = [Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero) # MN_GETHMENU
    $cnt = [Z.NppU]::GetMenuItemCount($hm)
    for ($i = 0; $i -lt $cnt; $i++) {
      $sb = New-Object Text.StringBuilder 128
      [void][Z.NppU]::GetMenuStringW($hm, [uint32]$i, $sb, 128, 0x0400) # MF_BYPOSITION
      if ($sb.ToString() -eq '行操作(&O)') { $foundZhLineOps = $true }
    }
    [Q]::PostMessageW($main, 0x100, [IntPtr]0x1B, [IntPtr]::Zero) | Out-Null
    Start-Sleep -Milliseconds 150
  }
  Check 'zh-CN Edit > Line operations label present' $foundZhLineOps $true

  # 4. Enhanced Session Restore: caret/selection range + scroll offset
  Cmd $main $IDM_AUTOSAVE
  Start-Sleep -Milliseconds 250
  $many = (1..80 | ForEach-Object { "line_$_ token_match item" }) -join "`r`n"
  SetContent $e $many
  $idx40 = (Text $e).IndexOf('line_40')
  SetSel $e $idx40 ($idx40 + 7)
  $idx40saved = $idx40
  $curTop = [int][Q]::SendMessageW($e, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  $targetTop = 25
  [Q]::SendMessageW($e, $EM_LINESCROLL, [IntPtr]::Zero, [IntPtr]($targetTop - $curTop)) | Out-Null
  Start-Sleep -Milliseconds 200
  $savedTop = [int][Q]::SendMessageW($e, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'Scrolled before session save' ($savedTop -ge 20) $true

  # 4b. Tab switch preserves the scrolled viewport (bug #59): caret back on
  # line 1, scroll down, switch away and back; the top line must not jump
  # back to the caret.
  $IDM_NEW = 1; $IDM_NEXT_TAB = 12; $IDM_PREV_TAB = 13
  SetSel $e 0 0
  $curTop = [int][Q]::SendMessageW($e, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  [Q]::SendMessageW($e, $EM_LINESCROLL, [IntPtr]::Zero, [IntPtr](40 - $curTop)) | Out-Null
  Start-Sleep -Milliseconds 200
  $scrolledTop = [int][Q]::SendMessageW($e, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'Scrolled to line 40 with caret on line 1' ($scrolledTop -ge 35) $true
  Cmd $main $IDM_NEW
  Cmd $main $IDM_NEXT_TAB
  Start-Sleep -Milliseconds 300
  $eBack = [Q]::VisibleEdit($main)
  $backTop = [int][Q]::SendMessageW($eBack, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'Tab switch preserves scrolled top line' ($backTop -ge 35) $true
  Check 'Tab switch keeps caret on line 1' (Sel $eBack) '0-0'
  [Q]::SendMessageW($eBack, $EM_SETSEL, [IntPtr]$idx40saved, [IntPtr]($idx40saved + 7)) | Out-Null
  Start-Sleep -Milliseconds 150

  # Graceful close triggers flush_session on exit
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 600
} finally {
  if (!$p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
}

# Reopen and verify restored selection range & first visible line
$p2 = Start-Process $Exe -ArgumentList '--test-instance' -WindowStyle Hidden -PassThru
try {
  $main2 = Wait-Top $p2.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 400
  Show-Ghost $main2 952 607
  $e2 = [Q]::VisibleEdit($main2)
  $restoredSel = Sel $e2
  $restoredTop = [int][Q]::SendMessageW($e2, $EM_GETFIRSTVISIBLELINE, [IntPtr]::Zero, [IntPtr]::Zero)
  $wantSel = "$idx40-$($idx40 + 7)"
  Check 'Session restore preserves selection range' $restoredSel $wantSel
  Check 'Session restore preserves scroll offset' ($restoredTop -ge 20) $true
} finally {
  Stop-Process -Id $p2.Id -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 300
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  $sessDir = Join-Path $env:LOCALAPPDATA "RENotepad\session_$($env:RENOTEPAD_KEY -replace '[^A-Za-z0-9_-]', '_')"
  Remove-Item $sessDir -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
