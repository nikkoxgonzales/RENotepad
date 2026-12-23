//! Windows 11-style ribbon drawing, shared by the image editor (image_view.rs)
//! and kept free of image logic so other views can use it: theme colors,
//! rounded buttons, group labels, separators, and anti-aliased vector icons.
//! An icon is a list of polygons and polylines on a 20 x 20 grid. It is
//! rasterized at 4x by image_edit's polygon code, box-filtered down, and kept
//! as a premultiplied DIB per (icon, size, color), so it is crisp at any DPI.

use crate::image_edit::{self, Canvas};
use crate::{theme, wide};
use std::cell::RefCell;
use std::collections::HashMap;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

/// The design grid of an icon.
pub const GRID: f32 = 20.0;

/// Ribbon colors for the current theme (COLORREF).
pub struct Colors {
    pub bg: u32,
    pub text: u32,
    pub label: u32,
    pub sep: u32,
    pub hover: u32,
    pub pressed: u32,
    pub selected: u32,
    pub accent: u32,
}

pub fn colors() -> Colors {
    let p = theme::palette();
    let dark = theme::is_dark();
    let bg = p.surface;
    Colors {
        bg,
        text: p.text,
        label: p.text_secondary,
        sep: p.separator,
        hover: p.hover,
        pressed: theme::mix(bg, p.text, if dark { 0.10 } else { 0.08 }),
        selected: theme::mix(bg, p.text, if dark { 0.17 } else { 0.11 }),
        accent: p.accent,
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct BtnState {
    pub hover: bool,
    pub pressed: bool,
    pub selected: bool,
}

/// The rounded background of a button for its state (nothing when idle).
pub fn button_bg(dc: HDC, rc: RECT, st: BtnState, radius: i32) {
    let c = colors();
    let fill = if st.pressed {
        c.pressed
    } else if st.selected {
        c.selected
    } else if st.hover {
        c.hover
    } else {
        return;
    };
    theme::round_rect(dc, rc, radius, false, fill, c.bg);
}

/// A thin accent bar under a selected button, as Windows 11 Paint marks its tool.
pub fn selected_bar(dc: HDC, rc: RECT, dpi: u32) {
    let s = |v: i32| crate::muldiv(v, dpi as i32, 96);
    let w = (rc.right - rc.left) / 3;
    let x = rc.left + (rc.right - rc.left - w) / 2;
    let bar = RECT { left: x, top: rc.bottom - s(3), right: x + w, bottom: rc.bottom - s(1) };
    theme::round_rect(dc, bar, s(1), false, colors().accent, colors().selected);
}

/// A vertical group separator.
pub fn separator(dc: HDC, x: i32, top: i32, bottom: i32) {
    theme::fill(dc, &RECT { left: x, top, right: x + 1, bottom }, colors().sep);
}

/// Text centered in rc, one line, with the given font and color.
pub fn label(dc: HDC, rc: RECT, s: &str, font: HFONT, color: u32) {
    unsafe {
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        let w = wide(s);
        let mut r = rc;
        DrawTextW(dc, w.as_ptr(), -1, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        SelectObject(dc, old);
    }
}

/// Ribbon height at 96 DPI, shared by the image and PDF ribbons.
pub const HEIGHT: i32 = 92;

fn rc(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// The background and the bottom hairline of a ribbon `width` px wide.
pub fn paint_frame(dc: HDC, width: i32, dpi: u32) {
    let h = crate::muldiv(HEIGHT, dpi as i32, 96);
    theme::fill(dc, &rc(0, 0, width, h), colors().bg);
    theme::fill(dc, &rc(0, h - 1, width, 1), theme::palette().line);
}

/// The font of group labels. The caller deletes it.
pub fn group_font(dpi: u32) -> HFONT {
    theme::font(theme::ui_face(), 12, dpi)
}

/// The width of a group label in px, measured once for each text and DPI.
fn label_width(name: &'static str, dpi: u32) -> i32 {
    thread_local!(static SEEN: std::cell::RefCell<std::collections::HashMap<(&'static str, u32), i32>> = Default::default());
    SEEN.with_borrow_mut(|seen| {
        *seen.entry((name, dpi)).or_insert_with(|| {
            let font = group_font(dpi);
            let w = crate::content_dialog::measure(font, &name.replace('&', "").encode_utf16().collect::<Vec<_>>(), None).0;
            unsafe { DeleteObject(font) };
            w
        })
    })
}

/// The width of a group with `content` px of buttons. A long label makes it wider,
/// up to 4 px (at 96 DPI) from its separators.
pub fn group_width(name: &'static str, content: i32, dpi: u32) -> i32 {
    content.max(label_width(name, dpi) - crate::muldiv(8, dpi as i32, 96))
}

/// Moves the buttons of a group to its middle and gives its width back.
pub fn fit_group<H>(items: &mut [(H, RECT)], name: &'static str, content: i32, dpi: u32) -> i32 {
    let w = group_width(name, content, dpi);
    let dx = (w - content) / 2;
    for (_, r) in items {
        r.left += dx;
        r.right += dx;
    }
    w
}

/// Panics when a group label is wider than its place in `paint_groups`.
#[cfg(test)]
pub fn assert_labels_fit(groups: &[(&'static str, i32, i32)], dpi: u32) {
    for (name, x0, x1) in groups {
        let (need, has) = (label_width(name, dpi), x1 - x0 + 2 * crate::muldiv(6, dpi as i32, 96));
        assert!(need <= has, "{name:?} needs {need} px at {dpi} DPI, it has {has}");
    }
}

/// Group labels under the groups and a separator between two groups.
/// A group is (label, left, right) in px; `&` marks in a label are dropped.
pub fn paint_groups(dc: HDC, groups: &[(&str, i32, i32)], font: HFONT, dpi: u32) {
    let s = |v: i32| crate::muldiv(v, dpi as i32, 96);
    let col = colors();
    for (i, (name, x0, x1)) in groups.iter().enumerate() {
        label(dc, RECT { left: x0 - s(6), top: s(66), right: x1 + s(6), bottom: s(86) }, &name.replace('&', ""), font, col.label);
        if i + 1 < groups.len() {
            separator(dc, x1 + s(10), s(8), s(84));
        }
    }
}

/// Where the groups of a ribbon go, and the two scroll arrows when it is wider than the view.
#[derive(Clone, Copy)]
pub struct Overflow {
    /// Where the groups may paint: the whole ribbon, or the part between the arrows.
    pub clip: RECT,
    /// 0 = the ribbon fits; else the largest scroll offset.
    pub scroll_max: i32,
    pub left: RECT,
    pub right: RECT,
}

/// Fits a ribbon of `total` px into `width` px. When it does not fit, it moves the items
/// and groups by `scroll` (clamped), puts them between two arrows, and drops the items
/// that are out of view. The caller adds its own arrow hits at `left` and `right`.
pub fn overflow<H>(items: &mut Vec<(H, RECT)>, groups: &mut [(&'static str, i32, i32)], total: i32, width: i32, scroll: i32, dpi: u32) -> Overflow {
    let s = |v: i32| crate::muldiv(v, dpi as i32, 96);
    let h = s(HEIGHT);
    let zero = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    if total <= width {
        return Overflow { clip: rc(0, 0, width, h), scroll_max: 0, left: zero, right: zero };
    }
    let aw = s(16);
    let view = (width - aw * 2).max(1);
    let scroll_max = total - view;
    let dx = aw - scroll.clamp(0, scroll_max);
    for (_, r) in items.iter_mut() {
        r.left += dx;
        r.right += dx;
    }
    for g in groups.iter_mut() {
        g.1 += dx;
        g.2 += dx;
    }
    let clip = rc(aw, 0, view, h);
    items.retain(|(_, r)| r.right > clip.left && r.left < clip.right);
    Overflow { clip, scroll_max, left: rc(0, s(4), aw, s(60)), right: rc(width - aw, s(4), aw, s(60)) }
}

const IC_ARROW_LEFT: u32 = 0xFFFF_0001;
const IC_ARROW_RIGHT: u32 = 0xFFFF_0002;

/// The left or right chevron of a scroll arrow.
pub fn arrow_ops(left: bool) -> Vec<Op> {
    if left {
        vec![Op::Line(vec![(12.0, 5.0), (7.0, 10.0), (12.0, 15.0)], false, 1.6)]
    } else {
        vec![Op::Line(vec![(8.0, 5.0), (13.0, 10.0), (8.0, 15.0)], false, 1.6)]
    }
}

/// One scroll arrow of an overflowing ribbon. `live` = it can still scroll that way.
pub fn paint_arrow(dc: HDC, r: RECT, left: bool, live: bool, hover: bool, dpi: u32) {
    let s = |v: i32| crate::muldiv(v, dpi as i32, 96);
    let col = colors();
    button_bg(dc, r, BtnState { hover: live && hover, pressed: false, selected: false }, s(4));
    let id = if left { IC_ARROW_LEFT } else { IC_ARROW_RIGHT };
    icon(dc, r, id, s(12), if live { col.text } else { col.label }, &|| arrow_ops(left));
}

/// The state of a ribbon as one setting: hex numbers with a comma between them.
pub fn pack(v: &[u32]) -> String {
    v.iter().map(|n| format!("{n:x}")).collect::<Vec<_>>().join(",")
}

pub fn unpack(s: &str) -> Vec<u32> {
    s.split(',').map_while(|n| u32::from_str_radix(n, 16).ok()).collect()
}

/// The Windows color dialog, full open, starting at `init` (COLORREF).
/// `cust` keeps the dialog's 16 custom colors between calls. None = cancelled.
pub fn choose_color(owner: windows_sys::Win32::Foundation::HWND, init: u32, cust: &mut [u32; 16]) -> Option<u32> {
    use windows_sys::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_ANYCOLOR, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
    unsafe {
        let mut cc: CHOOSECOLORW = std::mem::zeroed();
        cc.lStructSize = std::mem::size_of::<CHOOSECOLORW>() as u32;
        cc.hwndOwner = owner;
        cc.rgbResult = init;
        cc.lpCustColors = cust.as_mut_ptr();
        cc.Flags = CC_FULLOPEN | CC_RGBINIT | CC_ANYCOLOR;
        (ChooseColorW(&mut cc) != 0).then_some(cc.rgbResult)
    }
}

// ------------------------------------------------------------------ icons

/// One drawing step of an icon, in grid units.
#[derive(Clone, Debug)]
pub enum Op {
    /// A polyline: points, closed, stroke width.
    Line(Vec<(f32, f32)>, bool, f32),
    /// A filled polygon.
    Fill(Vec<(f32, f32)>),
    /// A filled polygon in a fixed straight 0xAARRGGBB color.
    FillColor(Vec<(f32, f32)>, u32),
    /// A polyline in a fixed color.
    LineColor(Vec<(f32, f32)>, bool, f32, u32),
}

/// A circle (or ellipse) as a polygon, in grid units.
pub fn circle(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<(f32, f32)> {
    (0..48)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 48.0;
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

/// An arc from a0 to a1 degrees (clockwise on screen), in grid units.
pub fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let n = (((a1 - a0).abs() / 10.0).ceil() as usize).max(2);
    (0..=n)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// A fully saturated color at a hue (degrees), as straight 0xAARRGGBB.
fn hue(h: f32) -> u32 {
    let x = 1.0 - ((h / 60.0) % 2.0 - 1.0).abs();
    let (r, g, b) = match (h / 60.0) as i32 % 6 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    image_edit::rgba((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, 255)
}

/// The color wheel of an Edit colors button (ChooseColorW).
pub fn wheel_ops() -> Vec<Op> {
    let mut v = Vec::new();
    for k in 0..12 {
        let (a0, a1) = (k as f32 * 30.0 - 90.0, k as f32 * 30.0 - 58.0);
        let mut p = vec![(10.0, 10.0)];
        p.extend(arc(10.0, 10.0, 8.5, a0, a1));
        v.push(Op::FillColor(p, hue(k as f32 * 30.0)));
    }
    v.push(Op::FillColor(circle(10.0, 10.0, 3.0, 3.0), 0xFFFF_FFFF));
    v
}

/// A small down chevron (for dropdown buttons).
pub fn chevron_ops() -> Vec<Op> {
    vec![Op::Line(vec![(5.0, 8.0), (10.0, 13.0), (15.0, 8.0)], false, 1.6)]
}

const SS: i32 = 4;

fn straight_to_premul(c: u32) -> [u8; 4] {
    image_edit::premul(c)
}

/// Rasterizes ops into a px x px premultiplied canvas (4x supersampled).
pub fn render(ops: &[Op], px: i32, color: u32) -> Canvas {
    let big = px * SS;
    let k = big as f32 / GRID;
    let mut c = Canvas::new(big, big, [0; 4]);
    let fg = straight_to_premul(color);
    let map = |pts: &[(f32, f32)]| -> Vec<(f32, f32)> { pts.iter().map(|&(x, y)| (x * k, y * k)).collect() };
    for op in ops {
        match op {
            Op::Fill(p) => {
                image_edit::fill_polygon(&mut c, &map(p), fg);
            }
            Op::FillColor(p, col) => {
                image_edit::fill_polygon(&mut c, &map(p), straight_to_premul(*col));
            }
            Op::Line(p, closed, w) => {
                image_edit::stroke_polyline(&mut c, &map(p), *closed, (w * k).round().max(1.0) as i32, fg);
            }
            Op::LineColor(p, closed, w, col) => {
                image_edit::stroke_polyline(&mut c, &map(p), *closed, (w * k).round().max(1.0) as i32, straight_to_premul(*col));
            }
        }
    }
    let mut out = Canvas::new(px, px, [0; 4]);
    let n = (SS * SS) as u32;
    for y in 0..px {
        for x in 0..px {
            let mut acc = [0u32; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    let p = c.get(x * SS + sx, y * SS + sy);
                    for i in 0..4 {
                        acc[i] += p[i] as u32;
                    }
                }
            }
            out.put(x, y, [(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8, (acc[3] / n) as u8]);
        }
    }
    out
}

/// A top-down 32bpp premultiplied DIB of a canvas.
pub fn dib_of(c: &Canvas) -> HBITMAP {
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = c.w;
        bi.bmiHeader.biHeight = -c.h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let h = CreateDIBSection(std::ptr::null_mut(), &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !h.is_null() && !bits.is_null() {
            std::ptr::copy_nonoverlapping(c.px.as_ptr(), bits.cast::<u8>(), c.px.len());
        }
        h
    }
}

/// Draws a premultiplied DIB at (x, y) with its own size.
pub fn blend(dc: HDC, bmp: HBITMAP, x: i32, y: i32, w: i32, h: i32) {
    if bmp.is_null() {
        return;
    }
    unsafe {
        let src = CreateCompatibleDC(dc);
        let old = SelectObject(src, bmp);
        let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        GdiAlphaBlend(dc, x, y, w, h, src, 0, 0, w, h, bf);
        SelectObject(src, old);
        DeleteDC(src);
    }
}

thread_local! {
    static CACHE: RefCell<HashMap<(u32, i32, u32), usize>> = RefCell::new(HashMap::new());
}

/// Draws icon `id` (made by `ops` on first use) centered in rc, `px` square, in `color` (COLORREF).
pub fn icon(dc: HDC, rc: RECT, id: u32, px: i32, color: u32, ops: &dyn Fn() -> Vec<Op>) {
    if px <= 0 {
        return;
    }
    let key = (id, px, color);
    let bmp = CACHE.with(|c| {
        let mut m = c.borrow_mut();
        if m.len() > 512 {
            for (_, h) in m.drain() {
                unsafe { DeleteObject(h as HBITMAP) };
            }
        }
        *m.entry(key).or_insert_with(|| dib_of(&render(&ops(), px, image_edit::from_colorref(color))) as usize)
    }) as HBITMAP;
    let x = rc.left + (rc.right - rc.left - px) / 2;
    let y = rc.top + (rc.bottom - rc.top - px) / 2;
    blend(dc, bmp, x, y, px, px);
}

/// An anti-aliased filled circle (`color`: straight 0xAARRGGBB) with a 1px ring
/// (`ring`: a theme COLORREF, as `colors()` gives), for color swatches.
pub fn swatch(dc: HDC, cx: i32, cy: i32, d: i32, color: u32, ring: u32) {
    if d <= 0 {
        return;
    }
    let ring = image_edit::from_colorref(ring);
    let ops = vec![Op::FillColor(circle(10.0, 10.0, 9.0, 9.0), color), Op::LineColor(circle(10.0, 10.0, 9.2, 9.2), true, 20.0 / d as f32, ring)];
    let c = render(&ops, d, 0xFF00_0000);
    let bmp = dib_of(&c);
    blend(dc, bmp, cx - d / 2, cy - d / 2, d, d);
    unsafe { DeleteObject(bmp) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_render_is_antialiased_and_sized() {
        let ops = vec![Op::Fill(circle(10.0, 10.0, 8.0, 8.0))];
        let c = render(&ops, 20, 0xFFFF_0000);
        assert_eq!((c.w, c.h), (20, 20));
        assert_eq!(c.get(10, 10), [0, 0, 255, 255], "center is solid red");
        assert_eq!(c.get(0, 0)[3], 0, "corner is clear");
        let edge = c.px.as_chunks::<4>().0.iter().map(|p| p[3]).find(|&a| a > 0 && a < 255);
        assert!(edge.is_some(), "edges are anti-aliased");
        let line = render(&chevron_ops(), 16, 0xFF00_0000);
        assert!(line.px.as_chunks::<4>().0.iter().any(|p| p[3] > 128));
    }
}
