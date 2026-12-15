//! Pure-Rust DOCX viewer: parses Word (.docx) files via docx-lite and streams
//! paragraphs, headings, bold/italic/underline runs, lists, and tables directly
//! into RE:Notepad's existing RichEdit preview control (same RTF pipeline as markdown.rs).

use crate::markdown::Colors;
use docx_lite::{Document, ListType, Paragraph, Run, Table};
use std::fmt::Write as _;

pub fn is_docx(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("docx"))
}

pub fn load_docx(path: &str) -> Result<Document, String> {
    docx_lite::parse_document_from_path(path).map_err(|e| format!("Failed to parse DOCX: {e}"))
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
    let max_cols = table.rows.iter().map(|r| r.cells.len()).max().unwrap_or(0).min(MAX_TABLE_COLS);
    if max_cols == 0 {
        return;
    }
    let col_w = (width_twips.clamp(2400, 32000) / max_cols as i32).max(600);

    for (ri, row) in table.rows.iter().take(MAX_TABLE_ROWS).enumerate() {
        out.push_str("\\trowd\\trgaph108\\trleft0\n");
        for ci in 0..max_cols {
            let right = col_w * (ci as i32 + 1);
            if ri == 0 {
                out.push_str("\\clcbpat4");
            }
            let _ = writeln!(
                out,
                "\\clbrdrt\\brdrs\\brdrw10\\brdrcf3\\clbrdrl\\brdrs\\brdrw10\\brdrcf3\\clbrdrb\\brdrs\\brdrw10\\brdrcf3\\clbrdrr\\brdrs\\brdrw10\\brdrcf3\\cellx{right}"
            );
        }
        for ci in 0..max_cols {
            if let Some(cell) = row.cells.get(ci) {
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
    for p in &doc.paragraphs {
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

    for table in &doc.tables {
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
    use docx_lite::{TableCell, TableRow};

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
            lists: vec![docx_lite::ListItem {
                level: 0,
                list_type: ListType::Bullet,
                number: None,
                text: "First item".into(),
            }],
            tables: vec![Table {
                rows: vec![
                    TableRow {
                        cells: vec![
                            TableCell { paragraphs: vec![Paragraph { runs: vec![Run { text: "Metric".into(), ..Default::default() }], ..Default::default() }] },
                            TableCell { paragraphs: vec![Paragraph { runs: vec![Run { text: "Value".into(), ..Default::default() }], ..Default::default() }] },
                        ],
                    },
                    TableRow {
                        cells: vec![
                            TableCell { paragraphs: vec![Paragraph { runs: vec![Run { text: "ARR".into(), ..Default::default() }], ..Default::default() }] },
                            TableCell { paragraphs: vec![Paragraph { runs: vec![Run { text: "$1.2M".into(), ..Default::default() }], ..Default::default() }] },
                        ],
                    },
                ],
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
        let mut row = docx_lite::TableRow::default();
        for i in 0..80 {
            let mut cell = docx_lite::TableCell::default();
            cell.paragraphs.push(Paragraph {
                runs: vec![Run { text: format!("c{i}"), ..Default::default() }],
                ..Default::default()
            });
            row.cells.push(cell);
        }
        doc.tables.push(Table { rows: vec![row] });
        let c = Colors { text: 0, muted: 0, link: 0, code_bg: 0, pre_bg: 0, border: 0, border_muted: 0, mark: 0, alerts: [(0, 0); 5], syntax: [0; 9] };
        let rtf = to_rtf(&doc, &c, 9000);
        // Should cap at MAX_TABLE_COLS (64)
        assert!(rtf.contains("c63"));
        assert!(!rtf.contains("c64"));
    }
}
