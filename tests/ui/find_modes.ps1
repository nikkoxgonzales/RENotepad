# Hidden-window UI automation for upgraded Find/Replace dialog:
# - Extended mode (\r\n, \t) Replace All
# - Regex mode with capture groups + invalid regex error handling (no crash)
# - Count button & In-Selection bounds for Count and Replace All
# - Search history ComboBox persistence
# - zh-CN localization of Find/Replace dialog controls
# Usage: pwsh tests/ui/find_modes.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
$script:failed = $false

$IDM_FIND = 21
$IDM_REPLACE = 24
$IDM_LANG_ZH = 79

$IDC_FIND_TEXT = 1152
$IDC_REPLACE_TEXT = 1153
$IDC_MATCH_CASE = 1041
$IDC_IN_SELECTION = 1043
$IDC_DOT_NEWLINE = 1044
$IDC_MODE_NORMAL = 1060
$IDC_MODE_EXTENDED = 1061
$IDC_MODE_REGEX = 1062
$IDC_FIND_STATUS = 1063
$IDC_REPLACE_ALL = 1025
$IDC_COUNT = 1026
$IDCANCEL = 2
$LABEL_OFFSET = 100

$WM_SETTEXT = 0x000C
$BM_CLICK = 0x00F5
$CB_GETCOUNT = 0x0146
$EM_SETSEL = 0x00B1

function Set-Ctrl($dlg, $id, $val) {
  $h = [Q]::GetDlgItem($dlg, $id)
  [Q]::SendMessageW($h, $WM_SETTEXT, [IntPtr]::Zero, $val) | Out-Null
  # Notify dialog of edit change so buttons enable.
  $wp = [IntPtr](($id -band 0xFFFF) -bor (5 -shl 16)) # CBN_EDITCHANGE = 5
  [Q]::SendMessageW($dlg, $WM_COMMAND, $wp, $h) | Out-Null
  Start-Sleep -Milliseconds 80
}
function Click-Ctrl($dlg, $id) {
  $h = [Q]::GetDlgItem($dlg, $id)
  [Q]::SendMessageW($h, $BM_CLICK, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 120
}
function Ctrl-Text($dlg, $id) {
  $h = [Q]::GetDlgItem($dlg, $id)
  Title $h
}

$p = Start-Process $Exe -ArgumentList '--test-instance' -WindowStyle Hidden -PassThru
try {
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  $e = [Q]::VisibleEdit($main)

  # 1. Extended mode: replace "," with "\r\n\t"
  Type-Text $e 'one,two,three'
  Cmd $main $IDM_REPLACE
  $dlg = Wait-Top $p.Id '#32770' ([NullString]::Value)
  Check 'Replace dialog opens' ($dlg -ne [IntPtr]::Zero) $true

  Set-Ctrl $dlg $IDC_FIND_TEXT ','
  Set-Ctrl $dlg $IDC_REPLACE_TEXT '\r\n\t'
  Click-Ctrl $dlg $IDC_MODE_EXTENDED
  Click-Ctrl $dlg $IDC_COUNT
  Check 'Count reports 2 matches' (Ctrl-Text $dlg $IDC_FIND_STATUS) '2 matches'

  Click-Ctrl $dlg $IDC_REPLACE_ALL
  Check 'Extended Replace All inserts CRLF+Tab' (Text $e) "one`r`n`ttwo`r`n`tthree"
  Check 'Replace All reports count' (Ctrl-Text $dlg $IDC_FIND_STATUS) 'Replaced 2 occurrences'

  # 2. Search history populated in ComboBox
  $histCount = [int][Q]::SendMessageW([Q]::GetDlgItem($dlg, $IDC_FIND_TEXT), $CB_GETCOUNT, [IntPtr]::Zero, [IntPtr]::Zero)
  Check 'Find history has entries' ($histCount -ge 1) $true

  # 3. Regex mode with capture group + invalid regex error handling
  [Q]::SendMessageW($e, $EM_SETSEL, [IntPtr]0, [IntPtr]-1) | Out-Null
  Type-Text $e "item=10`r`nitem=20`r`nitem=30"
  Click-Ctrl $dlg $IDC_MODE_REGEX
  Set-Ctrl $dlg $IDC_FIND_TEXT '[bad('
  Click-Ctrl $dlg $IDC_COUNT
  Check 'Invalid regex shows error without crash' ((Ctrl-Text $dlg $IDC_FIND_STATUS).StartsWith('Invalid regex:')) $true

  Set-Ctrl $dlg $IDC_FIND_TEXT 'item=(\d+)'
  Set-Ctrl $dlg $IDC_REPLACE_TEXT 'val:$1'
  Click-Ctrl $dlg $IDC_COUNT
  Check 'Regex count finds 3 matches' (Ctrl-Text $dlg $IDC_FIND_STATUS) '3 matches'

  # 4. In-Selection bounds: select only line 2 ("item=20")
  $doc = Text $e
  $s2 = $doc.IndexOf('item=20')
  [Q]::SendMessageW($e, $EM_SETSEL, [IntPtr]$s2, [IntPtr]($s2 + 7)) | Out-Null
  Click-Ctrl $dlg $IDC_IN_SELECTION
  Click-Ctrl $dlg $IDC_COUNT
  Check 'In-Selection count finds only 1 match' (Ctrl-Text $dlg $IDC_FIND_STATUS) '1 match'

  Click-Ctrl $dlg $IDC_REPLACE_ALL
  Check 'In-Selection Replace All only edits selection' (Text $e) "item=10`r`nval:20`r`nitem=30"

  # Close dialog, switch to zh-CN, reopen Replace dialog and verify localized labels
  Click-Ctrl $dlg $IDCANCEL
  Start-Sleep -Milliseconds 200
  Cmd $main $IDM_LANG_ZH
  Start-Sleep -Milliseconds 300
  Cmd $main $IDM_REPLACE
  $dlgZh = Wait-Top $p.Id '#32770' ([NullString]::Value)
  Check 'zh-CN Replace dialog opens' ($dlgZh -ne [IntPtr]::Zero) $true
  Check 'zh-CN dialog title' (Title $dlgZh) '替换'
  Check 'zh-CN Count button' (Ctrl-Text $dlgZh $IDC_COUNT) '计数(&O)'
  Check 'zh-CN In-Selection label' (Ctrl-Text $dlgZh ($IDC_IN_SELECTION + $LABEL_OFFSET)) '在选区中(&S)'
  Check 'zh-CN Regex mode label' (Ctrl-Text $dlgZh ($IDC_MODE_REGEX + $LABEL_OFFSET)) '正则表达式(&E)'
  Check 'zh-CN Dot-newline label' (Ctrl-Text $dlgZh ($IDC_DOT_NEWLINE + $LABEL_OFFSET)) '. 匹配换行符(&W)'

  Set-Ctrl $dlgZh $IDC_FIND_TEXT 'item=(\d+)'
  Click-Ctrl $dlgZh $IDC_IN_SELECTION # uncheck In Selection
  Click-Ctrl $dlgZh $IDC_COUNT
  Check 'zh-CN Count output' (Ctrl-Text $dlgZh $IDC_FIND_STATUS) '2 个匹配'
} finally {
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 200
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
