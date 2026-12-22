//! The image editor's model: 32bpp premultiplied BGRA layers (the active one
//! is `Editor::canvas`), a floating selection, the paint tools and shapes, a
//! capped undo history, and the WIC scaler, encoders and clipboard DIB
//! conversion. No window code here: image_view.rs drives it and draws the ribbon.

use std::borrow::Cow;
use std::collections::VecDeque;

/// A color as 0xAARRGGBB with straight (not premultiplied) alpha.
pub type Rgba = u32;

pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Rgba {
    (a as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32
}

/// Straight 0xAARRGGBB to premultiplied [B, G, R, A].
pub fn premul(c: Rgba) -> [u8; 4] {
    let a = (c >> 24) & 0xFF;
    let m = |v: u32| ((v * a + 127) / 255) as u8;
    [m(c & 0xFF), m((c >> 8) & 0xFF), m((c >> 16) & 0xFF), a as u8]
}

/// Premultiplied [B, G, R, A] to straight 0xAARRGGBB.
pub fn unpremul(p: [u8; 4]) -> Rgba {
    let a = p[3] as u32;
    if a == 0 {
        return 0;
    }
    let u = |v: u8| ((v as u32 * 255 + a / 2) / a).min(255);
    a << 24 | u(p[2]) << 16 | u(p[1]) << 8 | u(p[0])
}

/// 0xAARRGGBB to a GDI COLORREF (0x00BBGGRR), alpha dropped.
pub fn colorref(c: Rgba) -> u32 {
    ((c >> 16) & 0xFF) | (c & 0xFF00) | ((c & 0xFF) << 16)
}

/// A GDI COLORREF to an opaque 0xAARRGGBB.
pub fn from_colorref(c: u32) -> Rgba {
    0xFF00_0000 | ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)
}

/// Source-over for premultiplied pixels.
fn over(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    let ia = 255 - src[3] as u32;
    let f = |s: u8, d: u8| (s as u32 + (d as u32 * ia + 127) / 255).min(255) as u8;
    [f(src[0], dst[0]), f(src[1], dst[1]), f(src[2], dst[2]), f(src[3], dst[3])]
}

/// A premultiplied pixel at a fraction (0..=255) of its strength.
fn scale_px(p: [u8; 4], a: u32) -> [u8; 4] {
    let m = |v: u8| ((v as u32 * a + 127) / 255) as u8;
    [m(p[0]), m(p[1]), m(p[2]), m(p[3])]
}

// ------------------------------------------------------------------ geometry

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    /// The rectangle that holds both pixels (inclusive corners, any order).
    pub fn from_corners(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
        let (l, r) = (x0.min(x1), x0.max(x1));
        let (t, b) = (y0.min(y1), y0.max(y1));
        Rect { x: l, y: t, w: r - l + 1, h: b - t + 1 }
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    pub fn intersect(&self, o: &Rect) -> Rect {
        let l = self.x.max(o.x);
        let t = self.y.max(o.y);
        let r = self.right().min(o.right());
        let b = self.bottom().min(o.bottom());
        if r <= l || b <= t {
            Rect::default()
        } else {
            Rect { x: l, y: t, w: r - l, h: b - t }
        }
    }

    pub fn union(&self, o: &Rect) -> Rect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        let l = self.x.min(o.x);
        let t = self.y.min(o.y);
        let r = self.right().max(o.right());
        let b = self.bottom().max(o.bottom());
        Rect { x: l, y: t, w: r - l, h: b - t }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    pub fn inflate(&self, d: i32) -> Rect {
        Rect { x: self.x - d, y: self.y - d, w: self.w + 2 * d, h: self.h + 2 * d }
    }
}

// ------------------------------------------------------------------ canvas

/// Premultiplied 32bpp BGRA pixels, top-down, stride = w * 4.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u8>,
}

/// The largest canvas side and area the editor makes (resize, paste).
pub const MAX_SIDE: i32 = 16384;
pub const MAX_AREA: i64 = 64 * 1024 * 1024;

pub fn size_ok(w: i32, h: i32) -> bool {
    w >= 1 && h >= 1 && w <= MAX_SIDE && h <= MAX_SIDE && (w as i64) * (h as i64) <= MAX_AREA
}

impl Canvas {
    pub fn new(w: i32, h: i32, fill: [u8; 4]) -> Canvas {
        let n = (w.max(0) as usize) * (h.max(0) as usize);
        let mut px = vec![0u8; n * 4];
        if fill != [0; 4] {
            for p in px.as_chunks_mut::<4>().0.iter_mut() {
                p.copy_from_slice(&fill);
            }
        }
        Canvas { w: w.max(0), h: h.max(0), px }
    }

    pub fn from_pbgra(w: i32, h: i32, px: Vec<u8>) -> Option<Canvas> {
        (w > 0 && h > 0 && px.len() == (w as usize) * (h as usize) * 4).then_some(Canvas { w, h, px })
    }

    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }

    #[inline]
    fn idx(&self, x: i32, y: i32) -> usize {
        ((y as usize) * (self.w as usize) + x as usize) * 4
    }

    pub fn get(&self, x: i32, y: i32) -> [u8; 4] {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return [0; 4];
        }
        let i = self.idx(x, y);
        [self.px[i], self.px[i + 1], self.px[i + 2], self.px[i + 3]]
    }

    pub fn put(&mut self, x: i32, y: i32, p: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = self.idx(x, y);
        self.px[i..i + 4].copy_from_slice(&p);
    }

    /// Fills `r` (clipped) with one pixel value; returns the clipped rectangle.
    pub fn fill_rect(&mut self, r: Rect, p: [u8; 4]) -> Rect {
        let c = r.intersect(&self.bounds());
        for y in c.y..c.bottom() {
            let s = self.idx(c.x, y);
            for q in self.px[s..s + (c.w as usize) * 4].as_chunks_mut::<4>().0.iter_mut() {
                q.copy_from_slice(&p);
            }
        }
        c
    }

    /// A copy of `r`; the part outside the canvas is transparent.
    pub fn copy_rect(&self, r: Rect) -> Canvas {
        let mut out = Canvas::new(r.w.max(0), r.h.max(0), [0; 4]);
        let c = r.intersect(&self.bounds());
        for y in c.y..c.bottom() {
            let s = self.idx(c.x, y);
            let d = out.idx(c.x - r.x, y - r.y);
            let n = (c.w as usize) * 4;
            out.px[d..d + n].copy_from_slice(&self.px[s..s + n]);
        }
        out
    }

    /// Copies `src` to (x, y), replacing the pixels; returns the changed rectangle.
    pub fn blit(&mut self, src: &Canvas, x: i32, y: i32) -> Rect {
        let c = Rect::new(x, y, src.w, src.h).intersect(&self.bounds());
        for yy in c.y..c.bottom() {
            let s = src.idx(c.x - x, yy - y);
            let d = self.idx(c.x, yy);
            let n = (c.w as usize) * 4;
            self.px[d..d + n].copy_from_slice(&src.px[s..s + n]);
        }
        c
    }

    /// Copies `r` back from `base` (same size as self).
    pub fn restore(&mut self, base: &Canvas, r: Rect) {
        if base.w != self.w || base.h != self.h {
            return;
        }
        let c = r.intersect(&self.bounds());
        for y in c.y..c.bottom() {
            let s = self.idx(c.x, y);
            let n = (c.w as usize) * 4;
            self.px[s..s + n].copy_from_slice(&base.px[s..s + n]);
        }
    }

    pub fn byte_len(&self) -> usize {
        self.px.len()
    }

    pub fn rotated_cw(&self) -> Canvas {
        let mut out = Canvas::new(self.h, self.w, [0; 4]);
        for y in 0..self.h {
            for x in 0..self.w {
                out.put(self.h - 1 - y, x, self.get(x, y));
            }
        }
        out
    }

    pub fn rotated_ccw(&self) -> Canvas {
        let mut out = Canvas::new(self.h, self.w, [0; 4]);
        for y in 0..self.h {
            for x in 0..self.w {
                out.put(y, self.w - 1 - x, self.get(x, y));
            }
        }
        out
    }

    pub fn rotated_180(&self) -> Canvas {
        let mut out = self.clone();
        let n = (self.w as usize) * (self.h as usize);
        for i in 0..n {
            let j = n - 1 - i;
            out.px[i * 4..i * 4 + 4].copy_from_slice(&self.px[j * 4..j * 4 + 4]);
        }
        out
    }

    pub fn flipped_h(&self) -> Canvas {
        let mut out = self.clone();
        for y in 0..self.h {
            for x in 0..self.w {
                out.put(self.w - 1 - x, y, self.get(x, y));
            }
        }
        out
    }

    pub fn flipped_v(&self) -> Canvas {
        let mut out = self.clone();
        let row = (self.w as usize) * 4;
        for y in 0..self.h as usize {
            let s = (self.h as usize - 1 - y) * row;
            out.px[y * row..y * row + row].copy_from_slice(&self.px[s..s + row]);
        }
        out
    }
}

// ------------------------------------------------------------------ pens

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nib {
    Square,
    Round,
}

/// One stroke's look. `alpha` 255 replaces the pixels; less blends over the
/// pixels as they were when the stroke began (no build-up where it crosses itself).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pen {
    pub nib: Nib,
    pub size: i32,
    /// Premultiplied BGRA.
    pub color: [u8; 4],
    pub alpha: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BrushKind {
    Brush,
    Marker,
    Highlighter,
    Pencil,
}

impl BrushKind {
    pub const ALL: [BrushKind; 4] = [BrushKind::Brush, BrushKind::Marker, BrushKind::Highlighter, BrushKind::Pencil];
}

/// The stroke sizes of the Size menu, in image pixels.
pub const SIZES: [i32; 6] = [1, 2, 4, 8, 12, 20];
/// The text sizes of the Size menu with the Text tool, in image pixels.
pub const TEXT_SIZES: [i32; 6] = [12, 16, 24, 36, 48, 72];

impl Pen {
    pub fn pencil(size: i32, color: Rgba) -> Pen {
        Pen { nib: Nib::Square, size: size.max(1), color: premul(color), alpha: 255 }
    }

    pub fn brush(kind: BrushKind, size: i32, color: Rgba) -> Pen {
        let c = premul(color);
        let size = size.max(1);
        match kind {
            BrushKind::Brush => Pen { nib: Nib::Round, size: size + 2, color: c, alpha: 255 },
            BrushKind::Marker => Pen { nib: Nib::Square, size: size + 2, color: c, alpha: 255 },
            BrushKind::Highlighter => Pen { nib: Nib::Square, size: size * 2 + 4, color: c, alpha: 100 },
            BrushKind::Pencil => Pen { nib: Nib::Round, size, color: c, alpha: 190 },
        }
    }

    /// The eraser paints the background (Color 2, or transparent) with a square nib.
    pub fn eraser(size: i32, bg: [u8; 4]) -> Pen {
        Pen { nib: Nib::Square, size: (size * 2).max(4), color: bg, alpha: 255 }
    }

    /// Pixel offsets (dx, dy) that the nib covers around its center pixel.
    fn offsets(&self) -> Vec<(i32, i32)> {
        let s = self.size.max(1);
        let lo = -(s / 2);
        let hi = (s - 1) / 2;
        let mut v = Vec::with_capacity((s * s) as usize);
        if self.nib == Nib::Square || s <= 2 {
            for dy in lo..=hi {
                for dx in lo..=hi {
                    v.push((dx, dy));
                }
            }
            return v;
        }
        let c = (lo + hi) as f32 / 2.0;
        let r = s as f32 / 2.0;
        let r2 = r * r + 0.25;
        for dy in lo..=hi {
            for dx in lo..=hi {
                let fx = dx as f32 - c;
                let fy = dy as f32 - c;
                if fx * fx + fy * fy <= r2 {
                    v.push((dx, dy));
                }
            }
        }
        v
    }
}

// ------------------------------------------------------------------ shapes

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Line,
    Curve,
    Oval,
    Rect,
    RoundRect,
    Polygon,
    Triangle,
    RightTriangle,
    Diamond,
    Pentagon,
    Hexagon,
    ArrowRight,
    ArrowLeft,
    ArrowUp,
    ArrowDown,
    Star4,
    Star5,
    Star6,
    CalloutRound,
    CalloutOval,
    Heart,
    Lightning,
}

impl Shape {
    pub const ALL: [Shape; 22] = [
        Shape::Line,
        Shape::Curve,
        Shape::Oval,
        Shape::Rect,
        Shape::RoundRect,
        Shape::Polygon,
        Shape::Triangle,
        Shape::RightTriangle,
        Shape::Diamond,
        Shape::Pentagon,
        Shape::Hexagon,
        Shape::ArrowRight,
        Shape::ArrowLeft,
        Shape::ArrowUp,
        Shape::ArrowDown,
        Shape::Star4,
        Shape::Star5,
        Shape::Star6,
        Shape::CalloutRound,
        Shape::CalloutOval,
        Shape::Heart,
        Shape::Lightning,
    ];

    /// Line and Curve have no inside: they ignore Fill.
    pub fn is_open(self) -> bool {
        matches!(self, Shape::Line | Shape::Curve)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ShapeStyle {
    pub outline: bool,
    pub fill: bool,
    pub size: i32,
    /// Straight 0xAARRGGBB.
    pub outline_color: Rgba,
    pub fill_color: Rgba,
}

fn ellipse_pts(l: f32, t: f32, r: f32, b: f32) -> Vec<(f32, f32)> {
    let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
    let (rx, ry) = ((r - l) / 2.0, (b - t) / 2.0);
    let n = ((rx + ry) as usize * 2).clamp(16, 720);
    (0..n)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / n as f32;
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

/// Rounded rectangle, clockwise; `tail` points go in the bottom edge (right to left).
fn round_rect_pts(l: f32, t: f32, r: f32, b: f32, rad: f32, tail: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let rad = rad.min((r - l) / 2.0).min((b - t) / 2.0).max(0.0);
    let corners = [(r - rad, t + rad, -90.0f32), (r - rad, b - rad, 0.0), (l + rad, b - rad, 90.0), (l + rad, t + rad, 180.0)];
    let mut v = Vec::new();
    for (i, (cx, cy, a0)) in corners.iter().enumerate() {
        for k in 0..=8 {
            let a = (a0 + 90.0 * k as f32 / 8.0).to_radians();
            v.push((cx + rad * a.cos(), cy + rad * a.sin()));
        }
        if i == 1 {
            v.extend_from_slice(tail);
        }
    }
    v
}

/// Points scaled to fill the box exactly.
fn fit(pts: &[(f32, f32)], l: f32, t: f32, r: f32, b: f32) -> Vec<(f32, f32)> {
    let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in pts {
        minx = minx.min(x);
        miny = miny.min(y);
        maxx = maxx.max(x);
        maxy = maxy.max(y);
    }
    let sw = (maxx - minx).max(1e-6);
    let sh = (maxy - miny).max(1e-6);
    pts.iter().map(|&(x, y)| (l + (x - minx) / sw * (r - l), t + (y - miny) / sh * (b - t))).collect()
}

fn star(n: usize, inner: f32) -> Vec<(f32, f32)> {
    (0..n * 2)
        .map(|i| {
            let a = (-90.0 + 180.0 * i as f32 / n as f32).to_radians();
            let k = if i % 2 == 0 { 1.0 } else { inner };
            (k * a.cos(), k * a.sin())
        })
        .collect()
}

fn regular(n: usize, start_deg: f32) -> Vec<(f32, f32)> {
    (0..n)
        .map(|i| {
            let a = (start_deg + 360.0 * i as f32 / n as f32).to_radians();
            (a.cos(), a.sin())
        })
        .collect()
}

/// The closed outline of a shape in the box of two pixels (inclusive), in
/// pixel-center coordinates. Empty for Line, Curve and Polygon.
pub fn shape_points(shape: Shape, a: (i32, i32), b: (i32, i32)) -> Vec<(f32, f32)> {
    let l = a.0.min(b.0) as f32 + 0.5;
    let r = a.0.max(b.0) as f32 + 0.5;
    let t = a.1.min(b.1) as f32 + 0.5;
    let bt = a.1.max(b.1) as f32 + 0.5;
    let (w, h) = (r - l, bt - t);
    let unit = |pts: &[(f32, f32)]| -> Vec<(f32, f32)> { pts.iter().map(|&(u, v)| (l + u * w, t + v * h)).collect() };
    let arrow = [(0.0, 0.25), (0.6, 0.25), (0.6, 0.0), (1.0, 0.5), (0.6, 1.0), (0.6, 0.75), (0.0, 0.75)];
    match shape {
        Shape::Line | Shape::Curve | Shape::Polygon => Vec::new(),
        Shape::Oval => ellipse_pts(l, t, r, bt),
        Shape::Rect => vec![(l, t), (r, t), (r, bt), (l, bt)],
        Shape::RoundRect => round_rect_pts(l, t, r, bt, w.min(h) * 0.18, &[]),
        Shape::Triangle => unit(&[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        Shape::RightTriangle => unit(&[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        Shape::Diamond => unit(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
        Shape::Pentagon => fit(&regular(5, -90.0), l, t, r, bt),
        Shape::Hexagon => fit(&regular(6, 0.0), l, t, r, bt),
        Shape::ArrowRight => unit(&arrow),
        Shape::ArrowLeft => unit(&arrow.map(|(u, v)| (1.0 - u, v))),
        Shape::ArrowUp => unit(&arrow.map(|(u, v)| (v, 1.0 - u))),
        Shape::ArrowDown => unit(&arrow.map(|(u, v)| (v, u))),
        Shape::Star4 => fit(&star(4, 0.38), l, t, r, bt),
        Shape::Star5 => fit(&star(5, 0.4), l, t, r, bt),
        Shape::Star6 => fit(&star(6, 0.55), l, t, r, bt),
        Shape::CalloutRound => {
            let body_b = t + h * 0.75;
            let tail = [(l + w * 0.38, body_b), (l + w * 0.12, bt), (l + w * 0.22, body_b)];
            round_rect_pts(l, t, r, body_b, w.min(h * 0.75) * 0.2, &tail)
        }
        Shape::CalloutOval => {
            let body_b = t + h * 0.8;
            let pts = ellipse_pts(l, t, r, body_b);
            let n = pts.len();
            let mut v = Vec::with_capacity(n + 1);
            let mut tip = false;
            for (i, p) in pts.into_iter().enumerate() {
                let deg = 360.0 * i as f32 / n as f32;
                if (100.0..135.0).contains(&deg) {
                    if !tip {
                        v.push((l + w * 0.12, bt));
                        tip = true;
                    }
                    continue;
                }
                v.push(p);
            }
            v
        }
        Shape::Heart => {
            let pts: Vec<(f32, f32)> = (0..96)
                .map(|i| {
                    let s = std::f32::consts::TAU * i as f32 / 96.0;
                    let x = 16.0 * s.sin().powi(3);
                    let y = -(13.0 * s.cos() - 5.0 * (2.0 * s).cos() - 2.0 * (3.0 * s).cos() - (4.0 * s).cos());
                    (x, y)
                })
                .collect();
            fit(&pts, l, t, r, bt)
        }
        Shape::Lightning => unit(&[(0.35, 0.0), (0.68, 0.0), (0.52, 0.34), (0.8, 0.34), (0.25, 1.0), (0.4, 0.52), (0.15, 0.52)]),
    }
}

/// A cubic Bezier as a polyline.
pub fn bezier(p0: (f32, f32), c1: (f32, f32), c2: (f32, f32), p3: (f32, f32)) -> Vec<(f32, f32)> {
    (0..=64)
        .map(|i| {
            let t = i as f32 / 64.0;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            (a * p0.0 + b * c1.0 + c * c2.0 + d * p3.0, a * p0.1 + b * c1.1 + c * c2.1 + d * p3.1)
        })
        .collect()
}

/// Fills a polygon (even-odd rule, pixel centers) with one pixel value.
pub fn fill_polygon(c: &mut Canvas, pts: &[(f32, f32)], color: [u8; 4]) -> Rect {
    if pts.len() < 3 {
        return Rect::default();
    }
    let miny = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    let maxy = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
    let y0 = (miny.floor() as i32).max(0);
    let y1 = (maxy.ceil() as i32).min(c.h - 1);
    let mut xs: Vec<f32> = Vec::new();
    let mut dirty = Rect::default();
    let n = pts.len();
    for y in y0..=y1 {
        let yc = y as f32 + 0.5;
        xs.clear();
        for i in 0..n {
            let (ax, ay) = pts[i];
            let (bx, by) = pts[(i + 1) % n];
            if (ay <= yc && by > yc) || (by <= yc && ay > yc) {
                xs.push(ax + (yc - ay) * (bx - ax) / (by - ay));
            }
        }
        xs.sort_by(f32::total_cmp);
        for pair in xs.as_chunks::<2>().0.iter() {
            let xa = ((pair[0] - 0.5).ceil() as i32).max(0);
            let xb = ((pair[1] - 0.5).ceil() as i32 - 1).min(c.w - 1);
            if xb >= xa {
                let row = Rect::new(xa, y, xb - xa + 1, 1);
                c.fill_rect(row, color);
                dirty = dirty.union(&row);
            }
        }
    }
    dirty
}

/// An opaque round-nib polyline on a bare canvas (ribbon icons).
pub fn stroke_polyline(c: &mut Canvas, pts: &[(f32, f32)], closed: bool, size: i32, color: [u8; 4]) {
    let pen = Pen { nib: Nib::Round, size: size.max(1), color, alpha: 255 };
    let offs = pen.offsets();
    let mut seg = |a: (f32, f32), b: (f32, f32)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let n = dx.abs().max(dy.abs()).ceil().max(1.0) as i32;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let x = (a.0 + dx * t).floor() as i32;
            let y = (a.1 + dy * t).floor() as i32;
            for &(ox, oy) in &offs {
                c.put(x + ox, y + oy, color);
            }
        }
    };
    for w in pts.windows(2) {
        seg(w[0], w[1]);
    }
    if closed && pts.len() >= 3 {
        seg(pts[pts.len() - 1], pts[0]);
    }
}

// ------------------------------------------------------------------ selection

/// A floating selection. The canvas does not change until it is stamped
/// down: `origin` (the place it was lifted from) is cleared and `pixels` are
/// put at `rect` only then.
#[derive(Clone, PartialEq, Debug)]
pub struct Selection {
    pub rect: Rect,
    pub pixels: Canvas,
    /// Where the pixels came from (cleared to the background on stamp); None for a paste.
    pub origin: Option<Rect>,
    /// Moved or pasted: stamping changes the canvas.
    pub moved: bool,
}

// ------------------------------------------------------------------ layers

/// One layer. The editor keeps its layers bottom to top. The pixels of the
/// active layer are `Editor::canvas`; its `pixels` here stay empty until
/// another layer becomes active.
#[derive(Clone, PartialEq, Debug)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    /// 0..=255, applied when the layers are composited.
    pub opacity: u8,
    pub pixels: Canvas,
}

/// At most this many layers...
pub const MAX_LAYERS: usize = 32;
/// ...and this many bytes of layer pixels in total.
pub const MAX_LAYER_BYTES: usize = 1024 * 1024 * 1024;

// ------------------------------------------------------------------ history

enum Entry {
    /// The pixels of `rect` of layer `layer` before the step.
    Patch { layer: usize, rect: Rect, px: Canvas },
    /// All layers before the step (crop, rotate, flip, resize, merge down, a paste that grows the image).
    Stack { layers: Vec<Layer>, active: usize },
    /// A layer to put back at `index` (undoes Delete layer).
    Insert { index: usize, layer: Layer, active: usize },
    /// The layer at `index` to take out (undoes Add layer and Duplicate layer).
    Remove { index: usize, active: usize },
    /// The look of the layer at `index` before the step.
    Props { index: usize, visible: bool, opacity: u8 },
    /// Two layers to swap back (undoes Move up and Move down).
    Swap { a: usize, b: usize, active: usize },
}

impl Entry {
    fn bytes(&self) -> usize {
        match self {
            Entry::Patch { px, .. } => px.byte_len(),
            Entry::Stack { layers, .. } => layers.iter().map(|l| l.pixels.byte_len()).sum(),
            Entry::Insert { layer, .. } => layer.pixels.byte_len(),
            Entry::Remove { .. } | Entry::Props { .. } | Entry::Swap { .. } => 0,
        }
    }
}

struct Step {
    entry: Entry,
    /// The document version that the entry puts back.
    version: u64,
}

/// At most this many undo steps...
pub const HISTORY_MAX_STEPS: usize = 20;
/// ...and this many bytes of stored pixels. The newest step always stays.
pub const HISTORY_MAX_BYTES: usize = 64 * 1024 * 1024;

pub struct History {
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    max_steps: usize,
    max_bytes: usize,
}

impl History {
    fn new(max_steps: usize, max_bytes: usize) -> History {
        History { undo: VecDeque::new(), redo: Vec::new(), max_steps: max_steps.max(1), max_bytes }
    }

    pub fn bytes(&self) -> usize {
        self.undo.iter().chain(self.redo.iter()).map(|s| s.entry.bytes()).sum()
    }

    #[cfg(test)]
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    fn push(&mut self, s: Step) {
        self.redo.clear();
        self.undo.push_back(s);
        self.trim();
    }

    fn trim(&mut self) {
        while self.undo.len() > 1 && (self.undo.len() > self.max_steps || self.bytes() > self.max_bytes) {
            self.undo.pop_front();
        }
    }
}

// ------------------------------------------------------------------ editor

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rotation {
    Right90,
    Left90,
    Half,
}

pub struct Editor {
    /// The pixels of the active layer: every tool draws here.
    pub canvas: Canvas,
    /// Bottom to top; the active entry's pixels are `canvas`.
    layers: Vec<Layer>,
    active: usize,
    sel: Option<Selection>,
    pub color1: Rgba,
    pub color2: Rgba,
    /// Erased and vacated pixels become transparent (PNG), not Color 2.
    pub transparent_bg: bool,
    hist: History,
    version: u64,
    next_version: u64,
    saved_version: u64,
    /// The canvas as it was when the current operation began.
    base: Option<Canvas>,
    in_op: bool,
    op_dirty: Rect,
    /// Pixels a translucent stroke already covered (no build-up).
    mask: Vec<u8>,
}

impl Editor {
    pub fn new(canvas: Canvas) -> Editor {
        Editor::with_limits(canvas, HISTORY_MAX_STEPS, HISTORY_MAX_BYTES)
    }

    pub fn with_limits(canvas: Canvas, max_steps: usize, max_bytes: usize) -> Editor {
        Editor {
            canvas,
            layers: vec![Layer { name: "Layer 1".into(), visible: true, opacity: 255, pixels: Canvas::default() }],
            active: 0,
            sel: None,
            color1: rgba(0, 0, 0, 255),
            color2: rgba(255, 255, 255, 255),
            transparent_bg: false,
            hist: History::new(max_steps, max_bytes),
            version: 0,
            next_version: 0,
            saved_version: 0,
            base: None,
            in_op: false,
            op_dirty: Rect::default(),
            mask: Vec::new(),
        }
    }

    #[cfg(test)]
    pub fn history(&self) -> &History {
        &self.hist
    }

    pub fn width(&self) -> i32 {
        self.canvas.w
    }

    pub fn height(&self) -> i32 {
        self.canvas.h
    }

    /// The background pixel: transparent, or Color 2. Only the bottom layer has Color 2:
    /// erased pixels of a layer above it let the layers below show.
    pub fn bg_px(&self) -> [u8; 4] {
        if self.transparent_bg || self.active > 0 {
            [0; 4]
        } else {
            premul(self.color2)
        }
    }

    pub fn is_modified(&self) -> bool {
        self.version != self.saved_version || self.sel.as_ref().is_some_and(|s| s.moved)
    }

    pub fn mark_saved(&mut self) {
        self.saved_version = self.version;
    }

    /// The pixels are on no disk (an image from the clipboard): modified until saved,
    /// also after undo takes every step back.
    pub fn mark_unsaved(&mut self) {
        self.saved_version = u64::MAX;
    }

    pub fn can_undo(&self) -> bool {
        self.in_op || self.sel.as_ref().is_some_and(|s| s.moved) || !self.hist.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.in_op && !self.hist.redo.is_empty()
    }

    fn record(&mut self, entry: Entry) {
        let version = self.version;
        self.hist.push(Step { entry, version });
        // Versions only grow, so a version that undo left behind is never reused.
        self.next_version += 1;
        self.version = self.next_version;
    }

    /// Records all layers as they are now (one undo step).
    fn record_stack(&mut self) {
        let mut layers = self.layers.clone();
        layers[self.active].pixels = self.canvas.clone();
        let active = self.active;
        self.record(Entry::Stack { layers, active });
        self.base = None;
    }

    /// Puts `new` in place of the pixels of each layer, bottom to top, as one undo step.
    fn replace_layers(&mut self, new: Vec<Canvas>) {
        self.park();
        let old: Vec<Layer> = self
            .layers
            .iter_mut()
            .zip(new)
            .map(|(l, px)| Layer { name: l.name.clone(), visible: l.visible, opacity: l.opacity, pixels: std::mem::replace(&mut l.pixels, px) })
            .collect();
        let active = self.active;
        self.unpark();
        self.record(Entry::Stack { layers: old, active });
        self.base = None;
    }

    /// Each layer's pixels through `f` (crop, rotate, flip).
    fn map_layers(&self, f: impl Fn(&Canvas) -> Canvas) -> Vec<Canvas> {
        (0..self.layers.len()).map(|i| f(self.layer_canvas(i))).collect()
    }

    // -------------------------------------------------- operations

    /// Starts an operation that can be previewed, cancelled and undone in one step.
    pub fn begin(&mut self) {
        match &mut self.base {
            Some(b) if b.w == self.canvas.w && b.h == self.canvas.h => b.px.copy_from_slice(&self.canvas.px),
            _ => self.base = Some(self.canvas.clone()),
        }
        self.op_dirty = Rect::default();
        self.mask.clear();
        self.in_op = true;
    }

    pub fn in_op(&self) -> bool {
        self.in_op
    }

    fn ensure_op(&mut self) {
        if !self.in_op {
            self.begin();
        }
    }

    fn mark(&mut self, r: Rect) {
        let c = r.intersect(&self.canvas.bounds());
        self.op_dirty = self.op_dirty.union(&c);
    }

    /// Ends the operation: one undo step for all its pixels. Returns them.
    pub fn end(&mut self) -> Rect {
        if !self.in_op {
            return Rect::default();
        }
        self.in_op = false;
        let r = self.op_dirty;
        self.op_dirty = Rect::default();
        if r.is_empty() {
            return r;
        }
        let px = self.base.as_ref().map(|b| b.copy_rect(r)).unwrap_or_default();
        let layer = self.active;
        self.record(Entry::Patch { layer, rect: r, px });
        r
    }

    /// Undoes the pixels of the current preview (a shape being dragged).
    pub fn preview_reset(&mut self) -> Rect {
        let r = self.op_dirty;
        if let Some(b) = &self.base {
            self.canvas.restore(b, r);
        }
        self.op_dirty = Rect::default();
        self.mask.clear();
        r
    }

    /// Drops the current operation and its pixels.
    pub fn cancel(&mut self) -> Rect {
        let r = self.preview_reset();
        self.in_op = false;
        r
    }

    fn plot(&mut self, pen: &Pen, x: i32, y: i32) {
        if x < 0 || y < 0 || x >= self.canvas.w || y >= self.canvas.h {
            return;
        }
        if pen.alpha == 255 {
            self.canvas.put(x, y, pen.color);
            return;
        }
        let n = (self.canvas.w as usize) * (self.canvas.h as usize);
        if self.mask.len() != n {
            self.mask = vec![0; n];
        }
        let i = (y as usize) * (self.canvas.w as usize) + x as usize;
        if self.mask[i] != 0 {
            return;
        }
        self.mask[i] = 1;
        let under = self.base.as_ref().map_or_else(|| self.canvas.get(x, y), |b| b.get(x, y));
        self.canvas.put(x, y, over(under, scale_px(pen.color, pen.alpha as u32)));
    }

    /// A line of nib stamps from a to b (pixels). Returns the changed rectangle.
    pub fn stroke(&mut self, pen: &Pen, a: (i32, i32), b: (i32, i32)) -> Rect {
        self.ensure_op();
        let offs = pen.offsets();
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let n = dx.abs().max(dy.abs()).max(1);
        let mut last = (i32::MIN, i32::MIN);
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let x = (a.0 as f64 + dx as f64 * t).round() as i32;
            let y = (a.1 as f64 + dy as f64 * t).round() as i32;
            if (x, y) == last {
                continue;
            }
            last = (x, y);
            for &(ox, oy) in &offs {
                self.plot(pen, x + ox, y + oy);
            }
        }
        let s = pen.size.max(1);
        let r = Rect::from_corners(a.0, a.1, b.0, b.1).inflate(s / 2 + 1);
        self.mark(r);
        r.intersect(&self.canvas.bounds())
    }

    fn stroke_f(&mut self, pen: &Pen, a: (f32, f32), b: (f32, f32)) -> Rect {
        self.stroke(pen, (a.0.floor() as i32, a.1.floor() as i32), (b.0.floor() as i32, b.1.floor() as i32))
    }

    fn fill_poly(&mut self, pts: &[(f32, f32)], color: [u8; 4]) -> Rect {
        self.ensure_op();
        let dirty = fill_polygon(&mut self.canvas, pts, color);
        self.mark(dirty);
        dirty
    }

    /// A polyline (closed or not) with the style's outline and, when closed, fill.
    pub fn draw_polyline(&mut self, pts: &[(f32, f32)], closed: bool, st: &ShapeStyle) -> Rect {
        self.ensure_op();
        let mut dirty = Rect::default();
        if closed && st.fill && pts.len() >= 3 {
            dirty = dirty.union(&self.fill_poly(pts, premul(st.fill_color)));
        }
        if st.outline || !closed {
            let pen = Pen { nib: Nib::Round, size: st.size.max(1), color: premul(st.outline_color), alpha: 255 };
            if pts.len() == 1 {
                dirty = dirty.union(&self.stroke_f(&pen, pts[0], pts[0]));
            }
            for w in pts.windows(2) {
                dirty = dirty.union(&self.stroke_f(&pen, w[0], w[1]));
            }
            if closed && pts.len() >= 3 {
                dirty = dirty.union(&self.stroke_f(&pen, pts[pts.len() - 1], pts[0]));
            }
        }
        dirty
    }

    /// Draws a shape in the box of pixels a..b. Line, Curve and Polygon draw a straight line a..b.
    pub fn draw_shape(&mut self, shape: Shape, a: (i32, i32), b: (i32, i32), st: &ShapeStyle) -> Rect {
        self.ensure_op();
        if shape.is_open() || shape == Shape::Polygon {
            let pts = [(a.0 as f32 + 0.5, a.1 as f32 + 0.5), (b.0 as f32 + 0.5, b.1 as f32 + 0.5)];
            return self.draw_polyline(&pts, false, st);
        }
        let pts = shape_points(shape, a, b);
        self.draw_polyline(&pts, true, st)
    }

    /// Fills the area of pixels like the one at (x, y) (each channel within `tol`).
    pub fn flood_fill(&mut self, x: i32, y: i32, color: Rgba, tol: u8) -> Rect {
        if !self.canvas.bounds().contains(x, y) {
            return Rect::default();
        }
        let target = self.canvas.get(x, y);
        let fill = premul(color);
        let near = |p: [u8; 4], q: [u8; 4]| p.iter().zip(q.iter()).all(|(a, b)| a.abs_diff(*b) <= tol);
        if near(target, fill) {
            return Rect::default();
        }
        self.begin();
        let (w, h) = (self.canvas.w, self.canvas.h);
        let mut stack = vec![(x, y)];
        let (mut minx, mut miny, mut maxx, mut maxy) = (x, y, x, y);
        while let Some((sx, sy)) = stack.pop() {
            if !near(self.canvas.get(sx, sy), target) {
                continue;
            }
            let mut l = sx;
            while l > 0 && near(self.canvas.get(l - 1, sy), target) {
                l -= 1;
            }
            let mut r = sx;
            while r + 1 < w && near(self.canvas.get(r + 1, sy), target) {
                r += 1;
            }
            self.canvas.fill_rect(Rect::new(l, sy, r - l + 1, 1), fill);
            minx = minx.min(l);
            maxx = maxx.max(r);
            miny = miny.min(sy);
            maxy = maxy.max(sy);
            for ny in [sy - 1, sy + 1] {
                if ny < 0 || ny >= h {
                    continue;
                }
                let mut xx = l;
                while xx <= r {
                    if near(self.canvas.get(xx, ny), target) {
                        stack.push((xx, ny));
                        while xx <= r && near(self.canvas.get(xx, ny), target) {
                            xx += 1;
                        }
                    } else {
                        xx += 1;
                    }
                }
            }
        }
        self.mark(Rect::from_corners(minx, miny, maxx, maxy));
        self.end()
    }

    /// The straight color at (x, y) of the visible image (all visible layers).
    pub fn pick(&self, x: i32, y: i32) -> Option<Rgba> {
        if !self.canvas.bounds().contains(x, y) {
            return None;
        }
        let p = if self.is_simple() { self.canvas.get(x, y) } else { self.composite_px(x, y, None, [0; 4]) };
        Some(unpremul(p))
    }

    /// Draws text (Segoe UI, antialiased) into the box `at`, wrapped to its width.
    pub fn draw_text(&mut self, at: Rect, text: &str, font_px: i32, color: Rgba) -> Rect {
        if text.trim().is_empty() || at.is_empty() {
            return Rect::default();
        }
        let Some(cov) = render_text_coverage(at.w, at.h, text, font_px) else {
            return Rect::default();
        };
        self.begin();
        let c = premul(color);
        let mut dirty = Rect::default();
        for yy in 0..at.h {
            for xx in 0..at.w {
                let v = cov[(yy as usize) * (at.w as usize) + xx as usize];
                let (x, y) = (at.x + xx, at.y + yy);
                if v == 0 || !self.canvas.bounds().contains(x, y) {
                    continue;
                }
                let under = self.canvas.get(x, y);
                self.canvas.put(x, y, over(under, scale_px(c, v as u32)));
                dirty = dirty.union(&Rect::new(x, y, 1, 1));
            }
        }
        self.mark(dirty);
        self.end()
    }

    // -------------------------------------------------- selection

    pub fn selection(&self) -> Option<&Selection> {
        self.sel.as_ref()
    }

    /// Selects `r` (clipped to the canvas), stamping any floating selection first.
    pub fn select(&mut self, r: Rect) -> Rect {
        let dirty = self.commit_selection();
        let c = r.intersect(&self.canvas.bounds());
        self.sel = (!c.is_empty()).then(|| Selection { rect: c, pixels: self.canvas.copy_rect(c), origin: Some(c), moved: false });
        dirty
    }

    pub fn select_all(&mut self) -> Rect {
        let b = self.canvas.bounds();
        self.select(b)
    }

    /// Moves the floating selection's top-left corner to (x, y).
    pub fn move_selection_to(&mut self, x: i32, y: i32) {
        if let Some(s) = &mut self.sel {
            if s.rect.x != x || s.rect.y != y {
                s.rect.x = x;
                s.rect.y = y;
                s.moved = true;
            }
        }
    }

    fn stamp(&mut self, s: &Selection) -> Rect {
        let mut dirty = Rect::default();
        if let Some(o) = s.origin {
            let bg = self.bg_px();
            dirty = self.canvas.fill_rect(o, bg);
        }
        dirty.union(&self.canvas.blit(&s.pixels, s.rect.x, s.rect.y))
    }

    /// Stamps the floating selection down (one undo step) and deselects.
    pub fn commit_selection(&mut self) -> Rect {
        let Some(s) = self.sel.take() else { return Rect::default() };
        if !s.moved {
            return Rect::default();
        }
        self.begin();
        let d = self.stamp(&s);
        self.mark(d);
        self.end()
    }

    /// Delete: the selection's place becomes the background; the floating pixels go.
    pub fn delete_selection(&mut self) -> Rect {
        let Some(s) = self.sel.take() else { return Rect::default() };
        let Some(o) = s.origin else { return Rect::default() };
        self.begin();
        let bg = self.bg_px();
        let d = self.canvas.fill_rect(o, bg);
        self.mark(d);
        self.end()
    }

    /// The selected pixels (for Copy).
    pub fn selection_pixels(&self) -> Option<Canvas> {
        self.sel.as_ref().map(|s| s.pixels.clone())
    }

    /// Cut: returns the pixels and deletes them.
    pub fn cut_selection(&mut self) -> Option<Canvas> {
        let px = self.selection_pixels()?;
        self.delete_selection();
        Some(px)
    }

    /// Pastes `img` as a floating selection at (x, y). A bigger image grows the canvas.
    pub fn paste(&mut self, img: Canvas, x: i32, y: i32) -> bool {
        if img.w <= 0 || img.h <= 0 {
            return false;
        }
        self.commit_selection();
        let (x, y) = (x.max(0), y.max(0));
        let need_w = self.canvas.w.max(x + img.w);
        let need_h = self.canvas.h.max(y + img.h);
        if (need_w != self.canvas.w || need_h != self.canvas.h) && size_ok(need_w, need_h) {
            let bottom = if self.transparent_bg { [0; 4] } else { premul(self.color2) };
            let new = (0..self.layers.len())
                .map(|i| {
                    let mut grown = Canvas::new(need_w, need_h, if i == 0 { bottom } else { [0; 4] });
                    grown.blit(self.layer_canvas(i), 0, 0);
                    grown
                })
                .collect();
            self.replace_layers(new);
        }
        self.sel = Some(Selection { rect: Rect::new(x, y, img.w, img.h), pixels: img, origin: None, moved: true });
        true
    }

    // -------------------------------------------------- whole image

    pub fn crop_to_selection(&mut self) -> bool {
        let Some(r) = self.sel.as_ref().map(|s| s.rect) else { return false };
        self.commit_selection();
        let c = r.intersect(&self.canvas.bounds());
        if c.is_empty() || c == self.canvas.bounds() {
            return false;
        }
        let new = self.map_layers(|l| l.copy_rect(c));
        self.replace_layers(new);
        true
    }

    /// Rotates every layer, as one undo step.
    pub fn rotate(&mut self, rot: Rotation) {
        self.commit_selection();
        let new = self.map_layers(|l| match rot {
            Rotation::Right90 => l.rotated_cw(),
            Rotation::Left90 => l.rotated_ccw(),
            Rotation::Half => l.rotated_180(),
        });
        self.replace_layers(new);
    }

    /// Flips every layer, as one undo step.
    pub fn flip(&mut self, horizontal: bool) {
        self.commit_selection();
        let new = self.map_layers(|l| if horizontal { l.flipped_h() } else { l.flipped_v() });
        self.replace_layers(new);
    }

    /// Resizes the image with WIC's high-quality scaler.
    pub fn resize(&mut self, w: i32, h: i32) -> Result<(), String> {
        if !size_ok(w, h) {
            return Err(format!("{w} x {h}"));
        }
        if w == self.canvas.w && h == self.canvas.h {
            return Ok(());
        }
        self.commit_selection();
        let mut new = Vec::with_capacity(self.layers.len());
        for i in 0..self.layers.len() {
            new.push(scale(self.layer_canvas(i), w, h)?);
        }
        self.replace_layers(new);
        Ok(())
    }

    // -------------------------------------------------- undo

    pub fn undo(&mut self) -> bool {
        // An operation that is not finished is the last step: take back only that.
        if self.in_op {
            self.cancel();
            return true;
        }
        if let Some(s) = self.sel.take() {
            if s.moved {
                return true;
            }
        }
        let Some(step) = self.hist.undo.pop_back() else { return false };
        let inv = self.apply_entry(step.entry);
        self.hist.redo.push(Step { entry: inv, version: self.version });
        self.version = step.version;
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.in_op {
            return false;
        }
        self.commit_selection();
        let Some(step) = self.hist.redo.pop() else { return false };
        let inv = self.apply_entry(step.entry);
        self.hist.undo.push_back(Step { entry: inv, version: self.version });
        self.hist.trim();
        self.version = step.version;
        true
    }

    /// Puts the state of an undo entry back and returns the entry that undoes that.
    fn apply_entry(&mut self, e: Entry) -> Entry {
        match e {
            Entry::Patch { layer, rect, px } => {
                let c = self.layer_canvas_mut(layer);
                let cur = c.copy_rect(rect);
                c.blit(&px, rect.x, rect.y);
                Entry::Patch { layer, rect, px: cur }
            }
            Entry::Stack { layers, active } => {
                self.park();
                let cur = std::mem::replace(&mut self.layers, layers);
                let prev = std::mem::replace(&mut self.active, active);
                self.unpark();
                Entry::Stack { layers: cur, active: prev }
            }
            Entry::Insert { index, layer, active } => {
                let prev = self.active;
                self.park();
                self.layers.insert(index, layer);
                self.active = active;
                self.unpark();
                Entry::Remove { index, active: prev }
            }
            Entry::Remove { index, active } => {
                let prev = self.active;
                self.park();
                let layer = self.layers.remove(index);
                self.active = active;
                self.unpark();
                Entry::Insert { index, layer, active: prev }
            }
            Entry::Props { index, visible, opacity } => {
                let l = &mut self.layers[index];
                let inv = Entry::Props { index, visible: l.visible, opacity: l.opacity };
                l.visible = visible;
                l.opacity = opacity;
                inv
            }
            Entry::Swap { a, b, active } => {
                let prev = self.active;
                self.swap_layers(a, b, active);
                Entry::Swap { a, b, active: prev }
            }
        }
    }

    /// Ends the operation and stamps the selection: nothing is half done.
    fn settle(&mut self) {
        if self.in_op {
            self.end();
        }
        self.commit_selection();
    }

    /// Stamps the selection down and returns the visible image: the active
    /// canvas as is for one plain layer, else all visible layers composited (for Save).
    pub fn flatten(&mut self) -> Cow<'_, Canvas> {
        self.settle();
        if self.is_simple() {
            Cow::Borrowed(&self.canvas)
        } else {
            Cow::Owned(self.composite())
        }
    }

    // -------------------------------------------------- layers

    /// The layers, bottom to top. The active one's pixels are `canvas`, not `pixels`.
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }

    pub fn active_layer(&self) -> usize {
        self.active
    }

    /// One visible layer at full opacity: the visible image is `canvas` as is.
    pub fn is_simple(&self) -> bool {
        self.layers.len() == 1 && self.layers[0].visible && self.layers[0].opacity == 255
    }

    pub fn active_visible(&self) -> bool {
        self.layers[self.active].visible
    }

    /// The pixels of layer `i`.
    pub fn layer_canvas(&self, i: usize) -> &Canvas {
        if i == self.active {
            &self.canvas
        } else {
            &self.layers[i].pixels
        }
    }

    fn layer_canvas_mut(&mut self, i: usize) -> &mut Canvas {
        if i == self.active {
            &mut self.canvas
        } else {
            &mut self.layers[i].pixels
        }
    }

    /// Moves the active pixels into the layer list, before the list changes.
    fn park(&mut self) {
        let a = self.active;
        self.layers[a].pixels = std::mem::take(&mut self.canvas);
    }

    /// Takes the active layer's pixels out of the list into `canvas`.
    fn unpark(&mut self) {
        self.active = self.active.min(self.layers.len() - 1);
        let a = self.active;
        self.canvas = std::mem::take(&mut self.layers[a].pixels);
        self.mask.clear();
    }

    fn swap_layers(&mut self, a: usize, b: usize, active: usize) {
        self.park();
        self.layers.swap(a, b);
        self.active = active;
        self.unpark();
    }

    /// Room for one more layer of this size.
    pub fn can_add_layer(&self) -> bool {
        self.layers.len() < MAX_LAYERS && (self.layers.len() + 1).saturating_mul(self.canvas.byte_len()) <= MAX_LAYER_BYTES
    }

    /// Names layer `i` (not an undo step: the first layer's name, set by the view).
    pub fn set_layer_name(&mut self, i: usize, name: String) {
        if let Some(l) = self.layers.get_mut(i) {
            l.name = name;
        }
    }

    /// Makes layer `i` the one that the tools draw on. Not an undo step.
    pub fn set_active_layer(&mut self, i: usize) -> bool {
        if i >= self.layers.len() || i == self.active {
            return false;
        }
        self.settle();
        self.park();
        self.active = i;
        self.unpark();
        true
    }

    fn insert_above_active(&mut self, layer: Layer) {
        let index = self.active + 1;
        let active = self.active;
        self.record(Entry::Remove { index, active });
        self.park();
        self.layers.insert(index, layer);
        self.active = index;
        self.unpark();
    }

    /// Adds a transparent layer above the active one and makes it active.
    pub fn add_layer(&mut self, name: String) -> bool {
        self.settle();
        if !self.can_add_layer() {
            return false;
        }
        let pixels = Canvas::new(self.canvas.w, self.canvas.h, [0; 4]);
        self.insert_above_active(Layer { name, visible: true, opacity: 255, pixels });
        true
    }

    /// Copies the active layer above itself and makes the copy active.
    pub fn duplicate_layer(&mut self, name: String) -> bool {
        self.settle();
        if !self.can_add_layer() {
            return false;
        }
        let l = &self.layers[self.active];
        let layer = Layer { name, visible: l.visible, opacity: l.opacity, pixels: self.canvas.clone() };
        self.insert_above_active(layer);
        true
    }

    /// Deletes the active layer; the one below it becomes active. The last layer stays.
    pub fn delete_layer(&mut self) -> bool {
        if self.layers.len() < 2 {
            return false;
        }
        self.settle();
        let index = self.active;
        self.park();
        let layer = self.layers.remove(index);
        self.active = index.saturating_sub(1);
        self.unpark();
        self.record(Entry::Insert { index, layer, active: index });
        true
    }

    fn set_props(&mut self, i: usize, visible: bool, opacity: u8) -> bool {
        let Some(l) = self.layers.get(i) else { return false };
        if l.visible == visible && l.opacity == opacity {
            return false;
        }
        self.settle();
        let l = &self.layers[i];
        let e = Entry::Props { index: i, visible: l.visible, opacity: l.opacity };
        self.record(e);
        self.layers[i].visible = visible;
        self.layers[i].opacity = opacity;
        true
    }

    /// Shows or hides layer `i` (one undo step).
    pub fn set_layer_visible(&mut self, i: usize, visible: bool) -> bool {
        let Some(op) = self.layers.get(i).map(|l| l.opacity) else { return false };
        self.set_props(i, visible, op)
    }

    /// Sets the opacity of layer `i` (one undo step).
    pub fn set_layer_opacity(&mut self, i: usize, opacity: u8) -> bool {
        let Some(v) = self.layers.get(i).map(|l| l.visible) else { return false };
        self.set_props(i, v, opacity)
    }

    /// Moves the active layer one place up (toward the top) or down; it stays active.
    pub fn move_layer(&mut self, up: bool) -> bool {
        let a = self.active;
        let b = if up { a + 1 } else { a.wrapping_sub(1) };
        if b >= self.layers.len() {
            return false;
        }
        self.settle();
        self.record(Entry::Swap { a, b, active: a });
        self.swap_layers(a, b, b);
        true
    }

    /// Composites the active layer (at its opacity) onto the layer below it,
    /// which keeps its name and visibility and becomes active at full opacity.
    /// A hidden active layer merges too: its pixels are never dropped.
    pub fn merge_down(&mut self) -> bool {
        let i = self.active;
        if i == 0 {
            return false;
        }
        self.settle();
        self.record_stack();
        self.park();
        let upper = self.layers.remove(i);
        let lower = &mut self.layers[i - 1];
        let (ou, ol) = (upper.opacity as u32, lower.opacity as u32);
        for (d, s) in lower.pixels.px.as_chunks_mut::<4>().0.iter_mut().zip(upper.pixels.px.as_chunks::<4>().0) {
            let below = if ol == 255 { *d } else { scale_px(*d, ol) };
            let above = if ou == 255 { *s } else { scale_px(*s, ou) };
            *d = if above[3] == 255 { above } else { over(below, above) };
        }
        lower.opacity = 255;
        self.active = i - 1;
        self.unpark();
        true
    }

    /// The composited pixel at (x, y): the visible layers bottom to top, each at its
    /// opacity. `floating` (a moved selection) shows on the active layer, and its
    /// origin shows `bg`, as they will be when it is stamped.
    fn composite_px(&self, x: i32, y: i32, floating: Option<&Selection>, bg: [u8; 4]) -> [u8; 4] {
        let mut acc = [0u8; 4];
        for (i, l) in self.layers.iter().enumerate() {
            if !l.visible || l.opacity == 0 {
                continue;
            }
            let mut p = if i == self.active { self.canvas.get(x, y) } else { l.pixels.get(x, y) };
            if i == self.active {
                if let Some(s) = floating {
                    if s.rect.contains(x, y) {
                        p = s.pixels.get(x - s.rect.x, y - s.rect.y);
                    } else if s.origin.is_some_and(|o| o.contains(x, y)) {
                        p = bg;
                    }
                }
            }
            if p == [0; 4] {
                continue;
            }
            if l.opacity < 255 {
                p = scale_px(p, l.opacity as u32);
            }
            acc = if p[3] == 255 { p } else { over(acc, p) };
        }
        acc
    }

    /// Writes the visible image of `r` into `dst` (the image's size, stride w * 4).
    /// One plain layer is a row copy; more layers composite, with a moved selection in place.
    pub fn render_into(&self, r: Rect, dst: &mut [u8]) {
        let r = r.intersect(&self.canvas.bounds());
        if r.is_empty() || dst.len() < self.canvas.px.len() {
            return;
        }
        let row = self.canvas.w as usize * 4;
        if self.is_simple() {
            let n = r.w as usize * 4;
            for y in r.y..r.bottom() {
                let o = y as usize * row + r.x as usize * 4;
                dst[o..o + n].copy_from_slice(&self.canvas.px[o..o + n]);
            }
            return;
        }
        let floating = self.sel.as_ref().filter(|s| s.moved);
        if floating.is_none() {
            // No floating pixels: index the visible layers' rows directly.
            let srcs: Vec<(&[u8], u32)> = self
                .layers
                .iter()
                .enumerate()
                .filter(|(_, l)| l.visible && l.opacity > 0)
                .map(|(i, l)| (if i == self.active { &self.canvas.px[..] } else { &l.pixels.px[..] }, l.opacity as u32))
                .collect();
            for y in r.y..r.bottom() {
                let o0 = y as usize * row + r.x as usize * 4;
                for o in (o0..o0 + r.w as usize * 4).step_by(4) {
                    let mut acc = [0u8; 4];
                    for &(px, op) in &srcs {
                        let mut p = [px[o], px[o + 1], px[o + 2], px[o + 3]];
                        if p == [0; 4] {
                            continue;
                        }
                        if op < 255 {
                            p = scale_px(p, op);
                        }
                        acc = if p[3] == 255 { p } else { over(acc, p) };
                    }
                    dst[o..o + 4].copy_from_slice(&acc);
                }
            }
            return;
        }
        let bg = self.bg_px();
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let o = y as usize * row + x as usize * 4;
                dst[o..o + 4].copy_from_slice(&self.composite_px(x, y, floating, bg));
            }
        }
    }

    /// The visible image as one canvas (Save, Copy of the whole image).
    pub fn composite(&self) -> Canvas {
        if self.is_simple() {
            return self.canvas.clone();
        }
        let mut c = Canvas::new(self.canvas.w, self.canvas.h, [0; 4]);
        let b = c.bounds();
        self.render_into(b, &mut c.px);
        c
    }

    /// Layer `i` scaled (nearest pixel) to fit a `max` x `max` box, for the Layers panel.
    pub fn thumbnail(&self, i: usize, max: i32) -> Canvas {
        let c = self.layer_canvas(i);
        if c.w <= 0 || c.h <= 0 || max <= 0 {
            return Canvas::default();
        }
        let k = max as f64 / c.w.max(c.h) as f64;
        let tw = ((c.w as f64 * k).round() as i32).clamp(1, max);
        let th = ((c.h as f64 * k).round() as i32).clamp(1, max);
        let mut out = Canvas::new(tw, th, [0; 4]);
        for y in 0..th {
            let sy = ((y as i64 * c.h as i64) / th as i64) as i32;
            for x in 0..tw {
                let sx = ((x as i64 * c.w as i64) / tw as i64) as i32;
                out.put(x, y, c.get(sx, sy));
            }
        }
        out
    }
}

// ------------------------------------------------------------------ text (GDI)

fn segoe_font(font_px: i32, quality: u8) -> windows_sys::Win32::Graphics::Gdi::HFONT {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfHeight = -font_px.max(1);
        lf.lfWeight = 400;
        lf.lfCharSet = DEFAULT_CHARSET;
        lf.lfQuality = quality;
        for (d, s) in lf.lfFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
            *d = s;
        }
        CreateFontIndirectW(&lf)
    }
}

/// White-on-black antialiased text in a w x h box: coverage 0..=255 per pixel.
fn render_text_coverage(w: i32, h: i32, text: &str, font_px: i32) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::*;
    if !size_ok(w, h) {
        return None;
    }
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(std::ptr::null_mut(), &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let old = SelectObject(dc, dib);
        let font = segoe_font(font_px, ANTIALIASED_QUALITY);
        let old_font = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00FF_FFFF);
        let w16: Vec<u16> = text.encode_utf16().collect();
        let mut rc = RECT { left: 0, top: 0, right: w, bottom: h };
        DrawTextW(dc, w16.as_ptr(), w16.len() as i32, &mut rc, DT_NOPREFIX | DT_EXPANDTABS | DT_WORDBREAK);
        GdiFlush();
        let src = std::slice::from_raw_parts(bits.cast::<u8>(), (w as usize) * (h as usize) * 4);
        let cov = src.as_chunks::<4>().0.iter().map(|p| p[0].max(p[1]).max(p[2])).collect();
        SelectObject(dc, old_font);
        DeleteObject(font);
        SelectObject(dc, old);
        DeleteDC(dc);
        DeleteObject(dib);
        Some(cov)
    }
}

/// The (width, height) in pixels that `text` needs at `font_px` in a box `w` wide.
pub fn measure_text(w: i32, text: &str, font_px: i32) -> (i32, i32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let font = segoe_font(font_px, ANTIALIASED_QUALITY);
        let old = SelectObject(dc, font);
        let probe = if text.is_empty() { "Ag" } else { text };
        let w16: Vec<u16> = probe.encode_utf16().collect();
        let mut rc = RECT { left: 0, top: 0, right: w.max(1), bottom: 0 };
        DrawTextW(dc, w16.as_ptr(), w16.len() as i32, &mut rc, DT_NOPREFIX | DT_EXPANDTABS | DT_WORDBREAK | DT_CALCRECT);
        SelectObject(dc, old);
        DeleteObject(font);
        DeleteDC(dc);
        (rc.right - rc.left, rc.bottom - rc.top)
    }
}

// ------------------------------------------------------------------ WIC

struct ComGuard(bool);

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

fn wic() -> Result<(ComGuard, windows::Win32::Graphics::Imaging::IWICImagingFactory), String> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    unsafe {
        let guard = ComGuard(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok());
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|e| format!("WIC: {e}"))?;
        Ok((guard, f))
    }
}

/// Scales with WIC (high-quality cubic, else Fant).
pub fn scale(src: &Canvas, w: i32, h: i32) -> Result<Canvas, String> {
    use windows::Win32::Graphics::Imaging::*;
    if !size_ok(w, h) || src.w <= 0 || src.h <= 0 {
        return Err(format!("{w} x {h}"));
    }
    let (_com, f) = wic()?;
    unsafe {
        let bmp = f
            .CreateBitmapFromMemory(src.w as u32, src.h as u32, &GUID_WICPixelFormat32bppPBGRA, (src.w * 4) as u32, &src.px)
            .map_err(|e| format!("WIC bitmap: {e}"))?;
        let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
        let mut last = String::new();
        for mode in [WICBitmapInterpolationModeHighQualityCubic, WICBitmapInterpolationModeFant] {
            let scaler = f.CreateBitmapScaler().map_err(|e| format!("WIC scaler: {e}"))?;
            match scaler.Initialize(&bmp, w as u32, h as u32, mode).and_then(|_| scaler.CopyPixels(std::ptr::null(), (w * 4) as u32, &mut out)) {
                Ok(()) => return Ok(Canvas { w, h, px: out }),
                Err(e) => last = e.to_string(),
            }
        }
        Err(format!("WIC scale: {last}"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SaveFormat {
    Png,
    Jpeg,
    Bmp,
}

/// The format that Save writes for this file name; None = Save as PNG instead.
pub fn format_for_path(path: &str) -> Option<SaveFormat> {
    let ext = std::path::Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some(SaveFormat::Png),
        "jpg" | "jpeg" | "jfif" | "jpe" => Some(SaveFormat::Jpeg),
        "bmp" | "dib" => Some(SaveFormat::Bmp),
        _ => None,
    }
}

/// The pixels in the format's layout: BGRA (straight) for PNG, BGR over white for the others.
fn encode_pixels(c: &Canvas, fmt: SaveFormat) -> (Vec<u8>, u32) {
    match fmt {
        SaveFormat::Png => {
            let mut v = Vec::with_capacity(c.px.len());
            for p in c.px.as_chunks::<4>().0.iter() {
                let s = unpremul([p[0], p[1], p[2], p[3]]);
                v.extend_from_slice(&[(s & 0xFF) as u8, (s >> 8) as u8, (s >> 16) as u8, (s >> 24) as u8]);
            }
            (v, (c.w * 4) as u32)
        }
        SaveFormat::Jpeg | SaveFormat::Bmp => {
            let mut v = Vec::with_capacity((c.w as usize) * (c.h as usize) * 3);
            for p in c.px.as_chunks::<4>().0.iter() {
                let p = over([255, 255, 255, 255], [p[0], p[1], p[2], p[3]]);
                v.extend_from_slice(&p[..3]);
            }
            (v, (c.w * 3) as u32)
        }
    }
}

/// Encodes to `path` with WIC (overwrites it).
pub fn encode_to_file(c: &Canvas, path: &str, fmt: SaveFormat) -> Result<(), String> {
    use windows::core::{GUID, HSTRING};
    use windows::Win32::Graphics::Imaging::*;
    if c.w <= 0 || c.h <= 0 {
        return Err("The image is empty.".into());
    }
    let (container, pixfmt) = match fmt {
        SaveFormat::Png => (GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA),
        SaveFormat::Jpeg => (GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR),
        SaveFormat::Bmp => (GUID_ContainerFormatBmp, GUID_WICPixelFormat24bppBGR),
    };
    let (buf, stride) = encode_pixels(c, fmt);
    let (_com, f) = wic()?;
    unsafe {
        let stream = f.CreateStream().map_err(|e| format!("WIC stream: {e}"))?;
        stream.InitializeFromFilename(&HSTRING::from(path), 0x4000_0000).map_err(|e| format!("{path}: {e}"))?;
        let enc = f.CreateEncoder(&container, std::ptr::null()).map_err(|e| format!("WIC encoder: {e}"))?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).map_err(|e| format!("WIC encoder: {e}"))?;
        let mut frame: Option<IWICBitmapFrameEncode> = None;
        let mut props = None;
        enc.CreateNewFrame(&mut frame, &mut props).map_err(|e| format!("WIC frame: {e}"))?;
        let frame = frame.ok_or("WIC frame")?;
        frame.Initialize(props.as_ref()).map_err(|e| format!("WIC frame: {e}"))?;
        frame.SetSize(c.w as u32, c.h as u32).map_err(|e| format!("WIC size: {e}"))?;
        let mut got: GUID = pixfmt;
        frame.SetPixelFormat(&mut got).map_err(|e| format!("WIC format: {e}"))?;
        if got != pixfmt {
            return Err("WIC: the encoder does not take this pixel format.".into());
        }
        frame.WritePixels(c.h as u32, stride, &buf).map_err(|e| format!("WIC write: {e}"))?;
        frame.Commit().map_err(|e| format!("WIC commit: {e}"))?;
        enc.Commit().map_err(|e| format!("WIC commit: {e}"))?;
    }
    Ok(())
}

/// Saves atomically: encode to a temp file in the same folder, then replace.
pub fn save_atomic(c: &Canvas, path: &str, fmt: SaveFormat) -> Result<(), String> {
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, ReplaceFileW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
    let p = std::path::Path::new(path);
    let dir = p.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.renotepad-tmp", std::process::id()));
    let tmp_s = tmp.to_string_lossy().into_owned();
    if let Err(e) = encode_to_file(c, &tmp_s, fmt) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let dst = crate::wide(path);
    let src = crate::wide(&tmp_s);
    let ok = unsafe {
        (p.exists() && ReplaceFileW(dst.as_ptr(), src.as_ptr(), std::ptr::null(), 0, std::ptr::null(), std::ptr::null()) != 0)
            || MoveFileExW(src.as_ptr(), dst.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) != 0
    };
    if ok {
        Ok(())
    } else {
        let e = std::io::Error::last_os_error();
        let _ = std::fs::remove_file(&tmp);
        Err(format!("{path}\n{e}"))
    }
}

// ------------------------------------------------------------------ clipboard

const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;

fn le32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// A packed CF_DIBV5 (bottom-up, 32bpp, straight alpha, BI_BITFIELDS).
pub fn canvas_to_dibv5(c: &Canvas) -> Vec<u8> {
    let mut v = Vec::with_capacity(124 + c.px.len());
    le32(&mut v, 124);
    le32(&mut v, c.w as u32);
    le32(&mut v, c.h as u32);
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&32u16.to_le_bytes());
    le32(&mut v, 3); // BI_BITFIELDS
    le32(&mut v, c.px.len() as u32);
    le32(&mut v, 2835);
    le32(&mut v, 2835);
    le32(&mut v, 0);
    le32(&mut v, 0);
    for m in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000] {
        le32(&mut v, m);
    }
    le32(&mut v, 0x7352_4742); // LCS_sRGB
    v.resize(v.len() + 36 + 12, 0); // endpoints + gamma
    le32(&mut v, 4); // LCS_GM_IMAGES
    le32(&mut v, 0);
    le32(&mut v, 0);
    le32(&mut v, 0);
    append_rows(&mut v, c);
    v
}

/// A packed CF_DIB (BITMAPINFOHEADER, bottom-up, 32bpp BI_RGB, straight alpha).
pub fn canvas_to_dib(c: &Canvas) -> Vec<u8> {
    let mut v = Vec::with_capacity(40 + c.px.len());
    le32(&mut v, 40);
    le32(&mut v, c.w as u32);
    le32(&mut v, c.h as u32);
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&32u16.to_le_bytes());
    le32(&mut v, 0);
    le32(&mut v, c.px.len() as u32);
    for _ in 0..4 {
        le32(&mut v, 0);
    }
    append_rows(&mut v, c);
    v
}

fn append_rows(v: &mut Vec<u8>, c: &Canvas) {
    let row = (c.w as usize) * 4;
    for y in (0..c.h as usize).rev() {
        for p in c.px[y * row..y * row + row].as_chunks::<4>().0.iter() {
            let s = unpremul([p[0], p[1], p[2], p[3]]);
            v.extend_from_slice(&[(s & 0xFF) as u8, (s >> 8) as u8, (s >> 16) as u8, (s >> 24) as u8]);
        }
    }
}

/// Reads a packed DIB (CF_DIB or CF_DIBV5). 24 and 32 bpp are read here; other
/// depths go through GDI.
pub fn dib_to_canvas(b: &[u8]) -> Option<Canvas> {
    let rd32 = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    let rd16 = |o: usize| b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]));
    let hsize = rd32(0)? as usize;
    if hsize < 40 || hsize > b.len() {
        return None;
    }
    let w = rd32(4)? as i32;
    let hraw = rd32(8)? as i32;
    let bpp = rd16(14)?;
    let comp = rd32(16)?;
    let clr_used = rd32(32)? as usize;
    let h = hraw.checked_abs()?;
    if !size_ok(w, h) {
        return None;
    }
    let top_down = hraw < 0;
    let masks = if comp == 3 && hsize == 40 { 12 } else { 0 };
    let colors = if bpp <= 8 && clr_used == 0 { 1usize << bpp } else { clr_used.min(256) };
    let off = hsize + masks + colors * 4;
    let mut out = Canvas::new(w, h, [0; 4]);
    if (bpp == 32 && (comp == 0 || comp == 3)) || (bpp == 24 && comp == 0) {
        let bytes = (bpp / 8) as usize;
        let stride = ((w as usize) * bytes + 3) & !3;
        if b.len() < off + stride * (h as usize) {
            return None;
        }
        let mut any_alpha = false;
        for y in 0..h as usize {
            let sy = if top_down { y } else { h as usize - 1 - y };
            let row = &b[off + sy * stride..off + sy * stride + (w as usize) * bytes];
            for x in 0..w as usize {
                let p = &row[x * bytes..x * bytes + bytes];
                let a = if bytes == 4 { p[3] } else { 255 };
                any_alpha |= bytes == 4 && a != 0;
                let i = (y * (w as usize) + x) * 4;
                out.px[i..i + 4].copy_from_slice(&[p[0], p[1], p[2], a]);
            }
        }
        // 32bpp with every alpha 0 means "no alpha": opaque.
        for p in out.px.as_chunks_mut::<4>().0.iter_mut() {
            if !any_alpha {
                p[3] = 255;
            }
            let s = rgba(p[2], p[1], p[0], p[3]);
            p.copy_from_slice(&premul(s));
        }
        return Some(out);
    }
    gdi_dib_to_canvas(b, off, w, h).map(|mut c| {
        for p in c.px.as_chunks_mut::<4>().0.iter_mut() {
            p[3] = 255;
        }
        c
    })
}

fn gdi_dib_to_canvas(b: &[u8], off: usize, w: i32, h: i32) -> Option<Canvas> {
    use windows_sys::Win32::Graphics::Gdi::*;
    if off >= b.len() {
        return None;
    }
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(std::ptr::null_mut(), &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let lines = SetDIBits(dc, dib, 0, h as u32, b.as_ptr().add(off).cast(), b.as_ptr().cast(), DIB_RGB_COLORS);
        let px = std::slice::from_raw_parts(bits.cast::<u8>(), (w as usize) * (h as usize) * 4).to_vec();
        DeleteDC(dc);
        DeleteObject(dib);
        (lines > 0).then_some(Canvas { w, h, px })
    }
}

/// Puts the image on the clipboard as CF_DIBV5 and CF_DIB.
pub fn copy_to_clipboard(owner: *mut core::ffi::c_void, c: &Canvas) -> bool {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::*;
    unsafe fn put(fmt: u32, data: &[u8]) -> bool {
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if h.is_null() {
            return false;
        }
        let p = GlobalLock(h);
        if p.is_null() {
            GlobalFree(h);
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast::<u8>(), data.len());
        GlobalUnlock(h);
        if SetClipboardData(fmt, h).is_null() {
            GlobalFree(h);
            return false;
        }
        true
    }
    unsafe {
        if OpenClipboard(owner) == 0 {
            return false;
        }
        EmptyClipboard();
        let a = put(CF_DIBV5, &canvas_to_dibv5(c));
        let b = put(CF_DIB, &canvas_to_dib(c));
        CloseClipboard();
        a && b
    }
}

pub fn clipboard_has_image() -> bool {
    use windows_sys::Win32::System::DataExchange::IsClipboardFormatAvailable;
    unsafe { IsClipboardFormatAvailable(CF_DIBV5) != 0 || IsClipboardFormatAvailable(CF_DIB) != 0 }
}

/// The clipboard's bitmap, if any.
pub fn paste_from_clipboard(owner: *mut core::ffi::c_void) -> Option<Canvas> {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;
    unsafe {
        if OpenClipboard(owner) == 0 {
            return None;
        }
        let mut out = None;
        for fmt in [CF_DIBV5, CF_DIB] {
            if IsClipboardFormatAvailable(fmt) == 0 {
                continue;
            }
            let h = GetClipboardData(fmt);
            if h.is_null() {
                continue;
            }
            let p = GlobalLock(h);
            if p.is_null() {
                continue;
            }
            let n = GlobalSize(h);
            let bytes = std::slice::from_raw_parts(p.cast::<u8>(), n);
            out = dib_to_canvas(bytes);
            GlobalUnlock(h);
            if out.is_some() {
                break;
            }
        }
        CloseClipboard();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba = rgba(255, 0, 0, 255);
    const BLUE: Rgba = rgba(0, 0, 255, 255);
    const WHITE: Rgba = rgba(255, 255, 255, 255);

    fn white(w: i32, h: i32) -> Editor {
        Editor::new(Canvas::new(w, h, premul(WHITE)))
    }

    fn at(e: &Editor, x: i32, y: i32) -> Rgba {
        unpremul(e.canvas.get(x, y))
    }

    fn style(fill: bool) -> ShapeStyle {
        ShapeStyle { outline: true, fill, size: 1, outline_color: RED, fill_color: BLUE }
    }

    fn temp(name: &str) -> String {
        let d = std::env::temp_dir().join(format!("renotepad-imgedit-{}-{name}", std::process::id()));
        d.to_string_lossy().into_owned()
    }

    #[test]
    fn premul_roundtrip_and_colorref() {
        for c in [RED, rgba(10, 200, 30, 128), rgba(0, 0, 0, 0), WHITE] {
            let back = unpremul(premul(c));
            if c >> 24 == 0 {
                assert_eq!(back, 0);
            } else {
                for s in [0, 8, 16, 24] {
                    assert!(((back >> s) & 0xFF).abs_diff((c >> s) & 0xFF) <= 2, "{c:08x} -> {back:08x}");
                }
            }
        }
        assert_eq!(colorref(rgba(1, 2, 3, 255)), 0x030201);
        assert_eq!(from_colorref(0x030201), rgba(1, 2, 3, 255));
    }

    #[test]
    fn selection_move_keeps_canvas_until_stamped() {
        let mut e = white(20, 20);
        e.canvas.fill_rect(Rect::new(2, 2, 4, 4), premul(RED));
        e.select(Rect::new(2, 2, 4, 4));
        e.move_selection_to(10, 10);
        // Floating: the canvas is untouched.
        assert_eq!(at(&e, 3, 3), RED);
        assert_eq!(at(&e, 11, 11), WHITE);
        assert!(e.is_modified());
        e.commit_selection();
        assert!(e.selection().is_none());
        assert_eq!(at(&e, 3, 3), WHITE, "vacated area gets Color 2");
        assert_eq!(at(&e, 11, 11), RED);
        assert!(e.undo());
        assert_eq!(at(&e, 3, 3), RED);
        assert_eq!(at(&e, 11, 11), WHITE);
    }

    #[test]
    fn selection_move_on_png_leaves_transparency() {
        let mut e = white(10, 10);
        e.transparent_bg = true;
        e.select(Rect::new(0, 0, 3, 3));
        e.move_selection_to(5, 5);
        e.commit_selection();
        assert_eq!(e.canvas.get(1, 1), [0, 0, 0, 0]);
    }

    #[test]
    fn undo_of_a_floating_move_only_drops_it() {
        let mut e = white(10, 10);
        e.select(Rect::new(0, 0, 3, 3));
        e.move_selection_to(5, 5);
        assert!(e.can_undo());
        assert!(e.undo());
        assert!(e.selection().is_none());
        assert!(!e.is_modified());
        assert_eq!(e.history().undo_len(), 0);
    }

    #[test]
    fn undo_during_an_operation_takes_back_only_that_operation() {
        let mut e = white(20, 20);
        let pen = Pen::pencil(1, rgba(255, 0, 0, 255));
        e.stroke(&pen, (1, 1), (5, 1));
        e.end();
        e.begin();
        e.stroke(&pen, (1, 9), (5, 9));
        assert!(e.can_undo() && !e.can_redo());
        assert!(!e.redo(), "redo waits for the end of the operation");
        assert!(e.undo());
        assert_eq!(at(&e, 3, 9), rgba(255, 255, 255, 255));
        assert_eq!(at(&e, 3, 1), rgba(255, 0, 0, 255), "the step before stays");
        assert!(e.undo());
        assert_eq!(at(&e, 3, 1), rgba(255, 255, 255, 255));
    }

    #[test]
    fn delete_and_cut_selection() {
        let mut e = white(10, 10);
        e.color2 = BLUE;
        e.canvas.fill_rect(Rect::new(0, 0, 10, 10), premul(RED));
        e.select(Rect::new(2, 2, 3, 3));
        e.delete_selection();
        assert_eq!(at(&e, 3, 3), BLUE);
        assert_eq!(at(&e, 6, 6), RED);
        e.select(Rect::new(6, 6, 2, 2));
        let cut = e.cut_selection().unwrap();
        assert_eq!((cut.w, cut.h), (2, 2));
        assert_eq!(unpremul(cut.get(0, 0)), RED);
        assert_eq!(at(&e, 6, 6), BLUE);
        e.undo();
        e.undo();
        assert_eq!(at(&e, 3, 3), RED);
        assert_eq!(at(&e, 6, 6), RED);
    }

    #[test]
    fn select_all_clips_and_paste_grows_canvas() {
        let mut e = white(4, 4);
        e.select_all();
        assert_eq!(e.selection().unwrap().rect, Rect::new(0, 0, 4, 4));
        e.select(Rect::new(-5, -5, 100, 100));
        assert_eq!(e.selection().unwrap().rect, Rect::new(0, 0, 4, 4));
        let img = Canvas::new(6, 3, premul(RED));
        assert!(e.paste(img, 0, 0));
        assert_eq!((e.width(), e.height()), (6, 4));
        e.commit_selection();
        assert_eq!(at(&e, 5, 2), RED);
        assert_eq!(at(&e, 5, 3), WHITE);
    }

    #[test]
    fn flood_fill_stops_at_borders_and_honors_tolerance() {
        let mut e = white(10, 10);
        e.draw_shape(Shape::Rect, (2, 2), (7, 7), &style(false));
        e.end();
        let d = e.flood_fill(4, 4, BLUE, 0);
        assert!(!d.is_empty());
        assert_eq!(at(&e, 4, 4), BLUE);
        assert_eq!(at(&e, 0, 0), WHITE, "outside the box stays");
        assert_eq!(at(&e, 2, 2), RED, "border stays");
        assert!(e.flood_fill(4, 4, BLUE, 0).is_empty(), "same color: no change");
        let mut g = white(4, 1);
        g.canvas.put(1, 0, premul(rgba(250, 250, 250, 255)));
        g.flood_fill(0, 0, RED, 0);
        assert_eq!(at(&g, 2, 0), WHITE);
        let mut g = white(4, 1);
        g.canvas.put(1, 0, premul(rgba(250, 250, 250, 255)));
        g.flood_fill(0, 0, RED, 8);
        assert_eq!(at(&g, 3, 0), RED);
        let mut big = white(1000, 1000);
        big.flood_fill(500, 500, RED, 0);
        assert_eq!(at(&big, 999, 999), RED);
    }

    #[test]
    fn shapes_draw_outline_and_fill() {
        for shape in Shape::ALL {
            let mut e = white(64, 64);
            let d = e.draw_shape(shape, (4, 4), (59, 59), &style(true));
            e.end();
            assert!(!d.is_empty(), "{shape:?} drew nothing");
            let reds = e.canvas.px.as_chunks::<4>().0.iter().filter(|p| unpremul([p[0], p[1], p[2], p[3]]) == RED).count();
            assert!(reds > 20, "{shape:?} outline: {reds}");
            if !shape.is_open() && !matches!(shape, Shape::Polygon | Shape::Lightning | Shape::RightTriangle) {
                assert_eq!(at(&e, 31, 31), BLUE, "{shape:?} fill at center");
            }
            if shape == Shape::RightTriangle {
                assert_eq!(at(&e, 15, 45), BLUE, "right triangle fill");
                assert_eq!(at(&e, 45, 15), WHITE, "right triangle: other half stays");
            }
            assert_eq!(at(&e, 0, 0), WHITE, "{shape:?} stays in its box");
        }
        let mut e = white(40, 40);
        let pts = bezier((2.0, 30.0), (10.0, 0.0), (30.0, 0.0), (38.0, 30.0));
        assert!(!e.draw_polyline(&pts, false, &style(false)).is_empty());
    }

    #[test]
    fn shape_preview_reset_restores_pixels() {
        let mut e = white(32, 32);
        e.begin();
        e.draw_shape(Shape::Oval, (2, 2), (30, 30), &style(true));
        let r = e.preview_reset();
        assert!(!r.is_empty());
        assert!(e.canvas.px.as_chunks::<4>().0.iter().all(|p| *p == [255, 255, 255, 255]));
        e.draw_shape(Shape::Rect, (2, 2), (5, 5), &style(false));
        e.end();
        assert_eq!(e.history().undo_len(), 1);
        assert_eq!(at(&e, 2, 2), RED);
    }

    #[test]
    fn pencil_eraser_and_highlighter() {
        let mut e = white(20, 20);
        e.stroke(&Pen::pencil(1, RED), (0, 0), (19, 19));
        e.end();
        assert_eq!(at(&e, 10, 10), RED);
        assert_eq!(at(&e, 10, 11), WHITE);
        let bg = e.bg_px();
        e.stroke(&Pen::eraser(2, bg), (10, 10), (10, 10));
        e.end();
        assert_eq!(at(&e, 10, 10), WHITE);
        // A highlighter stroke that crosses itself has one even tint.
        let pen = Pen::brush(BrushKind::Highlighter, 1, BLUE);
        e.stroke(&pen, (0, 5), (19, 5));
        e.stroke(&pen, (19, 5), (0, 5));
        e.end();
        let p = at(&e, 12, 5);
        let red = (p >> 16) & 0xFF;
        assert!(red < 255 && red > 100, "{p:08x}");
        assert_eq!(p, at(&e, 13, 5));
        for k in BrushKind::ALL {
            for s in SIZES {
                let mut g = white(40, 40);
                let d = g.stroke(&Pen::brush(k, s, RED), (20, 20), (20, 20));
                g.end();
                assert!(!d.is_empty() && at(&g, 20, 20) != WHITE, "{k:?} {s}");
            }
        }
    }

    #[test]
    fn crop_rotate_flip() {
        let mut e = white(6, 4);
        e.canvas.put(0, 0, premul(RED));
        e.rotate(Rotation::Right90);
        assert_eq!((e.width(), e.height()), (4, 6));
        assert_eq!(at(&e, 3, 0), RED);
        e.rotate(Rotation::Left90);
        assert_eq!(at(&e, 0, 0), RED);
        e.rotate(Rotation::Half);
        assert_eq!(at(&e, 5, 3), RED);
        e.flip(true);
        assert_eq!(at(&e, 0, 3), RED);
        e.flip(false);
        assert_eq!(at(&e, 0, 0), RED);
        e.select(Rect::new(0, 0, 2, 3));
        assert!(e.crop_to_selection());
        assert_eq!((e.width(), e.height()), (2, 3));
        assert_eq!(at(&e, 0, 0), RED);
        while e.undo() {}
        assert_eq!((e.width(), e.height()), (6, 4));
        assert_eq!(at(&e, 0, 0), RED);
        assert!(!e.is_modified());
        assert!(e.redo());
        assert_eq!((e.width(), e.height()), (4, 6));
    }

    #[test]
    fn wic_resize_scales_with_quality() {
        let mut e = white(40, 20);
        e.canvas.fill_rect(Rect::new(0, 0, 20, 20), premul(RED));
        e.resize(80, 40).unwrap();
        assert_eq!((e.width(), e.height()), (80, 40));
        assert_eq!(at(&e, 10, 20), RED);
        assert_eq!(at(&e, 70, 20), WHITE);
        e.resize(10, 5).unwrap();
        assert_eq!((e.width(), e.height()), (10, 5));
        assert!(e.resize(0, 5).is_err());
        assert!(e.resize(MAX_SIDE + 1, 5).is_err());
        e.undo();
        assert_eq!((e.width(), e.height()), (80, 40));
    }

    #[test]
    fn undo_history_is_capped_by_steps_and_bytes() {
        let mut e = Editor::with_limits(Canvas::new(10, 10, premul(WHITE)), 5, usize::MAX);
        for i in 0..12 {
            e.stroke(&Pen::pencil(1, RED), (i % 10, 0), (i % 10, 0));
            e.end();
        }
        assert_eq!(e.history().undo_len(), 5);
        let mut n = 0;
        while e.undo() {
            n += 1;
        }
        assert_eq!(n, 5);
        // A full 100x100 canvas is 40 000 bytes; the cap keeps two.
        let mut e = Editor::with_limits(Canvas::new(100, 100, premul(WHITE)), 100, 90_000);
        for _ in 0..6 {
            e.flip(true);
        }
        assert_eq!(e.history().undo_len(), 2);
        assert!(e.history().bytes() <= 90_000);
        // The newest step stays even when it alone is over the cap.
        let mut e = Editor::with_limits(Canvas::new(100, 100, premul(WHITE)), 100, 10);
        e.flip(true);
        assert_eq!(e.history().undo_len(), 1);
        e.undo();
        assert!(e.can_redo());
        e.flip(false);
        assert!(!e.can_redo(), "a new step clears redo");
        // The default caps.
        let mut e = white(64, 64);
        for _ in 0..(HISTORY_MAX_STEPS + 5) {
            e.flip(true);
        }
        assert_eq!(e.history().undo_len(), HISTORY_MAX_STEPS);
    }

    #[test]
    fn modified_tracks_save_point_through_undo_redo() {
        let mut e = white(5, 5);
        assert!(!e.is_modified());
        e.flip(true);
        assert!(e.is_modified());
        e.mark_saved();
        assert!(!e.is_modified());
        e.undo();
        assert!(e.is_modified());
        e.redo();
        assert!(!e.is_modified());
        e.undo();
        e.flip(false);
        assert!(e.is_modified());
    }

    #[test]
    fn text_draws_antialiased_glyphs() {
        let mut e = white(120, 40);
        let d = e.draw_text(Rect::new(2, 2, 116, 36), "Hello", 24, RED);
        assert!(!d.is_empty());
        let reds = e.canvas.px.as_chunks::<4>().0.iter().filter(|p| p[2] > 200 && p[1] < 60).count();
        assert!(reds > 20, "{reds}");
        assert!(e.draw_text(Rect::new(0, 0, 10, 10), "   ", 12, RED).is_empty());
        let (w, h) = measure_text(500, "Hi", 24);
        assert!(w > 0 && h >= 20);
    }

    #[test]
    fn dib_roundtrip_for_clipboard() {
        let mut c = Canvas::new(3, 2, premul(RED));
        c.put(2, 1, premul(rgba(0, 0, 255, 128)));
        for dib in [canvas_to_dibv5(&c), canvas_to_dib(&c)] {
            let back = dib_to_canvas(&dib).unwrap();
            assert_eq!((back.w, back.h), (3, 2));
            assert_eq!(unpremul(back.get(0, 0)), RED);
            let p = unpremul(back.get(2, 1));
            assert_eq!(p >> 24, 128);
            assert!(p & 0xFF >= 250);
        }
        // 24bpp, top-down, padded rows.
        let mut v = Vec::new();
        v.extend_from_slice(&40u32.to_le_bytes());
        v.extend_from_slice(&1u32.to_le_bytes());
        v.extend_from_slice(&(-2i32).to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&24u16.to_le_bytes());
        v.resize(40, 0);
        v.extend_from_slice(&[0, 0, 255, 0, 255, 0, 0, 0]);
        let c = dib_to_canvas(&v).unwrap();
        assert_eq!(unpremul(c.get(0, 0)), RED);
        assert_eq!(unpremul(c.get(0, 1)), BLUE);
        assert!(dib_to_canvas(&[1, 2, 3]).is_none());
    }

    #[test]
    fn save_roundtrip_png_jpeg_bmp() {
        let mut c = Canvas::new(16, 8, premul(WHITE));
        c.fill_rect(Rect::new(0, 0, 8, 8), premul(RED));
        c.put(15, 7, [0, 0, 0, 0]);
        for (ext, fmt) in [("png", SaveFormat::Png), ("jpg", SaveFormat::Jpeg), ("bmp", SaveFormat::Bmp)] {
            let path = temp(&format!("rt.{ext}"));
            assert_eq!(format_for_path(&path), Some(fmt));
            std::fs::write(&path, b"old contents").unwrap();
            save_atomic(&c, &path, fmt).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let dec = crate::image_view::decode_raster(&bytes).unwrap();
            assert_eq!((dec.width, dec.height), (16, 8), "{ext}");
            let p = |x: usize, y: usize| {
                let i = (y * 16 + x) * 4;
                unpremul([dec.pbgra[i], dec.pbgra[i + 1], dec.pbgra[i + 2], dec.pbgra[i + 3]])
            };
            let red = p(3, 3);
            assert!((red >> 16) & 0xFF > 230 && (red >> 8) & 0xFF < 30, "{ext} {red:08x}");
            let corner = p(15, 7);
            if fmt == SaveFormat::Png {
                assert_eq!(corner >> 24, 0, "PNG keeps transparency");
            } else {
                assert!(corner & 0xFF > 230, "{ext}: transparency flattens on white");
            }
            let tmp_name = format!("rt.{ext}.{}.renotepad-tmp", std::process::id());
            let dir = std::path::Path::new(&path).parent().unwrap();
            let leftover = std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()).any(|e| e.file_name().to_string_lossy().ends_with(&tmp_name));
            assert!(!leftover, "temp file left behind");
            let _ = std::fs::remove_file(&path);
        }
        assert_eq!(format_for_path("a.gif"), None);
        assert_eq!(format_for_path("a.svg"), None);
        assert!(save_atomic(&c, "Z:\\no\\such\\dir\\x.png", SaveFormat::Png).is_err());
    }

    // -------------------------------------------------- layers

    /// The visible (composited) color at (x, y).
    fn vis(e: &Editor, x: i32, y: i32) -> Rgba {
        e.pick(x, y).unwrap()
    }

    fn names(e: &Editor) -> Vec<String> {
        e.layers().iter().map(|l| l.name.clone()).collect()
    }

    #[test]
    fn one_layer_is_the_fast_path() {
        let mut e = white(8, 4);
        e.canvas.put(1, 1, premul(RED));
        assert!(e.is_simple());
        assert_eq!(e.layer_count(), 1);
        assert_eq!(e.composite(), e.canvas);
        let mut dst = vec![0u8; e.canvas.px.len()];
        e.render_into(e.canvas.bounds(), &mut dst);
        assert_eq!(dst, e.canvas.px);
        assert!(matches!(e.flatten(), Cow::Borrowed(_)), "one plain layer saves without a copy");
        assert!(!e.delete_layer(), "the last layer stays");
        assert!(!e.merge_down() && !e.move_layer(true) && !e.move_layer(false));
        assert!(!e.can_undo());
    }

    #[test]
    fn layers_composite_bottom_to_top_with_opacity_and_visibility() {
        let mut e = white(10, 10);
        assert!(e.add_layer("Layer 2".into()));
        assert_eq!((e.layer_count(), e.active_layer()), (2, 1));
        assert!(!e.is_simple());
        assert!(e.canvas.px.iter().all(|&b| b == 0), "a new layer is transparent");
        assert_eq!(vis(&e, 3, 3), WHITE);
        // Tools draw on the active layer only.
        e.stroke(&Pen::pencil(1, RED), (3, 3), (6, 3));
        e.end();
        assert_eq!(vis(&e, 4, 3), RED);
        assert_eq!(unpremul(e.layer_canvas(0).get(4, 3)), WHITE, "the bottom layer is untouched");
        // Opacity 50 %: red over white.
        assert!(e.set_layer_opacity(1, 128));
        let p = vis(&e, 4, 3);
        assert_eq!((p >> 16) & 0xFF, 255);
        assert!(((p >> 8) & 0xFF).abs_diff(127) <= 2, "{p:08x}");
        // Hidden: the layer below shows.
        assert!(e.set_layer_visible(1, false));
        assert_eq!(vis(&e, 4, 3), WHITE);
        assert!(!e.set_layer_visible(1, false), "no change, no step");
        // Hide the bottom too: transparent.
        assert!(e.set_layer_visible(0, false));
        assert_eq!(vis(&e, 4, 3) >> 24, 0);
        // Undo walks back through the visibility and opacity steps.
        assert!(e.undo());
        assert!(e.undo());
        assert_eq!(e.layers()[1].opacity, 128);
        assert!(e.layers()[1].visible);
        assert!(e.undo());
        assert_eq!(vis(&e, 4, 3), RED);
        assert!(e.redo());
        assert_eq!(e.layers()[1].opacity, 128);
        // The row loop of render_into and the per-pixel composite agree.
        let flat = e.composite();
        for (x, y) in [(0, 0), (4, 3), (6, 3), (9, 9)] {
            assert_eq!(unpremul(flat.get(x, y)), vis(&e, x, y), "({x}, {y})");
        }
        // A floating selection on the upper layer shows in the composite at its new place.
        let mut e = white(10, 10);
        e.add_layer("L2".into());
        e.canvas.fill_rect(Rect::new(0, 0, 2, 2), premul(BLUE));
        e.select(Rect::new(0, 0, 2, 2));
        e.move_selection_to(5, 5);
        let mut dst = vec![0u8; e.canvas.px.len()];
        e.render_into(e.canvas.bounds(), &mut dst);
        let at_px = |x: usize, y: usize| unpremul([dst[(y * 10 + x) * 4], dst[(y * 10 + x) * 4 + 1], dst[(y * 10 + x) * 4 + 2], dst[(y * 10 + x) * 4 + 3]]);
        assert_eq!(at_px(5, 5), BLUE);
        assert_eq!(at_px(0, 0), WHITE, "the vacated place shows the layer below");
    }

    #[test]
    fn add_delete_duplicate_reorder_and_undo() {
        let mut e = white(6, 6);
        e.set_layer_name(0, "Background".into());
        e.add_layer("A".into());
        e.canvas.put(1, 1, premul(RED));
        e.duplicate_layer("A copy".into());
        assert_eq!(names(&e), ["Background", "A", "A copy"]);
        assert_eq!(e.active_layer(), 2);
        assert_eq!(unpremul(e.canvas.get(1, 1)), RED, "the copy has the pixels");
        assert!(!e.move_layer(true), "the top layer can't go up");
        assert!(e.move_layer(false));
        assert_eq!(names(&e), ["Background", "A copy", "A"]);
        assert_eq!(e.active_layer(), 1, "the moved layer stays active");
        assert!(e.set_active_layer(2));
        assert!(e.delete_layer());
        assert_eq!(names(&e), ["Background", "A copy"]);
        assert_eq!(e.active_layer(), 1);
        assert!(e.set_active_layer(0));
        e.canvas.put(0, 0, premul(BLUE));
        assert_eq!(unpremul(e.layer_canvas(1).get(1, 1)), RED, "switching keeps each layer's pixels");
        // Undo all: back to one white layer, unmodified.
        while e.undo() {}
        assert_eq!(names(&e), ["Background"]);
        assert_eq!(e.active_layer(), 0);
        assert!(!e.is_modified());
        // Redo all: the same stack again.
        while e.redo() {}
        assert_eq!(names(&e), ["Background", "A copy"]);
        assert_eq!(unpremul(e.layer_canvas(1).get(1, 1)), RED);
        // The layer cap.
        let mut e = white(2, 2);
        for i in 1..MAX_LAYERS {
            assert!(e.add_layer(format!("L{i}")));
        }
        assert!(!e.can_add_layer());
        assert!(!e.add_layer("over".into()) && !e.duplicate_layer("over".into()));
        assert_eq!(e.layer_count(), MAX_LAYERS);
    }

    #[test]
    fn merge_down_composites_and_undoes() {
        let mut e = white(4, 4);
        e.add_layer("top".into());
        e.canvas.fill_rect(Rect::new(0, 0, 2, 4), premul(RED));
        e.set_layer_opacity(1, 128);
        let before = e.composite();
        assert!(e.merge_down());
        assert_eq!((e.layer_count(), e.active_layer()), (1, 0));
        assert!(e.is_simple());
        let after = e.composite();
        for (a, b) in before.px.iter().zip(after.px.iter()) {
            assert!(a.abs_diff(*b) <= 1, "merge keeps the look");
        }
        assert_eq!(vis(&e, 3, 0), WHITE);
        assert!(e.undo());
        assert_eq!(e.layer_count(), 2);
        assert_eq!(e.active_layer(), 1);
        assert_eq!(e.layers()[1].opacity, 128);
        assert_eq!(unpremul(e.layer_canvas(0).get(0, 0)), WHITE, "the lower layer is back as it was");
        assert!(e.redo());
        assert_eq!(e.layer_count(), 1);
        assert!(e.set_active_layer(0) || e.active_layer() == 0);
        assert!(!e.merge_down(), "nothing below the bottom layer");
    }

    #[test]
    fn whole_image_ops_change_every_layer_together() {
        let mut e = white(6, 4);
        e.add_layer("top".into());
        e.canvas.put(0, 0, premul(RED));
        e.rotate(Rotation::Right90);
        for i in 0..2 {
            let c = e.layer_canvas(i);
            assert_eq!((c.w, c.h), (4, 6), "layer {i}");
        }
        assert_eq!(vis(&e, 3, 0), RED);
        e.flip(true);
        assert_eq!(vis(&e, 0, 0), RED);
        e.select(Rect::new(0, 0, 2, 3));
        assert!(e.crop_to_selection());
        for i in 0..2 {
            assert_eq!((e.layer_canvas(i).w, e.layer_canvas(i).h), (2, 3));
        }
        e.resize(4, 6).unwrap();
        for i in 0..2 {
            assert_eq!((e.layer_canvas(i).w, e.layer_canvas(i).h), (4, 6));
        }
        // A paste that grows the image grows every layer: white below, clear above.
        assert!(e.paste(Canvas::new(8, 2, premul(BLUE)), 0, 0));
        e.commit_selection();
        assert_eq!((e.layer_canvas(0).w, e.layer_canvas(1).w), (8, 8));
        assert_eq!(unpremul(e.layer_canvas(0).get(7, 5)), WHITE);
        assert_eq!(e.layer_canvas(1).get(7, 5), [0; 4]);
        while e.undo() {}
        assert_eq!(e.layer_count(), 1);
        assert_eq!((e.width(), e.height()), (6, 4));
        assert!(!e.is_modified());
    }

    #[test]
    fn eraser_and_delete_on_an_upper_layer_make_it_clear() {
        let mut e = white(8, 8);
        e.transparent_bg = false; // a JPEG: the bottom layer erases to Color 2
        e.color2 = BLUE;
        e.add_layer("top".into());
        e.canvas.fill_rect(Rect::new(0, 0, 8, 8), premul(RED));
        assert_eq!(e.bg_px(), [0; 4]);
        e.stroke(&Pen::eraser(2, e.bg_px()), (4, 4), (4, 4));
        e.end();
        assert_eq!(vis(&e, 4, 4), WHITE, "the erased hole shows the layer below");
        e.select(Rect::new(0, 0, 2, 2));
        e.delete_selection();
        assert_eq!(vis(&e, 0, 0), WHITE);
        e.set_active_layer(0);
        assert_eq!(e.bg_px(), premul(BLUE));
    }

    #[test]
    fn flattened_save_composites_visible_layers() {
        let mut e = white(16, 8);
        e.set_layer_visible(0, false);
        e.add_layer("top".into());
        e.canvas.fill_rect(Rect::new(0, 0, 8, 8), premul(RED));
        e.add_layer("hidden".into());
        e.canvas.fill_rect(Rect::new(0, 0, 16, 8), premul(BLUE));
        e.set_layer_visible(2, false);
        for (ext, fmt) in [("png", SaveFormat::Png), ("jpg", SaveFormat::Jpeg)] {
            let path = temp(&format!("layers.{ext}"));
            let flat = e.flatten().into_owned();
            save_atomic(&flat, &path, fmt).unwrap();
            let dec = crate::image_view::decode_raster(&std::fs::read(&path).unwrap()).unwrap();
            let p = |x: usize, y: usize| {
                let i = (y * 16 + x) * 4;
                unpremul([dec.pbgra[i], dec.pbgra[i + 1], dec.pbgra[i + 2], dec.pbgra[i + 3]])
            };
            let red = p(3, 3);
            assert!((red >> 16) & 0xFF > 230 && red & 0xFF < 30, "{ext}: the visible layer shows, the hidden blue does not: {red:08x}");
            let right = p(12, 4);
            if fmt == SaveFormat::Png {
                assert_eq!(right >> 24, 0, "PNG keeps the transparency of the hidden bottom layer");
            } else {
                assert!(right & 0xFF > 230 && (right >> 16) & 0xFF > 230, "JPEG flattens on white: {right:08x}");
            }
            let _ = std::fs::remove_file(&path);
        }
        assert_eq!(e.layer_count(), 3, "Save keeps the layers");
    }

    #[test]
    fn layer_history_respects_the_byte_cap() {
        // 100x100 = 40 000 bytes a layer; a merge records both layers (80 000).
        let mut e = Editor::with_limits(Canvas::new(100, 100, premul(WHITE)), 100, 100_000);
        e.add_layer("a".into());
        e.merge_down();
        e.flip(true);
        assert!(e.history().bytes() <= 100_000 || e.history().undo_len() == 1);
        let t = e.thumbnail(0, 20);
        assert_eq!((t.w, t.h), (20, 20));
        let wide = Editor::new(Canvas::new(40, 10, premul(RED)));
        let t = wide.thumbnail(0, 20);
        assert_eq!((t.w, t.h), (20, 5));
        assert_eq!(unpremul(t.get(10, 2)), RED);
    }
}

#[cfg(test)]
mod unsaved_tests {
    use super::*;

    #[test]
    fn an_image_from_the_clipboard_stays_modified_until_saved() {
        let mut e = Editor::new(Canvas::new(4, 4, [255; 4]));
        assert!(!e.is_modified());
        e.mark_unsaved();
        assert!(e.is_modified());
        e.select_all();
        e.delete_selection();
        assert!(e.undo());
        assert!(e.is_modified(), "undo back to the first state is still not on disk");
        e.mark_saved();
        assert!(!e.is_modified());
    }
}
