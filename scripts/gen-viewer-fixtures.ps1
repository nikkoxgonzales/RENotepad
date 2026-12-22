# Makes the viewer fixtures: each file type that RE:Notepad views, in a small,
# a typical and a large size. The content is made up and neutral (the inventory
# of a made-up shop). The output is the same at each run (Random seed 42).
# Nothing here is committed: tests/fixtures/viewers/ is in .gitignore.
# Usage: pwsh scripts/gen-viewer-fixtures.ps1 [-Out tests\fixtures\viewers] [-Force] [-Only '*-small.*']
param(
  [string]$Out = (Join-Path $PSScriptRoot '..\tests\fixtures\viewers'),
  [switch]$Force,
  [string]$Only = '*'
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type 'public static class FixtureNoise { public static void Add(byte[] b, byte[] n) { for (int k = 0; k < b.Length; k++) { if ((k & 3) == 3) continue; int v = b[k] + (n[k] & 15) - 8; b[k] = (byte)(v < 0 ? 0 : v > 255 ? 255 : v); } } }'
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$utf8 = New-Object Text.UTF8Encoding $false
$rnd = New-Object Random 42

$Items = 'Desk lamp', 'Office chair', 'Standing desk', 'Monitor arm', 'Bookshelf', 'Filing cabinet', 'Whiteboard', 'Notebook pack', 'Pen set', 'Paper ream', 'Stapler', 'Desk mat', 'Cable tray', 'Footrest', 'Plant pot', 'Wall clock'
$Cities = 'Lisbon', 'Osaka', 'Toronto', 'Nairobi', 'Lima', 'Oslo', 'Hanoi', 'Denver', 'Perth', 'Seville', 'Quebec', 'Tallinn'
$Words = 'stock', 'order', 'supplier', 'shelf', 'warehouse', 'delivery', 'invoice', 'count', 'season', 'return', 'price', 'region', 'store', 'review', 'target', 'demand', 'budget', 'quarter', 'report', 'update'
function Sentence([int]$n) { $w = 1..$n | % { $Words[$rnd.Next($Words.Count)] }; $s = ($w -join ' '); $s.Substring(0, 1).ToUpper() + $s.Substring(1) + '.' }
function Para([int]$sentences) { (1..$sentences | % { Sentence (8 + $rnd.Next(9)) }) -join ' ' }
function Need($name) { if ($name -notlike $Only) { return $null }; $p = Join-Path $Out $name; if ($Force -or -not (Test-Path $p)) { Write-Host "  $name"; return $p } return $null }
function Write-Text($p, $s) { [IO.File]::WriteAllText($p, $s, $utf8) }
function Write-Zip($p, [hashtable]$entries, [string[]]$order) {
  if (Test-Path $p) { Remove-Item $p }
  $z = [IO.Compression.ZipFile]::Open($p, 'Create')
  try {
    foreach ($k in $order) {
      $e = $z.CreateEntry($k, [IO.Compression.CompressionLevel]::Optimal)
      $e.LastWriteTime = [DateTimeOffset]::new(2026, 11, 2, 9, 30, 0, [TimeSpan]::Zero)
      $w = New-Object IO.StreamWriter ($e.Open(), $utf8); $w.Write($entries[$k]); $w.Dispose()
    }
  } finally { $z.Dispose() }
}
function Esc([string]$s) { [Security.SecurityElement]::Escape($s) }

# ---------------------------------------------------------------- plain text (the huge one opens the large-file gate)
foreach ($c in @(@{ N = 'text-small.txt'; B = 4KB }, @{ N = 'text-typical.txt'; B = 1MB }, @{ N = 'text-large.txt'; B = 8MB }, @{ N = 'text-huge.txt'; B = 40MB })) {
  if ($p = Need $c.N) {
    $sb = New-Object Text.StringBuilder; $i = 1
    while ($sb.Length -lt $c.B) { [void]$sb.Append("$i`t$(Sentence (6 + ($i % 11)))`r`n"); $i++ }
    Write-Text $p $sb.ToString()
  }
}

# ---------------------------------------------------------------- Markdown
function Md-Section([int]$k) {
  $rows = (1..5 | % { "| $($Items[($k + $_) % $Items.Count]) | $($Cities[($k * 3 + $_) % $Cities.Count]) | $(10 + ($k * 7 + $_ * 13) % 90) |" }) -join "`n"
@"
## Section $k`: $($Cities[$k % $Cities.Count]) store

$(Para 3) Read the **weekly count** and the *open orders* before the review. See [the guide](https://example.com/guide/$k).

- Check the shelf labels
- [x] Count the returns
- [ ] Send the order to the supplier
  - Use the ``order-$k`` template

> [!NOTE]
> $(Sentence 10)

| Item | City | Stock |
|------|------|------:|
$rows

``````python
def restock(item, count=$k):
    # Order more when the stock is low
    return {"item": item, "count": count * 2}
``````

"@
}
foreach ($c in @(@{ N = 'markdown-small.md'; B = 3KB }, @{ N = 'markdown-typical.md'; B = 60KB }, @{ N = 'markdown-large.md'; B = 300KB })) {
  if ($p = Need $c.N) {
    $sb = New-Object Text.StringBuilder
    [void]$sb.Append("---`ntitle: Store inventory`nowner: Operations team`ntags: [inventory, weekly]`n---`n# Store inventory`n`n$(Para 2)`n`n")
    $k = 1; while ($sb.Length -lt $c.B) { [void]$sb.Append((Md-Section $k)); $k++ }
    Write-Text $p $sb.ToString()
  }
}

# ---------------------------------------------------------------- JSON, JSONL, .env, .ini
function Json-Record([int]$i) { "{`"id`":$i,`"item`":`"$($Items[$i % $Items.Count])`",`"city`":`"$($Cities[$i % $Cities.Count])`",`"stock`":$(($i * 37) % 500),`"price`":$((($i * 13) % 9000) / 100),`"active`":$(if ($i % 3) { 'true' } else { 'false' }),`"tags`":[`"$($Words[$i % $Words.Count])`",`"$($Words[($i + 5) % $Words.Count])`"],`"note`":null}" }
foreach ($c in @(@{ N = 'json-small.json'; R = 12 }, @{ N = 'json-typical.json'; R = 6000 }, @{ N = 'json-large.json'; R = 40000 })) {
  if ($p = Need $c.N) { Write-Text $p ('{"store":"Main","items":[' + ((1..$c.R | % { Json-Record $_ }) -join ',') + ']}') }
}
if ($p = Need 'jsonl-typical.jsonl') { Write-Text $p (((1..20000) | % { Json-Record $_ }) -join "`r`n") }
if ($p = Need 'env-small.env') {
  Write-Text $p @"
# Store service settings
export APP_NAME="inventory"
APP_PORT=8080
DATABASE_URL=postgres://app:example@`${DB_HOST}:5432/inventory
FEATURE_RESTOCK='on' # weekly job
LOG_LEVEL=info
"@
}
if ($p = Need 'ini-typical.ini') {
  $sb = New-Object Text.StringBuilder
  for ($i = 1; $sb.Length -lt 500KB; $i++) { [void]$sb.Append("[store.$i]`r`n; $($Cities[$i % $Cities.Count]) branch`r`nname = `"$($Cities[$i % $Cities.Count]) $i`"`r`nenabled = true`r`nshelves = $(($i * 7) % 90)`r`n`r`n") }
  Write-Text $p $sb.ToString()
}

# ---------------------------------------------------------------- CSV / TSV
function Csv-File($p, [int]$rows, [string]$d) {
  $sb = New-Object Text.StringBuilder
  [void]$sb.Append((('Order', 'Date', 'Item', 'City', 'Quantity', 'Unit price', 'Total', 'Note') -join $d) + "`r`n")
  for ($i = 1; $i -le $rows; $i++) {
    $q = 1 + ($i * 7) % 40; $u = 5 + ($i * 13) % 300
    $note = if ($i % 9 -eq 0) { '"Gift wrap, deliver after 5 pm"' } else { $Words[$i % $Words.Count] }
    [void]$sb.Append((("SO-$(100000 + $i)", "2026-$('{0:00}' -f (1 + $i % 12))-$('{0:00}' -f (1 + $i % 28))", $Items[$i % $Items.Count], $Cities[$i % $Cities.Count], $q, "$u.50", "$($q * $u).00", $note) -join $d) + "`r`n")
  }
  Write-Text $p $sb.ToString()
}
if ($p = Need 'csv-small.csv') { Csv-File $p 40 ',' }
if ($p = Need 'csv-typical.csv') { Csv-File $p 10000 ',' }
if ($p = Need 'csv-large.csv') { Csv-File $p 200000 ',' }
if ($p = Need 'tsv-typical.tsv') { Csv-File $p 10000 "`t" }

# ---------------------------------------------------------------- RTF
function Rtf-File($p, [int]$bytes) {
  $sb = New-Object Text.StringBuilder
  [void]$sb.Append('{\rtf1\ansi\deff0{\fonttbl{\f0\fswiss Segoe UI;}{\f1\fmodern Consolas;}}{\colortbl;\red31\green111\blue235;\red0\green128\blue0;}' + "`r`n")
  [void]$sb.Append('\pard\sa200\b\fs36 Store inventory\b0\fs22\par' + "`r`n")
  for ($k = 1; $sb.Length -lt $bytes; $k++) {
    [void]$sb.Append("\pard\sa120\b\fs28\cf1 Section $k\cf0\b0\fs22\par`r`n")
    [void]$sb.Append("\pard\sa120 $(Para 4) \i Checked by the $($Cities[$k % $Cities.Count]) team.\i0\par`r`n")
    if ($k % 3 -eq 0) {
      foreach ($r in 0..3) {
        [void]$sb.Append("\trowd\trgaph108\cellx3000\cellx6000\cellx8000`r`n")
        $cells = if ($r -eq 0) { '\b Item\b0', '\b City\b0', '\b Stock\b0' } else { $Items[($k + $r) % $Items.Count], $Cities[($k + $r) % $Cities.Count], "$(($k * $r * 7) % 400)" }
        [void]$sb.Append("\pard\intbl $($cells -join '\cell ')\cell\row`r`n")
      }
      [void]$sb.Append("\pard\par`r`n")
    }
    [void]$sb.Append("\pard\f1\fs20\cf2 restock(item, count=$k)\f0\fs22\cf0\par`r`n")
  }
  [void]$sb.Append('}')
  [IO.File]::WriteAllText($p, $sb.ToString(), [Text.Encoding]::ASCII)
}
if ($p = Need 'rtf-small.rtf') { Rtf-File $p 3KB }
if ($p = Need 'rtf-typical.rtf') { Rtf-File $p 200KB }
if ($p = Need 'rtf-large.rtf') { Rtf-File $p 3MB }

# ---------------------------------------------------------------- PDF (text, a box and a line on each page)
function Pdf-File($p, [int]$pages) {
  $sb = New-Object Text.StringBuilder; $off = @{}
  [void]$sb.Append("%PDF-1.4`n")
  $obj = { param($n, $body) $off[$n] = $sb.Length; [void]$sb.Append("$n 0 obj`n$body`nendobj`n") }
  & $obj 1 '<< /Type /Catalog /Pages 2 0 R >>'
  $kids = (0..($pages - 1) | % { "$(5 + 2 * $_) 0 R" }) -join ' '
  & $obj 2 "<< /Type /Pages /Kids [$kids] /Count $pages >>"
  & $obj 3 '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>'
  & $obj 4 '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>'
  for ($i = 0; $i -lt $pages; $i++) {
    $lines = (1..40 | % { "($(Sentence (9 + $rnd.Next(5)))) Tj T*" }) -join "`n"
    $s = "0.93 0.95 0.98 rg 60 742 492 34 re f`nBT /F2 18 Tf 0.1 0.2 0.4 rg 72 752 Td (Store inventory - page $($i + 1) of $pages) Tj ET`n0.6 0.6 0.6 RG 1 w 72 730 m 540 730 l S`nBT /F1 10 Tf 0 0 0 rg 72 710 Td 15 TL`n$lines`nET`n"
    & $obj (5 + 2 * $i) "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents $(6 + 2 * $i) 0 R >>"
    & $obj (6 + 2 * $i) "<< /Length $($s.Length) >>`nstream`n$($s)endstream"
  }
  $n = 5 + 2 * $pages; $x = $sb.Length
  [void]$sb.Append("xref`n0 $n`n0000000000 65535 f `n")
  for ($k = 1; $k -lt $n; $k++) { [void]$sb.Append(('{0:D10} 00000 n ' -f $off[$k]) + "`n") }
  [void]$sb.Append("trailer`n<< /Size $n /Root 1 0 R >>`nstartxref`n$x`n%%EOF`n")
  [IO.File]::WriteAllText($p, $sb.ToString(), [Text.Encoding]::ASCII)
}
if ($p = Need 'pdf-small.pdf') { Pdf-File $p 2 }
if ($p = Need 'pdf-typical.pdf') { Pdf-File $p 30 }
if ($p = Need 'pdf-large.pdf') { Pdf-File $p 400 }

# ---------------------------------------------------------------- XLSX (two sheets, inline strings)
function Col([int]$c) { [string][char](65 + $c) }
function Sheet-Xml([int]$rows) {
  $sb = New-Object Text.StringBuilder
  [void]$sb.Append('<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>')
  $hdr = 'Order', 'Item', 'City', 'Quantity', 'Unit price', 'Total', 'Shipped'
  [void]$sb.Append('<row r="1">'); for ($c = 0; $c -lt $hdr.Count; $c++) { [void]$sb.Append("<c r=`"$(Col $c)1`" t=`"inlineStr`"><is><t>$($hdr[$c])</t></is></c>") }; [void]$sb.Append('</row>')
  for ($i = 1; $i -le $rows; $i++) {
    $r = $i + 1; $q = 1 + ($i * 7) % 40; $u = 5 + ($i * 13) % 300
    [void]$sb.Append("<row r=`"$r`"><c r=`"A$r`" t=`"inlineStr`"><is><t>SO-$(100000 + $i)</t></is></c><c r=`"B$r`" t=`"inlineStr`"><is><t>$($Items[$i % $Items.Count])</t></is></c><c r=`"C$r`" t=`"inlineStr`"><is><t>$($Cities[$i % $Cities.Count])</t></is></c><c r=`"D$r`"><v>$q</v></c><c r=`"E$r`"><v>$u.5</v></c><c r=`"F$r`"><v>$($q * $u + $q / 2)</v></c><c r=`"G$r`" t=`"b`"><v>$($i % 2)</v></c></row>")
  }
  [void]$sb.Append('</sheetData></worksheet>'); $sb.ToString()
}
function Xlsx-File($p, [int]$rows) {
  $r = 1
  $summary = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>' +
    '<row r="1"><c r="A1" t="inlineStr"><is><t>City</t></is></c><c r="B1" t="inlineStr"><is><t>Orders</t></is></c></row>' +
    (($Cities | % { $r++; "<row r=`"$r`"><c r=`"A$r`" t=`"inlineStr`"><is><t>$_</t></is></c><c r=`"B$r`"><v>$($r * 17)</v></c></row>" }) -join '') + '</sheetData></worksheet>'
  Write-Zip $p @{
    '[Content_Types].xml' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>'
    '_rels/.rels' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>'
    'xl/workbook.xml' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Orders" sheetId="1" r:id="rId1"/><sheet name="Summary" sheetId="2" r:id="rId2"/></sheets></workbook>'
    'xl/_rels/workbook.xml.rels' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>'
    'xl/worksheets/sheet1.xml' = (Sheet-Xml $rows)
    'xl/worksheets/sheet2.xml' = $summary
  } @('[Content_Types].xml', '_rels/.rels', 'xl/workbook.xml', 'xl/_rels/workbook.xml.rels', 'xl/worksheets/sheet1.xml', 'xl/worksheets/sheet2.xml')
}
if ($p = Need 'xlsx-small.xlsx') { Xlsx-File $p 40 }
if ($p = Need 'xlsx-typical.xlsx') { Xlsx-File $p 5000 }
if ($p = Need 'xlsx-large.xlsx') { Xlsx-File $p 50000 }

# ---------------------------------------------------------------- DOCX (title, headings, bold runs, tables)
function W-P([string]$text, [string]$style) {
  $ppr = if ($style) { "<w:pPr><w:pStyle w:val=`"$style`"/></w:pPr>" } else { '' }
  "<w:p>$ppr<w:r><w:t xml:space=`"preserve`">$(Esc $text)</w:t></w:r></w:p>"
}
function Docx-File($p, [int]$sections) {
  $sb = New-Object Text.StringBuilder
  [void]$sb.Append('<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>')
  [void]$sb.Append((W-P 'Store inventory report' 'Title'))
  for ($k = 1; $k -le $sections; $k++) {
    [void]$sb.Append((W-P "Section $k`: $($Cities[$k % $Cities.Count]) store" 'Heading1'))
    [void]$sb.Append("<w:p><w:r><w:rPr><w:b/></w:rPr><w:t xml:space=`"preserve`">Summary: </w:t></w:r><w:r><w:t>$(Esc (Para 3))</w:t></w:r></w:p>")
    [void]$sb.Append((W-P 'Open orders' 'Heading2'))
    [void]$sb.Append((W-P (Para 5) ''))
    if ($k % 2 -eq 0) {
      [void]$sb.Append('<w:tbl>')
      foreach ($r in 0..4) {
        $cells = if ($r -eq 0) { 'Item', 'City', 'Stock' } else { $Items[($k + $r) % $Items.Count], $Cities[($k + $r) % $Cities.Count], "$(($k * $r * 7) % 400)" }
        [void]$sb.Append('<w:tr>' + (($cells | % { "<w:tc>$(W-P $_ '')</w:tc>" }) -join '') + '</w:tr>')
      }
      [void]$sb.Append('</w:tbl>')
    }
    [void]$sb.Append((W-P (Para 4) ''))
  }
  [void]$sb.Append('</w:body></w:document>')
  Write-Zip $p @{
    '[Content_Types].xml' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>'
    '_rels/.rels' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>'
    'word/document.xml' = $sb.ToString()
  } @('[Content_Types].xml', '_rels/.rels', 'word/document.xml')
}
if ($p = Need 'docx-small.docx') { Docx-File $p 2 }
if ($p = Need 'docx-typical.docx') { Docx-File $p 40 }
if ($p = Need 'docx-large.docx') { Docx-File $p 400 }

# ---------------------------------------------------------------- ZIP
function Zip-File($p, [int]$n) {
  $e = @{}; $order = New-Object Collections.Generic.List[string]
  for ($i = 1; $i -le $n; $i++) {
    $name = "inventory/$($Cities[$i % $Cities.Count].ToLower())/report-$('{0:D5}' -f $i).$(('txt', 'csv', 'md', 'json')[$i % 4])"
    $e[$name] = (Para (1 + $i % 6)); $order.Add($name)
  }
  Write-Zip $p $e $order.ToArray()
}
if ($p = Need 'zip-small.zip') { Zip-File $p 12 }
if ($p = Need 'zip-typical.zip') { Zip-File $p 1000 }
if ($p = Need 'zip-large.zip') { Zip-File $p 20000 }

# ---------------------------------------------------------------- Images
function Picture($p, [int]$w, [int]$h, $fmt) {
  $bmp = New-Object Drawing.Bitmap $w, $h
  $g = [Drawing.Graphics]::FromImage($bmp); $g.SmoothingMode = 'AntiAlias'
  $rect = New-Object Drawing.Rectangle 0, 0, $w, $h
  $bg = New-Object Drawing.Drawing2D.LinearGradientBrush $rect, ([Drawing.Color]::FromArgb(36, 72, 120)), ([Drawing.Color]::FromArgb(240, 170, 90)), 35
  $g.FillRectangle($bg, $rect)
  $r2 = New-Object Random 7
  for ($i = 0; $i -lt 60; $i++) {
    $s = [int]($w / 20 + $r2.Next([int]($w / 8)))
    $b = New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(70 + $r2.Next(100), $r2.Next(256), $r2.Next(256), $r2.Next(256)))
    $g.FillEllipse($b, $r2.Next($w), $r2.Next($h), $s, $s); $b.Dispose()
  }
  $font = New-Object Drawing.Font 'Segoe UI', ([float]($h / 14)), ([Drawing.FontStyle]::Bold), ([Drawing.GraphicsUnit]::Pixel)
  $g.DrawString('Store inventory', $font, [Drawing.Brushes]::White, [float]($w / 16), [float]($h / 12))
  $g.Dispose()
  # Fine noise, so the file has the weight of a photo.
  $data = $bmp.LockBits($rect, 'ReadWrite', [Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $buf = New-Object byte[] ($data.Stride * $h); [Runtime.InteropServices.Marshal]::Copy($data.Scan0, $buf, 0, $buf.Length)
  $noise = New-Object byte[] $buf.Length; $r2.NextBytes($noise)
  [FixtureNoise]::Add($buf, $noise)
  [Runtime.InteropServices.Marshal]::Copy($buf, 0, $data.Scan0, $buf.Length); $bmp.UnlockBits($data)
  $bmp.Save($p, $fmt); $bmp.Dispose()
}
if ($p = Need 'image-small.png') { Picture $p 640 400 ([Drawing.Imaging.ImageFormat]::Png) }
if ($p = Need 'image-typical.jpg') { Picture $p 1920 1080 ([Drawing.Imaging.ImageFormat]::Jpeg) }
if ($p = Need 'image-large.jpg') { Picture $p 6000 4000 ([Drawing.Imaging.ImageFormat]::Jpeg) } # 24 megapixels, under the 10 MB gate
if ($p = Need 'image-small.gif') { Picture $p 480 300 ([Drawing.Imaging.ImageFormat]::Gif) }
if ($p = Need 'image-small.bmp') { Picture $p 480 300 ([Drawing.Imaging.ImageFormat]::Bmp) }
function Svg-File($p, [int]$shapes) {
  $sb = New-Object Text.StringBuilder
  [void]$sb.Append('<svg xmlns="http://www.w3.org/2000/svg" width="800" height="500" viewBox="0 0 800 500"><rect width="800" height="500" fill="#f4f6fa"/>')
  [void]$sb.Append('<text x="40" y="60" font-family="Segoe UI" font-size="32" font-weight="bold" fill="#24487a">Orders by city</text>')
  for ($i = 0; $i -lt $shapes; $i++) {
    $x = 40 + ($i % 24) * 30; $h = 40 + ($i * 37) % 300
    [void]$sb.Append("<rect x=`"$x`" y=`"$(460 - $h)`" width=`"22`" height=`"$h`" rx=`"3`" fill=`"hsl($(($i * 23) % 360),55%,55%)`" opacity=`"0.85`"/>")
  }
  [void]$sb.Append('<line x1="30" y1="460" x2="770" y2="460" stroke="#556" stroke-width="2"/></svg>')
  Write-Text $p $sb.ToString()
}
if ($p = Need 'svg-small.svg') { Svg-File $p 24 }
if ($p = Need 'svg-typical.svg') { Svg-File $p 3000 }

# ---------------------------------------------------------------- binary, for the binary gate
if ($p = Need 'binary-typical.bin') { $b = New-Object byte[] (256KB); $rnd.NextBytes($b); [IO.File]::WriteAllBytes($p, $b) }

"fixtures in $Out"
