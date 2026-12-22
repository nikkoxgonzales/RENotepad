# A viewer tab keeps its viewer, and Save never damages its file.
# For each type (PDF, XLSX, DOCX, ZIP, PNG, CSV, RTF), on copies in a temp folder:
#   - Save on the untouched tab leaves the file as it is;
#   - after another program changes the file, Reload shows it in the same
#     viewer, with the new content, and Save leaves the file as it is.
# Then: a raw text or hex view stays raw after Reload; a file that is broken
# on Reload keeps the old view; a binary file opened as text by /A, or
# reloaded after its hex view, can never be saved over.
# Usage: pwsh tests/ui/viewer_reload.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
. "$PSScriptRoot\viewer_lib.ps1"
$script:failed = $false
# A second version of each type: the "other program" writes it.
Make-Fixtures $Fix '*-small.*'
Make-Fixtures $New 'csv-typical.csv', 'xlsx-typical.xlsx', 'zip-typical.zip', 'pdf-typical.pdf', 'rtf-typical.rtf', 'docx-typical.docx', 'image-typical.jpg'
$script:tick = 2
# As a program that saves by rename does (the PDF viewer keeps the old file mapped).
function Replace-File($file, $from) { Move-Item $file "$file.old" -Force; Copy-Item $from $file; $script:tick += 2; (Get-Item $file).LastWriteTime = (Get-Date).AddSeconds($script:tick) }
# The check that runs when the user comes back to the window, and the answer Reload.
function Reload($main) {
  [Q]::PostMessageW($main, 0x1C, [IntPtr]1, [IntPtr]::Zero) | Out-Null # WM_ACTIVATEAPP
  $d = Dialog
  if ($d -eq [IntPtr]::Zero) { return $false }
  Answer $d 6; $true
}
# File > Save. A question that it asks is cancelled.
function Save($main) { Cmd $main 4; $d = Dialog 5; if ($d -ne [IntPtr]::Zero) { Answer $d 2 } }

try {
  $types = @(
    @{ N = 'PDF'; F = 'pdf-small.pdf'; G = 'pdf-typical.pdf'; V = 'pdf' }
    @{ N = 'XLSX'; F = 'xlsx-small.xlsx'; G = 'xlsx-typical.xlsx'; V = 'table' }
    @{ N = 'ZIP'; F = 'zip-small.zip'; G = 'zip-typical.zip'; V = 'table' }
    @{ N = 'CSV'; F = 'csv-small.csv'; G = 'csv-typical.csv'; V = 'table' }
    @{ N = 'DOCX'; F = 'docx-small.docx'; G = 'docx-typical.docx'; V = 'preview' }
    @{ N = 'RTF'; F = 'rtf-small.rtf'; G = 'rtf-typical.rtf'; V = 'preview' }
    @{ N = 'JPEG'; F = 'image-small.png'; G = 'image-typical.jpg'; V = 'image'; As = 'picture.png' }
  )
  foreach ($t in $types) {
    $f = Join-Path $Dir $(if ($t.As) { $t.As } else { $t.F }); Copy-Item (Join-Path $Fix $t.F) $f
    $g = Join-Path $New $t.G; $h = Hash $f
    $main = Open $f; Show-Ghost $main
    Check "$($t.N) opens in its viewer" (Wait-View $main $t.V) $t.V
    # An image saves by design (it is an editor), so its bytes may change.
    if ($t.V -ne 'image') { Save $main; Check "$($t.N): Save leaves the file as it is" (Hash $f) $h }
    Close-App
    Copy-Item (Join-Path $Fix $t.F) $f -Force
    $main = Open $f; Show-Ghost $main; $before = Rows $main
    Replace-File $f $g; $h = Hash $f
    Check "$($t.N): the change asks to reload" (Reload $main) $true
    Check "$($t.N): Reload keeps the viewer" (Wait-View $main $t.V) $t.V
    if ($t.V -eq 'table') { Check "$($t.N): Reload shows the new rows" ((Rows $main) -gt $before) $true }
    if ($t.V -ne 'image') { Save $main; Check "$($t.N): Save after Reload leaves the file as it is" (Hash $f) $h }
    Close-App
  }

  # A raw view stays raw.
  foreach ($t in @(@{ N = 'CSV raw text'; F = 'csv-small.csv'; G = 'csv-typical.csv'; Same = 'Order,' }, @{ N = 'RTF raw text'; F = 'rtf-small.rtf'; G = 'rtf-typical.rtf'; Same = '{\rtf1' }, @{ N = 'PNG hex'; F = 'image-small.png'; G = 'image-small.gif'; Same = '00000000  47' })) {
    $f = Join-Path $Dir "raw$([IO.Path]::GetExtension($t.F))"; Copy-Item (Join-Path $Fix $t.F) $f
    $g = Join-Path $New $t.G; if (-not (Test-Path $g)) { $g = Join-Path $Fix $t.G }
    $main = Open $f; Show-Ghost $main; Cmd $main 54
    Check "$($t.N): shown" (Wait-View $main 'text') 'text'
    Replace-File $f $g; $h = Hash $f
    [void](Reload $main)
    Check "$($t.N): still raw after Reload" (Wait-View $main 'text') 'text'
    Check "$($t.N): the new content" ((Text ([Q]::VisibleEdit($main))).StartsWith($t.Same)) $true
    Save $main
    if ($t.N -ne 'CSV raw text') { Check "$($t.N): Save leaves the file as it is" (Hash $f) $h }
    Close-App
  }

  # Broken on reload (half written by the other program): the old view stays, and Save writes nothing.
  foreach ($t in @(@{ N = 'XLSX'; F = 'xlsx-small.xlsx'; V = 'table' }, @{ N = 'ZIP'; F = 'zip-small.zip'; V = 'table' }, @{ N = 'DOCX'; F = 'docx-small.docx'; V = 'preview' })) {
    $f = Join-Path $Dir "broken$([IO.Path]::GetExtension($t.F))"; Copy-Item (Join-Path $Fix $t.F) $f
    $main = Open $f; Show-Ghost $main
    $bad = Join-Path $Dir 'bad.bin'; [IO.File]::WriteAllText($bad, 'half a file')
    Replace-File $f $bad; $h = Hash $f
    [void](Reload $main)
    $d = Dialog 20; Check "broken $($t.N): Reload says so" ($d -ne [IntPtr]::Zero) $true
    if ($d -ne [IntPtr]::Zero) { Answer $d 1 }
    Check "broken $($t.N): the old view stays" (Wait-View $main $t.V) $t.V
    Save $main
    Check "broken $($t.N): Save writes nothing" (Hash $f) $h
    Close-App
  }

  # A binary file shown as text or hex: no edit can reach the disk.
  $f = Join-Path $Dir 'forced.xlsx'; Copy-Item (Join-Path $Fix 'xlsx-small.xlsx') $f; $h = Hash $f
  $main = Open $f '/A'; Show-Ghost $main
  Check '/A opens a binary file as text' (Wait-View $main 'text') 'text'
  Type-Text ([Q]::VisibleEdit($main)) 'x'; Save $main
  Check '/A: Save never writes text over a binary file' (Hash $f) $h
  Close-App
  $f = Join-Path $Dir 'data.bin'; [IO.File]::WriteAllBytes($f, [byte[]](0..255 + 0..255))
  $main = Open $f; Show-Ghost $main
  [Q]::PostMessageW($main, 0x800B, [T.VR]::Find($main, 'RENotepadGate', $true), [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 500 # WM_GATE_HEX
  Check 'hex: shown' (Wait-View $main 'text') 'text'
  $f2 = Join-Path $Dir 'data2.bin'; [IO.File]::WriteAllBytes($f2, [byte[]](255..0 + 0..255)); Replace-File $f $f2; $h = Hash $f
  [void](Reload $main)
  $e = [Q]::VisibleEdit($main); if ($e -ne [IntPtr]::Zero) { Type-Text $e 'x' }
  Save $main
  Check 'hex: Save after Reload never writes over the file' (Hash $f) $h
  Close-App

  # Plain text still reloads and saves.
  $f = Join-Path $Dir 'note.txt'; [IO.File]::WriteAllText($f, 'one'); $f2 = Join-Path $Dir 'note2.txt'; [IO.File]::WriteAllText($f2, 'two')
  $main = Open $f; Show-Ghost $main; Replace-File $f $f2; [void](Reload $main); $e = [Q]::VisibleEdit($main)
  Check 'text: Reload shows the new text' (Text $e) 'two'
  Type-Text $e 'and '; Save $main
  Check 'text: Save writes' ([IO.File]::ReadAllText($f)) 'and two'
} finally {
  Clean-Up
}
if ($script:failed) { exit 1 }
