# Binary & non-text file gate (VS Code style, non-blocking) + native .xlsx viewer:
# - Valid .xlsx opens directly in the native spreadsheet viewer (RENotepadTableView).
# - Unsupported binary (.bin) shows RENotepadGate; View hex loads read-only hex dump.
# - .exe shows RENotepadGate; Open as text loads read-only text.
# - UTF-16 LE text opens directly in the editable editor without triggering the gate.
param([string]$Exe = (Join-Path $PSScriptRoot "..\..\target\debug\RENotepad.exe"))
. "$PSScriptRoot\lib.ps1"
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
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

function Write-MinimalXlsx([string]$Path) {
  $utf8 = New-Object Text.UTF8Encoding $false
  $entries = @{
    '[Content_Types].xml' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>'
    '_rels/.rels' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>'
    'xl/workbook.xml' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Budget" sheetId="1" r:id="rId1"/></sheets></workbook>'
    'xl/_rels/workbook.xml.rels' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>'
    'xl/worksheets/sheet1.xml' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Item</t></is></c><c r="B1" t="inlineStr"><is><t>Cost</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Lamp</t></is></c><c r="B2"><v>42</v></c></row></sheetData></worksheet>'
  }
  $fs = [IO.File]::Create($Path)
  try {
    $zip = New-Object IO.Compression.ZipArchive($fs, [IO.Compression.ZipArchiveMode]::Create, $false)
    try {
      foreach ($k in $entries.Keys) {
        $e = $zip.CreateEntry($k)
        $sw = New-Object IO.StreamWriter($e.Open(), $utf8)
        try { $sw.Write($entries[$k]) } finally { $sw.Dispose() }
      }
    } finally { $zip.Dispose() }
  } finally { $fs.Dispose() }
}

$Dir = Join-Path $env:TEMP ("renotepad-bingate-" + [guid]::NewGuid().ToString("N").Substring(0,8))
New-Item -ItemType Directory -Force $Dir | Out-Null
$Xlsx = Join-Path $Dir "budget.xlsx"
Write-MinimalXlsx $Xlsx
$BinSample = Join-Path $Dir "blob.bin"
[IO.File]::WriteAllBytes($BinSample, [byte[]]@(0x89,0x00,0x01,0x02,0xFE,0xED,0xFA,0xCE,0x00,0x10,0x20,0x30,0x41,0x42,0x43,0x44))
$ExeSample = Join-Path $Dir "tool.exe"
[IO.File]::WriteAllBytes($ExeSample, [byte[]]@(0x4D,0x5A,0x90,0x00,0x03,0x00,0x00,0x00,0x04,0x00,0x00,0x00,0xFF,0xFF,0x00,0x00))
$Utf16 = Join-Path $Dir "settings.reg"
[IO.File]::WriteAllText($Utf16, "Windows Registry Editor Version 5.00`r`n", [Text.Encoding]::Unicode)
$script:failed = $false
$p = $null
try {
  # 1. Valid .xlsx opens directly in native spreadsheet viewer (not binary gate)
  $p = Start-Process $Exe -ArgumentList "`"$Xlsx`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id "RENotepad" ([NullString]::Value); Start-Sleep -Milliseconds 500
  Check "opening .xlsx does NOT show RENotepadGate" ([Z.BG]::VisibleClass($main, "RENotepadGate")) ([IntPtr]::Zero)
  Check "opening .xlsx shows RENotepadTableView" ([Z.BG]::VisibleClass($main, "RENotepadTableView") -ne [IntPtr]::Zero) $true
  Check "editor is hidden behind spreadsheet viewer" ([Q]::VisibleEdit($main)) ([IntPtr]::Zero)
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 250

  # 2. Unsupported binary (.bin) shows binary gate; WM_GATE_HEX loads read-only hex dump
  $p = Start-Process $Exe -ArgumentList "`"$BinSample`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id "RENotepad" ([NullString]::Value); Start-Sleep -Milliseconds 500
  $gate = [Z.BG]::VisibleClass($main, "RENotepadGate")
  Check "opening .bin shows RENotepadGate" ($gate -ne [IntPtr]::Zero) $true
  Check "editor is hidden behind binary gate" ([Q]::VisibleEdit($main)) ([IntPtr]::Zero)
  [Q]::PostMessageW($main, 0x800B, $gate, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 400 # WM_GATE_HEX
  Check "View hex dismisses gate" ([Z.BG]::VisibleClass($main, "RENotepadGate")) ([IntPtr]::Zero)
  $ed = [Q]::VisibleEdit($main)
  Check "View hex shows binary header bytes" ((Text $ed).StartsWith("00000000  89 00 01 02")) $true
  Check "View hex edit is read-only" ([Z.BG]::IsReadOnly($ed)) $true
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 250

  # 3. .exe shows binary gate; WM_GATE_OPEN loads read-only text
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

  # 4. UTF-16 LE text file opens directly without triggering binary gate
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
