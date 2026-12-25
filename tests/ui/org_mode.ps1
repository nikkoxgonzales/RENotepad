# Focus-free UI test for native Org-mode (.org) support: fixture load,
# window-targeted outlining shortcuts + Undo, Preview toggle, zh-CN status
# localization, and 4 Dark/Light programmatic screenshot checks.
# Usage: pwsh tests/ui/org_mode.ps1 [-Exe target\release\RENotepad.exe]
param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'),
  [string]$ShotDir = (Join-Path $env:TEMP 'renotepad_org_shots')
)
. "$PSScriptRoot\lib.ps1"
$ErrorActionPreference = 'Stop'

Add-Type -Name OrgKids -Namespace Z -MemberDefinition @'
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
delegate bool Cb(IntPtr h, IntPtr l);
public static IntPtr VisibleChild(IntPtr main, string cls) {
  IntPtr f = IntPtr.Zero;
  EnumChildWindows(main, (h, l) => {
    var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64);
    if (c.ToString() == cls && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0) { f = h; return false; }
    return true;
  }, IntPtr.Zero);
  return f;
}
'@

New-Item -ItemType Directory -Force -Path $ShotDir | Out-Null

$fixtureDir = Join-Path $env:TEMP ("renotepad_org_" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $fixtureDir | Out-Null
$orgFile = Join-Path $fixtureDir 'roadmap.org'

$content = @"
#+TITLE: RENotepad Org Roadmap
#+AUTHOR: Release Team
* TODO Ship Org-mode support :work:release:
Scheduled for <2026-06-15 Mon> with *bold*, /italic/, ~inline_code~, and [[https://orgmode.org][Org Docs]].
** DONE Implement syntax lexer :syntax:
- [X] Headings, tags, timestamps, links
- [ ] Subtree folding (deferred)
| Component | Status |
|-----------+--------|
| Lexer     | Ready  |
| Preview   | Ready  |
#+BEGIN_SRC rust
fn greet(name: &str) -> String {
    format!("Hello, {name}!")
}
#+END_SRC
"@
[System.IO.File]::WriteAllText($orgFile, $content, [System.Text.UTF8Encoding]::new($false))

$IDM_UNDO = 16
$IDM_PREVIEW = 54
$IDM_LANG_EN = 78
$IDM_LANG_ZH_CN = 79
$WM_CHAR = 0x102
$WM_SYSKEYDOWN = 0x104
$EM_SETSEL = 0xB1
$VK_LEFT = 0x25
$VK_UP = 0x26
$VK_RIGHT = 0x27
$VK_DOWN = 0x28
$ALT_DOWN = 0x20000001
$script:failed = $false

function Set-Caret($e, $pos) { [void][Q]::SendMessageW($e, $EM_SETSEL, [IntPtr]$pos, [IntPtr]$pos) }
function Send-AltKey($e, $vk) { [void][Q]::SendMessageW($e, $WM_SYSKEYDOWN, [IntPtr]$vk, [IntPtr]$ALT_DOWN); Start-Sleep -Milliseconds 120 }
function Send-CtrlEnter($e) { [void][Q]::SendMessageW($e, $WM_CHAR, [IntPtr]10, [IntPtr]1); Start-Sleep -Milliseconds 120 }

try {
  $p = Start-Process $Exe -ArgumentList "`"$orgFile`"" -WindowStyle Hidden -PassThru
  try {
    $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
    Check 'main window opened' ($main -ne [IntPtr]::Zero) $true
    Start-Sleep -Milliseconds 400

    $edit = [Q]::VisibleEdit($main)
    Check 'edit control present' ($edit -ne [IntPtr]::Zero) $true

    $txt = Text $edit
    Check 'org fixture loaded' $txt.Contains('#+TITLE: RENotepad Org Roadmap') $true

    # Place caret on the '* TODO Ship Org-mode support :work:release:' heading line
    $headingIdx = $txt.IndexOf('* TODO Ship Org-mode support')
    Check 'heading line found' ($headingIdx -ge 0) $true
    Set-Caret $edit ($headingIdx + 3)

    # Cycle TODO -> DONE -> (none) -> TODO via Ctrl+Enter (WM_CHAR 10)
    Send-CtrlEnter $edit
    Check 'TODO cycled to DONE' (Text $edit).Contains('* DONE Ship Org-mode support :work:release:') $true
    Send-CtrlEnter $edit
    Check 'DONE cycled to plain heading' (Text $edit).Contains('* Ship Org-mode support :work:release:') $true
    Send-CtrlEnter $edit
    Check 'plain heading cycled back to TODO' (Text $edit).Contains('* TODO Ship Org-mode support :work:release:') $true

    # Demote (Alt+Right) and Promote (Alt+Left)
    Send-AltKey $edit $VK_RIGHT
    Check 'Alt+Right demotes heading' (Text $edit).Contains('** TODO Ship Org-mode support :work:release:') $true
    Send-AltKey $edit $VK_LEFT
    Check 'Alt+Left promotes heading' ((Text $edit).Contains('* TODO Ship Org-mode support :work:release:') -and -not (Text $edit).Contains('** TODO Ship Org-mode support')) $true

    # Move line down (Alt+Down) and back up (Alt+Up)
    Send-AltKey $edit $VK_DOWN
    $afterDown = Text $edit
    Check 'Alt+Down moves heading below scheduled line' ($afterDown.IndexOf('Scheduled for <2026-06-15 Mon>') -lt $afterDown.IndexOf('* TODO Ship Org-mode support')) $true

    Send-AltKey $edit $VK_UP
    $afterUp = Text $edit
    Check 'Alt+Up moves heading back above scheduled line' ($afterUp.IndexOf('* TODO Ship Org-mode support') -lt $afterUp.IndexOf('Scheduled for <2026-06-15 Mon>')) $true

    # Undo via IDM_UNDO reverses the Alt+Up move
    Cmd $main $IDM_UNDO
    $afterUndo = Text $edit
    Check 'IDM_UNDO reverses outlining move' ($afterUndo.IndexOf('Scheduled for <2026-06-15 Mon>') -lt $afterUndo.IndexOf('* TODO Ship Org-mode support')) $true

    # Restore heading back up before preview check
    Send-AltKey $edit $VK_UP

    # Toggle Preview (IDM_PREVIEW = 54) and verify rendered RichEdit + EN status
    Cmd $main $IDM_PREVIEW
    $pv = [Z.OrgKids]::VisibleChild($main, 'RICHEDIT50W')
    Check 'preview RichEdit visible' ($pv -ne [IntPtr]::Zero) $true
    $pvText = Text $pv
    Check 'preview renders Org title' $pvText.Contains('RENotepad Org Roadmap') $true
    Check 'preview renders Org heading' $pvText.Contains('Ship Org-mode support') $true

    $st = [Z.OrgKids]::VisibleChild($main, 'RENotepadStatus')
    Check 'status bar visible' ($st -ne [IntPtr]::Zero) $true
    $stEn = Text $st
    Check 'EN status shows Org preview' $stEn.StartsWith('Org preview') $true

    # Switch to zh-CN (IDM_LANG_ZH_CN = 79) and verify localized Org preview status
    Cmd $main $IDM_LANG_ZH_CN
    $zhWant = -join ([char[]]@(0x4F,0x72,0x67,0x20,0x9884,0x89C8))
    $stZh = Text $st
    Check 'zh-CN status shows Org preview localized' $stZh.StartsWith($zhWant) $true

    # Switch back to EN and toggle Preview off
    Cmd $main $IDM_LANG_EN
    Cmd $main $IDM_PREVIEW
    Check 'preview closed' ([Z.OrgKids]::VisibleChild($main, 'RICHEDIT50W') -eq [IntPtr]::Zero) $true
  } finally {
    Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 250
  }

  # Capture 4 Dark/Light screenshots via shot.ps1 (ghost window, no focus steal)
  $shots = @(
    @{ Name = 'org_editor_dark.png';  Dark = $true;  Preview = $false },
    @{ Name = 'org_preview_dark.png'; Dark = $true;  Preview = $true  },
    @{ Name = 'org_editor_light.png'; Dark = $false; Preview = $false },
    @{ Name = 'org_preview_light.png'; Dark = $false; Preview = $true }
  )

  # The window of shot.ps1 (952x607 at 100 %) at the scale of the display, without its invisible borders: 938x600 at 100 %.
  Add-Type -Name Frame -Namespace Org -MemberDefinition '[DllImport("user32.dll")] public static extern int GetSystemMetricsForDpi(int i, uint dpi);'
  $dpi = [Lib.Dpi]::GetDpiForSystem(); $edge = [Org.Frame]::GetSystemMetricsForDpi(32, $dpi) + [Org.Frame]::GetSystemMetricsForDpi(92, $dpi) - 1 # SM_CXSIZEFRAME, SM_CXPADDEDBORDER, the line that shows
  $dims = "$([int](952 * $dpi / 96) - 2 * $edge)x$([int](607 * $dpi / 96) - $edge)"
  foreach ($s in $shots) {
    $outPath = Join-Path $ShotDir $s.Name
    $shotArgs = @{ Exe = $Exe; Out = $outPath; File = $orgFile; Tabs = 1; Height = 607 }
    if (-not $s.Dark) { $shotArgs['Light'] = $true }
    if ($s.Preview) { $shotArgs['Preview'] = $true }
    & "$PSScriptRoot\shot.ps1" @shotArgs | Out-Null
    Check "shot exists ($($s.Name))" (Test-Path $outPath) $true

    $bmp = [System.Drawing.Bitmap]::new($outPath)
    try {
      Check "dims $dims ($($s.Name))" "$($bmp.Width)x$($bmp.Height)" $dims
      $bg = $bmp.GetPixel(20, 90)
      if ($s.Dark) {
        Check "dark bg ($($s.Name))" ($bg.R -lt 60 -and $bg.G -lt 60 -and $bg.B -lt 60) $true
      } else {
        Check "light bg ($($s.Name))" ($bg.R -gt 200 -and $bg.G -gt 200 -and $bg.B -gt 200) $true
      }
      $nonBg = 0
      for ($y = 80; $y -lt 540; $y += 4) {
        for ($x = 20; $x -lt 900; $x += 4) {
          $c = $bmp.GetPixel($x, $y)
          if ([Math]::Abs($c.R - $bg.R) + [Math]::Abs($c.G - $bg.G) + [Math]::Abs($c.B - $bg.B) -gt 24) {
            $nonBg++
          }
        }
      }
      Check "ink present ($($s.Name))" ($nonBg -gt 100) $true

      $blackRows = 0
      for ($y = 4; $y -lt ($bmp.Height - 4); $y++) {
        $allBlack = $true
        for ($x = 0; $x -lt $bmp.Width; $x += 16) {
          $c = $bmp.GetPixel($x, $y)
          if ($c.R -ne 0 -or $c.G -ne 0 -or $c.B -ne 0) { $allBlack = $false; break }
        }
        if ($allBlack) { $blackRows++ }
      }
      Check "zero black-margin rows ($($s.Name))" ($blackRows -eq 0) $true
      Write-Host "SHOT $($s.Name): $($bmp.Width)x$($bmp.Height) bg=($($bg.R),$($bg.G),$($bg.B)) ink=$nonBg blackRows=$blackRows"
    } finally {
      $bmp.Dispose()
    }
  }
} finally {
  Remove-Item -Recurse -Force $fixtureDir -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
