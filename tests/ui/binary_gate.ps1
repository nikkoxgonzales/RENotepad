# Binary & non-text file gate (VS Code style, non-blocking):
# .xlsx / .exe / extensionless binary show RENotepadGate; View hex opens
# instant read-only hex; Open as text opens read-only text; UTF-16 LE text
# opens directly in the editor without triggering the binary gate.
param([string]$Exe = (Join-Path $PSScriptRoot "..\..\target\debug\RENotepad.exe"))
. "$PSScriptRoot\lib.ps1"
Add-Type -Name BG -Namespace Z -MemberDefinition @'
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
delegate bool Cb(IntPtr h, IntPtr l);
public static IntPtr VisibleClass(IntPtr main, string cls) {
  IntPtr f = IntPtr.Zero;
  EnumChildWindows(main, (h, l) => {
    var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64);
    if (c.ToString() == cls && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0) { f = h; return false; }
    return true;
  }, IntPtr.Zero);
  return f;
}
public static bool IsReadOnly(IntPtr edit) {
  return (GetWindowLongPtrW(edit, -16).ToInt64() & 0x0800) != 0;
}
'@
$Dir = Join-Path $env:TEMP ("renotepad-bingate-" + [guid]::NewGuid().ToString("N").Substring(0,8))
New-Item -ItemType Directory -Force $Dir | Out-Null
$Xlsx = Join-Path $Dir "budget.xlsx"
[IO.File]::WriteAllBytes($Xlsx, [byte[]]@(0x50,0x4B,0x03,0x04,0x14,0x00,0x06,0x00,0x08,0x00,0x00,0x00,0x21,0x00,0x41,0x42))
$ExeSample = Join-Path $Dir "tool.exe"
[IO.File]::WriteAllBytes($ExeSample, [byte[]]@(0x4D,0x5A,0x90,0x00,0x03,0x00,0x00,0x00,0x04,0x00,0x00,0x00,0xFF,0xFF,0x00,0x00))
$Utf16 = Join-Path $Dir "settings.reg"
[IO.File]::WriteAllText($Utf16, "Windows Registry Editor Version 5.00`r`n", [Text.Encoding]::Unicode)
$script:failed = $false
try {
  # 1. .xlsx shows binary gate; WM_GATE_HEX loads read-only hex dump
  $p = Start-Process $Exe -ArgumentList "`"$Xlsx`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id "RENotepad" ([NullString]::Value); Start-Sleep -Milliseconds 500
  $gate = [Z.BG]::VisibleClass($main, "RENotepadGate")
  Check "opening .xlsx shows RENotepadGate" ($gate -ne [IntPtr]::Zero) $true
  Check "editor is hidden behind binary gate" ([Q]::VisibleEdit($main)) ([IntPtr]::Zero)
  [Q]::PostMessageW($main, 0x800B, $gate, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 400 # WM_GATE_HEX
  Check "View hex dismisses gate" ([Z.BG]::VisibleClass($main, "RENotepadGate")) ([IntPtr]::Zero)
  $ed = [Q]::VisibleEdit($main)
  Check "View hex shows PK ZIP header" ((Text $ed).StartsWith("00000000  50 4B 03 04")) $true
  Check "View hex edit is read-only" ([Z.BG]::IsReadOnly($ed)) $true
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 250

  # 2. .exe shows binary gate; WM_GATE_OPEN loads read-only text
  $p = Start-Process $Exe -ArgumentList "`"$ExeSample`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id "RENotepad" ([NullString]::Value); Start-Sleep -Milliseconds 500
  $gate = [Z.BG]::VisibleClass($main, "RENotepadGate")
  Check "opening .exe shows RENotepadGate" ($gate -ne [IntPtr]::Zero) $true
  [Q]::PostMessageW($main, 0x8008, $gate, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 400 # WM_GATE_OPEN
  Check "Open as text dismisses gate" ([Z.BG]::VisibleClass($main, "RENotepadGate")) ([IntPtr]::Zero)
  $ed = [Q]::VisibleEdit($main)
  Check "Open as text loads MZ header" ((Text $ed).StartsWith("MZ")) $true
  Check "Open as text edit is read-only (protects binary)" ([Z.BG]::IsReadOnly($ed)) $true
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 250

  # 3. UTF-16 LE text file opens directly without triggering binary gate
  $p = Start-Process $Exe -ArgumentList "`"$Utf16`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id "RENotepad" ([NullString]::Value); Start-Sleep -Milliseconds 500
  Check "UTF-16 LE .reg does NOT trigger binary gate" ([Z.BG]::VisibleClass($main, "RENotepadGate")) ([IntPtr]::Zero)
  $ed = [Q]::VisibleEdit($main)
  Check "UTF-16 LE .reg opens directly in editable editor" ((Text $ed).Contains("Windows Registry Editor") -and -not [Z.BG]::IsReadOnly($ed)) $true
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue }
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }