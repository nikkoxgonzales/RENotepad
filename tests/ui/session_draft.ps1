# An unsaved draft that the last session brought back is never lost:
#   - a start with a file opens it in a tab of its own, beside the draft;
#   - undo in the draft does not mark it as saved, for the draft is not the text
#     on disk. The same for an Untitled tab from File > Reopen closed tab.
# Usage: pwsh tests/ui/session_draft.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
. "$PSScriptRoot\viewer_lib.ps1"
$script:failed = $false
# Opens a file in the running window, as a second start does (WM_COPYDATA).
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Ipc {
  [StructLayout(LayoutKind.Sequential)] struct CDS { public IntPtr dwData; public int cbData; public IntPtr lpData; }
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, ref CDS l);
  public static void Open(IntPtr h, string path) {
    var b = System.Text.Encoding.UTF8.GetBytes(path); var ms = new System.IO.MemoryStream(); ms.WriteByte(1); ms.WriteByte(0);
    ms.Write(BitConverter.GetBytes(1u), 0, 4); ms.Write(BitConverter.GetBytes((uint)b.Length), 0, 4); ms.Write(b, 0, b.Length);
    var bytes = ms.ToArray(); var mem = Marshal.AllocHGlobal(bytes.Length); Marshal.Copy(bytes, 0, mem, bytes.Length);
    var c = new CDS { dwData = (IntPtr)0x52454E50, cbData = bytes.Length, lpData = mem };
    SendMessageW(h, 0x4A, IntPtr.Zero, ref c); Marshal.FreeHGlobal(mem);
    var n = new CDS(); SendMessageW(h, 0, IntPtr.Zero, ref n); // the app answers first and opens then: wait for that
  }
}
'@
function Settings($auto) {
  Remove-Item $SessionRoot -Recurse -Force -ErrorAction SilentlyContinue
  New-Item $TestKey -Force | Out-Null; Set-ItemProperty $TestKey fAutosave $auto -Type DWord
}
function Close-Quiet($main) { [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]0, [IntPtr]0) | Out-Null; $script:p.WaitForExit(6000) }

try {
  New-Item $Dir -ItemType Directory -Force | Out-Null

  # A draft from the session, and a start with another file.
  Settings 1; $f = Join-Path $Dir 'draft.txt'; $g = Join-Path $Dir 'other.txt'; [IO.File]::WriteAllText($f, 'disk'); [IO.File]::WriteAllText($g, 'other')
  $m = Open $f; Show-Ghost $m; Type-Text ([Q]::VisibleEdit($m)) 'draft '
  Check 'closing with autosave does not ask' (Close-Quiet $m) $true; Close-App
  $m = Open $g; Show-Ghost $m; Check 'a start with a file shows the file' (Text ([Q]::VisibleEdit($m))) 'other'
  $tabs = [int64][Q]::SendMessageW($m, 0x8000 + 71, [IntPtr]3, [IntPtr]0); Check 'a start with a file keeps the draft in its tab' $tabs 2
  [Ipc]::Open($m, $f); Start-Sleep -Milliseconds 500; $e = [Q]::VisibleEdit($m); Check 'the draft is there' (Text $e) 'draft disk'
  Type-Text $e 'x'; Cmd $m 16; Check 'undo gives the draft back' (Text $e) 'draft disk'
  Check 'the draft keeps its unsaved mark after undo' ((Title $m).StartsWith('*')) $true
  Check 'the file on disk is as it was' ([IO.File]::ReadAllText($f)) 'disk'
  Close-App

  # An Untitled tab closed without saving, then reopened.
  Settings 0; $m = Open $g; Show-Ghost $m; Cmd $m 1; Type-Text ([Q]::VisibleEdit($m)) 'scratch'
  [Q]::PostMessageW($m, 0x8000 + 71, [IntPtr]1, [IntPtr]1) | Out-Null; $d = Dialog 30; Check 'closing the Untitled tab asks' ($d -ne [IntPtr]::Zero) $true; Answer $d 7
  Cmd $m 167; $e = [Q]::VisibleEdit($m); Check 'the Untitled tab is back with its text' (Text $e) 'scratch'
  Type-Text $e 'x'; Cmd $m 16; Check 'undo gives its text back' (Text $e) 'scratch'
  Check 'it keeps its unsaved mark after undo' ((Title $m).StartsWith('*')) $true
  Close-App
} finally {
  Clean-Up
}
if ($script:failed) { exit 1 }
