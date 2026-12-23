# v0.18 / v0.19 regression tests, focus-free (hidden / ghost windows only):
# - Tab list dropdown button layout & popup menu listing all open tabs.
# - Single-instance Explorer tab forwarding via WM_COPYDATA into a ghost window.
# - Autosave & session restore round-trip (saved file + unsaved buffer).
# - Simplified Chinese (zh-CN) language switch & persistence.
# - Split view toggles: Markdown live split and side-by-side tab split.
# - Windows 11 backdrop (Mica / Acrylic / None) and window opacity toggles.
# Usage: pwsh tests/ui/v18_features.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"

Add-Type -Name V18 -Namespace Z -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
[DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr h, ref POINT pt);
[DllImport("user32.dll")] public static extern IntPtr GetSubMenu(IntPtr m, int pos);
[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
[DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr m);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetMenuStringW(IntPtr m, uint id, System.Text.StringBuilder s, int max, uint flags);
[DllImport("user32.dll")] public static extern bool GetLayeredWindowAttributes(IntPtr h, out uint key, out byte alpha, out uint flags);
[DllImport("user32.dll")] public static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, int[] r);
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, uint attr, out int val, int size);
[DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, ref COPYDATASTRUCT l);
[StructLayout(LayoutKind.Sequential)]
struct COPYDATASTRUCT { public IntPtr dwData; public uint cbData; public IntPtr lpData; }
delegate bool Cb(IntPtr h, IntPtr l);
public static IntPtr[] VisibleChildren(IntPtr main, string cls) {
  var list = new System.Collections.Generic.List<IntPtr>();
  EnumChildWindows(main, (h, l) => {
    var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64);
    if (c.ToString() == cls && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0) list.Add(h);
    return true;
  }, IntPtr.Zero);
  return list.ToArray();
}
public static int[] Rect(IntPtr h) { var r = new int[4]; GetWindowRect(h, r); return r; }
public static int[] ToClient(IntPtr main, int sx, int sy) {
  var pt = new POINT { X = sx, Y = sy };
  ScreenToClient(main, ref pt);
  return new[] { pt.X, pt.Y };
}
public static string[] AllMenuTexts(IntPtr m) {
  var outList = new System.Collections.Generic.List<string>();
  int n = GetMenuItemCount(m);
  for (int i = 0; i < n; i++) {
    var sb = new System.Text.StringBuilder(256);
    GetMenuStringW(m, (uint)i, sb, 256, 0x0400);
    if (sb.Length > 0) outList.Add(sb.ToString());
    IntPtr sub = GetSubMenu(m, i);
    if (sub != IntPtr.Zero) {
      int sn = GetMenuItemCount(sub);
      for (int j = 0; j < sn; j++) {
        var ssb = new System.Text.StringBuilder(256);
        GetMenuStringW(sub, (uint)j, ssb, 256, 0x0400);
        if (ssb.Length > 0) outList.Add(ssb.ToString());
      }
    }
  }
  return outList.ToArray();
}
public static string MenuText(IntPtr m, uint pos) {
  var sb = new System.Text.StringBuilder(256);
  GetMenuStringW(m, pos, sb, 256, 0x0400); // MF_BYPOSITION
  return sb.ToString();
}
public static int SendOpenFiles(IntPtr target, string path) {
  var utf8 = System.Text.Encoding.UTF8.GetBytes(path);
  var buf = new byte[10 + utf8.Length];
  buf[0] = 1; // version
  buf[1] = 0; // flags
  BitConverter.GetBytes((uint)1).CopyTo(buf, 2);
  BitConverter.GetBytes((uint)utf8.Length).CopyTo(buf, 6);
  Buffer.BlockCopy(utf8, 0, buf, 10, utf8.Length);
  var ptr = Marshal.AllocHGlobal(buf.Length);
  try {
    Marshal.Copy(buf, 0, ptr, buf.Length);
    var cds = new COPYDATASTRUCT { dwData = (IntPtr)0x52454E50, cbData = (uint)buf.Length, lpData = ptr };
    var ack = (int)SendMessageW(target, 0x004A, IntPtr.Zero, ref cds);
      var none = new COPYDATASTRUCT(); SendMessageW(target, 0, IntPtr.Zero, ref none); // the app answers first and opens then: wait for that
      return ack;
  } finally {
    Marshal.FreeHGlobal(ptr);
  }
}
'@

$Dir = Join-Path $env:TEMP ("renotepad-v18-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
$SessionDir = Join-Path $env:LOCALAPPDATA "RENotepad\session_$($env:RENOTEPAD_KEY -replace '[^A-Za-z0-9]', '_')"
New-Item -ItemType Directory -Force $Dir | Out-Null
Remove-Item $SessionDir -Recurse -Force -ErrorAction SilentlyContinue

$F1 = Join-Path $Dir 'alpha.txt'
$F2 = Join-Path $Dir 'beta.txt'
$Md = Join-Path $Dir 'notes.md'
Set-Content $F1 'hello from alpha'
Set-Content $F2 'hello from beta'
Set-Content $Md "# Split Heading`r`n`r`nSome **bold** markdown text."

$script:failed = $false
$procs = @()
function Track($proc) { $script:procs += $proc; $proc }
function Stop-Tracked($proc) {
  if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
}
function Scale($dpi, [int]$v) { [int][math]::Round($v * $dpi / 96.0) }
function Click-At($h, [int]$x, [int]$y) {
  $lp = [IntPtr](($y -shl 16) -bor ($x -band 0xFFFF))
  [Q]::PostMessageW($h, 0x201, [IntPtr]1, $lp) | Out-Null
  [Q]::PostMessageW($h, 0x202, [IntPtr]0, $lp) | Out-Null
}

try {
  # ------------------------------------------------------------------
  # 1. Tab list dropdown layout/menu + Split view toggles (MD & Tabs)
  # ------------------------------------------------------------------
  $p = Track (Start-Process $Exe -ArgumentList "`"$Md`"" -WindowStyle Hidden -PassThru)
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  Show-Ghost $main 1000 700
  $dpi = [Z.V18]::GetDpiForWindow($main); if ($dpi -eq 0) { $dpi = 96 }

  # Open a second tab (Ctrl+N) so we have 2 tabs: notes.md and Untitled.
  Cmd $main 1
  Check 'two tabs created for dropdown and split tests' ([Q]::CountEdits($main)) 2

  # Click the tab list chevron button right of the '+' button:
  # end = s(48) + 2 * s(240) = s(528); new_tab = [s(532), s(564)]; tab_list = [s(566), s(594)].
  $tx = Scale $dpi 580
  $ty = Scale $dpi 24
  Click-At $main $tx $ty
  $pop = [IntPtr]::Zero
  for ($i = 0; $i -lt 30 -and $pop -eq [IntPtr]::Zero; $i++) {
    Start-Sleep -Milliseconds 50
    $cand = [Q]::Top($p.Id, '#32768', [NullString]::Value)
    if ($cand -ne [IntPtr]::Zero -and [Q]::IsWindowVisible($cand)) { $pop = $cand }
  }
  $menuCount = 0; $m0 = ''; $m1 = ''
  if ($pop -ne [IntPtr]::Zero) {
    $hm = [Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero) # MN_GETHMENU
    $menuCount = [Z.V18]::GetMenuItemCount($hm)
    if ($menuCount -ge 2) {
      $m0 = [Z.V18]::MenuText($hm, 0)
      $m1 = [Z.V18]::MenuText($hm, 1)
    }
    [Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_CANCELMODE
    Start-Sleep -Milliseconds 200
  }
  Check 'tab list dropdown opens with 2 tab items' $menuCount 2
  Check 'tab list dropdown lists notes.md and Untitled' ("$($m0 -match 'notes.md') $($m1 -match 'Untitled')") 'True True'

  # Switch back to notes.md tab (Ctrl+Tab) and toggle Markdown live split (IDM_SPLIT_MARKDOWN = 80)
  Cmd $main 12
  Check 'switched back to notes.md tab' (Title $main) 'notes.md - RENotepad'
  Cmd $main 80
  $visEdits = [Z.V18]::VisibleChildren($main, 'Edit')
  $visPrev = [Z.V18]::VisibleChildren($main, 'RICHEDIT50W')
  $mdSideBySide = $false
  if ($visEdits.Count -eq 1 -and $visPrev.Count -eq 1) {
    $er = [Z.V18]::Rect($visEdits[0]); $pr = [Z.V18]::Rect($visPrev[0])
    $mdSideBySide = ($er[2] -le $pr[0] + 10) -and (($er[2] - $er[0]) -gt 100) -and (($pr[2] - $pr[0]) -gt 100)
  }
  Check 'Markdown live split shows editor and preview side by side' $mdSideBySide $true
  Cmd $main 80
  Check 'toggling Markdown live split off hides preview' (([Z.V18]::VisibleChildren($main, 'RICHEDIT50W')).Count) 0

  # Toggle side-by-side tab split (IDM_SPLIT_TABS = 81)
  Cmd $main 81
  $splitEdits = [Z.V18]::VisibleChildren($main, 'Edit')
  $tabsSideBySide = $false
  if ($splitEdits.Count -eq 2) {
    $r0 = [Z.V18]::Rect($splitEdits[0]); $r1 = [Z.V18]::Rect($splitEdits[1])
    $leftX = [math]::Min($r0[0], $r1[0]); $rightX = [math]::Max($r0[0], $r1[0])
    $tabsSideBySide = ($rightX -gt $leftX + 100)
  }
  Check 'tab split shows two editors side by side' $tabsSideBySide $true
  Cmd $main 81
  Check 'toggling tab split off returns to one visible editor' (([Z.V18]::VisibleChildren($main, 'Edit')).Count) 1

  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Check 'split/dropdown window closes cleanly' ($p.WaitForExit(4000)) $true

  # ------------------------------------------------------------------
  # 2. zh-CN language switch + Backdrop / Opacity toggles (hidden window)
  # ------------------------------------------------------------------
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  $p = Track (Start-Process $Exe -WindowStyle Hidden -PassThru)
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300

  # Language switch to zh-CN (IDM_LANG_ZH_CN = 79)
  Cmd $main 79
  $zhUntitled = "$([char]0x65E0)$([char]0x6807)$([char]0x9898) - RENotepad"
  Check 'zh-CN switch updates title to localized Untitled' (Title $main) $zhUntitled

  # Backdrop: Mica (69), Acrylic (70), None (68)
  Cmd $main 69
  $dwmVal = 0
  $hrMica = [Z.V18]::DwmGetWindowAttribute($main, 38, [ref]$dwmVal, 4)
  Check 'Mica backdrop sets DWMWA_SYSTEMBACKDROP_TYPE to 2' ($hrMica -eq 0 -and $dwmVal -eq 2) $true
  Cmd $main 70
  $hrAcr = [Z.V18]::DwmGetWindowAttribute($main, 38, [ref]$dwmVal, 4)
  Check 'Acrylic backdrop sets DWMWA_SYSTEMBACKDROP_TYPE to 3' ($hrAcr -eq 0 -and $dwmVal -eq 3) $true

  # Opacity: 85% (IDM_OPACITY_85 = 74)
  Cmd $main 74
  $ck = [uint32]0; $alpha = [byte]0; $fl = [uint32]0
  $gotAlpha = [Z.V18]::GetLayeredWindowAttributes($main, [ref]$ck, [ref]$alpha, [ref]$fl)
  $wantAlpha = [byte][math]::Round(255 * 85 / 100.0)
  Check '85% opacity sets layered window alpha' ($gotAlpha -and [math]::Abs($alpha - $wantAlpha) -le 1) $true

  # Close and verify zh-CN, Acrylic backdrop (2), and 85% opacity persist
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Check 'prefs window closes cleanly' ($p.WaitForExit(4000)) $true
  $k = Get-ItemProperty $TestKey
  Check 'iLanguage=2 (zh-CN) persisted' $k.iLanguage 2
  Check 'iBackdrop=2 (Acrylic) persisted' $k.iBackdrop 2
  Check 'iOpacity=85 persisted' $k.iOpacity 85

  # Relaunch: verify zh-CN title loads from registry, then switch back to EN (78) & Backdrop None (68) & Opacity 100 (71)
  $p = Track (Start-Process $Exe -WindowStyle Hidden -PassThru)
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  Check 'zh-CN title restored on next launch' (Title $main) $zhUntitled
  Cmd $main 78
  Check 'switching back to English restores Untitled title' (Title $main) 'Untitled - RENotepad'
  Cmd $main 68
  $hrNone = [Z.V18]::DwmGetWindowAttribute($main, 38, [ref]$dwmVal, 4)
  Check 'Backdrop None resets DWMWA_SYSTEMBACKDROP_TYPE to 1' ($hrNone -eq 0 -and $dwmVal -eq 1) $true
  Cmd $main 71
  $isLayered = (([Z.V18]::GetWindowLongPtrW($main, -20).ToInt64()) -band 0x80000) -ne 0
  Check '100% opacity clears WS_EX_LAYERED' $isLayered $false
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Check 'reset prefs window closes cleanly' ($p.WaitForExit(4000)) $true

  # ------------------------------------------------------------------
  # 3. Autosave & session restore round-trip
  # ------------------------------------------------------------------
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  Remove-Item $SessionDir -Recurse -Force -ErrorAction SilentlyContinue
  $p = Track (Start-Process $Exe -ArgumentList "`"$F1`"" -WindowStyle Hidden -PassThru)
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  Cmd $main 67 # IDM_AUTOSAVE (enable)
  Cmd $main 1  # New untitled tab
  $ed = [Q]::VisibleEdit($main)
  Type-Text $ed 'unsaved session payload 12345'
  $autosavePid = $p.Id
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Check 'autosave closes without save prompt' ($p.WaitForExit(4000)) $true
  Check 'fAutosave=1 persisted' ((Get-ItemProperty $TestKey).fAutosave) 1
  Check 'session manifest written' (Test-Path (Join-Path (Join-Path $SessionDir ('p' + $autosavePid)) 'session.dat')) $true

  # Relaunch with no args: both tabs and unsaved buffer should restore
  $p = Track (Start-Process $Exe -WindowStyle Hidden -PassThru)
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 400
  Check 'session restore reopens both tabs' ([Q]::CountEdits($main)) 2
  $ed = [Q]::VisibleEdit($main)
  Check 'session restore recovers unsaved tab text' (Text $ed) 'unsaved session payload 12345'
  Cmd $main 67 # disable autosave before closing
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $ask = Wait-Top $p.Id 'RENotepadDialog' 'RENotepad'
  if ($ask -ne [IntPtr]::Zero) { [Q]::PostMessageW($ask, $WM_COMMAND, [IntPtr]7, [IntPtr]::Zero) | Out-Null } # Don't save
  Check 'session restore window closes cleanly' ($p.WaitForExit(4000)) $true

  # ------------------------------------------------------------------
  # 4. Single-instance Explorer tab forwarding
  # ------------------------------------------------------------------
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  Remove-Item $SessionDir -Recurse -Force -ErrorAction SilentlyContinue
  New-Item -Path $TestKey -Force | Out-Null
  Set-ItemProperty $TestKey -Name fOpenInExistingWindow -Value 1 -Type DWord

  $p1 = Track (Start-Process $Exe -ArgumentList "`"$F1`"" -WindowStyle Hidden -PassThru)
  $main1 = Wait-Top $p1.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  # Make instance 1 discoverable by EnumWindows (IsWindowVisible = true) as an invisible ghost window
  Show-Ghost $main1 952 607
  Check 'first instance opens alpha.txt' (Title $main1) 'alpha.txt - RENotepad'

  # Forward beta.txt via WM_COPYDATA (COPYDATA_OPEN_FILES = 0x52454E50), matching
  # single-instance Explorer IPC (auto-forwarding is intentionally disabled under RENOTEPAD_KEY).
  $ack = [Z.V18]::SendOpenFiles($main1, $F2)
  Check 'WM_COPYDATA open-files forwarding acknowledged' $ack 1
  Start-Sleep -Milliseconds 400
  Check 'first instance now has 2 tabs' ([Q]::CountEdits($main1)) 2
  Check 'first instance switched to forwarded beta.txt tab' (Title $main1) 'beta.txt - RENotepad'
  $ed1 = [Q]::VisibleEdit($main1)
  Check 'forwarded tab loaded beta.txt contents' ((Text $ed1).Trim()) 'hello from beta'

  Cmd $main1 66 # IDM_OPEN_IN_EXISTING toggle off
  [Q]::PostMessageW($main1, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Check 'first instance closes cleanly' ($p1.WaitForExit(4000)) $true
  Check 'fOpenInExistingWindow=0 persisted after toggle' ((Get-ItemProperty $TestKey).fOpenInExistingWindow) 0

  # ------------------------------------------------------------------
  # 5. Mica non-black chrome, fast splitter drag, and zh-CN menu audit
  # ------------------------------------------------------------------
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  $p5 = Track (Start-Process $Exe -ArgumentList "`"$FMd`"" -WindowStyle Hidden -PassThru)
  $main5 = Wait-Top $p5.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 350
  Show-Ghost $main5 1000 660; Start-Sleep -Milliseconds 200
  $dpi5 = [Z.V18]::GetDpiForWindow($main5)

  # Mica backdrop renders non-black chrome in Dark and Light modes
  Cmd $main5 69 # IDM_BACKDROP_MICA
  Start-Sleep -Milliseconds 300
  $shotDark = Join-Path $Dir 'mica_dark.png'
  Snap $main5 $shotDark
  $bmpD = [System.Drawing.Bitmap]::new($shotDark)
  $darkNonBlack = $false
  foreach ($sx in @(200, 300, 400)) {
    $px = $bmpD.GetPixel($sx, 16)
    if ($px.R -gt 0 -or $px.G -gt 0 -or $px.B -gt 0) { $darkNonBlack = $true }
  }
  $bmpD.Dispose()
  Check 'Mica dark top chrome is not solid black' $darkNonBlack $true

  Cmd $main5 44 # IDM_DARK toggle to Light
  Start-Sleep -Milliseconds 300
  $shotLight = Join-Path $Dir 'mica_light.png'
  Snap $main5 $shotLight
  $bmpL = [System.Drawing.Bitmap]::new($shotLight)
  $lightBright = $false
  foreach ($sx in @(200, 300, 400)) {
    $px = $bmpL.GetPixel($sx, 16)
    if ($px.R -gt 180 -and $px.G -gt 180 -and $px.B -gt 180) { $lightBright = $true }
  }
  $bmpL.Dispose()
  Check 'Mica light top chrome renders bright tint' $lightBright $true
  Cmd $main5 44 # back to Dark
  Cmd $main5 68 # Backdrop None
  Start-Sleep -Milliseconds 200

  # Fast splitter drag updates pane rects cleanly without overlap
  Cmd $main5 80 # IDM_SPLIT_MARKDOWN
  Start-Sleep -Milliseconds 300
  $ed5 = ([Z.V18]::VisibleChildren($main5, 'Edit'))[0]
  $pr5 = ([Z.V18]::VisibleChildren($main5, 'RICHEDIT50W'))[0]
  $er0 = [Z.V18]::Rect($ed5); $pr0 = [Z.V18]::Rect($pr5)
  $cPt = [Z.V18]::ToClient($main5, [int](($er0[2] + $pr0[0]) / 2), [int](($er0[1] + $er0[3]) / 2))
  $lp0 = [IntPtr](($cPt[1] -shl 16) -bor ($cPt[0] -band 0xFFFF))
  [Q]::SendMessageW($main5, 0x201, [IntPtr]1, $lp0) | Out-Null
  foreach ($dx in @(-150, 140, -120, 110)) {
    $nx = $cPt[0] + $dx
    $lp = [IntPtr](($cPt[1] -shl 16) -bor ($nx -band 0xFFFF))
    [Q]::SendMessageW($main5, 0x200, [IntPtr]1, $lp) | Out-Null
  }
  $lp1 = [IntPtr](($cPt[1] -shl 16) -bor (($cPt[0] + 110) -band 0xFFFF))
  [Q]::SendMessageW($main5, 0x202, [IntPtr]0, $lp1) | Out-Null
  Start-Sleep -Milliseconds 200
  $er1 = [Z.V18]::Rect($ed5); $pr1 = [Z.V18]::Rect($pr5)
  Check 'fast splitter drag moves editor right edge' ($er1[2] -gt $er0[2] + 80) $true
  Check 'fast splitter drag keeps panes non-overlapping' ($er1[2] -lt $pr1[0]) $true
  Cmd $main5 80 # split off
  Start-Sleep -Milliseconds 150

  # zh-CN View menu renders localized Chinese strings with no stray English split labels
  Cmd $main5 79 # IDM_LANG_ZH_CN
  Start-Sleep -Milliseconds 300
  $menuY5 = [int][math]::Round(53 * $dpi5 / 96.0)
  $viewFound = $false
  $viewText = ''
  foreach ($mx in @(180, 210, 240)) {
    if ($viewFound) { break }
    $cx = [int][math]::Round($mx * $dpi5 / 96.0)
    $lp = [IntPtr](($menuY5 -shl 16) -bor ($cx -band 0xFFFF))
    [Q]::PostMessageW($main5, 0x201, [IntPtr]1, $lp) | Out-Null
    [Q]::PostMessageW($main5, 0x202, [IntPtr]0, $lp) | Out-Null
    $pop = [IntPtr]::Zero
    for ($i = 0; $i -lt 20 -and $pop -eq [IntPtr]::Zero; $i++) {
      Start-Sleep -Milliseconds 40
      $cand = [Q]::Top($p5.Id, '#32768', [NullString]::Value)
      if ($cand -ne [IntPtr]::Zero -and [Q]::IsWindowVisible($cand)) { $pop = $cand }
    }
    if ($pop -ne [IntPtr]::Zero) {
      $hm = [Q]::SendMessageW($pop, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero)
      $joined = ([Z.V18]::AllMenuTexts($hm)) -join ' | '
      [Q]::PostMessageW($main5, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
      Start-Sleep -Milliseconds 120
      if ($joined -match '\u5206\u5c4f') { $viewFound = $true; $viewText = $joined }
    }
  }
  Check 'zh-CN View menu contains localized split items' ($viewFound -and ($viewText -match '\u5206\u5c4f\u89c6\u56fe') -and ($viewText -match '\u5206\u5c4f\u5b9e\u65f6\u9884\u89c8')) $true
  Check 'zh-CN View menu has no stray English split labels' (($viewText -notmatch 'Split view') -and ($viewText -notmatch 'Markdown live preview')) $true
  [Q]::PostMessageW($main5, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Check 'section 5 window closes cleanly' ($p5.WaitForExit(4000)) $true
} finally {
  foreach ($pr in $procs) { Stop-Tracked $pr }
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  Remove-Item $SessionDir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
