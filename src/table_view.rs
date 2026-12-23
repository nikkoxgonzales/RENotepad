//! Native virtual table viewer (Win32 SysListView32 with LVS_OWNERDATA).
//! Shared by CSV/TSV files, Spreadsheets (.xlsx/.xls/.xlsb/.ods via calamine),
//! and ZIP archives (.zip via zip). Uses a flat contiguous string arena for
//! minimal allocations and lazy sheet loading for multi-sheet workbooks.

use crate::{dialogs, gate, muldiv, theme, wide};
use std::fmt::Write as _;
use std::io::{BufReader, Read};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, 
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Posted to main window when active sheet / table status changes (wparam = table_view HWND).
pub const WM_TABLE_STATUS: u32 = WM_APP + 12;

const CLASS: &str = "RENotepadTableView";
const LV_ID: usize = 301;
const HEADER_H: i32 = 30;
const ROW_H: i32 = 28;
const CELL_PAD_X: i32 = 12;
const SHEET_BAR_H: i32 = 30;
const SHEET_TAB_PAD: i32 = 14;
const SHEET_TAB_GAP: i32 = 4;
const FILTER_BAR_H: i32 = 34;
const FILTER_EDIT_ID: usize = 2002;
const EM_SETCUEBANNER: u32 = 0x1501;

/// Compact flat-arena sheet representation (zero per-cell heap allocations).
#[derive(Clone, Debug)]
pub struct SheetData {
    pub name: String,
    pub headers: Vec<String>,
    pub arena: String,
    pub cell_ends: Vec<u32>,
    pub row_starts: Vec<u32>,
    pub right_align: Vec<bool>,
    pub loaded: bool,
}

impl SheetData {
    pub fn empty(name: String, headers: Vec<String>) -> Self {
        let right_align = vec![false; headers.len()];
        Self {
            name,
            headers,
            arena: String::new(),
            cell_ends: Vec::new(),
            row_starts: vec![0],
            right_align,
            loaded: true,
        }
    }

    pub fn unloaded(name: String) -> Self {
        Self {
            name,
            headers: Vec::new(),
            arena: String::new(),
            cell_ends: Vec::new(),
            row_starts: vec![0],
            right_align: Vec::new(),
            loaded: false,
        }
    }

    /// A sheet that could not be read: the reason is its only cell.
    fn failed(name: String, error: &str) -> Self {
        let mut sheet = Self::empty(name, vec!["A".into()]);
        sheet.arena.push_str(error);
        sheet.finish_cell();
        sheet.finish_row();
        sheet
    }

    #[inline]
    pub fn row_count(&self) -> usize {
        self.row_starts.len().saturating_sub(1)
    }

    #[inline]
    pub fn row_len(&self, row: usize) -> usize {
        if row + 1 >= self.row_starts.len() {
            return 0;
        }
        (self.row_starts[row + 1] - self.row_starts[row]) as usize
    }

    #[inline]
    pub fn cell(&self, row: usize, col: usize) -> Option<&str> {
        if row + 1 >= self.row_starts.len() {
            return None;
        }
        let r0 = self.row_starts[row] as usize;
        let r1 = self.row_starts[row + 1] as usize;
        let idx = r0 + col;
        if idx >= r1 || idx >= self.cell_ends.len() {
            return None;
        }
        let start = if idx == 0 { 0 } else { self.cell_ends[idx - 1] as usize };
        let end = self.cell_ends[idx] as usize;
        self.arena.get(start..end)
    }

    #[inline]
    fn finish_cell(&mut self) {
        self.cell_ends.push(self.arena.len().min(u32::MAX as usize) as u32);
    }

    #[inline]
    fn finish_row(&mut self) {
        self.row_starts.push(self.cell_ends.len().min(u32::MAX as usize) as u32);
    }

    fn pop_last_row(&mut self) {
        if self.row_starts.len() <= 1 {
            return;
        }
        self.row_starts.pop();
        let prev_cells = *self.row_starts.last().unwrap_or(&0) as usize;
        self.cell_ends.truncate(prev_cells);
        let prev_bytes = if prev_cells == 0 { 0 } else { self.cell_ends[prev_cells - 1] as usize };
        self.arena.truncate(prev_bytes);
    }
}

#[derive(Clone, Debug)]
pub struct TableModel {
    pub kind_label: String,
    pub sheets: Vec<SheetData>,
    pub active_sheet: usize,
    pub show_sheet_bar: bool,
    pub footer_summary: Option<String>,
    pub workbook_path: Option<String>,
}

impl TableModel {
    pub fn current(&self) -> Option<&SheetData> {
        self.sheets.get(self.active_sheet)
    }

    /// Loads an unloaded spreadsheet sheet on demand when switched to.
    pub fn ensure_sheet_loaded(&mut self, idx: usize) {
        let Some(sheet) = self.sheets.get(idx) else {
            return;
        };
        if sheet.loaded {
            return;
        }
        let Some(ref path) = self.workbook_path else {
            return;
        };
        let name = sheet.name.clone();
        self.sheets[idx] = load_single_sheet(path, &name).unwrap_or_else(|e| SheetData::failed(name, &e));
    }

    #[cfg(test)]
    pub fn status_string(&self) -> String {
        if let Some(ref s) = self.footer_summary {
            return format!("{} · {}", self.kind_label, s);
        }
        let Some(sheet) = self.current() else {
            return self.kind_label.clone();
        };
        let rows = format_count(sheet.row_count());
        let cols = sheet.headers.len();
        let row_word = if sheet.row_count() == 1 { "row" } else { "rows" };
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

/// Fast slice-copying RFC-4180 parser writing straight into a flat SheetData arena.
/// Supports quoted fields, escaped quotes (""), multiline quoted values, UTF-8 BOM,
/// mixed CRLF/LF, and ragged rows.
fn parse_delimited_into_sheet(text: &str, delim: u8) -> (Vec<String>, SheetData) {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let bytes = text.as_bytes();
    let len = bytes.len();

    let mut headers: Vec<String> = Vec::new();
    let mut sheet = SheetData {
        name: "Data".into(),
        headers: Vec::new(),
        arena: String::with_capacity(len),
        cell_ends: Vec::with_capacity((len / 10).max(16)),
        row_starts: Vec::with_capacity((len / 80).max(16)),
        right_align: Vec::new(),
        loaded: true,
    };
    sheet.row_starts.push(0);

    let mut i = 0usize;
    let mut is_first_row = true;
    let mut max_cols = 0usize;
    let mut cur_col = 0usize;
    let mut hdr_buf = String::new();

    while i < len {
        // Parse one field
        let field_start_arena = sheet.arena.len();
        if is_first_row {
            hdr_buf.clear();
        }
        if bytes[i] == b'"' {
            i += 1;
            let mut seg = i;
            while i < len {
                if bytes[i] == b'"' {
                    if i > seg {
                        if is_first_row {
                            hdr_buf.push_str(&text[seg..i]);
                        } else {
                            sheet.arena.push_str(&text[seg..i]);
                        }
                    }
                    if i + 1 < len && bytes[i + 1] == b'"' {
                        if is_first_row {
                            hdr_buf.push('"');
                        } else {
                            sheet.arena.push('"');
                        }
                        i += 2;
                        seg = i;
                    } else {
                        i += 1;
                        seg = i;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            if i > seg && seg < len {
                if is_first_row {
                    hdr_buf.push_str(&text[seg..i]);
                } else {
                    sheet.arena.push_str(&text[seg..i]);
                }
            }
            // Skip any trailing chars before delimiter or newline
            let trail = i;
            while i < len && bytes[i] != delim && bytes[i] != b'\r' && bytes[i] != b'\n' {
                i += 1;
            }
            if i > trail {
                if is_first_row {
                    hdr_buf.push_str(&text[trail..i]);
                } else {
                    sheet.arena.push_str(&text[trail..i]);
                }
            }
        } else {
            let start = i;
            while i < len && bytes[i] != delim && bytes[i] != b'\r' && bytes[i] != b'\n' {
                i += 1;
            }
            if i > start {
                if is_first_row {
                    hdr_buf.push_str(&text[start..i]);
                } else {
                    sheet.arena.push_str(&text[start..i]);
                }
            }
        }

        if is_first_row {
            headers.push(std::mem::take(&mut hdr_buf));
        } else {
            sheet.finish_cell();
        }
        cur_col += 1;

        if i < len && bytes[i] == delim {
            i += 1;
            // Trailing delimiter at EOF produces one final empty field on this row
            if i == len {
                if is_first_row {
                    headers.push(String::new());
                } else {
                    sheet.finish_cell();
                }
                cur_col += 1;
                if cur_col > max_cols {
                    max_cols = cur_col;
                }
                if !is_first_row {
                    sheet.finish_row();
                }
                break;
            }
        } else {
            // End of row (CRLF, CR, LF, or EOF)
            if i < len && bytes[i] == b'\r' {
                i += 1;
                if i < len && bytes[i] == b'\n' {
                    i += 1;
                }
            } else if i < len && bytes[i] == b'\n' {
                i += 1;
            }
            if cur_col > max_cols {
                max_cols = cur_col;
            }
            if is_first_row {
                is_first_row = false;
            } else {
                let _ = field_start_arena;
                sheet.finish_row();
            }
            cur_col = 0;
        }
    }

    // Trim trailing completely blank 1-cell rows
    while sheet.row_count() > 0 {
        let last = sheet.row_count() - 1;
        if sheet.row_len(last) == 1 && sheet.cell(last, 0) == Some("") {
            sheet.pop_last_row();
        } else {
            break;
        }
    }

    if headers.len() < max_cols {
        headers.resize(max_cols, String::new());
    }
    (headers, sheet)
}

/// Returns true if a trimmed cell string looks numeric (currency, percent, signed, grouped).
pub fn is_numeric_cell(s: &str) -> bool {
    let (_, t) = strip_number(s);
    let mut digits = 0usize;
    for b in t.bytes() {
        match b {
            b'0'..=b'9' => digits += 1,
            b'.' | b',' => {}
            b'e' | b'E' | b'+' | b'-' if digits > 0 => {}
            _ => return false,
        }
    }
    digits > 0 && (t.bytes().filter(|&b| b == b'.').count() <= 1 || dot_groups(t))
}

/// "1.234.567" or "1.234.567,89": the dots stand before groups of three digits.
fn dot_groups(t: &str) -> bool {
    let whole = t.split_once(',').map_or(t, |(w, _)| w);
    whole.contains('.') && whole.split('.').skip(1).all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()))
}

/// Splits signs, currency and percent off a numeric-looking cell, in any order
/// ("-$5", "$-5", "12,50 €"): (negative, the digits).
fn strip_number(s: &str) -> (bool, &str) {
    let mut t = s.trim();
    let mut neg = false;
    while let Some(c) = t.chars().next().filter(|c| "$€£¥₱+-".contains(*c)) {
        neg ^= c == '-';
        t = t[c.len_utf8()..].trim_start();
    }
    (neg, t.strip_suffix(['%', '$', '€', '£', '¥', '₱']).map_or(t, str::trim_end))
}

/// True if the comma of the cell can only be a decimal comma ("12,5", "0,125", "1.234,56").
/// "1,250" can be both, so it is not proof.
fn has_decimal_comma(s: &str) -> bool {
    let (_, t) = strip_number(s);
    let Some((whole, frac)) = t.split_once(',') else { return false };
    !frac.contains([',', '.']) && (frac.len() != 3 || whole.len() > 3 || whole == "0")
}

/// Parses a numeric-looking cell (with optional currency, commas, or percent) for sorting.
/// decimal_comma: the column writes 1.234,56 for 1,234.56.
fn parse_sort_number(s: &str, decimal_comma: bool) -> Option<f64> {
    let (neg, t) = strip_number(s);
    // The sizes of a ZIP listing (gate::format_size).
    let (t, unit) = [(" B", 1.0), (" KB", 1024.0), (" MB", 1048576.0), (" GB", 1073741824.0)]
        .into_iter()
        .find_map(|(u, n)| Some((t.strip_suffix(u)?, n)))
        .unwrap_or((t, 1.0));
    let v: f64 = if decimal_comma && t.contains(',') {
        t.replace('.', "").replace(',', ".").parse().ok()?
    } else if dot_groups(t) && (decimal_comma || t.matches('.').count() > 1) {
        t.replace('.', "").parse().ok()?
    } else if t.contains(',') {
        t.replace(',', "").parse().ok()?
    } else {
        t.parse().ok()?
    };
    Some(if neg { -v } else { v } * unit)
}

/// The seconds of a duration as write_excel_datetime shows it ("36:00:00", "-01:30:00").
fn parse_duration(s: &str) -> Option<i64> {
    let (neg, t) = s.trim().strip_prefix('-').map_or((false, s.trim()), |t| (true, t));
    let mut parts = t.split(':');
    let (h, m, sec) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || m.len() != 2 || sec.len() != 2 {
        return None;
    }
    let total = h.parse::<u32>().ok()? as i64 * 3600 + m.parse::<u32>().ok()? as i64 * 60 + sec.parse::<u32>().ok()? as i64;
    Some(if neg { -total } else { total })
}

fn detect_right_align_sheet(col_count: usize, sheet: &SheetData) -> Vec<bool> {
    let mut right = vec![false; col_count];
    let sample_rows = sheet.row_count().min(200);
    for (c, slot) in right.iter_mut().enumerate().take(col_count) {
        let mut non_empty = 0usize;
        let mut numeric = 0usize;
        for r in 0..sample_rows {
            if let Some(val) = sheet.cell(r, c) {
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
    let (raw_headers, mut sheet) = parse_delimited_into_sheet(text, delim);
    let max_cols = raw_headers.len();
    if max_cols == 0 || (max_cols == 1 && raw_headers[0].trim().is_empty() && sheet.row_count() == 0) {
        return TableModel {
            kind_label,
            sheets: vec![SheetData::empty("Data".into(), vec![crate::i18n::tr().table_column.replace("{n}", "1")])],
            active_sheet: 0,
            show_sheet_bar: false,
            footer_summary: None,
            workbook_path: None,
        };
    }

    let mut headers = Vec::with_capacity(max_cols);
    for (c, raw) in raw_headers.into_iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            headers.push(format!("Col {}", c + 1));
        } else if trimmed.len() == raw.len() {
            headers.push(raw);
        } else {
            headers.push(trimmed.to_string());
        }
    }
    let right_align = detect_right_align_sheet(max_cols, &sheet);
    sheet.headers = headers;
    sheet.right_align = right_align;
    TableModel {
        kind_label,
        sheets: vec![sheet],
        active_sheet: 0,
        show_sheet_bar: false,
        footer_summary: None,
        workbook_path: None,
    }
}

fn write_excel_serial(out: &mut String, serial: f64) {
    if !serial.is_finite() || !(-1_000_000.0..=10_000_000.0).contains(&serial) {
        return;
    }
    let mut days = serial.floor() as i64;
    let frac = serial - (days as f64);
    let mut has_time = frac.abs() >= 1e-6;
    let mut total_secs = if has_time {
        (frac * 86400.0).round() as u32
    } else {
        0
    };
    if total_secs >= 86400 {
        days = days.saturating_add(1);
        total_secs = 0;
        has_time = true;
    }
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
    if !has_time {
        let _ = write!(out, "{y:04}-{m:02}-{d:02}");
    } else {
        let hh = total_secs / 3600;
        let mm = (total_secs % 3600) / 60;
        let ss = total_secs % 60;
        let _ = write!(out, "{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02}");
    }
}

fn write_duration(out: &mut String, negative: bool, secs: u64) {
    let sign = if negative && secs > 0 { "-" } else { "" };
    let _ = write!(out, "{sign}{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60);
}

/// The seconds of an ODS time ("PT36H00M00S", "-PT1H30M", "PT0H0M1.5S").
fn iso_duration_secs(s: &str) -> Option<u64> {
    let mut rest = s.trim_start_matches('-').strip_prefix("PT")?;
    let mut secs = 0.0;
    while let Some(i) = rest.find(['H', 'M', 'S']) {
        secs += rest[..i].parse::<f64>().ok()? * match rest.as_bytes()[i] { b'H' => 3600.0, b'M' => 60.0, _ => 1.0 };
        rest = &rest[i + 1..];
    }
    rest.is_empty().then_some(secs.round() as u64)
}

/// A date, a time of day (a serial below 1 has no date) or a duration ([h]:mm:ss).
fn write_excel_datetime(out: &mut String, dt: &calamine::ExcelDateTime) {
    let v = dt.as_f64();
    let time_only = (0.0..1.0).contains(&v);
    if dt.is_duration() || time_only {
        if !v.is_finite() || v.abs() > 10_000_000.0 {
            return;
        }
        write_duration(out, v < 0.0, (v.abs() * 86400.0).round() as u64);
        return;
    }
    // The 1904 date system starts 1462 days later. calamine keeps its flag private, so compare
    // its conversion with the same serial in the 1900 system: another year means 1904.
    let is_1904 = calamine::ExcelDateTime::to_ymd_hms_milli(dt).0 != calamine::ExcelDateTime::new(v, calamine::ExcelDateTimeType::DateTime, false).to_ymd_hms_milli().0;
    write_excel_serial(out, if is_1904 { v + 1462.0 } else { v });
}

#[cfg(test)]
fn format_excel_serial(serial: f64) -> String {
    let mut s = String::new();
    write_excel_serial(&mut s, serial);
    s
}

fn push_calamine_cell(out: &mut String, cell: &calamine::Data) {
    use calamine::Data;
    match cell {
        Data::Empty => {}
        Data::String(s) => out.push_str(s),
        Data::DateTimeIso(s) => out.push_str(&s.replacen('T', " ", 1)),
        Data::DurationIso(s) => match iso_duration_secs(s) {
            Some(secs) => write_duration(out, s.starts_with('-'), secs),
            None => out.push_str(s),
        },
        Data::Int(i) => {
            let _ = write!(out, "{i}");
        }
        Data::Float(f) => {
            if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e15 {
                let _ = write!(out, "{f:.0}");
            } else {
                let from = out.len();
                let _ = write!(out, "{f}");
                // Excel shows 15 digits: 0.1+0.2 is 0.3, not 0.30000000000000004.
                if out.len() - from > 16 {
                    out.truncate(from);
                    let _ = write!(out, "{}", format!("{f:.14e}").parse::<f64>().unwrap_or(*f));
                }
            }
        }
        Data::Bool(b) => out.push_str(if *b { "TRUE" } else { "FALSE" }),
        Data::DateTime(dt) => write_excel_datetime(out, dt),
        Data::Error(e) => {
            let _ = write!(out, "{e}"); // as Excel: #DIV/0!
        }
    }
}

/// Ceilings for sheet preallocation. Calamine dimensions come from the file,
/// so a crafted header can claim enormous h * w; preallocating from those
/// numbers unchecked overflows (panic in debug, capacity-overflow abort in
/// release) before a single real cell is read. Preallocation is only a
/// performance hint, so it is clamped and the arena still grows on demand.
const MAX_SHEET_PREALLOC_BYTES: usize = 16 * 1024 * 1024;
const MAX_SHEET_PREALLOC_CELLS: usize = MAX_SHEET_PREALLOC_BYTES / 4;

/// (arena bytes, cell_ends, row_starts) capacities for a sheet of
/// data_rows x w, computed with saturating math and clamped to the
/// ceilings above. Never panics or overflows for any input dimensions.
fn sheet_prealloc_capacities(data_rows: usize, w: usize) -> (usize, usize, usize) {
    let cells = data_rows.saturating_mul(w);
    let arena = cells.saturating_mul(8).min(MAX_SHEET_PREALLOC_BYTES);
    let cell_ends = cells.min(MAX_SHEET_PREALLOC_CELLS);
    let row_starts = data_rows.saturating_add(1).min(MAX_SHEET_PREALLOC_CELLS);
    (arena, cell_ends, row_starts)
}

fn sheet_from_range(name: String, range: &calamine::Range<calamine::Data>) -> SheetData {
    let (h, w) = range.get_size();
    // The range starts at the first used cell: its first column can be C.
    let col0 = range.start().map_or(0, |(_, c)| c as usize);
    if h == 0 || w == 0 {
        return SheetData::empty(name, vec!["A".into()]);
    }

    let mut rows_iter = range.rows();
    let first_row = rows_iter.next();
    let mut first_strs: Vec<String> = Vec::with_capacity(w.min(MAX_SHEET_PREALLOC_CELLS));
    if let Some(r0) = first_row {
        for cell in r0 {
            let mut s = String::new();
            push_calamine_cell(&mut s, cell);
            first_strs.push(s);
        }
    }
    let first_has_text = first_strs.iter().any(|c| !c.trim().is_empty() && !is_numeric_cell(c));

    let data_rows_est = if first_has_text { h.saturating_sub(1) } else { h };
    let (arena_cap, cell_cap, row_cap) = sheet_prealloc_capacities(data_rows_est, w);
    let mut sheet = SheetData {
        name,
        headers: Vec::with_capacity(w.min(MAX_SHEET_PREALLOC_CELLS)),
        arena: String::with_capacity(arena_cap),
        cell_ends: Vec::with_capacity(cell_cap),
        row_starts: Vec::with_capacity(row_cap),
        right_align: Vec::new(),
        loaded: true,
    };
    sheet.row_starts.push(0);

    if first_has_text {
        for (c, s) in first_strs.into_iter().enumerate() {
            let t = s.trim();
            if t.is_empty() {
                sheet.headers.push(excel_col_name(col0 + c));
            } else if t.len() == s.len() {
                sheet.headers.push(s);
            } else {
                sheet.headers.push(t.to_string());
            }
        }
    } else {
        sheet.headers = (col0..col0 + w).map(excel_col_name).collect();
        for s in &first_strs {
            sheet.arena.push_str(s);
            sheet.finish_cell();
        }
        sheet.finish_row();
    }

    for row in rows_iter {
        for cell in row {
            push_calamine_cell(&mut sheet.arena, cell);
            sheet.finish_cell();
        }
        sheet.finish_row();
    }

    sheet.right_align = detect_right_align_sheet(w, &sheet);
    sheet
}

fn load_single_sheet(path: &str, sheet_name: &str) -> Result<SheetData, String> {
    use calamine::{open_workbook_auto, Reader};
    let t = crate::i18n::tr();
    let mut wb = open_workbook_auto(path).map_err(|e| format!("{}{e}", t.table_spreadsheet_open_failed_prefix))?;
    let range = wb
        .worksheet_range(sheet_name)
        .map_err(|e| format!("{}{sheet_name}{}{e}", t.table_read_sheet_prefix, t.table_read_sheet_suffix))?;
    Ok(sheet_from_range(sheet_name.to_string(), &range))
}

/// Loads .xlsx, .xls, .xlsb, .ods, or .xlsm into a multi-sheet TableModel via calamine.
/// Only sheet 0 is materialized upfront; additional sheets lazy-load on tab click.
pub fn load_spreadsheet(path: &str) -> Result<TableModel, String> {
    use calamine::{open_workbook_auto, Reader};
    let mut wb = open_workbook_auto(path).map_err(|e| format!("{}{e}", crate::i18n::tr().table_spreadsheet_open_failed_prefix))?;
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("XLSX")
        .to_ascii_uppercase();
    let names = wb.sheet_names();
    let mut sheets = Vec::with_capacity(names.len().max(1));

    for (idx, name) in names.into_iter().enumerate() {
        if idx == 0 {
            match wb.worksheet_range(&name) {
                Ok(range) => sheets.push(sheet_from_range(name, &range)),
                Err(e) => {
                    let t = crate::i18n::tr();
                    let error = format!("{}{name}{}{e}", t.table_read_sheet_prefix, t.table_read_sheet_suffix);
                    sheets.push(SheetData::failed(name, &error));
                }
            }
        } else {
            sheets.push(SheetData::unloaded(name));
        }
    }

    if sheets.is_empty() {
        sheets.push(SheetData::empty("Sheet1".into(), vec!["A".into()]));
    }

    Ok(TableModel {
        kind_label: ext,
        show_sheet_bar: true,
        sheets,
        active_sheet: 0,
        footer_summary: None,
        workbook_path: Some(path.to_string()),
    })
}

/// Lists entries of a .zip archive (name/path, uncompressed size, compressed size, ratio, modified).
pub fn load_zip(path: &str) -> Result<TableModel, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}{e}", crate::i18n::tr().table_zip_open_failed_prefix))?;
    load_zip_from_reader(BufReader::with_capacity(64 * 1024, file))
}

pub fn load_zip_from_reader<R: Read + std::io::Seek>(reader: R) -> Result<TableModel, String> {
    let mut archive = zip::ZipArchive::new(reader).map_err(|e| format!("{}{e}", crate::i18n::tr().table_zip_invalid_prefix))?;
    let count = archive.len();

    let mut sheet = SheetData {
        name: "Archive".into(),
        headers: {
            let t = crate::i18n::tr();
            vec![t.zip_col_name.into(), t.zip_col_size.into(), t.zip_col_packed.into(), t.zip_col_ratio.into(), t.zip_col_modified.into()]
        },
        arena: String::with_capacity(count * 64),
        cell_ends: Vec::with_capacity(count * 5),
        row_starts: Vec::with_capacity(count + 1),
        right_align: vec![false, true, true, true, false],
        loaded: true,
    };
    sheet.row_starts.push(0);

    let mut total_uncomp: u64 = 0;
    let mut total_comp: u64 = 0;

    for i in 0..count {
        let entry = match archive.by_index_raw(i) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let is_dir = entry.is_dir();
        let size = entry.size();
        let packed = entry.compressed_size();
        total_uncomp = total_uncomp.saturating_add(size);
        total_comp = total_comp.saturating_add(packed);

        // Col 0: Name
        match entry.name() {
            Ok(n) => sheet.arena.push_str(&n),
            Err(_) => sheet.arena.push_str(&String::from_utf8_lossy(entry.name_raw())),
        }
        sheet.finish_cell();

        // Col 1: Size
        if is_dir {
            sheet.arena.push_str("<DIR>");
        } else {
            sheet.arena.push_str(&gate::format_size(size));
        }
        sheet.finish_cell();

        // Col 2: Packed
        if !is_dir {
            sheet.arena.push_str(&gate::format_size(packed));
        }
        sheet.finish_cell();

        // Col 3: Ratio
        if size > 0 {
            let pct = (100.0 * (1.0 - (packed as f64 / size as f64))).clamp(0.0, 100.0);
            let _ = write!(sheet.arena, "{pct:.0}%");
        } else if is_dir {
            sheet.arena.push('—');
        } else {
            sheet.arena.push_str("0%");
        }
        sheet.finish_cell();

        // Col 4: Modified
        if let Some(dt) = entry.last_modified() {
            let _ = write!(
                sheet.arena,
                "{:04}-{:02}-{:02} {:02}:{:02}",
                dt.year(),
                dt.month(),
                dt.day(),
                dt.hour(),
                dt.minute()
            );
        }
        sheet.finish_cell();

        sheet.finish_row();
    }

    let t = crate::i18n::tr();
    let entry_word = if count == 1 { t.zip_entry_one } else { t.zip_entry_many };
    let summary = t
        .zip_summary_template
        .replace("{count}", &format_count(count))
        .replace("{word}", entry_word)
        .replace("{size}", &gate::format_size(total_uncomp))
        .replace("{packed}", &gate::format_size(total_comp));

    Ok(TableModel {
        kind_label: "ZIP".into(),
        sheets: vec![sheet],
        active_sheet: 0,
        show_sheet_bar: false,
        footer_summary: Some(summary),
        workbook_path: None,
    })
}

// ---------------------------------------------------------------------------
// Sorting helper (non-destructive row index indirection)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SortDir {
    Asc,
    Desc,
}

fn build_sorted_order(sheet: &SheetData, col: usize, dir: SortDir) -> Vec<u32> {
    let mut order: Vec<u32> = (0..sheet.row_count() as u32).collect();
    sort_rows(sheet, &mut order, col, dir);
    order
}

/// Sorts rows by the cells of col. Equal cells keep their order.
fn sort_rows(sheet: &SheetData, order: &mut [u32], col: usize, dir: SortDir) {
    let numeric = sheet.right_align.get(col).copied().unwrap_or(false);
    let decimal_comma = numeric && (0..sheet.row_count()).any(|r| sheet.cell(r, col).is_some_and(|c| is_numeric_cell(c) && has_decimal_comma(c)));
    // A column of durations only: as text, 100:00:00 comes before 36:00:00.
    let durations = !numeric && (0..sheet.row_count()).all(|r| sheet.cell(r, col).is_none_or(|c| c.trim().is_empty() || parse_duration(c).is_some()));
    order.sort_by(|&a, &b| {
        let sa = sheet.cell(a as usize, col).unwrap_or("");
        let sb = sheet.cell(b as usize, col).unwrap_or("");
        let ord = if numeric {
            match (parse_sort_number(sa, decimal_comma), parse_sort_number(sb, decimal_comma)) {
                (Some(na), Some(nb)) => na.total_cmp(&nb),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => cmp_ascii_ci(sa, sb),
            }
        } else if durations {
            parse_duration(sa).cmp(&parse_duration(sb))
        } else {
            cmp_ascii_ci(sa, sb)
        };
        match dir {
            SortDir::Asc => ord,
            SortDir::Desc => ord.reverse(),
        }
    });
}

#[inline]
fn contains_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let h = haystack.as_bytes();
        let n = needle_lower.as_bytes();
        if n.len() > h.len() {
            return false;
        }
        return h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n));
    }
    haystack.to_lowercase().contains(needle_lower)
}

fn build_filtered_order(sheet: &SheetData, query: &str, sort: Option<(usize, SortDir)>) -> Vec<u32> {
    let q = query.trim();
    if q.is_empty() {
        return match sort {
            Some((col, dir)) => build_sorted_order(sheet, col, dir),
            None => Vec::new(),
        };
    }
    let q_lower = q.to_lowercase();
    let n = sheet.row_count();
    let mut order: Vec<u32> = Vec::with_capacity(n.min(1024));
    for r in 0..n {
        let cell_start = sheet.row_starts[r] as usize;
        let cell_end = sheet.row_starts[r + 1] as usize;
        let byte_start = if cell_start == 0 {
            0
        } else {
            sheet.cell_ends[cell_start - 1] as usize
        };
        let byte_end = if cell_end == 0 {
            0
        } else {
            sheet.cell_ends[cell_end - 1] as usize
        };
        // The row text first, which is fast, then each cell: a match must not cross two cells.
        if byte_end > byte_start
            && contains_ci(&sheet.arena[byte_start..byte_end], &q_lower)
            && (0..sheet.row_len(r)).any(|c| sheet.cell(r, c).is_some_and(|t| contains_ci(t, &q_lower)))
        {
            order.push(r as u32);
        }
    }
    if let Some((col, dir)) = sort {
        sort_rows(sheet, &mut order, col, dir);
    }
    order
}

fn cmp_ascii_ci(a: &str, b: &str) -> std::cmp::Ordering {
    for (ba, bb) in a.bytes().zip(b.bytes()) {
        let la = ba.to_ascii_lowercase();
        let lb = bb.to_ascii_lowercase();
        if la != lb {
            return la.cmp(&lb);
        }
    }
    a.len().cmp(&b.len())
}

// ---------------------------------------------------------------------------
// Win32 Virtual SysListView32 Container + Custom-Painted Header + Sheet Bar
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct TableColors {
    canvas: u32,
    odd_row: u32,
    selected_row: u32,
    row_divider: u32,
    text: u32,
    muted_text: u32,
    selected_text: u32,
    header_bg: u32,
    header_hover: u32,
    header_text: u32,
    header_sep: u32,
    header_border: u32,
    accent: u32,
}

fn table_colors() -> TableColors {
    let p = theme::palette();
    if theme::is_dark() {
        TableColors {
            canvas: theme::rgb(24, 24, 24),
            odd_row: theme::rgb(29, 29, 31),
            selected_row: theme::rgb(38, 79, 120),
            row_divider: theme::rgb(44, 44, 44),
            text: theme::rgb(230, 230, 230),
            muted_text: p.text_secondary,
            selected_text: theme::rgb(255, 255, 255),
            header_bg: theme::rgb(37, 37, 38),
            header_hover: theme::rgb(48, 48, 52),
            header_text: theme::rgb(228, 228, 228),
            header_sep: theme::rgb(56, 56, 56),
            header_border: theme::rgb(58, 58, 58),
            accent: p.accent,
        }
    } else {
        TableColors {
            canvas: theme::rgb(255, 255, 255),
            odd_row: theme::rgb(248, 249, 251),
            selected_row: theme::rgb(218, 234, 250),
            row_divider: theme::rgb(232, 232, 232),
            text: theme::rgb(31, 31, 31),
            muted_text: p.text_secondary,
            selected_text: theme::rgb(20, 20, 20),
            header_bg: theme::rgb(243, 243, 243),
            header_hover: theme::rgb(232, 232, 236),
            header_text: theme::rgb(31, 31, 31),
            header_sep: theme::rgb(220, 220, 220),
            header_border: theme::rgb(216, 216, 216),
            accent: p.accent,
        }
    }
}

struct TableState {
    model: TableModel,
    lv: HWND,
    font: HFONT,
    header_font: HFONT,
    row_img_list: HIMAGELIST,
    dpi: u32,
    colors: TableColors,
    scratch: Vec<u16>,
    // Column sorting & header hover
    sort_col: Option<usize>,
    sort_dir: SortDir,
    /// The width that each column got from its text, to know the ones the user changed.
    auto_w: Vec<i32>,
    row_order: Vec<u32>,
    hover_col: Option<i32>,
    hdr_tracking: bool,
    // Sheet bar layout & overflow scrolling
    tab_rects: Vec<RECT>,
    hover_tab: Option<usize>,
    tracking_mouse: bool,
    sheet_scroll_x: i32,
    sheet_total_w: i32,
    btn_left_rc: RECT,
    btn_right_rc: RECT,
    hover_scroll_btn: i8, // -1 = left, 1 = right, 0 = none
    // Quick filter bar (Ctrl+F)
    filter_open: bool,
    filter_edit: HWND,
    filter_text: String,
    filter_brush: HBRUSH,
    filter_close_rc: RECT,
    hover_filter_close: bool,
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

    fn filter_bar_height(&self) -> i32 {
        if self.filter_open {
            self.s(FILTER_BAR_H)
        } else {
            0
        }
    }

    #[inline]
    fn filter_active(&self) -> bool {
        self.filter_open && !self.filter_text.trim().is_empty()
    }

    #[inline]
    fn data_row(&self, display_row: usize) -> usize {
        if self.row_order.is_empty() && !self.filter_active() {
            display_row
        } else {
            self.row_order.get(display_row).copied().unwrap_or(display_row as u32) as usize
        }
    }

    fn rebuild_view_rows(&mut self, hwnd: HWND) {
        let Some(sheet) = self.model.sheets.get(self.model.active_sheet) else {
            return;
        };
        let sort = self.sort_col.map(|c| (c, self.sort_dir));
        let query = if self.filter_open { self.filter_text.as_str() } else { "" };
        self.row_order = build_filtered_order(sheet, query, sort);
        let count = if self.filter_active() {
            self.row_order.len()
        } else {
            sheet.row_count()
        }
        .min(i32::MAX as usize);
        unsafe {
            SendMessageW(
                self.lv,
                LVM_SETITEMCOUNT,
                count,
                (LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL) as isize,
            );
            InvalidateRect(self.lv, std::ptr::null(), 1);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            PostMessageW(GetParent(hwnd), WM_TABLE_STATUS, hwnd as usize, 0);
        }
    }

    fn make_fonts(&mut self) {
        unsafe {
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            if !self.header_font.is_null() {
                DeleteObject(self.header_font);
            }
            let mut lf: LOGFONTW = std::mem::zeroed();
            lf.lfHeight = -muldiv(95, self.dpi as i32, 720);
            lf.lfWeight = 400;
            lf.lfQuality = CLEARTYPE_QUALITY;
            for (d, s) in lf.lfFaceName.iter_mut().zip(theme::dialog_face().encode_utf16()) {
                *d = s;
            }
            self.font = CreateFontIndirectW(&lf);

            lf.lfHeight = -muldiv(92, self.dpi as i32, 720);
            lf.lfWeight = 600;
            self.header_font = CreateFontIndirectW(&lf);

            if !self.lv.is_null() {
                SendMessageW(self.lv, WM_SETFONT, self.font as usize, 1);
            }
            if !self.filter_edit.is_null() {
                SendMessageW(self.filter_edit, WM_SETFONT, self.font as usize, 1);
            }
        }
    }

    fn apply_row_height(&mut self) {
        unsafe {
            let row_h = self.s(ROW_H).max(20);
            let new_il = ImageList_Create(1, row_h, ILC_COLOR32, 1, 0);
            if new_il != 0 && !self.lv.is_null() {
                SendMessageW(self.lv, LVM_SETIMAGELIST, LVSIL_SMALL as usize, new_il as isize);
            }
            if self.row_img_list != 0 {
                ImageList_Destroy(self.row_img_list);
            }
            self.row_img_list = new_il;
        }
    }

    fn apply_colors(&mut self) {
        self.colors = table_colors();
        let tc = self.colors;
        unsafe {
            theme::apply_control(self.lv, "DarkMode_Explorer");
            SendMessageW(self.lv, LVM_SETBKCOLOR, 0, tc.canvas as isize);
            SendMessageW(self.lv, LVM_SETTEXTBKCOLOR, 0, tc.canvas as isize);
            SendMessageW(self.lv, LVM_SETTEXTCOLOR, 0, tc.text as isize);
            let hdr = SendMessageW(self.lv, LVM_GETHEADER, 0, 0) as HWND;
            if !hdr.is_null() {
                InvalidateRect(hdr, std::ptr::null(), 1);
            }
            if !self.filter_brush.is_null() {
                DeleteObject(self.filter_brush);
            }
            self.filter_brush = CreateSolidBrush(theme::palette().surface);
            if !self.filter_edit.is_null() {
                theme::apply_control(self.filter_edit, "DarkMode_CFD");
                InvalidateRect(self.filter_edit, std::ptr::null(), 1);
            }
            InvalidateRect(self.lv, std::ptr::null(), 1);
        }
    }

    fn populate_sheet(&mut self) {
        self.model.ensure_sheet_loaded(self.model.active_sheet);
        self.sort_col = None;
        self.row_order.clear();
        if self.filter_active() {
            if let Some(sheet) = self.model.sheets.get(self.model.active_sheet) {
                self.row_order = build_filtered_order(sheet, &self.filter_text, None);
            }
        }
        unsafe {
            SendMessageW(self.lv, WM_SETREDRAW, 0, 0);
            SendMessageW(self.lv, LVM_SETITEMCOUNT, 0, 0);
            while SendMessageW(self.lv, LVM_DELETECOLUMN, 0, 0) != 0 {}

            let Some(sheet) = self.model.sheets.get(self.model.active_sheet) else {
                SendMessageW(self.lv, WM_SETREDRAW, 1, 0);
                return;
            };

            let hdc = GetDC(self.lv);
            let min_w = self.s(72);
            // One column has the whole width, for example the reason of an unreadable sheet.
            let max_w = self.s(if sheet.headers.len() == 1 { 1200 } else { 380 });
            let pad = self.s(CELL_PAD_X * 2 + 12);
            let sample_rows = sheet.row_count().min(60);
            self.auto_w.clear();

            for (c, hdr) in sheet.headers.iter().enumerate() {
                let old_hdr_font = SelectObject(hdc, self.header_font);
                let mut w_px = measure_text_w(hdc, hdr) + pad + self.s(12);
                SelectObject(hdc, self.font);
                for r in 0..sample_rows {
                    if let Some(cell) = sheet.cell(r, c) {
                        let sample = if cell.len() > 80 {
                            &cell[..cell.floor_char_boundary(80)]
                        } else {
                            cell
                        };
                        let cw = measure_text_w(hdc, sample) + pad;
                        if cw > w_px {
                            w_px = cw;
                        }
                    }
                }
                SelectObject(hdc, old_hdr_font);
                let width = w_px.clamp(min_w, max_w);
                self.auto_w.push(width);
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
            ReleaseDC(self.lv, hdc);

            let count = if self.filter_active() {
                self.row_order.len()
            } else {
                sheet.row_count()
            }
            .min(i32::MAX as usize);
            SendMessageW(
                self.lv,
                LVM_SETITEMCOUNT,
                count,
                (LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL) as isize,
            );
            SendMessageW(self.lv, WM_SETREDRAW, 1, 0);
            let hdr = SendMessageW(self.lv, LVM_GETHEADER, 0, 0) as HWND;
            if !hdr.is_null() {
                InvalidateRect(hdr, std::ptr::null(), 1);
            }
            InvalidateRect(self.lv, std::ptr::null(), 1);
        }
    }

    fn toggle_sort(&mut self, col: usize) {
        let Some(sheet) = self.model.sheets.get(self.model.active_sheet) else {
            return;
        };
        if col >= sheet.headers.len() {
            return;
        }
        match self.sort_col {
            Some(c) if c == col && self.sort_dir == SortDir::Asc => {
                self.sort_dir = SortDir::Desc;
            }
            Some(c) if c == col && self.sort_dir == SortDir::Desc => {
                self.sort_col = None;
            }
            _ => {
                self.sort_col = Some(col);
                self.sort_dir = SortDir::Asc;
            }
        }
        let sort = self.sort_col.map(|c| (c, self.sort_dir));
        let q = if self.filter_open { self.filter_text.as_str() } else { "" };
        self.row_order = build_filtered_order(sheet, q, sort);
        unsafe {
            let hdr = SendMessageW(self.lv, LVM_GETHEADER, 0, 0) as HWND;
            if !hdr.is_null() {
                InvalidateRect(hdr, std::ptr::null(), 0);
            }
            InvalidateRect(self.lv, std::ptr::null(), 0);
        }
    }

    fn layout(&self, hwnd: HWND) {
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let fh = self.filter_bar_height();
            let bh = self.bar_height();
            let lv_h = (rc.bottom - fh - bh).max(0);
            if !self.filter_edit.is_null() {
                if self.filter_open {
                    let pad_x = self.s(10);
                    let edit_h = self.s(22);
                    let edit_y = (fh - edit_h) / 2;
                    let max_w = self.s(320);
                    let avail = (rc.right - self.s(180)).max(self.s(120));
                    let edit_w = avail.min(max_w);
                    SetWindowPos(
                        self.filter_edit,
                        std::ptr::null_mut(),
                        pad_x,
                        edit_y,
                        edit_w,
                        edit_h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                } else {
                    ShowWindow(self.filter_edit, SW_HIDE);
                }
            }
            SetWindowPos(
                self.lv,
                std::ptr::null_mut(),
                0,
                fh,
                rc.right,
                lv_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn paint_filter_bar(&mut self, hdc: HDC, rc: &RECT) {
        if !self.filter_open {
            self.filter_close_rc = unsafe { std::mem::zeroed() };
            return;
        }
        unsafe {
            let fh = self.filter_bar_height();
            let bar = RECT { left: 0, top: 0, right: rc.right, bottom: fh };
            let p = theme::palette();
            SetDCBrushColor(hdc, p.strip);
            FillRect(hdc, &bar, GetStockObject(DC_BRUSH) as HBRUSH);
            let sep = RECT { left: 0, top: (fh - 1).max(0), right: rc.right, bottom: fh };
            SetDCBrushColor(hdc, p.separator);
            FillRect(hdc, &sep, GetStockObject(DC_BRUSH) as HBRUSH);

            let pad_x = self.s(10);
            let edit_h = self.s(22);
            let edit_y = (fh - edit_h) / 2;
            let max_w = self.s(320);
            let avail = (rc.right - self.s(180)).max(self.s(120));
            let edit_w = avail.min(max_w);
            let frame = RECT {
                left: pad_x - 2,
                top: edit_y - 2,
                right: pad_x + edit_w + 2,
                bottom: edit_y + edit_h + 2,
            };
            theme::round_rect(hdc, frame, self.s(4), true, p.surface, p.separator);

            let btn_sz = self.s(24);
            let close_rc = RECT {
                left: rc.right - btn_sz - self.s(6),
                top: (fh - btn_sz) / 2,
                right: rc.right - self.s(6),
                bottom: (fh + btn_sz) / 2,
            };
            self.filter_close_rc = close_rc;
            if self.hover_filter_close {
                theme::round_rect(hdc, close_rc, self.s(4), false, p.hover, p.strip);
            }
            let old_f = SelectObject(hdc, self.font);
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, p.text_secondary);
            let mut xrc = close_rc;
            let wx = wide("×");
            DrawTextW(hdc, wx.as_ptr(), -1, &mut xrc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

            let total = self.model.sheets.get(self.model.active_sheet).map_or(0, |s| s.row_count());
            let label = if self.filter_text.trim().is_empty() {
                crate::i18n::tr().table_rows.replace("{n}", &total.to_string())
            } else {
                let matched = self.row_order.len();
                if matched == 0 {
                    crate::i18n::tr().table_no_match.to_string()
                } else {
                    crate::i18n::tr().table_rows_matched.replace("{m}", &matched.to_string()).replace("{n}", &total.to_string())
                }
            };
            let mut lrc = RECT {
                left: frame.right + self.s(10),
                top: 0,
                right: close_rc.left - self.s(8),
                bottom: fh,
            };
            if lrc.right > lrc.left {
                let wl = wide(&label);
                DrawTextW(
                    hdc,
                    wl.as_ptr(),
                    -1,
                    &mut lrc,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            }
            SelectObject(hdc, old_f);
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

            SetBkMode(hdc, TRANSPARENT as i32);
            self.tab_rects.clear();

            let pad_x = self.s(SHEET_TAB_PAD);
            let gap = self.s(SHEET_TAB_GAP);
            let left_margin = self.s(8);
            let top = bar.top + self.s(3);
            let bottom = bar.bottom - self.s(3);

            // Measure total width of all sheet tabs
            let mut widths = Vec::with_capacity(self.model.sheets.len());
            let mut total_w = left_margin;
            for (i, sheet) in self.model.sheets.iter().enumerate() {
                let tab_font = if i == self.model.active_sheet { self.header_font } else { self.font };
                let old_font = SelectObject(hdc, tab_font);
                let w = measure_text_w(hdc, &sheet.name) + pad_x * 2;
                SelectObject(hdc, old_font);
                widths.push(w);
                total_w += w + gap;
            }
            self.sheet_total_w = total_w;

            let btn_w = self.s(24);
            let overflow = total_w > rc.right - left_margin;
            let clip_right = if overflow { rc.right - btn_w * 2 - self.s(10) } else { rc.right };
            let max_scroll = (total_w - clip_right).max(0);
            self.sheet_scroll_x = self.sheet_scroll_x.clamp(0, max_scroll);

            let saved = SaveDC(hdc);
            IntersectClipRect(hdc, bar.left, bar.top, clip_right.max(bar.left), bar.bottom);

            let mut x = left_margin - self.sheet_scroll_x;
            for (i, sheet) in self.model.sheets.iter().enumerate() {
                let w = widths[i];
                let tr = RECT { left: x, top, right: x + w, bottom };
                if tr.right > bar.left && tr.left < clip_right {
                    let active = i == self.model.active_sheet;
                    let hovered = self.hover_tab == Some(i);
                    let tab_font = if active { self.header_font } else { self.font };
                    let old_font = SelectObject(hdc, tab_font);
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
                    SelectObject(hdc, old_font);
                }
                let hit_rc = RECT {
                    left: tr.left.max(bar.left),
                    top: tr.top,
                    right: tr.right.min(clip_right),
                    bottom: tr.bottom,
                };
                self.tab_rects.push(hit_rc);
                x += w + gap;
            }
            RestoreDC(hdc, saved);

            if overflow {
                let r_right = rc.right - self.s(4);
                let l_right = r_right - btn_w - self.s(2);
                self.btn_right_rc = RECT { left: r_right - btn_w, top, right: r_right, bottom };
                self.btn_left_rc = RECT { left: l_right - btn_w, top, right: l_right, bottom };
                let old_f = SelectObject(hdc, self.font);
                for (dir, brc, glyph, enabled) in [
                    (-1i8, self.btn_left_rc, "‹", self.sheet_scroll_x > 0),
                    (1i8, self.btn_right_rc, "›", self.sheet_scroll_x < max_scroll),
                ] {
                    if self.hover_scroll_btn == dir && enabled {
                        theme::round_rect(hdc, brc, self.s(4), false, p.hover, p.strip);
                    }
                    SetTextColor(hdc, if enabled { p.text } else { p.separator });
                    let mut grc = brc;
                    let wg = wide(glyph);
                    DrawTextW(hdc, wg.as_ptr(), -1, &mut grc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                }
                SelectObject(hdc, old_f);
            } else {
                self.btn_left_rc = std::mem::zeroed();
                self.btn_right_rc = std::mem::zeroed();
            }
        }
    }
}

unsafe fn measure_text_w(hdc: HDC, s: &str) -> i32 {
    let w = wide(s);
    let mut r: RECT = std::mem::zeroed();
    DrawTextW(hdc, w.as_ptr(), -1, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
    r.right - r.left
}

unsafe fn paint_header_dc(hdr: HWND, hdc: HDC, st: &TableState) {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hdr, &mut rc);
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 {
        return;
    }

    let tc = st.colors;
    let mem = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, w, h);
    let old_bmp = SelectObject(mem, bmp);

    SetDCBrushColor(mem, tc.header_bg);
    FillRect(mem, &rc, GetStockObject(DC_BRUSH) as HBRUSH);

    let old_font = SelectObject(mem, st.header_font);
    SetBkMode(mem, TRANSPARENT as i32);

    let pad_x = st.s(CELL_PAD_X);
    let sep_inset = st.s(6);
    let count = SendMessageW(hdr, HDM_GETITEMCOUNT, 0, 0) as i32;
    let mut text_buf = [0u16; 256];

    for i in 0..count {
        let mut item_rc: RECT = std::mem::zeroed();
        if SendMessageW(hdr, HDM_GETITEMRECT, i as usize, &mut item_rc as *mut RECT as isize) == 0 {
            continue;
        }
        if item_rc.right <= 0 || item_rc.left >= rc.right {
            continue;
        }

        // Subtle hover highlight on hovered column header
        if st.hover_col == Some(i) {
            let hrc = RECT {
                left: item_rc.left,
                top: item_rc.top,
                right: (item_rc.right - 1).max(item_rc.left),
                bottom: (item_rc.bottom - 1).max(item_rc.top),
            };
            SetDCBrushColor(mem, tc.header_hover);
            FillRect(mem, &hrc, GetStockObject(DC_BRUSH) as HBRUSH);
        }

        let sep = RECT {
            left: item_rc.right - 1,
            top: (item_rc.top + sep_inset).min(item_rc.bottom - 1),
            right: item_rc.right,
            bottom: (item_rc.bottom - sep_inset).max(item_rc.top + 1),
        };
        SetDCBrushColor(mem, tc.header_sep);
        FillRect(mem, &sep, GetStockObject(DC_BRUSH) as HBRUSH);

        let is_sorted = st.sort_col == Some(i as usize);
        let sort_w = if is_sorted { st.s(14) } else { 0 };

        let mut hdi: HDITEMW = std::mem::zeroed();
        hdi.mask = HDI_TEXT | HDI_FORMAT;
        hdi.pszText = text_buf.as_mut_ptr();
        hdi.cchTextMax = text_buf.len() as i32;
        if SendMessageW(hdr, HDM_GETITEMW, i as usize, &mut hdi as *mut HDITEMW as isize) != 0 {
            let right_aligned = (hdi.fmt & HDF_RIGHT) != 0;
            let mut tr = RECT {
                left: item_rc.left + pad_x + if right_aligned { sort_w } else { 0 },
                top: item_rc.top,
                right: (item_rc.right - pad_x - if right_aligned { 0 } else { sort_w })
                    .max(item_rc.left + pad_x),
                bottom: (item_rc.bottom - 1).max(item_rc.top),
            };
            let align = if right_aligned { DT_RIGHT } else { DT_LEFT };
            SetTextColor(mem, tc.header_text);
            DrawTextW(
                mem,
                text_buf.as_ptr(),
                -1,
                &mut tr,
                align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );

            if is_sorted {
                let glyph = if st.sort_dir == SortDir::Asc { "▲" } else { "▼" };
                let wg = wide(glyph);
                let mut grc = if right_aligned {
                    RECT {
                        left: item_rc.left + pad_x / 2,
                        top: item_rc.top,
                        right: item_rc.left + pad_x + sort_w,
                        bottom: (item_rc.bottom - 1).max(item_rc.top),
                    }
                } else {
                    RECT {
                        left: (item_rc.right - pad_x - sort_w).max(item_rc.left),
                        top: item_rc.top,
                        right: item_rc.right - pad_x / 2,
                        bottom: (item_rc.bottom - 1).max(item_rc.top),
                    }
                };
                SetTextColor(mem, tc.accent);
                DrawTextW(mem, wg.as_ptr(), -1, &mut grc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
        }
    }

    let bot = RECT {
        left: rc.left,
        top: (rc.bottom - 1).max(rc.top),
        right: rc.right,
        bottom: rc.bottom,
    };
    SetDCBrushColor(mem, tc.header_border);
    FillRect(mem, &bot, GetStockObject(DC_BRUSH) as HBRUSH);

    BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old_font);
    SelectObject(mem, old_bmp);
    DeleteObject(bmp);
    DeleteDC(mem);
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
            header_font: std::ptr::null_mut(),
            row_img_list: 0,
            dpi,
            colors: table_colors(),
            scratch: Vec::with_capacity(256),
            sort_col: None,
            sort_dir: SortDir::Asc,
            auto_w: Vec::new(),
            row_order: Vec::new(),
            hover_col: None,
            hdr_tracking: false,
            tab_rects: Vec::new(),
            hover_tab: None,
            tracking_mouse: false,
            sheet_scroll_x: 0,
            sheet_total_w: 0,
            btn_left_rc: std::mem::zeroed(),
            btn_right_rc: std::mem::zeroed(),
            hover_scroll_btn: 0,
            filter_open: false,
            filter_edit: std::ptr::null_mut(),
            filter_text: String::new(),
            filter_brush: std::ptr::null_mut(),
            filter_close_rc: std::mem::zeroed(),
            hover_filter_close: false,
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

/// The sheet, the sort and the changed column widths (at 96 DPI) of a table, for
/// the session: "sheet;sort;column=width,...". Sort is 3 for the third column up,
/// -3 down, 0 none. Empty: nothing changed, or no table.
pub fn saved_view(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TableState;
        let Some(st) = ptr.as_ref() else { return String::new() };
        let widths: Vec<(usize, i32)> = st.auto_w.iter().enumerate()
            .map(|(c, &auto)| (c, SendMessageW(st.lv, LVM_GETCOLUMNWIDTH, c, 0) as i32, auto))
            .filter(|&(_, w, auto)| w != auto)
            .map(|(c, w, _)| (c, muldiv(w, 96, st.dpi as i32)))
            .collect();
        let sort = st.sort_col.map_or(0, |c| if st.sort_dir == SortDir::Asc { c as i32 + 1 } else { -(c as i32 + 1) });
        view_to_str(st.model.active_sheet, sort, &widths)
    }
}

fn view_to_str(sheet: usize, sort: i32, widths: &[(usize, i32)]) -> String {
    if sheet == 0 && sort == 0 && widths.is_empty() {
        return String::new();
    }
    let w: Vec<String> = widths.iter().map(|(c, w)| format!("{c}={w}")).collect();
    format!("{sheet};{sort};{}", w.join(","))
}

/// The sheet, the sort and the (column, width) pairs that `view_to_str` wrote.
type SavedView = (usize, i32, Vec<(usize, i32)>);

fn view_from_str(s: &str) -> Option<SavedView> {
    let mut p = s.split(';');
    let (sheet, sort) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    let widths = p.next()?.split(',').filter_map(|x| x.split_once('=')).filter_map(|(c, w)| Some((c.parse().ok()?, w.parse().ok()?))).collect();
    Some((sheet, sort, widths))
}

/// Puts back what `saved_view` gave. The file can have fewer columns now.
pub fn restore_view(hwnd: HWND, view: &str) {
    if hwnd.is_null() {
        return;
    }
    let Some((sheet, sort, widths)) = view_from_str(view) else { return };
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TableState;
        let Some(st) = ptr.as_mut() else { return };
        if sheet >= st.model.sheets.len() {
            return;
        }
        if sheet != st.model.active_sheet {
            st.model.active_sheet = sheet;
            st.populate_sheet();
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
        for (c, w) in widths {
            if c < st.auto_w.len() {
                SendMessageW(st.lv, LVM_SETCOLUMNWIDTH, c, muldiv(w, st.dpi as i32, 96).max(8) as isize);
            }
        }
        if sort != 0 {
            let col = sort.unsigned_abs() as usize - 1;
            for _ in 0..if sort > 0 { 1 } else { 2 } {
                st.toggle_sort(col);
            }
        }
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
            st.make_fonts();
            st.apply_row_height();
            st.layout(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 1);
        }
    }
}

/// What the status bar shows for a table tab: the inputs of `status_segments`.
#[derive(Clone, Debug, Default)]
pub struct TableStatus<'a> {
    /// "CSV (,)", "TSV", "XLSX", "ZIP": the first word is the format.
    pub kind: &'a str,
    /// Rows shown (after the quick filter) and columns.
    pub rows: usize,
    pub cols: usize,
    /// The selected row, 1-based among the rows shown.
    pub selected: Option<usize>,
    /// (active sheet 1-based, sheet count) of a workbook.
    pub sheet: Option<(usize, usize)>,
    /// The archive summary of a ZIP ("42 files").
    pub summary: Option<&'a str>,
    pub file_size: Option<u64>,
}

/// The six status segments of a table tab (pure).
pub fn status_segments(t: &crate::i18n::Strings, s: &TableStatus) -> crate::status::Segments {
    let pos = match s.selected {
        Some(r) => t.status_row_of.replace("{r}", &format_count(r)).replace("{n}", &format_count(s.rows)),
        None => t.status_rows_cols.replace("{r}", &format_count(s.rows)).replace("{c}", &s.cols.to_string()),
    };
    let chars = match (s.sheet, s.summary) {
        (Some((i, n)), _) => t.status_sheet_of.replace("{i}", &i.to_string()).replace("{n}", &n.to_string()),
        (None, Some(sum)) => sum.to_string(),
        (None, None) => t.status_cols.replace("{c}", &s.cols.to_string()),
    };
    crate::status::Segments {
        pos,
        chars,
        message: None,
        zoom: String::new(),
        eol: s.file_size.map(crate::status::format_bytes).unwrap_or_default(),
        encoding: s.kind.split_whitespace().next().unwrap_or("").to_string(),
        pos_click: false,
        zoom_click: false,
    }
}

/// (rows, columns, format) of the sheet shown, for File > Properties.
pub fn dims(hwnd: HWND) -> Option<(usize, usize, String)> {
    if hwnd.is_null() {
        return None;
    }
    unsafe {
        let st = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TableState).as_ref()?;
        let sheet = st.model.current();
        Some((sheet.map_or(0, |s| s.row_count()), sheet.map_or(0, |s| s.headers.len()), st.model.kind_label.clone()))
    }
}

/// The status bar segments of the table view `hwnd`; `file_size` is the size of the tab's file.
pub fn segments(hwnd: HWND, file_size: Option<u64>) -> crate::status::Segments {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TableState;
        let Some(st) = ptr.as_ref() else { return Default::default() };
        let m = &st.model;
        let sheet = m.current();
        let rows = SendMessageW(st.lv, LVM_GETITEMCOUNT, 0, 0).max(0) as usize;
        let sel = SendMessageW(st.lv, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
        let s = TableStatus {
            kind: &m.kind_label,
            rows,
            cols: sheet.map_or(0, |s| s.headers.len()),
            // then, not then_some: -1 (no selection) must not reach the addition.
            selected: (sel >= 0).then(|| sel as usize + 1),
            sheet: m.show_sheet_bar.then(|| (m.active_sheet + 1, m.sheets.len())),
            summary: m.footer_summary.as_deref(),
            file_size,
        };
        status_segments(crate::i18n::tr(), &s)
    }
}

pub fn has_selection(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TableState;
        let Some(st) = ptr.as_ref() else { return false };
        SendMessageW(st.lv, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize) >= 0
    }
}

/// Copies the currently selected table row as tab-separated text to the clipboard.
pub fn copy_selected_row(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TableState;
        let Some(st) = ptr.as_ref() else { return false };
        let sel = SendMessageW(st.lv, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
        if sel < 0 {
            return false;
        }
        let Some(sheet) = st.model.sheets.get(st.model.active_sheet) else {
            return false;
        };
        let row = st.data_row(sel as usize);
        let cols = sheet.headers.len().max(sheet.row_len(row));
        let mut line = String::new();
        for c in 0..cols {
            if c > 0 {
                line.push('\t');
            }
            if let Some(val) = sheet.cell(row, c) {
                for ch in val.chars() {
                    line.push(if ch == '\r' || ch == '\n' || ch == '\t' { ' ' } else { ch });
                }
            }
        }
        let w = wide(&line);
        let bytes = w.len() * 2;
        if OpenClipboard(hwnd) == 0 {
            return false;
        }
        EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if !hmem.is_null() {
            let dst = GlobalLock(hmem);
            if !dst.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, dst as *mut u8, bytes);
                GlobalUnlock(hmem);
                SetClipboardData(CF_UNICODETEXT as u32, hmem);
            }
        }
        CloseClipboard();
        true
    }
}

unsafe extern "system" fn header_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid: usize,
    ref_data: usize,
) -> LRESULT {
    let parent = ref_data as HWND;
    let ptr = if !parent.is_null() {
        GetWindowLongPtrW(parent, GWLP_USERDATA) as *mut TableState
    } else {
        std::ptr::null_mut()
    };

    match msg {
        HDM_LAYOUT => {
            let layout = lparam as *mut HDLAYOUT;
            if !layout.is_null() {
                let orig_top = if !(*layout).prc.is_null() { (*(*layout).prc).top } else { 0 };
                let res = DefSubclassProc(hwnd, msg, wparam, lparam);
                if let Some(st) = ptr.as_ref() {
                    let h = st.s(HEADER_H).max(22);
                    if !(*layout).pwpos.is_null() {
                        (*(*layout).pwpos).cy = h;
                    }
                    if !(*layout).prc.is_null() {
                        (*(*layout).prc).top = orig_top + h;
                    }
                }
                return res;
            }
        }
        WM_MOUSEMOVE => {
            if let Some(st) = ptr.as_mut() {
                if !st.hdr_tracking {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut tme);
                    st.hdr_tracking = true;
                }
                let mut hti: HDHITTESTINFO = std::mem::zeroed();
                hti.pt = POINT {
                    x: (lparam & 0xFFFF) as i16 as i32,
                    y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
                };
                let idx = SendMessageW(hwnd, HDM_HITTEST, 0, &mut hti as *mut HDHITTESTINFO as isize) as i32;
                let next = if idx >= 0 && (hti.flags & (HHT_ONHEADER | HHT_ONDIVIDER)) != 0 {
                    Some(idx)
                } else {
                    None
                };
                if next != st.hover_col {
                    st.hover_col = next;
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
        }
        WM_MOUSELEAVE => {
            if let Some(st) = ptr.as_mut() {
                st.hdr_tracking = false;
                if st.hover_col.is_some() {
                    st.hover_col = None;
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
        }
        // The end of a column drag: the app keeps the widths with the tab.
        WM_LBUTTONUP if !parent.is_null() => {
            PostMessageW(GetParent(parent), WM_TABLE_STATUS, parent as usize, 0);
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(st) = ptr.as_ref() {
                paint_header_dc(hwnd, hdc, st);
            }
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_PRINTCLIENT => {
            if let Some(st) = ptr.as_ref() {
                paint_header_dc(hwnd, wparam as HDC, st);
            }
            return 0;
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(header_subclass), uid);
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

#[inline]
pub fn open_filter(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TableState;
        let Some(st) = ptr.as_mut() else { return };
        if st.filter_edit.is_null() {
            let cls = wide("EDIT");
            let edit = CreateWindowExW(
                0,
                cls.as_ptr(),
                std::ptr::null(),
                WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                0,
                0,
                100,
                22,
                hwnd,
                FILTER_EDIT_ID as HMENU,
                dialogs::hinstance(),
                std::ptr::null(),
            );
            if !edit.is_null() {
                SendMessageW(edit, WM_SETFONT, st.font as usize, 0);
                theme::apply_control(edit, "DarkMode_CFD");
                let cue = wide(crate::i18n::tr().table_filter_cue);
                SendMessageW(edit, EM_SETCUEBANNER, 1, cue.as_ptr() as isize);
                SetWindowSubclass(edit, Some(filter_edit_proc), 1, hwnd as usize);
                st.filter_edit = edit;
            }
        }
        st.filter_open = true;
        st.layout(hwnd);
        if !st.filter_edit.is_null() {
            SetFocus(st.filter_edit);
            SendMessageW(st.filter_edit, EM_SETSEL, 0, -1);
        }
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

fn close_filter(hwnd: HWND, st: &mut TableState) {
    if !st.filter_open {
        return;
    }
    st.filter_open = false;
    let had_query = !st.filter_text.trim().is_empty();
    st.filter_text.clear();
    unsafe {
        if !st.filter_edit.is_null() {
            let empty = [0u16];
            SetWindowTextW(st.filter_edit, empty.as_ptr());
        }
        st.layout(hwnd);
        if had_query {
            st.rebuild_view_rows(hwnd);
        } else {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
        if !st.lv.is_null() {
            SetFocus(st.lv);
        }
    }
}

unsafe extern "system" fn filter_edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uid: usize,
    ref_data: usize,
) -> LRESULT {
    let parent = ref_data as HWND;
    if msg == WM_KEYDOWN {
        let vk = wparam as u16;
        if vk == VK_ESCAPE {
            let ptr = GetWindowLongPtrW(parent, GWLP_USERDATA) as *mut TableState;
            if let Some(st) = ptr.as_mut() {
                close_filter(parent, st);
            }
            return 0;
        }
        if vk == VK_RETURN {
            let ptr = GetWindowLongPtrW(parent, GWLP_USERDATA) as *const TableState;
            if let Some(st) = ptr.as_ref() {
                if !st.lv.is_null() {
                    SetFocus(st.lv);
                }
            }
            return 0;
        }
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

fn pt_in_rect(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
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
            let ex = LVS_EX_DOUBLEBUFFER | LVS_EX_FULLROWSELECT | LVS_EX_HEADERDRAGDROP;
            SendMessageW(lv, LVM_SETEXTENDEDLISTVIEWSTYLE, ex as usize, ex as isize);
            st.lv = lv;
            let hdr = SendMessageW(lv, LVM_GETHEADER, 0, 0) as HWND;
            if !hdr.is_null() {
                SetWindowSubclass(hdr, Some(header_subclass), 1, hwnd as usize);
            }
            st.make_fonts();
            st.apply_row_height();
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
            st.paint_filter_bar(hdc, &rc);
            st.paint_sheet_bar(hdc, &rc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEMOVE => {
            let mx = (lparam & 0xFFFF) as i16 as i32;
            let my = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            if st.filter_open {
                let hc = pt_in_rect(st.filter_close_rc, mx, my);
                if hc != st.hover_filter_close {
                    st.hover_filter_close = hc;
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                if !st.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut tme);
                    st.tracking_mouse = true;
                }
            }
            if st.model.show_sheet_bar {
                if !st.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut tme);
                    st.tracking_mouse = true;
                }
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let btn_hit = if pt_in_rect(st.btn_left_rc, x, y) {
                    -1
                } else if pt_in_rect(st.btn_right_rc, x, y) {
                    1
                } else {
                    0
                };
                let hit = if btn_hit == 0 {
                    st.tab_rects.iter().position(|&r| pt_in_rect(r, x, y))
                } else {
                    None
                };
                if hit != st.hover_tab || btn_hit != st.hover_scroll_btn {
                    st.hover_tab = hit;
                    st.hover_scroll_btn = btn_hit;
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            st.tracking_mouse = false;
            if st.hover_tab.is_some() || st.hover_scroll_btn != 0 || st.hover_filter_close {
                st.hover_tab = None;
                st.hover_scroll_btn = 0;
                st.hover_filter_close = false;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            let code = ((wparam >> 16) & 0xFFFF) as u32;
            if id == FILTER_EDIT_ID && code == EN_CHANGE && !st.filter_edit.is_null() {
                let len = GetWindowTextLengthW(st.filter_edit).max(0) as usize;
                let mut buf = vec![0u16; len + 1];
                let got = GetWindowTextW(st.filter_edit, buf.as_mut_ptr(), (len + 1) as i32).max(0) as usize;
                st.filter_text = String::from_utf16_lossy(&buf[..got]);
                st.rebuild_view_rows(hwnd);
                return 0;
            }
            0
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            let p = theme::palette();
            SetTextColor(hdc, p.text);
            SetBkColor(hdc, p.surface);
            if st.filter_brush.is_null() {
                st.filter_brush = CreateSolidBrush(p.surface);
            }
            st.filter_brush as isize
        }
        WM_LBUTTONDOWN => {
            let cx = (lparam & 0xFFFF) as i16 as i32;
            let cy = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            if st.filter_open && pt_in_rect(st.filter_close_rc, cx, cy) {
                close_filter(hwnd, st);
                return 0;
            }
            if st.model.show_sheet_bar {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let step = st.s(120);
                if pt_in_rect(st.btn_left_rc, x, y) {
                    st.sheet_scroll_x = (st.sheet_scroll_x - step).max(0);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                    return 0;
                }
                if pt_in_rect(st.btn_right_rc, x, y) {
                    st.sheet_scroll_x += step;
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                    return 0;
                }
                if let Some(idx) = st.tab_rects.iter().position(|&r| pt_in_rect(r, x, y)) {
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
                if hdr.code == LVN_ITEMCHANGED {
                    // The status bar shows the selected row.
                    let nmlv = &*(lparam as *const NMLISTVIEW);
                    if (nmlv.uChanged & LVIF_STATE) != 0 && ((nmlv.uNewState ^ nmlv.uOldState) & LVIS_SELECTED) != 0 {
                        PostMessageW(GetParent(hwnd), WM_TABLE_STATUS, hwnd as usize, 0);
                    }
                    return 0;
                }
                if hdr.code == LVN_COLUMNCLICK {
                    let nmlv = &*(lparam as *const NMLISTVIEW);
                    if nmlv.iSubItem >= 0 {
                        st.toggle_sort(nmlv.iSubItem as usize);
                    }
                    return 0;
                }
                if hdr.code == LVN_GETDISPINFOW {
                    let di = &mut *(lparam as *mut NMLVDISPINFOW);
                    if (di.item.mask & LVIF_TEXT) != 0 {
                        let row = st.data_row(di.item.iItem as usize);
                        let col = di.item.iSubItem as usize;
                        st.scratch.clear();
                        if let Some(text) = st
                            .model
                            .sheets
                            .get(st.model.active_sheet)
                            .and_then(|s| s.cell(row, col))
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
                    let stage = cd.nmcd.dwDrawStage;
                    if stage == CDDS_PREPAINT {
                        return (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as isize;
                    }
                    if stage == CDDS_ITEMPREPAINT {
                        return (CDRF_NOTIFYSUBITEMDRAW | CDRF_NOTIFYPOSTPAINT) as isize;
                    }
                    if stage == (CDDS_SUBITEM | CDDS_ITEMPREPAINT) {
                        let display_row = cd.nmcd.dwItemSpec;
                        let data_row = st.data_row(display_row);
                        let col = cd.iSubItem as usize;
                        let mut cell_rc: RECT = std::mem::zeroed();
                        cell_rc.top = cd.iSubItem;
                        cell_rc.left = if col == 0 { LVIR_LABEL as i32 } else { LVIR_BOUNDS as i32 };
                        if SendMessageW(st.lv, LVM_GETSUBITEMRECT, display_row, &mut cell_rc as *mut RECT as isize) == 0 {
                            return CDRF_DODEFAULT as isize;
                        }
                        if col == 0 {
                            let mut row_rc: RECT = std::mem::zeroed();
                            row_rc.left = LVIR_BOUNDS as i32;
                            if SendMessageW(st.lv, LVM_GETITEMRECT, display_row, &mut row_rc as *mut RECT as isize) != 0 {
                                cell_rc.left = row_rc.left;
                            }
                        }

                        let tc = st.colors;
                        let selected = (SendMessageW(st.lv, LVM_GETITEMSTATE, display_row, LVIS_SELECTED as isize) as u32 & LVIS_SELECTED) != 0;
                        let bg = if selected {
                            tc.selected_row
                        } else if display_row % 2 == 1 {
                            tc.odd_row
                        } else {
                            tc.canvas
                        };
                        let fg = if selected { tc.selected_text } else { tc.text };

                        let hdc = cd.nmcd.hdc;
                        SetDCBrushColor(hdc, bg);
                        FillRect(hdc, &cell_rc, GetStockObject(DC_BRUSH) as HBRUSH);

                        if !selected {
                            let div = RECT {
                                left: cell_rc.left,
                                top: (cell_rc.bottom - 1).max(cell_rc.top),
                                right: cell_rc.right,
                                bottom: cell_rc.bottom,
                            };
                            SetDCBrushColor(hdc, tc.row_divider);
                            FillRect(hdc, &div, GetStockObject(DC_BRUSH) as HBRUSH);
                        }

                        if let Some(sheet) = st.model.sheets.get(st.model.active_sheet) {
                            if let Some(text) = sheet.cell(data_row, col) {
                                if !text.is_empty() {
                                    st.scratch.clear();
                                    for ch in text.chars().take(512) {
                                        let c = if ch == '\r' || ch == '\n' { ' ' } else { ch };
                                        let mut buf = [0u16; 2];
                                        st.scratch.extend_from_slice(c.encode_utf16(&mut buf));
                                    }
                                    st.scratch.push(0);

                                    let pad_x = st.s(CELL_PAD_X);
                                    let mut tr = RECT {
                                        left: cell_rc.left + pad_x,
                                        top: cell_rc.top,
                                        right: (cell_rc.right - pad_x).max(cell_rc.left + pad_x),
                                        bottom: (cell_rc.bottom - 1).max(cell_rc.top),
                                    };
                                    let right = sheet.right_align.get(col).copied().unwrap_or(false);
                                    let align = if right { DT_RIGHT } else { DT_LEFT };
                                    let old_font = SelectObject(hdc, st.font);
                                    SetBkMode(hdc, TRANSPARENT as i32);
                                    SetTextColor(hdc, fg);
                                    DrawTextW(
                                        hdc,
                                        st.scratch.as_ptr(),
                                        -1,
                                        &mut tr,
                                        align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                                    );
                                    SelectObject(hdc, old_font);
                                }
                            }
                        }
                        return CDRF_SKIPDEFAULT as isize;
                    }
                    if stage == CDDS_ITEMPOSTPAINT {
                        let row = cd.nmcd.dwItemSpec;
                        let mut row_rc: RECT = std::mem::zeroed();
                        row_rc.left = LVIR_BOUNDS as i32;
                        let mut lv_rc: RECT = std::mem::zeroed();
                        GetClientRect(st.lv, &mut lv_rc);
                        if SendMessageW(st.lv, LVM_GETITEMRECT, row, &mut row_rc as *mut RECT as isize) != 0
                            && row_rc.right < lv_rc.right
                        {
                            let tc = st.colors;
                            let selected = (SendMessageW(st.lv, LVM_GETITEMSTATE, row, LVIS_SELECTED as isize) as u32 & LVIS_SELECTED) != 0;
                            let bg = if selected {
                                tc.selected_row
                            } else if row % 2 == 1 {
                                tc.odd_row
                            } else {
                                tc.canvas
                            };
                            let hdc = cd.nmcd.hdc;
                            let trail = RECT {
                                left: row_rc.right,
                                top: row_rc.top,
                                right: lv_rc.right,
                                bottom: row_rc.bottom,
                            };
                            SetDCBrushColor(hdc, bg);
                            FillRect(hdc, &trail, GetStockObject(DC_BRUSH) as HBRUSH);
                            if !selected {
                                let div = RECT {
                                    left: trail.left,
                                    top: (trail.bottom - 1).max(trail.top),
                                    right: trail.right,
                                    bottom: trail.bottom,
                                };
                                SetDCBrushColor(hdc, tc.row_divider);
                                FillRect(hdc, &div, GetStockObject(DC_BRUSH) as HBRUSH);
                            }
                        }
                        return CDRF_DODEFAULT as isize;
                    }
                    if stage == CDDS_POSTPAINT {
                        let mut lv_rc: RECT = std::mem::zeroed();
                        GetClientRect(st.lv, &mut lv_rc);
                        let count = SendMessageW(st.lv, LVM_GETITEMCOUNT, 0, 0) as usize;
                        let empty_top = if count > 0 {
                            let mut last_rc: RECT = std::mem::zeroed();
                            last_rc.left = LVIR_BOUNDS as i32;
                            if SendMessageW(st.lv, LVM_GETITEMRECT, count - 1, &mut last_rc as *mut RECT as isize) != 0 {
                                last_rc.bottom
                            } else {
                                lv_rc.bottom
                            }
                        } else {
                            st.s(HEADER_H)
                        };
                        if empty_top < lv_rc.bottom {
                            let tc = st.colors;
                            let empty_rc = RECT {
                                left: 0,
                                top: empty_top.max(st.s(HEADER_H)),
                                right: lv_rc.right,
                                bottom: lv_rc.bottom,
                            };
                            SetDCBrushColor(cd.nmcd.hdc, tc.canvas);
                            FillRect(cd.nmcd.hdc, &empty_rc, GetStockObject(DC_BRUSH) as HBRUSH);
                            if count == 0 {
                                let old_f = SelectObject(cd.nmcd.hdc, st.font);
                                SetBkMode(cd.nmcd.hdc, TRANSPARENT as i32);
                                SetTextColor(cd.nmcd.hdc, tc.muted_text);
                                let mut msg_rc = empty_rc;
                                let msg = wide(crate::i18n::tr().table_no_rows);
                                DrawTextW(
                                    cd.nmcd.hdc,
                                    msg.as_ptr(),
                                    -1,
                                    &mut msg_rc,
                                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                                );
                                SelectObject(cd.nmcd.hdc, old_f);
                            }
                        }
                        return CDRF_DODEFAULT as isize;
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
            if !st.header_font.is_null() {
                DeleteObject(st.header_font);
                st.header_font = std::ptr::null_mut();
            }
            if !st.filter_brush.is_null() {
                DeleteObject(st.filter_brush);
                st.filter_brush = std::ptr::null_mut();
            }
            if st.row_img_list != 0 {
                ImageList_Destroy(st.row_img_list);
                st.row_img_list = 0;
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
    fn csv_rfc4180_quotes_multiline_bom_and_numeric_alignment() {
        let input = "\u{FEFF}Name,Amount,Share\r\n\"Smith, Alice\",\"$1,250.50\",12.5%\r\n\"Bob \"\"B\"\"\nLine2\",420,87.5%\n";
        let model = parse_csv_tsv(input, "report.csv");
        assert_eq!(model.kind_label, "CSV (,)");
        let s = &model.sheets[0];
        assert_eq!(s.headers, vec!["Name", "Amount", "Share"]);
        assert_eq!(s.row_count(), 2);
        assert_eq!(s.cell(0, 0), Some("Smith, Alice"));
        assert_eq!(s.cell(0, 1), Some("$1,250.50"));
        assert_eq!(s.cell(0, 2), Some("12.5%"));
        assert_eq!(s.cell(1, 0), Some("Bob \"B\"\nLine2"));
        assert_eq!(s.cell(1, 1), Some("420"));
        assert_eq!(s.cell(1, 2), Some("87.5%"));
        assert_eq!(s.right_align, vec![false, true, true]);
    }

    #[test]
    fn csv_empty_and_ragged_rows() {
        let empty = parse_csv_tsv("", "empty.csv");
        assert_eq!(empty.sheets[0].row_count(), 0);

        let ragged = parse_csv_tsv("A,B,C\n1\n2,3,4,5\n", "ragged.csv");
        let s = &ragged.sheets[0];
        assert_eq!(s.headers, vec!["A", "B", "C", "Col 4"]);
        assert_eq!(s.row_count(), 2);
        assert_eq!(s.cell(0, 0), Some("1"));
        assert_eq!(s.cell(0, 1), None);
        assert_eq!(s.cell(1, 3), Some("5"));
    }

    #[test]
    fn sort_order_numeric_and_text() {
        let model = parse_csv_tsv("Name,Score\nCharlie,9\nalpha,100\nBravo,25\n", "scores.csv");
        let s = &model.sheets[0];
        assert_eq!(build_sorted_order(s, 0, SortDir::Asc), vec![1, 2, 0]);
        assert_eq!(build_sorted_order(s, 0, SortDir::Desc), vec![0, 2, 1]);
        assert_eq!(build_sorted_order(s, 1, SortDir::Asc), vec![0, 2, 1]);
        assert_eq!(build_sorted_order(s, 1, SortDir::Desc), vec![1, 2, 0]);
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
        assert_eq!(model.sheets[0].row_count(), 2);
        assert_eq!(model.sheets[0].cell(0, 0), Some("hello.txt"));
        assert_eq!(model.sheets[0].cell(1, 0), Some("dir/notes.md"));
        assert!(model.status_string().contains("2 entries"));
        assert_eq!(model.sheets[0].headers, vec!["Name", "Size", "Packed", "Ratio", "Modified"]);
    }

    #[test]
    fn excel_serial_date_formatting() {
        assert_eq!(format_excel_serial(45292.0), "2024-01-01");
    }

    #[test]
    fn calamine_extracts_multi_sheet_xlsx_lazily() {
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
        let mut model = load_spreadsheet(tmp.to_str().unwrap()).unwrap();
        assert_eq!(model.kind_label, "XLSX");
        assert!(model.show_sheet_bar);
        assert_eq!(model.sheets.len(), 2);
        assert!(model.sheets[0].loaded);
        assert!(!model.sheets[1].loaded);
        assert_eq!(model.sheets[0].name, "Summary");
        assert_eq!(model.sheets[0].headers, vec!["Item", "Qty"]);
        assert_eq!(model.sheets[0].cell(0, 0), Some("Apples"));
        assert_eq!(model.sheets[0].cell(0, 1), Some("42"));
        assert_eq!(model.sheets[0].right_align, vec![false, true]);

        model.ensure_sheet_loaded(1);
        let _ = std::fs::remove_file(&tmp);
        assert!(model.sheets[1].loaded);
        assert_eq!(model.sheets[1].name, "Detail");
        assert_eq!(model.sheets[1].cell(0, 0), Some("North"));
        assert_eq!(model.sheets[1].cell(0, 1), Some("1250"));
    }

    #[test]
    fn the_saved_view_of_a_table_roundtrips() {
        assert_eq!(view_to_str(0, 0, &[]), "");
        assert_eq!(view_from_str(""), None);
        let widths = vec![(0, 90), (12, 300)];
        assert_eq!(view_from_str(&view_to_str(1, -3, &widths)), Some((1, -3, widths)));
        assert_eq!(view_from_str("0;2;"), Some((0, 2, Vec::new())));
    }

    #[test]
    fn filter_and_sort_combined() {
        let csv = "Name,Amount,City
Charlie,300,Manila
Alice,100,Cebu
Bob,200,Manila
David,50,Davao
";
        let model = parse_csv_tsv(csv, "test.csv");
        let sheet = &model.sheets[0];

        let f = build_filtered_order(sheet, "manila", None);
        assert_eq!(f, vec![0, 2]);

        let fs = build_filtered_order(sheet, "MANILA", Some((1, SortDir::Asc)));
        assert_eq!(fs, vec![2, 0]);

        let none = build_filtered_order(sheet, "tokyo", None);
        assert!(none.is_empty());

        let id = build_filtered_order(sheet, "   ", None);
        assert!(id.is_empty());

        // "Bob" + "200" + "Manila" stand next to each other in the arena.
        assert!(build_filtered_order(sheet, "ob20", None).is_empty());
    }

    #[test]
    fn sort_reads_a_decimal_comma() {
        let order = |csv: &str| build_sorted_order(&parse_csv_tsv(csv, "t.csv").sheets[0], 0, SortDir::Asc);
        assert_eq!(order("v;n\n12,5;a\n2,25;b\n1.234,56;c\n1,500;d\n"), vec![3, 1, 0, 2]);
        assert_eq!(order("v;n\n12.000.000,00;a\n9.500.000,00;b\n1.234.567,89;c\n2.000.000;d\n"), vec![2, 3, 1, 0]);
        assert_eq!(order("v;n\n$100;a\n-$5.00;b\n$-7;c\n"), vec![2, 1, 0]);
        assert_eq!(order("v;n\n100,00 €;a\n12,50 €;b\n9,50 €;c\n"), vec![2, 1, 0]);
        assert_eq!(order("v;n\n100:00:00;a\n36:00:00;b\n-01:00:00;c\n"), vec![2, 1, 0]);
        assert_eq!(order("v;n\n12,500;a\n2;b\n1,250.5;c\n"), vec![1, 2, 0]);
    }

    #[test]
    fn excel_time_duration_and_1904_dates() {
        use calamine::{ExcelDateTime, ExcelDateTimeType::{DateTime, TimeDelta}};
        let show = |v, kind, is_1904| {
            let mut s = String::new();
            write_excel_datetime(&mut s, &ExcelDateTime::new(v, kind, is_1904));
            s
        };
        assert_eq!(show(0.4375, DateTime, false), "10:30:00");
        assert_eq!(show(1.5, TimeDelta, false), "36:00:00");
        assert_eq!(show(-0.5, TimeDelta, false), "-12:00:00");
        assert_eq!(show(45292.0, DateTime, false), "2024-01-01");
        assert_eq!(show(43830.0, DateTime, true), "2024-01-01");
        assert_eq!(show(43830.5, DateTime, true), "2024-01-01 12:00:00");
        assert_eq!(show(1.0, DateTime, true), "1904-01-02");
    }

    #[test]
    fn a_cell_shows_what_excel_shows() {
        use calamine::Data;
        let show = |d: Data| {
            let mut s = String::new();
            push_calamine_cell(&mut s, &d);
            s
        };
        assert_eq!(show(Data::Float(0.1 + 0.2)), "0.3");
        assert_eq!(show(Data::Float(-1234.5)), "-1234.5");
        assert_eq!(show(Data::Float(1.0 / 3.0)), "0.333333333333333");
        assert_eq!(show(Data::Error(calamine::CellErrorType::Div0)), "#DIV/0!");
        assert_eq!(show(Data::DurationIso("PT36H00M00S".into())), "36:00:00");
        assert_eq!(show(Data::DurationIso("-PT1H30M".into())), "-01:30:00");
        assert_eq!(show(Data::DateTimeIso("2024-01-02T03:04:05".into())), "2024-01-02 03:04:05");
    }

    #[test]
    fn zip_sizes_sort_by_size() {
        let mut sheet = SheetData::empty("Archive".into(), vec!["Size".into()]);
        for size in [1_258_291u64, 900, 10_240] {
            sheet.arena.push_str(&gate::format_size(size));
            sheet.finish_cell();
            sheet.finish_row();
        }
        sheet.right_align = vec![true];
        assert_eq!(build_sorted_order(&sheet, 0, SortDir::Asc), vec![1, 2, 0]);
    }

    #[test]
    fn column_letters_start_at_the_first_used_column() {
        let mut range = calamine::Range::new((4, 2), (5, 3));
        for (r, c) in [(4, 2), (4, 3), (5, 2), (5, 3)] {
            range.set_value((r, c), calamine::Data::Int(1));
        }
        assert_eq!(sheet_from_range("S".into(), &range).headers, ["C", "D"]);
    }

    #[test]
    fn an_unreadable_sheet_shows_the_reason() {
        let mut model = TableModel {
            kind_label: "XLSX".into(),
            sheets: vec![SheetData::unloaded("Data".into())],
            active_sheet: 0,
            show_sheet_bar: true,
            footer_summary: None,
            workbook_path: Some("no such file.xlsx".into()),
        };
        model.ensure_sheet_loaded(0);
        assert!(model.sheets[0].cell(0, 0).is_some_and(|c| !c.is_empty()));
    }

    #[test]
    fn sheet_prealloc_capacities_never_overflow_or_exceed_ceilings() {
        for &(rows, w) in &[(usize::MAX, usize::MAX), (usize::MAX / 2, usize::MAX / 2), (1 << 40, 1 << 40), (16_777_216, 16_384)] {
            let (arena, cells, row_starts) = sheet_prealloc_capacities(rows, w);
            assert!(arena <= MAX_SHEET_PREALLOC_BYTES);
            assert!(cells <= MAX_SHEET_PREALLOC_CELLS);
            assert!(row_starts <= MAX_SHEET_PREALLOC_CELLS);
        }
        let (arena, cells, row_starts) = sheet_prealloc_capacities(100, 5);
        assert_eq!(arena, 100 * 5 * 8);
        assert_eq!(cells, 500);
        assert_eq!(row_starts, 101);
        assert_eq!(sheet_prealloc_capacities(0, 0), (0, 0, 1));
    }

    #[test]
    fn excel_serial_date_midnight_rounding_carries_day_and_handles_non_finite() {
        // 45292.0 is 2024-01-01; 45292.999999 is 2024-01-01 23:59:59.9136 -> rounds to 2024-01-02 00:00:00.
        assert_eq!(format_excel_serial(45292.999999), "2024-01-02 00:00:00");
        // Non-finite serials must not produce a bogus 1899-12-30 date.
        assert_eq!(format_excel_serial(f64::NAN), "");
        assert_eq!(format_excel_serial(f64::INFINITY), "");
        // Extreme finite serials must not overflow i64 calendar arithmetic.
        assert_eq!(format_excel_serial(1e20), "");
        assert_eq!(format_excel_serial(-1e20), "");
        assert_eq!(format_excel_serial(f64::MAX), "");
        assert_eq!(format_excel_serial(f64::MIN), "");
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;

    #[test]
    fn table_status_shows_rows_cell_sheet_file_and_format() {
        let en = crate::i18n::strings_for(crate::i18n::Lang::En);
        let base = TableStatus { kind: "CSV (,)", rows: 1250, cols: 8, file_size: Some(2048), ..Default::default() };
        let s = status_segments(en, &base);
        assert_eq!((s.pos.as_str(), s.chars.as_str(), s.zoom.as_str(), s.eol.as_str(), s.encoding.as_str()), ("1,250 rows x 8 cols", "8 columns", "", "2.0 KB", "CSV"));
        assert_eq!(s.message, None, "a table keeps the app's message");
        assert!(!s.pos_click && !s.zoom_click);
        let s = status_segments(en, &TableStatus { selected: Some(1), ..base.clone() });
        assert_eq!(s.pos, "Row 1 of 1,250");
        let s = status_segments(en, &TableStatus { kind: "XLSX", sheet: Some((1, 3)), ..base.clone() });
        assert_eq!((s.chars.as_str(), s.encoding.as_str()), ("Sheet 1 of 3", "XLSX"));
        let s = status_segments(en, &TableStatus { kind: "ZIP", summary: Some("42 files"), ..base });
        assert_eq!((s.chars.as_str(), s.encoding.as_str()), ("42 files", "ZIP"));
    }
}
