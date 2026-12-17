# End-to-end hidden-window UI tests for:
# 1) Toolbar Pin to Jump List button + Recent Jump List population (RENOTEPAD_PINS_TO).
# 2) Opacity slider dialog (live preview, Reset 100%, OK persistence, Cancel revert, zh-CN).
# 3) Split-screen right-click context menu ("Close this pane" / zh-CN) without losing unsaved tab text.
# Usage: pwsh tests/ui/ux_jumplist_opacity_split.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
. "$PSScriptRoot\jumplist.ps1"

Add-Type -Name UxHelp -Namespace Z -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool GetLayeredWindowAttributes(IntPtr h, out uint key, out byte alpha, out uint flags);
[DllImport("user32.dll")] public static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, int[] r);
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr m);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetMenuStringW(IntPtr m, uint id, System.Text.StringBuilder s, int max, uint flags);
[DllImport("user32.dll")] public static extern uint GetMenuItemID(IntPtr m, int pos);
[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr GetDC(IntPtr h);
[DllImport("user32.dll")] public static extern IntPtr ReleaseDC(IntPtr h, IntPtr dc);
[DllImport("gdi32.dll")] public static extern bool DeleteObject(IntPtr obj);
[DllImport("gdi32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr CreateFontW(int h, int w, int esc, int orient, int weight, uint italic, uint underline, uint strike, uint charset, uint precision, uint clip, uint quality, uint pitch, string face);
[DllImport("gdi32.dll")] public static extern IntPtr SelectObject(IntPtr dc, IntPtr obj);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int DrawTextW(IntPtr dc, string text, int count, int[] rect, uint flags);
public static int MeasureTextW(string face, int px, uint dpi, string text) {
  try {
    var f = CreateFontW(-(int)System.Math.Round(px * dpi / 96.0), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, face);
    if (f == IntPtr.Zero) return 0;
    var dc = GetDC(IntPtr.Zero);
    var old = SelectObject(dc, f);
    var r = new int[] { 0, 0, 0, 0 };
    DrawTextW(dc, text, -1, r, 0x0400 | 0x0000);
    SelectObject(dc, old);
    ReleaseDC(IntPtr.Zero, dc);
    DeleteObject(f);
    return r[2];
  } catch { return 0; }
}
delegate bool Cb(IntPtr h, IntPtr l);
public static IntPtr[] VisibleByClass(IntPtr main, string cls) {
  var list = new System.Collections.Generic.List<IntPtr>();
  EnumChildWindows(main, (h, l) => {
    var c = new System.Text.StringBuilder(64);
    GetClassNameW(h, c, 64);
    if (c.ToString() == cls && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0) list.Add(h);
    return true;
  }, IntPtr.Zero);
  return list.ToArray();
}
public static string[] MenuLabels(IntPtr hmenu) {
  int n = GetMenuItemCount(hmenu);
  var outList = new System.Collections.Generic.List<string>();
  for (int i = 0; i < n; i++) {
    var sb = new System.Text.StringBuilder(256);
    GetMenuStringW(hmenu, (uint)i, sb, 256, 0x0400);
    if (sb.Length > 0) outList.Add(sb.ToString());
  }
  return outList.ToArray();
}
'@

$script:failed = $false
$stamp = [guid]::NewGuid().ToString('N').Substring(0, 8)
$jlTo = "RENotepad.Test.UxPin.$stamp"
$dir = Join-Path ([IO.Path]::GetTempPath()) "renotepad-ux-$stamp"
New-Item -ItemType Directory $dir -Force | Out-Null
$mdFile = Join-Path $dir 'sample.md'
Set-Content $mdFile "# Sample`r`n`r`nHello from RE:Notepad"
$tracked = New-Object System.Collections.Generic.List[object]
function Track($proc) { if ($proc) { $tracked.Add($proc) }; return $proc }

$WM_SET_SLIDER = 0x800A # WM_APP + 10
$WM_GET_SLIDER = 0x800B # WM_APP + 11
$ID_SLIDER_RESET = 1001
$WS_EX_LAYERED = 0x00080000

try {
  # ------------------------------------------------------------------
  # 1. Opacity slider dialog: live preview, Reset (100%), OK, Cancel
  # ------------------------------------------------------------------
  $p = Track (Start-Process $Exe -WindowStyle Hidden -PassThru)
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  # Keep hidden (not Show-Ghost) so we can verify WS_EX_LAYERED cleanly on $main.

  # Open Opacity slider dialog (IDM_OPACITY_DIALOG = 92) asynchronously via PostMessageW
  [Q]::PostMessageW($main, 0x0111, [IntPtr]92, [IntPtr]::Zero) | Out-Null
  $dlg = Wait-Top $p.Id 'RENotepadDialog' 'Opacity'
  Check 'Opacity slider dialog opens in EN' ($dlg -ne [IntPtr]::Zero) $true
  Check 'Opacity slider starts at 100%' ([int][Q]::SendMessageW($dlg, $WM_GET_SLIDER, [IntPtr]::Zero, [IntPtr]::Zero)) 100

  # Move slider to 65% -> verify live preview alpha on main window
  $got65 = [int][Q]::SendMessageW($dlg, $WM_SET_SLIDER, [IntPtr]65, [IntPtr]::Zero)
  Check 'slider updates to 65%' $got65 65
  Start-Sleep -Milliseconds 100
  $ck = [uint32]0; $alpha = [byte]0; $fl = [uint32]0
  $hasAttr = [Z.UxHelp]::GetLayeredWindowAttributes($main, [ref]$ck, [ref]$alpha, [ref]$fl)
  $want65 = [byte][math]::Round(255 * 65 / 100.0)
  Check 'live preview sets main window alpha to ~65%' ($hasAttr -and [math]::Abs($alpha - $want65) -le 2) $true

  # Click Reset (100%) button -> stays open, removes WS_EX_LAYERED, slider = 100
  Cmd $dlg $ID_SLIDER_RESET
  Start-Sleep -Milliseconds 100
  Check 'Reset (100%) sets slider back to 100' ([int][Q]::SendMessageW($dlg, $WM_GET_SLIDER, [IntPtr]::Zero, [IntPtr]::Zero)) 100
  $exAfterReset = [Z.UxHelp]::GetWindowLongPtrW($main, -20).ToInt64()
  Check 'Reset (100%) removes WS_EX_LAYERED' (($exAfterReset -band $WS_EX_LAYERED) -eq 0) $true

  # Set to 72% and press OK (1) -> persists
  [Q]::SendMessageW($dlg, $WM_SET_SLIDER, [IntPtr]72, [IntPtr]::Zero) | Out-Null
  Cmd $dlg 1
  Start-Sleep -Milliseconds 250
  $hasAttr = [Z.UxHelp]::GetLayeredWindowAttributes($main, [ref]$ck, [ref]$alpha, [ref]$fl)
  $want72 = [byte][math]::Round(255 * 72 / 100.0)
  Check 'OK keeps 72% opacity on main window' ($hasAttr -and [math]::Abs($alpha - $want72) -le 2) $true

  # Reopen, slide to 45%, press Cancel (2) -> reverts to 72%
  [Q]::PostMessageW($main, 0x0111, [IntPtr]92, [IntPtr]::Zero) | Out-Null
  $dlg2 = Wait-Top $p.Id 'RENotepadDialog' 'Opacity'
  Check 'reopened slider starts at 72%' ([int][Q]::SendMessageW($dlg2, $WM_GET_SLIDER, [IntPtr]::Zero, [IntPtr]::Zero)) 72
  [Q]::SendMessageW($dlg2, $WM_SET_SLIDER, [IntPtr]45, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 100
  Cmd $dlg2 2
  Start-Sleep -Milliseconds 250
  $hasAttr = [Z.UxHelp]::GetLayeredWindowAttributes($main, [ref]$ck, [ref]$alpha, [ref]$fl)
  Check 'Cancel reverts main window opacity to 72%' ($hasAttr -and [math]::Abs($alpha - $want72) -le 2) $true

  # Switch to zh-CN (79) and verify localized Opacity dialog title
  Cmd $main 79
  [Q]::PostMessageW($main, 0x0111, [IntPtr]92, [IntPtr]::Zero) | Out-Null
  $zhTitle = "$([char]0x4E0D)$([char]0x900F)$([char]0x660E)$([char]0x5EA6)"
  $dlgZh = Wait-Top $p.Id 'RENotepadDialog' $zhTitle
  Check 'Opacity slider dialog opens with zh-CN title' ($dlgZh -ne [IntPtr]::Zero) $true
  Cmd $dlgZh 2
  Start-Sleep -Milliseconds 200

  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Check 'opacity window closes cleanly' ($p.WaitForExit(4000)) $true
  Check 'opacity 72% persisted to registry' ((Get-ItemProperty $TestKey).iOpacity) 72

  # ------------------------------------------------------------------
  # 2. Toolbar Pin button click on saved Markdown file -> Jump List PINNED
  # ------------------------------------------------------------------
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  $env:RENOTEPAD_PINS_TO = $jlTo
  [Pins.L]::Clear($jlTo); [Pins.L]::ClearRecent($jlTo)
  $p2 = Track (Start-Process $Exe -ArgumentList "`"$mdFile`"" -WindowStyle Hidden -PassThru)
  $main2 = Wait-Top $p2.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  Show-Ghost $main2 960 640
  Start-Sleep -Milliseconds 200

  # Compute Pin button center in client coords. The app's right-to-left chain
  # (src/chrome.rs layout) is Settings, SplitView (36), LineNumbers (36),
  # Preview (wide: 2*pad 10 + icon 16 + gap 8 + label), Pin (36). Pin sits
  # LEFT of Preview so Preview is never crowded out. Measure the Preview
  # label with the same GDI call the app uses (14px menu font, DrawTextW
  # DT_CALCRECT) instead of guessing its width, so this math tracks the app.
  $dpi = [Z.UxHelp]::GetDpiForWindow($main2)
  function Sc([int]$v) { [int][math]::Round($v * $dpi / 96.0) }
  $mr = New-Object int[] 4; [Z.UxHelp]::GetWindowRect($main2, $mr) | Out-Null
  $w = $mr[2] - $mr[0]
  $previewLabelW = [Z.UxHelp]::MeasureTextW('Segoe UI', 14, $dpi, 'Preview')
  $previewW = 2 * (Sc 10) + (Sc 16) + (Sc 8) + $previewLabelW
  # Pin right = Preview.left - gap; Preview right = LineNumbers.left - gap.
  $previewRight = $w - (Sc 44) - (Sc 8) - (Sc 36) - (Sc 8) - (Sc 36) - (Sc 8)
  $pinRight = $previewRight - $previewW - (Sc 8)
  $pinX = $pinRight - [int]((Sc 36) / 2)
  $pinY = (Sc 42) + [int]((Sc 32) / 2)
  $lp = [IntPtr](($pinY -shl 16) -bor ($pinX -band 0xFFFF))
  [Q]::SendMessageW($main2, 0x0201, [IntPtr]1, $lp) | Out-Null # WM_LBUTTONDOWN
  [Q]::SendMessageW($main2, 0x0202, [IntPtr]0, $lp) | Out-Null # WM_LBUTTONUP
  $deadline = (Get-Date).AddSeconds(10)
  while (([Pins.L]::Pinned($jlTo) | Where-Object { $_ -ieq $mdFile }).Count -lt 1 -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 200 }
  Check 'clicking toolbar Pin button pins active file to Jump List' (([Pins.L]::Pinned($jlTo) | Where-Object { $_ -ieq $mdFile }).Count -ge 1) $true

  # ------------------------------------------------------------------
  # 3. Split-screen right-click context menu: "Close this pane" (EN & zh-CN)
  # ------------------------------------------------------------------
  # Open 2 more tabs (total 3) with unsaved text, activate 3-pane Columns split
  Cmd $main2 1; Start-Sleep -Milliseconds 150
  Type-Text ([Q]::VisibleEdit($main2)) 'UNSAVED_TAB_TWO'
  Cmd $main2 1; Start-Sleep -Milliseconds 150
  Type-Text ([Q]::VisibleEdit($main2)) 'UNSAVED_TAB_THREE'
  Cmd $main2 83 # IDM_SPLIT_COLUMNS
  Start-Sleep -Milliseconds 250
  Cmd $main2 88 # IDM_SPLIT_ADD_PANE -> 3 panes
  Start-Sleep -Milliseconds 250
  $edits3 = [Z.UxHelp]::VisibleByClass($main2, 'Edit')
  Check '3-pane Columns split active' $edits3.Count 3

  # Trigger WM_CONTEXTMENU (0x007B, lParam = -1) on pane 2 in EN
  [Q]::PostMessageW($edits3[2], 0x007B, $edits3[2], [IntPtr](-1)) | Out-Null
  Start-Sleep -Milliseconds 350
  $pop = [Q]::Top($p2.Id, '#32768', [NullString]::Value)
  Check 'split pane context menu opens in EN' ($pop -ne [IntPtr]::Zero -and [Q]::IsWindowVisible($pop)) $true
  $hmenu = [Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero) # MN_GETHMENU
  $labels = [Z.UxHelp]::MenuLabels($hmenu)
  $plainLabels = ($labels -join '|').Replace('&', '')
  Check 'EN context menu keeps Cut/Copy/Paste/Select All' ($plainLabels -match 'Cut' -and $plainLabels -match 'Copy' -and $plainLabels -match 'Paste' -and $plainLabels -match 'Select all') $true
  Check 'EN context menu includes Close this pane' ($labels -contains 'Close this pane') $true
  # Invoke the last item ("Close this pane") via Up + Enter on the popup
  [Q]::PostMessageW($pop, 0x0100, [IntPtr]0x26, [IntPtr]::Zero) | Out-Null # VK_UP selects last item
  Start-Sleep -Milliseconds 100
  [Q]::PostMessageW($pop, 0x0100, [IntPtr]0x0D, [IntPtr]::Zero) | Out-Null # VK_RETURN
  Start-Sleep -Milliseconds 300
  $edits2 = [Z.UxHelp]::VisibleByClass($main2, 'Edit')
  Check 'Close this pane collapses 3 panes to 2' $edits2.Count 2

  # Switch to zh-CN (79), right-click pane 1, verify localized label and close to single pane
  Cmd $main2 79; Start-Sleep -Milliseconds 200
  $edits2 = [Z.UxHelp]::VisibleByClass($main2, 'Edit')
  [Q]::PostMessageW($edits2[1], 0x007B, $edits2[1], [IntPtr](-1)) | Out-Null
  Start-Sleep -Milliseconds 350
  $popZh = [Q]::Top($p2.Id, '#32768', [NullString]::Value)
  Check 'split pane context menu opens in zh-CN' ($popZh -ne [IntPtr]::Zero -and [Q]::IsWindowVisible($popZh)) $true
  $hmenuZh = [Q]::SendMessageW($popZh, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero)
  $labelsZh = [Z.UxHelp]::MenuLabels($hmenuZh)
  $zhClose = "$([char]0x5173)$([char]0x95ED)$([char]0x5F53)$([char]0x524D)$([char]0x5206)$([char]0x5C4F)"
  Check 'zh-CN context menu includes localized Close this pane' ($labelsZh -contains $zhClose) $true
  [Q]::PostMessageW($popZh, 0x0100, [IntPtr]0x26, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 100
  [Q]::PostMessageW($popZh, 0x0100, [IntPtr]0x0D, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 300
  $edits1 = [Z.UxHelp]::VisibleByClass($main2, 'Edit')
  Check 'Close this pane returns 2-pane split to single pane' $edits1.Count 1

  # Verify unsaved text in the remaining tabs is still intact (not closed!)
  $foundUnsaved = $false
  for ($t = 0; $t -lt 3; $t++) {
    $txt = Text ([Q]::VisibleEdit($main2))
    if ($txt -like '*UNSAVED_TAB_THREE*') { $foundUnsaved = $true }
    Cmd $main2 12; Start-Sleep -Milliseconds 100
  }
  Check 'closing split pane preserves unsaved tab content' $foundUnsaved $true
} finally {
  $env:RENOTEPAD_PINS_TO = $null
  foreach ($proc in $tracked) {
    if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
  }
  [Pins.L]::Clear($jlTo); [Pins.L]::ClearRecent($jlTo)
  $ad = Join-Path $env:APPDATA 'Microsoft\Windows\Recent\AutomaticDestinations'
  Remove-Item (Join-Path $ad "$([Pins.L]::FileName($jlTo)).automaticDestinations-ms") -ErrorAction SilentlyContinue
  Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
