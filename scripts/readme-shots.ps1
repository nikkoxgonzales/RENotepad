# Makes the pictures of README.md and README.zh-CN.md (docs/screenshots/).
# Each picture is one tests/ui/shot.ps1 run on a made-up project, "garden-planner",
# which this script writes into a temp folder and deletes at the end. No window
# takes the focus. The runs use a test key of their own.
# Then pack them without loss: python -m pip install pyoxipng, and
#   python -c "import oxipng,glob; [oxipng.optimize(f, level=6) for f in glob.glob('docs/screenshots/*.png')]"
# Usage: pwsh scripts/readme-shots.ps1 [-Exe target\release\RENotepad.exe] [-Out docs\screenshots] [-Only 'viewer-*'] [-KeepSamples]
param(
  [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\RENotepad.exe'),
  [string]$Out = (Join-Path $PSScriptRoot '..\docs\screenshots'),
  [string]$Only = '*',
  [switch]$KeepSamples
)
$ErrorActionPreference = 'Stop'
$Started = Get-Date
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$env:RENOTEPAD_TEST_KEY = "Software\RENotepad.Test.Readme$PID"
Add-Type -AssemblyName System.Drawing, System.IO.Compression, System.IO.Compression.FileSystem

# ---------------------------------------------------------------- the made-up project
$Temp = Join-Path $env:TEMP "renotepad-readme-shots-$PID"
$Dir = Join-Path $Temp 'garden-planner'
$utf8 = New-Object Text.UTF8Encoding $false
function Put($name, [string]$text) {
  $f = Join-Path $Dir $name
  New-Item -ItemType Directory -Force (Split-Path $f) | Out-Null
  [IO.File]::WriteAllText($f, ($text -replace "`r?`n", "`r`n"), $utf8)
}
function Put-Zip($name, $entries, $when = [DateTimeOffset]::new(2026, 4, 12, 9, 30, 0, [TimeSpan]::Zero)) {
  $f = Join-Path $Dir $name
  New-Item -ItemType Directory -Force (Split-Path $f) | Out-Null
  $z = [IO.Compression.ZipFile]::Open($f, 'Create')
  try {
    foreach ($k in $entries.Keys) {
      $e = $z.CreateEntry($k, [IO.Compression.CompressionLevel]::Optimal); $e.LastWriteTime = $when
      $w = New-Object IO.StreamWriter ($e.Open(), $utf8); $w.Write($entries[$k]); $w.Dispose()
      $when = $when.AddHours(29).AddMinutes(17)
    }
  } finally { $z.Dispose() }
}

Put 'src/planner.py' @'
"""Plan when to sow, water and harvest each garden bed."""

from dataclasses import dataclass, field
from datetime import date, timedelta

FROST_FREE = date(2026, 4, 15)  # last frost in a normal year


@dataclass
class Bed:
    name: str
    crop: str
    days_to_harvest: int
    sown: date = FROST_FREE
    notes: list[str] = field(default_factory=list)

    @property
    def harvest(self) -> date:
        return self.sown + timedelta(days=self.days_to_harvest)


def next_harvests(beds: list[Bed], today: date, limit=3):
    """The beds to pick first, soonest at the top."""
    ready = [bed for bed in beds if bed.harvest >= today]
    return sorted(ready, key=lambda bed: bed.harvest)[:limit]


if __name__ == "__main__":
    beds = [
        Bed("North", "Radish", 28),
        Bed("South", "Tomato", 80, notes=["needs stakes"]),
        Bed("Path", "Lettuce", 45),
    ]
    for bed in next_harvests(beds, date.today()):
        print(f"{bed.harvest:%d %b}  {bed.crop}, {bed.name} bed")
'@
Put 'src/watering.rs' @'
//! Decides which beds need water today.

use std::collections::BTreeMap;

/// Litres per square metre, by soil type.
const NEED: [(&str, f32); 3] = [("clay", 3.5), ("loam", 5.0), ("sand", 7.5)];

#[derive(Debug, Clone, PartialEq)]
pub struct Bed {
    pub name: String,
    pub soil: String,
    pub area_m2: f32,
    pub rain_mm: f32,
}

impl Bed {
    /// One millimetre of rain is one litre per square metre.
    pub fn litres(&self) -> Option<f32> {
        let (_, need) = NEED.iter().find(|(soil, _)| *soil == self.soil)?;
        Some(((need - self.rain_mm) * self.area_m2).max(0.0))
    }
}

pub fn plan(beds: &[Bed]) -> BTreeMap<&str, f32> {
    beds.iter()
        .filter_map(|bed| Some((bed.name.as_str(), bed.litres()?)))
        .filter(|(_, litres)| *litres > 0.0)
        .collect()
}
'@
Put 'src/harvest.sql' @'
-- Kilograms per crop, best first
SELECT crop,
       SUM(kg)       AS total_kg,
       COUNT(*)      AS pickings
FROM   harvest
WHERE  picked >= '2026-05-01'
GROUP  BY crop
HAVING SUM(kg) > 2.5
ORDER  BY total_kg DESC;
'@
Put 'garden.toml' @'
# Settings of the garden planner
[garden]
name = "Back garden"
beds = 6
frost_free = 2026-04-15

[watering]
enabled = true
start = "06:30"
litres_per_m2 = 5.0
skip_after_rain_mm = 4
'@
Put 'data/beds.json' @'
{
  "beds": [
    { "name": "North", "crop": "Radish", "sun": 5.5, "covered": false },
    { "name": "South", "crop": "Tomato", "sun": 8, "covered": true }
  ]
}
'@
Put 'notes.txt' @'
Garden notes

- Turn the compost on Saturday
- Order more plant labels
- The north bed stays wet: sow the carrots in the south bed
'@
Put 'README.md' @'
---
season: Spring 2026
beds: 6
---

# Garden planner

A small plan for **six beds**, from the first seed to the *last* tomato.

## This week

- [x] Sow radish in the north bed
- [x] Fix the rain barrel
- [ ] Plant out the lettuce
- [ ] Put stakes next to the tomatoes

> [!TIP]
> Water early in the morning. Less of it dries up.

| Bed   | Crop    | Harvest |
|-------|---------|--------:|
| North | Radish  |  13 May |
| Path  | Lettuce |  30 May |
| South | Tomato  |   4 Jul |

```python
for bed in next_harvests(beds, today):
    print(bed.name, bed.harvest)
```
'@
Put 'docs/soil.md' "# Soil`n`nClay in the north, sand in the south.`n"
Put 'docs/harvest-log.md' @'
# Harvest log

The **best week** so far: 4.7 kg from three beds.

| Date   | Bed   | Crop    |     Kg |
|--------|-------|---------|-------:|
| 13 May | North | Radish  |    1.2 |
| 14 May | Path  | Lettuce |    0.8 |
| 16 May | Fence | Spinach |    2.7 |

> [!NOTE]
> Pick the spinach before it flowers.

1. Weigh each basket
2. Write it down the same day
'@
Put 'docs/seed-list.txt' "Radish`nLettuce`nTomato`n"
Put 'data/harvest-2025.csv' "Bed,Crop,Kg`nNorth,Radish,3.1`n"
Put 'build/.editorconfig' "root = true`n[*]`nindent_style = space`nindent_size = 2`n"
Put 'build/deploy.sh' ((@'
#!/usr/bin/env bash
# Copy the planner to the garden computer
set -euo pipefail

target="${1:-greenhouse}"
files=(src garden.toml data)

for item in "${files[@]}"; do
  if [[ -e "$item" ]]; then
    echo "copy $item"
    rsync -a "$item" "$target:/srv/garden/"
  else
~~echo "missing: $item"~~# tabs, not spaces
~~exit 1
  fi
done

echo "done:   $target"
'@) -replace '~~', "`t")

# A CSV with enough rows to scroll.
$crops = 'Radish', 'Lettuce', 'Tomato', 'Carrot', 'Spinach', 'Bean', 'Courgette', 'Beetroot', 'Chard', 'Pea'
$beds = 'North', 'South', 'Path', 'Fence', 'Shed', 'Pond'
$csv = 'Date,Bed,Crop,Kilograms,Pieces,Note'
for ($i = 0; $i -lt 160; $i++) {
  $d = ([datetime]'2026-05-02').AddDays([int]($i * 0.8)).ToString('yyyy-MM-dd', [cultureinfo]::InvariantCulture)
  $kg = (0.4 + (($i * 37) % 53) / 10).ToString('0.0', [cultureinfo]::InvariantCulture)
  $note = ('', '', 'first of the year', '', 'gave half away', '', '', '"small, but sweet"')[$i % 8]
  $csv += "`n$d,$($beds[($i * 5) % 6]),$($crops[($i * 7) % 10]),$kg,$(3 + ($i * 11) % 40),$note"
}
Put 'data/harvest.csv' $csv

# XLSX with three sheets.
function Sheet($rows) {
  $x = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>'
  $r = 0
  foreach ($row in $rows) {
    $r++; $c = 0; $x += "<row r='$r'>"
    foreach ($v in $row) {
      $ref = "$([char](65 + $c))$r"; $c++
      $x += if ($v -is [string]) { "<c r='$ref' t='inlineStr'><is><t>$v</t></is></c>" } else { "<c r='$ref'><v>$($v.ToString([cultureinfo]::InvariantCulture))</v></c>" }
    }
    $x += '</row>'
  }
  $x + '</sheetData></worksheet>'
}
$plan = @(, @('Bed', 'Crop', 'Plants', 'Seed cost', 'Expected kg', 'Value', 'Sown', 'Harvest'))
for ($i = 0; $i -lt 48; $i++) {
  $n = 6 + ($i * 7) % 30; $kg = [math]::Round($n * (0.2 + ($i % 7) / 10), 1); $sow = ([datetime]'2026-03-14').AddDays($i * 2)
  $plan += , @($beds[$i % 6], $crops[($i * 3) % 10], $n, [math]::Round(1.2 + ($i % 9) * 0.35, 2), $kg, [math]::Round($kg * 3.4, 2), $sow.ToString('yyyy-MM-dd'), $sow.AddDays(30 + ($i * 13) % 60).ToString('yyyy-MM-dd'))
}
$costs = @(@('Item', 'Cost'), @('Compost', 42.5), @('Labels', 6.0), @('Stakes', 18.9))
$ns = 'http://schemas.openxmlformats.org'
$xml = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
$names = 'Planting plan', 'Costs', 'Last year'
Put-Zip 'data/season.xlsx' ([ordered]@{
  '[Content_Types].xml' = "$xml<Types xmlns='$ns/package/2006/content-types'><Default Extension='rels' ContentType='application/vnd.openxmlformats-package.relationships+xml'/><Default Extension='xml' ContentType='application/xml'/><Override PartName='/xl/workbook.xml' ContentType='application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml'/>$((1..3 | % { "<Override PartName='/xl/worksheets/sheet$_.xml' ContentType='application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml'/>" }) -join '')</Types>"
  '_rels/.rels' = "$xml<Relationships xmlns='$ns/package/2006/relationships'><Relationship Id='rId1' Type='$ns/officeDocument/2006/relationships/officeDocument' Target='xl/workbook.xml'/></Relationships>"
  'xl/workbook.xml' = "$xml<workbook xmlns='$ns/spreadsheetml/2006/main' xmlns:r='$ns/officeDocument/2006/relationships'><sheets>$((1..3 | % { "<sheet name='$($names[$_ - 1])' sheetId='$_' r:id='rId$_'/>" }) -join '')</sheets></workbook>"
  'xl/_rels/workbook.xml.rels' = "$xml<Relationships xmlns='$ns/package/2006/relationships'>$((1..3 | % { "<Relationship Id='rId$_' Type='$ns/officeDocument/2006/relationships/worksheet' Target='worksheets/sheet$_.xml'/>" }) -join '')</Relationships>"
  'xl/worksheets/sheet1.xml' = (Sheet $plan)
  'xl/worksheets/sheet2.xml' = (Sheet $costs)
  'xl/worksheets/sheet3.xml' = (Sheet $costs)
})

# DOCX: title, headings, bold and italic runs, a table between two paragraphs, a footnote with its mark.
function Run($t, $pr = '') { "<w:r>$(if ($pr) { "<w:rPr>$pr</w:rPr>" })<w:t xml:space='preserve'>$t</w:t></w:r>" }
function Para($inner, $style = '') { "<w:p>$(if ($style) { "<w:pPr><w:pStyle w:val='$style'/></w:pPr>" })$inner</w:p>" }
$tbl = '<w:tbl>' + ((@('Bed', 'Crop', 'Harvest'), @('North', 'Radish', '13 May'), @('Path', 'Lettuce', '30 May'), @('South', 'Tomato', '4 July') | % { '<w:tr>' + (($_ | % { "<w:tc>$(Para (Run $_))</w:tc>" }) -join '') + '</w:tr>' }) -join '') + '</w:tbl>'
Put-Zip 'docs/spring-report.docx' ([ordered]@{
  '[Content_Types].xml' = "$xml<Types xmlns='$ns/package/2006/content-types'><Default Extension='rels' ContentType='application/vnd.openxmlformats-package.relationships+xml'/><Default Extension='xml' ContentType='application/xml'/><Override PartName='/word/document.xml' ContentType='application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml'/><Override PartName='/word/footnotes.xml' ContentType='application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml'/></Types>"
  '_rels/.rels' = "$xml<Relationships xmlns='$ns/package/2006/relationships'><Relationship Id='rId1' Type='$ns/officeDocument/2006/relationships/officeDocument' Target='word/document.xml'/></Relationships>"
  'word/_rels/document.xml.rels' = "$xml<Relationships xmlns='$ns/package/2006/relationships'><Relationship Id='rId1' Type='$ns/officeDocument/2006/relationships/footnotes' Target='footnotes.xml'/></Relationships>"
  'word/footnotes.xml' = "$xml<w:footnotes xmlns:w='$ns/wordprocessingml/2006/main'><w:footnote w:id='1'>$(Para (Run 'Counted from the day of sowing, in the north bed.'))</w:footnote></w:footnotes>"
  'word/document.xml' = "$xml<w:document xmlns:w='$ns/wordprocessingml/2006/main'><w:body>" +
    (Para (Run 'Spring report') 'Title') +
    (Para ((Run 'Six beds, ') + (Run 'ten crops' '<w:b/>') + (Run ' and one very full compost bin. These beds gave us the first harvests of the year:'))) +
    $tbl +
    (Para (Run 'What went well') 'Heading1') +
    (Para ((Run 'The radishes were ready in 28 days.') + "<w:r><w:footnoteReference w:id='1'/></w:r>" + (Run ' ') + (Run 'Sowing a short row each week' '<w:i/>') + (Run ' gave us a few each day, not forty at once.'))) +
    (Para (Run 'What we change') 'Heading1') +
    (Para ((Run 'Water: ' '<w:b/>') + (Run 'the south bed dries out by noon, so the timer now starts at 06:30.'))) + '</w:body></w:document>'
})

# ZIP.
$zip = [ordered]@{}
foreach ($n in 'garden-planner/README.md', 'garden-planner/garden.toml', 'garden-planner/notes.txt', 'garden-planner/data/beds.json', 'garden-planner/data/harvest.csv', 'garden-planner/docs/soil.md', 'garden-planner/src/planner.py', 'garden-planner/src/watering.rs', 'garden-planner/src/harvest.sql') {
  $l = $n.Substring(15); $f = Join-Path $Dir $l; $zip[$n] = [IO.File]::ReadAllText($f)
}
foreach ($b in $beds) { $zip["garden-planner/beds/$($b.ToLower()).txt"] = (1..(14 + $b.Length * 9) | % { "$b bed, day $($_): $($crops[($_ * 3) % 10]) looks fine" }) -join "`r`n" }
Put-Zip 'backup-2026-04.zip' $zip

# PDF: one drawn page with a title, text and a bed plan, and a second page.
function Put-Pdf($name, [string[]]$pages) {
  $sb = New-Object Text.StringBuilder; $off = @{}
  [void]$sb.Append("%PDF-1.4`n")
  $obj = { param($n, $body) $off[$n] = $sb.Length; [void]$sb.Append("$n 0 obj`n$body`nendobj`n") }
  & $obj 1 '<< /Type /Catalog /Pages 2 0 R >>'
  & $obj 2 "<< /Type /Pages /Kids [$((0..($pages.Count - 1) | % { "$(5 + 2 * $_) 0 R" }) -join ' ')] /Count $($pages.Count) >>"
  & $obj 3 '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>'
  & $obj 4 '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>'
  for ($i = 0; $i -lt $pages.Count; $i++) {
    & $obj (5 + 2 * $i) "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents $(6 + 2 * $i) 0 R >>"
    & $obj (6 + 2 * $i) "<< /Length $($pages[$i].Length) >>`nstream`n$($pages[$i])endstream"
  }
  $n = 5 + 2 * $pages.Count; $x = $sb.Length
  [void]$sb.Append("xref`n0 $n`n0000000000 65535 f `n")
  for ($k = 1; $k -lt $n; $k++) { [void]$sb.Append(('{0:D10} 00000 n ' -f $off[$k]) + "`n") }
  [void]$sb.Append("trailer`n<< /Size $n /Root 1 0 R >>`nstartxref`n$x`n%%EOF`n")
  [IO.File]::WriteAllText((Join-Path $Dir $name), $sb.ToString(), [Text.Encoding]::ASCII)
}
$page1 = "0.16 0.42 0.26 rg 0 742 612 50 re f`nBT /F2 22 Tf 1 1 1 rg 60 759 Td (Planting guide) Tj ET`n" +
  "BT /F2 14 Tf 0.1 0.1 0.1 rg 60 706 Td (Before you start) Tj ET`nBT /F1 11 Tf 0.2 0.2 0.2 rg 60 684 Td 17 TL " +
  "(Loosen the soil to the depth of a spade and take out the stones.) Tj T* (Sow radish and lettuce first. Both grow in cool weather.) Tj T* (Wait for the last frost before you plant the tomatoes.) Tj T* (Give each bed five litres of water per square metre.) Tj ET`n" +
  "BT /F2 14 Tf 0.1 0.1 0.1 rg 60 596 Td (The beds) Tj ET`n"
$k = 0
foreach ($b in @(@('North', 'Radish', '0.86 0.93 0.86'), @('Path', 'Lettuce', '0.80 0.91 0.72'), @('South', 'Tomato', '0.97 0.86 0.80'), @('Fence', 'Bean', '0.88 0.90 0.72'), @('Shed', 'Carrot', '0.98 0.90 0.74'), @('Pond', 'Chard', '0.82 0.90 0.94'))) {
  $x = 60 + ($k % 3) * 168; $y = 484 - [math]::Floor($k / 3) * 106; $k++
  $page1 += "$($b[2]) rg 0.5 0.6 0.5 RG 1 w $x $y 156 94 re B`nBT /F2 13 Tf 0.15 0.25 0.15 rg $($x + 14) $($y + 64) Td ($($b[0])) Tj ET`nBT /F1 11 Tf 0.25 0.3 0.25 rg $($x + 14) $($y + 44) Td ($($b[1])) Tj ET`n"
}
Put-Pdf 'docs/planting-guide.pdf' @($page1, "BT /F2 14 Tf 60 720 Td (Notes) Tj ET`n")

# PNG: a drawn garden, no photo.
function Put-Picture($name, $w, $h) {
  $bmp = New-Object Drawing.Bitmap $w, $h; $g = [Drawing.Graphics]::FromImage($bmp); $g.SmoothingMode = 'AntiAlias'
  $c = { param($hex) [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($hex)) }
  $g.Clear([Drawing.ColorTranslator]::FromHtml('#BFE3F2'))
  $g.FillEllipse((& $c '#FFD866'), $w - 190, 40, 110, 110)
  $g.FillEllipse((& $c '#9CCB86'), -160, 210, 620, 360); $g.FillEllipse((& $c '#86BC74'), 340, 190, 760, 400)
  $g.FillRectangle((& $c '#6FA85E'), 0, 330, $w, $h - 330)
  # The shed.
  $g.FillRectangle((& $c '#B5653F'), 90, 200, 170, 140)
  $g.FillPolygon((& $c '#7A3F2A'), [Drawing.Point[]]@([Drawing.Point]::new(70, 205), [Drawing.Point]::new(175, 125), [Drawing.Point]::new(280, 205)))
  $g.FillRectangle((& $c '#5C2E1F'), 150, 260, 50, 80); $g.FillRectangle((& $c '#FFF1C9'), 108, 225, 34, 30); $g.FillRectangle((& $c '#FFF1C9'), 208, 225, 34, 30)
  # Three beds with plants.
  for ($b = 0; $b -lt 3; $b++) {
    $x = 60 + $b * 262
    $g.FillRectangle((& $c '#8A5A3B'), $x, 400, 230, 90); $g.FillRectangle((& $c '#5B3A26'), $x + 8, 408, 214, 74)
    for ($i = 0; $i -lt 8; $i++) {
      $px = $x + 22 + ($i % 4) * 52; $py = 418 + [math]::Floor($i / 4) * 34
      $g.FillEllipse((& $c '#4F9A47'), $px, $py, 24, 14); $g.FillEllipse((& $c '#67B45C'), $px + 12, $py - 6, 24, 14)
      if ($b -eq 0) { $g.FillEllipse((& $c '#D8436B'), $px + 11, $py + 5, 12, 12) }
      if ($b -eq 2) { $g.FillEllipse((& $c '#E5482D'), $px + 6, $py + 3, 11, 11); $g.FillEllipse((& $c '#E5482D'), $px + 21, $py + 1, 11, 11) }
    }
  }
  $g.Dispose(); $bmp.Save((Join-Path $Dir $name), [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
}
Put-Picture 'docs/garden.png' 860 530

# SVG: a plant in a pot. The viewer (Direct2D) draws no <text>.
$green = @{ '-58' = '#3F8F4F'; '-30' = '#58A862'; '0' = '#7CC47F'; '30' = '#58A862'; '58' = '#3F8F4F' }
$leaves = -58, 58, -30, 30, 0 | % { "<path d='M410 300 C 372 236 376 168 410 118 C 444 168 448 236 410 300 Z' fill='$($green["$_"])' transform='rotate($_ 410 300)'/><path d='M410 296 L410 140' stroke='#2F6E3D' stroke-width='3' stroke-linecap='round' transform='rotate($_ 410 300)'/>" }
Put 'docs/plant.svg' @"
<svg xmlns="http://www.w3.org/2000/svg" width="820" height="470" viewBox="0 0 820 470">
  <defs>
    <linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FDE9C9"/><stop offset="1" stop-color="#F9F4E6"/></linearGradient>
    <linearGradient id="pot" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#D9774F"/><stop offset="1" stop-color="#A94F30"/></linearGradient>
  </defs>
  <rect width="820" height="470" rx="18" fill="url(#sky)"/>
  <circle cx="640" cy="120" r="54" fill="#F7B955"/>
  <rect y="392" width="820" height="78" fill="#C9A27A"/>
  <ellipse cx="410" cy="432" rx="130" ry="14" fill="#A98059"/>
  $($leaves -join "`n  ")
  <path d="M320 320 L500 320 L476 430 L344 430 Z" fill="url(#pot)"/>
  <rect x="306" y="292" width="208" height="36" rx="8" fill="#E08A62"/>
</svg>
"@

# ---------------------------------------------------------------- helpers for -Setup
function F($n) { Join-Path $Dir $n }
function Find-Class($parent, $cls) {
  $script:hit = [IntPtr]::Zero
  [Q]::EnumChildWindows($parent, { param($h, $l)
      $c = New-Object Text.StringBuilder 64; [Q]::GetClassNameW($h, $c, 64) | Out-Null
      if ($c.ToString() -eq $cls -and ([Q]::GetWindowLongPtrW($h, -16).ToInt64() -band 0x10000000)) { $script:hit = $h; return $false }
      $true }, [IntPtr]::Zero) | Out-Null
  $script:hit
}
function View($m, $w, $l = 0) { [Q]::SendMessageW($script:view, $m, [IntPtr]$w, [IntPtr]$l).ToInt64() }
# A left-button drag through client points of the view.
function Stroke([Int64[]]$pts) {
  View 0x201 1 $pts[0] | Out-Null
  foreach ($q in $pts) { View 0x200 1 $q | Out-Null }
  View 0x202 0 $pts[-1] | Out-Null; Start-Sleep -Milliseconds 120
}
function Xy($x, $y) { [Int64]([int]$x -bor ([int]$y -shl 16)) }
$IMG = 0x8000 + 50; $PDF = 0x8000 + 52

$shot = Join-Path $PSScriptRoot '..\tests\ui\shot.ps1'
function Shoot($name, [hashtable]$with) {
  if ($name -notlike $Only) { return }
  & $shot -Exe $Exe -Out (Join-Path $Out "$name.png") -Tabs 1 @with
}
$Big = @{ Width = 1114; Height = 707 }    # 1100 x 700 without the invisible borders
$Small = @{ Width = 1014; Height = 647; NoPane = $true } # 1000 x 640

# ---------------------------------------------------------------- the pictures
try {
  $hero = @{ File = $Dir; More = (F 'README.md'), (F 'garden.toml'), (F 'notes.txt'), (F 'src/planner.py'); TabWidth = 4 }
  # The folder argument roots the tree. Expand src and docs.
  $tree = {
    $tv = Find-Class $main 'SysTreeView32'
    for ($t = 0; $t -lt 30; $t++) { # a worker thread lists the folder
      $c = [Q]::SendMessageW($tv, 0x110A, [IntPtr]0, [IntPtr]::Zero); $all = @()
      while ($c -ne [IntPtr]::Zero) { $all += $c; $c = [Q]::SendMessageW($tv, 0x110A, [IntPtr]1, $c) }
      if ($all.Count -ge 4) { break }; Start-Sleep -Milliseconds 100
    }
    foreach ($i in 3, 2) { # build, data, docs, src
      [Q]::SendMessageW($tv, 0x110B, [IntPtr]9, $all[$i]) | Out-Null
      [Q]::PostMessageW($tv, 0x100, [IntPtr]0x27, [IntPtr]1) | Out-Null; Start-Sleep -Milliseconds 500
    }
    [Q]::SendMessageW($tv, 0x110B, [IntPtr]9, [IntPtr]::Zero) | Out-Null
  }
  Shoot 'dark' ($Big + $hero + @{ Setup = $tree })
  Shoot 'light' ($Big + $hero + @{ Setup = $tree; Light = $true })
  Shoot 'dark-zh-CN' ($Big + $hero + @{ Setup = $tree; Lang = 'zh-cn' })

  Shoot 'split-view' ($Big + @{ NoPane = $true; File = (F 'src/planner.py'); More = (F 'garden.toml'), (F 'src/harvest.sql'); Setup = {
        Cmd $main 32 # word wrap on: no horizontal scroll bars
        Cmd $main 12 # Ctrl+Tab: from the last file to the first
        Cmd $main 87; Start-Sleep -Milliseconds 400 # Main + Stack
      } })
  Shoot 'markdown-live' ($Big + @{ NoPane = $true; File = (F 'README.md'); Setup = {
        Cmd $main 32; Cmd $main 62; Cmd $main 80; Start-Sleep -Milliseconds 700 # word wrap on, line numbers off, the live split
      } })
  Shoot 'command-search' ($Big + @{ NoPane = $true; File = (F 'src/planner.py'); Dialog = 'command'; Query = '>split' })
  Shoot 'folder-pane' ($Big + @{ File = $Dir; More = @(F 'docs/harvest-log.md'); Preview = $true; Setup = {
        $box = Find-Class $main 'RENotepadFilterEdit'
        [Q]::SendMessageW($box, 0x0C, [IntPtr]::Zero, 'harvest') | Out-Null; Start-Sleep -Milliseconds 1200
      } })
  Shoot 'code-colors' ($Big + @{ NoPane = $true; File = (F 'src/watering.rs') })
  Shoot 'whitespace' ($Big + @{ NoPane = $true; File = (F 'build/deploy.sh'); Setup = { Cmd $main 165 } }) # View > Show whitespace

  Shoot 'image-editor' ($Big + @{ NoPane = $true; File = (F 'docs/garden.png'); Setup = {
        $script:view = Find-Class $main 'RENotepadImageView'
        View $IMG 22 1 | Out-Null # the Layers panel
        View $IMG 23 | Out-Null # a new layer
        View $IMG 7 0xFFD13438 | Out-Null; View $IMG 18 1 | Out-Null; View $IMG 10 2 | Out-Null # red outline, 4 px
        View $IMG 1 9 | Out-Null; View $IMG 8 2 | Out-Null # Shapes, Oval
        Stroke (View $IMG 17 (Xy 572 384)), (View $IMG 17 (Xy 830 506))
        View $IMG 8 14 | Out-Null # Down arrow
        Stroke (View $IMG 17 (Xy 664 250)), (View $IMG 17 (Xy 736 366))
      } })
  Shoot 'viewer-pdf' ($Big + @{ NoPane = $true; File = (F 'docs/planting-guide.pdf'); Setup = {
        $script:view = Find-Class $main 'RENotepadPdfView'
        $at = { param($x, $y) View $PDF 10 (Xy $x $y) }
        View $PDF 1 3 | Out-Null; View $PDF 5 0xF9AB00 | Out-Null # Highlight
        Stroke (& $at 80 161), (& $at 436 161)
        View $PDF 1 2 | Out-Null; View $PDF 5 0xD93025 | Out-Null; View $PDF 3 0 | Out-Null # Draw
        Stroke @(0..36 | % { & $at (571 + 68 * [math]::Cos($_ * 0.175)) (331 + 40 * [math]::Sin($_ * 0.175)) })
      } })
  Shoot 'viewer-xlsx' ($Small + @{ File = (F 'data/season.xlsx') })
  Shoot 'viewer-csv' ($Small + @{ File = (F 'data/harvest.csv') })
  Shoot 'viewer-docx' ($Small + @{ File = (F 'docs/spring-report.docx') })
  Shoot 'viewer-zip' ($Small + @{ File = (F 'backup-2026-04.zip') })
  Shoot 'viewer-svg' ($Big + @{ NoPane = $true; File = (F 'docs/plant.svg') })
} finally {
  Get-Process RENotepad -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Exe -and $_.StartTime -gt $Started } | Stop-Process -Force # left by a failed shot
  if ($KeepSamples) { "samples: $Dir" } else { Remove-Item $Temp -Recurse -Force -ErrorAction SilentlyContinue }
  Remove-Item "HKCU:\$env:RENOTEPAD_TEST_KEY" -Recurse -ErrorAction SilentlyContinue
  Remove-Item Env:RENOTEPAD_TEST_KEY
}
