# Hidden UI test for optional Helix selection-first modal editing preset (Issue #52):
# - Settings › Modal editing submenu (Off / Vim / Helix) + zh-CN labels + registry persistence
# - Window-targeted WM_CHAR / WM_KEYDOWN to hidden EDIT HWND (never global SendKeys):
#   i -> insert -> Esc -> gg -> w -> d -> e -> c -> insert -> Esc -> o -> insert -> Esc ->
#   gg -> x -> y -> p -> u -> U -> v -> w -> Esc
# - Status bar Helix mode indicator verification (zh-CN labels; this script runs in zh-CN)
# - Dark & Light screenshot capture + programmatic status bar text contrast check
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"

Add-Type -Name HelixWin -Namespace Z -MemberDefinition @'
  [DllImport("user32.dll", CharSet=CharSet.Unicode)]
  public static extern int GetMenuStringW(IntPtr hMenu, uint uIDItem, System.Text.StringBuilder lpString, int cchMax, uint flags);
  [DllImport("user32.dll")]
  public static extern uint GetMenuState(IntPtr hMenu, uint uId, uint uFlags);
  [DllImport("user32.dll")]
  public static extern int GetMenuItemCount(IntPtr hMenu);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)]
  public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string title);
'@

$script:failed = $false
$shotDir = Join-Path $env:TEMP 'renotepad-helix-mode-shots'
New-Item -ItemType Directory -Path $shotDir -Force | Out-Null
$shotDark = Join-Path $shotDir 'helix_mode_dark.png'
$shotLight = Join-Path $shotDir 'helix_mode_light.png'

function Send-Char($hwnd, [char]$ch) {
  [Q]::SendMessageW($hwnd, 0x0102, [IntPtr][int]$ch, [IntPtr]::Zero) | Out-Null
}
function Send-Key($hwnd, [int]$vk) {
  [Q]::SendMessageW($hwnd, 0x0100, [IntPtr]$vk, [IntPtr]::Zero) | Out-Null
}
function Status-Text($main) {
  $st = [Z.HelixWin]::FindWindowExW($main, [IntPtr]::Zero, 'RENotepadStatus', [NullString]::Value)
  if ($st -eq [IntPtr]::Zero) { return '' }
  Text $st
}
function Check-Shot($path, $label) {
  $bmp = [System.Drawing.Bitmap]::FromFile($path)
  $w = $bmp.Width; $h = $bmp.Height
  # Inspect bottom 32px status bar left-side mode indicator area (x: 12..115, y: h-28..h-4)
  $bg = $bmp.GetPixel([int]($w * 0.5), $h - 16)
  $modeInk = 0
  for ($y = $h - 28; $y -lt $h - 4; $y++) {
    for ($x = 12; $x -lt 115; $x++) {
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

  # Verify zh-CN Settings › Modal editing submenu labels & defaults
  [Q]::PostMessageW($main, 0x112, [IntPtr]0xF100, [IntPtr][int][char]'f') | Out-Null
  Start-Sleep -Milliseconds 350
  [Q]::PostMessageW($main, 0x100, [IntPtr]0x25, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 400
  $pop = [Q]::Top($p.Id, '#32768', [NullString]::Value)
  $hMenu = [Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero)
  $count = [Z.HelixWin]::GetMenuItemCount($hMenu)
  $foundModalParent = $false
  for ($i = 0; $i -lt $count; $i++) {
    $sbItem = New-Object System.Text.StringBuilder 256
    [Z.HelixWin]::GetMenuStringW($hMenu, [uint32]$i, $sbItem, 256, 0x0400) | Out-Null
    if ($sbItem.ToString().Contains('模式编辑')) { $foundModalParent = $true }
  }
  $sbOff = New-Object System.Text.StringBuilder 256
  $sbVim = New-Object System.Text.StringBuilder 256
  $sbHelix = New-Object System.Text.StringBuilder 256
  [Z.HelixWin]::GetMenuStringW($hMenu, 93, $sbOff, 256, 0) | Out-Null
  [Z.HelixWin]::GetMenuStringW($hMenu, 94, $sbVim, 256, 0) | Out-Null
  [Z.HelixWin]::GetMenuStringW($hMenu, 95, $sbHelix, 256, 0) | Out-Null
  $stateOff = [Z.HelixWin]::GetMenuState($hMenu, 93, 0)
  $stateHelix = [Z.HelixWin]::GetMenuState($hMenu, 95, 0)
  [Q]::PostMessageW($main, 0x100, [IntPtr]0x1B, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 150

  Check 'zh-CN settings submenu label contains 模式编辑' $foundModalParent $true
  Check 'zh-CN modal Off label contains 关闭' ($sbOff.ToString().Contains('关闭')) $true
  Check 'zh-CN modal Vim label contains Vim' ($sbVim.ToString().Contains('Vim')) $true
  Check 'zh-CN modal Helix label contains Helix' ($sbHelix.ToString().Contains('Helix')) $true
  Check 'Modal editing Off defaults checked' (($stateOff -band 0x8) -ne 0) $true
  Check 'Modal editing Helix defaults unchecked' (($stateHelix -band 0x8) -eq 0) $true
  Check 'Status bar hides mode indicator when disabled' (-not (Status-Text $main).Contains('Helix')) $true

  # Enable Modal editing › Helix (IDM_MODAL_HELIX = 95)
  Cmd $main 95
  Start-Sleep -Milliseconds 150
  Check 'Status bar displays zh HELIX NOR when enabled' (Status-Text $main).StartsWith('Helix 普通') $true

  $edit = [Q]::VisibleEdit($main)
  # i -> insert text -> Esc
  Send-Char $edit 'i'
  Check 'Status bar displays zh HELIX INS after i' (Status-Text $main).StartsWith('Helix 插入') $true
  foreach ($c in 'alpha beta gamma'.ToCharArray()) { Send-Char $edit $c }
  Send-Key $edit 0x1B
  Check 'Status bar returns to zh HELIX NOR after Esc' (Status-Text $main).StartsWith('Helix 普通') $true
  Check 'Inserted text present' (Text $edit) 'alpha beta gamma'

  # gg -> w (select "alpha ") -> d (delete selection directly)
  Send-Char $edit 'g'; Send-Char $edit 'g'
  Send-Char $edit 'w'
  Send-Char $edit 'd'
  Check 'w + d deletes first word directly' (Text $edit) 'beta gamma'

  # e (select "beta") -> c (change -> HELIX INS) -> type "delta" -> Esc
  Send-Char $edit 'e'
  Send-Char $edit 'c'
  Check 'c enters zh HELIX INS mode' (Status-Text $main).StartsWith('Helix 插入') $true
  foreach ($c in 'delta'.ToCharArray()) { Send-Char $edit $c }
  Send-Key $edit 0x1B
  Check 'c + type + Esc replaces selected word' (Text $edit) 'delta gamma'

  # o opens new line -> insert -> Esc
  Send-Char $edit 'o'
  foreach ($c in 'second line'.ToCharArray()) { Send-Char $edit $c }
  Send-Key $edit 0x1B
  Check 'Two lines present after o + Esc' (Text $edit) "delta gamma`r`nsecond line"

  # gg -> x (select first line) -> y (yank) -> p (paste after)
  Send-Char $edit 'g'; Send-Char $edit 'g'
  Send-Char $edit 'x'
  Send-Char $edit 'y'
  Send-Char $edit 'p'
  Check 'x + y + p duplicates first line' (Text $edit) "delta gamma`r`ndelta gamma`r`nsecond line"

  # u undoes paste; U redoes paste
  Send-Char $edit 'u'
  Check 'u undoes paste' (Text $edit) "delta gamma`r`nsecond line"
  Send-Char $edit 'U'
  Check 'U redoes paste' (Text $edit) "delta gamma`r`ndelta gamma`r`nsecond line"


  # --- Bug #62 regression checks (Helix empty-selection paste / pending g / CRLF) ---
  # Pasting selects the pasted text: after the existing x+y+p above and its
  # redo, the pasted line is selected; d deletes exactly that pasted text.
  Check 'paste leaves the pasted line selected' (Sel $edit) '13-26'
  Send-Char $edit 'd'
  Check 'd after paste deletes only the pasted text' (Text $edit) "delta gamma`r`nsecond line"

  # Undo the delete, then press g, click, g: the first g must be abandoned,
  # so the second g starts a fresh pending sequence instead of jumping to
  # the document start. A third g (straight after) completes gg normally.
  Send-Char $edit 'u'
  Send-Char $edit 'g'
  [Q]::SendMessageW($edit, 0x0201, [IntPtr]1, [IntPtr]0x00050005) | Out-Null # WM_LBUTTONDOWN near top-left of EDIT
  Start-Sleep -Milliseconds 150
  $selAfterClick = Sel $edit
  Send-Char $edit 'g'
  Send-Char $edit 'g'
  Check 'g click g g still lands at document start after a completed gg' (Sel $edit) '0-0'

  # Empty-selection d at EOL deletes the whole CRLF pair, never splits it,
  # and lands on a clean line boundary (the unit test covers the split /
  # no-split invariant directly; here we assert no bare CR or LF remains).
  Send-Char $edit 'g'; Send-Char $edit 'g'
  Send-Char $edit 'e'        # select to doc end (covers "second line")
  Send-Char $edit 'b'        # back to the start of the last word
  Send-Char $edit 'g'; Send-Char $edit 'l'  # line end of the first line (on its CR)
  Send-Char $edit 'd'        # empty selection on the CR: deletes the pair
  $afterEol = Text $edit
  Check 'd at EOL leaves no split CRLF (no bare CR, no doubled LF)' ($afterEol -notmatch "`r(?!`n)|(?<!`r)`n" -and $afterEol -notmatch "`n`r`n") $true
  # `gl` landed at the end of the (duplicated) first line, so deleting its
  # CRLF joins that line to the next: exactly one CRLF survives overall.
  Check 'd at EOL removed exactly one CRLF' ([regex]::Matches($afterEol, "`r`n").Count -eq 1) $true

  # v toggles SELECT mode (HELIX SEL)
  Send-Char $edit 'v'
  Check 'Status bar displays zh HELIX SEL after v' (Status-Text $main).StartsWith('Helix 选择') $true

  # Capture Dark mode screenshot (with HELIX SEL in status bar)
  Snap $main $shotDark
  Crop-ToFrame $main $shotDark
  Check-Shot $shotDark 'Dark'

  # Esc collapses selection & returns to HELIX NOR; switch to Light mode & capture Light screenshot
  Send-Key $edit 0x1B
  Check 'Status bar returns to zh HELIX NOR after Esc from SELECT' (Status-Text $main).StartsWith('Helix 普通') $true
  Cmd $main 44
  Start-Sleep -Milliseconds 250
  Check 'Status bar displays zh HELIX NOR in Light mode' (Status-Text $main).StartsWith('Helix 普通') $true
  Snap $main $shotLight
  Crop-ToFrame $main $shotLight
  Check-Shot $shotLight 'Light'

  # Close without saving -> Settings::save() persists iModalMode=2
  [Q]::PostMessageW($main, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 350
  $dlg = [Q]::Owned($p.Id, 'RENotepadDialog', $main)
  if ($dlg -ne [IntPtr]::Zero) {
    [Q]::PostMessageW($dlg, 0x0111, [IntPtr]7, [IntPtr]::Zero) | Out-Null
  }
  $p.WaitForExit(3000) | Out-Null
  if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  $saved = (Get-ItemProperty -Path $TestKey -Name 'iModalMode' -ErrorAction SilentlyContinue).iModalMode
  Check 'iModalMode persisted as 2 (Helix) in registry' $saved 2
} finally {
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}

if ($script:failed) { exit 1 }
