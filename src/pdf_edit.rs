//! Firefox-style basic PDF annotation model and in-place PDF writer backed by `lopdf`.
//!
//! Coordinates are stored in page DIPs (1/96 inch, top-left origin, matching
//! `Windows.Data.Pdf`'s `PdfPage::Size()`). On save, each page's annotations are
//! mapped proportionally into its visual PDF `/CropBox` or `/MediaBox` (accounting
//! for non-zero origins and `/Rotate` 0/90/180/270) and appended as an isolated
//! `q ... Q` content stream so the original page streams, fonts, and images are
//! never corrupted.

use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use std::collections::{BTreeMap, HashSet};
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
    Image {
        page: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        img_w: u32,
        img_h: u32,
        /// Straight (unpremultiplied) 32bpp RGBA pixels, top-down, len = img_w * img_h * 4.
        rgba: Vec<u8>,
    },
}

impl PdfAnnotation {
    pub fn page(&self) -> usize {
        match self {
            PdfAnnotation::Text { page, .. }
            | PdfAnnotation::Ink { page, .. }
            | PdfAnnotation::Highlight { page, .. }
            | PdfAnnotation::Image { page, .. } => *page,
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
            let h = lines * font_size * 1.25;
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
        PdfAnnotation::Image { x: ix, y: iy, w, h, .. } => {
            x >= *ix - tol && x <= *ix + *w + tol && y >= *iy - tol && y <= *iy + *h + tol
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
        Object::Real(v) => {
            let f = *v as f32;
            f.is_finite().then_some(f)
        }
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}

fn resolve_inherited_box(doc: &Document, page_id: ObjectId, key: &[u8]) -> Option<[f32; 4]> {
    let mut cur = Some(page_id);
    let mut depth = 0;
    while let Some(id) = cur {
        if depth > 16 {
            break;
        }
        depth += 1;
        if let Ok(Object::Dictionary(dict)) = doc.get_object(id) {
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
                            return Some([a.min(c), b.min(d), a.max(c), b.max(d)]);
                        }
                    }
                }
            }
            cur = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
        } else {
            break;
        }
    }
    None
}

/// Resolves the page's visible box `[min_x, min_y, max_x, max_y]` in PDF points.
/// Per PDF 1.7 §7.7.3.3, `/MediaBox` and `/CropBox` inherit independently along
/// `/Parent`, and the visible region is the intersection of `/CropBox` with `/MediaBox`.
fn resolve_box(doc: &Document, page_id: ObjectId) -> [f32; 4] {
    let media = resolve_inherited_box(doc, page_id, b"MediaBox")
        .unwrap_or([0.0, 0.0, 612.0, 792.0]);
    if let Some(crop) = resolve_inherited_box(doc, page_id, b"CropBox") {
        let x0 = media[0].max(crop[0]);
        let y0 = media[1].max(crop[1]);
        let x1 = media[2].min(crop[2]);
        let y1 = media[3].min(crop[3]);
        if x1 > x0 && y1 > y0 {
            return [x0, y0, x1, y1];
        }
    }
    media
}

/// Resolves the page's clockwise `/Rotate` angle (0, 90, 180, or 270), walking up `/Parent`.
fn resolve_rotate(doc: &Document, page_id: ObjectId) -> i32 {
    let mut cur = Some(page_id);
    let mut depth = 0;
    while let Some(id) = cur {
        if depth > 16 {
            break;
        }
        depth += 1;
        if let Ok(Object::Dictionary(dict)) = doc.get_object(id) {
            if let Ok(obj) = dict.get(b"Rotate") {
                let resolved = match obj {
                    Object::Reference(r) => doc.get_object(*r).ok(),
                    other => Some(other),
                };
                if let Some(Object::Integer(v)) = resolved {
                    let norm = ((*v % 360) + 360) % 360;
                    return match norm {
                        90 => 90,
                        180 => 180,
                        270 => 270,
                        _ => 0,
                    };
                }
            }
            cur = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
        } else {
            break;
        }
    }
    0
}

/// Maps visual page coordinates `(0..vis_w, 0..vis_h)` (bottom-left origin, upright)
/// into PDF user space for a given `[min_x, min_y, max_x, max_y]` box and `rotate` angle.
/// Returns `(vis_w, vis_h, [a, b, c, d, e, f])` for PDF `cm`.
fn visual_to_pdf_ctm(box_pts: [f32; 4], rotate: i32) -> (f32, f32, [f32; 6]) {
    let [x0, y0, x1, y1] = box_pts;
    let bw = (x1 - x0).abs().max(1.0);
    let bh = (y1 - y0).abs().max(1.0);
    match rotate {
        90 => (bh, bw, [0.0, 1.0, -1.0, 0.0, x1, y0]),
        180 => (bw, bh, [-1.0, 0.0, 0.0, -1.0, x1, y1]),
        270 => (bh, bw, [0.0, -1.0, 1.0, 0.0, x0, y1]),
        _ => (bw, bh, [1.0, 0.0, 0.0, 1.0, x0, y0]),
    }
}

/// Maps a Unicode scalar to its WinAnsiEncoding (Windows-1252) byte value.
fn unicode_to_winansi(ch: char) -> Option<u8> {
    let cp = ch as u32;
    if (0x20..=0x7E).contains(&cp) || (0xA0..=0xFF).contains(&cp) {
        return Some(cp as u8);
    }
    match ch {
        '\u{20AC}' => Some(0x80), // €
        '\u{201A}' => Some(0x82), // ‚
        '\u{0192}' => Some(0x83), // ƒ
        '\u{201E}' => Some(0x84), // „
        '\u{2026}' => Some(0x85), // …
        '\u{2020}' => Some(0x86), // †
        '\u{2021}' => Some(0x87), // ‡
        '\u{02C6}' => Some(0x88), // ˆ
        '\u{2030}' => Some(0x89), // ‰
        '\u{0160}' => Some(0x8A), // Š
        '\u{2039}' => Some(0x8B), // ‹
        '\u{0152}' => Some(0x8C), // Œ
        '\u{017D}' => Some(0x8E), // Ž
        '\u{2018}' => Some(0x91), // ‘
        '\u{2019}' => Some(0x92), // ’
        '\u{201C}' => Some(0x93), // “
        '\u{201D}' => Some(0x94), // ”
        '\u{2022}' => Some(0x95), // •
        '\u{2013}' => Some(0x96), // –
        '\u{2014}' => Some(0x97), // —
        '\u{02DC}' => Some(0x98), // ˜
        '\u{2122}' => Some(0x99), // ™
        '\u{0161}' => Some(0x9A), // š
        '\u{203A}' => Some(0x9B), // ›
        '\u{0153}' => Some(0x9C), // œ
        '\u{017E}' => Some(0x9E), // ž
        '\u{0178}' => Some(0x9F), // Ÿ
        _ => None,
    }
}

fn escape_pdf_literal(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() + 4);
    for ch in s.chars() {
        if ch == '\t' {
            out.extend_from_slice(b"    ");
            continue;
        }
        if ch.is_control() {
            continue;
        }
        let b = unicode_to_winansi(ch).unwrap_or(b'?');
        match b {
            b'\\' | b'(' | b')' => {
                out.push(b'\\');
                out.push(b);
            }
            0x20..=0x7E => out.push(b),
            0x80..=0xFF => {
                out.extend_from_slice(format!("\\{:03o}", b).as_bytes());
            }
            _ => {}
        }
    }
    out
}

/// Collects existing `/XObject` keys visible on `page_id` (including inherited `/Resources`)
/// so new image names never collide with previous saves.
fn existing_xobject_names(doc: &Document, page_id: ObjectId) -> HashSet<Vec<u8>> {
    let mut names = HashSet::new();
    let mut cur = Some(page_id);
    let mut depth = 0;
    while let Some(id) = cur {
        if depth > 16 {
            break;
        }
        depth += 1;
        if let Ok(Object::Dictionary(dict)) = doc.get_object(id) {
            if let Ok(res_obj) = dict.get(b"Resources") {
                let res_dict = match res_obj {
                    Object::Reference(r) => doc.get_object(*r).ok().and_then(|o| o.as_dict().ok()),
                    Object::Dictionary(d) => Some(d),
                    _ => None,
                };
                if let Some(rd) = res_dict {
                    if let Ok(xo_obj) = rd.get(b"XObject") {
                        let xo_dict = match xo_obj {
                            Object::Reference(r) => doc.get_object(*r).ok().and_then(|o| o.as_dict().ok()),
                            Object::Dictionary(d) => Some(d),
                            _ => None,
                        };
                        if let Some(xd) = xo_dict {
                            for (k, _) in xd.iter() {
                                names.insert(k.clone());
                            }
                        }
                    }
                    break;
                }
            }
            cur = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
        } else {
            break;
        }
    }
    names
}

/// Finds an inherited `/Resources` dictionary from an ancestor `/Pages` node when
/// the page itself does not define `/Resources`.
fn find_inherited_resources(doc: &Document, page_id: ObjectId) -> Option<lopdf::Dictionary> {
    let mut cur = doc
        .get_object(page_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|d| d.get(b"Parent").ok())
        .and_then(|o| o.as_reference().ok());
    let mut depth = 0;
    while let Some(id) = cur {
        if depth > 16 {
            break;
        }
        depth += 1;
        if let Ok(Object::Dictionary(dict)) = doc.get_object(id) {
            if let Ok(res_obj) = dict.get(b"Resources") {
                let resolved = match res_obj {
                    Object::Reference(r) => doc.get_object(*r).ok().and_then(|o| o.as_dict().ok()),
                    Object::Dictionary(d) => Some(d),
                    _ => None,
                };
                if let Some(rd) = resolved {
                    return Some(rd.clone());
                }
            }
            cur = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
        } else {
            break;
        }
    }
    None
}

fn insert_res_entries(
    doc: &mut Document,
    res_dict_id: Option<ObjectId>,
    page_id: ObjectId,
    sub_key: &[u8],
    entries: &[(String, ObjectId)],
) -> Result<(), String> {
    if entries.is_empty() {
        return Ok(());
    }
    let sub_ref = if let Some(rr) = res_dict_id {
        doc.get_object(rr)
            .and_then(Object::as_dict)
            .ok()
            .and_then(|rd| rd.get(sub_key).ok())
            .and_then(|o| o.as_reference().ok())
    } else {
        doc.get_object(page_id)
            .and_then(Object::as_dict)
            .ok()
            .and_then(|pd| pd.get(b"Resources").ok())
            .and_then(|o| o.as_dict().ok())
            .and_then(|rd| rd.get(sub_key).ok())
            .and_then(|o| o.as_reference().ok())
    };

    if let Some(sr) = sub_ref {
        if let Ok(Object::Dictionary(sub)) = doc.get_object_mut(sr) {
            for (k, id) in entries {
                sub.set(k.as_str(), Object::Reference(*id));
            }
            return Ok(());
        }
    }

    let apply = |rd: &mut lopdf::Dictionary| {
        match rd.get_mut(sub_key) {
            Ok(Object::Dictionary(sub)) => {
                for (k, id) in entries {
                    sub.set(k.as_str(), Object::Reference(*id));
                }
            }
            _ => {
                let mut sub = lopdf::Dictionary::new();
                for (k, id) in entries {
                    sub.set(k.as_str(), Object::Reference(*id));
                }
                rd.set(sub_key, Object::Dictionary(sub));
            }
        }
    };

    if let Some(rr) = res_dict_id {
        if let Ok(Object::Dictionary(rd)) = doc.get_object_mut(rr) {
            apply(rd);
        }
    } else {
        let page_dict = doc
            .get_object_mut(page_id)
            .and_then(Object::as_dict_mut)
            .map_err(|e| format!("Invalid page dictionary: {e}"))?;
        if let Ok(Object::Dictionary(rd)) = page_dict.get_mut(b"Resources") {
            apply(rd);
        }
    }
    Ok(())
}

fn append_page_resources(
    doc: &mut Document,
    page_id: ObjectId,
    need_font: bool,
    need_hl_gs: bool,
    xobjects: &[(String, ObjectId)],
) -> Result<(), String> {
    if !need_font && !need_hl_gs && xobjects.is_empty() {
        return Ok(());
    }

    let font_entries: Vec<(String, ObjectId)> = if need_font {
        let fid = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        vec![("F_RENotepad".into(), fid)]
    } else {
        Vec::new()
    };

    let gs_entries: Vec<(String, ObjectId)> = if need_hl_gs {
        let gid = doc.add_object(dictionary! {
            "Type" => "ExtGState",
            "ca" => 0.38f32,
            "CA" => 0.38f32,
            "BM" => "Multiply",
        });
        vec![("GS_REHL".into(), gid)]
    } else {
        Vec::new()
    };

    let (has_own_res, res_ref) = {
        let page_dict = doc
            .get_object(page_id)
            .and_then(Object::as_dict)
            .map_err(|e| format!("Invalid page dictionary: {e}"))?;
        match page_dict.get(b"Resources") {
            Ok(Object::Reference(r)) => (true, Some(*r)),
            Ok(Object::Dictionary(_)) => (true, None),
            _ => (false, None),
        }
    };

    // If /Resources is absent on the page, clone any inherited /Resources from
    // an ancestor /Pages node so we never shadow parent fonts or images.
    if !has_own_res {
        let inherited = find_inherited_resources(doc, page_id).unwrap_or_default();
        let page_dict = doc
            .get_object_mut(page_id)
            .and_then(Object::as_dict_mut)
            .map_err(|e| format!("Invalid page dictionary: {e}"))?;
        page_dict.set("Resources", Object::Dictionary(inherited));
    }

    insert_res_entries(doc, res_ref, page_id, b"Font", &font_entries)?;
    insert_res_entries(doc, res_ref, page_id, b"ExtGState", &gs_entries)?;
    insert_res_entries(doc, res_ref, page_id, b"XObject", xobjects)?;
    Ok(())
}

/// Adds a `/FlateDecode` RGB Image XObject (plus a `/FlateDecode` DeviceGray `/SMask`
/// whenever any pixel has alpha < 255) to `doc` and returns its `ObjectId`.
fn add_image_xobject(doc: &mut Document, img_w: u32, img_h: u32, rgba: &[u8]) -> Result<ObjectId, String> {
    let Some(px_count) = (img_w as usize).checked_mul(img_h as usize) else {
        return Err("Invalid image pixel buffer.".into());
    };
    let Some(byte_len) = px_count.checked_mul(4) else {
        return Err("Invalid image pixel buffer.".into());
    };
    if px_count == 0 || rgba.len() < byte_len {
        return Err("Invalid image pixel buffer.".into());
    }
    let mut rgb = Vec::with_capacity(px_count * 3);
    let mut alpha = Vec::with_capacity(px_count);
    let mut has_alpha = false;
    for px in rgba[..byte_len].as_chunks::<4>().0 {
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
        alpha.push(px[3]);
        if px[3] < 255 {
            has_alpha = true;
        }
    }

    let smask_id = if has_alpha {
        let mut smask_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => img_w as i64,
                "Height" => img_h as i64,
                "ColorSpace" => "DeviceGray",
                "BitsPerComponent" => 8,
            },
            alpha,
        );
        let _ = smask_stream.compress();
        Some(doc.add_object(smask_stream))
    } else {
        None
    };

    let mut img_dict = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => img_w as i64,
        "Height" => img_h as i64,
        "ColorSpace" => "DeviceRGB",
        "BitsPerComponent" => 8,
    };
    if let Some(sid) = smask_id {
        img_dict.set("SMask", Object::Reference(sid));
    }
    let mut img_stream = Stream::new(img_dict, rgb);
    let _ = img_stream.compress();
    Ok(doc.add_object(img_stream))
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
        let Some(page_num) = page_idx.checked_add(1).and_then(|n| u32::try_from(n).ok()) else {
            continue;
        };
        let Some(&page_id) = pages.get(&page_num) else {
            continue;
        };
        let mb = resolve_box(&doc, page_id);
        let rot = resolve_rotate(&doc, page_id);
        let (vis_w, vis_h, ctm) = visual_to_pdf_ctm(mb, rot);
        let (pw_dip, ph_dip) = page_sizes_dips
            .get(page_idx)
            .copied()
            .filter(|(w, h)| w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0)
            .unwrap_or(((vis_w as f64) * 96.0 / 72.0, (vis_h as f64) * 96.0 / 72.0));
        let sx = vis_w / (pw_dip.max(1.0) as f32);
        let sy = vis_h / (ph_dip.max(1.0) as f32);

        // Maps page DIPs (top-left origin) into visual page points (bottom-left origin,
        // before the outer CropBox + Rotate CTM).
        let map_pt = |x_dip: f32, y_dip: f32| -> (f32, f32) {
            (x_dip * sx, vis_h - y_dip * sy)
        };

        // Determine existing /Contents structure so we can safely isolate its graphics state.
        let existing_contents: Option<Vec<Object>> = {
            let page_dict = doc
                .get_object(page_id)
                .and_then(Object::as_dict)
                .map_err(|e| format!("Invalid page dictionary: {e}"))?;
            match page_dict.get(b"Contents") {
                Ok(Object::Array(arr)) if !arr.is_empty() => Some(arr.clone()),
                Ok(Object::Reference(r)) => match doc.get_object(*r) {
                    Ok(Object::Array(arr)) if !arr.is_empty() => Some(arr.clone()),
                    Ok(Object::Stream(_)) => Some(vec![Object::Reference(*r)]),
                    _ => None,
                },
                _ => None,
            }
        };

        let mut need_font = false;
        let mut need_hl_gs = false;
        let mut xobjects: Vec<(String, ObjectId)> = Vec::new();
        let mut used_xo = existing_xobject_names(&doc, page_id);
        let mut next_im_idx = 0usize;

        let mut stream_buf = Vec::<u8>::with_capacity(512);
        if existing_contents.is_some() {
            stream_buf.extend_from_slice(b"Q\n");
        }
        stream_buf.extend_from_slice(
            format!(
                "q {:.4} {:.4} {:.4} {:.4} {:.4} {:.4} cm\n",
                ctm[0], ctm[1], ctm[2], ctm[3], ctm[4], ctm[5]
            )
            .as_bytes(),
        );

        // 1. Draw highlights first so images, ink, and text sit cleanly above them.
        for ann in &anns {
            if let PdfAnnotation::Highlight { x0, y0, x1, y1, color, .. } = ann {
                if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
                    continue;
                }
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

        // 2. Draw embedded image / signature stamps with full alpha soft-mask.
        for ann in &anns {
            if let PdfAnnotation::Image { x, y, w, h, img_w, img_h, rgba, .. } = ann {
                if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite())
                    || *w <= 0.0
                    || *h <= 0.0
                    || *img_w == 0
                    || *img_h == 0
                {
                    continue;
                }
                let im_id = add_image_xobject(&mut doc, *img_w, *img_h, rgba)?;
                let im_name = loop {
                    let cand = format!("Im_RE{next_im_idx}");
                    next_im_idx += 1;
                    if used_xo.insert(cand.as_bytes().to_vec()) {
                        break cand;
                    }
                };
                let (px, py) = map_pt(*x, *y + *h);
                let pw = (*w * sx).max(1.0);
                let ph = (*h * sy).max(1.0);
                let cmd = format!("q {pw:.2} 0 0 {ph:.2} {px:.2} {py:.2} cm /{im_name} Do Q\n");
                stream_buf.extend_from_slice(cmd.as_bytes());
                xobjects.push((im_name, im_id));
            }
        }

        // 3. Draw freehand ink strokes.
        for ann in &anns {
            if let PdfAnnotation::Ink { points, stroke_width, color, .. } = ann {
                if !stroke_width.is_finite() {
                    continue;
                }
                let valid_pts: Vec<(f32, f32)> = points
                    .iter()
                    .copied()
                    .filter(|(px, py)| px.is_finite() && py.is_finite())
                    .collect();
                if valid_pts.is_empty() {
                    continue;
                }
                let r = color[0] as f32 / 255.0;
                let g = color[1] as f32 / 255.0;
                let b = color[2] as f32 / 255.0;
                let sw = (stroke_width * sx).max(0.5);
                let mut cmd = format!("q {r:.3} {g:.3} {b:.3} RG {sw:.2} w 1 J 1 j ");
                let (x0, y0) = map_pt(valid_pts[0].0, valid_pts[0].1);
                cmd.push_str(&format!("{x0:.2} {y0:.2} m "));
                if valid_pts.len() == 1 {
                    cmd.push_str(&format!("{:.2} {:.2} l ", x0 + 0.2, y0));
                } else {
                    for &(px, py) in &valid_pts[1..] {
                        let (mx, my) = map_pt(px, py);
                        cmd.push_str(&format!("{mx:.2} {my:.2} l "));
                    }
                }
                cmd.push_str("S Q\n");
                stream_buf.extend_from_slice(cmd.as_bytes());
            }
        }

        // 4. Draw text annotations.
        for ann in &anns {
            if let PdfAnnotation::Text { x, y, text, font_size, color, .. } = ann {
                if text.trim().is_empty()
                    || !(x.is_finite() && y.is_finite() && font_size.is_finite())
                {
                    continue;
                }
                need_font = true;
                let pt_size = (font_size * sy).max(6.0);
                // Baseline is 0.85 * font_size below top-left y (matched in pdf_view live preview).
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

        append_page_resources(&mut doc, page_id, need_font, need_hl_gs, &xobjects)?;

        let overlay_stream = Stream::new(dictionary! {}, stream_buf);
        let overlay_id = doc.add_object(overlay_stream);

        if let Some(mut orig_arr) = existing_contents {
            let q_id = doc.add_object(Stream::new(dictionary! {}, b"q\n".to_vec()));
            let mut combined = Vec::with_capacity(orig_arr.len() + 2);
            combined.push(Object::Reference(q_id));
            combined.append(&mut orig_arr);
            combined.push(Object::Reference(overlay_id));
            let page_dict = doc
                .get_object_mut(page_id)
                .and_then(Object::as_dict_mut)
                .map_err(|e| format!("Invalid page dictionary: {e}"))?;
            page_dict.set("Contents", Object::Array(combined));
        } else {
            let page_dict = doc
                .get_object_mut(page_id)
                .and_then(Object::as_dict_mut)
                .map_err(|e| format!("Invalid page dictionary: {e}"))?;
            page_dict.set("Contents", Object::Reference(overlay_id));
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
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_SEQ: AtomicUsize = AtomicUsize::new(0);

    fn temp_test_dir(tag: &str) -> std::path::PathBuf {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("renotepad_pdf_edit_{tag}_{}_{seq}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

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
        let dir = temp_test_dir("basic");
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
        assert_eq!(contents.len(), 3, "q wrapper + original + overlay stream");
        let overlay_ref = contents[2].as_reference().unwrap();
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
    fn transparent_image_xobject_and_smask_roundtrip() {
        let dir = temp_test_dir("img_smask");
        let src = dir.join("in.pdf");
        let dst = dir.join("out.pdf");
        let dst2 = dir.join("out2.pdf");
        make_minimal_pdf(&src);

        // 2x2 RGBA image with transparent and semi-transparent pixels.
        let mut rgba_alpha = vec![0u8; 16 * 16 * 4];
        rgba_alpha[0..4].copy_from_slice(&[255, 0, 0, 255]);
        rgba_alpha[4..8].copy_from_slice(&[0, 255, 0, 128]);
        rgba_alpha[8..12].copy_from_slice(&[0, 0, 255, 0]);
        rgba_alpha[12..16].copy_from_slice(&[10, 20, 30, 200]);
        // 2x2 fully opaque image (should NOT emit /SMask).
        let rgba_opaque = [42u8, 84, 126, 255].repeat(16 * 16);

        let anns = vec![
            PdfAnnotation::Image {
                page: 0,
                x: 100.0,
                y: 200.0,
                w: 160.0,
                h: 80.0,
                img_w: 16,
                img_h: 16,
                rgba: rgba_alpha.clone(),
            },
            PdfAnnotation::Image {
                page: 0,
                x: 300.0,
                y: 200.0,
                w: 100.0,
                h: 100.0,
                img_w: 16,
                img_h: 16,
                rgba: rgba_opaque,
            },
        ];

        save_annotations_to_pdf(src.to_str().unwrap(), dst.to_str().unwrap(), &[(816.0, 1056.0)], &anns)
            .expect("image save should succeed");

        let reloaded = Document::load(&dst).unwrap();
        let page_id = *reloaded.get_pages().get(&1).unwrap();
        let page_dict = reloaded.get_object(page_id).unwrap().as_dict().unwrap();
        let res = page_dict.get(b"Resources").unwrap().as_dict().unwrap();
        let xobjs = res.get(b"XObject").unwrap().as_dict().unwrap();
        let im0_ref = xobjs.get(b"Im_RE0").unwrap().as_reference().unwrap();
        let im1_ref = xobjs.get(b"Im_RE1").unwrap().as_reference().unwrap();

        let im0 = reloaded.get_object(im0_ref).unwrap().as_stream().unwrap();
        assert_eq!(im0.dict.get(b"Subtype").unwrap().as_name().unwrap(), b"Image");
        assert_eq!(im0.dict.get(b"ColorSpace").unwrap().as_name().unwrap(), b"DeviceRGB");
        assert_eq!(im0.dict.get(b"Filter").unwrap().as_name().unwrap(), b"FlateDecode");
        let smask_ref = im0.dict.get(b"SMask").expect("transparent image must have /SMask").as_reference().unwrap();
        let smask = reloaded.get_object(smask_ref).unwrap().as_stream().unwrap();
        assert_eq!(smask.dict.get(b"ColorSpace").unwrap().as_name().unwrap(), b"DeviceGray");
        assert_eq!(smask.dict.get(b"Filter").unwrap().as_name().unwrap(), b"FlateDecode");
        let sm_bytes = smask.decompressed_content().unwrap(); assert_eq!(sm_bytes.len(), 256); assert_eq!(&sm_bytes[0..4], &[255, 128, 0, 200]);

        let im1 = reloaded.get_object(im1_ref).unwrap().as_stream().unwrap();
        assert!(!im1.dict.has(b"SMask"), "opaque image should not emit /SMask");

        // Second save onto the already-annotated PDF must not overwrite Im_RE0/Im_RE1.
        let anns2 = vec![PdfAnnotation::Image {
            page: 0,
            x: 50.0,
            y: 50.0,
            w: 60.0,
            h: 60.0,
            img_w: 16,
            img_h: 16,
            rgba: rgba_alpha,
        }];
        save_annotations_to_pdf(dst.to_str().unwrap(), dst2.to_str().unwrap(), &[(816.0, 1056.0)], &anns2)
            .expect("second save should succeed");
        let reloaded2 = Document::load(&dst2).unwrap();
        let pid2 = *reloaded2.get_pages().get(&1).unwrap();
        let xobjs2 = reloaded2
            .get_object(pid2).unwrap().as_dict().unwrap()
            .get(b"Resources").unwrap().as_dict().unwrap()
            .get(b"XObject").unwrap().as_dict().unwrap();
        assert!(xobjs2.has(b"Im_RE0"));
        assert!(xobjs2.has(b"Im_RE1"));
        assert!(xobjs2.has(b"Im_RE2"), "second save must allocate Im_RE2 without colliding");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotated_page_nonzero_cropbox_inherited_resources_and_indirect_contents_array() {
        let dir = temp_test_dir("edge_cases");
        let src = dir.join("edge.pdf");
        let dst = dir.join("edge_out.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let parent_font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Courier",
        });
        let s1 = doc.add_object(Stream::new(dictionary! {}, b"q Q\n".to_vec()));
        let s2 = doc.add_object(Stream::new(dictionary! {}, b"q Q\n".to_vec()));
        // Indirect reference to an Array of content streams!
        let contents_arr_id = doc.add_object(Object::Array(vec![s1.into(), s2.into()]));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "CropBox" => vec![50.into(), 100.into(), 550.into(), 700.into()],
            "Rotate" => 90,
            "Contents" => contents_arr_id,
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
                "Resources" => dictionary! {
                    "Font" => dictionary! { "F_Orig" => parent_font_id },
                },
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(&src).unwrap();

        let anns = vec![PdfAnnotation::Text {
            page: 0,
            x: 40.0,
            y: 40.0,
            text: "Café €50 — “ok”".into(),
            font_size: 16.0,
            color: [0, 0, 0],
        }];
        // Visual dimensions for 90° rotated 500x600pt CropBox: 600pt wide x 500pt tall -> 800x666.67 DIPs.
        save_annotations_to_pdf(src.to_str().unwrap(), dst.to_str().unwrap(), &[(800.0, 666.6667)], &anns)
            .expect("edge-case save should succeed");

        let reloaded = Document::load(&dst).unwrap();
        let pid = *reloaded.get_pages().get(&1).unwrap();
        let pd = reloaded.get_object(pid).unwrap().as_dict().unwrap();

        // Inherited F_Orig must still be present alongside F_RENotepad.
        let fonts = pd
            .get(b"Resources").unwrap().as_dict().unwrap()
            .get(b"Font").unwrap().as_dict().unwrap();
        assert!(fonts.has(b"F_Orig"), "inherited parent font must be preserved");
        assert!(fonts.has(b"F_RENotepad"), "annotation font must be added");

        // Contents array must be flat: [q, s1, s2, overlay], NOT nested array reference.
        let contents = pd.get(b"Contents").unwrap().as_array().unwrap();
        assert_eq!(contents.len(), 4);
        for item in contents {
            let r = item.as_reference().unwrap();
            assert!(reloaded.get_object(r).unwrap().as_stream().is_ok(), "every /Contents entry must be a stream");
        }

        let ov = reloaded.get_object(contents[3].as_reference().unwrap()).unwrap().as_stream().unwrap();
        let s = String::from_utf8_lossy(&ov.content);
        // 90° rotation CTM on [50, 100, 550, 700] => [0 1 -1 0 550 100 cm]
        assert!(s.contains("0.0000 1.0000 -1.0000 0.0000 550.0000 100.0000 cm"), "rotate+cropbox CTM missing: {s}");
        // WinAnsi encoding checks: é=0xE9 (\351), €=0x80 (\200), —=0x97 (\227), “=0x93 (\223), ”=0x94 (\224)
        assert!(s.contains("Caf\\351 \\20050 \\227 \\223ok\\224"), "WinAnsi escaping failed: {s}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_contents_page_succeeds() {
        let dir = temp_test_dir("missing_contents");
        let src = dir.join("empty.pdf");
        let dst = dir.join("empty_out.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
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
        doc.save(&src).unwrap();

        let anns = vec![PdfAnnotation::Ink {
            page: 0,
            points: vec![(10.0, 10.0), (50.0, 50.0)],
            stroke_width: 2.0,
            color: [0, 0, 0],
        }];
        save_annotations_to_pdf(src.to_str().unwrap(), dst.to_str().unwrap(), &[(816.0, 1056.0)], &anns)
            .expect("missing /Contents save should succeed");

        let reloaded = Document::load(&dst).unwrap();
        let pid = *reloaded.get_pages().get(&1).unwrap();
        let pd = reloaded.get_object(pid).unwrap().as_dict().unwrap();
        let ov_ref = pd.get(b"Contents").unwrap().as_reference().unwrap();
        let ov = reloaded.get_object(ov_ref).unwrap().as_stream().unwrap();
        assert!(ov.content.starts_with(b"q "), "no stray leading Q when original Contents was absent");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hit_test_matches_text_ink_highlight_image() {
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

        let img = PdfAnnotation::Image {
            page: 0,
            x: 40.0,
            y: 50.0,
            w: 120.0,
            h: 60.0,
            img_w: 1,
            img_h: 1,
            rgba: vec![0, 0, 0, 255],
        };
        assert!(hit_test(&img, 0, 100.0, 80.0, 2.0));
        assert!(!hit_test(&img, 0, 200.0, 80.0, 2.0));
    }

    #[test]
    fn resolve_box_clips_cropbox_to_mediabox_and_respects_inherited_cropbox() {
        // Case 1: CropBox extends outside MediaBox -> must be intersected with MediaBox (PDF 1.7 7.7.3.3).
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "CropBox" => vec![(-50).into(), (-20).into(), 700.into(), 850.into()],
        });
        doc.objects.insert(pages_id, Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        }));
        assert_eq!(resolve_box(&doc, page_id), [0.0, 0.0, 612.0, 792.0]);

        // Case 2: Page sets MediaBox, Parent sets inherited CropBox -> must honor inherited CropBox.
        let mut doc2 = Document::with_version("1.5");
        let pages_id2 = doc2.new_object_id();
        let page_id2 = doc2.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id2,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        });
        doc2.objects.insert(pages_id2, Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "CropBox" => vec![36.into(), 36.into(), 576.into(), 756.into()],
            "Kids" => vec![page_id2.into()],
            "Count" => 1,
        }));
        assert_eq!(resolve_box(&doc2, page_id2), [36.0, 36.0, 576.0, 756.0]);
    }

    #[test]
    fn save_annotations_guards_page_overflow_image_overflow_and_non_finite_coords() {
        let tmp = std::env::temp_dir().join("renotepad_pdf_edit_guards");
        let _ = std::fs::create_dir_all(&tmp);
        let src = tmp.join("min.pdf");
        let dst = tmp.join("out.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        });
        doc.objects.insert(pages_id, Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        }));
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(&src).unwrap();

        // 1. usize::MAX page index must not overflow page_idx + 1.
        let max_page_ann = vec![PdfAnnotation::Text {
            page: usize::MAX,
            x: 10.0,
            y: 10.0,
            text: "skip".into(),
            font_size: 12.0,
            color: [0, 0, 0],
        }];
        save_annotations_to_pdf(src.to_str().unwrap(), dst.to_str().unwrap(), &[], &max_page_ann).unwrap();

        // 2. u32::MAX x u32::MAX image must return Err without multiplying with overflow.
        let bad_img_ann = vec![PdfAnnotation::Image {
            page: 0,
            x: 10.0,
            y: 10.0,
            w: 50.0,
            h: 50.0,
            img_w: u32::MAX,
            img_h: u32::MAX,
            rgba: vec![0; 16],
        }];
        assert!(save_annotations_to_pdf(src.to_str().unwrap(), dst.to_str().unwrap(), &[], &bad_img_ann).is_err());

        // 3. Non-finite coordinates / page sizes must never write NaN or inf into the PDF stream.
        let nan_anns = vec![
            PdfAnnotation::Text { page: 0, x: f32::NAN, y: f32::INFINITY, text: "bad".into(), font_size: 12.0, color: [0, 0, 0] },
            PdfAnnotation::Ink { page: 0, points: vec![(f32::NAN, 1.0), (10.0, f32::INFINITY)], stroke_width: 2.0, color: [0, 0, 0] },
            PdfAnnotation::Highlight { page: 0, x0: f32::NAN, y0: 0.0, x1: 10.0, y1: 10.0, color: [255, 255, 0] },
        ];
        save_annotations_to_pdf(src.to_str().unwrap(), dst.to_str().unwrap(), &[(f64::NAN, f64::INFINITY)], &nan_anns).unwrap();
        let out_doc = Document::load(&dst).unwrap();
        let p_id = *out_doc.get_pages().get(&1).unwrap();
        let content = out_doc.get_page_content(p_id);
        let text = String::from_utf8_lossy(&content);
        assert!(!text.contains("NaN") && !text.contains("inf"), "unexpected non-finite stream: {text}");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
