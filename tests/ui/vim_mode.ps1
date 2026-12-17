# Hidden UI test for optional Vim modal editing (Issue #44):
# - Settings toggle + zh-CN menu label + registry persistence
# - Window-targeted WM_CHAR / WM_KEYDOWN to hidden EDIT HWND (never global SendKeys):
#   i -> insert text -> Esc -> o -> insert -> Esc -> dd -> u -> yy -> p -> v
# - Status bar mode indicator verification (zh-CN labels: 普通/插入/可视; this script forces iLanguage=2)
# - Dark & Light screenshot capture + programmatic status bar text contrast check
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"

Add-Type -Name VimWin -Namespace Z -MemberDefinition @'
  [DllImport("user32.dll", CharSet=CharSet.Unicode)]
  public static extern int GetMenuStringW(IntPtr hMenu, uint uIDItem, System.Text.StringBuilder lpString, int cchMax, uint flags);
  [DllImport("user32.dll")]
  public static extern uint GetMenuState(IntPtr hMenu, uint uId, uint uFlags);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)]
  public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string title);
'@

$script:failed = $false
$shotDir = Join-Path $env:TEMP 'renotepad-vim-mode-shots'
New-Item -ItemType Directory -Path $shotDir -Force | Out-Null
$shotDark = Join-Path $shotDir 'vim_mode_dark.png'
$shotLight = Join-Path $shotDir 'vim_mode_light.png'

function Send-Char($hwnd, [char]$ch) {
  [Q]::SendMessageW($hwnd, 0x0102, [IntPtr][int]$ch, [IntPtr]::Zero) | Out-Null
}
function Send-Key($hwnd, [int]$vk) {
  [Q]::SendMessageW($hwnd, 0x0100, [IntPtr]$vk, [IntPtr]::Zero) | Out-Null
}
function Status-Text($main) {
  $st = [Z.VimWin]::FindWindowExW($main, [IntPtr]::Zero, 'RENotepadStatus', [NullString]::Value)
  if ($st -eq [IntPtr]::Zero) { return '' }
  Text $st
}
function Check-Shot($path, $label) {
  $bmp = [System.Drawing.Bitmap]::FromFile($path)
  $w = $bmp.Width; $h = $bmp.Height
  # Inspect bottom 32px status bar left-side mode indicator area (x: 12..95, y: h-28..h-4)
  $bg = $bmp.GetPixel([int]($w * 0.5), $h - 16)
  $modeInk = 0
  for ($y = $h - 28; $y -lt $h - 4; $y++) {
    for ($x = 12; $x -lt 95; $x++) {
      $c = $bmp.GetPixel($x, $y)
      if ([Math]::Abs($c.R - $bg.R) + [Math]::Abs($c.G - $bg.G) + [Math]::Abs($c.B - $bg.B) -gt 40) {
        $modeInk++
      }
    }
  }
  $bmp.Dispose()
  Write-Host ("  shot=$label size={0}x{1} statusBg=({2},{3},{4}) modeInk=$modeInk" -f $w, $h, $bg.R, $bg.G, $bg.B)
  Check "$label screenshot has valid dimensions" ($w -gt 400 -and $h -gt 300) $true
  Check "$label status bar mode indicator renders crisp ink pixels" ($modeInk -gt 30) $true
}

try {
  New-Item -Path $TestKey -Force | Out-Null
  Set-ItemProperty -Path $TestKey -Name 'iLanguage' -Value 2 -Type DWord # zh-CN

  $p = Start-Process $Exe -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 350
  Show-Ghost $main

  # Verify zh-CN menu label & default unchecked
  [Q]::PostMessageW($main, 0x112, [IntPtr]0xF100, [IntPtr][int][char]'f') | Out-Null
  Start-Sleep -Milliseconds 350
  [Q]::PostMessageW($main, 0x100, [IntPtr]0x25, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 400
  $pop = [Q]::Top($p.Id, '#32768', [NullString]::Value)
  $hMenu = [Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero)
  $sb = New-Object System.Text.StringBuilder 256
  [Z.VimWin]::GetMenuStringW($hMenu, 94, $sb, 256, 0) | Out-Null
  $zhVimLabel = $sb.ToString()
  $stateOff = [Z.VimWin]::GetMenuState($hMenu, 93, 0)
  $stateVim = [Z.VimWin]::GetMenuState($hMenu, 94, 0)
  [Q]::PostMessageW($main, 0x100, [IntPtr]0x1B, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 150

  Check 'zh-CN modal submenu contains Vim item' ($zhVimLabel.Contains('Vim')) $true
  Check 'Modal editing Off defaults checked' (($stateOff -band 0x8) -ne 0) $true
  Check 'Modal editing Vim defaults unchecked' (($stateVim -band 0x8) -eq 0) $true
  Check 'Status bar hides mode indicator when disabled' (-not (Status-Text $main).Contains('普通')) $true

  # Enable Modal editing › Vim (IDM_MODAL_VIM = 94)
  Cmd $main 94
  Start-Sleep -Milliseconds 150
  Check 'Status bar displays zh NORMAL (普通) when enabled' (Status-Text $main).StartsWith('普通') $true

  $edit = [Q]::VisibleEdit($main)
  # i -> insert text -> Esc
  Send-Char $edit 'i'
  Check 'Status bar displays zh INSERT (插入) after i' (Status-Text $main).StartsWith('插入') $true
  foreach ($c in 'alpha line'.ToCharArray()) { Send-Char $edit $c }
  Send-Key $edit 0x1B
  Check 'Status bar returns to zh NORMAL (普通) after Esc' (Status-Text $main).StartsWith('普通') $true
  Check 'Inserted text present' (Text $edit) 'alpha line'

  # o -> insert second line -> Esc
  Send-Char $edit 'o'
  Check 'Status bar displays zh INSERT (插入) after o' (Status-Text $main).StartsWith('插入') $true
  foreach ($c in 'beta line'.ToCharArray()) { Send-Char $edit $c }
  Send-Key $edit 0x1B
  Check 'Two lines present after o + Esc' (Text $edit) "alpha line`r`nbeta line"

  # dd deletes second line; u restores it
  Send-Char $edit 'd'; Send-Char $edit 'd'
  Check 'dd deletes current line' (Text $edit) 'alpha line'
  Send-Char $edit 'u'
  Check 'u restores deleted line via Undo' (Text $edit) "alpha line`r`nbeta line"

  # yy + p duplicates current line below
  Send-Char $edit 'G'
  Send-Char $edit 'y'; Send-Char $edit 'y'
  Send-Char $edit 'p'
  Check 'yy + p duplicates line below' (Text $edit) "alpha line`r`nbeta line`r`nbeta line"

  # v enters VISUAL mode
  Send-Char $edit 'v'
  Check 'Status bar displays zh VISUAL (可视) after v' (Status-Text $main).StartsWith('可视') $true

  # Capture Dark mode screenshot (with VISUAL in status bar)
  Snap $main $shotDark
  Crop-ToFrame $main $shotDark
  Check-Shot $shotDark 'Dark'

  # Exit visual to NORMAL, switch to Light mode, capture Light screenshot
  Send-Key $edit 0x1B
  Cmd $main 44
  Start-Sleep -Milliseconds 250
  Check 'Status bar displays zh NORMAL (普通) in Light mode' (Status-Text $main).StartsWith('普通') $true
  Snap $main $shotLight
  Crop-ToFrame $main $shotLight
  Check-Shot $shotLight 'Light'

  # Close without saving (dismiss save prompt via Don't save) -> Settings::save() persists fVimMode=1
  # Actually undo/clear or save to temp file so WM_CLOSE exits cleanly without prompt
  $tmpOut = Join-Path $env:TEMP "renotepad_vim_persist_$([guid]::NewGuid().ToString('N').Substring(0,8)).txt"
  Set-Content $tmpOut 'clean'
  # Open a fresh clean window or just dismiss prompt: let's test persistence by sending WM_CLOSE and clicking Don't save (or opening a second clean instance? No, WM_CLOSE saves settings in WM_DESTROY/close!)
  # Let's check: Cmd 10 closes tab or we can use WM_CLOSE + click Don't Save (IDNO = 7)
  [Q]::PostMessageW($main, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 350
  $dlg = [Q]::Owned($p.Id, 'RENotepadDialog', $main)
  if ($dlg -ne [IntPtr]::Zero) {
    # Click Don't save button (IDNO = 7)
    [Q]::PostMessageW($dlg, 0x0111, [IntPtr]7, [IntPtr]::Zero) | Out-Null
  }
  $p.WaitForExit(3000) | Out-Null
  if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  Remove-Item $tmpOut -Force -ErrorAction SilentlyContinue
  $saved = (Get-ItemProperty -Path $TestKey -Name 'fVimMode' -ErrorAction SilentlyContinue).fVimMode
  Check 'fVimMode persisted as 1 in registry' $saved 1
} finally {
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}

if ($script:failed) { exit 1 }
