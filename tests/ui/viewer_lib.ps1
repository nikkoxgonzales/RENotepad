# Helpers for viewer_save.ps1 and viewer_reload.ps1: throwaway files of each
# kind that RE:Notepad shows in a viewer, and the app driven by messages.
# Dot-source it after lib.ps1.
Add-Type -Name VR -Namespace T -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, D cb, IntPtr l);
[DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
delegate bool D(IntPtr h, IntPtr l);
/// The first child of class cls; shown: only one with WS_VISIBLE.
public static IntPtr Find(IntPtr main, string cls, bool shown) {
  IntPtr f = IntPtr.Zero;
  EnumChildWindows(main, (h, l) => { var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64);
    if (c.ToString() == cls && (!shown || (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0)) { f = h; return false; } return true; }, IntPtr.Zero);
  return f;
}
/// Every editor of the window, shown or hidden: set or clear its modified flag.
public static void Modified(IntPtr main, bool on) {
  EnumChildWindows(main, (h, l) => { var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64);
    if (c.ToString() == "Edit") SendMessageW(h, 0xB9, (IntPtr)(on ? 1 : 0), IntPtr.Zero); return true; }, IntPtr.Zero);
}
[DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
'@
$Dir = Join-Path $env:TEMP ('renotepad-viewer-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
$Fix = Join-Path $Dir 'fixtures'
$New = Join-Path $Dir 'new'
# A key and a session folder of its own: these scripts run for minutes, and another
# UI script on this PC deletes the shared test key when it starts.
if (-not $env:RENOTEPAD_TEST_KEY) { $env:RENOTEPAD_KEY = "Software\RENotepad.Test.Viewer$PID" }
$TestKey = "HKCU:\$env:RENOTEPAD_KEY"
$SessionRoot = Join-Path $env:LOCALAPPDATA ('RENotepad\session_' + ($env:RENOTEPAD_KEY -replace '[\\.]', '_'))
$Gen = Join-Path $PSScriptRoot '..\..\scripts\gen-viewer-fixtures.ps1'
function Make-Fixtures($out, [string[]]$only) { foreach ($n in $only) { & $Gen -Out $out -Only $n 6>$null | Out-Null } }

$Views = [ordered]@{ RENotepadGate = 'gate'; RENotepadPdfView = 'pdf'; RENotepadTableView = 'table'; RENotepadImageView = 'image'; RICHEDIT50W = 'preview'; Edit = 'text' }
function View($main) { foreach ($k in $Views.Keys) { if ([T.VR]::Find($main, $k, $true) -ne [IntPtr]::Zero) { return $Views[$k] } }; 'none' }
# The view once it is $want, or what shows after 6 s: a slow codec loads after the window appears.
# The app is then done with the message that showed it: it sets, for example, read-only after that.
function Wait-View($main, $want) { for ($i = 0; $i -lt 300 -and (View $main) -ne $want; $i++) { Start-Sleep -Milliseconds 20 }; Quiet $main 0; View $main }
function Rows($main) { [int][Q]::SendMessageW([T.VR]::Find($main, 'SysListView32', $true), 0x1004, [IntPtr]::Zero, [IntPtr]::Zero) } # LVM_GETITEMCOUNT
function Hash($f) { if (Test-Path $f) { (Get-FileHash $f).Hash.Substring(0, 12) + " $((Get-Item $f).Length) B" } else { 'gone' } }
# The app's own dialog, or a system one (Save As): its handle, or zero after the wait.
function Dialog($tries = 50, $cls = 'RENotepadDialog') {
  for ($i = 0; $i -lt 5 * $tries; $i++) { $d = [Q]::Top($script:p.Id, $cls, [NullString]::Value); if ($d -ne [IntPtr]::Zero) { return $d }; Start-Sleep -Milliseconds 20 }
  [IntPtr]::Zero
}
function Quiet-App { Quiet ([Q]::Top($script:p.Id, 'RENotepad', [NullString]::Value)) }
function Answer($d, $id) { [Q]::PostMessageW($d, $WM_COMMAND, [IntPtr]$id, [IntPtr]::Zero) | Out-Null; Quiet-App }
# Cancel whatever a command asked: our dialog or the system Save As.
function Cancel-All {
  Quiet-App # a dialog of the command is open now
  for ($n = 0; $n -lt 4; $n++) { $any = $false; foreach ($c in 'RENotepadDialog', '#32770') { $d = [Q]::Top($script:p.Id, $c, [NullString]::Value); if ($d -ne [IntPtr]::Zero) { Answer $d 2; $any = $true } }; if (-not $any) { return } }
}
function Open($file, [string[]]$switch) {
  $a = @($switch | ? { $_ }) + @($(if ($file) { "`"$file`"" })) | ? { $_ }
  $script:p = if ($a) { Start-Process $Exe -ArgumentList $a -WindowStyle Hidden -PassThru } else { Start-Process $Exe -WindowStyle Hidden -PassThru }
  $m = Wait-Top $script:p.Id 'RENotepad' ([NullString]::Value); Quiet $m; $m
}
function Close-App { if ($script:p -and -not $script:p.HasExited) { Stop-Process -Id $script:p.Id -Force; $script:p.WaitForExit() } }
function Clean-Up {
  Close-App
  Remove-Item $Dir, $SessionRoot -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}
