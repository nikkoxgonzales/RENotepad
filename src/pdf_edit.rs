//! Firefox-style basic PDF annotation model and in-place PDF writer backed by `lopdf`.
//!
//! Coordinates are stored in page DIPs (1/96 inch, top-left origin, matching
//! `Windows.Data.Pdf`'s `PdfPage::Size()`). On save, each page's annotations are
//! mapped proportionally into its PDF `/CropBox` or `/MediaBox` (points, bottom-left
//! origin) and appended as an isolated `q ... Q` content stream so the original page
//! streams, fonts, and images are never corrupted.

use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub enum PdfAnnotation {
    Text {
        page: usize,
        x: f32,
        y: f32,
        text: String,
        font_size: f32,
        color: [u8; 3],
    },
    Ink {
        page: usize,
        points: Vec<(f32, f32)>,
        stroke_width: f32,
        color: [u8; 3],
    },
    Highlight {
        page: usize,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: [u8; 3],
    },
}

impl PdfAnnotation {
    pub fn page(&self) -> usize {
        match self {
            PdfAnnotation::Text { page, .. }
            | PdfAnnotation::Ink { page, .. }
            | PdfAnnotation::Highlight { page, .. } => *page,
        }
    }
}

/// Returns true if point `(x, y)` (in page DIPs) hits the annotation within `tol` DIPs.
pub fn hit_test(ann: &PdfAnnotation, page: usize, x: f32, y: f32, tol: f32) -> bool {
    if ann.page() != page {
        return false;
    }
    match ann {
        PdfAnnotation::Text { x: tx, y: ty, text, font_size, .. } => {
            let lines = text.lines().count().max(1) as f32;
            let max_chars = text.lines().map(|l| l.chars().count()).max().unwrap_or(1).max(2) as f32;
            let w = (max_chars * font_size * 0.62).max(24.0);
            let h = lines * font_size * 1.35;
            x >= *tx - tol && x <= *tx + w + tol && y >= *ty - tol && y <= *ty + h + tol
        }
        PdfAnnotation::Highlight { x0, y0, x1, y1, .. } => {
            let l = x0.min(*x1);
            let r = x0.max(*x1);
            let t = y0.min(*y1);
            let b = y0.max(*y1);
            x >= l - tol && x <= r + tol && y >= t - tol && y <= b + tol
        }
        PdfAnnotation::Ink { points, stroke_width, .. } => {
            let r = tol + stroke_width * 0.5;
            let r2 = r * r;
            if points.len() == 1 {
                let dx = x - points[0].0;
                let dy = y - points[0].1;
                return dx * dx + dy * dy <= r2;
            }
            for seg in points.windows(2) {
                if dist_sq_to_segment(x, y, seg[0].0, seg[0].1, seg[1].0, seg[1].1) <= r2 {
                    return true;
                }
            }
            false
        }
    }
}

fn dist_sq_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let len2 = abx * abx + aby * aby;
    if len2 <= 1e-6 {
        let dx = px - ax;
        let dy = py - ay;
        return dx * dx + dy * dy;
    }
    let t = (((px - ax) * abx + (py - ay) * aby) / len2).clamp(0.0, 1.0);
    let cx = ax + t * abx;
    let cy = ay + t * aby;
    let dx = px - cx;
    let dy = py - cy;
    dx * dx + dy * dy
}

fn pdf_num(obj: &Object) -> Option<f32> {
    match obj {
        Object::Real(v) => Some(*v as f32),
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}

fn resolve_box(doc: &Document, page_id: ObjectId) -> [f32; 4] {
    let mut cur = Some(page_id);
    let mut depth = 0;
    while let Some(id) = cur {
        if depth > 16 {
            break;
        }
        depth += 1;
        if let Ok(Object::Dictionary(dict)) = doc.get_object(id) {
            for key in [b"CropBox".as_slice(), b"MediaBox".as_slice()] {
                if let Ok(obj) = dict.get(key) {
                    let resolved = match obj {
                        Object::Reference(r) => doc.get_object(*r).ok(),
                        other => Some(other),
                    };
                    if let Some(Object::Array(arr)) = resolved {
                        if arr.len() == 4 {
                            if let (Some(a), Some(b), Some(c), Some(d)) = (
                                pdf_num(&arr[0]),
                                pdf_num(&arr[1]),
                                pdf_num(&arr[2]),
                                pdf_num(&arr[3]),
                            ) {
                                return [a, b, c, d];
                            }
                        }
                    }
                }
            }
            cur = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
        } else {
            break;
        }
    }
    [0.0, 0.0, 612.0, 792.0]
}

fn escape_pdf_literal(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() + 4);
    for ch in s.chars() {
        let b = if (ch as u32) <= 0xFF { ch as u8 } else { b'?' };
        match b {
            b'\\' | b'(' | b')' => {
                out.push(b'\\');
                out.push(b);
            }
            0x20..=0x7E | 0xA0..=0xFF => out.push(b),
            b'\t' => out.extend_from_slice(b"    "),
            _ => {}
        }
    }
    out
}

fn append_page_resources(
    doc: &mut Document,
    page_id: ObjectId,
    need_font: bool,
    need_hl_gs: bool,
) -> Result<(), String> {
    if !need_font && !need_hl_gs {
        return Ok(());
    }

    let font_id = if need_font {
        Some(doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        }))
    } else {
        None
    };

    let gs_id = if need_hl_gs {
        Some(doc.add_object(dictionary! {
            "Type" => "ExtGState",
            "ca" => 0.38f32,
            "CA" => 0.38f32,
            "BM" => "Multiply",
        }))
    } else {
        None
    };

    // Determine whether /Resources is an indirect reference or inline dictionary.
    let res_ref = {
        let page_dict = doc
            .get_object(page_id)
            .and_then(Object::as_dict)
            .map_err(|e| format!("Invalid page dictionary: {e}"))?;
        match page_dict.get(b"Resources") {
            Ok(Object::Reference(r)) => Some(*r),
            _ => None,
        }
    };

    let apply_to_res = |res_dict: &mut lopdf::Dictionary| {
        if let Some(fid) = font_id {
            match res_dict.get_mut(b"Font") {
                Ok(Object::Dictionary(fonts)) => {
                    fonts.set("F_RENotepad", Object::Reference(fid));
                }
                _ => {
                    res_dict.set(
                        "Font",
                        Object::Dictionary(dictionary! {
                            "F_RENotepad" => Object::Reference(fid),
                        }),
                    );
                }
            }
        }
        if let Some(gid) = gs_id {
            match res_dict.get_mut(b"ExtGState") {
                Ok(Object::Dictionary(gss)) => {
                    gss.set("GS_REHL", Object::Reference(gid));
                }
                _ => {
                    res_dict.set(
                        "ExtGState",
                        Object::Dictionary(dictionary! {
                            "GS_REHL" => Object::Reference(gid),
                        }),
                    );
                }
            }
        }
    };

    // If /Resources -> /Font or /ExtGState is itself an indirect reference, handle it cleanly.
    if let Some(rr) = res_ref {
        // Resolve sub-dict refs first to avoid double mutable borrow.
        let (font_ref, gs_ref) = {
            let rd = doc
                .get_object(rr)
                .and_then(Object::as_dict)
                .map_err(|e| format!("Invalid Resources object: {e}"))?;
            (
                rd.get(b"Font").ok().and_then(|o| o.as_reference().ok()),
                rd.get(b"ExtGState").ok().and_then(|o| o.as_reference().ok()),
            )
        };
        if let (Some(fid), Some(fr)) = (font_id, font_ref) {
            if let Ok(Object::Dictionary(fonts)) = doc.get_object_mut(fr) {
                fonts.set("F_RENotepad", Object::Reference(fid));
            }
        }
        if let (Some(gid), Some(gr)) = (gs_id, gs_ref) {
            if let Ok(Object::Dictionary(gss)) = doc.get_object_mut(gr) {
                gss.set("GS_REHL", Object::Reference(gid));
            }
        }
        if let Ok(Object::Dictionary(rd)) = doc.get_object_mut(rr) {
            if font_ref.is_none() {
                if let Some(fid) = font_id {
                    match rd.get_mut(b"Font") {
                        Ok(Object::Dictionary(fonts)) => fonts.set("F_RENotepad", Object::Reference(fid)),
                        _ => rd.set("Font", Object::Dictionary(dictionary! { "F_RENotepad" => Object::Reference(fid) })),
                    }
                }
            }
            if gs_ref.is_none() {
                if let Some(gid) = gs_id {
                    match rd.get_mut(b"ExtGState") {
                        Ok(Object::Dictionary(gss)) => gss.set("GS_REHL", Object::Reference(gid)),
                        _ => rd.set("ExtGState", Object::Dictionary(dictionary! { "GS_REHL" => Object::Reference(gid) })),
                    }
                }
            }
        }
    } else {
        // Inline or missing /Resources on the page dictionary.
        let (font_ref, gs_ref) = {
            let pd = doc
                .get_object(page_id)
                .and_then(Object::as_dict)
                .map_err(|e| format!("Invalid page dictionary: {e}"))?;
            if let Ok(Object::Dictionary(rd)) = pd.get(b"Resources") {
                (
                    rd.get(b"Font").ok().and_then(|o| o.as_reference().ok()),
                    rd.get(b"ExtGState").ok().and_then(|o| o.as_reference().ok()),
                )
            } else {
                (None, None)
            }
        };
        if let (Some(fid), Some(fr)) = (font_id, font_ref) {
            if let Ok(Object::Dictionary(fonts)) = doc.get_object_mut(fr) {
                fonts.set("F_RENotepad", Object::Reference(fid));
            }
        }
        if let (Some(gid), Some(gr)) = (gs_id, gs_ref) {
            if let Ok(Object::Dictionary(gss)) = doc.get_object_mut(gr) {
                gss.set("GS_REHL", Object::Reference(gid));
            }
        }
        let page_dict = doc
            .get_object_mut(page_id)
            .and_then(Object::as_dict_mut)
            .map_err(|e| format!("Invalid page dictionary: {e}"))?;
        if !page_dict.has(b"Resources") {
            let mut rd = lopdf::Dictionary::new();
            apply_to_res(&mut rd);
            page_dict.set("Resources", Object::Dictionary(rd));
        } else if let Ok(Object::Dictionary(rd)) = page_dict.get_mut(b"Resources") {
            if font_ref.is_none() {
                if let Some(fid) = font_id {
                    match rd.get_mut(b"Font") {
                        Ok(Object::Dictionary(fonts)) => fonts.set("F_RENotepad", Object::Reference(fid)),
                        _ => rd.set("Font", Object::Dictionary(dictionary! { "F_RENotepad" => Object::Reference(fid) })),
                    }
                }
            }
            if gs_ref.is_none() {
                if let Some(gid) = gs_id {
                    match rd.get_mut(b"ExtGState") {
                        Ok(Object::Dictionary(gss)) => gss.set("GS_REHL", Object::Reference(gid)),
                        _ => rd.set("ExtGState", Object::Dictionary(dictionary! { "GS_REHL" => Object::Reference(gid) })),
                    }
                }
            }
        }
    }
    Ok(())
}

/// Bakes `annotations` into `src_path` and writes the resulting PDF atomically to `dst_path`.
pub fn save_annotations_to_pdf(
    src_path: &str,
    dst_path: &str,
    page_sizes_dips: &[(f64, f64)],
    annotations: &[PdfAnnotation],
) -> Result<(), String> {
    let mut doc = Document::load(src_path).map_err(|e| format!("Could not load PDF for editing: {e}"))?;
    let pages = doc.get_pages();

    let mut by_page: BTreeMap<usize, Vec<&PdfAnnotation>> = BTreeMap::new();
    for ann in annotations {
        by_page.entry(ann.page()).or_default().push(ann);
    }

    for (page_idx, anns) in by_page {
        let page_num = (page_idx + 1) as u32;
        let Some(&page_id) = pages.get(&page_num) else {
            continue;
        };
        let mb = resolve_box(&doc, page_id);
        let mb_x0 = mb[0];
        let mb_y0 = mb[1];
        let mb_w = (mb[2] - mb[0]).abs().max(1.0);
        let mb_h = (mb[3] - mb[1]).abs().max(1.0);
        let (pw_dip, ph_dip) = page_sizes_dips
            .get(page_idx)
            .copied()
            .unwrap_or(((mb_w as f64) * 96.0 / 72.0, (mb_h as f64) * 96.0 / 72.0));
        let sx = mb_w / (pw_dip.max(1.0) as f32);
        let sy = mb_h / (ph_dip.max(1.0) as f32);

        let map_pt = |x_dip: f32, y_dip: f32| -> (f32, f32) {
            (mb_x0 + x_dip * sx, mb_y0 + mb_h - y_dip * sy)
        };

        let mut need_font = false;
        let mut need_hl_gs = false;
        let mut stream_buf = Vec::<u8>::with_capacity(512);
        stream_buf.extend_from_slice(b"q\n");

        // Draw highlights first so ink and text sit cleanly above them.
        for ann in &anns {
            if let PdfAnnotation::Highlight { x0, y0, x1, y1, color, .. } = ann {
                need_hl_gs = true;
                let (px0, py0) = map_pt(x0.min(*x1), y0.max(*y1));
                let (px1, py1) = map_pt(x0.max(*x1), y0.min(*y1));
                let w = (px1 - px0).max(1.0);
                let h = (py1 - py0).max(1.0);
                let r = color[0] as f32 / 255.0;
                let g = color[1] as f32 / 255.0;
                let b = color[2] as f32 / 255.0;
                let cmd = format!(
                    "q /GS_REHL gs {r:.3} {g:.3} {b:.3} rg {px0:.2} {py0:.2} {w:.2} {h:.2} re f Q\n"
                );
                stream_buf.extend_from_slice(cmd.as_bytes());
            }
        }

        // Draw freehand ink strokes.
        for ann in &anns {
            if let PdfAnnotation::Ink { points, stroke_width, color, .. } = ann {
                if points.is_empty() {
                    continue;
                }
                let r = color[0] as f32 / 255.0;
                let g = color[1] as f32 / 255.0;
                let b = color[2] as f32 / 255.0;
                let sw = (stroke_width * sx).max(0.5);
                let mut cmd = format!("q {r:.3} {g:.3} {b:.3} RG {sw:.2} w 1 J 1 j ");
                let (x0, y0) = map_pt(points[0].0, points[0].1);
                cmd.push_str(&format!("{x0:.2} {y0:.2} m "));
                if points.len() == 1 {
                    cmd.push_str(&format!("{:.2} {:.2} l ", x0 + 0.2, y0));
                } else {
                    for &(px, py) in &points[1..] {
                        let (mx, my) = map_pt(px, py);
                        cmd.push_str(&format!("{mx:.2} {my:.2} l "));
                    }
                }
                cmd.push_str("S Q\n");
                stream_buf.extend_from_slice(cmd.as_bytes());
            }
        }

        // Draw text annotations.
        for ann in &anns {
            if let PdfAnnotation::Text { x, y, text, font_size, color, .. } = ann {
                if text.trim().is_empty() {
                    continue;
                }
                need_font = true;
                let pt_size = (font_size * sy).max(6.0);
                // Baseline is roughly 0.85 * font_size below top-left y.
                let (px, py) = map_pt(*x, *y + font_size * 0.85);
                let r = color[0] as f32 / 255.0;
                let g = color[1] as f32 / 255.0;
                let b = color[2] as f32 / 255.0;
                let leading = pt_size * 1.25;
                stream_buf.extend_from_slice(
                    format!("q BT /F_RENotepad {pt_size:.2} Tf {r:.3} {g:.3} {b:.3} rg {leading:.2} TL {px:.2} {py:.2} Td ")
                        .as_bytes(),
                );
                for (li, line) in text.lines().enumerate() {
                    if li > 0 {
                        stream_buf.extend_from_slice(b"T* ");
                    }
                    stream_buf.push(b'(');
                    stream_buf.extend_from_slice(&escape_pdf_literal(line));
                    stream_buf.extend_from_slice(b") Tj ");
                }
                stream_buf.extend_from_slice(b"ET Q\n");
            }
        }

        stream_buf.extend_from_slice(b"Q\n");

        append_page_resources(&mut doc, page_id, need_font, need_hl_gs)?;

        let overlay_stream = Stream::new(dictionary! {}, stream_buf);
        let overlay_id = doc.add_object(overlay_stream);

        let page_dict = doc
            .get_object_mut(page_id)
            .and_then(Object::as_dict_mut)
            .map_err(|e| format!("Invalid page dictionary: {e}"))?;
        match page_dict.get_mut(b"Contents") {
            Ok(Object::Array(arr)) => {
                arr.push(Object::Reference(overlay_id));
            }
            Ok(Object::Reference(existing_ref)) => {
                let prev = *existing_ref;
                page_dict.set(
                    "Contents",
                    Object::Array(vec![Object::Reference(prev), Object::Reference(overlay_id)]),
                );
            }
            _ => {
                page_dict.set("Contents", Object::Reference(overlay_id));
            }
        }
    }

    let dst = Path::new(dst_path);
    let parent = dst.parent().unwrap_or_else(|| Path::new("."));
    let tmp = parent.join(format!(".renotepad_pdf_tmp_{}.pdf", std::process::id()));
    doc.save(&tmp)
        .map_err(|e| format!("Could not write PDF: {e}"))?;
    if let Err(e) = std::fs::rename(&tmp, dst) {
        // Fallback if rename across volumes or existing file lock.
        if let Err(copy_err) = std::fs::copy(&tmp, dst) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("Could not replace PDF ({e}; {copy_err})"));
        }
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_minimal_pdf(path: &Path) {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let content_id = doc.add_object(Stream::new(dictionary! {}, b"q Q\n".to_vec()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Contents" => content_id,
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(path).unwrap();
    }

    #[test]
    fn save_and_reload_annotations_roundtrip() {
        let dir = std::env::temp_dir().join(format!("renotepad_pdf_edit_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let src = dir.join("in.pdf");
        let dst = dir.join("out.pdf");
        make_minimal_pdf(&src);

        let anns = vec![
            PdfAnnotation::Highlight {
                page: 0,
                x0: 80.0,
                y0: 100.0,
                x1: 300.0,
                y1: 124.0,
                color: [251, 192, 45],
            },
            PdfAnnotation::Ink {
                page: 0,
                points: vec![(100.0, 200.0), (150.0, 220.0), (200.0, 210.0)],
                stroke_width: 3.0,
                color: [217, 48, 37],
            },
            PdfAnnotation::Text {
                page: 0,
                x: 90.0,
                y: 140.0,
                text: "Hello (PDF)\nLine 2".into(),
                font_size: 16.0,
                color: [26, 115, 232],
            },
        ];

        save_annotations_to_pdf(
            src.to_str().unwrap(),
            dst.to_str().unwrap(),
            &[(816.0, 1056.0)],
            &anns,
        )
        .expect("save_annotations_to_pdf should succeed");

        let reloaded = Document::load(&dst).expect("reloaded PDF must parse");
        let pages = reloaded.get_pages();
        assert_eq!(pages.len(), 1);
        let page_id = *pages.get(&1).unwrap();
        let page_dict = reloaded.get_object(page_id).unwrap().as_dict().unwrap();

        let contents = page_dict.get(b"Contents").unwrap().as_array().unwrap();
        assert_eq!(contents.len(), 2, "original + overlay stream");
        let overlay_ref = contents[1].as_reference().unwrap();
        let overlay_bytes = reloaded.get_object(overlay_ref).unwrap().as_stream().unwrap().content.clone();
        let overlay_str = String::from_utf8_lossy(&overlay_bytes);
        assert!(overlay_str.contains("/GS_REHL gs"), "highlight extgstate missing");
        assert!(overlay_str.contains("re f"), "highlight rect missing");
        assert!(overlay_str.contains("1 J 1 j"), "ink round caps missing");
        assert!(overlay_str.contains("/F_RENotepad"), "text font missing");
        assert!(overlay_str.contains("(Hello \\(PDF\\)) Tj"), "escaped text missing");
        assert!(overlay_str.contains("T* (Line 2) Tj"), "multiline text missing");

        let res = page_dict.get(b"Resources").unwrap().as_dict().unwrap();
        assert!(res.get(b"Font").unwrap().as_dict().unwrap().has(b"F_RENotepad"));
        assert!(res.get(b"ExtGState").unwrap().as_dict().unwrap().has(b"GS_REHL"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hit_test_matches_text_ink_highlight() {
        let t = PdfAnnotation::Text {
            page: 0,
            x: 50.0,
            y: 60.0,
            text: "Note".into(),
            font_size: 16.0,
            color: [0, 0, 0],
        };
        assert!(hit_test(&t, 0, 60.0, 68.0, 6.0));
        assert!(!hit_test(&t, 1, 60.0, 68.0, 6.0));
        assert!(!hit_test(&t, 0, 300.0, 300.0, 6.0));

        let h = PdfAnnotation::Highlight {
            page: 0,
            x0: 100.0,
            y0: 100.0,
            x1: 200.0,
            y1: 120.0,
            color: [255, 235, 59],
        };
        assert!(hit_test(&h, 0, 150.0, 110.0, 4.0));
        assert!(!hit_test(&h, 0, 250.0, 110.0, 4.0));

        let ink = PdfAnnotation::Ink {
            page: 0,
            points: vec![(10.0, 10.0), (110.0, 10.0)],
            stroke_width: 3.0,
            color: [255, 0, 0],
        };
        assert!(hit_test(&ink, 0, 60.0, 12.0, 6.0));
        assert!(!hit_test(&ink, 0, 60.0, 40.0, 6.0));
    }
}
