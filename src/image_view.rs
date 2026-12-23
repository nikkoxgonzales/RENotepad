//! Built-in native image viewer (WIC for raster formats + Direct2D for SVG).
//! Zero external crate dependencies: uses Windows Imaging Component for PNG,
//! JPEG, GIF, BMP, ICO, TIFF, WebP/HEIF/AVIF (via system codecs) and Direct2D
//! ID2D1DeviceContext5::CreateSvgDocument for SVG/SVGZ.

mod editor;

pub use editor::EditCmd;

use crate::image_edit;
use crate::{dialogs, gate, muldiv, theme, wide};
use std::cell::RefCell;
use windows::core::Interface;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Posted to main window when zoom/status changes (wparam = image_view HWND).
pub const WM_IMAGE_STATUS: u32 = WM_APP + 10;
/// Posted to main window when only the pixel under the mouse changed: the app
/// updates the status bar and nothing else (no title or chrome repaint).
pub const WM_IMAGE_POS: u32 = WM_APP + 17;

const CLASS: &str = "RENotepadImageView";
const MIN_ZOOM: f64 = 0.1;
const MAX_ZOOM: f64 = 16.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageKind {
    Raster(&'static str),
    Svg,
}

impl ImageKind {
    pub fn label(self) -> &'static str {
        match self {
            ImageKind::Raster(s) => s,
            ImageKind::Svg => "SVG",
        }
    }

    pub fn is_svg(self) -> bool {
        matches!(self, ImageKind::Svg)
    }
}

pub fn detect(path: &str) -> Option<ImageKind> {
    let ext = std::path::Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some(ImageKind::Raster("PNG")),
        "jpg" | "jpeg" | "jfif" => Some(ImageKind::Raster("JPEG")),
        "gif" => Some(ImageKind::Raster("GIF")),
        "bmp" | "dib" => Some(ImageKind::Raster("BMP")),
        "ico" | "cur" => Some(ImageKind::Raster("ICO")),
        "webp" => Some(ImageKind::Raster("WebP")),
        "tif" | "tiff" => Some(ImageKind::Raster("TIFF")),
        "dds" => Some(ImageKind::Raster("DDS")),
        "wdp" | "jxr" | "hdp" => Some(ImageKind::Raster("JPEG XR")),
        "avif" => Some(ImageKind::Raster("AVIF")),
        "heic" | "heif" => Some(ImageKind::Raster("HEIF")),
        "svg" | "svgz" => Some(ImageKind::Svg),
        _ => None,
    }
}

pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    /// Premultiplied 32bpp BGRA pixels, top-down, stride = width * 4.
    pub pbgra: Vec<u8>,
    /// Bits per pixel of the file's own pixel format (0 = unknown, as for SVG).
    pub bpp: u32,
}

/// Decodes a raster image from raw bytes using Windows Imaging Component (WIC).
pub fn decode_raster(bytes: &[u8]) -> Result<DecodedImage, String> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

    if bytes.is_empty() {
        return Err(crate::i18n::tr().img_file_empty.into());
    }
    unsafe {
        let com_hr = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
        struct ComGuard(bool);
        impl Drop for ComGuard {
            fn drop(&mut self) {
                if self.0 {
                    unsafe { windows::Win32::System::Com::CoUninitialize(); }
                }
            }
        }
        let _com = ComGuard(com_hr.is_ok());
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("WIC factory failed: {e}"))?;
        let stream = factory.CreateStream().map_err(|e| format!("WIC stream failed: {e}"))?;
        stream.InitializeFromMemory(bytes).map_err(|e| format!("WIC memory init failed: {e}"))?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .map_err(|e| format!("{}{e}", crate::i18n::tr().img_bad_file_prefix))?;
        let frame = decoder.GetFrame(0).map_err(|e| format!("WIC frame failed: {e}"))?;
        let mut w = 0u32;
        let mut h = 0u32;
        frame.GetSize(&mut w, &mut h).map_err(|e| format!("WIC size failed: {e}"))?;
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return Err(format!("Unsupported image dimensions: {w}x{h}"));
        }
        let conv = factory
            .CreateFormatConverter()
            .map_err(|e| format!("WIC converter failed: {e}"))?;
        conv.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .map_err(|e| format!("WIC convert failed: {e}"))?;
        let stride = w.checked_mul(4).ok_or("Image stride overflow")?;
        let total = (stride as usize).checked_mul(h as usize).ok_or("Image size overflow")?;
        let mut pbgra = vec![0u8; total];
        conv.CopyPixels(std::ptr::null(), stride, &mut pbgra)
            .map_err(|e| format!("WIC copy failed: {e}"))?;
        // The source format's depth, for the status bar (PNG · 32-bit). Unknown stays 0.
        let bpp = (|| -> windows::core::Result<u32> {
            let fmt = frame.GetPixelFormat()?;
            let info: IWICComponentInfo = factory.CreateComponentInfo(&fmt)?;
            info.cast::<IWICPixelFormatInfo>()?.GetBitsPerPixel()
        })()
        .unwrap_or(0);
        // A camera stores the turn of the picture beside the pixels (EXIF, tag 274). WIC reads
        // it for no one: show the picture upright. Save writes upright pixels and no tag.
        let orientation = frame
            .GetMetadataQueryReader()
            .ok()
            .and_then(|q| {
                [windows::core::w!("/app1/ifd/{ushort=274}"), windows::core::w!("/ifd/{ushort=274}")].into_iter().find_map(|name| {
                    let mut v = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
                    q.GetMetadataByName(name, &mut v).ok()?;
                    u16::try_from(&v).ok()
                })
            })
            .unwrap_or(1);
        if !(2..=8).contains(&orientation) {
            return Ok(DecodedImage { width: w, height: h, pbgra, bpp });
        }
        let c = image_edit::Canvas::from_pbgra(w as i32, h as i32, pbgra).ok_or("Image size overflow")?;
        let c = match orientation {
            2 => c.flipped_h(),
            3 => c.rotated_180(),
            4 => c.flipped_v(),
            5 => c.rotated_cw().flipped_h(),
            6 => c.rotated_cw(),
            7 => c.rotated_cw().flipped_v(),
            _ => c.rotated_ccw(),
        };
        Ok(DecodedImage { width: c.w as u32, height: c.h as u32, pbgra: c.px, bpp })
    }
}

/// Writes hsl(), hsla() and rgba() colors as #rrggbb: Direct2D draws them black.
/// Ceiling: of the alpha only 0 counts ("none"); a half clear color shows solid.
fn svg_colors_to_hex(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(open) = rest.find('(') {
        let name = ["hsla", "hsl", "rgba"].into_iter().find(|n| rest[..open].ends_with(n));
        let color = name.and_then(|n| {
            let len = rest[open..].find(')')?;
            Some((n, open + len + 1, color_to_hex(n, &rest[open + 1..open + len])?))
        });
        if let Some((n, end, hex)) = color {
            out.push_str(&rest[..open - n.len()]);
            out.push_str(&hex);
            rest = &rest[end..];
        } else {
            out.push_str(&rest[..=open]);
            rest = &rest[open + 1..];
        }
    }
    out.push_str(rest);
    out
}

fn color_to_hex(name: &str, args: &str) -> Option<String> {
    let v: Vec<&str> = args.split([',', ' ', '/']).filter(|s| !s.is_empty()).collect();
    // A percent is a part of 1; a plain number is a part of `full`.
    let part = |s: &str, full: f64| match s.strip_suffix('%') {
        Some(p) => p.parse::<f64>().ok().map(|n| (n / 100.0).clamp(0.0, 1.0)),
        None => s.parse::<f64>().ok().map(|n| (n / full).clamp(0.0, 1.0)),
    };
    if !(3..=4).contains(&v.len()) {
        return None;
    }
    if v.get(3).is_some_and(|a| part(a, 1.0) == Some(0.0)) {
        return Some("none".into());
    }
    let rgb = if name == "rgba" {
        [part(v[0], 255.0)?, part(v[1], 255.0)?, part(v[2], 255.0)?]
    } else {
        let h = v[0].trim_end_matches("deg").parse::<f64>().ok()?.rem_euclid(360.0) / 30.0;
        let (s, l) = (part(v[1], 100.0)?, part(v[2], 100.0)?);
        [0.0, 8.0, 4.0].map(|n: f64| {
            let k = (n + h) % 12.0;
            l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
        })
    };
    let [r, g, b] = rgb.map(|c| (c * 255.0).round() as u8);
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// Drops @import and @charset, and the blocks of @media, @font-face and the like:
/// their rules hold only for a print, a dark page and so on.
/// Ceiling: `@media screen` is dropped too.
fn strip_css_at_rules(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let (mut depth, mut at_rule) = (0usize, false);
    for c in css.chars() {
        at_rule |= depth == 0 && c == '@';
        if !at_rule {
            out.push(c);
        }
        match c {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                at_rule &= depth > 0;
            }
            ';' => at_rule &= depth > 0,
            _ => {}
        }
    }
    out
}

/// Strip CSS `/* ... */` comments from a `<style>` block body.
fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        match rest[start + 2..].find("*/") {
            Some(end) => rest = &rest[start + 2 + end + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// Finds the closing `>` of an XML tag starting at index 0, ignoring `>` inside quotes.
fn find_tag_end(tag_start: &str) -> Option<usize> {
    let bytes = tag_start.as_bytes();
    let mut quote: Option<u8> = None;
    for (i, &b) in bytes.iter().enumerate() {
        match (quote, b) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'>') => return Some(i),
            _ => {}
        }
    }
    None
}

/// Escapes the quote character used by an enclosing XML attribute so inlined CSS
/// declarations (e.g. `font-family: "Arial"`) never break XML attribute quoting.
fn sanitize_style_for_quote(css: &str, quote: u8) -> String {
    if quote == b'"' {
        css.replace('"', "'")
    } else {
        css.replace('\'', "\"")
    }
}

/// Finds an XML attribute value by exact name (must be preceded by whitespace) inside a single open tag.
fn find_tag_attr_span(tag: &str, name: &str) -> Option<(usize, usize)> {
    let bytes = tag.as_bytes();
    let name_b = name.as_bytes();
    let mut i = 1; // skip leading '<'
    // Skip tag name.
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/' {
        i += 1;
    }
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'>' || bytes[i] == b'/' {
            break;
        }
        let attr_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let attr_name = &bytes[attr_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                let val_start = i + 1;
                let Some(rel_end) = tag[val_start..].find(q as char) else {
                    break;
                };
                let val_end = val_start + rel_end;
                if attr_name == name_b {
                    return Some((val_start, val_end));
                }
                i = val_end + 1;
                continue;
            }
            // Unquoted attribute value: skip until whitespace or tag end.
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                i += 1;
            }
        }
    }
    None
}

/// Lightweight CSS class inliner for Direct2D SVG (which ignores `<style>` blocks).
/// Extracts simple `.cls { decls }` rules across all `<style>` blocks and merges them
/// into matching `class="cls"` tags without creating duplicate `style="..."` attributes.
pub fn inline_svg_styles(svg: &str) -> String {
    let mut rules: Vec<(String, String)> = Vec::new();
    let mut scan = svg;
    while let Some(s_start) = scan.find("<style") {
        let after_tag = &scan[s_start + 6..];
        let Some(open_rel) = after_tag.find('>') else { break };
        let body_start = s_start + 6 + open_rel + 1;
        let Some(end_rel) = scan[body_start..].find("</style>") else { break };
        let css = strip_css_at_rules(&strip_css_comments(&scan[body_start..body_start + end_rel]).replace("<![CDATA[", "").replace("]]>", ""));
        for block in css.split('}') {
            let Some((sel, body)) = block.split_once('{') else { continue };
            let decls = body.trim().replace("!important", "");
            if decls.is_empty() {
                continue;
            }
            for s in sel.split(',') {
                let s = s.trim();
                if let Some(cls) = s.strip_prefix('.') {
                    if !cls.is_empty() && !cls.contains(char::is_whitespace) {
                        rules.push((cls.to_string(), decls.trim().to_string()));
                    }
                }
            }
        }
        scan = &scan[body_start + end_rel + 8..];
    }
    if rules.is_empty() {
        return svg.to_string();
    }

    let mut out = String::with_capacity(svg.len() + 256);
    let mut rest = svg;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let after_lt = &rest[lt..];
        let section = [("<!--", "-->"), ("<![CDATA[", "]]>")].into_iter().find(|(open, _)| after_lt.starts_with(open));
        if let Some((_, close)) = section {
            let end = after_lt.find(close).map_or(after_lt.len(), |n| n + 3);
            out.push_str(&after_lt[..end]);
            rest = &after_lt[end..];
            continue;
        }
        let Some(gt) = find_tag_end(after_lt) else {
            out.push_str(after_lt);
            return out;
        };
        let tag = &after_lt[..=gt];
        if let Some((cs, ce)) = find_tag_attr_span(tag, "class") {
            let cls_list = &tag[cs..ce];
            let mut merged = String::new();
            for cls in cls_list.split_whitespace() {
                for (k, v) in &rules {
                    if k == cls {
                        if !merged.is_empty() && !merged.ends_with(';') {
                            merged.push(';');
                        }
                        merged.push_str(v);
                    }
                }
            }
            if !merged.is_empty() {
                if let Some((ss, se)) = find_tag_attr_span(tag, "style") {
                    // Merge into existing style attribute (class rules first so inline style wins).
                    let quote = tag.as_bytes()[ss - 1];
                    let safe_merged = sanitize_style_for_quote(&merged, quote);
                    out.push_str(&tag[..ss]);
                    out.push_str(&safe_merged);
                    let existing = tag[ss..se].trim();
                    if !existing.is_empty() {
                        if !safe_merged.ends_with(';') {
                            out.push(';');
                        }
                        out.push_str(existing);
                    }
                    out.push_str(&tag[se..]);
                } else {
                    // Insert right after the closing quote of class="...".
                    let safe_merged = sanitize_style_for_quote(&merged, b'"');
                    let insert_at = ce + 1;
                    out.push_str(&tag[..insert_at]);
                    out.push_str(" style=\"");
                    out.push_str(&safe_merged);
                    out.push('"');
                    out.push_str(&tag[insert_at..]);
                }
                rest = &after_lt[gt + 1..];
                continue;
            }
        }
        out.push_str(tag);
        rest = &after_lt[gt + 1..];
    }
    out.push_str(rest);
    out
}

/// Extracts intrinsic (width, height) from the root `<svg>` open tag attributes or viewBox.
fn parse_svg_size(svg: &str) -> (f32, f32) {
    let root_tag = (|| {
        let mut scan = svg;
        while let Some(pos) = scan.find("<svg") {
            let after = &scan[pos + 4..];
            if after.starts_with(|c: char| c.is_ascii_whitespace() || c == '>') {
                let end = find_tag_end(&scan[pos..])?;
                return Some(&scan[pos..=pos + end]);
            }
            scan = after;
        }
        None
    })()
    .unwrap_or_else(|| svg.get(..svg.len().min(2048)).unwrap_or(svg));

    let parse_attr = |name: &str| -> Option<f32> {
        let (s, e) = find_tag_attr_span(root_tag, name)?;
        let val = root_tag[s..e].trim();
        if val.ends_with('%') {
            return None;
        }
        let num: String = val.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        num.parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0)
    };
    if let (Some(w), Some(h)) = (parse_attr("width"), parse_attr("height")) {
        return (w, h);
    }
    if let Some((s, e)) = find_tag_attr_span(root_tag, "viewBox") {
        let val = &root_tag[s..e];
        let nums: Vec<f32> = val
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|s| s.parse::<f32>().ok())
            .collect();
        if nums.len() == 4
            && nums[2].is_finite()
            && nums[3].is_finite()
            && nums[2] > 0.0
            && nums[3] > 0.0
        {
            return (nums[2], nums[3]);
        }
    }
    (512.0, 512.0)
}

struct SvgD2dContext {
    _d3d_dev: windows::Win32::Graphics::Direct3D11::ID3D11Device,
    _factory: windows::Win32::Graphics::Direct2D::ID2D1Factory1,
    _d2d_dev: windows::Win32::Graphics::Direct2D::ID2D1Device,
    dc5: windows::Win32::Graphics::Direct2D::ID2D1DeviceContext5,
}

impl SvgD2dContext {
    fn new() -> Result<Self, String> {
        use windows::Win32::Graphics::Direct2D::*;
        use windows::Win32::Graphics::Direct3D::*;
        use windows::Win32::Graphics::Direct3D11::*;
        use windows::Win32::Graphics::Dxgi::*;

        unsafe {
            let mut d3d_dev: Option<ID3D11Device> = None;
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
            // WARP avoids ~170ms cold hardware GPU device init for one-shot SVG rasterization.
            let hr = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                windows::Win32::Foundation::HMODULE::default(),
                flags,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d_dev),
                None,
                None,
            );
            if hr.is_err() || d3d_dev.is_none() {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    windows::Win32::Foundation::HMODULE::default(),
                    flags,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut d3d_dev),
                    None,
                    None,
                )
                .map_err(|e| format!("D3D11 init failed: {e}"))?;
            }
            let d3d_dev = d3d_dev.ok_or("No D3D11 device")?;
            let dxgi: IDXGIDevice = d3d_dev.cast().map_err(|e| format!("DXGI cast failed: {e}"))?;
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("D2D1 factory failed: {e}"))?;
            let d2d_dev =
                factory.CreateDevice(&dxgi).map_err(|e| format!("D2D1 device failed: {e}"))?;
            let dc = d2d_dev
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| format!("D2D1 context failed: {e}"))?;
            let dc5: ID2D1DeviceContext5 = dc
                .cast()
                .map_err(|e| format!("Direct2D SVG requires Windows 10 1703+: {e}"))?;
            Ok(Self { _d3d_dev: d3d_dev, _factory: factory, _d2d_dev: d2d_dev, dc5 })
        }
    }
}

thread_local! {
    static SVG_D2D: RefCell<Option<SvgD2dContext>> = const { RefCell::new(None) };
}

fn render_svg_with_dc(
    dc5: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext5,
    processed: &[u8],
    raw_w: f32,
    raw_h: f32,
    scale: f32,
    w: u32,
    h: u32,
) -> Result<DecodedImage, String> {
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::UI::Shell::SHCreateMemStream;

    unsafe {
        let stream = SHCreateMemStream(Some(processed)).ok_or("SHCreateMemStream failed")?;
        let viewport = D2D_SIZE_F { width: raw_w, height: raw_h };
        let svg_doc = dc5
            .CreateSvgDocument(&stream, viewport)
            .map_err(|e| format!("SVG parse failed: {e}"))?;

        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0 * scale,
            dpiY: 96.0 * scale,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        let target = dc5
            .CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &props)
            .map_err(|e| format!("D2D1 target bitmap failed: {e}"))?;
        dc5.SetTarget(&target);
        dc5.BeginDraw();
        dc5.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        dc5.SetDpi(96.0 * scale, 96.0 * scale);
        dc5.DrawSvgDocument(&svg_doc);
        let end_res = dc5.EndDraw(None, None);
        dc5.SetTarget(None);
        end_res.map_err(|e| format!("D2D1 EndDraw failed: {e}"))?;

        let staging_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: props.pixelFormat,
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        let staging = dc5
            .CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &staging_props)
            .map_err(|e| format!("D2D1 staging bitmap failed: {e}"))?;
        staging
            .CopyFromBitmap(None, &target, None)
            .map_err(|e| format!("CopyFromBitmap failed: {e}"))?;
        let mapped = staging
            .Map(D2D1_MAP_OPTIONS_READ)
            .map_err(|e| format!("Bitmap Map failed: {e}"))?;
        let mut pbgra = vec![0u8; (w as usize) * (h as usize) * 4];
        let row_bytes = (w as usize) * 4;
        for y in 0..h as usize {
            let src = std::slice::from_raw_parts(mapped.bits.add(y * mapped.pitch as usize), row_bytes);
            pbgra[y * row_bytes..(y + 1) * row_bytes].copy_from_slice(src);
        }
        let _ = staging.Unmap();
        Ok(DecodedImage { width: w, height: h, pbgra, bpp: 0 })
    }
}

/// Renders an SVG (or SVGZ) using Direct2D ID2D1DeviceContext5::CreateSvgDocument.
pub fn decode_svg(bytes: &[u8]) -> Result<DecodedImage, String> {
    if bytes.is_empty() {
        return Err("Empty SVG file.".into());
    }

    // Preprocess UTF-8 SVG text (skip for gzip-compressed .svgz).
    let is_gzip = bytes.len() >= 2 && bytes[0] == 0x1F && bytes[1] == 0x8B;
    let (processed, (raw_w, raw_h)) = if !is_gzip {
        if let Ok(text) = std::str::from_utf8(bytes) {
            let sz = parse_svg_size(text);
            let inlined = svg_colors_to_hex(&inline_svg_styles(text));
            (inlined.into_bytes(), sz)
        } else {
            (bytes.to_vec(), (512.0, 512.0))
        }
    } else {
        (bytes.to_vec(), (512.0, 512.0))
    };

    // Target crisp render dimensions (cap at 2048px, upscale tiny icons to >= 256px).
    let longest = raw_w.max(raw_h).max(1.0);
    let scale = if longest > 2048.0 {
        2048.0 / longest
    } else if longest < 256.0 {
        (256.0 / longest).min(4.0)
    } else {
        1.0
    };
    let w = (raw_w * scale).round().clamp(1.0, 2048.0) as u32;
    let h = (raw_h * scale).round().clamp(1.0, 2048.0) as u32;

    SVG_D2D.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.is_none() {
            *guard = Some(SvgD2dContext::new()?);
        }
        let res = render_svg_with_dc(&guard.as_ref().unwrap().dc5, &processed, raw_w, raw_h, scale, w, h);
        if res.is_ok() {
            return res;
        }
        // Retry once with a fresh D2D context in case of device loss.
        *guard = None;
        let fresh = SvgD2dContext::new()?;
        let retry = render_svg_with_dc(&fresh.dc5, &processed, raw_w, raw_h, scale, w, h);
        *guard = Some(fresh);
        retry
    })
}

/// Formats a read-only hex + ASCII dump for inspecting raster/binary files.
pub fn format_hex(bytes: &[u8], max_bytes: usize) -> String {
    format_hex_with_total(bytes, bytes.len() as u64, max_bytes)
}

pub fn format_hex_with_total(bytes: &[u8], total_len: u64, max_bytes: usize) -> String {
    let show = bytes.len().min(max_bytes);
    let lines = show.div_ceil(16);
    let mut out = String::with_capacity(lines * 80 + 128);
    for offset in (0..show).step_by(16) {
        let chunk = &bytes[offset..(offset + 16).min(show)];
        use std::fmt::Write;
        let _ = write!(out, "{offset:08X}  ");
        for i in 0..16 {
            if i == 8 {
                out.push(' ');
            }
            if i < chunk.len() {
                let _ = write!(out, "{:02X} ", chunk[i]);
            } else {
                out.push_str("   ");
            }
        }
        out.push_str(" |");
        for &b in chunk {
            let ch = if (0x20..=0x7E).contains(&b) { b as char } else { '.' };
            out.push(ch);
        }
        out.push_str("|\r\n");
    }
    if total_len > show as u64 {
        use std::fmt::Write;
        let _ = write!(
            out,
            "\r\n-- {} --\r\n",
            crate::i18n::tr().hex_showing.replace("{shown}", &gate::format_size(show as u64)).replace("{total}", &gate::format_size(total_len)).replace("{bytes}", &total_len.to_string())
        );
    }
    out
}

// ------------------------------------------------------------ Win32 child view

/// Cached full-window double-buffer for image painting: memory DC +
/// compatible bitmap, rebuilt only when the client size changes. The frame
/// brush is cached by border color like checker_brush. On OOM partial
/// failure every handle made so far is freed.
struct ImageBackBuffer {
    mem_dc: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    w: i32,
    h: i32,
}

impl ImageBackBuffer {
    const fn empty() -> Self {
        Self {
            mem_dc: std::ptr::null_mut(),
            bmp: std::ptr::null_mut(),
            old_bmp: std::ptr::null_mut(),
            w: 0,
            h: 0,
        }
    }

    unsafe fn ensure(&mut self, dc: HDC, w: i32, h: i32) -> HDC {
        if self.mem_dc.is_null() || self.w != w || self.h != h {
            self.release();
            let mem = CreateCompatibleDC(dc);
            if mem.is_null() {
                return std::ptr::null_mut();
            }
            let bmp = CreateCompatibleBitmap(dc, w, h);
            if bmp.is_null() {
                DeleteDC(mem);
                return std::ptr::null_mut();
            }
            let old_bmp = SelectObject(mem, bmp);
            self.mem_dc = mem;
            self.bmp = bmp;
            self.old_bmp = old_bmp;
            self.w = w;
            self.h = h;
        }
        self.mem_dc
    }

    unsafe fn release(&mut self) {
        if !self.mem_dc.is_null() {
            if !self.old_bmp.is_null() {
                SelectObject(self.mem_dc, self.old_bmp);
                self.old_bmp = std::ptr::null_mut();
            }
            if !self.bmp.is_null() {
                DeleteObject(self.bmp);
                self.bmp = std::ptr::null_mut();
            }
            DeleteDC(self.mem_dc);
            self.mem_dc = std::ptr::null_mut();
        } else if !self.bmp.is_null() {
            DeleteObject(self.bmp);
            self.bmp = std::ptr::null_mut();
        }
        self.w = 0;
        self.h = 0;
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.mem_dc.is_null() && self.bmp.is_null()
    }
}

impl Drop for ImageBackBuffer {
    fn drop(&mut self) {
        unsafe { self.release() };
    }
}

struct State {
    parent: HWND,
    /// The screen copy of the pixels (a DIB section) and its bits.
    bitmap: HBITMAP,
    bits: *mut u8,
    img_w: i32,
    img_h: i32,
    format_label: &'static str,
    file_size: u64,
    /// The pixels came from a file on disk (false for New image and an image from the clipboard).
    has_file: bool,
    /// Bits per pixel of the source format (0 = unknown).
    bpp: u32,
    /// The image pixel under the mouse, when the mouse is over the image.
    cursor: Option<(i32, i32)>,
    zoom: f64,
    fit: bool,
    pan_x: f64,
    pan_y: f64,
    dragging: bool,
    drag_x: i32,
    drag_y: i32,
    error: Option<String>,
    checker_brush: HBRUSH,
    checker_dark: bool,
    checker_dpi: u32,
    back_buf: ImageBackBuffer,
    frame_brush: HBRUSH,
    frame_brush_color: u32,
    /// The Paint-style editor; None when the image did not decode.
    ed: Option<Box<editor::EditState>>,
}

/// A top-down 32bpp DIB section and its bits.
unsafe fn make_dib(w: i32, h: i32) -> (HBITMAP, *mut u8) {
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h; // top-down
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let hbmp = CreateDIBSection(std::ptr::null_mut(), &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
    if hbmp.is_null() || bits.is_null() {
        if !hbmp.is_null() {
            DeleteObject(hbmp);
        }
        return (std::ptr::null_mut(), std::ptr::null_mut());
    }
    (hbmp, bits.cast())
}

/// Copies the editor's visible image (its layers composited) to the screen DIB:
/// `r` only, or all of it (and a new DIB) when None or when the image size changed.
unsafe fn sync(st: &mut State, r: Option<image_edit::Rect>) {
    let State { ed, bitmap, bits, img_w, img_h, .. } = st;
    let Some(es) = ed.as_ref() else { return };
    let e = &es.editor;
    let c = &e.canvas;
    let mut r = r.unwrap_or(c.bounds());
    if bitmap.is_null() || bits.is_null() || c.w != *img_w || c.h != *img_h {
        if !bitmap.is_null() {
            DeleteObject(*bitmap);
        }
        let (b, p) = make_dib(c.w, c.h);
        *bitmap = b;
        *bits = p;
        *img_w = c.w;
        *img_h = c.h;
        r = c.bounds();
    }
    if bits.is_null() {
        return;
    }
    let dst = std::slice::from_raw_parts_mut(*bits, c.px.len());
    e.render_into(r, dst);
}

/// Tells the app that the status (zoom, size, modified) changed.
unsafe fn notify(hwnd: HWND, st: &State) {
    PostMessageW(st.parent, WM_IMAGE_STATUS, hwnd as WPARAM, 0);
}

unsafe fn make_checker_brush(dark: bool, dpi: u32) -> HBRUSH {
    let tile = muldiv(8, dpi as i32, 96).max(4);
    let dim = tile * 2;
    let c1 = if dark { theme::rgb(46, 46, 50) } else { theme::rgb(232, 232, 234) };
    let c2 = if dark { theme::rgb(34, 34, 38) } else { theme::rgb(252, 252, 252) };
    let to_bgra = |c: u32| -> u32 {
        let r = c & 0xFF;
        let g = (c >> 8) & 0xFF;
        let b = (c >> 16) & 0xFF;
        0xFF00_0000 | (r << 16) | (g << 8) | b
    };
    let p1 = to_bgra(c1);
    let p2 = to_bgra(c2);
    let (hbmp, bits) = make_dib(dim, dim);
    if hbmp.is_null() {
        return std::ptr::null_mut();
    }
    let slice = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (dim * dim) as usize);
    for y in 0..dim {
        let ry = (y >= tile) as i32;
        for x in 0..dim {
            let rx = (x >= tile) as i32;
            slice[(y * dim + x) as usize] = if (rx ^ ry) == 0 { p1 } else { p2 };
        }
    }
    let brush = CreatePatternBrush(hbmp);
    DeleteObject(hbmp);
    brush
}

fn ensure_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let cls = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: dialogs::hinstance(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
    });
}

/// Creates a hidden image view child window from raw image bytes. A decoded
/// image gets the Paint-style editor; `path` decides whether erased pixels are
/// transparent.
pub fn create(parent: HWND, kind: ImageKind, bytes: &[u8], path: &str) -> HWND {
    let decoded = match kind {
        ImageKind::Raster(_) => decode_raster(bytes),
        ImageKind::Svg => decode_svg(bytes),
    };
    build(parent, decoded, path, kind.label(), Some(bytes.len() as u64), None)
}

/// A new image tab's view: a `w` x `h` canvas, white or transparent, that is not on disk yet.
pub fn create_blank(parent: HWND, w: i32, h: i32, transparent: bool) -> HWND {
    if !image_edit::size_ok(w, h) {
        return std::ptr::null_mut();
    }
    let c = blank_canvas(w, h, transparent);
    let img = DecodedImage { width: w as u32, height: h as u32, pbgra: c.px, bpp: 32 };
    build(parent, Ok(img), "", "PNG", None, Some(transparent))
}

/// The pixels of a new image: opaque white, or transparent.
pub fn blank_canvas(w: i32, h: i32, transparent: bool) -> image_edit::Canvas {
    image_edit::Canvas::new(w, h, if transparent { [0u8; 4] } else { [255u8; 4] })
}

/// A new image tab's view with the pixels of `c` (an image from the clipboard).
/// Its editor counts as modified: closing the tab asks to save it.
pub fn create_from_canvas(parent: HWND, c: image_edit::Canvas) -> HWND {
    let img = DecodedImage { width: c.w as u32, height: c.h as u32, pbgra: c.px, bpp: 32 };
    let hwnd = build(parent, Ok(img), "", "PNG", None, Some(true));
    unsafe {
        if let Some(es) = state(hwnd).and_then(|st| st.ed.as_deref_mut()) {
            es.editor.mark_unsaved();
        }
    }
    hwnd
}

/// Builds the view. `file_size` None: the image is not on disk. `transparent`
/// Some: the erase color of a new image (else it follows the path's format).
fn build(parent: HWND, decoded: Result<DecodedImage, String>, path: &str, label: &'static str, file_size: Option<u64>, transparent: Option<bool>) -> HWND {
    ensure_class();
    let mut bpp = 0;
    let (bitmap, bits, img_w, img_h, error, ed) = match decoded {
        Ok(img) => {
            bpp = img.bpp;
            let (w, h) = (img.width as i32, img.height as i32);
            let (bmp, bits) = unsafe { make_dib(w, h) };
            if !bits.is_null() {
                unsafe { std::ptr::copy_nonoverlapping(img.pbgra.as_ptr(), bits, img.pbgra.len()) };
            }
            let ed = image_edit::Canvas::from_pbgra(w, h, img.pbgra).map(|c| {
                let mut es = Box::new(editor::EditState::new(c, path));
                if let Some(t) = transparent {
                    es.editor.transparent_bg = t;
                }
                es
            });
            (bmp, bits, w, h, None, ed)
        }
        Err(e) => (std::ptr::null_mut(), std::ptr::null_mut(), 0, 0, Some(e), None),
    };
    let st = Box::new(State {
        parent,
        bitmap,
        bits,
        img_w,
        img_h,
        format_label: label,
        file_size: file_size.unwrap_or(0),
        has_file: file_size.is_some(),
        bpp,
        cursor: None,
        zoom: 1.0,
        fit: true,
        pan_x: 0.0,
        pan_y: 0.0,
        dragging: false,
        drag_x: 0,
        drag_y: 0,
        error,
        checker_brush: std::ptr::null_mut(),
        checker_dark: false,
        checker_dpi: 0,
        back_buf: ImageBackBuffer::empty(),
        frame_brush: std::ptr::null_mut(),
        frame_brush_color: 0,
        ed,
    });
    let cls = wide(CLASS);
    unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN | WS_TABSTOP,
            0,
            0,
            0,
            0,
            parent,
            std::ptr::null_mut(),
            dialogs::hinstance(),
            Box::into_raw(st).cast(),
        )
    }
}

fn effective_zoom(st: &State, view_w: i32, view_h: i32, pad: i32) -> f64 {
    if st.img_w <= 0 || st.img_h <= 0 {
        return 1.0;
    }
    if !st.fit {
        return st.zoom;
    }
    let avail_w = (view_w - 2 * pad).max(1) as f64;
    let avail_h = (view_h - 2 * pad).max(1) as f64;
    let sx = avail_w / st.img_w as f64;
    let sy = avail_h / st.img_h as f64;
    sx.min(sy).clamp(MIN_ZOOM, 1.0)
}

/// Where the image is drawn: the area under the ribbon, the zoom and the image rectangle.
#[derive(Clone, Copy, Debug)]
struct Geom {
    top: i32,
    w: i32,
    h: i32,
    z: f64,
    dx: i32,
    dy: i32,
    dw: i32,
    dh: i32,
}

impl Geom {
    /// The image pixel under a client point (may be outside the image).
    fn to_img(self, x: i32, y: i32) -> (i32, i32) {
        (((x - self.dx) as f64 / self.z).floor() as i32, ((y - self.dy) as f64 / self.z).floor() as i32)
    }

    /// The client point of an image pixel's top-left corner.
    fn to_client(self, x: i32, y: i32) -> (i32, i32) {
        (self.dx + (x as f64 * self.z).round() as i32, self.dy + (y as f64 * self.z).round() as i32)
    }

    fn rect_to_client(self, r: image_edit::Rect) -> RECT {
        let (l, t) = self.to_client(r.x, r.y);
        let (rr, b) = self.to_client(r.right(), r.bottom());
        RECT { left: l, top: t, right: rr.max(l + 1), bottom: b.max(t + 1) }
    }
}

unsafe fn geom(hwnd: HWND, st: &State) -> Geom {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let dpi = GetDpiForWindow(hwnd).max(96);
    let top = if st.ed.is_some() { muldiv(editor::RIBBON_H, dpi as i32, 96) } else { 0 };
    let w = rc.right - rc.left - editor::panel_width(st, rc.right - rc.left, dpi);
    let h = (rc.bottom - rc.top - top).max(0);
    let z = effective_zoom(st, w, h, muldiv(24, dpi as i32, 96));
    let dw = ((st.img_w as f64) * z).round().max(1.0) as i32;
    let dh = ((st.img_h as f64) * z).round().max(1.0) as i32;
    let dx = ((w - dw) as f64 / 2.0 + st.pan_x).round() as i32;
    let dy = top + ((h - dh) as f64 / 2.0 + st.pan_y).round() as i32;
    Geom { top, w, h, z, dx, dy, dw, dh }
}

unsafe fn state<'a>(hwnd: HWND) -> Option<&'a mut State> {
    if hwnd.is_null() {
        return None;
    }
    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State).as_mut()
}

/// Zooms to `next` keeping the image point under the client point (x, y) in place.
unsafe fn zoom_at(hwnd: HWND, st: &mut State, next: f64, x: i32, y: i32) {
    let g = geom(hwnd, st);
    let next = next.clamp(MIN_ZOOM, MAX_ZOOM);
    let ratio = next / g.z;
    let cx = x as f64 - g.w as f64 / 2.0;
    let cy = y as f64 - (g.top as f64 + g.h as f64 / 2.0);
    st.pan_x = cx - (cx - st.pan_x) * ratio;
    st.pan_y = cy - (cy - st.pan_y) * ratio;
    set_zoom(hwnd, st, next, false);
}

pub fn zoom_in(hwnd: HWND) {
    unsafe {
        if let Some(st) = state(hwnd) {
            let z = geom(hwnd, st).z;
            set_zoom(hwnd, st, z * 1.25, false);
        }
    }
}

pub fn zoom_out(hwnd: HWND) {
    unsafe {
        if let Some(st) = state(hwnd) {
            let z = geom(hwnd, st).z;
            set_zoom(hwnd, st, z / 1.25, false);
        }
    }
}

pub fn zoom_fit_toggle(hwnd: HWND) {
    unsafe {
        if let Some(st) = state(hwnd) {
            let fit = !st.fit;
            set_zoom(hwnd, st, 1.0, fit);
        }
    }
}

pub fn retheme(hwnd: HWND) {
    unsafe {
        if let Some(st) = state(hwnd) {
            if !st.checker_brush.is_null() {
                DeleteObject(st.checker_brush);
                st.checker_brush = std::ptr::null_mut();
            }
            if !st.frame_brush.is_null() {
                DeleteObject(st.frame_brush);
                st.frame_brush = std::ptr::null_mut();
            }
            st.frame_brush_color = 0;
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

/// What the status bar shows for an image tab: the inputs of `status_segments`.
#[derive(Clone, Debug, Default)]
pub struct ImageStatus<'a> {
    pub w: i32,
    pub h: i32,
    /// The image pixel under the mouse.
    pub cursor: Option<(i32, i32)>,
    /// The selection being dragged (shown before the pixel) or the selection (shown after it).
    pub drag: Option<(i32, i32)>,
    pub sel: Option<(i32, i32)>,
    /// (active layer name, layer count, tool label); None when the image has no editor.
    pub layer: Option<(&'a str, usize, String)>,
    pub zoom_pct: i32,
    /// None: not on disk.
    pub file_size: Option<u64>,
    pub format: &'a str,
    pub bpp: u32,
    pub error: Option<&'a str>,
}

/// The six status segments of an image tab (pure).
pub fn status_segments(t: &crate::i18n::Strings, s: &ImageStatus) -> crate::status::Segments {
    let size = |w: i32, h: i32| t.status_size_px.replace("{w}", &w.to_string()).replace("{h}", &h.to_string());
    let sel = |(w, h): (i32, i32)| t.status_sel_px.replace("{w}", &w.to_string()).replace("{h}", &h.to_string());
    let has_image = s.w > 0 && s.h > 0;
    let pos = if !has_image {
        String::new()
    } else if let Some(d) = s.drag {
        sel(d)
    } else if let Some((x, y)) = s.cursor {
        t.status_cursor_px.replace("{x}", &x.to_string()).replace("{y}", &y.to_string())
    } else if let Some(d) = s.sel {
        sel(d)
    } else {
        size(s.w, s.h)
    };
    let message = match (&s.layer, s.error) {
        (_, Some(e)) => e.to_string(),
        (Some((name, n, tool)), None) if *n > 1 => format!("{name} {} · {tool}", t.status_layers_count.replace("{n}", &n.to_string())),
        (Some((name, _, tool)), None) => format!("{name} · {tool}"),
        (None, None) => String::new(),
    };
    crate::status::Segments {
        pos,
        chars: if has_image { size(s.w, s.h) } else { String::new() },
        message: Some(message),
        zoom: if has_image { format!("{}%", s.zoom_pct) } else { String::new() },
        eol: s.file_size.map_or_else(|| t.status_unsaved.to_string(), crate::status::format_bytes),
        encoding: if s.bpp > 0 { format!("{} · {}-bit", s.format, s.bpp) } else { s.format.to_string() },
        pos_click: false,
        zoom_click: has_image,
    }
}

/// The status bar segments of the image view `hwnd`.
pub fn segments(hwnd: HWND) -> crate::status::Segments {
    unsafe {
        let Some(st) = state(hwnd) else { return Default::default() };
        let g = geom(hwnd, st);
        let es = st.ed.as_deref();
        let layer = es.map(|e| {
            let ed = &e.editor;
            let name = ed.layers().get(ed.active_layer()).map_or("", |l| l.name.as_str());
            (name, ed.layer_count(), e.tool_label())
        });
        let s = ImageStatus {
            w: st.img_w,
            h: st.img_h,
            cursor: st.cursor,
            drag: es.filter(|e| e.dragging()).and_then(|e| e.sel_size()),
            sel: es.and_then(|e| e.sel_size()),
            layer,
            zoom_pct: (g.z * 100.0).round() as i32,
            file_size: st.has_file.then_some(st.file_size),
            format: st.format_label,
            bpp: st.bpp,
            error: st.error.as_deref(),
        };
        status_segments(crate::i18n::tr(), &s)
    }
}

/// The facts of File > Properties for an image tab.
pub struct Info {
    pub w: i32,
    pub h: i32,
    pub format: &'static str,
    pub bpp: u32,
    pub layers: usize,
}

pub fn info(hwnd: HWND) -> Option<Info> {
    unsafe {
        let st = state(hwnd)?;
        Some(Info { w: st.img_w, h: st.img_h, format: st.format_label, bpp: st.bpp, layers: st.ed.as_ref().map_or(1, |e| e.editor.layer_count()) })
    }
}

/// View > Fit to window.
pub fn zoom_fit(hwnd: HWND) {
    unsafe {
        if let Some(st) = state(hwnd) {
            set_zoom(hwnd, st, 1.0, true);
        }
    }
}

/// View > Restore default zoom: 100 %, centered.
pub fn zoom_actual(hwnd: HWND) {
    unsafe {
        if let Some(st) = state(hwnd) {
            st.pan_x = 0.0;
            st.pan_y = 0.0;
            set_zoom(hwnd, st, 1.0, false);
        }
    }
}

/// True when the view fits the image to the window.
pub fn is_fit(hwnd: HWND) -> bool {
    unsafe { state(hwnd).is_some_and(|st| st.fit) }
}

pub fn layers_open(hwnd: HWND) -> bool {
    unsafe { state(hwnd).is_some_and(|st| st.ed.is_some() && editor::layers_open(st)) }
}

/// View > Layers panel: opens or closes the panel.
pub fn toggle_layers(hwnd: HWND) {
    unsafe {
        if let Some(st) = state(hwnd).filter(|st| st.ed.is_some()) {
            let open = !editor::layers_open(st);
            editor::set_layers_open(hwnd, st, open);
        }
    }
}

pub fn can_paste_as_layer(hwnd: HWND) -> bool {
    unsafe { state(hwnd).is_some_and(|st| st.ed.is_some() && editor::can_paste_as_layer(st)) }
}

/// Edit > Paste as new layer.
pub fn paste_as_layer(hwnd: HWND) -> bool {
    unsafe { state(hwnd).filter(|st| st.ed.is_some()).is_some_and(|st| editor::paste_as_layer(hwnd, st)) }
}

/// The Resize dialog of the editor (File > Properties > Resize).
pub fn resize(hwnd: HWND) {
    unsafe {
        if let Some(st) = state(hwnd).filter(|st| st.ed.is_some()) {
            editor::resize_with_dialog(hwnd, st);
        }
    }
}

/// Edit > Clear canvas (the active layer).
pub fn clear_canvas(hwnd: HWND) -> bool {
    unsafe { state(hwnd).filter(|st| st.ed.is_some()).is_some_and(|st| editor::clear_canvas(hwnd, st)) }
}

/// True when the image has edits that are not saved.
pub fn is_modified(hwnd: HWND) -> bool {
    unsafe { state(hwnd).and_then(|st| st.ed.as_ref()).is_some_and(|e| e.editor.is_modified() || editor::pending(e)) }
}

/// The picture is not what is on disk (another program changed the file and the
/// user keeps this one): it counts as an edit until the next Save.
pub fn mark_unsaved(hwnd: HWND) {
    unsafe {
        if let Some(st) = state(hwnd) {
            if let Some(es) = st.ed.as_deref_mut() {
                es.editor.mark_unsaved();
            }
            notify(hwnd, st);
        }
    }
}

/// Can the Edit menu command run now?
pub fn can(hwnd: HWND, cmd: EditCmd) -> bool {
    unsafe { state(hwnd).is_some_and(|st| st.ed.is_some() && editor::can(st, cmd)) }
}

/// Runs an Edit menu command on the image. False when there is no editor.
pub fn command(hwnd: HWND, cmd: EditCmd) -> bool {
    unsafe {
        match state(hwnd) {
            Some(st) if st.ed.is_some() => editor::command(hwnd, st, cmd),
            _ => false,
        }
    }
}

/// Saves the edited image to `path` (PNG, JPEG or BMP by its extension),
/// through a temp file in the same folder.
pub fn save(hwnd: HWND, path: &str) -> Result<(), String> {
    unsafe {
        let st = state(hwnd).filter(|s| s.ed.is_some()).ok_or_else(|| crate::i18n::tr().img_nothing_to_save.to_string())?;
        let fmt = image_edit::format_for_path(path).ok_or_else(|| format!("{path}: PNG, JPEG or BMP"))?;
        editor::settle(hwnd, st);
        let es = st.ed.as_deref_mut().expect("editor");
        image_edit::save_atomic(&es.editor.flatten(), path, fmt)?;
        es.editor.mark_saved();
        es.editor.transparent_bg = editor::transparent_for(path);
        st.format_label = match fmt {
            image_edit::SaveFormat::Png => "PNG",
            image_edit::SaveFormat::Jpeg => "JPEG",
            image_edit::SaveFormat::Bmp => "BMP",
        };
        st.file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        st.has_file = true;
        st.bpp = match fmt {
            image_edit::SaveFormat::Png => 32,
            image_edit::SaveFormat::Jpeg | image_edit::SaveFormat::Bmp => 24,
        };
        sync(st, None);
        InvalidateRect(hwnd, std::ptr::null(), 0);
        notify(hwnd, st);
        Ok(())
    }
}

/// True when the view holds a decoded, editable image.
pub fn is_editable(hwnd: HWND) -> bool {
    unsafe { state(hwnd).is_some_and(|st| st.ed.is_some()) }
}

unsafe fn paint(hwnd: HWND, st: &mut State) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 {
        EndPaint(hwnd, &ps);
        return;
    }

    let dpi = GetDpiForWindow(hwnd).max(96);
    let s = |v: i32| muldiv(v, dpi as i32, 96);
    let dark = theme::is_dark();
    let p = theme::palette();

    let mem = st.back_buf.ensure(dc, w, h);
    if mem.is_null() {
        EndPaint(hwnd, &ps);
        return;
    }

    let bg = if dark { theme::EDIT_BG } else { theme::rgb(248, 248, 248) };
    theme::fill(mem, &rc, bg);

    if !st.bitmap.is_null() && st.img_w > 0 && st.img_h > 0 {
        let g = geom(hwnd, st);
        let (dx, dy, dw, dh) = (g.dx, g.dy, g.dw, g.dh);
        let dst = RECT { left: dx, top: dy, right: dx + dw, bottom: dy + dh };

        // Fast tiled transparency checkerboard via cached pattern brush.
        let vis = RECT {
            left: dst.left.max(0),
            top: dst.top.max(g.top),
            right: dst.right.min(w),
            bottom: dst.bottom.min(h),
        };
        if st.checker_brush.is_null() || st.checker_dark != dark || st.checker_dpi != dpi {
            if !st.checker_brush.is_null() {
                DeleteObject(st.checker_brush);
            }
            st.checker_brush = make_checker_brush(dark, dpi);
            st.checker_dark = dark;
            st.checker_dpi = dpi;
        }
        if vis.right > vis.left && vis.bottom > vis.top && !st.checker_brush.is_null() {
            SetBrushOrgEx(mem, dst.left, dst.top, std::ptr::null_mut());
            FillRect(mem, &vis, st.checker_brush);
        }

        let src_dc = CreateCompatibleDC(mem);
        let old_src = SelectObject(src_dc, st.bitmap);
        SetStretchBltMode(mem, HALFTONE);
        let bf = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        GdiAlphaBlend(mem, dx, dy, dw, dh, src_dc, 0, 0, st.img_w, st.img_h, bf);
        SelectObject(src_dc, old_src);
        DeleteDC(src_dc);

        // Thin 1px frame around image (brush cached by color, like checker_brush).
        if st.frame_brush.is_null() || st.frame_brush_color != p.separator {
            if !st.frame_brush.is_null() {
                DeleteObject(st.frame_brush);
                st.frame_brush = std::ptr::null_mut();
            }
            st.frame_brush = CreateSolidBrush(p.separator);
            st.frame_brush_color = p.separator;
        }
        let frame_rc = RECT {
            left: dst.left - 1,
            top: dst.top - 1,
            right: dst.right + 1,
            bottom: dst.bottom + 1,
        };
        if !st.frame_brush.is_null() {
            FrameRect(mem, &frame_rc, st.frame_brush);
        }
        if st.ed.is_some() {
            editor::paint_overlay(mem, st, &g);
            editor::paint_layers(mem, st, w, h, dpi);
            editor::paint_ribbon(mem, st, w, dpi);
        }
    } else if let Some(err) = &st.error {
        let font = theme::font(theme::ui_face(), 14, dpi);
        let old_f = SelectObject(mem, font);
        SetBkMode(mem, TRANSPARENT as i32);
        SetTextColor(mem, p.text_secondary);
        let t = crate::i18n::tr();
        let msg = format!("{}{err}{}", t.image_render_failed_prefix, t.image_render_failed_suffix);
        let mw = wide(&msg);
        let mut r = RECT { left: s(32), top: h / 2 - s(40), right: w - s(32), bottom: h / 2 + s(60) };
        DrawTextW(mem, mw.as_ptr(), -1, &mut r, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX);
        SelectObject(mem, old_f);
        DeleteObject(font);
    }

    BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
    EndPaint(hwnd, &ps);
}

unsafe fn set_zoom(hwnd: HWND, st: &mut State, new_zoom: f64, fit: bool) {
    if st.ed.is_some() {
        editor::settle(hwnd, st);
    }
    st.fit = fit;
    st.zoom = new_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    if fit {
        st.pan_x = 0.0;
        st.pan_y = 0.0;
    }
    InvalidateRect(hwnd, std::ptr::null(), 0);
    PostMessageW(st.parent, WM_IMAGE_STATUS, hwnd as WPARAM, 0);
}

/// Keeps `cursor` on the image pixel under the mouse (None over the ribbon, the
/// Layers panel or outside the image) and tells the app only when it changed.
unsafe fn track_cursor(hwnd: HWND, st: &mut State, msg: u32, lparam: LPARAM) {
    let cur = match msg {
        WM_MOUSEMOVE if st.img_w > 0 && st.img_h > 0 => {
            let (x, y) = ((lparam as u32 & 0xFFFF) as i16 as i32, ((lparam as u32 >> 16) & 0xFFFF) as i16 as i32);
            let g = geom(hwnd, st);
            let (px, py) = g.to_img(x, y);
            (y >= g.top && x < g.w && px >= 0 && py >= 0 && px < st.img_w && py < st.img_h).then_some((px, py))
        }
        windows_sys::Win32::UI::Controls::WM_MOUSELEAVE => None,
        _ => return,
    };
    if cur != st.cursor {
        st.cursor = cur;
        PostMessageW(st.parent, WM_IMAGE_POS, hwnd as WPARAM, 0);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return 1;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;
    track_cursor(hwnd, st, msg, lparam);
    if st.ed.is_some() && msg != WM_NCDESTROY {
        if let Some(r) = editor::handle(hwnd, st, msg, wparam, lparam) {
            return r;
        }
    }
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(hwnd, st);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as u16) as i16;
            let cur = geom(hwnd, st).z;
            let factor = if delta > 0 { 1.15 } else { 1.0 / 1.15 };
            // Zoom toward the cursor position inside the viewport.
            let mut pt = POINT {
                x: (lparam as u32 & 0xFFFF) as i16 as i32,
                y: ((lparam as u32 >> 16) & 0xFFFF) as i16 as i32,
            };
            ScreenToClient(hwnd, &mut pt);
            zoom_at(hwnd, st, cur * factor, pt.x, pt.y);
            0
        }
        WM_LBUTTONDBLCLK => {
            let fit = !st.fit;
            set_zoom(hwnd, st, 1.0, fit);
            0
        }
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            st.dragging = true;
            st.drag_x = (lparam as u32 & 0xFFFF) as i16 as i32;
            st.drag_y = ((lparam as u32 >> 16) & 0xFFFF) as i16 as i32;
            SetCapture(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            if st.dragging {
                let x = (lparam as u32 & 0xFFFF) as i16 as i32;
                let y = ((lparam as u32 >> 16) & 0xFFFF) as i16 as i32;
                st.pan_x += (x - st.drag_x) as f64;
                st.pan_y += (y - st.drag_y) as f64;
                st.drag_x = x;
                st.drag_y = y;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            if st.dragging {
                st.dragging = false;
                ReleaseCapture();
            }
            0
        }
        WM_KEYDOWN => {
            let cur = geom(hwnd, st).z;
            match wparam as u32 {
                0xBB | 0x6B => { set_zoom(hwnd, st, cur * 1.25, false); 0 } // + / =
                0xBD | 0x6D => { set_zoom(hwnd, st, cur / 1.25, false); 0 } // -
                0x30 | 0x60 => { set_zoom(hwnd, st, 1.0, true); 0 }         // 0 = fit
                0x31 | 0x61 => { set_zoom(hwnd, st, 1.0, false); 0 }        // 1 = 100%
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if !st.bitmap.is_null() {
                DeleteObject(st.bitmap);
            }
            if !st.checker_brush.is_null() {
                DeleteObject(st.checker_brush);
            }
            if !st.frame_brush.is_null() {
                DeleteObject(st.frame_brush);
            }
            st.back_buf.release();
            drop(Box::from_raw(ptr));
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Prints the image as it is now (the edits and the visible layers, as Save
/// writes them) with the standard Windows Print dialog, fit to the page.
pub fn print_image(hwnd: HWND, owner: HWND, title: &str, ask: bool) -> Result<(), String> {
    unsafe {
        let Some(st) = state(hwnd) else {
            return Err("Image viewer is not ready.".into());
        };
        if st.ed.is_some() {
            editor::settle(hwnd, st);
            // Stamp a floating selection on the screen bitmap too, as Save does.
            st.ed.as_deref_mut().expect("editor").editor.commit_selection();
            sync(st, None);
            let flat = st.ed.as_deref_mut().expect("editor").editor.flatten();
            return crate::print::print_bgra_image(owner, title, flat.w, flat.h, &flat.px, ask);
        }
        if st.bitmap.is_null() || st.img_w <= 0 || st.img_h <= 0 {
            return Err(st.error.clone().unwrap_or_else(|| crate::i18n::tr().print_no_image.into()));
        }
        let w = st.img_w;
        let h = st.img_h;
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut pixels = vec![0u8; (w as usize) * (h as usize) * 4];
        let hdc = GetDC(std::ptr::null_mut());
        let rows = GetDIBits(
            hdc,
            st.bitmap,
            0,
            h as u32,
            pixels.as_mut_ptr() as *mut _,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(std::ptr::null_mut(), hdc);
        if rows == 0 {
            return Err("Could not read image pixels for printing.".into());
        }
        crate::print::print_bgra_image(owner, title, w, h, &pixels, ask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en() -> &'static crate::i18n::Strings {
        crate::i18n::strings_for(crate::i18n::Lang::En)
    }

    #[test]
    fn image_status_shows_pixel_drag_size_layer_zoom_file_and_format() {
        let base = ImageStatus { w: 1920, h: 1080, layer: Some(("Layer 1", 1, "Brush 4 px".into())), zoom_pct: 100, file_size: Some(142 * 1024), format: "PNG", bpp: 32, ..Default::default() };
        let s = status_segments(en(), &base);
        assert_eq!((s.pos.as_str(), s.chars.as_str(), s.message.as_deref()), ("1920 x 1080 px", "1920 x 1080 px", Some("Layer 1 · Brush 4 px")));
        assert_eq!((s.zoom.as_str(), s.eol.as_str(), s.encoding.as_str()), ("100%", "142 KB", "PNG · 32-bit"));
        assert!(s.zoom_click && !s.pos_click, "zoom toggles Fit / 100 %; the pixel is not a button");
        // The pixel under the mouse; a drag shows its size first.
        let s = status_segments(en(), &ImageStatus { cursor: Some((12, 34)), ..base.clone() });
        assert_eq!(s.pos, "12, 34 px");
        let s = status_segments(en(), &ImageStatus { cursor: Some((12, 34)), drag: Some((200, 100)), ..base.clone() });
        assert_eq!(s.pos, "Sel: 200 x 100 px");
        // A selection shows when the mouse is not over the image.
        let s = status_segments(en(), &ImageStatus { sel: Some((5, 6)), ..base.clone() });
        assert_eq!(s.pos, "Sel: 5 x 6 px");
        // Layers: the count shows when there is more than one.
        let s = status_segments(en(), &ImageStatus { layer: Some(("Layer 2", 3, "Pencil 1 px".into())), ..base.clone() });
        assert_eq!(s.message.as_deref(), Some("Layer 2 (3 layers) · Pencil 1 px"));
        // A new image is not on disk; a JPEG has no depth suffix when it is unknown.
        let s = status_segments(en(), &ImageStatus { file_size: None, format: "JPEG", bpp: 0, ..base.clone() });
        assert_eq!((s.eol.as_str(), s.encoding.as_str()), ("Unsaved", "JPEG"));
        // An image that did not decode: the error is the message, nothing is clickable.
        let s = status_segments(en(), &ImageStatus { w: 0, h: 0, layer: None, error: Some("Unsupported"), format: "WebP", bpp: 0, ..base });
        assert_eq!((s.pos.as_str(), s.chars.as_str(), s.zoom.as_str(), s.message.as_deref()), ("", "", "", Some("Unsupported")));
        assert!(!s.zoom_click);
    }

    #[test]
    fn image_status_is_translated_in_zh_cn() {
        let zh = crate::i18n::strings_for(crate::i18n::Lang::ZhCn);
        let s = status_segments(zh, &ImageStatus { w: 64, h: 48, file_size: None, format: "PNG", bpp: 32, zoom_pct: 50, layer: Some(("图层 1", 2, "画笔".into())), ..Default::default() });
        assert_eq!(s.chars, "64 x 48 像素");
        assert_eq!(s.eol, "未保存");
        assert_eq!(s.message.as_deref(), Some("图层 1 （共 2 个图层） · 画笔"));
    }

    #[test]
    fn new_image_canvas_is_white_or_transparent_at_the_asked_size() {
        let c = blank_canvas(1280, 720, false);
        assert_eq!((c.w, c.h, c.px.len()), (1280, 720, 1280 * 720 * 4));
        assert!(c.px.iter().all(|&b| b == 255), "white, opaque");
        let t = blank_canvas(3, 2, true);
        assert_eq!((t.w, t.h), (3, 2));
        assert!(t.px.iter().all(|&b| b == 0), "transparent");
        // create_blank refuses a size the editor cannot make (no window, no panic).
        assert!(create_blank(std::ptr::null_mut(), 0, 10, false).is_null());
        assert!(create_blank(std::ptr::null_mut(), 20000, 10, false).is_null());
    }

    #[test]
    fn decoded_png_reports_its_source_bit_depth() {
        // 1x1 RGB PNG (8 bits per channel, no alpha): 24 bits per pixel.
        let png: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
            0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00,
            0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
            0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        assert_eq!(decode_raster(png).expect("1x1 PNG").bpp, 24);
    }

    #[test]
    fn detect_recognizes_raster_and_svg() {
        assert_eq!(detect("C:\\a\\pic.PNG"), Some(ImageKind::Raster("PNG")));
        assert_eq!(detect("photo.webp"), Some(ImageKind::Raster("WebP")));
        assert_eq!(detect("icon.svg"), Some(ImageKind::Svg));
        assert_eq!(detect("notes.txt"), None);
    }

    #[test]
    fn format_hex_outputs_offset_hex_and_ascii() {
        let s = format_hex(b"\x89PNG\r\n\x1a\nHello!", 1024);
        assert!(s.starts_with("00000000  89 50 4E 47 0D 0A 1A 0A  48 65 6C 6C 6F 21"));
        assert!(s.contains("|.PNG....Hello!|"));
    }

    #[test]
    fn format_hex_truncates_with_footer() {
        let data = vec![0x41u8; 64];
        let s = format_hex(&data, 32);
        assert!(s.contains("Showing first 32 B of 64 B"));
    }

    #[test]
    fn inline_svg_styles_applies_class_rules() {
        let svg = r#"<svg viewBox="0 0 10 10"><style>.a{fill:#ff0000}</style><rect class="a" width="10" height="10"/></svg>"#;
        let out = inline_svg_styles(svg);
        assert!(out.contains(r#"class="a" style="fill:#ff0000""#));
    }

    #[test]
    fn format_hex_footer_counts_the_whole_file() {
        assert!(format_hex_with_total(&[0u8; 32], 5000, 16).contains("(5000 bytes total)"));
    }

    #[test]
    fn svg_colors_become_hex() {
        let show = |c: &str| svg_colors_to_hex(&format!("<g fill=\"{c}\" transform=\"rotate(5)\"/>")).split('"').nth(1).unwrap().to_string();
        assert_eq!(show("hsl(120,100%,50%)"), "#00ff00");
        assert_eq!(show("hsl(210deg 50% 40% / 0.5)"), "#336699");
        assert_eq!(show("hsla(0, 0%, 100%, 1)"), "#ffffff");
        assert_eq!(show("rgba(255, 128, 0, .5)"), "#ff8000");
        assert_eq!(show("rgba(0,0,0,0)"), "none");
        assert_eq!(show("rgb(1,2,3)"), "rgb(1,2,3)");
        assert_eq!(show("hsl(var(--a))"), "hsl(var(--a))");
    }

    #[test]
    fn inline_svg_styles_leaves_out_media_rules() {
        let out = inline_svg_styles("<svg><style>.a{fill:red}@media print{.a{fill:#fff}.b{fill:#fff}}.c{fill:blue}</style><g class=\"a\"/><g class=\"b\"/><g class=\"c\"/></svg>");
        assert!(out.ends_with("<g class=\"a\" style=\"fill:red\"/><g class=\"b\"/><g class=\"c\" style=\"fill:blue\"/></svg>"), "{out}");
    }

    #[test]
    fn inline_svg_styles_reads_a_cdata_section() {
        let out = inline_svg_styles("<svg><style><![CDATA[ @import url(x.css); .a{fill:red} /* it's */ ]]></style><rect class=\"a\"/></svg>");
        assert!(out.contains("<rect class=\"a\" style=\"fill:red\"/>"), "{out}");
    }

    #[test]
    fn a_photo_with_an_exif_turn_shows_upright() {
        // 32 x 16, red at the left. Orientation 6: the left side is the top.
        let mut c = image_edit::Canvas::new(32, 16, [255, 0, 0, 255]);
        c.fill_rect(image_edit::Rect::new(0, 0, 16, 16), [0, 0, 255, 255]);
        let path = std::env::temp_dir().join(format!("renotepad-exif-{}.jpg", std::process::id()));
        let p = path.to_string_lossy().into_owned();
        image_edit::save_atomic(&c, &p, image_edit::SaveFormat::Jpeg).unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let mut app1 = vec![0xFF, 0xE1, 0, 34];
        app1.extend(b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0");
        bytes.splice(2..2, app1);
        let d = decode_raster(&bytes).unwrap();
        assert_eq!((d.width, d.height), (16, 32));
        let red_at = |x: usize, y: usize| d.pbgra[(y * 16 + x) * 4 + 2] > 200;
        assert!(red_at(8, 4) && !red_at(8, 28));
    }

    #[test]
    fn decode_raster_valid_png_and_dib() {
        let png: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
            0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
            0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
            0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41,
            0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00,
            0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D,
            0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
            0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let dec = decode_raster(png).expect("WIC should decode 1x1 PNG");
        assert_eq!((dec.width, dec.height), (1, 1));
        assert_eq!(dec.pbgra.len(), 4);
        assert_eq!(dec.pbgra[2], 255);
        assert_eq!(dec.pbgra[3], 255);

        let (hbmp, bits) = unsafe { make_dib(1, 1) };
        assert!(!hbmp.is_null() && !bits.is_null());
        unsafe { DeleteObject(hbmp); }
    }

    #[test]
    fn decode_raster_and_svg_reject_empty_or_corrupt() {
        assert!(decode_raster(b"").is_err());
        assert!(decode_raster(b"not an image").is_err());
        assert!(decode_svg(b"").is_err());
    }

    #[test]
    fn decode_svg_renders_pixels() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="32" height="32" fill="#00ff00"/></svg>"##;
        let dec = decode_svg(svg).expect("Direct2D should render basic SVG");
        assert!(dec.width >= 32 && dec.height >= 32);
        let mid = ((dec.height / 2) * dec.width + (dec.width / 2)) as usize * 4;
        assert_eq!(dec.pbgra[mid + 1], 255); // G
        assert_eq!(dec.pbgra[mid + 3], 255); // A
    }

    #[test]
    fn inline_svg_styles_merges_existing_style_without_duplicate_attr() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><style>/* comment */ .a{fill:#00ff00}</style><rect class="a" style="opacity:1" width="32" height="32"/></svg>"##;
        let inlined = inline_svg_styles(std::str::from_utf8(svg).unwrap());
        assert_eq!(inlined.matches("style=\"").count(), 1, "must not emit duplicate style attr: {inlined}");
        let dec = decode_svg(svg).expect("Direct2D must parse SVG with both class and inline style");
        let mid = ((dec.height / 2) * dec.width + (dec.width / 2)) as usize * 4;
        assert_eq!(dec.pbgra[mid + 1], 255); // G
    }

    #[test]
    fn parse_svg_size_uses_root_svg_tag_not_child_or_stroke_width() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 600" stroke-width="2"><rect width="10" height="20"/></svg>"#;
        assert_eq!(parse_svg_size(svg), (800.0, 600.0));
    }

    #[test]
    fn parse_svg_size_rejects_non_finite_dimensions_and_viewbox() {
        let huge = r#"<svg xmlns="http://www.w3.org/2000/svg" width="9999999999999999999999999999999999999999" height="9999999999999999999999999999999999999999"><rect width="10" height="10"/></svg>"#;
        assert_eq!(parse_svg_size(huge), (512.0, 512.0));

        let inf_vb = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 inf inf"><rect width="10" height="10"/></svg>"#;
        assert_eq!(parse_svg_size(std::str::from_utf8(inf_vb).unwrap()), (512.0, 512.0));
        let dec = decode_svg(inf_vb).expect("decode_svg must fall back to valid dimensions");
        assert!(dec.width > 0 && dec.height > 0);
    }

    #[test]
    fn inline_svg_styles_respects_attribute_quotes_and_escapes_css_quotes() {
        // Must not match class='a' inside another attribute's quoted value.
        let quoted_attr = r#"<svg><style>.a { fill: red; }</style><rect data-x=" class='a' "/></svg>"#;
        assert_eq!(inline_svg_styles(quoted_attr), quoted_attr);

        // Must not split open tag at '>' inside a quoted attribute.
        let gt_in_attr = r#"<svg><style>.a { fill: red; }</style><rect data-x=">" class="a"/></svg>"#;
        let out_gt = inline_svg_styles(gt_in_attr);
        assert!(out_gt.contains(r#"class="a" style="fill: red;""#), "{out_gt}");

        // Must not emit unescaped double quotes inside style="...".
        let css_quotes = r#"<svg><style>.a { font-family: "Arial"; fill: red; }</style><rect class="a"/></svg>"#;
        let out_q = inline_svg_styles(css_quotes);
        assert!(out_q.contains(r#"style="font-family: 'Arial'; fill: red;""#), "{out_q}");
    }
    #[test]
    fn image_back_buffer_reuses_on_same_size_and_releases_clean() {
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            assert!(!screen.is_null());
            let mut buf = ImageBackBuffer::empty();
            assert!(buf.is_empty());
            let mem1 = buf.ensure(screen, 64, 32);
            assert!(!mem1.is_null() && !buf.bmp.is_null());
            assert!(!buf.old_bmp.is_null(), "stock bitmap must be saved for restore");
            assert_eq!(GetCurrentObject(mem1, OBJ_BITMAP as u32), buf.bmp);
            let bmp1 = buf.bmp;
            assert_eq!(buf.ensure(screen, 64, 32), mem1, "same size must reuse DC+bitmap");
            assert_eq!(buf.bmp, bmp1);
            let mem2 = buf.ensure(screen, 32, 128);
            assert!(!mem2.is_null());
            assert_eq!((buf.w, buf.h), (32, 128));
            assert_eq!(GetCurrentObject(mem2, OBJ_BITMAP as u32), buf.bmp);
            assert_ne!(GetObjectW(buf.bmp, 0, std::ptr::null_mut()), 0, "resized bitmap must be live");
            buf.release();
            assert!(buf.is_empty() && buf.old_bmp.is_null());
            assert_eq!((buf.w, buf.h), (0, 0));
            buf.release();
            assert!(buf.is_empty());
            ReleaseDC(std::ptr::null_mut(), screen);
        }
    }
}