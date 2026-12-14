# Update check, end to end (needs the internet). RENOTEPAD_UPDATE_REPO points
# the check at another repo: one that has releases newer than ours, and one
# that doesn't exist.
# - The startup check stays quiet: no dialog, only a subtle dot on the settings
#   gear (saved to -Out for a look).
# - Clicking the settings gear clears its dot (until restart).
# - Settings > Check for updates always answers with a dialog.
# Usage: pwsh tests/ui/update.ps1 [-Exe ...] [-Out chrome.png]
param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'),
  [string]$Out
)
. "$PSScriptRoot\lib.ps1"
Add-Type -Name Dpi -Namespace Z -MemberDefinition '[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);'
$script:failed = $false

function Launch($repo) {
  $env:RENOTEPAD_UPDATE_REPO = $repo
  $p = Start-Process $Exe -WindowStyle Hidden -PassThru
  $env:RENOTEPAD_UPDATE_REPO = $null
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
  Show-Ghost $main
  $p, $main
}

function Has-GearDot($hwnd) {
  $cr = New-Object int[] 4
  [Q]::GetClientRect($hwnd, $cr) | Out-Null
  $w = $cr[2]; $h = $cr[3]
  $bmp = New-Object Drawing.Bitmap $w, $h
  $g = [Drawing.Graphics]::FromImage($bmp)
  $dc = $g.GetHdc()
  [Q]::PrintWindow($hwnd, $dc, 3) | Out-Null # PW_CLIENTONLY | PW_RENDERFULLCONTENT
  $g.ReleaseHdc($dc)
  $g.Dispose()
  $scale = [Z.Dpi]::GetDpiForWindow($hwnd) / 96.0
  # Settings gear rect: [width - 44*s, 46*s] .. [width - 8*s, 70*s]
  $x0 = [Math]::Max(0, [int]($w - 44 * $scale))
  $x1 = [Math]::Min($w - 1, [int]($w - 8 * $scale))
  $y0 = [Math]::Max(0, [int](42 * $scale))
  $y1 = [Math]::Min($h - 1, [int](74 * $scale))
  $found = $false
  for ($y = $y0; $y -le $y1 -and -not $found; $y++) {
    for ($x = $x0; $x -le $x1; $x++) {
      $c = $bmp.GetPixel($x, $y)
      # Dark palette accent is rgb(96, 205, 255)
      if ([Math]::Abs($c.R - 96) -le 12 -and [Math]::Abs($c.G - 205) -le 12 -and [Math]::Abs($c.B - 255) -le 12) {
        $found = $true
        break
      }
    }
  }
  $bmp.Dispose()
  $found
}

try {
  $p, $main = Launch 'microsoft/terminal'
  Start-Sleep -Seconds 4 # the startup check runs in the background
  Check 'startup check opens no dialog' ([Q]::Top($p.Id, 'RENotepadDialog', [NullString]::Value) -eq [IntPtr]::Zero) $true
  if ($Out) { Snap $main $Out }
  Check 'startup update adds dot on settings gear' (Has-GearDot $main) $true

  # Click the settings gear, then cancel the popup menu: the gear dot is gone.
  $cr = New-Object int[] 4
  [Q]::GetClientRect($main, $cr) | Out-Null
  $scale = [Z.Dpi]::GetDpiForWindow($main) / 96.0
  $gx = [int]($cr[2] - 26 * $scale)
  $gy = [int](58 * $scale)
  $lp = [IntPtr](($gy -shl 16) -bor ($gx -band 0xFFFF))
  [Q]::PostMessageW($main, 0x201, [IntPtr]1, $lp) | Out-Null # WM_LBUTTONDOWN
  Start-Sleep -Milliseconds 300
  [Q]::PostMessageW($main, 0x01F, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_CANCELMODE
  Start-Sleep -Milliseconds 300
  Check 'clicking settings clears the gear dot' (Has-GearDot $main) $false

  Cmd $main 49
  $dlg = Wait-Top $p.Id 'RENotepadDialog' 'Update available'
  Check 'menu check offers the download' ($dlg -ne [IntPtr]::Zero) $true
  Cmd $dlg 2 # Later
  Check 'Later closes it' ([Q]::Top($p.Id, 'RENotepadDialog', [NullString]::Value) -eq [IntPtr]::Zero) $true
  Stop-Process -Id $p.Id -Force

  $p, $main = Launch 'nikkoxgonzales/this-repo-does-not-exist'
  Cmd $main 49
  $dlg = Wait-Top $p.Id 'RENotepadDialog' 'Check for updates'
  Check 'no release: says it could not check' ($dlg -ne [IntPtr]::Zero) $true
  Cmd $dlg 1
} finally {
  Get-Process -Id $p.Id -ErrorAction SilentlyContinue | Stop-Process -Force
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }

