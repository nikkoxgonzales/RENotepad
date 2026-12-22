# File › Reopen closed tab (Ctrl+Shift+T), focus-free: 6 files in a 4-pane
# split, close 3 tabs (two from panes, one not in a pane), reopen them in
# order: each comes back at its old place in the tab strip, in its old pane,
# with its caret, selection and scroll. Also: a closed Untitled tab comes back
# with its text, a file gone from disk shows the error and leaves the stack,
# and an empty stack does nothing.
# Usage: pwsh tests/ui/reopen_tab.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
$script:failed = $false
# Opens files in the running window as a second start would (WM_COPYDATA):
# more files on one command line all load into one tab.
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Ipc {
  [StructLayout(LayoutKind.Sequential)] struct CDS { public IntPtr dwData; public int cbData; public IntPtr lpData; }
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, ref CDS l);
  public static void Open(IntPtr h, string[] paths) {
    var ms = new System.IO.MemoryStream(); ms.WriteByte(1); ms.WriteByte(0);
    ms.Write(BitConverter.GetBytes((uint)paths.Length), 0, 4);
    foreach (var p in paths) { var b = System.Text.Encoding.UTF8.GetBytes(p); ms.Write(BitConverter.GetBytes((uint)b.Length), 0, 4); ms.Write(b, 0, b.Length); }
    var bytes = ms.ToArray(); var mem = Marshal.AllocHGlobal(bytes.Length); Marshal.Copy(bytes, 0, mem, bytes.Length);
    var c = new CDS { dwData = (IntPtr)0x52454E50, cbData = bytes.Length, lpData = mem };
    SendMessageW(h, 0x4A, IntPtr.Zero, ref c); Marshal.FreeHGlobal(mem);
    var n = new CDS(); SendMessageW(h, 0, IntPtr.Zero, ref n); // the app answers first and opens then: wait for that
  }
}
'@

$WM_TAB_TEST = 0x8000 + 71
$IDM_NEW = 1; $IDM_SPLIT_COLUMNS = 83; $IDM_SPLIT_ADD_PANE = 88; $IDM_REOPEN_TAB = 167
function T($what, $tab = 0) { [int64][Q]::SendMessageW($main, $WM_TAB_TEST, [IntPtr]$what, [IntPtr]$tab) }
function Ed($k) { [IntPtr](T 4 $k) }
function Top($e) { [int][Q]::SendMessageW($e, 0xCE, [IntPtr]::Zero, [IntPtr]::Zero) } # EM_GETFIRSTVISIBLELINE
function NameOf($k) { $t = Text (Ed $k); if ($t.Length -ge 2) { $t.Substring(0, 2) } else { $t } }
function IndexOf($name) { for ($k = 0; $k -lt (T 3); $k++) { if ((NameOf $k) -eq $name) { return $k } }; -1 }
function Snapshot($k) { $e = Ed $k; [pscustomobject]@{ name = (NameOf $k); index = $k; sel = (Sel $e); top = (Top $e); pane = (T 2 $k) } }

$Dir = Join-Path $env:TEMP 'renotepad-reopen-tab'
Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $Dir | Out-Null
$names = 'a1', 'b2', 'c3', 'd4', 'e5', 'f6'
$files = foreach ($n in $names) {
  $f = Join-Path $Dir "$n.txt"
  [IO.File]::WriteAllText($f, ((1..300 | ForEach-Object { "$n line $_" }) -join "`r`n"))
  $f
}

$p = Start-Process $Exe -ArgumentList "`"$($files[0])`"" -WindowStyle Hidden -PassThru
try {
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 700
  Show-Ghost $main 1200 760
  [Ipc]::Open($main, [string[]]($files | Select-Object -Skip 1)); Start-Sleep -Milliseconds 500
  Check 'six tabs open' (T 3) 6
  Check 'the stack starts empty' (T 5) 0
  Cmd $main $IDM_SPLIT_COLUMNS
  Cmd $main $IDM_SPLIT_ADD_PANE
  Cmd $main $IDM_SPLIT_ADD_PANE
  $inPanes = @(0..5 | Where-Object { (T 2 $_) -ge 0 })
  Check 'four panes' $inPanes.Count 4

  # Each tab: its own selection and scroll.
  for ($k = 0; $k -lt 6; $k++) {
    $e = Ed $k
    [Q]::SendMessageW($e, 0xB1, [IntPtr](2000 + $k * 37), [IntPtr](2004 + $k * 41)) | Out-Null # EM_SETSEL
    [Q]::SendMessageW($e, 0xB6, [IntPtr]::Zero, [IntPtr](40 + 10 * $k)) | Out-Null # EM_LINESCROLL
  }
  Start-Sleep -Milliseconds 200

  $a = NameOf (@(0..5 | Where-Object { (T 2 $_) -eq 1 })[0])
  $b = NameOf (@(0..5 | Where-Object { (T 2 $_) -eq 2 })[0])
  $c = NameOf (@(0..5 | Where-Object { (T 2 $_) -lt 0 })[0])
  $closed = @()
  foreach ($n in @($a, $b, $c)) {
    $k = IndexOf $n
    $closed += Snapshot $k
    T 1 $k | Out-Null
    Start-Sleep -Milliseconds 250
  }
  Check 'three tabs closed' (T 3) 3
  Check 'three on the stack' (T 5) 3
  Check 'split view still on (2 panes)' (@(0..2 | Where-Object { (T 2 $_) -ge 0 }).Count) 2
  "closed: " + (($closed | ForEach-Object { "$($_.name)@$($_.index) pane $($_.pane) sel $($_.sel) top $($_.top)" }) -join '; ')

  [array]::Reverse($closed)
  foreach ($s in $closed) {
    Cmd $main $IDM_REOPEN_TAB
    $k = T 0
    $e = Ed $k
    Check "$($s.name) reopens as the active tab" (NameOf $k) $s.name
    Check "$($s.name) back at tab $($s.index)" $k $s.index
    Check "$($s.name) selection" (Sel $e) $s.sel
    Check "$($s.name) scroll" (Top $e) $s.top
    if ($s.pane -ge 0) { Check "$($s.name) back in pane $($s.pane)" (T 2 $k) $s.pane }
    else { Check "$($s.name) (in no pane) shows in a pane" ((T 2 $k) -ge 0) $true }
  }
  Check 'six tabs again' (T 3) 6
  Check 'the stack is empty again' (T 5) 0
  Check 'tab order as at the start' ((0..5 | ForEach-Object { NameOf $_ }) -join ',') ($names -join ',')

  # An empty stack: nothing happens.
  Cmd $main $IDM_REOPEN_TAB
  Check 'empty stack: no tab added' (T 3) 6

  # A closed Untitled tab with text comes back with its text, still modified.
  Cmd $main $IDM_NEW
  Type-Text (Ed (T 0)) 'scratch text'
  [Q]::PostMessageW($main, $WM_TAB_TEST, [IntPtr]1, [IntPtr](T 0)) | Out-Null
  $ask = Wait-Top $p.Id 'RENotepadDialog' 'RENotepad'
  Check 'closing the scratch tab asks' ($ask -ne [IntPtr]::Zero) $true
  [Q]::PostMessageW($ask, $WM_COMMAND, [IntPtr]7, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 500 # Don't save
  Check 'scratch tab closed' (T 3) 6
  Check 'scratch tab on the stack' (T 5) 1
  Cmd $main $IDM_REOPEN_TAB
  Check 'scratch text back' (Text (Ed (T 0))) 'scratch text'
  Check 'scratch tab still modified' ((Title $main).StartsWith('*')) $true

  # A file gone from disk: the error shows, the entry leaves the stack.
  $k = IndexOf 'f6'
  T 1 $k | Out-Null; Start-Sleep -Milliseconds 250
  Remove-Item (Join-Path $Dir 'f6.txt')
  Check 'gone file on the stack' (T 5) 1
  [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]$IDM_REOPEN_TAB, [IntPtr]::Zero) | Out-Null
  $err = Wait-Top $p.Id 'RENotepadDialog' 'RENotepad'
  Check 'gone file: an error shows' ($err -ne [IntPtr]::Zero) $true
  [Q]::PostMessageW($err, $WM_COMMAND, [IntPtr]1, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 400 # OK
  Check 'gone file left the stack' (T 5) 0
  Check 'gone file: no tab added' (IndexOf 'f6') -1
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
