# Saving must never silently clobber another program's edits.
# Two tabs open (a.txt first, then b.txt forwarded in and made dirty).
# While RENotepad stays focused (never reactivated), b.txt is changed on
# disk. Ctrl+S must then ask Reload / Keep mine / Cancel instead of
# overwriting: Reload loads the disk text and drops ours, Cancel writes
# nothing, Keep mine overwrites on purpose. A deleted file offers no
# Reload, because there is nothing to reload.
# Usage: pwsh tests/ui/save_guard.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"

Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Guard {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, ref COPYDATASTRUCT l);
  public struct COPYDATASTRUCT { public IntPtr dwData; public uint cbData; public IntPtr lpData; }
  public static int SendOpenFiles(IntPtr target, string path) {
    var utf8 = System.Text.Encoding.UTF8.GetBytes(path);
    var buf = new byte[10 + utf8.Length];
    buf[0] = 1; buf[1] = 0;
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
    } finally { Marshal.FreeHGlobal(ptr); }
  }
}
'@

$Dir = Join-Path $env:TEMP ('renotepad-save-guard-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $Dir | Out-Null
$A = Join-Path $Dir 'a.txt'
$B = Join-Path $Dir 'b.txt'
[IO.File]::WriteAllText($A, "alpha`r`n")
[IO.File]::WriteAllText($B, "bravo`r`n")
$script:failed = $false

function Wait-Dialog($pid_) {
  for ($i = 0; $i -lt 50; $i++) {
    $d = [Q]::Top($pid_, 'RENotepadDialog', [NullString]::Value)
    if ($d -ne [IntPtr]::Zero) { return $d }
    Start-Sleep -Milliseconds 100
  }
  [IntPtr]::Zero
}
function Answer($dlg, $id) {
  [Q]::PostMessageW($dlg, $WM_COMMAND, [IntPtr]$id, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Milliseconds 400
}
function Bump($file, $text) {
  [IO.File]::WriteAllText($file, $text)
  (Get-Item $file).LastWriteTime = (Get-Date).AddSeconds(2)
}

$p = Start-Process $Exe -ArgumentList "`"$A`"" -WindowStyle Hidden -PassThru
try {
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
  Check 'a.txt opens in the first tab' (Title $main) 'a.txt - RENotepad'

  $ack = [Guard]::SendOpenFiles($main, $B)
  Check 'b.txt arrives as a second tab' "$ack $([Q]::CountEdits($main)) $(Title $main)" '1 2 b.txt - RENotepad'
  $e = [Q]::VisibleEdit($main)
  Type-Text $e 'MY EDIT'
  Check 'b.txt tab is dirty after typing' (Title $main) '*b.txt - RENotepad'

  Bump $B "disk version$BT`r$BT`n"
  Cmd $main 12
  Cmd $main 12
  Check 'back on the dirty b.txt tab' (Title $main) '*b.txt - RENotepad'

  [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]4, [IntPtr]::Zero) | Out-Null
  $dlg = Wait-Dialog $p.Id
  Check 'save asks about the external change' ($dlg -ne [IntPtr]::Zero) $true
  if ($dlg -ne [IntPtr]::Zero) {
    # The buttons are painted by hand (no child windows to read), so their
    # captions are checked by screenshot, not here; the answers below do
    # prove which choices the dialog offers.
    Answer $dlg 2
  }
  Check 'Cancel wrote nothing' ([IO.File]::ReadAllText($B)) "disk version$BT`r$BT`n"
  Check 'our edits survive Cancel' ((Text $e) -match 'MY EDIT') $true

  [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]4, [IntPtr]::Zero) | Out-Null
  $dlg = Wait-Dialog $p.Id
  Check 'saving again asks again' ($dlg -ne [IntPtr]::Zero) $true
  if ($dlg -ne [IntPtr]::Zero) { Answer $dlg 6 }
  $e = [Q]::VisibleEdit($main)
  Check 'Reload shows the disk text' ((Text $e) -replace "`r`n?", '|') 'disk version|'
  Check 'Reload leaves the disk file alone' ([IO.File]::ReadAllText($B)) "disk version$BT`r$BT`n"

  $e = [Q]::VisibleEdit($main)
  Type-Text $e ' SECOND EDIT'
  Bump $B "newer disk$BT`r$BT`n"
  [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]4, [IntPtr]::Zero) | Out-Null
  $dlg = Wait-Dialog $p.Id
  Check 'a fresh external edit asks again' ($dlg -ne [IntPtr]::Zero) $true
  if ($dlg -ne [IntPtr]::Zero) { Answer $dlg 7 }
  Check 'Keep mine overwrites on purpose' (([IO.File]::ReadAllText($B)) -match 'SECOND EDIT') $true

  $e = [Q]::VisibleEdit($main)
  Type-Text $e ' THIRD EDIT'
  Remove-Item $B -Force
  [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]4, [IntPtr]::Zero) | Out-Null
  $dlg = Wait-Dialog $p.Id
  Check 'a deleted file asks too' ($dlg -ne [IntPtr]::Zero) $true
  if ($dlg -ne [IntPtr]::Zero) {
    Answer $dlg 7 # Keep mine: the first button here, as there is no Reload to offer
  }
  Check 'Keep mine recreates the file' (([IO.File]::ReadAllText($B)) -match 'THIRD EDIT') $true
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  Remove-Item $Dir -Recurse -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
