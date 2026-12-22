# End-to-end hidden-window UI tests for:
# 1) Toolbar Pin to Jump List button + Recent Jump List population (RENOTEPAD_PINS_TO).
#    A second click unpins; the File menu item says Pin or Unpin; a pin added or
#    removed outside the app shows after the window becomes active again.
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
[DllImport("user32.dll")] public static extern bool GetMenuItemRect(IntPtr hMenu, uint id, int[] rc);
[DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr h, int[] pt);
[DllImport("user32.dll")] public static extern bool OpenClipboard(IntPtr h);
[DllImport("user32.dll")] public static extern bool CloseClipboard();
[DllImport("user32.dll")] public static extern bool EmptyClipboard();
[DllImport("user32.dll")] public static extern IntPtr SetClipboardData(uint fmt, IntPtr hData);
[DllImport("kernel32.dll")] public static extern IntPtr GlobalAlloc(uint flags, UIntPtr bytes);
[DllImport("kernel32.dll")] public static extern IntPtr GlobalLock(IntPtr h);
[DllImport("kernel32.dll")] public static extern bool GlobalUnlock(IntPtr h);
public static void SetClipText(string s) {
  if (!OpenClipboard(IntPtr.Zero)) return;
  EmptyClipboard();
  var bytes = System.Text.Encoding.Unicode.GetBytes(s + "\0");
  IntPtr h = GlobalAlloc(0x0002, (UIntPtr)bytes.Length);
  IntPtr p = GlobalLock(h);
  System.Runtime.InteropServices.Marshal.Copy(bytes, 0, p, bytes.Length);
  GlobalUnlock(h);
  SetClipboardData(13, h);
  CloseClipboard();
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

  # The File menu item follows the state: Pin, or Unpin when pinned.
  function FileMenuLabels {
    [Q]::PostMessageW($main2, 0x112, [IntPtr]0xF100, [IntPtr][int][char]'f') | Out-Null # SC_KEYMENU, Alt+F
    Start-Sleep -Milliseconds 400
    $pop = [Q]::Top($p2.Id, '#32768', [NullString]::Value)
    $labels = @()
    if ($pop -ne [IntPtr]::Zero) { $labels = [Z.UxHelp]::MenuLabels([Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero)) }
    [Q]::PostMessageW($main2, 0x100, [IntPtr]0x1B, [IntPtr]::Zero) | Out-Null # Escape
    Start-Sleep -Milliseconds 150
    [Q]::PostMessageW($main2, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_CANCELMODE
    Start-Sleep -Milliseconds 200
    $labels
  }
  function PinnedNow { @([Pins.L]::Pinned($jlTo) | Where-Object { $_ -ieq $mdFile }).Count -ge 1 }
  Start-Sleep -Milliseconds 300
  Check 'File menu says Unpin when the file is pinned' ((FileMenuLabels) -contains 'Unpin from &jump list') $true

  # Second click on the same button unpins (issue #116).
  [Q]::SendMessageW($main2, 0x0201, [IntPtr]1, $lp) | Out-Null
  [Q]::SendMessageW($main2, 0x0202, [IntPtr]0, $lp) | Out-Null
  $deadline = (Get-Date).AddSeconds(10)
  while ((PinnedNow) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 200 }
  Check 'second click on toolbar Pin button unpins the file' (PinnedNow) $false
  Start-Sleep -Milliseconds 300
  Check 'File menu says Pin after unpin' ((FileMenuLabels) -contains 'Pin to &jump list') $true

  # File > Pin (IDM_PIN = 52) toggles too: pin, then unpin.
  Cmd $main2 52
  $deadline = (Get-Date).AddSeconds(10); while (-not (PinnedNow) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 200 }
  Check 'File > Pin to jump list pins' (PinnedNow) $true
  Start-Sleep -Milliseconds 300
  Cmd $main2 52
  $deadline = (Get-Date).AddSeconds(10); while ((PinnedNow) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 200 }
  Check 'File > Unpin from jump list unpins' (PinnedNow) $false

  # A pin made on the taskbar (outside the app) shows after activation.
  [Pins.L]::Pin($jlTo, $mdFile)
  Start-Sleep -Milliseconds 2200 # past the 2 s gap between two reads
  [Q]::SendMessageW($main2, 0x0006, [IntPtr]1, [IntPtr]::Zero) | Out-Null # WM_ACTIVATE, WA_ACTIVE
  $deadline = (Get-Date).AddSeconds(10)
  while (-not ((FileMenuLabels) -contains 'Unpin from &jump list') -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 300 }
  Check 'activation picks up a pin made on the taskbar' ((FileMenuLabels) -contains 'Unpin from &jump list') $true
  # And an unpin made outside the app.
  [Pins.L]::Clear($jlTo)
  Start-Sleep -Milliseconds 2200
  [Q]::SendMessageW($main2, 0x0006, [IntPtr]1, [IntPtr]::Zero) | Out-Null
  $deadline = (Get-Date).AddSeconds(10)
  while (-not ((FileMenuLabels) -contains 'Pin to &jump list') -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 300 }
  Check 'activation picks up an unpin made on the taskbar' ((FileMenuLabels) -contains 'Pin to &jump list') $true
  Check 'throwaway jump list ends with no pins' (@([Pins.L]::Pinned($jlTo)).Count) 0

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

  # ------------------------------------------------------------------
  # 4. Split pane context menu edits stay in sync with shadow/undo (#58/#63).
  # Paste/Cut/Delete/Undo from a pane's context menu must go through App
  # capture/undo, so the pane doc's shadow, undo history and modified flag
  # move with the control text. A raw message to an inactive pane desyncs
  # all three: the title stays clean and Undo has nothing to undo.
  # Fresh process: a 2-tab Columns split, right pane = second tab.
  # ------------------------------------------------------------------
  $fa = Join-Path $dir 'ctx-a.txt'; $fb = Join-Path $dir 'ctx-b.txt'
  [IO.File]::WriteAllText($fa, "ALPHA_BASE`r`n")
  [IO.File]::WriteAllText($fb, "BRAVO_ORIGINAL`r`n")
  $p3 = Track (Start-Process $Exe -ArgumentList "`"$fa`" `"$fb`"" -WindowStyle Hidden -PassThru)
  $main3 = Wait-Top $p3.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 400
  Show-Ghost $main3 1100 700
  Cmd $main3 83; Start-Sleep -Milliseconds 300 # IDM_SPLIT_COLUMNS
  function VisEdits($m) { [Z.UxHelp]::VisibleByClass($m, 'Edit') }
  function ByX($m) { VisEdits $m | Sort-Object { $r = New-Object int[] 4; [Z.UxHelp]::GetWindowRect($_, $r) | Out-Null; $r[0] } }
  function RightPane($m) { (ByX $m)[-1] }
  function LeftPane($m) { (ByX $m)[0] }
  # Invoke a context menu item by posting Up/Down + Enter to the popup: a
  # SendMessage from this thread blocks against the modal menu loop.
  function CtxCmd($proc, $target, $ups) {
    [Q]::PostMessageW($target, 0x007B, $target, [IntPtr](-1)) | Out-Null
    Start-Sleep -Milliseconds 350
    $pop = [Q]::Top($proc.Id, '#32768', [NullString]::Value)
    if ($pop -eq [IntPtr]::Zero) { return $false }
    for ($i = 0; $i -lt $ups; $i++) { [Q]::PostMessageW($pop, 0x0100, [IntPtr]0x26, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 60 }
    [Q]::PostMessageW($pop, 0x0100, [IntPtr]0x0D, [IntPtr]::Zero) | Out-Null
    Start-Sleep -Milliseconds 400
    return $true
  }
  # Menu order: Undo, -, Cut, Copy, Paste, Delete, -, Select all, -, Close this pane.
  # Up-steps from no selection land on: 1=Close,2=Select all,3=Delete,4=Paste,5=Copy,6=Cut,7=Undo.
  $rp = RightPane $main3
  $beforeRp = Text $rp
  Check 'ctx sync setup: right pane is not the active tab' ($beforeRp -notmatch 'BRAVO_ORIGINAL') $true
  [Z.UxHelp]::SetClipText('CTX_PASTED_77')
  $nR = [int][Q]::SendMessageW($rp, 0x0E, [IntPtr]::Zero, [IntPtr]::Zero)
  [Q]::SendMessageW($rp, 0xB1, [IntPtr]$nR, [IntPtr]$nR) | Out-Null
  CtxCmd $p3 $rp 4 | Out-Null # Paste
  Check 'paste via secondary pane ctx menu lands in that pane' ((Text $rp) -match 'CTX_PASTED_77') $true
  Check 'paste via ctx menu marks the pane tab modified' ((Title $main3).StartsWith('*')) $true
  CtxCmd $p3 $rp 7 | Out-Null # Undo
  Check 'undo via ctx menu removes the paste' ((Text $rp) -notmatch 'CTX_PASTED_77') $true
  Check 'undo via ctx menu restores pre-paste text' ((Text $rp) -eq $beforeRp) $true
  Check 'undo via ctx menu clears modified flag at save point' ((Title $main3).StartsWith('*')) $false
  # Seed the pane, then exercise Delete/Cut from its context menu.
  Type-Text $rp 'CTX_SEED_55'
  $at = (Text $rp).IndexOf('CTX_') # the pane holds its file's text before the seed
  [Q]::SendMessageW($rp, 0xB1, [IntPtr]$at, [IntPtr]($at + 4)) | Out-Null
  CtxCmd $p3 $rp 3 | Out-Null # Delete
  Check 'delete via ctx menu removes selection' ((Text $rp) -notmatch 'CTX_') $true
  CtxCmd $p3 $rp 7 | Out-Null # Undo
  Check 'undo restores deleted text' ((Text $rp) -match 'CTX_SEED_55') $true
  [Q]::SendMessageW($rp, 0xB1, [IntPtr]0, [IntPtr](-1)) | Out-Null
  CtxCmd $p3 $rp 6 | Out-Null # Cut
  Check 'cut via ctx menu empties pane' ((Text $rp).Trim()) ''
  CtxCmd $p3 $rp 7 | Out-Null # Undo
  Check 'undo restores cut text' ((Text $rp) -match 'CTX_SEED_55') $true
  Cmd $main3 82; Start-Sleep -Milliseconds 200 # IDM_SPLIT_OFF

  # 4b. Same-document clone: paste/undo in the right viewport syncs the left.
  $p4 = Track (Start-Process $Exe -ArgumentList "`"$fb`"" -WindowStyle Hidden -PassThru)
  $main4 = Wait-Top $p4.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 400
  Show-Ghost $main4 1100 700
  Cmd $main4 81; Start-Sleep -Milliseconds 300 # IDM_SPLIT_TABS: 1 tab -> SameDoc clone
  $lp = LeftPane $main4; $rp4 = RightPane $main4
  Check 'same-doc clone: 2 visible edits' ((VisEdits $main4).Count) 2
  Check 'same-doc clone: both viewports show the text' ((Text $lp) -match 'BRAVO_ORIGINAL' -and (Text $rp4) -match 'BRAVO_ORIGINAL') $true
  [Z.UxHelp]::SetClipText('CLONE_SYNC_9')
  $nC = [int][Q]::SendMessageW($rp4, 0x0E, [IntPtr]::Zero, [IntPtr]::Zero)
  [Q]::SendMessageW($rp4, 0xB1, [IntPtr]$nC, [IntPtr]$nC) | Out-Null
  CtxCmd $p4 $rp4 4 | Out-Null # Paste
  Check 'clone paste appears in clone' ((Text $rp4) -match 'CLONE_SYNC_9') $true
  Check 'clone paste syncs to left viewport' ((Text $lp) -match 'CLONE_SYNC_9') $true
  Check 'clone paste marks doc modified' ((Title $main4).StartsWith('*')) $true
  CtxCmd $p4 $rp4 7 | Out-Null # Undo
  Check 'clone undo removes paste from clone' ((Text $rp4) -notmatch 'CLONE_SYNC_9') $true
  Check 'clone undo removes paste from left viewport' ((Text $lp) -notmatch 'CLONE_SYNC_9') $true
  Cmd $main4 82; Start-Sleep -Milliseconds 150 # IDM_SPLIT_OFF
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
