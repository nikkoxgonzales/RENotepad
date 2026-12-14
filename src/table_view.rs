//! Native virtual table viewer (Win32 SysListView32 with LVS_OWNERDATA).
//! Shared by CSV/TSV files, Spreadsheets (.xlsx/.xls/.xlsb/.ods via calamine),
//! and ZIP archives (.zip via zip). 100k+ rows open instantaneously with minimal RAM.

use crate::{dialogs, gate, muldiv, theme, wide};
use std::io::Read;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Posted to main window when active sheet / table status changes (wparam = table_view HWND).
pub const WM_TABLE_STATUS: u32 = WM_APP + 12;

const CLASS: &str = "RENotepadTableView";
const LV_ID: usize = 301;
const SHEET_BAR_H: i32 = 30;
const SHEET_TAB_PAD: i32 = 14;
const SHEET_TAB_GAP: i32 = 4;

#[derive(Clone, Debug)]
pub struct SheetData {
    pub name: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub right_align: Vec<bool>,
}

#[derive(Clone, Debug)]
pub struct TableModel {
    pub kind_label: String,
    pub sheets: Vec<SheetData>,
    pub active_sheet: usize,
    pub show_sheet_bar: bool,
    pub footer_summary: Option<String>,
}

impl TableModel {
    pub fn current(&self) -> Option<&SheetData> {
        self.sheets.get(self.active_sheet)
    }

    pub fn status_string(&self) -> String {
        if let Some(ref s) = self.footer_summary {
            return format!("{} · {}", self.kind_label, s);
        }
        let Some(sheet) = self.current() else {
            return self.kind_label.clone();
        };
        let rows = format_count(sheet.rows.len());
        let cols = sheet.headers.len();
        let row_word = if sheet.rows.len() == 1 { "row" } else { "rows" };
        let col_word = if cols == 1 { "col" } else { "cols" };
        if self.show_sheet_bar {
            format!(
                "{} · {} ({}/{}) · {} {} × {} {}",
                self.kind_label,
                sheet.name,
                self.active_sheet + 1,
                self.sheets.len(),
                rows,
                row_word,
                cols,
                col_word
            )
        } else {
            format!("{} · {} {} × {} {}", self.kind_label, rows, row_word, cols, col_word)
        }
    }
}

fn format_count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        let rem = s.len() - i;
        if i > 0 && rem.is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn is_csv_tsv(path: &str) -> bool {
    let Some(ext) = std::path::Path::new(path).extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(ext.to_ascii_lowercase().as_str(), "csv" | "tsv")
}

pub fn is_spreadsheet(path: &str) -> bool {
    let Some(ext) = std::path::Path::new(path).extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(ext.to_ascii_lowercase().as_str(), "xlsx" | "xls" | "xlsb" | "ods" | "xlsm")
}

pub fn is_zip(path: &str) -> bool {
    let Some(ext) = std::path::Path::new(path).extension().and_then(|e| e.to_str()) else {
        return false;
    };
    ext.eq_ignore_ascii_case("zip")
}

/// Auto-detects the delimiter (',', ';', or '\t') from the first non-empty lines.
pub fn detect_delimiter(text: &str, path: &str) -> u8 {
    let ext_tsv = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("tsv"));

    let candidates = *b"\t,;";
    let mut best_delim = if ext_tsv { b'\t' } else { b',' };
    let mut best_score: i64 = -1;

    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty())
        .take(20)
        .collect();

    if lines.is_empty() {
        return best_delim;
    }

    for &delim in &candidates {
        let mut counts = Vec::with_capacity(lines.len());
        for line in &lines {
            let mut in_quotes = false;
            let mut c = 0usize;
            for b in line.bytes() {
                if b == b'"' {
                    in_quotes = !in_quotes;
                } else if b == delim && !in_quotes {
                    c += 1;
                }
            }
            counts.push(c);
        }
        let non_zero = counts.iter().filter(|&&c| c > 0).count();
        if non_zero == 0 {
            continue;
        }
        let first = counts[0];
        let consistent = counts.iter().filter(|&&c| c == first && c > 0).count();
        let total: usize = counts.iter().sum();
        let mut score = (consistent as i64) * 1000 + (non_zero as i64) * 100 + (total as i64);
        if ext_tsv && delim == b'\t' {
            score += 500;
        }
        if score > best_score {
            best_score = score;
            best_delim = delim;
        }
    }

    best_delim
}

/// RFC-4180 streaming CSV/TSV parser supporting quoted fields, escaped quotes (""),
/// and multiline quoted values.
pub fn parse_delimited(text: &str, delim: u8) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let bytes = text.as_bytes();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if in_quotes {
            if b == b'"' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                    field.push('"');
                    i += 2;
                } else {
                    in_quotes = false;
                    i += 1;
                }
            } else {
                let ch = text[i..].chars().next().unwrap();
                field.push(ch);
                i += ch.len_utf8();
            }
        } else if b == b'"' && field.is_empty() {
            in_quotes = true;
            i += 1;
        } else if b == delim {
            row.push(std::mem::take(&mut field));
            i += 1;
        } else if b == b'\r' {
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
        } else if b == b'\n' {
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
            i += 1;
        } else {
            let ch = text[i..].chars().next().unwrap();
            field.push(ch);
            i += ch.len_utf8();
        }
    }

    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }

    while rows.last().is_some_and(|r| r.len() == 1 && r[0].is_empty()) {
        rows.pop();
    }

    rows
}

/// Returns true if a trimmed cell string looks numeric (currency, percent, signed, grouped).
pub fn is_numeric_cell(s: &str) -> bool {
    let mut t = s.trim();
    if t.is_empty() {
        return false;
    }
    for prefix in ["$", "€", "£", "¥", "₱", "+", "-"] {
        if let Some(rest) = t.strip_prefix(prefix) {
            t = rest.trim_start();
        }
    }
    if let Some(rest) = t.strip_suffix('%') {
        t = rest.trim_end();
    }
    if t.is_empty() {
        return false;
    }
    let mut digits = 0usize;
    let mut dots = 0usize;
    for b in t.bytes() {
        match b {
            b'0'..=b'9' => digits += 1,
            b'.' => dots += 1,
            b',' => {}
            b'e' | b'E' | b'+' | b'-' if digits > 0 => {}
            _ => return false,
        }
    }
    digits > 0 && dots <= 1
}

fn detect_right_align(col_count: usize, rows: &[Vec<String>]) -> Vec<bool> {
    let mut right = vec![false; col_count];
    for (c, slot) in right.iter_mut().enumerate().take(col_count) {
        let mut non_empty = 0usize;
        let mut numeric = 0usize;
        for r in rows.iter().take(200) {
            if let Some(val) = r.get(c) {
                let t = val.trim();
                if !t.is_empty() {
                    non_empty += 1;
                    if is_numeric_cell(t) {
                        numeric += 1;
                    }
                    if non_empty >= 100 {
                        break;
                    }
                }
            }
        }
        if non_empty > 0 && numeric * 10 >= non_empty * 8 {
            *slot = true;
        }
    }
    right
}

fn excel_col_name(mut idx: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push((b'A' + (idx % 26) as u8) as char);
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    out.into_iter().rev().collect()
}

pub fn parse_csv_tsv(text: &str, path: &str) -> TableModel {
    let delim = detect_delimiter(text, path);
    let kind_label = match delim {
        b'\t' => "TSV".to_string(),
        b';' => "CSV (;)".to_string(),
        _ => "CSV (,)".to_string(),
    };
    let mut all_rows = parse_delimited(text, delim);
    let max_cols = all_rows.iter().map(|r| r.len()).max().unwrap_or(0);
    if max_cols == 0 {
        return TableModel {
            kind_label,
            sheets: vec![SheetData {
                name: "Data".into(),
                headers: vec!["Column 1".into()],
                rows: Vec::new(),
                right_align: vec![false],
            }],
            active_sheet: 0,
            show_sheet_bar: false,
            footer_summary: None,
        };
    }

    let first = all_rows.remove(0);
    let mut headers = Vec::with_capacity(max_cols);
    for c in 0..max_cols {
        let h = first.get(c).map(|s| s.trim()).unwrap_or("");
        if h.is_empty() {
            headers.push(format!("Col {}", c + 1));
        } else {
            headers.push(h.to_string());
        }
    }
    let right_align = detect_right_align(max_cols, &all_rows);
    TableModel {
        kind_label,
        sheets: vec![SheetData {
            name: "Data".into(),
            headers,
            rows: all_rows,
            right_align,
        }],
        active_sheet: 0,
        show_sheet_bar: false,
        footer_summary: None,
    }
}

fn format_excel_serial(serial: f64) -> String {
    let days = serial.floor() as i64;
    let frac = serial - (days as f64);
    let adj = if days >= 60 { days - 2 } else { days - 1 };
    let z = (adj - 25567) + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    if frac.abs() < 1e-6 {
        format!("{y:04}-{m:02}-{d:02}")
    } else {
        let total_secs = (frac * 86400.0).round() as u32;
        let hh = (total_secs / 3600) % 24;
        let mm = (total_secs % 3600) / 60;
        let ss = total_secs % 60;
        format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02}")
    }
}

fn format_calamine_cell(cell: &calamine::Data) -> String {
    use calamine::Data;
    match cell {
        Data::Empty => String::new(),
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => {
            if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{:.0}", f)
            } else {
                format!("{}", f)
            }
        }
        Data::Bool(b) => if *b { "TRUE".into() } else { "FALSE".into() },
        Data::DateTime(dt) => format_excel_serial(dt.as_f64()),
        Data::Error(e) => format!("#ERR({e:?})"),
    }
}

/// Loads .xlsx, .xls, .xlsb, .ods, or .xlsm into a multi-sheet TableModel via calamine.
pub fn load_spreadsheet(path: &str) -> Result<TableModel, String> {
    use calamine::{open_workbook_auto, Reader};
    let mut wb = open_workbook_auto(path).map_err(|e| format!("Failed to open spreadsheet: {e}"))?;
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("XLSX")
        .to_ascii_uppercase();
    let names = wb.sheet_names();
    let mut sheets = Vec::with_capacity(names.len().max(1));

    for name in names {
        let range = match wb.worksheet_range(&name) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let (h, w) = range.get_size();
        if h == 0 || w == 0 {
            sheets.push(SheetData {
                name,
                headers: vec!["A".into()],
                rows: Vec::new(),
                right_align: vec![false],
            });
            continue;
        }
        let mut all_rows: Vec<Vec<String>> = Vec::with_capacity(h);
        for row in range.rows() {
            let mut r = Vec::with_capacity(w);
            for cell in row {
                r.push(format_calamine_cell(cell));
            }
            all_rows.push(r);
        }
        let first_has_text = all_rows
            .first()
            .is_some_and(|r| r.iter().any(|c| !c.trim().is_empty() && !is_numeric_cell(c)));
        let (headers, data_rows) = if first_has_text {
            let first = all_rows.remove(0);
            let hdrs = (0..w)
                .map(|c| {
                    let s = first.get(c).map(|v| v.trim()).unwrap_or("");
                    if s.is_empty() { excel_col_name(c) } else { s.to_string() }
                })
                .collect();
            (hdrs, all_rows)
        } else {
            let hdrs = (0..w).map(excel_col_name).collect();
            (hdrs, all_rows)
        };
        let right_align = detect_right_align(w, &data_rows);
        sheets.push(SheetData {
            name,
            headers,
            rows: data_rows,
            right_align,
        });
    }

    if sheets.is_empty() {
        sheets.push(SheetData {
            name: "Sheet1".into(),
            headers: vec!["A".into()],
            rows: Vec::new(),
            right_align: vec![false],
        });
    }

    Ok(TableModel {
        kind_label: ext,
        show_sheet_bar: true,
        sheets,
        active_sheet: 0,
        footer_summary: None,
    })
}

/// Lists entries of a .zip archive (name/path, uncompressed size, compressed size, ratio, modified).
pub fn load_zip(path: &str) -> Result<TableModel, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("Failed to open ZIP: {e}"))?;
    load_zip_from_reader(file)
}

pub fn load_zip_from_reader<R: Read + std::io::Seek>(reader: R) -> Result<TableModel, String> {
    let mut archive = zip::ZipArchive::new(reader).map_err(|e| format!("Invalid ZIP archive: {e}"))?;
    let count = archive.len();
    let mut rows = Vec::with_capacity(count);
    let mut total_uncomp: u64 = 0;
    let mut total_comp: u64 = 0;

    for i in 0..count {
        let entry = match archive.by_index_raw(i) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.name().map(|n| n.into_owned()).unwrap_or_else(|_| String::from_utf8_lossy(entry.name_raw()).into_owned());
        let size = entry.size();
        let packed = entry.compressed_size();
        total_uncomp = total_uncomp.saturating_add(size);
        total_comp = total_comp.saturating_add(packed);

        let ratio = if size > 0 {
            let pct = 100.0 * (1.0 - (packed as f64 / size as f64));
            format!("{:.0}%", pct.clamp(0.0, 100.0))
        } else if entry.is_dir() {
            "—".to_string()
        } else {
            "0%".to_string()
        };

        let modified = entry
            .last_modified()
            .map(|dt| {
                format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}",
                    dt.year(),
                    dt.month(),
                    dt.day(),
                    dt.hour(),
                    dt.minute()
                )
            })
            .unwrap_or_default();

        rows.push(vec![
            name,
            if entry.is_dir() { "<DIR>".into() } else { gate::format_size(size) },
            if entry.is_dir() { String::new() } else { gate::format_size(packed) },
            ratio,
            modified,
        ]);
    }

    let entry_word = if count == 1 { "entry" } else { "entries" };
    let summary = format!(
        "{} {} · {} ({} packed)",
        format_count(count),
        entry_word,
        gate::format_size(total_uncomp),
        gate::format_size(total_comp)
    );

    Ok(TableModel {
        kind_label: "ZIP".into(),
        sheets: vec![SheetData {
            name: "Archive".into(),
            headers: vec![
                "Name".into(),
                "Size".into(),
                "Packed".into(),
                "Ratio".into(),
                "Modified".into(),
            ],
            rows,
            right_align: vec![false, true, true, true, false],
        }],
        active_sheet: 0,
        show_sheet_bar: false,
        footer_summary: Some(summary),
    })
}

// ---------------------------------------------------------------------------
// Win32 Virtual SysListView32 Container + Owner-Drawn Sheet Switcher Bar
// ---------------------------------------------------------------------------

struct TableState {
    model: TableModel,
    lv: HWND,
    font: HFONT,
    dpi: u32,
    scratch: Vec<u16>,
    tab_rects: Vec<RECT>,
    hover_tab: Option<usize>,
}

impl TableState {
    fn s(&self, px: i32) -> i32 {
        muldiv(px, self.dpi as i32, 96)
    }

    fn bar_height(&self) -> i32 {
        if self.model.show_sheet_bar {
            self.s(SHEET_BAR_H)
        } else {
            0
        }
    }

    fn make_font(&mut self) {
        unsafe {
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            let mut lf: LOGFONTW = std::mem::zeroed();
            lf.lfHeight = -muldiv(95, self.dpi as i32, 720);
            lf.lfWeight = 400;
            lf.lfQuality = CLEARTYPE_QUALITY;
            for (d, s) in lf.lfFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
                *d = s;
            }
            self.font = CreateFontIndirectW(&lf);
            if !self.lv.is_null() {
                SendMessageW(self.lv, WM_SETFONT, self.font as usize, 1);
            }
        }
    }

    fn apply_colors(&self) {
        unsafe {
            let p = theme::palette();
            let bg = if theme::is_dark() { theme::rgb(24, 24, 24) } else { theme::rgb(255, 255, 255) };
            theme::apply_control(self.lv, "DarkMode_Explorer");
            SendMessageW(self.lv, LVM_SETBKCOLOR, 0, bg as isize);
            SendMessageW(self.lv, LVM_SETTEXTBKCOLOR, 0, bg as isize);
            SendMessageW(self.lv, LVM_SETTEXTCOLOR, 0, p.text as isize);
            let hdr = SendMessageW(self.lv, LVM_GETHEADER, 0, 0) as HWND;
            if !hdr.is_null() {
                theme::apply_control(hdr, "DarkMode_ItemsView");
                InvalidateRect(hdr, std::ptr::null(), 1);
            }
            InvalidateRect(self.lv, std::ptr::null(), 1);
        }
    }

    fn populate_sheet(&mut self) {
        unsafe {
            SendMessageW(self.lv, WM_SETREDRAW, 0, 0);
            SendMessageW(self.lv, LVM_SETITEMCOUNT, 0, 0);
            while SendMessageW(self.lv, LVM_DELETECOLUMN, 0, 0) != 0 {}

            let Some(sheet) = self.model.sheets.get(self.model.active_sheet) else {
                SendMessageW(self.lv, WM_SETREDRAW, 1, 0);
                return;
            };

            let hdc = GetDC(self.lv);
            let old_font = SelectObject(hdc, self.font);
            let min_w = self.s(64);
            let max_w = self.s(360);
            let pad = self.s(26);

            for (c, hdr) in sheet.headers.iter().enumerate() {
                let mut w_px = measure_text_w(hdc, hdr) + pad;
                for r in sheet.rows.iter().take(60) {
                    if let Some(cell) = r.get(c) {
                        let sample = if cell.len() > 80 { &cell[..cell.floor_char_boundary(80)] } else { cell.as_str() };
                        let cw = measure_text_w(hdc, sample) + pad;
                        if cw > w_px {
                            w_px = cw;
                        }
                    }
                }
                let width = w_px.clamp(min_w, max_w);
                let mut wide_hdr = wide(hdr);
                let fmt = if sheet.right_align.get(c).copied().unwrap_or(false) {
                    LVCFMT_RIGHT
                } else {
                    LVCFMT_LEFT
                };
                let mut col: LVCOLUMNW = std::mem::zeroed();
                col.mask = LVCF_TEXT | LVCF_WIDTH | LVCF_FMT | LVCF_SUBITEM;
                col.fmt = fmt;
                col.cx = width;
                col.pszText = wide_hdr.as_mut_ptr();
                col.iSubItem = c as i32;
                SendMessageW(self.lv, LVM_INSERTCOLUMNW, c, &col as *const LVCOLUMNW as isize);
            }
            SelectObject(hdc, old_font);
            ReleaseDC(self.lv, hdc);

            let count = sheet.rows.len().min(i32::MAX as usize);
            SendMessageW(self.lv, LVM_SETITEMCOUNT, count, (LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL) as isize);
            SendMessageW(self.lv, WM_SETREDRAW, 1, 0);
            InvalidateRect(self.lv, std::ptr::null(), 1);
        }
    }

    fn layout(&self, hwnd: HWND) {
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let bh = self.bar_height();
            let lv_h = (rc.bottom - bh).max(0);
            SetWindowPos(self.lv, std::ptr::null_mut(), 0, 0, rc.right, lv_h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    fn paint_sheet_bar(&mut self, hdc: HDC, rc: &RECT) {
        if !self.model.show_sheet_bar {
            return;
        }
        unsafe {
            let bh = self.bar_height();
            let bar = RECT {
                left: 0,
                top: rc.bottom - bh,
                right: rc.right,
                bottom: rc.bottom,
            };
            let p = theme::palette();
            SetDCBrushColor(hdc, p.strip);
            FillRect(hdc, &bar, GetStockObject(DC_BRUSH) as HBRUSH);
            let line = RECT {
                left: bar.left,
                top: bar.top,
                right: bar.right,
                bottom: bar.top + 1,
            };
            SetDCBrushColor(hdc, p.separator);
            FillRect(hdc, &line, GetStockObject(DC_BRUSH) as HBRUSH);

            let old_font = SelectObject(hdc, self.font);
            SetBkMode(hdc, TRANSPARENT as i32);
            self.tab_rects.clear();

            let pad_x = self.s(SHEET_TAB_PAD);
            let gap = self.s(SHEET_TAB_GAP);
            let mut x = self.s(8);
            let top = bar.top + self.s(3);
            let bottom = bar.bottom - self.s(3);

            for (i, sheet) in self.model.sheets.iter().enumerate() {
                let tw = measure_text_w(hdc, &sheet.name);
                let w = tw + pad_x * 2;
                let tr = RECT {
                    left: x,
                    top,
                    right: x + w,
                    bottom,
                };
                let active = i == self.model.active_sheet;
                let hovered = self.hover_tab == Some(i);
                if active {
                    theme::round_rect(hdc, tr, self.s(4), false, p.surface, p.strip);
                    let acc = RECT {
                        left: tr.left + self.s(8),
                        top: tr.bottom - self.s(2),
                        right: tr.right - self.s(8),
                        bottom: tr.bottom,
                    };
                    SetDCBrushColor(hdc, p.accent);
                    FillRect(hdc, &acc, GetStockObject(DC_BRUSH) as HBRUSH);
                } else if hovered {
                    theme::round_rect(hdc, tr, self.s(4), false, p.hover, p.strip);
                }
                SetTextColor(hdc, if active { p.text } else { p.text_secondary });
                let mut tr_text = tr;
                let wname = wide(&sheet.name);
                DrawTextW(
                    hdc,
                    wname.as_ptr(),
                    -1,
                    &mut tr_text,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
                self.tab_rects.push(tr);
                x += w + gap;
            }
            SelectObject(hdc, old_font);
        }
    }
}

unsafe fn measure_text_w(hdc: HDC, s: &str) -> i32 {
    let w = wide(s);
    let mut r: RECT = std::mem::zeroed();
    DrawTextW(hdc, w.as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
    r.right - r.left
}

fn ensure_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES,
        };
        InitCommonControlsEx(&icc);
        let class = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: dialogs::hinstance(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
    });
}

pub fn create(parent: HWND, model: TableModel) -> HWND {
    ensure_class();
    unsafe {
        let dpi = GetDpiForWindow(parent).max(96);
        let state = Box::new(TableState {
            model,
            lv: std::ptr::null_mut(),
            font: std::ptr::null_mut(),
            dpi,
            scratch: Vec::with_capacity(256),
            tab_rects: Vec::new(),
            hover_tab: None,
        });
        let class = wide(CLASS);
        CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            parent,
            std::ptr::null_mut(),
            dialogs::hinstance(),
            Box::into_raw(state) as _,
        )
    }
}

pub fn retheme(hwnd: HWND) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TableState;
        if let Some(st) = ptr.as_mut() {
            st.apply_colors();
            InvalidateRect(hwnd, std::ptr::null(), 1);
        }
    }
}

pub fn set_dpi(hwnd: HWND, dpi: u32) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TableState;
        if let Some(st) = ptr.as_mut() {
            st.dpi = dpi.max(96);
            st.make_font();
            st.layout(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 1);
        }
    }
}

pub fn status_text(hwnd: HWND) -> String {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TableState;
        match ptr.as_ref() {
            Some(st) => st.model.status_string(),
            None => String::new(),
        }
    }
}

unsafe extern "system" fn header_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uid: usize,
    _ref_data: usize,
) -> LRESULT {
    if msg == WM_ERASEBKGND {
        let hdc = wparam as HDC;
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let p = theme::palette();
        SetDCBrushColor(hdc, p.surface);
        FillRect(hdc, &rc, GetStockObject(DC_BRUSH) as HBRUSH);
        return 1;
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return 1;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TableState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_CREATE => {
            let lv_class = wide("SysListView32");
            let style = WS_CHILD
                | WS_VISIBLE
                | WS_CLIPSIBLINGS
                | LVS_REPORT
                | LVS_OWNERDATA
                | LVS_SHOWSELALWAYS
                | LVS_SINGLESEL;
            let lv = CreateWindowExW(
                0,
                lv_class.as_ptr(),
                std::ptr::null(),
                style,
                0,
                0,
                0,
                0,
                hwnd,
                LV_ID as HMENU,
                dialogs::hinstance(),
                std::ptr::null(),
            );
            let ex = LVS_EX_DOUBLEBUFFER | LVS_EX_FULLROWSELECT | LVS_EX_GRIDLINES | LVS_EX_HEADERDRAGDROP;
            SendMessageW(lv, LVM_SETEXTENDEDLISTVIEWSTYLE, ex as usize, ex as isize);
            st.lv = lv;
            let hdr = SendMessageW(lv, LVM_GETHEADER, 0, 0) as HWND;
            if !hdr.is_null() {
                SetWindowSubclass(hdr, Some(header_subclass), 1, 0);
            }
            st.make_font();
            st.apply_colors();
            st.populate_sheet();
            0
        }
        WM_SIZE => {
            st.layout(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_SETFOCUS => {
            if !st.lv.is_null() {
                SetFocus(st.lv);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            st.paint_sheet_bar(hdc, &rc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEMOVE => {
            if st.model.show_sheet_bar {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let hit = st.tab_rects.iter().position(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom);
                if hit != st.hover_tab {
                    st.hover_tab = hit;
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            0
        }
        WM_LBUTTONDOWN => {
            if st.model.show_sheet_bar {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                if let Some(idx) = st.tab_rects.iter().position(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom) {
                    if idx != st.model.active_sheet && idx < st.model.sheets.len() {
                        st.model.active_sheet = idx;
                        st.populate_sheet();
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        PostMessageW(GetParent(hwnd), WM_TABLE_STATUS, hwnd as usize, 0);
                    }
                }
            }
            0
        }
        WM_NOTIFY => {
            let hdr = &*(lparam as *const NMHDR);
            if hdr.hwndFrom == st.lv {
                if hdr.code == LVN_GETDISPINFOW {
                    let di = &mut *(lparam as *mut NMLVDISPINFOW);
                    if (di.item.mask & LVIF_TEXT) != 0 {
                        let row = di.item.iItem as usize;
                        let col = di.item.iSubItem as usize;
                        st.scratch.clear();
                        if let Some(text) = st
                            .model
                            .sheets
                            .get(st.model.active_sheet)
                            .and_then(|s| s.rows.get(row))
                            .and_then(|r| r.get(col))
                        {
                            let max = (di.item.cchTextMax as usize).saturating_sub(1);
                            for ch in text.chars() {
                                let c = if ch == '\r' || ch == '\n' { ' ' } else { ch };
                                let mut buf = [0u16; 2];
                                let enc = c.encode_utf16(&mut buf);
                                if st.scratch.len() + enc.len() > max {
                                    break;
                                }
                                st.scratch.extend_from_slice(enc);
                            }
                        }
                        st.scratch.push(0);
                        di.item.pszText = st.scratch.as_mut_ptr();
                    }
                    return 0;
                }
                if hdr.code == NM_CUSTOMDRAW {
                    let cd = &mut *(lparam as *mut NMLVCUSTOMDRAW);
                    match cd.nmcd.dwDrawStage {
                        CDDS_PREPAINT => return CDRF_NOTIFYITEMDRAW as isize,
                        CDDS_ITEMPREPAINT => {
                            let p = theme::palette();
                            let dark = theme::is_dark();
                            let even_bg = if dark { theme::rgb(24, 24, 24) } else { theme::rgb(255, 255, 255) };
                            let odd_bg = if dark { theme::rgb(30, 30, 30) } else { theme::rgb(247, 248, 250) };
                            cd.clrText = p.text;
                            cd.clrTextBk = if cd.nmcd.dwItemSpec % 2 == 1 { odd_bg } else { even_bg };
                            return CDRF_NEWFONT as isize;
                        }
                        _ => {}
                    }
                }
            } else if !st.lv.is_null() {
                let lv_hdr = SendMessageW(st.lv, LVM_GETHEADER, 0, 0) as HWND;
                if hdr.hwndFrom == lv_hdr && hdr.code == NM_CUSTOMDRAW {
                    let cd = &mut *(lparam as *mut NMCUSTOMDRAW);
                    match cd.dwDrawStage {
                        CDDS_PREPAINT => return CDRF_NOTIFYITEMDRAW as isize,
                        CDDS_ITEMPREPAINT => {
                            let p = theme::palette();
                            SetDCBrushColor(cd.hdc, p.surface);
                            FillRect(cd.hdc, &cd.rc, GetStockObject(DC_BRUSH) as HBRUSH);
                            let div = RECT {
                                left: cd.rc.right - 1,
                                top: cd.rc.top + 4,
                                right: cd.rc.right,
                                bottom: cd.rc.bottom - 4,
                            };
                            SetDCBrushColor(cd.hdc, p.separator);
                            FillRect(cd.hdc, &div, GetStockObject(DC_BRUSH) as HBRUSH);
                            let bot = RECT {
                                left: cd.rc.left,
                                top: cd.rc.bottom - 1,
                                right: cd.rc.right,
                                bottom: cd.rc.bottom,
                            };
                            FillRect(cd.hdc, &bot, GetStockObject(DC_BRUSH) as HBRUSH);

                            let col_idx = cd.dwItemSpec;
                            if let Some(sheet) = st.model.sheets.get(st.model.active_sheet) {
                                if let Some(title) = sheet.headers.get(col_idx) {
                                    let right = sheet.right_align.get(col_idx).copied().unwrap_or(false);
                                    let old_f = SelectObject(cd.hdc, st.font);
                                    SetBkMode(cd.hdc, TRANSPARENT as i32);
                                    SetTextColor(cd.hdc, p.text);
                                    let mut tr = cd.rc;
                                    tr.left += st.s(8);
                                    tr.right -= st.s(8);
                                    let wt = wide(title);
                                    let align = if right { DT_RIGHT } else { DT_LEFT };
                                    DrawTextW(
                                        cd.hdc,
                                        wt.as_ptr(),
                                        -1,
                                        &mut tr,
                                        align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                                    );
                                    SelectObject(cd.hdc, old_f);
                                }
                            }
                            return CDRF_SKIPDEFAULT as isize;
                        }
                        _ => {}
                    }
                }
            }
            0
        }
        WM_DESTROY => {
            if !st.font.is_null() {
                DeleteObject(st.font);
                st.font = std::ptr::null_mut();
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_delimiter_detection() {
        assert_eq!(detect_delimiter("a,b,c\n1,2,3\n4,5,6\n", "data.csv"), b',');
        assert_eq!(detect_delimiter("a;b;c\n1;2;3\n4;5;6\n", "data.csv"), b';');
        assert_eq!(detect_delimiter("a\tb\tc\n1\t2\t3\n", "data.tsv"), b'\t');
        assert_eq!(detect_delimiter("a\tb\tc\n1\t2\t3\n", "data.csv"), b'\t');
    }

    #[test]
    fn csv_rfc4180_quotes_and_numeric_alignment() {
        let input = "Name,Amount,Share\n\"Smith, Alice\",\"$1,250.50\",12.5%\n\"Bob \"\"B\"\"\",420,87.5%\n";
        let model = parse_csv_tsv(input, "report.csv");
        assert_eq!(model.kind_label, "CSV (,)");
        let s = &model.sheets[0];
        assert_eq!(s.headers, vec!["Name", "Amount", "Share"]);
        assert_eq!(s.rows.len(), 2);
        assert_eq!(s.rows[0], vec!["Smith, Alice", "$1,250.50", "12.5%"]);
        assert_eq!(s.rows[1], vec!["Bob \"B\"", "420", "87.5%"]);
        assert_eq!(s.right_align, vec![false, true, true]);
    }

    #[test]
    fn zip_listing_reads_in_memory_archive() {
        use std::io::{Cursor, Write};
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("hello.txt", opts).unwrap();
            zw.write_all(b"Hello RE:Notepad!").unwrap();
            zw.start_file("dir/notes.md", opts).unwrap();
            zw.write_all(b"# Title\nBody\n").unwrap();
            zw.finish().unwrap();
        }
        buf.set_position(0);
        let model = load_zip_from_reader(buf).unwrap();
        assert_eq!(model.kind_label, "ZIP");
        assert_eq!(model.sheets[0].rows.len(), 2);
        assert_eq!(model.sheets[0].rows[0][0], "hello.txt");
        assert_eq!(model.sheets[0].rows[1][0], "dir/notes.md");
        assert!(model.status_string().contains("2 entries"));
    }

    #[test]
    fn excel_serial_date_formatting() {
        assert_eq!(format_excel_serial(45292.0), "2024-01-01");
    }

    #[test]
    fn calamine_extracts_multi_sheet_xlsx() {
        use std::io::Write;
        let tmp = std::env::temp_dir().join("renotepad_test_sheets.xlsx");
        {
            let file = std::fs::File::create(&tmp).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();

            zw.start_file("[Content_Types].xml", opts).unwrap();
            zw.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#).unwrap();

            zw.start_file("_rels/.rels", opts).unwrap();
            zw.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#).unwrap();

            zw.start_file("xl/workbook.xml", opts).unwrap();
            zw.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="Summary" sheetId="1" r:id="rId1"/>
    <sheet name="Detail" sheetId="2" r:id="rId2"/>
  </sheets>
</workbook>"#).unwrap();

            zw.start_file("xl/_rels/workbook.xml.rels", opts).unwrap();
            zw.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
</Relationships>"#).unwrap();

            zw.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
            zw.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>Item</t></is></c><c r="B1" t="inlineStr"><is><t>Qty</t></is></c></row>
    <row r="2"><c r="A2" t="inlineStr"><is><t>Apples</t></is></c><c r="B2"><v>42</v></c></row>
  </sheetData>
</worksheet>"#).unwrap();

            zw.start_file("xl/worksheets/sheet2.xml", opts).unwrap();
            zw.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>Region</t></is></c><c r="B1" t="inlineStr"><is><t>Sales</t></is></c></row>
    <row r="2"><c r="A2" t="inlineStr"><is><t>North</t></is></c><c r="B2"><v>1250</v></c></row>
  </sheetData>
</worksheet>"#).unwrap();

            zw.finish().unwrap();
        }
        let model = load_spreadsheet(tmp.to_str().unwrap()).unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(model.kind_label, "XLSX");
        assert!(model.show_sheet_bar);
        assert_eq!(model.sheets.len(), 2);
        assert_eq!(model.sheets[0].name, "Summary");
        assert_eq!(model.sheets[0].headers, vec!["Item", "Qty"]);
        assert_eq!(model.sheets[0].rows[0], vec!["Apples", "42"]);
        assert_eq!(model.sheets[0].right_align, vec![false, true]);
        assert_eq!(model.sheets[1].name, "Detail");
        assert_eq!(model.sheets[1].rows[0], vec!["North", "1250"]);
    }
}
