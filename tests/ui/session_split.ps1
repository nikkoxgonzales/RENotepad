# The session brings back a split: the layout, the file of each pane, the active pane,
# the widths, text that nobody saved, and the split of one file and of a Markdown page.
# And the session of v0.28.0 comes back in this version: with -Old (the folder with
# RENotepad-0.28.0-portable.zip) the real v0.28.0 writes it, else a copy of its format.
# Usage: pwsh tests/ui/session_split.ps1 [-Exe target\release\RENotepad.exe] [-Old dir]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$Old = 'none')
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe -Old $Old; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"

function Layout { ((Editors) | ForEach-Object { "$(((Text $_) -split "`r`n")[0]) @ $(([W]::Rect($main, $_)) -join ',')" }) -join ' | ' }
function Fresh { Remove-Item $TestKey, $SessionRoot -Recurse -Force -ErrorAction SilentlyContinue; Set-Setting fAutosave 1; Set-Setting iLanguage 1 }
try {
  $f = 'one', 'two', 'three' | ForEach-Object { File "$_.txt" ("file $_`r`n" * 150) }
  Fresh; Start-App $f 1400 800
  Cmd $main 87; Start-Sleep -Milliseconds 300 # main pane and stack
  Check 'three panes' (Editors).Count 3
  # Drag the handle beside the first pane.
  $r = [W]::Rect($main, (Editors)[0]); $x = $r[2] + 3; $y = [int](($r[1] + $r[3]) / 2)
  foreach ($m in @(0x201, 0), @(0x200, -150), @(0x202, -150)) { [Q]::PostMessageW($main, $m[0], [IntPtr][int]($m[0] -ne 0x202), [IntPtr](($y -shl 16) -bor ($x + $m[1]))) | Out-Null; Start-Sleep -Milliseconds 100 }
  Start-Sleep -Milliseconds 300
  $w = [W]::Rect($main, (Editors)[0]); Check "the handle moves the pane ($($r[2]), then $($w[2]))" ([Math]::Abs($r[2] - 150 - $w[2]) -lt 12) $true
  $e = [IntPtr](Tab 4 1); foreach ($m in 0x201, 0x202) { [Q]::PostMessageW($e, $m, [IntPtr][int]($m -eq 0x201), [IntPtr]0x100040) | Out-Null }; Start-Sleep -Milliseconds 300
  Check 'a click makes the second tab active' (Tab 0) 1
  Msg $e 0xB1 0 0 | Out-Null; Type-Text $e "draft in a pane`r`n"
  $was = Layout; $tab = Tab 0
  Start-Sleep -Seconds 3; Stop-App -Kill # a crash
  Start-App @() 1400 800
  Check 'after a crash the split is as it was' (Layout) $was
  Check 'with the same active tab' (Tab 0) $tab
  Check 'the file on the disk has no draft' ([IO.File]::ReadAllText($f[1])).StartsWith('file two') $true
  Start-Sleep -Seconds 3; Stop-App; Start-App @() 1400 800
  Check 'and again after a normal close' (Layout) $was
  Stop-App -Kill

  # A pane whose file is gone.
  Fresh; Start-App $f 1400 800; Cmd $main 87; Start-Sleep -Seconds 3; Stop-App -Kill
  Remove-Item $f[2]; Start-App @() 1400 800
  Check 'a file that is gone: the other two come back' "$(Tab 3) $((Editors).Count)" '2 2'
  Check 'no pane covers another' (Overlap @((Editors) | ForEach-Object { , [W]::Rect($main, $_) })) 'none'
  Stop-App -Kill

  foreach ($m in @(81, 'one file in two panes', '2 0'), @(80, 'the live Markdown split', '1 1')) {
    Fresh; Start-App (File 'page.md' ("# Page`r`n`r`ntext`r`n" * 40)) 1400 800; Cmd $main $m[0]; Start-Sleep -Seconds 3; Stop-App -Kill
    Start-App @() 1400 800; Start-Sleep -Milliseconds 500
    Check "$($m[1]) comes back" "$((Editors).Count) $((Kids 'RICHEDIT50W').Count)" $m[2]
    Stop-App -Kill
  }

  # The session of v0.28.0.
  Fresh
  if ($Old -ne 'none') {
    Expand-Archive (Join-Path $Old 'RENotepad-0.28.0-portable.zip') (Join-Path $Dir 'old')
    $exe28 = (Get-ChildItem (Join-Path $Dir 'old') -Recurse -Filter RENotepad.exe)[0].FullName
    Start-App $f[0], $f[1] 1000 700 $exe28
    Msg (Editor) 0xB1 900 905 | Out-Null; Msg (Editor) 0xB6 0 40 | Out-Null
    Cmd $main 1; Type-Text (Editor) "text of v0.28.0 $([char]0x65E5)"
    Cmd $main 13; Start-Sleep -Seconds 3; Stop-App -Kill
  } else {
    $d = Join-Path $SessionRoot 'p999999'; New-Item -ItemType Directory -Force $d | Out-Null
    [IO.File]::WriteAllText((Join-Path $d 'tab_3.utf8'), "text of v0.28.0 $([char]0x65E5)")
    $path = { param($x) $x.Replace('\', '\\') }
    [IO.File]::WriteAllText((Join-Path $d 'session.dat'), "RENOTEPAD_SESSION_V1`nactive=1`ntab`t1`tutf8`t0`t0`t`t$(& $path $f[0])`t0`t0`t`ntab`t2`tutf8`t0`t900`t`t$(& $path $f[1])`t905`t40`t`ntab`t3`tutf8`t1`t0`ttab_3.utf8`t`t0`t0`t`n")
  }
  $file = (Get-ChildItem $SessionRoot -Recurse -Filter session.dat)[0]
  Check 'v0.28.0 has no zoom and no split in its file' (@(Get-Content $file.FullName | Where-Object { ($_ -like 'tab*' -and ($_ -split "`t").Count -gt 10) -or $_ -like 'split*' }).Count) 0
  Start-App @() 1000 700
  Check 'v0.28.0: three tabs' (Tab 3) 3
  Check 'v0.28.0: the active tab' (Title $main) 'two.txt - RENotepad'
  Check 'v0.28.0: its selection' (Sel (Editor)) '900-905'
  Check 'v0.28.0: its scroll position' (Top-Line (Editor)) 40
  Check 'v0.28.0: the zoom is 100 %' (Zoom) 100
  Check 'v0.28.0: the text that nobody saved' (Text ([IntPtr](Tab 4 2))) "text of v0.28.0 $([char]0x65E5)"
  Check 'v0.28.0: no split' (Editors).Count 1
} finally { Clean-Up }
if ($script:failed) { exit 1 }
