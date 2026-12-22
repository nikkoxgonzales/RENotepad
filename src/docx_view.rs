//! Pure-Rust DOCX viewer: parses Word (.docx) OOXML archives directly via the
//! existing `zip` and `quick-xml` dependencies (avoiding duplicate crate versions)
//! and streams paragraphs, headings, bold/italic/underline runs, lists, headers,
//! footnotes, and tables into RE:Notepad's RichEdit preview control.

use crate::markdown::Colors;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use zip::ZipArchive;

#[derive(Debug, Clone, Default)]
pub struct Document {
    pub paragraphs: Vec<Paragraph>,
    pub tables: Vec<Table>,
    pub lists: Vec<ListItem>,
    pub headers: Vec<HeaderFooter>,
    pub footnotes: Vec<Note>,
}

#[derive(Debug, Clone, Default)]
pub struct Paragraph {
    pub runs: Vec<Run>,
    pub style: Option<String>,
    pub numbering_id: Option<i64>,
    pub numbering_level: Option<i64>,
}

impl Paragraph {
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for r in &self.runs {
            s.push_str(&r.text);
        }
        s
    }
}

#[derive(Debug, Clone, Default)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Table {
    pub rows: Vec<TableRow>,
    /// Body paragraphs that come before this table: its place in the document.
    pub paragraphs_before: usize,
}

#[derive(Debug, Clone, Default)]
pub struct TableRow {
    pub cells: Vec<TableCell>,
}

#[derive(Debug, Clone, Default)]
pub struct TableCell {
    pub paragraphs: Vec<Paragraph>,
    /// Grid columns the cell covers (w:gridSpan); 0 when the file names none, which is 1.
    pub span: usize,
}

#[derive(Debug, Clone)]
pub struct ListItem {
    pub list_type: ListType,
    pub number: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListType {
    Bullet,
    Numbered,
}

#[derive(Debug, Clone, Default)]
pub struct HeaderFooter {
    pub paragraphs: Vec<Paragraph>,
}

#[derive(Debug, Clone, Default)]
pub struct Note {
    pub paragraphs: Vec<Paragraph>,
}

pub fn is_docx(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("docx"))
}

pub fn load_docx(path: &str) -> Result<Document, String> {
    let file = File::open(path).map_err(|e| format!("{}{e}", crate::i18n::tr().docx_open_failed_prefix))?;
    parse_docx_reader(BufReader::new(file))
}

fn attr_val(e: &BytesStart<'_>, target: &str) -> Option<String> {
    for attr in e.attributes().flatten() {
        let key: &str = attr.key.as_ref();
        if key == target || key.ends_with(target) {
            return Some(attr.value.into_owned());
        }
    }
    None
}

fn flag_enabled(e: &BytesStart<'_>) -> bool {
    match attr_val(e, ":val").or_else(|| attr_val(e, "val")) {
        Some(v) => !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "none"),
        None => true,
    }
}

fn push_general_ref(out: &mut String, name: &str) {
    if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
        if let Ok(cp) = u32::from_str_radix(hex, 16) {
            if let Some(c) = char::from_u32(cp) {
                out.push(c);
                return;
            }
        }
    } else if let Some(dec) = name.strip_prefix('#') {
        if let Ok(cp) = dec.parse::<u32>() {
            if let Some(c) = char::from_u32(cp) {
                out.push(c);
                return;
            }
        }
    }
    match name {
        "amp" => out.push('&'),
        "lt" => out.push('<'),
        "gt" => out.push('>'),
        "quot" => out.push('"'),
        "apos" => out.push('\''),
        _ => {}
    }
}

/// Maximum decompressed size of one DOCX XML entry. A small compressed DOCX
/// can claim gigabytes here (zip bomb); reading it unbounded OOM-kills the UI
/// thread, so every entry is rejected past this size.
pub const MAX_ZIP_ENTRY_BYTES: u64 = 64 * 1024 * 1024;

fn read_zip_entry<R: Read + Seek>(archive: &mut ZipArchive<R>, name: &str) -> Result<String, String> {
    read_zip_entry_capped(archive, name, MAX_ZIP_ENTRY_BYTES)
}

fn read_zip_entry_capped<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
    cap: u64,
) -> Result<String, String> {
    let entry = archive.by_name(name).map_err(|e| {
        let t = crate::i18n::tr();
        format!("{}{name}{}{e}", t.docx_missing_prefix, t.docx_missing_suffix)
    })?;
    if entry.size() > cap {
        let t = crate::i18n::tr();
        return Err(format!(
            "{}{name}{}{}{}{}{}",
            t.docx_entry_prefix, t.docx_too_large_mid_size, entry.size(), t.docx_too_large_mid_after_size, cap, t.docx_too_large_suffix
        ));
    }
    // Read through take(cap + 1) so a ZIP header that lies about its size
    // still cannot make us allocate or decompress past the cap.
    let mut bytes = Vec::new();
    entry
        .take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| {
            let t = crate::i18n::tr();
            format!("{}{name}{}{e}", t.docx_read_failed_prefix, t.docx_read_failed_suffix)
        })?;
    if bytes.len() as u64 > cap {
        let t = crate::i18n::tr();
        return Err(format!("{}{name}{}{cap}{}", t.docx_entry_prefix, t.docx_too_large_mid_plain, t.docx_too_large_suffix));
    }
    String::from_utf8(bytes).map_err(|e| {
        let t = crate::i18n::tr();
        format!("{}{name}{}{e}", t.docx_entry_prefix, t.docx_invalid_utf8_mid)
    })
}

/// A paragraph being read, with its open run.
#[derive(Default)]
struct OpenParagraph {
    para: Paragraph,
    run: Option<Run>,
}

/// A table being read, with its open row and cell.
#[derive(Default)]
struct OpenTable {
    table: Table,
    row: TableRow,
    cell: Option<TableCell>,
}

/// The rows of a nested table as paragraphs, cells apart by a tab: RichEdit tables here
/// do not nest, so the outer cell shows the text.
fn flatten_table(table: Table) -> impl Iterator<Item = Paragraph> {
    table.rows.into_iter().map(|row| {
        let mut runs = Vec::new();
        for (ci, cell) in row.cells.into_iter().enumerate() {
            for (pi, p) in cell.paragraphs.into_iter().enumerate() {
                if ci > 0 || pi > 0 {
                    runs.push(Run { text: if pi > 0 { " " } else { "\t" }.into(), ..Default::default() });
                }
                runs.extend(p.runs);
            }
        }
        Paragraph { runs, ..Default::default() }
    })
}

/// Elements whose text or format does not show: the copy of a drawing for old programs, and the
/// deleted text, the old place and the old format of a tracked change.
const SKIPPED: [&str; 5] = ["mc:Fallback", "w:del", "w:moveFrom", "w:rPrChange", "w:pPrChange"];

/// (it is an endnote, its w:id): the two kinds count their ids apart.
type NoteKey = (bool, i64);

/// The number that each note shows, in the order of the marks in the text; 0 = no mark yet.
#[derive(Default)]
struct NoteNumbers {
    of: HashMap<NoteKey, usize>,
    last: usize,
}

fn parse_paragraphs_and_tables(xml: &str, notes: &mut NoteNumbers) -> Result<(Vec<Paragraph>, Vec<Table>), String> {
    let mut reader = Reader::from_str(xml);
    let mut paragraphs: Vec<Paragraph> = Vec::new();
    let mut tables: Vec<Table> = Vec::new();

    // Stacks: a text box holds paragraphs inside a run, and a cell can hold a table.
    let mut open_paras: Vec<OpenParagraph> = Vec::new();
    let mut open_tables: Vec<OpenTable> = Vec::new();
    let mut in_text = false;
    let mut in_num_pr = false;
    // Depth inside an element that does not show: SKIPPED.
    let mut skip = 0usize;

    loop {
        let event = reader
            .read_event()
            .map_err(|e| format!("{}{e}", crate::i18n::tr().docx_parse_xml_failed_prefix))?;
        match &event {
            Event::Eof => break,
            Event::Start(e) if SKIPPED.contains(&e.name().as_ref()) => skip += 1,
            Event::End(e) if SKIPPED.contains(&e.name().as_ref()) => skip = skip.saturating_sub(1),
            _ if skip > 0 => {}
            Event::Start(e) | Event::Empty(e) => {
                let opens = matches!(event, Event::Start(_));
                let val = || attr_val(e, ":val").or_else(|| attr_val(e, "val"));
                let number = || val().and_then(|v| v.parse::<i64>().ok());
                let name = e.name();
                match name.as_ref() {
                    "w:p" if opens => open_paras.push(OpenParagraph::default()),
                    "w:tbl" if opens => open_tables.push(OpenTable {
                        table: Table { paragraphs_before: paragraphs.len(), ..Default::default() },
                        ..Default::default()
                    }),
                    "w:t" if opens => in_text = true,
                    "w:tr" | "w:tc" | "w:gridSpan" => {
                        if let Some(t) = open_tables.last_mut() {
                            match name.as_ref() {
                                "w:tr" => t.row = TableRow::default(),
                                "w:tc" => t.cell = Some(TableCell::default()),
                                _ => {
                                    if let Some(c) = &mut t.cell {
                                        c.span = number().unwrap_or(1).clamp(1, MAX_TABLE_COLS as i64) as usize;
                                    }
                                }
                            }
                        }
                    }
                    tag => {
                        let Some(open) = open_paras.last_mut() else { continue };
                        let p = &mut open.para;
                        match tag {
                            "w:r" if opens => open.run = Some(Run::default()),
                            "w:pStyle" => p.style = val().or(p.style.take()),
                            "w:numPr" if opens => {
                                in_num_pr = true;
                                p.numbering_id = p.numbering_id.or(Some(1));
                                p.numbering_level = p.numbering_level.or(Some(0));
                            }
                            "w:ilvl" if in_num_pr => p.numbering_level = number().or(p.numbering_level),
                            "w:numId" if in_num_pr => p.numbering_id = number().or(p.numbering_id),
                            _ => {
                                let Some(r) = &mut open.run else { continue };
                                match tag {
                                    "w:b" => r.bold = flag_enabled(e),
                                    "w:i" => r.italic = flag_enabled(e),
                                    "w:u" => r.underline = flag_enabled(e),
                                    "w:br" | "w:cr" if !opens => r.text.push('\n'),
                                    "w:tab" if !opens => r.text.push('\t'),
                                    "w:noBreakHyphen" if !opens => r.text.push('\u{2011}'),
                                    "w:footnoteReference" | "w:endnoteReference" => {
                                        let id = attr_val(e, "id").and_then(|v| v.parse().ok()).unwrap_or(0);
                                        if let Some(n) = notes.of.get_mut(&(tag == "w:endnoteReference", id)) {
                                            if *n == 0 {
                                                notes.last += 1;
                                                *n = notes.last;
                                            }
                                            let _ = write!(r.text, "[{n}]");
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
            Event::Text(e) if in_text => {
                if let Some(r) = open_paras.last_mut().and_then(|p| p.run.as_mut()) {
                    r.text.push_str(e.as_ref());
                }
            }
            Event::GeneralRef(e) if in_text => {
                if let Some(r) = open_paras.last_mut().and_then(|p| p.run.as_mut()) {
                    push_general_ref(&mut r.text, e.as_ref());
                }
            }
            Event::End(e) => match e.name().as_ref() {
                "w:t" => in_text = false,
                "w:numPr" => {
                    in_num_pr = false;
                    // numId 0 takes the paragraph out of its list.
                    if let Some(p) = open_paras.last_mut().filter(|p| p.para.numbering_id == Some(0)) {
                        p.para.numbering_id = None;
                        p.para.numbering_level = None;
                    }
                }
                "w:r" => {
                    if let Some(open) = open_paras.last_mut() {
                        open.para.runs.extend(open.run.take());
                    }
                }
                "w:p" => {
                    if let Some(open) = open_paras.pop() {
                        match open_tables.last_mut().and_then(|t| t.cell.as_mut()) {
                            Some(cell) => cell.paragraphs.push(open.para),
                            None => paragraphs.push(open.para),
                        }
                    }
                }
                "w:tc" => {
                    if let Some(t) = open_tables.last_mut() {
                        t.row.cells.extend(t.cell.take());
                    }
                }
                "w:tr" => {
                    if let Some(t) = open_tables.last_mut() {
                        t.table.rows.push(std::mem::take(&mut t.row));
                    }
                }
                "w:tbl" => {
                    if let Some(t) = open_tables.pop() {
                        match open_tables.last_mut().and_then(|t| t.cell.as_mut()) {
                            Some(cell) => cell.paragraphs.extend(flatten_table(t.table)),
                            None => tables.push(t.table),
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    Ok((paragraphs, tables))
}

/// The list type of each (numId, level).
fn parse_numbering(xml: &str) -> HashMap<(i64, i64), ListType> {
    let mut types: HashMap<(i64, i64), ListType> = HashMap::new(); // (abstractNumId, level)
    let mut num_to_abstract: HashMap<i64, i64> = HashMap::new();
    let mut reader = Reader::from_str(xml);
    let mut cur_abstract: Option<i64> = None;
    let mut cur_level = 0i64;
    let mut cur_num: Option<i64> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => {
                let number = |name: &str| attr_val(e, name).and_then(|v| v.parse::<i64>().ok());
                match e.name().as_ref() {
                    "w:abstractNum" => cur_abstract = number("abstractNumId"),
                    "w:lvl" => cur_level = number("ilvl").unwrap_or(0),
                    "w:num" => cur_num = number("numId"),
                    "w:numFmt" => {
                        if let (Some(aid), Some(fmt)) = (cur_abstract, attr_val(e, "val")) {
                            let bullet = fmt.eq_ignore_ascii_case("bullet");
                            types.insert((aid, cur_level), if bullet { ListType::Bullet } else { ListType::Numbered });
                        }
                    }
                    "w:abstractNumId" => {
                        if let (Some(nid), Some(aid)) = (cur_num, number("val")) {
                            num_to_abstract.insert(nid, aid);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => match e.name().as_ref() {
                "w:abstractNum" => cur_abstract = None,
                "w:num" => cur_num = None,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    let mut defs = HashMap::new();
    for (nid, aid) in num_to_abstract {
        defs.extend(types.iter().filter(|((a, _), _)| *a == aid).map(|((_, lvl), t)| ((nid, *lvl), *t)));
    }
    defs
}

/// The notes of one file, each with its w:id.
fn parse_footnotes(xml: &str) -> Vec<(i64, Note)> {
    let mut notes = Vec::new();
    let mut reader = Reader::from_str(xml);
    let mut cur_note: Option<(i64, Note)> = None;
    let mut cur_para: Option<Paragraph> = None;
    let mut cur_run: Option<Run> = None;
    let mut in_text = false;
    let mut skip = 0usize; // as in parse_paragraphs_and_tables

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if SKIPPED.contains(&e.name().as_ref()) => skip += 1,
            Ok(Event::End(ref e)) if SKIPPED.contains(&e.name().as_ref()) => skip = skip.saturating_sub(1),
            Ok(ref e) if skip > 0 && !matches!(e, Event::Eof) => {}
            Ok(Event::Empty(ref e)) => {
                if let Some(ref mut r) = cur_run {
                    match e.name().as_ref() {
                        "w:br" | "w:cr" => r.text.push('\n'),
                        "w:tab" => r.text.push('\t'),
                        "w:noBreakHyphen" => r.text.push('\u{2011}'),
                        _ => {}
                    }
                }
            }
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                "w:footnote" | "w:endnote" => {
                    let kind = attr_val(e, ":type").or_else(|| attr_val(e, "type"));
                    if !matches!(kind.as_deref(), Some("separator" | "continuationSeparator")) {
                        cur_note = Some((attr_val(e, "id").and_then(|v| v.parse().ok()).unwrap_or(0), Note::default()));
                    }
                }
                "w:p" if cur_note.is_some() => cur_para = Some(Paragraph::default()),
                "w:r" if cur_para.is_some() => cur_run = Some(Run::default()),
                "w:t" if cur_run.is_some() => in_text = true,
                _ => {}
            },
            Ok(Event::Text(e)) => {
                if in_text {
                    if let Some(ref mut r) = cur_run {
                        r.text.push_str(e.as_ref());
                    }
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if in_text {
                    if let Some(ref mut r) = cur_run {
                        push_general_ref(&mut r.text, e.as_ref());
                    }
                }
            }
            Ok(Event::End(ref e)) => match e.name().as_ref() {
                "w:t" => in_text = false,
                "w:r" => {
                    if let Some(r) = cur_run.take() {
                        if let Some(ref mut p) = cur_para {
                            p.runs.push(r);
                        }
                    }
                }
                "w:p" => {
                    if let Some(p) = cur_para.take() {
                        if let Some((_, ref mut n)) = cur_note {
                            n.paragraphs.push(p);
                        }
                    }
                }
                "w:footnote" | "w:endnote" => {
                    if let Some(n) = cur_note.take() {
                        if n.1.paragraphs.iter().any(|p| !p.to_text().trim().is_empty()) {
                            notes.push(n);
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    notes
}

pub fn parse_docx_reader<R: Read + Seek>(reader: R) -> Result<Document, String> {
    let mut archive = ZipArchive::new(reader).map_err(|e| format!("{}{e}", crate::i18n::tr().docx_parse_failed_prefix))?;
    let doc_xml = read_zip_entry(&mut archive, "word/document.xml")?;
    let mut notes: Vec<(NoteKey, Note)> = Vec::new();
    for (endnote, name) in [(false, "word/footnotes.xml"), (true, "word/endnotes.xml")] {
        if let Ok(xml) = read_zip_entry(&mut archive, name) {
            notes.extend(parse_footnotes(&xml).into_iter().map(|(id, n)| ((endnote, id), n)));
        }
    }
    let mut numbers = NoteNumbers { of: notes.iter().map(|(k, _)| (*k, 0)).collect(), last: 0 };
    let (paragraphs, tables) = parse_paragraphs_and_tables(&doc_xml, &mut numbers)?;
    // The list at the end has the numbers of the marks; a note with no mark comes last.
    notes.sort_by_key(|(k, _)| match numbers.of[k] {
        0 => usize::MAX,
        n => n,
    });

    let numbering_defs = read_zip_entry(&mut archive, "word/numbering.xml")
        .map(|xml| parse_numbering(&xml))
        .unwrap_or_default();

    let mut lists = Vec::new();
    let mut counters: HashMap<(i64, i64), u32> = HashMap::new();
    for p in &paragraphs {
        if let (Some(num_id), Some(lvl)) = (p.numbering_id, p.numbering_level) {
            let list_type = numbering_defs.get(&(num_id, lvl)).copied().unwrap_or(ListType::Bullet);
            // An item starts the numbers of its deeper levels again.
            counters.retain(|&(id, l), _| id != num_id || l <= lvl);
            let number = if list_type == ListType::Numbered {
                let c = counters.entry((num_id, lvl)).or_insert(0);
                *c += 1;
                Some(c.to_string())
            } else {
                None
            };
            lists.push(ListItem { list_type, number });
        }
    }

    let mut headers = Vec::new();
    for i in 1..=3 {
        let name = format!("word/header{i}.xml");
        if let Ok(hdr_xml) = read_zip_entry(&mut archive, &name) {
            if let Ok((hdr_paras, _)) = parse_paragraphs_and_tables(&hdr_xml, &mut NoteNumbers::default()) {
                headers.push(HeaderFooter { paragraphs: hdr_paras });
            }
        }
    }

    let footnotes = notes.into_iter().map(|(_, n)| n).collect();
    Ok(Document { paragraphs, tables, lists, headers, footnotes })
}


pub fn status_text(doc: &Document) -> String {
    let paras = doc.paragraphs.iter().filter(|p| !p.to_text().trim().is_empty()).count();
    let tables = doc.tables.len();
    let p_word = if paras == 1 { "paragraph" } else { "paragraphs" };
    if tables > 0 {
        let t_word = if tables == 1 { "table" } else { "tables" };
        format!("DOCX · {paras} {p_word} · {tables} {t_word}")
    } else {
        format!("DOCX · {paras} {p_word}")
    }
}

fn rtf_color(c: u32) -> String {
    let r = c & 0xFF;
    let g = (c >> 8) & 0xFF;
    let b = (c >> 16) & 0xFF;
    format!("\\red{r}\\green{g}\\blue{b};")
}

fn push_rtf_escaped(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\n' => out.push_str("\\line "),
            '\t' => out.push_str("\\tab "),
            '\r' => {}
            c if (c as u32) < 0x80 => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    let _ = writeln!(out, "\\u{}?", *u as i16);
                }
            }
        }
    }
}

fn heading_level(style: Option<&str>) -> Option<u8> {
    let s = style?.to_ascii_lowercase();
    if s == "title" || s == "heading1" || s == "heading 1" || s == "1" {
        Some(1)
    } else if s == "subtitle" || s == "heading2" || s == "heading 2" || s == "2" {
        Some(2)
    } else if s == "heading3" || s == "heading 3" || s == "3" {
        Some(3)
    } else if s.starts_with("heading") {
        Some(4)
    } else {
        None
    }
}

fn write_runs(out: &mut String, runs: &[Run]) {
    for run in runs {
        if run.text.is_empty() {
            continue;
        }
        if run.bold {
            out.push_str("\\b ");
        }
        if run.italic {
            out.push_str("\\i ");
        }
        if run.underline {
            out.push_str("\\ul ");
        }
        push_rtf_escaped(out, &run.text);
        if run.underline {
            out.push_str("\\ulnone ");
        }
        if run.italic {
            out.push_str("\\i0 ");
        }
        if run.bold {
            out.push_str("\\b0 ");
        }
    }
}

fn write_paragraph(
    out: &mut String,
    p: &Paragraph,
    list_marker: Option<(u32, String)>,
    in_table: bool,
) {
    let text_empty = p.runs.iter().all(|r| r.text.trim().is_empty());
    if text_empty && list_marker.is_none() {
        return;
    }

    if in_table {
        out.push_str("\\pard\\intbl\\cf1\\f0\\fs21\\sa40\\sb40 ");
        write_runs(out, &p.runs);
        return;
    }

    if let Some((level, marker)) = list_marker {
        let indent = 360 + (level.min(6) as i32) * 320;
        let _ = writeln!(out, "\\pard\\cf1\\f0\\fs22\\li{indent}\\fi-240\\sa90\\sl276\\slmult1 ");
        out.push_str("\\cf2 ");
        push_rtf_escaped(out, &marker);
        out.push_str("\\cf1 ");
        write_runs(out, &p.runs);
        out.push_str("\\par\n");
        return;
    }

    match heading_level(p.style.as_deref()) {
        Some(1) => {
            out.push_str("\\pard\\cf1\\f0\\b\\fs38\\sb240\\sa140\\brdrb\\brdrs\\brdrw10\\brdrcf3\\brsp60 ");
            write_runs(out, &p.runs);
            out.push_str("\\b0\\par\n");
        }
        Some(2) => {
            out.push_str("\\pard\\cf1\\f0\\b\\fs30\\sb220\\sa110\\brdrb\\brdrs\\brdrw10\\brdrcf3\\brsp40 ");
            write_runs(out, &p.runs);
            out.push_str("\\b0\\par\n");
        }
        Some(3) => {
            out.push_str("\\pard\\cf1\\f0\\b\\fs26\\sb180\\sa90 ");
            write_runs(out, &p.runs);
            out.push_str("\\b0\\par\n");
        }
        Some(_) => {
            out.push_str("\\pard\\cf1\\f0\\b\\fs23\\sb140\\sa70 ");
            write_runs(out, &p.runs);
            out.push_str("\\b0\\par\n");
        }
        None => {
            out.push_str("\\pard\\cf1\\f0\\fs22\\sa120\\sl276\\slmult1 ");
            write_runs(out, &p.runs);
            out.push_str("\\par\n");
        }
    }
}

const MAX_TABLE_COLS: usize = 64;
const MAX_TABLE_ROWS: usize = 10_000;

fn write_table(out: &mut String, table: &Table, width_twips: i32) {
    let span = |c: &TableCell| c.span.max(1);
    let max_cols = table.rows.iter().map(|r| r.cells.iter().map(span).sum()).max().unwrap_or(0).min(MAX_TABLE_COLS);
    if max_cols == 0 {
        return;
    }
    let col_w = (width_twips.clamp(2400, 32000) / max_cols as i32).max(600);

    for (ri, row) in table.rows.iter().take(MAX_TABLE_ROWS).enumerate() {
        out.push_str("\\trowd\\trgaph108\\trleft0\n");
        // Each cell with the grid column where it ends; a short row gets empty cells.
        let mut cells: Vec<(Option<&TableCell>, usize)> = Vec::with_capacity(max_cols);
        let mut end = 0usize;
        for cell in row.cells.iter().map(Some).chain(std::iter::repeat(None)) {
            if end >= max_cols {
                break;
            }
            end = (end + cell.map_or(1, span)).min(max_cols);
            cells.push((cell, end));
        }
        for &(_, end) in &cells {
            let right = col_w * end as i32;
            if ri == 0 {
                out.push_str("\\clcbpat4");
            }
            let _ = writeln!(
                out,
                "\\clbrdrt\\brdrs\\brdrw10\\brdrcf3\\clbrdrl\\brdrs\\brdrw10\\brdrcf3\\clbrdrb\\brdrs\\brdrw10\\brdrcf3\\clbrdrr\\brdrs\\brdrw10\\brdrcf3\\cellx{right}"
            );
        }
        for (cell, _) in cells {
            if let Some(cell) = cell {
                if cell.paragraphs.is_empty() {
                    out.push_str("\\pard\\intbl\\cf1\\f0\\fs21 ");
                } else {
                    for (pi, para) in cell.paragraphs.iter().enumerate() {
                        if pi > 0 {
                            out.push_str("\\line ");
                        }
                        if ri == 0 {
                            out.push_str("\\pard\\intbl\\cf1\\f0\\b\\fs21\\sa40\\sb40 ");
                            write_runs(out, &para.runs);
                            out.push_str("\\b0 ");
                        } else {
                            write_paragraph(out, para, None, true);
                        }
                    }
                }
            } else {
                out.push_str("\\pard\\intbl ");
            }
            out.push_str("\\cell\n");
        }
        out.push_str("\\row\n");
    }
    out.push_str("\\pard\\sa120\\par\n");
}

/// Converts a parsed docx_lite::Document into themed RTF for RichEdit (RICHEDIT50W).
pub fn to_rtf(doc: &Document, colors: &Colors, width_twips: i32) -> String {
    let est_text: usize = doc.paragraphs.iter().map(|p| p.runs.iter().map(|r| r.text.len()).sum::<usize>() + 48).sum::<usize>()
        + doc.tables.iter().map(|t| t.rows.len() * 160).sum::<usize>();
    let mut out = String::with_capacity((2048 + est_text * 2).min(8 * 1024 * 1024));
    out.push_str("{\\rtf1\\ansi\\deff0\\uc1\n");
    out.push_str("{\\fonttbl{\\f0\\fnil\\fcharset0 Segoe UI;}{\\f1\\fmodern\\fcharset0 Consolas;}}\n");
    out.push_str("{\\colortbl;");
    out.push_str(&rtf_color(colors.text));
    out.push_str(&rtf_color(colors.muted));
    out.push_str(&rtf_color(colors.border));
    out.push_str(&rtf_color(colors.pre_bg));
    out.push_str("}\n");

    if !doc.headers.is_empty() {
        for hdr in &doc.headers {
            for p in &hdr.paragraphs {
                if !p.to_text().trim().is_empty() {
                    out.push_str("\\pard\\cf2\\f0\\fs18\\sa60 ");
                    write_runs(&mut out, &p.runs);
                    out.push_str("\\par\n");
                }
            }
        }
        out.push_str("\\pard\\brdrb\\brdrs\\brdrw10\\brdrcf3\\sa120\\par\n");
    }

    let mut list_idx = 0usize;
    let mut tables = doc.tables.iter().peekable();
    for (pi, p) in doc.paragraphs.iter().enumerate() {
        while let Some(table) = tables.next_if(|t| t.paragraphs_before <= pi) {
            write_table(&mut out, table, width_twips);
        }
        let marker = if let (Some(_), Some(lvl)) = (p.numbering_id, p.numbering_level) {
            if let Some(item) = doc.lists.get(list_idx) {
                list_idx += 1;
                let m = match item.list_type {
                    ListType::Bullet => "• ".to_string(),
                    ListType::Numbered => match &item.number {
                        Some(n) => format!("{n}. "),
                        None => "• ".to_string(),
                    },
                };
                Some((lvl.max(0) as u32, m))
            } else {
                Some((lvl.max(0) as u32, "• ".to_string()))
            }
        } else {
            None
        };
        write_paragraph(&mut out, p, marker, false);
    }

    for table in tables {
        write_table(&mut out, table, width_twips);
    }

    if !doc.footnotes.is_empty() {
        out.push_str("\\pard\\brdrb\\brdrs\\brdrw10\\brdrcf3\\sb180\\sa100\\par\n");
        for (i, note) in doc.footnotes.iter().enumerate() {
            let _ = writeln!(out, "\\pard\\cf2\\f0\\fs19\\sa60 [{}] ", i + 1);
            for (pi, p) in note.paragraphs.iter().enumerate() {
                if pi > 0 {
                    out.push(' ');
                }
                write_runs(&mut out, &p.runs);
            }
            out.push_str("\\par\n");
        }
    }

    out.push('}');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write as _};

    fn test_colors() -> Colors {
        Colors {
            text: 0x00FC_F6F0,
            muted: 0x00A1_9891,
            link: 0x00F8_9344,
            code_bg: 0x0022_2222,
            pre_bg: 0x0023_1B15,
            border: 0x004D_443D,
            border_muted: 0x0033_3333,
            mark: 0x0011_2233,
            alerts: [(0, 0); 5],
            syntax: [0; 9],
        }
    }

    #[test]
    fn docx_to_rtf_formats_headings_runs_lists_and_tables() {
        let doc = Document {
            paragraphs: vec![
                Paragraph {
                    runs: vec![Run { text: "Quarterly Report".into(), bold: false, italic: false, underline: false }],
                    style: Some("Heading1".into()),
                    numbering_id: None,
                    numbering_level: None,
                },
                Paragraph {
                    runs: vec![
                        Run { text: "Total ".into(), bold: false, italic: false, underline: false },
                        Run { text: "revenue".into(), bold: true, italic: false, underline: false },
                        Run { text: " grew ".into(), bold: false, italic: true, underline: true },
                    ],
                    style: None,
                    numbering_id: None,
                    numbering_level: None,
                },
                Paragraph {
                    runs: vec![Run { text: "First item".into(), bold: false, italic: false, underline: false }],
                    style: None,
                    numbering_id: Some(1),
                    numbering_level: Some(0),
                },
            ],
            lists: vec![ListItem { list_type: ListType::Bullet, number: None }],
            tables: vec![Table {
                rows: vec![
                    TableRow {
                        cells: vec![
                            TableCell { span: 0, paragraphs: vec![Paragraph { runs: vec![Run { text: "Metric".into(), ..Default::default() }], ..Default::default() }] },
                            TableCell { span: 0, paragraphs: vec![Paragraph { runs: vec![Run { text: "Value".into(), ..Default::default() }], ..Default::default() }] },
                        ],
                    },
                    TableRow {
                        cells: vec![
                            TableCell { span: 0, paragraphs: vec![Paragraph { runs: vec![Run { text: "ARR".into(), ..Default::default() }], ..Default::default() }] },
                            TableCell { span: 0, paragraphs: vec![Paragraph { runs: vec![Run { text: "$1.2M".into(), ..Default::default() }], ..Default::default() }] },
                        ],
                    },
                ],
                paragraphs_before: 3,
            }],
            ..Default::default()
        };

        let rtf = to_rtf(&doc, &test_colors(), 9000);
        assert!(rtf.starts_with("{\\rtf1"));
        assert!(rtf.contains("Quarterly Report"));
        assert!(rtf.contains("\\b revenue\\b0"));
        assert!(rtf.contains("\\i \\ul  grew \\ulnone \\i0"));
        assert!(rtf.contains("\\trowd"));
        assert!(rtf.contains("$1.2M"));
        assert_eq!(status_text(&doc), "DOCX · 3 paragraphs · 1 table");
    }

    #[test]
    fn docx_table_caps_excessive_columns() {
        let mut doc = Document::default();
        let mut row = TableRow::default();
        for i in 0..80 {
            let mut cell = TableCell::default();
            cell.paragraphs.push(Paragraph {
                runs: vec![Run { text: format!("c{i}"), ..Default::default() }],
                ..Default::default()
            });
            row.cells.push(cell);
        }
        doc.tables.push(Table { rows: vec![row], paragraphs_before: 0 });
        let c = Colors { text: 0, muted: 0, link: 0, code_bg: 0, pre_bg: 0, border: 0, border_muted: 0, mark: 0, alerts: [(0, 0); 5], syntax: [0; 9] };
        let rtf = to_rtf(&doc, &c, 9000);
        // Should cap at MAX_TABLE_COLS (64)
        assert!(rtf.contains("c63"));
        assert!(!rtf.contains("c64"));
    }

    #[test]
    fn parse_docx_zip_round_trip() {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("word/document.xml", opts).unwrap();
            zw.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Hello &amp; World</w:t></w:r></w:p>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>Item One</w:t></w:r></w:p>
    <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Cell A</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
  </w:body>
</w:document>"#).unwrap();
            zw.start_file("word/numbering.xml", opts).unwrap();
            zw.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum>
  <w:num w:numId="2"><w:abstractNumId w:val="0"/></w:num>
</w:numbering>"#).unwrap();
            zw.finish().unwrap();
        }
        buf.set_position(0);
        let doc = parse_docx_reader(buf).unwrap();
        assert_eq!(doc.paragraphs.len(), 2);
        assert_eq!(doc.paragraphs[0].style.as_deref(), Some("Heading1"));
        assert_eq!(doc.paragraphs[0].to_text(), "Hello & World");
        assert!(doc.paragraphs[1].runs[0].bold);
        assert_eq!(doc.lists.len(), 1);
        assert_eq!(doc.lists[0].list_type, ListType::Numbered);
        assert_eq!(doc.lists[0].number.as_deref(), Some("1"));
        assert_eq!(doc.tables.len(), 1);
        assert_eq!(doc.tables[0].rows[0].cells[0].paragraphs[0].to_text(), "Cell A");
    }

    /// Parses body as word/document.xml, with list 1 (decimal, decimal, bullet), list 2 (bullet, decimal), one endnote and one footnote, both with id 1.
    fn doc_of(body: &str) -> Document {
        let mut buf = Cursor::new(Vec::new());
        let mut zw = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("word/document.xml", opts).unwrap();
        write!(zw, "<w:document><w:body>{body}</w:body></w:document>").unwrap();
        zw.start_file("word/numbering.xml", opts).unwrap();
        zw.write_all(br#"<w:numbering><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="decimal"/></w:lvl><w:lvl w:ilvl="2"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#).unwrap();
        zw.start_file("word/footnotes.xml", opts).unwrap();
        zw.write_all(b"<w:footnotes><w:footnote w:id=\"1\"><w:p><w:r><w:t>the foot</w:t></w:r></w:p></w:footnote></w:footnotes>").unwrap();
        zw.start_file("word/endnotes.xml", opts).unwrap();
        zw.write_all(b"<w:endnotes><w:endnote w:id=\"1\"><w:p><w:moveFrom><w:r><w:t>gone</w:t></w:r></w:moveFrom><w:r><w:t>the</w:t><w:tab/><w:t>end</w:t></w:r></w:p></w:endnote></w:endnotes>").unwrap();
        zw.finish().unwrap();
        parse_docx_reader(buf).unwrap()
    }

    fn p(text: &str) -> String {
        format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
    }

    #[test]
    fn a_table_stays_between_its_paragraphs() {
        let doc = doc_of(&format!("{}<w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>{}", p("before"), p("inside"), p("after")));
        let rtf = to_rtf(&doc, &test_colors(), 9000);
        let at = |t: &str| rtf.find(t).unwrap();
        assert!(at("before") < at("inside") && at("inside") < at("after"));
    }

    #[test]
    fn a_nested_table_keeps_the_outer_table() {
        let inner = format!("<w:tbl><w:tr><w:tc>{}</w:tc><w:tc>{}</w:tc></w:tr></w:tbl>", p("in1"), p("in2"));
        let doc = doc_of(&format!("<w:tbl><w:tr><w:tc>{}{inner}{}</w:tc><w:tc>{}</w:tc></w:tr></w:tbl>", p("out1"), p("out2"), p("last")));
        assert_eq!((doc.paragraphs.len(), doc.tables.len()), (0, 1));
        let cells = &doc.tables[0].rows[0].cells;
        let text: Vec<String> = cells[0].paragraphs.iter().map(Paragraph::to_text).collect();
        assert_eq!(text, ["out1", "in1\tin2", "out2"]);
        assert_eq!(cells[1].paragraphs[0].to_text(), "last");
    }

    #[test]
    fn a_text_box_keeps_the_text_around_it_and_shows_one_time() {
        let choice = format!("<w:txbxContent>{}</w:txbxContent>", p("box"));
        let doc = doc_of(&format!(
            "<w:p><w:r><w:t>left </w:t></w:r><w:r><mc:AlternateContent><mc:Choice>{choice}</mc:Choice><mc:Fallback>{choice}</mc:Fallback></mc:AlternateContent></w:r><w:r><w:t>right</w:t></w:r></w:p>"
        ));
        let text: Vec<String> = doc.paragraphs.iter().map(Paragraph::to_text).collect();
        assert_eq!(text, ["box", "left right"]);
    }

    #[test]
    fn list_numbers_restart_below_a_new_item_and_num_id_0_is_no_list() {
        let item = |lvl: i32, id: i32| format!("<w:p><w:pPr><w:numPr><w:ilvl w:val=\"{lvl}\"/><w:numId w:val=\"{id}\"/></w:numPr></w:pPr><w:r><w:t>x</w:t></w:r></w:p>");
        let doc = doc_of(&[item(0, 1), item(1, 1), item(1, 1), item(0, 1), item(1, 1), item(0, 0)].concat());
        let numbers: Vec<&str> = doc.lists.iter().map(|l| l.number.as_deref().unwrap()).collect();
        assert_eq!(numbers, ["1", "1", "2", "2", "1"]);
        assert_eq!(doc.paragraphs[5].numbering_id, None);
    }

    #[test]
    fn a_tracked_change_shows_the_new_place_and_format() {
        let doc = doc_of(
            "<w:p><w:moveFrom><w:r><w:t>moved</w:t></w:r></w:moveFrom></w:p>\
             <w:p><w:pPr><w:pStyle w:val=\"Heading2\"/><w:pPrChange><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr></w:pPrChange></w:pPr>\
             <w:moveTo><w:r><w:rPr><w:rPrChange><w:rPr><w:b/></w:rPr></w:rPrChange></w:rPr><w:t>moved</w:t></w:r></w:moveTo></w:p>",
        );
        assert_eq!(doc.paragraphs[0].to_text(), "");
        assert_eq!((doc.paragraphs[1].to_text().as_str(), doc.paragraphs[1].style.as_deref()), ("moved", Some("Heading2")));
        assert!(!doc.paragraphs[1].runs[0].bold);
    }

    #[test]
    fn a_bullet_level_an_endnote_and_a_fixed_hyphen_show() {
        let doc = doc_of("<w:p><w:pPr><w:numPr><w:ilvl w:val=\"2\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr><w:r><w:t>555</w:t><w:noBreakHyphen/><w:t>1234</w:t></w:r></w:p>");
        assert_eq!(doc.lists[0].list_type, ListType::Bullet);
        assert_eq!(doc.paragraphs[0].to_text(), "555\u{2011}1234");
        assert_eq!(doc.footnotes[1].paragraphs[0].to_text(), "the\tend");
    }

    #[test]
    fn a_note_mark_has_the_number_of_its_note() {
        let mark = |kind: &str| format!("<w:r><w:{kind}Reference w:id=\"1\"/></w:r>");
        let doc = doc_of(&format!(
            "<w:p><w:r><w:t>nine.</w:t></w:r>{end}</w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r>{foot}</w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:t>again</w:t></w:r>{end}<w:del>{foot}</w:del></w:p>",
            end = mark("endnote"),
            foot = mark("footnote"),
        ));
        assert_eq!(doc.paragraphs[0].to_text(), "nine.[1]");
        assert_eq!(doc.tables[0].rows[0].cells[0].paragraphs[0].to_text(), "cell[2]");
        assert_eq!(doc.paragraphs[1].to_text(), "again[1]");
        let notes: Vec<_> = doc.footnotes.iter().map(|n| n.paragraphs[0].to_text()).collect();
        assert_eq!(notes, ["the\tend", "the foot"]);
    }

    #[test]
    fn a_bullet_starts_the_numbers_below_it_again() {
        let item = |id: i64, lvl: i64| format!("<w:p><w:pPr><w:numPr><w:ilvl w:val=\"{lvl}\"/><w:numId w:val=\"{id}\"/></w:numPr></w:pPr><w:r><w:t>x</w:t></w:r></w:p>");
        let doc = doc_of(&[item(2, 0), item(2, 1), item(2, 1), item(2, 0), item(2, 1)].concat());
        let numbers: Vec<_> = doc.lists.iter().map(|l| l.number.as_deref()).collect();
        assert_eq!(numbers, [None, Some("1"), Some("2"), None, Some("1")]);
    }

    #[test]
    fn a_merged_cell_covers_its_grid_columns() {
        let doc = doc_of(&format!(
            "<w:tbl><w:tr><w:tc><w:tcPr><w:gridSpan w:val=\"2\"/></w:tcPr>{}</w:tc><w:tc>{}</w:tc></w:tr><w:tr><w:tc>{}</w:tc><w:tc>{}</w:tc><w:tc>{}</w:tc></w:tr></w:tbl>",
            p("wide"), p("c"), p("1"), p("2"), p("3")
        ));
        let rtf = to_rtf(&doc, &test_colors(), 9000);
        let rights: Vec<&str> = rtf.split("\\cellx").skip(1).map(|t| t.split('\n').next().unwrap()).collect();
        assert_eq!(rights, ["6000", "9000", "3000", "6000", "9000"]);
    }

    #[test]
    fn read_zip_entry_rejects_entry_over_cap() {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("word/document.xml", opts).unwrap();
            zw.write_all(&vec![b'a'; 1024 * 1024]).unwrap();
            zw.finish().unwrap();
        }
        buf.set_position(0);
        let mut archive = zip::ZipArchive::new(buf).unwrap();
        let err = read_zip_entry_capped(&mut archive, "word/document.xml", 4096).unwrap_err();
        assert!(err.contains("too large"), "unexpected error: {err}");
    }

    #[test]
    fn read_zip_entry_accepts_entry_at_cap() {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("word/document.xml", opts).unwrap();
            zw.write_all(b"<w:document/>").unwrap();
            zw.finish().unwrap();
        }
        buf.set_position(0);
        let mut archive = zip::ZipArchive::new(buf).unwrap();
        let xml = read_zip_entry_capped(&mut archive, "word/document.xml", 4096).unwrap();
        assert_eq!(xml, "<w:document/>");
    }

    #[test]
    fn parse_docx_rejects_zip_bomb_document_xml() {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("word/document.xml", opts).unwrap();
            zw.write_all(&vec![b'0'; (MAX_ZIP_ENTRY_BYTES + 1) as usize]).unwrap();
            zw.finish().unwrap();
        }
        assert!(buf.get_ref().len() < 1024 * 1024, "archive should stay small");
        buf.set_position(0);
        let err = parse_docx_reader(buf).unwrap_err();
        assert!(err.contains("too large"), "unexpected error: {err}");
    }
}
