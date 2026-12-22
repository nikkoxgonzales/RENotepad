//! Native Windows 10/11 Direct2D PDF viewer with Firefox-style basic editing and printing.
//! Uses built-in Windows.Data.Pdf (PdfDocument) + Win32 COM PdfCreateRenderer ->
//! IPdfRendererNative::RenderPageToDeviceContext directly into Direct2D, and lopdf
//! (src/pdf_edit.rs) to save Text, Draw (Ink), Highlight, Image and Shape annotations
//! back into PDFs. The ribbon at the top (Navigate, Annotate, Style, Colors, Actions)
//! uses the Windows 11 Paint look of src/ribbon.rs, as the image editor does.

use crate::pdf_edit::{self, History, PdfAnnotation, ShapeKind};
use crate::ribbon::{self, arc, circle, BtnState, Op};
use crate::{dialogs, i18n, muldiv, theme, wide};
use std::collections::VecDeque;
use std::sync::OnceLock;
use windows::core::{Interface, HRESULT, HSTRING};
use windows::Data::Pdf::PdfDocument;
use windows::Storage::StorageFile;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_COLOR_F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_MULTI_THREADED,
    D2D1_MAP_OPTIONS_READ,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11Multithread, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::WinRT::Pdf::{IPdfRendererNative, PDF_RENDER_PARAMS};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows_sys::Win32::Foundation::{FreeLibrary, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Controls::{SetScrollInfo, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR,
    VK_RETURN, VK_RIGHT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Posted to main window when page, zoom, tool, or modified state changes (wparam = pdf_view HWND).
pub const WM_PDF_STATUS: u32 = WM_APP + 13;
/// Posted to main window when user clicks Save on the PDF toolbar.
pub const WM_PDF_SAVE: u32 = WM_APP + 14;
/// Posted to main window when user clicks Print on the PDF toolbar.
pub const WM_PDF_PRINT: u32 = WM_APP + 15;

/// Drives the view without the mouse (UI tests): wparam = command, lparam = argument (`test_cmd`).
pub const WM_PDF_CMD: u32 = WM_APP + 52;

const WM_PDF_COMMIT_TEXT: u32 = WM_APP + 30;
const WM_PDF_CANCEL_TEXT: u32 = WM_APP + 31;

const CLASS: &str = "RENotepadPdfView";
const MIN_ZOOM: f64 = 0.25;
const MAX_ZOOM: f64 = 8.0; // >400% crisp vector zoom
const PAGE_GAP: i32 = 16;
const CANVAS_PAD: i32 = 20;
const MAX_FULL_PAGE_DIM: u32 = 2800;
const MAX_CACHE_BYTES: usize = 64 * 1024 * 1024;

/// The ten colors of the Colors group (two rows of five).
const PALETTE: [[u8; 3]; 10] = [
    [31, 31, 31],    // Ink black
    [217, 48, 37],   // Red
    [26, 115, 232],  // Blue
    [251, 192, 45],  // Highlight yellow
    [52, 168, 83],   // Green
    [255, 109, 0],   // Orange
    [142, 36, 170],  // Purple
    [0, 172, 193],   // Teal
    [128, 128, 128], // Gray
    [255, 255, 255], // White
];
const BLACK: [u8; 3] = PALETTE[0];
const YELLOW: [u8; 3] = PALETTE[3];
/// Stroke widths (page DIPs) of Draw and Shapes.
const STROKES: [f32; 3] = [2.0, 4.0, 8.0];
/// Text sizes in points.
const FONT_PTS: [i32; 6] = [10, 12, 14, 18, 24, 36];
const CUSTOM_SLOTS: usize = 5;

pub fn is_pdf(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ZoomMode {
    FitWidth,
    FitPage,
    Manual(f64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PdfTool {
    Pan,
    Text,
    Draw,
    Highlight,
    Erase,
    Shape,
}

impl PdfTool {
    const ALL: [PdfTool; 6] = [PdfTool::Pan, PdfTool::Text, PdfTool::Draw, PdfTool::Highlight, PdfTool::Erase, PdfTool::Shape];

    fn name(self) -> &'static str {
        let t = i18n::tr();
        match self {
            PdfTool::Pan => t.pdf_tool_hand,
            PdfTool::Text => t.pdf_tool_text,
            PdfTool::Draw => t.pdf_tool_draw,
            PdfTool::Highlight => t.pdf_tool_highlight,
            PdfTool::Erase => t.pdf_tool_eraser,
            PdfTool::Shape => t.pdf_tool_shapes,
        }
    }
}

/// A button (or label) of the ribbon.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Tool(PdfTool),
    Image,
    ShapeKind(usize),
    ZoomOut,
    /// The zoom percent; a click sets 100%.
    ZoomLabel,
    ZoomIn,
    FitWidth,
    PrevPage,
    /// "page / pages": text only, never a click target.
    PageLabel,
    NextPage,
    Stroke(usize),
    FontSize,
    ActiveColor,
    Palette(usize),
    Custom(usize),
    EditColors,
    Undo,
    Redo,
    Save,
    Print,
    /// The arrows at the ends of a ribbon too wide for the view.
    ScrollLeft,
    ScrollRight,
}

fn shape_name(i: usize) -> String {
    i18n::tr().pdf_shape_names.split('|').nth(i).unwrap_or("").to_string()
}

fn hit_name(h: Hit) -> String {
    let t = i18n::tr();
    let s = match h {
        Hit::Tool(tool) => tool.name(),
        Hit::Image => t.pdf_insert_image,
        Hit::ShapeKind(i) => return shape_name(i),
        Hit::ZoomOut => t.pdf_zoom_out,
        Hit::ZoomLabel => t.pdf_zoom_reset,
        Hit::ZoomIn => t.pdf_zoom_in,
        Hit::FitWidth => t.pdf_fit_width,
        Hit::PrevPage => t.pdf_prev_page,
        Hit::PageLabel => t.pdf_group_navigate,
        Hit::NextPage => t.pdf_next_page,
        Hit::Stroke(i) => return t.pdf_stroke.replace("{n}", &STROKES[i].to_string()),
        Hit::FontSize => t.pdf_font_size,
        Hit::ActiveColor => t.pdf_active_color,
        Hit::Palette(i) => return format!("#{:02X}{:02X}{:02X}", PALETTE[i][0], PALETTE[i][1], PALETTE[i][2]),
        Hit::Custom(_) | Hit::EditColors => t.pdf_edit_colors,
        Hit::Undo => t.pdf_undo,
        Hit::Redo => t.pdf_redo,
        Hit::Save => t.pdf_save,
        Hit::Print => t.pdf_print,
        Hit::ScrollLeft => t.img_scroll_left,
        Hit::ScrollRight => t.img_scroll_right,
    };
    s.to_string()
}

/// The ribbon's buttons and groups for one width.
struct RibbonLayout {
    items: Vec<(Hit, RECT)>,
    groups: Vec<(&'static str, i32, i32)>,
    /// Where the groups may paint: the whole ribbon, or the part between the scroll arrows.
    clip: RECT,
    /// 0 = the ribbon fits; else the largest `ribbon_scroll`.
    scroll_max: i32,
}

fn rc(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

type Items = Vec<(Hit, RECT)>;

/// Lays out the five groups at `dpi` for a view `width` px wide, scrolled by `scroll` px.
fn ribbon_layout(width: i32, dpi: u32, scroll: i32) -> RibbonLayout {
    let s = |v: i32| muldiv(v, dpi as i32, 96);
    let t = i18n::tr();
    let (top, row2, small, full, gap) = (s(4), s(36), s(28), s(60), s(10));
    let mut items: Items = Vec::new();
    let mut groups = Vec::new();
    let mut x = s(6);
    let mut group = |items: &mut Items, x: &mut i32, label: &'static str, f: &dyn Fn(&mut Items, i32) -> i32| {
        let w = f(items, *x);
        groups.push((label, *x, *x + w));
        *x += w + gap * 2;
    };
    group(&mut items, &mut x, t.pdf_group_navigate, &|it, x| {
        it.push((Hit::Tool(PdfTool::Pan), rc(x, top, s(44), full)));
        let x2 = x + s(48);
        it.push((Hit::ZoomOut, rc(x2, top, s(28), small)));
        it.push((Hit::ZoomLabel, rc(x2 + s(30), top, s(48), small)));
        it.push((Hit::ZoomIn, rc(x2 + s(80), top, s(28), small)));
        it.push((Hit::FitWidth, rc(x2 + s(110), top, s(28), small)));
        it.push((Hit::PrevPage, rc(x2, row2, s(28), small)));
        it.push((Hit::PageLabel, rc(x2 + s(30), row2, s(78), small)));
        it.push((Hit::NextPage, rc(x2 + s(110), row2, s(28), small)));
        s(48 + 138)
    });
    group(&mut items, &mut x, t.pdf_group_annotate, &|it, x| {
        let grid = [Hit::Tool(PdfTool::Text), Hit::Tool(PdfTool::Draw), Hit::Tool(PdfTool::Highlight), Hit::Tool(PdfTool::Erase), Hit::Image, Hit::Tool(PdfTool::Shape)];
        for (i, h) in grid.into_iter().enumerate() {
            let (col, row) = ((i % 3) as i32, i / 3);
            it.push((h, rc(x + col * s(34), if row == 0 { top } else { row2 }, s(32), small)));
        }
        let xg = x + s(106);
        for i in 0..ShapeKind::ALL.len() {
            let (col, row) = ((i % 2) as i32, (i / 2) as i32);
            it.push((Hit::ShapeKind(i), rc(xg + col * s(20), top + row * s(20), s(20), s(20))));
        }
        s(106 + 40)
    });
    group(&mut items, &mut x, t.pdf_group_style, &|it, x| {
        for i in 0..STROKES.len() {
            it.push((Hit::Stroke(i), rc(x + i as i32 * s(32), top, s(30), small)));
        }
        it.push((Hit::FontSize, rc(x, row2, s(94), small)));
        s(94)
    });
    group(&mut items, &mut x, t.pdf_group_colors, &|it, x| {
        it.push((Hit::ActiveColor, rc(x, top, s(42), full)));
        let x0 = x + s(46);
        for i in 0..PALETTE.len() {
            let (col, row) = ((i % 5) as i32, (i / 5) as i32);
            it.push((Hit::Palette(i), rc(x0 + col * s(20), top + row * s(20), s(20), s(20))));
        }
        for j in 0..CUSTOM_SLOTS {
            it.push((Hit::Custom(j), rc(x0 + j as i32 * s(20), top + s(40), s(20), s(20))));
        }
        it.push((Hit::EditColors, rc(x0 + s(104), top, s(44), full)));
        s(46 + 104 + 44)
    });
    group(&mut items, &mut x, t.pdf_group_actions, &|it, x| {
        it.push((Hit::Undo, rc(x, top, s(32), small)));
        it.push((Hit::Redo, rc(x + s(34), top, s(32), small)));
        it.push((Hit::Save, rc(x, row2, s(32), small)));
        it.push((Hit::Print, rc(x + s(34), row2, s(32), small)));
        s(66)
    });
    let total = x - gap * 2 + s(6);
    let ov = ribbon::overflow(&mut items, &mut groups, total, width, scroll, dpi);
    if ov.scroll_max > 0 {
        items.push((Hit::ScrollLeft, ov.left));
        items.push((Hit::ScrollRight, ov.right));
    }
    RibbonLayout { items, groups, clip: ov.clip, scroll_max: ov.scroll_max }
}

// ------------------------------------------------------------------ ribbon icons

/// Icon ids, in a range of their own in ribbon.rs's shared icon cache.
const IC_BASE: u32 = 0x5044_0000;
const IC_HAND: u32 = IC_BASE + 1;
const IC_ZOOM_OUT: u32 = IC_BASE + 2;
const IC_ZOOM_IN: u32 = IC_BASE + 3;
const IC_FIT_WIDTH: u32 = IC_BASE + 4;
const IC_PREV: u32 = IC_BASE + 5;
const IC_NEXT: u32 = IC_BASE + 6;
const IC_TEXT: u32 = IC_BASE + 7;
const IC_DRAW: u32 = IC_BASE + 8;
const IC_HIGHLIGHT: u32 = IC_BASE + 9;
const IC_ERASER: u32 = IC_BASE + 10;
const IC_IMAGE: u32 = IC_BASE + 11;
const IC_WHEEL: u32 = IC_BASE + 12;
const IC_UNDO: u32 = IC_BASE + 13;
const IC_REDO: u32 = IC_BASE + 14;
const IC_SAVE: u32 = IC_BASE + 15;
const IC_PRINT: u32 = IC_BASE + 16;
const IC_CHEVRON: u32 = IC_BASE + 17;
const IC_SHAPE0: u32 = IC_BASE + 0x100;
const IC_STROKE0: u32 = IC_BASE + 0x200;

fn mirror(ops: Vec<Op>) -> Vec<Op> {
    let flip = |p: Vec<(f32, f32)>| p.into_iter().map(|(x, y)| (ribbon::GRID - x, y)).collect();
    ops.into_iter()
        .map(|op| match op {
            Op::Line(p, c, w) => Op::Line(flip(p), c, w),
            Op::Fill(p) => Op::Fill(flip(p)),
            Op::FillColor(p, c) => Op::FillColor(flip(p), c),
            Op::LineColor(p, c, w, col) => Op::LineColor(flip(p), c, w, col),
        })
        .collect()
}

fn magnifier(plus: bool) -> Vec<Op> {
    let mut v = vec![
        Op::Line(circle(8.5, 8.5, 5.5, 5.5), true, 1.5),
        Op::Line(vec![(12.5, 12.5), (18.0, 18.0)], false, 2.2),
        Op::Line(vec![(6.0, 8.5), (11.0, 8.5)], false, 1.5),
    ];
    if plus {
        v.push(Op::Line(vec![(8.5, 6.0), (8.5, 11.0)], false, 1.5));
    }
    v
}

fn shape_icon(kind: ShapeKind) -> Vec<Op> {
    let w = 1.5;
    match kind {
        ShapeKind::Line => vec![Op::Line(vec![(3.0, 17.0), (17.0, 3.0)], false, w)],
        ShapeKind::Arrow => vec![Op::Line(vec![(3.0, 17.0), (14.5, 5.5)], false, w), Op::Fill(vec![(17.5, 2.5), (10.0, 4.5), (15.5, 10.0)])],
        ShapeKind::Rectangle => vec![Op::Line(vec![(3.0, 5.0), (17.0, 5.0), (17.0, 15.0), (3.0, 15.0)], true, w)],
        ShapeKind::Oval => vec![Op::Line(circle(10.0, 10.0, 7.5, 5.5), true, w)],
        ShapeKind::Check => vec![Op::Line(vec![(3.0, 10.5), (8.0, 15.5), (17.0, 4.5)], false, 1.8)],
    }
}

fn icon_ops(id: u32) -> Vec<Op> {
    let w = 1.5;
    match id {
        IC_HAND => vec![
            Op::Line(vec![(6.5, 10.0), (6.5, 4.5)], false, 2.0),
            Op::Line(vec![(9.5, 9.0), (9.5, 3.0)], false, 2.0),
            Op::Line(vec![(12.5, 9.0), (12.5, 3.5)], false, 2.0),
            Op::Line(vec![(15.5, 10.0), (15.5, 5.5)], false, 2.0),
            Op::Line(vec![(6.5, 10.0), (15.5, 10.0), (15.5, 13.5), (12.5, 18.0), (8.0, 18.0), (3.0, 12.0), (4.5, 10.5)], true, w),
        ],
        IC_ZOOM_OUT => magnifier(false),
        IC_ZOOM_IN => magnifier(true),
        IC_FIT_WIDTH => vec![
            Op::Line(vec![(2.5, 4.0), (2.5, 16.0)], false, w),
            Op::Line(vec![(17.5, 4.0), (17.5, 16.0)], false, w),
            Op::Line(vec![(5.5, 10.0), (14.5, 10.0)], false, w),
            Op::Line(vec![(8.0, 7.5), (5.5, 10.0), (8.0, 12.5)], false, w),
            Op::Line(vec![(12.0, 7.5), (14.5, 10.0), (12.0, 12.5)], false, w),
        ],
        IC_PREV => vec![Op::Line(vec![(5.0, 12.5), (10.0, 7.5), (15.0, 12.5)], false, 1.6)],
        IC_NEXT => vec![Op::Line(vec![(5.0, 7.5), (10.0, 12.5), (15.0, 7.5)], false, 1.6)],
        IC_TEXT => vec![Op::Line(vec![(4.0, 17.0), (10.0, 3.0), (16.0, 17.0)], false, 1.7), Op::Line(vec![(6.5, 12.0), (13.5, 12.0)], false, 1.7)],
        IC_DRAW => vec![
            Op::Line(vec![(3.0, 14.0), (4.5, 9.5), (12.5, 1.5), (15.5, 4.5), (7.5, 12.5)], true, w),
            Op::Fill(vec![(3.0, 14.0), (4.0, 11.0), (6.0, 13.0)]),
            Op::Line(vec![(3.0, 18.0), (7.0, 16.0), (11.0, 18.0), (15.0, 16.0), (18.0, 17.5)], false, 1.3),
        ],
        IC_HIGHLIGHT => vec![
            Op::Line(vec![(6.0, 12.0), (13.0, 3.0), (17.0, 6.5), (10.0, 15.5)], true, w),
            Op::Fill(vec![(6.0, 12.0), (10.0, 15.5), (7.0, 17.0), (4.5, 14.5)]),
            Op::FillColor(vec![(9.0, 17.5), (18.5, 17.5), (18.5, 19.5), (9.0, 19.5)], 0xFFFB_C02D),
        ],
        IC_ERASER => vec![
            Op::Line(vec![(2.5, 12.5), (10.5, 4.5), (16.5, 10.5), (8.5, 18.5)], true, w),
            Op::Fill(vec![(2.5, 12.5), (6.5, 8.5), (12.5, 14.5), (8.5, 18.5)]),
            Op::Line(vec![(9.0, 18.5), (18.0, 18.5)], false, 1.2),
        ],
        IC_IMAGE => vec![
            Op::Line(vec![(2.5, 4.0), (17.5, 4.0), (17.5, 16.0), (2.5, 16.0)], true, w),
            Op::Fill(vec![(4.0, 14.8), (8.5, 9.5), (11.5, 12.8), (13.5, 10.8), (16.0, 14.8)]),
            Op::Fill(circle(13.5, 7.5, 1.6, 1.6)),
        ],
        IC_WHEEL => ribbon::wheel_ops(),
        IC_UNDO => {
            let mut p = vec![(5.0, 8.0), (12.0, 8.0)];
            p.extend(arc(12.0, 12.0, 4.0, -90.0, 90.0));
            p.push((7.0, 16.0));
            vec![Op::Line(p, false, 1.6), Op::Line(vec![(8.0, 4.5), (4.5, 8.0), (8.0, 11.5)], false, 1.6)]
        }
        IC_REDO => mirror(icon_ops(IC_UNDO)),
        IC_SAVE => vec![
            Op::Line(vec![(3.0, 3.0), (14.5, 3.0), (17.0, 5.5), (17.0, 17.0), (3.0, 17.0)], true, w),
            Op::Line(vec![(6.5, 3.0), (6.5, 7.5), (13.0, 7.5), (13.0, 3.0)], false, 1.3),
            Op::Line(vec![(6.0, 17.0), (6.0, 11.5), (14.0, 11.5), (14.0, 17.0)], false, 1.3),
        ],
        IC_PRINT => vec![
            Op::Line(vec![(6.0, 7.5), (6.0, 2.5), (14.0, 2.5), (14.0, 7.5)], false, w),
            Op::Line(vec![(5.5, 14.5), (2.5, 14.5), (2.5, 7.5), (17.5, 7.5), (17.5, 14.5), (14.5, 14.5)], false, w),
            Op::Line(vec![(6.0, 12.0), (14.0, 12.0), (14.0, 17.5), (6.0, 17.5)], true, w),
        ],
        IC_CHEVRON => ribbon::chevron_ops(),
        id if (IC_SHAPE0..IC_SHAPE0 + ShapeKind::ALL.len() as u32).contains(&id) => shape_icon(ShapeKind::ALL[(id - IC_SHAPE0) as usize]),
        id if (IC_STROKE0..IC_STROKE0 + STROKES.len() as u32).contains(&id) => {
            let wide_px = [1.2, 2.6, 4.6][(id - IC_STROKE0) as usize];
            vec![Op::Line(vec![(3.0, 10.0), (17.0, 10.0)], false, wide_px)]
        }
        _ => Vec::new(),
    }
}

fn draw_icon(dc: HDC, r: RECT, id: u32, px: i32, color: u32) {
    ribbon::icon(dc, r, id, px, color, &|| icon_ops(id));
}

/// A color as straight 0xAARRGGBB for ribbon swatches.
fn argb(c: [u8; 3]) -> u32 {
    0xFF00_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32
}

/// What the mouse is drawing now, painted over the page until it is committed.
#[derive(Clone, Copy)]
struct Live<'a> {
    ink: Option<&'a (usize, Vec<(f32, f32)>)>,
    hl: Option<(usize, f32, f32, f32, f32)>,
    shape: Option<(usize, f32, f32, f32, f32)>,
    kind: ShapeKind,
    color: [u8; 3],
    stroke: f32,
}

impl Live<'_> {
    const NONE: Live<'static> = Live { ink: None, hl: None, shape: None, kind: ShapeKind::Line, color: BLACK, stroke: 2.0 };
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug)]
enum ImageDrag {
    Move {
        idx: usize,
        page: usize,
        start_x: f32,
        start_y: f32,
        orig_x: f32,
        orig_y: f32,
    },
    Resize {
        idx: usize,
        page: usize,
        corner: Corner,
        orig_x: f32,
        orig_y: f32,
        orig_w: f32,
        orig_h: f32,
    },
}

const PDF_DLL_NAME: &str = "windows.data.pdf.dll";
const PDF_CREATE_RENDERER_PROC: &[u8] = b"PdfCreateRenderer\0";

type PdfCreateRendererFn = unsafe extern "system" fn(
    p_device: *mut std::ffi::c_void,
    pp_renderer: *mut *mut std::ffi::c_void,
) -> i32;

/// Dynamically loads `PdfCreateRenderer` from `windows.data.pdf.dll` at runtime so
/// `RENotepad.exe` does not statically import `windows.data.pdf.dll` (which may be
/// absent on Windows 10 LTSC or stripped 22H2 installations).
fn load_pdf_create_renderer_from(
    dll_name: &str,
    proc_name: &[u8],
) -> Result<PdfCreateRendererFn, String> {
    if !proc_name.ends_with(b"\0") {
        return Err("Invalid PDF renderer symbol name.".into());
    }
    unsafe {
        let lib = LoadLibraryExW(
            wide(dll_name).as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if lib.is_null() {
            return Err(format!(
                "PDF viewing is not available on this Windows installation ({dll_name} not found)."
            ));
        }
        let Some(proc) = GetProcAddress(lib, proc_name.as_ptr()) else {
            FreeLibrary(lib);
            let sym = std::str::from_utf8(&proc_name[..proc_name.len() - 1])
                .unwrap_or("PdfCreateRenderer");
            return Err(format!(
                "PDF viewing is not available on this Windows installation ({sym} not found in {dll_name})."
            ));
        };
        Ok(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            PdfCreateRendererFn,
        >(proc))
    }
}

fn pdf_create_renderer_fn() -> Result<PdfCreateRendererFn, String> {
    static FN: OnceLock<Result<PdfCreateRendererFn, String>> = OnceLock::new();
    FN.get_or_init(|| load_pdf_create_renderer_from(PDF_DLL_NAME, PDF_CREATE_RENDERER_PROC))
        .clone()
}

fn create_pdf_renderer(dxgi: &IDXGIDevice) -> Result<IPdfRendererNative, String> {
    let create_fn = pdf_create_renderer_fn()?;
    unsafe {
        let mut raw: *mut std::ffi::c_void = std::ptr::null_mut();
        let hr = HRESULT(create_fn(dxgi.as_raw(), &mut raw));
        hr.ok()
            .map_err(|e| format!("PdfCreateRenderer failed: {e}"))?;
        if raw.is_null() {
            return Err("PdfCreateRenderer returned a null renderer.".into());
        }
        Ok(IPdfRendererNative::from_raw(raw))
    }
}

/// The Direct3D / Direct2D objects that one PDF renderer draws with.
struct D2dDevice {
    // Held for the lifetime of the renderer (the tests read them).
    _d3d: ID3D11Device,
    _d2d_factory: ID2D1Factory1,
    _d2d_device: ID2D1Device,
    d2d_ctx: ID2D1DeviceContext,
    renderer: IPdfRendererNative,
}

/// An error of one render: the message, and if the device is gone (the next
/// render must build a new device).
struct RenderFail {
    msg: String,
    device_lost: bool,
}

impl RenderFail {
    fn new(what: &str, e: windows::core::Error) -> Self {
        Self { msg: format!("{what} failed: {e}"), device_lost: is_device_lost(e.code()) }
    }
}

/// D2DERR_RECREATE_TARGET and the DXGI device-removed family: the device and
/// every resource made from it are dead.
fn is_device_lost(hr: HRESULT) -> bool {
    matches!(
        hr.0 as u32,
        0x8899_000C // D2DERR_RECREATE_TARGET
            | 0x887A_0005 // DXGI_ERROR_DEVICE_REMOVED
            | 0x887A_0006 // DXGI_ERROR_DEVICE_HUNG
            | 0x887A_0007 // DXGI_ERROR_DEVICE_RESET
            | 0x887A_0020 // DXGI_ERROR_DRIVER_INTERNAL_ERROR
    )
}

/// Make the D3D11 device for PDF rendering. WARP (the software rasterizer)
/// comes first: each page goes back to the CPU for a GDI blit, so a GPU gives
/// no gain, and the GPU path crashed in the NVIDIA user-mode driver
/// (nvwgf2umx.dll) and in d2d1.dll on PDFs with many images. The hardware
/// device is only a fallback when WARP is missing.
fn create_d3d_device() -> Result<ID3D11Device, String> {
    let mut last = String::new();
    for driver in [D3D_DRIVER_TYPE_WARP, D3D_DRIVER_TYPE_HARDWARE] {
        let mut d3d: Option<ID3D11Device> = None;
        let hr = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )
        };
        match (hr, d3d) {
            (Ok(()), Some(d3d)) => return Ok(d3d),
            (Err(e), _) => last = e.to_string(),
            (Ok(()), None) => last = "no device".into(),
        }
    }
    Err(format!("D3D11 device creation failed: {last}"))
}

impl D2dDevice {
    fn new() -> Result<Self, String> {
        unsafe {
            let d3d = create_d3d_device()?;
            // The PDF renderer decodes images on its own worker threads with this
            // device. Serialize every use of the immediate context.
            let ctx = d3d
                .GetImmediateContext()
                .map_err(|e| format!("D3D11 immediate context failed: {e}"))?;
            let mt: ID3D11Multithread = ctx
                .cast()
                .map_err(|e| format!("ID3D11Multithread cast failed: {e}"))?;
            let _ = mt.SetMultithreadProtected(true);
            let dxgi: IDXGIDevice = d3d.cast().map_err(|e| format!("IDXGIDevice cast failed: {e}"))?;
            // Multi-threaded: Direct2D takes its lock around each use of the
            // shared D3D device, also by the renderer's worker threads.
            let d2d_factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;
            let d2d_device = d2d_factory
                .CreateDevice(&dxgi)
                .map_err(|e| format!("D2D1 CreateDevice failed: {e}"))?;
            let d2d_ctx = d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| format!("D2D1 CreateDeviceContext failed: {e}"))?;
            let renderer = create_pdf_renderer(&dxgi)?;
            Ok(Self { _d3d: d3d, _d2d_factory: d2d_factory, _d2d_device: d2d_device, d2d_ctx, renderer })
        }
    }

    fn render(
        &self,
        page_unk: &windows::core::IUnknown,
        src_rect: D2D_RECT_F,
        w: u32,
        h: u32,
    ) -> Result<Vec<u8>, RenderFail> {
        unsafe {
            let target_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let target: ID2D1Bitmap1 = self
                .d2d_ctx
                .CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &target_props)
                .map_err(|e| RenderFail::new("CreateBitmap(target)", e))?;

            let staging_props = D2D1_BITMAP_PROPERTIES1 {
                bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: std::mem::ManuallyDrop::new(None),
                ..target_props
            };
            let staging: ID2D1Bitmap1 = self
                .d2d_ctx
                .CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &staging_props)
                .map_err(|e| RenderFail::new("CreateBitmap(staging)", e))?;

            self.d2d_ctx.SetTarget(&target);
            self.d2d_ctx.BeginDraw();
            let white = D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
            self.d2d_ctx.Clear(Some(&white));

            let params = PDF_RENDER_PARAMS {
                SourceRect: src_rect,
                DestinationWidth: w,
                DestinationHeight: h,
                BackgroundColor: D2D_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
                IgnoreHighContrast: true,
            };
            let render_res = self
                .renderer
                .RenderPageToDeviceContext(page_unk, &self.d2d_ctx, Some(&params));
            // EndDraw and SetTarget(None) run on every path, so the context never
            // stays in a draw or holds the target after this call.
            let end_res = self.d2d_ctx.EndDraw(None, None);
            self.d2d_ctx.SetTarget(None);

            end_res.map_err(|e| RenderFail::new("Direct2D EndDraw", e))?;
            render_res.map_err(|e| RenderFail::new("RenderPageToDeviceContext", e))?;

            staging
                .CopyFromBitmap(None, &target, None)
                .map_err(|e| RenderFail::new("CopyFromBitmap", e))?;
            let mapped = staging
                .Map(D2D1_MAP_OPTIONS_READ)
                .map_err(|e| RenderFail::new("staging Map", e))?;

            let row_bytes = (w as usize) * 4;
            let mut pixels = vec![0u8; row_bytes * (h as usize)];
            if !mapped.bits.is_null() && mapped.pitch as usize >= row_bytes {
                for y in 0..(h as usize) {
                    let src = mapped.bits.add(y * mapped.pitch as usize);
                    let dst = pixels.as_mut_ptr().add(y * row_bytes);
                    std::ptr::copy_nonoverlapping(src, dst, row_bytes);
                }
            }
            let _ = staging.Unmap();
            if mapped.bits.is_null() || (mapped.pitch as usize) < row_bytes {
                return Err(RenderFail { msg: "staging Map gave no pixels".into(), device_lost: false });
            }
            Ok(pixels)
        }
    }
}

/// The PDF page renderer. It builds its device on first use, and builds a new
/// one after a device loss, so a lost device does not blank the view for good.
struct D2dPdfEngine {
    dev: std::cell::RefCell<Option<D2dDevice>>,
}

impl D2dPdfEngine {
    fn new() -> Result<Self, String> {
        let dev = D2dDevice::new()?;
        Ok(Self { dev: std::cell::RefCell::new(Some(dev)) })
    }

    fn render_region(
        &self,
        doc: &PdfDocument,
        page_index: u32,
        src_rect: D2D_RECT_F,
        out_w: u32,
        out_h: u32,
    ) -> Result<Vec<u8>, String> {
        let r = src_rect;
        if ![r.left, r.top, r.right, r.bottom].iter().all(|v| v.is_finite())
            || r.right <= r.left
            || r.bottom <= r.top
        {
            return Err(format!(
                "Invalid PDF source rectangle ({}, {}, {}, {}).",
                r.left, r.top, r.right, r.bottom
            ));
        }
        let w = out_w.max(1);
        let h = out_h.max(1);
        let page = doc
            .GetPage(page_index)
            .map_err(|e| format!("GetPage({page_index}) failed: {e}"))?;
        let page_unk: windows::core::IUnknown = page
            .cast()
            .map_err(|e| format!("PdfPage IUnknown cast failed: {e}"))?;

        // One retry on a new device after a device loss.
        let mut last = String::new();
        for _ in 0..2 {
            let mut slot = self.dev.borrow_mut();
            if slot.is_none() {
                *slot = Some(D2dDevice::new()?);
            }
            let dev = slot.as_ref().expect("device was just built");
            match dev.render(&page_unk, src_rect, w, h) {
                Ok(px) => return Ok(px),
                Err(f) if f.device_lost => {
                    *slot = None;
                    last = f.msg;
                }
                Err(f) => return Err(f.msg),
            }
        }
        Err(last)
    }
}

struct CachedPage {
    page_index: usize,
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

struct PendingText {
    hwnd: HWND,
    page: usize,
    x_dip: f32,
    y_dip: f32,
    color: [u8; 3],
    font_size: f32,
}

/// Cached full-window double-buffer for PDF painting: memory DC + top-down
/// 32bpp DIB section, rebuilt only when the client size changes. Rebuilding
/// per WM_PAINT zeroed a whole-window bitmap on every mouse-move scroll.
/// On OOM partial failure every handle made so far is freed.
struct PdfBackBuffer {
    mem_dc: HDC,
    dib: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl PdfBackBuffer {
    const fn empty() -> Self {
        Self {
            mem_dc: std::ptr::null_mut(),
            dib: std::ptr::null_mut(),
            old_bmp: std::ptr::null_mut(),
            bits: std::ptr::null_mut(),
            w: 0,
            h: 0,
        }
    }

    /// Return the memory DC for a w x h surface, (re)allocating only when the
    /// cached size differs. Null on OOM (callers skip the paint).
    unsafe fn ensure(&mut self, hdc: HDC, w: i32, h: i32) -> HDC {
        if self.mem_dc.is_null() || self.w != w || self.h != h {
            self.release();
            let mem = CreateCompatibleDC(hdc);
            if mem.is_null() {
                return std::ptr::null_mut();
            }
            let (dib, bits) = create_dib_32(mem, w, h);
            if dib.is_null() || bits.is_null() {
                // create_dib_32 already freed any partial DIB; only the DC remains.
                DeleteDC(mem);
                return std::ptr::null_mut();
            }
            let old_bmp = SelectObject(mem, dib);
            self.mem_dc = mem;
            self.dib = dib;
            self.old_bmp = old_bmp;
            self.bits = bits;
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
            if !self.dib.is_null() {
                DeleteObject(self.dib);
                self.dib = std::ptr::null_mut();
            }
            DeleteDC(self.mem_dc);
            self.mem_dc = std::ptr::null_mut();
        } else if !self.dib.is_null() {
            DeleteObject(self.dib);
            self.dib = std::ptr::null_mut();
        }
        self.bits = std::ptr::null_mut();
        self.w = 0;
        self.h = 0;
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.mem_dc.is_null() && self.dib.is_null()
    }
}

impl Drop for PdfBackBuffer {
    fn drop(&mut self) {
        unsafe { self.release() };
    }
}

struct PdfState {
    path: String,
    /// Bytes of the file on disk (read at open and after Save).
    file_size: u64,
    doc: Option<PdfDocument>,
    engine: Option<D2dPdfEngine>,
    error: Option<String>,
    /// Original page sizes in DIPs (96 DPI).
    page_sizes: Vec<(f64, f64)>,
    zoom_mode: ZoomMode,
    effective_scale: f64,
    dpi: u32,
    scroll_x: i32,
    scroll_y: i32,
    current_page: usize,
    dragging: bool,
    drag_start: (i32, i32),
    drag_scroll: (i32, i32),
    cache: VecDeque<CachedPage>,
    cache_bytes: usize,
    font: HFONT,
    back_buf: PdfBackBuffer,
    // Editing state
    tool: PdfTool,
    color: [u8; 3],
    /// Colors picked in the color dialog, newest first.
    custom: [Option<[u8; 3]>; CUSTOM_SLOTS],
    /// The color dialog's own 16 custom colors.
    cust16: [u32; 16],
    shape: ShapeKind,
    stroke_idx: usize,
    font_idx: usize,
    hover_btn: Option<Hit>,
    tracking: bool,
    /// How far (px) the ribbon is scrolled left when it overflows the view.
    ribbon_scroll: i32,
    annotations: Vec<PdfAnnotation>,
    history: History,
    active_ink: Option<(usize, Vec<(f32, f32)>)>,
    active_hl: Option<(usize, f32, f32, f32, f32)>,
    active_shape: Option<(usize, f32, f32, f32, f32)>,
    pending_text: Option<PendingText>,
    selected_ann: Option<usize>,
    image_drag: Option<ImageDrag>,
    /// The dragged image as it was when the drag started (one undo step per drag).
    drag_before: Option<PdfAnnotation>,
}

impl PdfState {
    fn release_font(&mut self) -> bool {
        unsafe {
            if !self.font.is_null() {
                let ok = DeleteObject(self.font) != 0;
                self.font = std::ptr::null_mut();
                ok
            } else {
                false
            }
        }
    }
}

impl Drop for PdfState {
    fn drop(&mut self) {
        self.release_font();
        unsafe { self.back_buf.release() };
    }
}

impl PdfState {
    fn s(&self, px: i32) -> i32 {
        muldiv(px, self.dpi as i32, 96)
    }

    fn tb_h(&self) -> i32 {
        if self.error.is_some() { 0 } else { self.s(ribbon::HEIGHT) }
    }

    fn dpi_factor(&self) -> f64 {
        (self.dpi.max(96) as f64) / 96.0
    }

    fn page_count(&self) -> usize {
        self.page_sizes.len()
    }

    fn active_color(&self) -> [u8; 3] {
        self.color
    }

    fn stroke(&self) -> f32 {
        STROKES[self.stroke_idx.min(STROKES.len() - 1)]
    }

    /// The text size in page DIPs (points * 96 / 72).
    fn font_dip(&self) -> f32 {
        FONT_PTS[self.font_idx.min(FONT_PTS.len() - 1)] as f32 * 96.0 / 72.0
    }

    fn live(&self) -> Live<'_> {
        Live {
            ink: self.active_ink.as_ref(),
            hl: self.active_hl,
            shape: self.active_shape,
            kind: self.shape,
            color: self.color,
            stroke: self.stroke(),
        }
    }

    fn layout(&self, width: i32) -> RibbonLayout {
        ribbon_layout(width, self.dpi, self.ribbon_scroll)
    }

    /// A change of the annotations: repaint, and tell the app (title, status, menus).
    unsafe fn changed(&self, hwnd: HWND) {
        InvalidateRect(hwnd, std::ptr::null(), 0);
        PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
    }

    fn add(&mut self, ann: PdfAnnotation) -> usize {
        self.history.add(&mut self.annotations, ann)
    }

    /// Removes the annotation at `pos` as one undo step, and keeps the selection on the same one.
    fn remove_at(&mut self, pos: usize) {
        if self.history.remove(&mut self.annotations, pos).is_some() {
            self.selected_ann = match self.selected_ann {
                Some(sel) if sel == pos => None,
                Some(sel) if sel > pos => Some(sel - 1),
                other => other,
            };
            self.image_drag = None;
            self.drag_before = None;
        }
    }

    /// Undo (`redo` false) or redo. A text box being typed is dropped first by undo.
    unsafe fn undo_redo(&mut self, hwnd: HWND, redo: bool) -> bool {
        if !redo && self.pending_text.is_some() {
            self.cancel_pending_text(hwnd);
            return true;
        }
        let done = if redo { self.history.redo(&mut self.annotations) } else { self.history.undo(&mut self.annotations) };
        if done {
            self.selected_ann = None;
            self.image_drag = None;
            self.drag_before = None;
            self.changed(hwnd);
        }
        done
    }

    unsafe fn invalidate_ribbon(&self, hwnd: HWND) {
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut cr);
        cr.bottom = self.tb_h();
        InvalidateRect(hwnd, &cr, 0);
    }

    /// Scrolls an overflowing ribbon by `delta` px (negative = toward the left end).
    unsafe fn scroll_ribbon(&mut self, hwnd: HWND, delta: i32) {
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut cr);
        let max = self.layout(cr.right).scroll_max;
        let next = (self.ribbon_scroll.clamp(0, max) + delta).clamp(0, max);
        if next != self.ribbon_scroll {
            self.ribbon_scroll = next;
            self.hover_btn = None;
            self.invalidate_ribbon(hwnd);
        }
    }

    /// Sets the active color and keeps it in the custom row when it is not a palette color.
    fn set_color(&mut self, c: [u8; 3]) {
        self.color = c;
        if !PALETTE.contains(&c) && !self.custom.contains(&Some(c)) {
            self.custom.rotate_right(1);
            self.custom[0] = Some(c);
        }
    }

    unsafe fn edit_colors(&mut self, hwnd: HWND) {
        let init = theme::rgb(self.color[0], self.color[1], self.color[2]);
        let mut cust = self.cust16;
        let picked = ribbon::choose_color(GetParent(hwnd), init, &mut cust);
        self.cust16 = cust;
        if let Some(c) = picked {
            self.set_color([(c & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, ((c >> 16) & 0xFF) as u8]);
        }
    }

    unsafe fn pick_font_size(&mut self, hwnd: HWND, at: RECT) {
        let t = i18n::tr();
        let m = CreatePopupMenu();
        for (i, pt) in FONT_PTS.iter().enumerate() {
            let label = wide(&t.pdf_font_pt.replace("{n}", &pt.to_string()));
            let flags = MF_STRING | if i == self.font_idx { MF_CHECKED } else { MF_UNCHECKED };
            AppendMenuW(m, flags, i + 1, label.as_ptr());
        }
        let mut pt = POINT { x: at.left, y: at.bottom };
        ClientToScreen(hwnd, &mut pt);
        let cmd = TrackPopupMenuEx(m, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_NONOTIFY, pt.x, pt.y, hwnd, std::ptr::null()) as usize;
        DestroyMenu(m);
        if (1..=FONT_PTS.len()).contains(&cmd) {
            self.font_idx = cmd - 1;
        }
    }

    /// Scrolls so the next (or previous) page's top is at the top of the view.
    /// Previous first goes to the top of the page in view when it is scrolled into.
    unsafe fn step_page(&mut self, hwnd: HWND, forward: bool) {
        let (_cw, _ch, rects) = self.sync_scrollbars(hwnd);
        let pad = self.s(CANVAS_PAD) / 2;
        let aligned = |i: usize| rects[i].top - pad;
        // The page whose top is at or above the view's top edge (page 1 above the first page).
        let cur = rects.iter().rposition(|r| r.top - pad <= self.scroll_y + 1);
        let target = match (forward, cur) {
            (true, None) => (rects.len() > 1).then_some(1),
            (true, Some(c)) => Some(c + 1).filter(|&n| n < rects.len()),
            (false, None) => None,
            (false, Some(c)) if self.scroll_y > aligned(c) + 1 => Some(c),
            (false, Some(c)) => c.checked_sub(1),
        };
        if let Some(i) = target {
            self.scroll_y = aligned(i).max(0);
            self.sync_scrollbars(hwnd);
            self.changed(hwnd);
        }
    }

    /// A click on the ribbon at `hit` (its rectangle is `at`).
    unsafe fn ribbon_click(&mut self, hwnd: HWND, hit: Hit, at: RECT) {
        let step = self.s(120);
        match hit {
            Hit::Tool(t) => {
                self.select_tool(t);
                if t != PdfTool::Pan {
                    self.selected_ann = None;
                }
                self.changed(hwnd);
            }
            Hit::Image => {
                let owner = GetParent(hwnd);
                if let Some(img_path) = pick_image_file(owner) {
                    if let Err(e) = self.insert_image_from_path(hwnd, &img_path) {
                        dialogs::message_box(owner, crate::app::APP_NAME, &e, &[("OK", IDOK)]);
                    }
                }
            }
            Hit::ShapeKind(i) => {
                self.shape = ShapeKind::ALL[i.min(ShapeKind::ALL.len() - 1)];
                self.select_tool(PdfTool::Shape);
                self.selected_ann = None;
                self.changed(hwnd);
            }
            Hit::ZoomOut => self.zoom_by(hwnd, 0.8),
            Hit::ZoomIn => self.zoom_by(hwnd, 1.25),
            Hit::ZoomLabel => self.set_zoom_mode(hwnd, ZoomMode::Manual(1.0)),
            Hit::FitWidth => self.set_zoom_mode(hwnd, ZoomMode::FitWidth),
            Hit::PrevPage => self.step_page(hwnd, false),
            Hit::NextPage => self.step_page(hwnd, true),
            Hit::PageLabel => {}
            Hit::Stroke(i) => {
                self.stroke_idx = i.min(STROKES.len() - 1);
                self.invalidate_ribbon(hwnd);
            }
            Hit::FontSize => {
                self.pick_font_size(hwnd, at);
                self.invalidate_ribbon(hwnd);
            }
            Hit::ActiveColor | Hit::EditColors => {
                self.edit_colors(hwnd);
                self.invalidate_ribbon(hwnd);
            }
            Hit::Palette(i) => {
                self.color = PALETTE[i.min(PALETTE.len() - 1)];
                self.invalidate_ribbon(hwnd);
            }
            Hit::Custom(j) => {
                match self.custom.get(j).copied().flatten() {
                    Some(c) => self.color = c,
                    None => self.edit_colors(hwnd),
                }
                self.invalidate_ribbon(hwnd);
            }
            Hit::Undo => {
                self.undo_redo(hwnd, false);
            }
            Hit::Redo => {
                self.undo_redo(hwnd, true);
            }
            Hit::Save => {
                if !self.annotations.is_empty() {
                    PostMessageW(GetParent(hwnd), WM_PDF_SAVE, hwnd as usize, 0);
                }
            }
            Hit::Print => {
                PostMessageW(GetParent(hwnd), WM_PDF_PRINT, hwnd as usize, 0);
            }
            Hit::ScrollLeft => self.scroll_ribbon(hwnd, -step),
            Hit::ScrollRight => self.scroll_ribbon(hwnd, step),
        }
    }

    fn compute_scale(&self, vp_w: i32, canvas_h: i32) -> f64 {
        let pad = self.s(CANVAS_PAD);
        let avail_w = (vp_w - pad * 2).max(64) as f64;
        let avail_h = (canvas_h - pad * 2).max(64) as f64;
        let base_dpi = self.dpi_factor();

        match self.zoom_mode {
            ZoomMode::Manual(z) => (z * base_dpi).clamp(MIN_ZOOM * base_dpi, MAX_ZOOM * base_dpi),
            ZoomMode::FitWidth => {
                let max_w = self.page_sizes.iter().map(|(w, _)| *w).fold(612.0_f64, f64::max);
                (avail_w / max_w).clamp(MIN_ZOOM * base_dpi, MAX_ZOOM * base_dpi)
            }
            ZoomMode::FitPage => {
                let (pw, ph) = self
                    .page_sizes
                    .get(self.current_page)
                    .copied()
                    .unwrap_or((612.0, 792.0));
                let sx = avail_w / pw.max(1.0);
                let sy = avail_h / ph.max(1.0);
                sx.min(sy).clamp(MIN_ZOOM * base_dpi, MAX_ZOOM * base_dpi)
            }
        }
    }

    fn logical_zoom_pct(&self) -> i32 {
        ((self.effective_scale / self.dpi_factor()) * 100.0).round() as i32
    }

    /// Returns (total_content_w, total_content_h, page_rects_in_doc_coords).
    fn compute_layout(&mut self, vp_w: i32, canvas_h: i32) -> (i32, i32, Vec<RECT>) {
        self.effective_scale = self.compute_scale(vp_w, canvas_h);
        let pad = self.s(CANVAS_PAD);
        let gap = self.s(PAGE_GAP);
        let scale = self.effective_scale;

        let mut max_w = 0i32;
        let mut sizes_px = Vec::with_capacity(self.page_sizes.len());
        for &(pw, ph) in &self.page_sizes {
            let w = (pw * scale).round().max(1.0) as i32;
            let h = (ph * scale).round().max(1.0) as i32;
            if w > max_w {
                max_w = w;
            }
            sizes_px.push((w, h));
        }

        let content_w = (max_w + pad * 2).max(vp_w);
        let mut y = pad;
        let mut rects = Vec::with_capacity(sizes_px.len());
        for (i, (w, h)) in sizes_px.into_iter().enumerate() {
            let x = ((content_w - w) / 2).max(pad);
            rects.push(RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            });
            y += h;
            if i + 1 < self.page_sizes.len() {
                y += gap;
            }
        }
        let content_h = (y + pad).max(canvas_h);
        (content_w, content_h, rects)
    }

    fn sync_scrollbars(&mut self, hwnd: HWND) -> (i32, i32, Vec<RECT>) {
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let vp_w = rc.right.max(1);
            let tb_h = self.tb_h();
            let canvas_h = (rc.bottom - tb_h).max(1);
            let (cw, ch, rects) = self.compute_layout(vp_w, canvas_h);

            let max_y = (ch - canvas_h).max(0);
            let max_x = (cw - vp_w).max(0);
            self.scroll_y = self.scroll_y.clamp(0, max_y);
            self.scroll_x = self.scroll_x.clamp(0, max_x);

            let si_v = SCROLLINFO {
                cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                nMin: 0,
                nMax: ch.saturating_sub(1),
                nPage: canvas_h as u32,
                nPos: self.scroll_y,
                nTrackPos: 0,
            };
            SetScrollInfo(hwnd, SB_VERT, &si_v, 1);

            let si_h = SCROLLINFO {
                cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                nMin: 0,
                nMax: cw.saturating_sub(1),
                nPage: vp_w as u32,
                nPos: self.scroll_x,
                nTrackPos: 0,
            };
            SetScrollInfo(hwnd, SB_HORZ, &si_h, 1);

            let mid_y = self.scroll_y + canvas_h / 2;
            let mut cur = self.current_page;
            for (i, r) in rects.iter().enumerate() {
                if mid_y >= r.top - self.s(PAGE_GAP) && mid_y <= r.bottom + self.s(PAGE_GAP) {
                    cur = i;
                    break;
                }
            }
            if !rects.is_empty() {
                cur = cur.min(rects.len() - 1);
            }
            if cur != self.current_page {
                self.current_page = cur;
                PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
            }
            (cw, ch, rects)
        }
    }

    fn client_to_page_dip(&mut self, hwnd: HWND, cx: i32, cy: i32) -> Option<(usize, f32, f32)> {
        let tb_h = self.tb_h();
        if cy < tb_h {
            return None;
        }
        let (_cw, _ch, rects) = self.sync_scrollbars(hwnd);
        let doc_x = cx + self.scroll_x;
        let doc_y = (cy - tb_h) + self.scroll_y;
        let scale = self.effective_scale.max(0.01);
        for (i, r) in rects.iter().enumerate() {
            if doc_x >= r.left && doc_x <= r.right && doc_y >= r.top && doc_y <= r.bottom {
                let x_dip = ((doc_x - r.left) as f64 / scale) as f32;
                let y_dip = ((doc_y - r.top) as f64 / scale) as f32;
                return Some((i, x_dip, y_dip));
            }
        }
        None
    }

    /// The page DIP point under (cx, cy) on page `page`, clamped to that page's edges.
    fn page_point_clamped(&mut self, hwnd: HWND, page: usize, cx: i32, cy: i32) -> Option<(f32, f32)> {
        let tb_h = self.tb_h();
        let (_cw, _ch, rects) = self.sync_scrollbars(hwnd);
        let r = rects.get(page)?;
        let scale = self.effective_scale.max(0.01);
        let doc_x = (cx + self.scroll_x).clamp(r.left, r.right);
        let doc_y = (cy - tb_h + self.scroll_y).clamp(r.top, r.bottom);
        Some((((doc_x - r.left) as f64 / scale) as f32, ((doc_y - r.top) as f64 / scale) as f32))
    }

    /// The end of an image move or resize: one undo step from where it started.
    unsafe fn end_image_drag(&mut self, hwnd: HWND, drag: ImageDrag) {
        let idx = match drag {
            ImageDrag::Move { idx, .. } | ImageDrag::Resize { idx, .. } => idx,
        };
        if let (Some(before), Some(after)) = (self.drag_before.take(), self.annotations.get(idx).cloned()) {
            if before != after {
                self.history.replaced(idx, before, after);
                self.changed(hwnd);
            }
        }
    }

    fn insert_image_from_path(&mut self, hwnd: HWND, path: &str) -> Result<(), String> {
        let (img_w, img_h, rgba) = decode_image_rgba(path)?;
        let total = self.page_count();
        if total == 0 {
            return Err("There is no PDF page to place the image on.".into());
        }
        let page = self.current_page.min(total - 1);
        let (pw, ph) = self.page_sizes[page];
        let pw_f = pw as f32;
        let ph_f = ph as f32;
        let aspect = (img_w as f32) / (img_h.max(1) as f32);
        let mut w_dip = (pw_f * 0.35).min(img_w as f32).clamp(72.0, 260.0);
        let mut h_dip = w_dip / aspect.max(0.05);
        if h_dip > ph_f * 0.45 {
            h_dip = ph_f * 0.45;
            w_dip = h_dip * aspect;
        }
        w_dip = w_dip.min((pw_f - 16.0).max(24.0));
        h_dip = h_dip.min((ph_f - 16.0).max(24.0));

        // Center within the currently visible portion of the target page when possible.
        let (mut cx_dip, mut cy_dip) = (pw_f * 0.5, ph_f * 0.5);
        let (_cw, _ch, rects) = self.sync_scrollbars(hwnd);
        if let Some(r) = rects.get(page) {
            unsafe {
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                let tb_h = self.tb_h();
                let vis_t = (self.scroll_y).max(r.top);
                let vis_b = (self.scroll_y + (rc.bottom - tb_h).max(1)).min(r.bottom);
                let vis_l = (self.scroll_x).max(r.left);
                let vis_r = (self.scroll_x + rc.right.max(1)).min(r.right);
                let scale = self.effective_scale.max(0.01);
                if vis_b > vis_t && vis_r > vis_l {
                    cx_dip = (((vis_l + vis_r) / 2 - r.left) as f64 / scale) as f32;
                    cy_dip = (((vis_t + vis_b) / 2 - r.top) as f64 / scale) as f32;
                }
            }
        }
        let x_dip = (cx_dip - w_dip * 0.5).clamp(4.0, (pw_f - w_dip - 4.0).max(4.0));
        let y_dip = (cy_dip - h_dip * 0.5).clamp(4.0, (ph_f - h_dip - 4.0).max(4.0));

        let idx = self.add(PdfAnnotation::Image {
            page,
            x: x_dip,
            y: y_dip,
            w: w_dip,
            h: h_dip,
            img_w,
            img_h,
            rgba: rgba.into(),
        });
        self.selected_ann = Some(idx);
        self.select_tool(PdfTool::Pan);
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
            PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
        }
        Ok(())
    }

    fn hit_image_handle(&mut self, hwnd: HWND, cx: i32, cy: i32) -> Option<(usize, Corner)> {
        let idx = self.selected_ann?;
        let PdfAnnotation::Image { page, x, y, w, h, .. } = self.annotations.get(idx)? else {
            return None;
        };
        let (page, x, y, w, h) = (*page, *x, *y, *w, *h);
        let tb_h = self.tb_h();
        if cy < tb_h {
            return None;
        }
        let (_cw, _ch, rects) = self.sync_scrollbars(hwnd);
        let r = rects.get(page)?;
        let scale = self.effective_scale.max(0.01);
        let ox = r.left - self.scroll_x;
        let oy = tb_h + r.top - self.scroll_y;
        let x0 = ox + (x as f64 * scale).round() as i32;
        let y0 = oy + (y as f64 * scale).round() as i32;
        let x1 = ox + ((x + w) as f64 * scale).round() as i32;
        let y1 = oy + ((y + h) as f64 * scale).round() as i32;
        let rad = self.s(7).max(6);
        for (corner, hx, hy) in [
            (Corner::TopLeft, x0, y0),
            (Corner::TopRight, x1, y0),
            (Corner::BottomLeft, x0, y1),
            (Corner::BottomRight, x1, y1),
        ] {
            if (cx - hx).abs() <= rad && (cy - hy).abs() <= rad {
                return Some((idx, corner));
            }
        }
        None
    }

    fn hit_image_body(&mut self, hwnd: HWND, cx: i32, cy: i32) -> Option<(usize, usize, f32, f32)> {
        let (page, px, py) = self.client_to_page_dip(hwnd, cx, cy)?;
        for (i, ann) in self.annotations.iter().enumerate().rev() {
            if let PdfAnnotation::Image { page: p, x, y, w, h, .. } = ann {
                if *p == page && px >= *x && px <= *x + *w && py >= *y && py <= *y + *h {
                    return Some((i, page, px, py));
                }
            }
        }
        None
    }

    /// The ribbon button at (cx, cy) with its rectangle. The page label is not a button.
    fn hit_ribbon(&self, vp_w: i32, cx: i32, cy: i32) -> Option<(Hit, RECT)> {
        if cy < 0 || cy >= self.tb_h() {
            return None;
        }
        let l = self.layout(vp_w);
        let in_clip = cx >= l.clip.left && cx < l.clip.right;
        l.items
            .into_iter()
            .filter(|(h, _)| *h != Hit::PageLabel && (in_clip || matches!(h, Hit::ScrollLeft | Hit::ScrollRight)))
            .find(|(_, r)| cx >= r.left && cx < r.right && cy >= r.top && cy < r.bottom)
    }

    fn select_tool(&mut self, tool: PdfTool) {
        self.tool = tool;
        // Smart default color per tool: yellow for Highlight, black for the others when yellow.
        if tool == PdfTool::Highlight && self.color == BLACK {
            self.color = YELLOW;
        } else if matches!(tool, PdfTool::Text | PdfTool::Draw | PdfTool::Shape) && self.color == YELLOW {
            self.color = BLACK;
        }
    }

    fn commit_pending_text(&mut self, hwnd: HWND) {
        let Some(pt) = self.pending_text.take() else {
            return;
        };
        unsafe {
            let len = GetWindowTextLengthW(pt.hwnd);
            if len > 0 {
                let mut buf = vec![0u16; (len as usize) + 1];
                let n = GetWindowTextW(pt.hwnd, buf.as_mut_ptr(), buf.len() as i32) as usize;
                let text = String::from_utf16_lossy(&buf[..n]).trim().to_string();
                if !text.is_empty() {
                    self.add(PdfAnnotation::Text {
                        page: pt.page,
                        x: pt.x_dip,
                        y: pt.y_dip,
                        text,
                        font_size: pt.font_size,
                        color: pt.color,
                    });
                    PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
                }
            }
            DestroyWindow(pt.hwnd);
            SetFocus(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }

    fn cancel_pending_text(&mut self, hwnd: HWND) {
        if let Some(pt) = self.pending_text.take() {
            unsafe {
                DestroyWindow(pt.hwnd);
                SetFocus(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
    }

    fn open_inline_text(&mut self, hwnd: HWND, page: usize, x_dip: f32, y_dip: f32, cx: i32, cy: i32) {
        self.commit_pending_text(hwnd);
        let font_size = self.font_dip();
        let color = self.active_color();
        unsafe {
            let cls = wide("EDIT");
            let w = self.s(190);
            let h = self.s(26);
            let edit_y = (cy - self.s(4)).max(self.tb_h() + 2);
            let edit = CreateWindowExW(
                0,
                cls.as_ptr(),
                std::ptr::null(),
                WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL as u32,
                cx,
                edit_y,
                w,
                h,
                hwnd,
                std::ptr::null_mut(),
                dialogs::hinstance(),
                std::ptr::null(),
            );
            if !edit.is_null() {
                SendMessageW(edit, WM_SETFONT, self.font as WPARAM, 1);
                let orig = SetWindowLongPtrW(edit, GWLP_WNDPROC, inline_edit_proc as *const () as isize);
                SetWindowLongPtrW(edit, GWLP_USERDATA, orig);
                SetFocus(edit);
                self.pending_text = Some(PendingText {
                    hwnd: edit,
                    page,
                    x_dip,
                    y_dip,
                    color,
                    font_size,
                });
            }
        }
    }

    fn get_or_render_full_page(&mut self, idx: usize, w: u32, h: u32) -> Option<&[u8]> {
        if let Some(pos) = self
            .cache
            .iter()
            .position(|c| c.page_index == idx && c.width == w && c.height == h)
        {
            if pos > 0 {
                let item = self.cache.remove(pos).unwrap();
                self.cache.push_front(item);
            }
            return Some(&self.cache[0].pixels);
        }

        let (doc, engine) = (self.doc.as_ref()?, self.engine.as_ref()?);
        let (pw, ph) = self.page_sizes[idx];
        let src = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: pw as f32,
            bottom: ph as f32,
        };
        let pixels = engine.render_region(doc, idx as u32, src, w, h).ok()?;
        let sz = pixels.len();
        while self.cache_bytes + sz > MAX_CACHE_BYTES && !self.cache.is_empty() {
            if let Some(evicted) = self.cache.pop_back() {
                self.cache_bytes = self.cache_bytes.saturating_sub(evicted.pixels.len());
            }
        }
        self.cache_bytes += sz;
        self.cache.push_front(CachedPage {
            page_index: idx,
            width: w,
            height: h,
            pixels,
        });
        Some(&self.cache[0].pixels)
    }

    fn set_zoom_mode(&mut self, hwnd: HWND, mode: ZoomMode) {
        self.commit_pending_text(hwnd);
        let old_scale = self.effective_scale.max(0.01);
        self.zoom_mode = mode;
        self.sync_scrollbars(hwnd);
        // The same place of the document stays at the top.
        self.scroll_y = (self.scroll_y as f64 * self.effective_scale / old_scale).round() as i32;
        self.sync_scrollbars(hwnd);
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
            PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
        }
    }

    fn zoom_by(&mut self, hwnd: HWND, factor: f64) {
        let cur_logical = self.effective_scale / self.dpi_factor();
        let next = (cur_logical * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.set_zoom_mode(hwnd, ZoomMode::Manual(next));
    }

    fn zoom_at(&mut self, hwnd: HWND, factor: f64, mx: i32, my: i32) {
        self.commit_pending_text(hwnd);
        let old_scale = self.effective_scale.max(0.01);
        let cur_logical = old_scale / self.dpi_factor();
        let next = (cur_logical * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let new_scale = next * self.dpi_factor();
        let ratio = new_scale / old_scale;
        let cy = (my - self.tb_h()).max(0);
        let doc_x = (self.scroll_x + mx) as f64;
        let doc_y = (self.scroll_y + cy) as f64;
        self.zoom_mode = ZoomMode::Manual(next);
        self.scroll_x = (doc_x * ratio - mx as f64).round() as i32;
        self.scroll_y = (doc_y * ratio - cy as f64).round() as i32;
        self.sync_scrollbars(hwnd);
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
            PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
        }
    }

    /// The active tool with its size ("Pen 4 px", "Text 12 pt"), or over the
    /// ribbon the button under the mouse (the buttons show icons only).
    fn tool_label(&self) -> String {
        if let Some(h) = self.hover_btn {
            return hit_name(h);
        }
        let name = self.tool.name();
        match self.tool {
            PdfTool::Draw | PdfTool::Highlight | PdfTool::Shape => format!("{name} {} px", self.stroke().round()),
            PdfTool::Text => format!("{name} {} pt", FONT_PTS[self.font_idx.min(FONT_PTS.len() - 1)]),
            _ => name.to_string(),
        }
    }

    fn status_input(&self) -> PdfStatus<'_> {
        let total = self.page_count();
        PdfStatus {
            page: (self.current_page + 1).min(total),
            total,
            tool: self.tool_label(),
            edits: self.annotations.len(),
            page_pt: self.page_sizes.get(self.current_page).map(|&(w, h)| (w * 72.0 / 96.0, h * 72.0 / 96.0)),
            zoom: self.zoom_mode,
            zoom_pct: self.logical_zoom_pct(),
            file_size: self.file_size,
            error: self.error.as_deref(),
        }
    }

    /// Edit > Go to: scrolls page `page` (0-based) to the top of the view.
    unsafe fn go_to_page(&mut self, hwnd: HWND, page: usize) -> bool {
        self.commit_pending_text(hwnd);
        let (_cw, _ch, rects) = self.sync_scrollbars(hwnd);
        let Some(r) = rects.get(page) else { return false };
        let pad = self.s(CANVAS_PAD) / 2;
        self.scroll_y = (r.top - pad).max(0);
        self.sync_scrollbars(hwnd);
        self.changed(hwnd);
        true
    }

    /// Paints the ribbon across the top of the view: Navigate, Annotate, Style, Colors, Actions.
    unsafe fn paint_ribbon(&self, dc: HDC, width: i32) {
        if self.tb_h() <= 0 {
            return;
        }
        let dpi = self.dpi;
        let s = |v: i32| muldiv(v, dpi as i32, 96);
        let col = ribbon::colors();
        ribbon::paint_frame(dc, width, dpi);
        let l = self.layout(width);
        let font = ribbon::group_font(dpi);
        let saved = SaveDC(dc);
        IntersectClipRect(dc, l.clip.left, l.clip.top, l.clip.right, l.clip.bottom);
        ribbon::paint_groups(dc, &l.groups, font, dpi);
        let (mid, big) = (s(18), s(24));
        let can_undo = self.history.can_undo() || self.pending_text.is_some();
        let can_redo = self.history.can_redo();
        let modified = !self.annotations.is_empty();
        let total = self.page_count();
        for &(hit, r) in &l.items {
            let selected = match hit {
                Hit::Tool(t) => self.tool == t,
                Hit::ShapeKind(i) => self.tool == PdfTool::Shape && ShapeKind::ALL[i] == self.shape,
                Hit::Stroke(i) => self.stroke_idx == i,
                _ => false,
            };
            let enabled = match hit {
                Hit::Undo => can_undo,
                Hit::Redo => can_redo,
                Hit::Save => modified,
                Hit::PrevPage => self.current_page > 0,
                Hit::NextPage => self.current_page + 1 < total,
                _ => true,
            };
            let hover = enabled && self.hover_btn == Some(hit);
            let state = BtnState { hover, pressed: false, selected };
            let fg = if enabled { col.text } else { col.label };
            match hit {
                Hit::ScrollLeft | Hit::ScrollRight => continue,
                Hit::Palette(_) | Hit::Custom(_) | Hit::PageLabel => {
                    if hover {
                        ribbon::button_bg(dc, r, state, s(4));
                    }
                }
                _ => ribbon::button_bg(dc, r, state, s(4)),
            }
            match hit {
                Hit::Tool(t) => {
                    let id = match t {
                        PdfTool::Pan => IC_HAND,
                        PdfTool::Text => IC_TEXT,
                        PdfTool::Draw => IC_DRAW,
                        PdfTool::Highlight => IC_HIGHLIGHT,
                        PdfTool::Erase => IC_ERASER,
                        PdfTool::Shape => IC_SHAPE0 + ShapeKind::ALL.iter().position(|k| *k == self.shape).unwrap_or(0) as u32,
                    };
                    draw_icon(dc, r, id, if t == PdfTool::Pan { big } else { mid }, fg);
                }
                Hit::Image => draw_icon(dc, r, IC_IMAGE, mid, fg),
                Hit::ShapeKind(i) => draw_icon(dc, r, IC_SHAPE0 + i as u32, s(16), fg),
                Hit::ZoomOut => draw_icon(dc, r, IC_ZOOM_OUT, mid, fg),
                Hit::ZoomIn => draw_icon(dc, r, IC_ZOOM_IN, mid, fg),
                Hit::FitWidth => draw_icon(dc, r, IC_FIT_WIDTH, mid, fg),
                Hit::PrevPage => draw_icon(dc, r, IC_PREV, s(14), fg),
                Hit::NextPage => draw_icon(dc, r, IC_NEXT, s(14), fg),
                Hit::ZoomLabel => ribbon::label(dc, r, &format!("{}%", self.logical_zoom_pct()), font, fg),
                Hit::PageLabel => {
                    let page = if total == 0 { 0 } else { (self.current_page + 1).min(total) };
                    ribbon::label(dc, r, &format!("{page} / {total}"), font, fg);
                }
                Hit::Stroke(i) => draw_icon(dc, r, IC_STROKE0 + i as u32, mid, fg),
                Hit::FontSize => {
                    let text = i18n::tr().pdf_font_pt.replace("{n}", &FONT_PTS[self.font_idx.min(FONT_PTS.len() - 1)].to_string());
                    let a = RECT { left: r.left + s(4), right: r.left + s(24), ..r };
                    draw_icon(dc, a, IC_TEXT, s(14), fg);
                    ribbon::label(dc, RECT { left: r.left + s(24), right: r.right - s(16), ..r }, &text, font, fg);
                    draw_icon(dc, RECT { left: r.right - s(18), ..r }, IC_CHEVRON, s(10), fg);
                }
                Hit::ActiveColor => {
                    let cx = (r.left + r.right) / 2;
                    ribbon::swatch(dc, cx, r.top + s(24), s(30), argb(self.color), col.accent);
                }
                Hit::Palette(i) => {
                    // The label color keeps black (dark theme) and white (light theme) visible.
                    let ring = if PALETTE[i] == self.color { col.accent } else { col.label };
                    ribbon::swatch(dc, (r.left + r.right) / 2, (r.top + r.bottom) / 2, s(16), argb(PALETTE[i]), ring);
                }
                Hit::Custom(j) => {
                    let c = self.custom[j];
                    let ring = if c.is_some() && c == Some(self.color) { col.accent } else { col.label };
                    ribbon::swatch(dc, (r.left + r.right) / 2, (r.top + r.bottom) / 2, s(16), c.map_or(0, argb), ring);
                }
                Hit::EditColors => draw_icon(dc, RECT { bottom: r.top + s(40), ..r }, IC_WHEEL, big, fg),
                Hit::Undo => draw_icon(dc, r, IC_UNDO, mid, fg),
                Hit::Redo => draw_icon(dc, r, IC_REDO, mid, fg),
                Hit::Save => draw_icon(dc, r, IC_SAVE, mid, if modified { col.accent } else { fg }),
                Hit::Print => draw_icon(dc, r, IC_PRINT, mid, fg),
                Hit::ScrollLeft | Hit::ScrollRight => {}
            }
            if selected && matches!(hit, Hit::Tool(_)) {
                ribbon::selected_bar(dc, r, dpi);
            }
        }
        RestoreDC(dc, saved);
        let scroll = self.ribbon_scroll.clamp(0, l.scroll_max);
        for &(hit, r) in &l.items {
            match hit {
                Hit::ScrollLeft => ribbon::paint_arrow(dc, r, true, scroll > 0, self.hover_btn == Some(hit), dpi),
                Hit::ScrollRight => ribbon::paint_arrow(dc, r, false, scroll < l.scroll_max, self.hover_btn == Some(hit), dpi),
                _ => {}
            }
        }
        DeleteObject(font);
    }

    fn paint(&mut self, hwnd: HWND, hdc: HDC) {
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let vp_w = rc.right.max(1);
            let vp_h = rc.bottom.max(1);

            let mem = self.back_buf.ensure(hdc, vp_w, vp_h);
            if mem.is_null() {
                return;
            }
            let bits_ptr = self.back_buf.bits;

            let p = theme::palette();
            let canvas_bg = if theme::is_dark() {
                theme::rgb(30, 30, 30)
            } else {
                theme::rgb(235, 235, 235)
            };
            SetDCBrushColor(mem, canvas_bg);
            FillRect(mem, &rc, GetStockObject(DC_BRUSH) as HBRUSH);

            if let Some(ref err) = self.error {
                let old_f = SelectObject(mem, self.font);
                SetBkMode(mem, TRANSPARENT as i32);
                SetTextColor(mem, p.text_secondary);
                let mut tr = rc;
                let wmsg = wide(err);
                DrawTextW(mem, wmsg.as_ptr(), -1, &mut tr, DT_CENTER | DT_VCENTER | DT_WORDBREAK);
                SelectObject(mem, old_f);
                BitBlt(hdc, 0, 0, vp_w, vp_h, mem, 0, 0, SRCCOPY);
                return;
            }

            let tb_h = self.tb_h();
            let (_cw, _ch, rects) = self.sync_scrollbars(hwnd);
            let sx = self.scroll_x;
            let sy = self.scroll_y;
            let scale = self.effective_scale;
            let border_col = if theme::is_dark() {
                theme::rgb(16, 16, 16)
            } else {
                theme::rgb(195, 195, 195)
            };

            let saved_dc = SaveDC(mem);
            IntersectClipRect(mem, 0, tb_h, vp_w, vp_h);

            let dib_pixels = std::slice::from_raw_parts_mut(bits_ptr, (vp_w as usize) * (vp_h as usize) * 4);

            for (i, doc_r) in rects.iter().enumerate() {
                let scr_r = RECT {
                    left: doc_r.left - sx,
                    top: tb_h + doc_r.top - sy,
                    right: doc_r.right - sx,
                    bottom: tb_h + doc_r.bottom - sy,
                };
                if scr_r.bottom < tb_h || scr_r.top >= vp_h || scr_r.right < 0 || scr_r.left >= vp_w {
                    continue;
                }

                // Subtle 2-layer drop shadow + crisp 1 px border around white page.
                let (sh_outer, sh_inner) = if theme::is_dark() {
                    (theme::rgb(22, 22, 22), theme::rgb(14, 14, 14))
                } else {
                    (theme::rgb(220, 220, 220), theme::rgb(206, 206, 206))
                };
                let sh2 = RECT {
                    left: scr_r.left + 2,
                    top: scr_r.top + 3,
                    right: scr_r.right + 4,
                    bottom: scr_r.bottom + 5,
                };
                SetDCBrushColor(mem, sh_outer);
                FillRect(mem, &sh2, GetStockObject(DC_BRUSH) as HBRUSH);
                let sh1 = RECT {
                    left: scr_r.left + 1,
                    top: scr_r.top + 2,
                    right: scr_r.right + 2,
                    bottom: scr_r.bottom + 3,
                };
                SetDCBrushColor(mem, sh_inner);
                FillRect(mem, &sh1, GetStockObject(DC_BRUSH) as HBRUSH);
                let frame = RECT {
                    left: scr_r.left - 1,
                    top: scr_r.top - 1,
                    right: scr_r.right + 1,
                    bottom: scr_r.bottom + 1,
                };
                SetDCBrushColor(mem, border_col);
                FillRect(mem, &frame, GetStockObject(DC_BRUSH) as HBRUSH);

                let pw = (scr_r.right - scr_r.left).max(1) as u32;
                let ph = (scr_r.bottom - scr_r.top).max(1) as u32;

                if pw <= MAX_FULL_PAGE_DIM && ph <= MAX_FULL_PAGE_DIM {
                    if let Some(pixels) = self.get_or_render_full_page(i, pw, ph) {
                        blit_bgra(mem, scr_r.left, scr_r.top, pw, ph, pixels);
                    }
                } else {
                    let vis_l = scr_r.left.max(0);
                    let vis_t = scr_r.top.max(tb_h);
                    let vis_r = scr_r.right.min(vp_w);
                    let vis_b = scr_r.bottom.min(vp_h);
                    let vw = (vis_r - vis_l).max(1) as u32;
                    let vh = (vis_b - vis_t).max(1) as u32;
                    let src = D2D_RECT_F {
                        left: ((vis_l - scr_r.left) as f64 / scale) as f32,
                        top: ((vis_t - scr_r.top) as f64 / scale) as f32,
                        right: ((vis_r - scr_r.left) as f64 / scale) as f32,
                        bottom: ((vis_b - scr_r.top) as f64 / scale) as f32,
                    };
                    if let (Some(doc), Some(engine)) = (self.doc.as_ref(), self.engine.as_ref()) {
                        if let Ok(pixels) = engine.render_region(doc, i as u32, src, vw, vh) {
                            blit_bgra(mem, vis_l, vis_t, vw, vh, &pixels);
                        }
                    }
                }

                // Draw committed & in-progress annotations on this page.
                let page_clip = RECT {
                    left: scr_r.left.max(0),
                    top: scr_r.top.max(tb_h),
                    right: scr_r.right.min(vp_w),
                    bottom: scr_r.bottom.min(vp_h),
                };
                draw_page_annotations(
                    mem,
                    dib_pixels,
                    vp_w,
                    vp_h,
                    page_clip,
                    scr_r.left,
                    scr_r.top,
                    scale,
                    i,
                    &self.annotations,
                    self.live(),
                    self.selected_ann,
                    self.dpi,
                );
            }

            RestoreDC(mem, saved_dc);
            self.paint_ribbon(mem, vp_w);

            BitBlt(hdc, 0, 0, vp_w, vp_h, mem, 0, 0, SRCCOPY);
        }
    }
}

unsafe fn create_dib_32(hdc: HDC, w: i32, h: i32) -> (HBITMAP, *mut u8) {
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -h; // top-down
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let hbmp = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
    if hbmp.is_null() || bits.is_null() {
        if !hbmp.is_null() {
            DeleteObject(hbmp);
        }
        return (std::ptr::null_mut(), std::ptr::null_mut());
    }
    (hbmp, bits as *mut u8)
}

/// Ensures horizontal highlight drags across a single text line have a readable band height.
fn normalize_highlight_band(x0: f32, y0: f32, x1: f32, y1: f32) -> (f32, f32, f32, f32) {
    const MIN_BAND_H: f32 = 14.0;
    if (y1 - y0).abs() < MIN_BAND_H {
        let mid = (y0 + y1) * 0.5;
        (x0, mid - MIN_BAND_H * 0.5, x1, mid + MIN_BAND_H * 0.5)
    } else {
        (x0, y0, x1, y1)
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn blend_highlight_rect(
    dib: &mut [u8],
    dib_w: i32,
    dib_h: i32,
    clip: RECT,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: [u8; 3],
) {
    let l = x0.min(x1).max(clip.left).max(0);
    let r = x0.max(x1).min(clip.right).min(dib_w);
    let t = y0.min(y1).max(clip.top).max(0);
    let b = y0.max(y1).min(clip.bottom).min(dib_h);
    if l >= r || t >= b {
        return;
    }
    // Multiply-style highlight blend (keeps underlying black text crisp & dark).
    let a: u32 = 97; // ~38%
    let inv_a: u32 = 255 - a;
    let hr = color[0] as u32;
    let hg = color[1] as u32;
    let hb = color[2] as u32;
    let stride = (dib_w as usize) * 4;
    for y in t..b {
        let row = (y as usize) * stride;
        for x in l..r {
            let off = row + (x as usize) * 4;
            let db = dib[off] as u32;
            let dg = dib[off + 1] as u32;
            let dr = dib[off + 2] as u32;
            dib[off] = ((db * inv_a + ((db * hb) / 255) * a) / 255) as u8;
            dib[off + 1] = ((dg * inv_a + ((dg * hg) / 255) * a) / 255) as u8;
            dib[off + 2] = ((dr * inv_a + ((dr * hr) / 255) * a) / 255) as u8;
        }
    }
}

/// Bilinearly alpha-blends a straight-alpha 32bpp RGBA image onto a top-down 32bpp BGRA DIB.
#[allow(clippy::too_many_arguments)]
fn blend_image_rgba(
    dib: &mut [u8],
    dib_w: i32,
    dib_h: i32,
    clip: RECT,
    dst_x: i32,
    dst_y: i32,
    dst_w: i32,
    dst_h: i32,
    img_w: u32,
    img_h: u32,
    rgba: &[u8],
) {
    if dst_w <= 0 || dst_h <= 0 || img_w == 0 || img_h == 0 {
        return;
    }
    let expected = (img_w as usize).saturating_mul(img_h as usize).saturating_mul(4);
    if rgba.len() < expected {
        return;
    }
    let l = dst_x.max(clip.left).max(0);
    let r = (dst_x + dst_w).min(clip.right).min(dib_w);
    let t = dst_y.max(clip.top).max(0);
    let b = (dst_y + dst_h).min(clip.bottom).min(dib_h);
    if l >= r || t >= b {
        return;
    }

    let stride = (dib_w as usize) * 4;
    let sw_f = img_w as f32;
    let sh_f = img_h as f32;
    let dw_f = dst_w as f32;
    let dh_f = dst_h as f32;
    let max_sx = (img_w - 1) as i32;
    let max_sy = (img_h - 1) as i32;

    for y in t..b {
        let fy = (((y - dst_y) as f32 + 0.5) * sh_f / dh_f - 0.5).clamp(0.0, max_sy as f32);
        let sy0 = (fy.floor() as i32).clamp(0, max_sy);
        let sy1 = (sy0 + 1).min(max_sy);
        let wy1 = fy - sy0 as f32;
        let wy0 = 1.0 - wy1;
        let row0 = (sy0 as usize) * (img_w as usize) * 4;
        let row1 = (sy1 as usize) * (img_w as usize) * 4;
        let dib_row = (y as usize) * stride;

        for x in l..r {
            let fx = (((x - dst_x) as f32 + 0.5) * sw_f / dw_f - 0.5).clamp(0.0, max_sx as f32);
            let sx0 = (fx.floor() as i32).clamp(0, max_sx);
            let sx1 = (sx0 + 1).min(max_sx);
            let wx1 = fx - sx0 as f32;
            let wx0 = 1.0 - wx1;

            let i00 = row0 + (sx0 as usize) * 4;
            let i10 = row0 + (sx1 as usize) * 4;
            let i01 = row1 + (sx0 as usize) * 4;
            let i11 = row1 + (sx1 as usize) * 4;

            let w00 = wx0 * wy0;
            let w10 = wx1 * wy0;
            let w01 = wx0 * wy1;
            let w11 = wx1 * wy1;

            // Premultiply before bilinear filtering so transparent borders never bleed dark/white halos.
            let a00 = rgba[i00 + 3] as f32;
            let a10 = rgba[i10 + 3] as f32;
            let a01 = rgba[i01 + 3] as f32;
            let a11 = rgba[i11 + 3] as f32;
            let sa = w00 * a00 + w10 * a10 + w01 * a01 + w11 * a11;
            if sa < 0.5 {
                continue;
            }
            let pr = w00 * rgba[i00] as f32 * a00
                + w10 * rgba[i10] as f32 * a10
                + w01 * rgba[i01] as f32 * a01
                + w11 * rgba[i11] as f32 * a11;
            let pg = w00 * rgba[i00 + 1] as f32 * a00
                + w10 * rgba[i10 + 1] as f32 * a10
                + w01 * rgba[i01 + 1] as f32 * a01
                + w11 * rgba[i11 + 1] as f32 * a11;
            let pb = w00 * rgba[i00 + 2] as f32 * a00
                + w10 * rgba[i10 + 2] as f32 * a10
                + w01 * rgba[i01 + 2] as f32 * a01
                + w11 * rgba[i11 + 2] as f32 * a11;

            let inv_a = (255.0 - sa).max(0.0);
            let off = dib_row + (x as usize) * 4;
            let db = dib[off] as f32;
            let dg = dib[off + 1] as f32;
            let dr = dib[off + 2] as f32;
            dib[off] = ((pb + db * inv_a) / 255.0).round().clamp(0.0, 255.0) as u8;
            dib[off + 1] = ((pg + dg * inv_a) / 255.0).round().clamp(0.0, 255.0) as u8;
            dib[off + 2] = ((pr + dr * inv_a) / 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Computes an aspect-ratio-preserving resized image rectangle when dragging corner.
#[allow(clippy::too_many_arguments)]
fn resize_image_rect(
    orig_x: f32,
    orig_y: f32,
    orig_w: f32,
    orig_h: f32,
    corner: Corner,
    cur_x: f32,
    cur_y: f32,
    min_dim: f32,
) -> (f32, f32, f32, f32) {
    let aspect = (orig_w / orig_h.max(1.0)).max(0.05);
    let (ax, ay) = match corner {
        Corner::TopLeft => (orig_x + orig_w, orig_y + orig_h),
        Corner::TopRight => (orig_x, orig_y + orig_h),
        Corner::BottomLeft => (orig_x + orig_w, orig_y),
        Corner::BottomRight => (orig_x, orig_y),
    };
    let raw_w = match corner {
        Corner::TopLeft | Corner::BottomLeft => (ax - cur_x).max(1.0),
        Corner::TopRight | Corner::BottomRight => (cur_x - ax).max(1.0),
    };
    let raw_h = match corner {
        Corner::TopLeft | Corner::TopRight => (ay - cur_y).max(1.0),
        Corner::BottomLeft | Corner::BottomRight => (cur_y - ay).max(1.0),
    };
    let scale = (raw_w / orig_w.max(1.0)).max(raw_h / orig_h.max(1.0));
    let mut new_w = orig_w * scale;
    let mut new_h = new_w / aspect;
    if new_w < min_dim {
        new_w = min_dim;
        new_h = new_w / aspect;
    }
    if new_h < min_dim {
        new_h = min_dim;
        new_w = new_h * aspect;
    }
    let new_x = match corner {
        Corner::TopLeft | Corner::BottomLeft => ax - new_w,
        Corner::TopRight | Corner::BottomRight => ax,
    };
    let new_y = match corner {
        Corner::TopLeft | Corner::TopRight => ay - new_h,
        Corner::BottomLeft | Corner::BottomRight => ay,
    };
    (new_x, new_y, new_w, new_h)
}

fn pick_image_file(owner: HWND) -> Option<String> {
    let mut filter: Vec<u16> = "Images (*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.webp) *.png;*.jpg;*.jpeg;*.bmp;*.gif;*.webp All Files (*.*) *.*  "
        .encode_utf16()
        .collect();
    let title = wide(i18n::tr().pdf_insert_image);
    let mut buf = vec![0u16; 4096];
    unsafe {
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = owner;
        ofn.lpstrFilter = filter.as_mut_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut ofn) == 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        if end == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

/// Decodes an image file via Windows Imaging Component (WIC) into straight 32bpp RGBA,
/// preserving full 8-bit alpha transparency and downscaling oversized images cleanly.
fn decode_image_rgba(path: &str) -> Result<(u32, u32, Vec<u8>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read image: {e}"))?;
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("WIC factory failed: {e}"))?;
        let stream = factory.CreateStream().map_err(|e| format!("WIC stream failed: {e}"))?;
        stream
            .InitializeFromMemory(&bytes)
            .map_err(|e| format!("WIC memory init failed: {e}"))?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .map_err(|e| format!("Unsupported or corrupt image: {e}"))?;
        let frame = decoder.GetFrame(0).map_err(|e| format!("WIC frame failed: {e}"))?;
        let mut w = 0u32;
        let mut h = 0u32;
        frame.GetSize(&mut w, &mut h).map_err(|e| format!("WIC size failed: {e}"))?;
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return Err(format!("Unsupported image dimensions: {w}x{h}"));
        }

        const MAX_STAMP_DIM: u32 = 1024;
        let (out_w, out_h, source): (u32, u32, windows::Win32::Graphics::Imaging::IWICBitmapSource) =
            if w > MAX_STAMP_DIM || h > MAX_STAMP_DIM {
                let scale = (MAX_STAMP_DIM as f64 / w as f64).min(MAX_STAMP_DIM as f64 / h as f64);
                let nw = ((w as f64 * scale).round() as u32).max(1);
                let nh = ((h as f64 * scale).round() as u32).max(1);
                let scaler = factory
                    .CreateBitmapScaler()
                    .map_err(|e| format!("WIC scaler failed: {e}"))?;
                scaler
                    .Initialize(&frame, nw, nh, WICBitmapInterpolationModeFant)
                    .map_err(|e| format!("WIC scale init failed: {e}"))?;
                (nw, nh, scaler.cast().map_err(|e| format!("WIC cast failed: {e}"))?)
            } else {
                (w, h, frame.cast().map_err(|e| format!("WIC cast failed: {e}"))?)
            };

        let conv = factory
            .CreateFormatConverter()
            .map_err(|e| format!("WIC converter failed: {e}"))?;
        conv.Initialize(
            &source,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .map_err(|e| format!("WIC convert failed: {e}"))?;

        let stride = out_w.checked_mul(4).ok_or("Image stride overflow")?;
        let total = (stride as usize).checked_mul(out_h as usize).ok_or("Image size overflow")?;
        let mut buf = vec![0u8; total];
        conv.CopyPixels(std::ptr::null(), stride, &mut buf)
            .map_err(|e| format!("WIC copy failed: {e}"))?;
        // Convert BGRA -> straight RGBA in place.
        for px in buf.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        Ok((out_w, out_h, buf))
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_page_annotations(
    mem: HDC,
    dib_pixels: &mut [u8],
    dib_w: i32,
    dib_h: i32,
    clip: RECT,
    origin_x: i32,
    origin_y: i32,
    scale: f64,
    page_idx: usize,
    annotations: &[PdfAnnotation],
    live: Live,
    selected_ann: Option<usize>,
    dpi: u32,
) {
    let (active_ink, active_hl, active_color) = (live.ink, live.hl, live.color);
    let has_dib_ops = annotations.iter().any(|a| {
        matches!(
            a,
            PdfAnnotation::Highlight { page, .. } | PdfAnnotation::Image { page, .. }
            if *page == page_idx
        )
    }) || active_hl.is_some_and(|(p, ..)| p == page_idx);

    if has_dib_ops {
        GdiFlush();
        // 1. Highlights first
        for ann in annotations {
            if let PdfAnnotation::Highlight { page, x0, y0, x1, y1, color } = ann {
                if *page == page_idx {
                    blend_highlight_rect(
                        dib_pixels,
                        dib_w,
                        dib_h,
                        clip,
                        origin_x + (*x0 as f64 * scale).round() as i32,
                        origin_y + (*y0 as f64 * scale).round() as i32,
                        origin_x + (*x1 as f64 * scale).round() as i32,
                        origin_y + (*y1 as f64 * scale).round() as i32,
                        *color,
                    );
                }
            }
        }
        if let Some((p, x0, y0, x1, y1)) = active_hl {
            if p == page_idx {
                let (nx0, ny0, nx1, ny1) = normalize_highlight_band(x0, y0, x1, y1);
                blend_highlight_rect(
                    dib_pixels,
                    dib_w,
                    dib_h,
                    clip,
                    origin_x + (nx0 as f64 * scale).round() as i32,
                    origin_y + (ny0 as f64 * scale).round() as i32,
                    origin_x + (nx1 as f64 * scale).round() as i32,
                    origin_y + (ny1 as f64 * scale).round() as i32,
                    active_color,
                );
            }
        }

        // 2. Alpha-blended image / signature stamps
        for ann in annotations {
            if let PdfAnnotation::Image { page, x, y, w, h, img_w, img_h, rgba } = ann {
                if *page == page_idx {
                    let dx = origin_x + (*x as f64 * scale).round() as i32;
                    let dy = origin_y + (*y as f64 * scale).round() as i32;
                    let dw = (*w as f64 * scale).round().max(1.0) as i32;
                    let dh = (*h as f64 * scale).round().max(1.0) as i32;
                    blend_image_rgba(dib_pixels, dib_w, dib_h, clip, dx, dy, dw, dh, *img_w, *img_h, rgba);
                }
            }
        }
    }

    // 3. Freehand ink strokes
    let draw_ink = |pts: &[(f32, f32)], stroke_w: f32, color: [u8; 3]| {
        if pts.is_empty() {
            return;
        }
        let w_px = (stroke_w as f64 * scale).round().max(1.0) as i32;
        let pen = CreatePen(PS_SOLID, w_px, theme::rgb(color[0], color[1], color[2]));
        let old_p = SelectObject(mem, pen);
        let mapped: Vec<POINT> = pts
            .iter()
            .map(|&(px, py)| POINT {
                x: origin_x + (px as f64 * scale).round() as i32,
                y: origin_y + (py as f64 * scale).round() as i32,
            })
            .collect();
        if mapped.len() == 1 {
            MoveToEx(mem, mapped[0].x, mapped[0].y, std::ptr::null_mut());
            LineTo(mem, mapped[0].x + 1, mapped[0].y);
        } else {
            Polyline(mem, mapped.as_ptr(), mapped.len() as i32);
        }
        SelectObject(mem, old_p);
        DeleteObject(pen);
    };

    for ann in annotations {
        if let PdfAnnotation::Ink { page, points, stroke_width, color } = ann {
            if *page == page_idx {
                draw_ink(points, *stroke_width, *color);
            }
        }
    }
    if let Some((p, pts)) = active_ink {
        if *p == page_idx {
            draw_ink(pts, live.stroke, active_color);
        }
    }

    // 3b. Shapes: the same strokes that the eraser tests and the PDF writer follows.
    let draw_shape = |kind: ShapeKind, x0: f32, y0: f32, x1: f32, y1: f32, stroke_w: f32, color: [u8; 3]| {
        for (pts, closed) in pdf_edit::shape_strokes(kind, x0, y0, x1, y1, stroke_w) {
            let mut mapped: Vec<POINT> = pts
                .iter()
                .map(|&(px, py)| POINT {
                    x: origin_x + (px as f64 * scale).round() as i32,
                    y: origin_y + (py as f64 * scale).round() as i32,
                })
                .collect();
            if closed {
                if let Some(&first) = mapped.first() {
                    mapped.push(first);
                }
            }
            let w_px = (stroke_w as f64 * scale).round().max(1.0) as i32;
            let pen = CreatePen(PS_SOLID, w_px, theme::rgb(color[0], color[1], color[2]));
            let old_p = SelectObject(mem, pen);
            Polyline(mem, mapped.as_ptr(), mapped.len() as i32);
            SelectObject(mem, old_p);
            DeleteObject(pen);
        }
    };
    for ann in annotations {
        if let PdfAnnotation::Shape { page, kind, x0, y0, x1, y1, stroke_width, color } = ann {
            if *page == page_idx {
                draw_shape(*kind, *x0, *y0, *x1, *y1, *stroke_width, *color);
            }
        }
    }
    if let Some((p, x0, y0, x1, y1)) = live.shape {
        if p == page_idx {
            draw_shape(live.kind, x0, y0, x1, y1, live.stroke, active_color);
        }
    }

    // 4. Text annotations (baseline-aligned to match lopdf saved output)
    SetBkMode(mem, TRANSPARENT as i32);
    let old_align = SetTextAlign(mem, TA_LEFT | TA_BASELINE);
    for ann in annotations {
        if let PdfAnnotation::Text { page, x, y, text, font_size, color } = ann {
            if *page != page_idx || text.is_empty() {
                continue;
            }
            let px_h = (*font_size as f64 * scale).round().max(8.0) as i32;
            let mut lf: LOGFONTW = std::mem::zeroed();
            lf.lfHeight = -px_h;
            lf.lfWeight = 400;
            lf.lfQuality = CLEARTYPE_QUALITY;
            for (d, s) in lf.lfFaceName.iter_mut().zip("Arial".encode_utf16()) {
                *d = s;
            }
            let f = CreateFontIndirectW(&lf);
            let old_f = SelectObject(mem, f);
            SetTextColor(mem, theme::rgb(color[0], color[1], color[2]));
            let tx = origin_x + (*x as f64 * scale).round() as i32;
            for (li, line) in text.lines().enumerate() {
                let ty = origin_y
                    + ((*y + font_size * 0.85 + (li as f32) * font_size * 1.25) as f64 * scale)
                        .round() as i32;
                let wl: Vec<u16> = line.encode_utf16().collect();
                if !wl.is_empty() {
                    TextOutW(mem, tx, ty, wl.as_ptr(), wl.len() as i32);
                }
            }
            SelectObject(mem, old_f);
            DeleteObject(f);
        }
    }
    SetTextAlign(mem, old_align);

    // 5. Crisp selection frame + 4 corner resize handles for selected image (never drawn on print)
    if let Some(sel_idx) = selected_ann {
        if let Some(PdfAnnotation::Image { page, x, y, w, h, .. }) = annotations.get(sel_idx) {
            if *page == page_idx {
                let p = theme::palette();
                let x0 = origin_x + (*x as f64 * scale).round() as i32;
                let y0 = origin_y + (*y as f64 * scale).round() as i32;
                let x1 = origin_x + ((*x + *w) as f64 * scale).round() as i32;
                let y1 = origin_y + ((*y + *h) as f64 * scale).round() as i32;

                let pen = CreatePen(PS_SOLID, muldiv(1, dpi as i32, 96).max(1), p.accent);
                let old_p = SelectObject(mem, pen);
                let old_b = SelectObject(mem, GetStockObject(HOLLOW_BRUSH));
                Rectangle(mem, x0, y0, x1, y1);
                SelectObject(mem, old_b);
                SelectObject(mem, old_p);
                DeleteObject(pen);

                let hs = muldiv(4, dpi as i32, 96).max(4);
                let hrad = muldiv(2, dpi as i32, 96).max(2);
                let hpen = CreatePen(PS_SOLID, 1, p.accent);
                let hbrush = CreateSolidBrush(theme::rgb(255, 255, 255));
                let old_p = SelectObject(mem, hpen);
                let old_b = SelectObject(mem, hbrush);
                for (hx, hy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
                    RoundRect(mem, hx - hs, hy - hs, hx + hs + 1, hy + hs + 1, hrad, hrad);
                }
                SelectObject(mem, old_b);
                SelectObject(mem, old_p);
                DeleteObject(hbrush);
                DeleteObject(hpen);
            }
        }
    }
}

unsafe fn blit_bgra(hdc: HDC, x: i32, y: i32, w: u32, h: u32, pixels: &[u8]) {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        },
        bmiColors: [std::mem::zeroed()],
    };
    StretchDIBits(
        hdc,
        x,
        y,
        w as i32,
        h as i32,
        0,
        0,
        w as i32,
        h as i32,
        pixels.as_ptr() as *const _,
        &bmi,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}

fn load_pdf_document(parent: HWND, path: &str) -> Result<PdfDocument, String> {
    let abs = std::path::absolute(path)
        .unwrap_or_else(|_| std::path::PathBuf::from(path))
        .to_string_lossy()
        .into_owned();
    let hpath = HSTRING::from(&abs);
    let file = StorageFile::GetFileFromPathAsync(&hpath)
        .map_err(|e| format!("Could not open PDF file: {e}"))?
        .join()
        .map_err(|e| format!("Could not access PDF file: {e}"))?;

    match PdfDocument::LoadFromFileAsync(&file).and_then(|op| op.join()) {
        Ok(doc) => Ok(doc),
        Err(err) => {
            let code = err.code().0 as u32;
            let needs_pw = matches!(code, 0x8007_052B | 0x8007_0056 | 0x8007_0005);
            if !needs_pw {
                return Err(format!("Could not open PDF: {err}"));
            }
            let name = std::path::Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(path);
            let mut prompt_err: Option<String> = None;
            loop {
                let Some(pw) = dialogs::prompt_password(parent, name, prompt_err.as_deref()) else {
                    return Err("PDF is password-protected (cancelled).".into());
                };
                match PdfDocument::LoadFromFileWithPasswordAsync(&file, &HSTRING::from(&pw))
                    .and_then(|op| op.join())
                {
                    Ok(doc) => return Ok(doc),
                    Err(_) => {
                        prompt_err = Some("Incorrect password. Please try again.".into());
                    }
                }
            }
        }
    }
}

fn collect_page_sizes(doc: &PdfDocument) -> Vec<(f64, f64)> {
    let count = doc.PageCount().unwrap_or(0);
    let mut sizes = Vec::with_capacity(count as usize);
    for i in 0..count {
        if let Ok(page) = doc.GetPage(i) {
            if let Ok(sz) = page.Size() {
                sizes.push((sz.Width.max(1.0) as f64, sz.Height.max(1.0) as f64));
                continue;
            }
        }
        sizes.push((612.0, 792.0));
    }
    sizes
}

fn ensure_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let class = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: dialogs::hinstance(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
    });
}

pub fn create(parent: HWND, path: &str) -> HWND {
    ensure_class();
    let (doc, engine, page_sizes, error) = match pdf_create_renderer_fn() {
        Err(e) => (None, None, Vec::new(), Some(e)),
        Ok(_) => match load_pdf_document(parent, path) {
            Ok(doc) => match D2dPdfEngine::new() {
                Ok(engine) => {
                    let sizes = collect_page_sizes(&doc);
                    (Some(doc), Some(engine), sizes, None)
                }
                Err(e) => (None, None, Vec::new(), Some(e)),
            },
            Err(e) => (None, None, Vec::new(), Some(e)),
        },
    };

    unsafe {
        let dpi = GetDpiForWindow(parent).max(96);
        let font = view_font(dpi);
        let state = Box::new(PdfState {
            path: path.to_string(),
            file_size: std::fs::metadata(path).map_or(0, |m| m.len()),
            doc,
            engine,
            error,
            page_sizes,
            zoom_mode: ZoomMode::FitWidth,
            effective_scale: (dpi as f64) / 96.0,
            dpi,
            scroll_x: 0,
            scroll_y: 0,
            current_page: 0,
            dragging: false,
            drag_start: (0, 0),
            drag_scroll: (0, 0),
            cache: VecDeque::new(),
            cache_bytes: 0,
            font,
            back_buf: PdfBackBuffer::empty(),
            tool: PdfTool::Pan,
            color: BLACK,
            custom: [None; CUSTOM_SLOTS],
            cust16: [0x00FF_FFFF; 16],
            shape: ShapeKind::Rectangle,
            stroke_idx: 0,
            font_idx: 1,
            hover_btn: None,
            tracking: false,
            ribbon_scroll: 0,
            annotations: Vec::new(),
            history: History::default(),
            active_ink: None,
            active_hl: None,
            active_shape: None,
            pending_text: None,
            selected_ann: None,
            image_drag: None,
            drag_before: None,
        });
        let mut pending = Some(state);
        let class = wide(CLASS);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_CLIPSIBLINGS | WS_VSCROLL | WS_HSCROLL,
            0,
            0,
            0,
            0,
            parent,
            std::ptr::null_mut(),
            dialogs::hinstance(),
            (&mut pending as *mut Option<Box<PdfState>>) as _,
        );
        // If CreateWindowExW failed before WM_NCCREATE, pending drops cleanly here (freeing PdfState + font).
        drop(pending);
        if !hwnd.is_null() {
            theme::apply_control(hwnd, "DarkMode_Explorer");
        }
        hwnd
    }
}

unsafe fn view_font(dpi: u32) -> HFONT {
    let mut lf: LOGFONTW = std::mem::zeroed();
    lf.lfHeight = -muldiv(90, dpi as i32, 720);
    lf.lfWeight = 400;
    lf.lfQuality = CLEARTYPE_QUALITY;
    for (d, s) in lf.lfFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
        *d = s;
    }
    CreateFontIndirectW(&lf)
}

pub fn retheme(hwnd: HWND) {
    unsafe {
        theme::apply_control(hwnd, "DarkMode_Explorer");
        InvalidateRect(hwnd, std::ptr::null(), 1);
    }
}

pub fn set_dpi(hwnd: HWND, dpi: u32) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PdfState;
        if let Some(st) = ptr.as_mut() {
            st.dpi = dpi.max(96);
            let old = std::mem::replace(&mut st.font, view_font(st.dpi));
            if let Some(pt) = &st.pending_text {
                SendMessageW(pt.hwnd, WM_SETFONT, st.font as WPARAM, 1);
            }
            DeleteObject(old);
            st.cache.clear();
            st.cache_bytes = 0;
            st.sync_scrollbars(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 1);
        }
    }
}

pub fn zoom_in(hwnd: HWND) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PdfState;
        if let Some(st) = ptr.as_mut() {
            st.zoom_by(hwnd, 1.25);
        }
    }
}

pub fn zoom_out(hwnd: HWND) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PdfState;
        if let Some(st) = ptr.as_mut() {
            st.zoom_by(hwnd, 0.8);
        }
    }
}

pub fn zoom_fit_width(hwnd: HWND) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PdfState;
        if let Some(st) = ptr.as_mut() {
            st.set_zoom_mode(hwnd, ZoomMode::FitWidth);
        }
    }
}

pub fn is_modified(hwnd: HWND) -> bool {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PdfState;
        ptr.as_ref().is_some_and(|st| {
            !st.annotations.is_empty()
                || st.pending_text.as_ref().is_some_and(|pt| GetWindowTextLengthW(pt.hwnd) > 0)
        })
    }
}

/// Edit > Undo (Ctrl+Z): drops the text being typed, else takes back the last annotation change.
pub fn undo(hwnd: HWND) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PdfState;
        if let Some(st) = ptr.as_mut() {
            st.undo_redo(hwnd, false);
        }
    }
}

/// Edit > Redo (Ctrl+Y, Ctrl+Shift+Z).
pub fn redo(hwnd: HWND) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PdfState;
        if let Some(st) = ptr.as_mut() {
            st.commit_pending_text(hwnd);
            st.undo_redo(hwnd, true);
        }
    }
}

pub fn can_undo(hwnd: HWND) -> bool {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PdfState;
        ptr.as_ref().is_some_and(|st| st.history.can_undo() || st.pending_text.is_some())
    }
}

pub fn can_redo(hwnd: HWND) -> bool {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PdfState;
        ptr.as_ref().is_some_and(|st| st.history.can_redo())
    }
}

pub fn save(hwnd: HWND, dst_path: &str) -> Result<(), String> {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PdfState;
        let Some(st) = ptr.as_mut() else {
            return Err("PDF viewer is not ready.".into());
        };
        st.commit_pending_text(hwnd);
        if st.annotations.is_empty() && st.path.eq_ignore_ascii_case(dst_path) {
            return Ok(());
        }
        let src_path = st.path.clone();
        if st.annotations.is_empty() {
            // Save As with no edits is a copy: a rewrite would break a signature.
            std::fs::copy(&src_path, dst_path).map_err(|e| format!("{dst_path}\n{e}"))?;
            st.path = dst_path.to_string();
            return Ok(());
        }
        let sizes = st.page_sizes.clone();
        let anns = st.annotations.clone();
        // A refused Save keeps the document: to load it again asks for its password.
        let loaded = pdf_edit::load_for_save(&src_path, &anns)?;
        // Release WinRT PdfDocument handle before replacing the file on disk.
        st.doc = None;
        let res = pdf_edit::write_annotations(loaded, dst_path, &sizes, &anns);
        // Reload PdfDocument from dst_path (or src_path if save failed).
        let reload_path = if res.is_ok() { dst_path } else { &src_path };
        if let Ok(new_doc) = load_pdf_document(GetParent(hwnd), reload_path) {
            st.page_sizes = collect_page_sizes(&new_doc);
            st.doc = Some(new_doc);
        }
        if res.is_ok() {
            st.path = dst_path.to_string();
            st.file_size = std::fs::metadata(dst_path).map_or(0, |m| m.len());
            // The edits are part of the file now; undo cannot take them out of it.
            st.annotations.clear();
            st.history.clear();
            st.selected_ann = None;
            st.image_drag = None;
            st.drag_before = None;
            st.cache.clear();
            st.cache_bytes = 0;
            InvalidateRect(hwnd, std::ptr::null(), 0);
            PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
        }
        res
    }
}

pub fn print_document(hwnd: HWND, owner: HWND, title: &str, ask: bool) -> Result<(), String> {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PdfState;
        let Some(st) = ptr.as_mut() else {
            return Err("PDF viewer is not ready.".into());
        };
        st.commit_pending_text(hwnd);
        let page_count = st.page_count() as u32;
        if page_count == 0 || st.doc.is_none() || st.engine.is_none() {
            return Err(st.error.clone().unwrap_or_else(|| "There are no PDF pages to print.".into()));
        }

        let anns = st.annotations.clone();
        let page_sizes = st.page_sizes.clone();

        crate::print::print_pages(owner, title, page_count, ask, |page_idx, dpi_x, dpi_y, hdc, rect| {
            let Some((doc, engine)) = st.doc.as_ref().zip(st.engine.as_ref()) else {
                return Err("PDF document is no longer loaded.".into());
            };
            let (pw, ph) = page_sizes.get(page_idx as usize).copied().unwrap_or((612.0, 792.0));
            // Target crisp ~200 DPI (or printer DPI if lower), capped at MAX_FULL_PAGE_DIM.
            let target_dpi = (dpi_x.min(dpi_y) as f64).clamp(150.0, 220.0);
            let mut scale = target_dpi / 96.0;
            let max_dim = MAX_FULL_PAGE_DIM as f64;
            if pw * scale > max_dim {
                scale = max_dim / pw;
            }
            if ph * scale > max_dim {
                scale = max_dim / ph;
            }
            let rw = (pw * scale).round().max(1.0) as u32;
            let rh = (ph * scale).round().max(1.0) as u32;
            let src = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: pw as f32,
                bottom: ph as f32,
            };
            let mut pixels = engine.render_region(doc, page_idx, src, rw, rh)?;

            // Composite any unsaved annotations onto the rendered page before printing.
            let has_page_anns = anns.iter().any(|a| a.page() == page_idx as usize);
            if has_page_anns {
                let mem = CreateCompatibleDC(std::ptr::null_mut());
                let (bmp, bits_ptr) = create_dib_32(mem, rw as i32, rh as i32);
                if !bmp.is_null() && !bits_ptr.is_null() {
                    let old_bmp = SelectObject(mem, bmp);
                    let dib = std::slice::from_raw_parts_mut(bits_ptr, pixels.len());
                    dib.copy_from_slice(&pixels);
                    let clip = RECT { left: 0, top: 0, right: rw as i32, bottom: rh as i32 };
                    draw_page_annotations(
                        mem,
                        dib,
                        rw as i32,
                        rh as i32,
                        clip,
                        0,
                        0,
                        scale,
                        page_idx as usize,
                        &anns,
                        Live::NONE,
                        None,
                        96,
                    );
                    GdiFlush();
                    pixels.copy_from_slice(dib);
                    SelectObject(mem, old_bmp);
                    DeleteObject(bmp);
                }
                DeleteDC(mem);
            }

            crate::print::stretch_bgra_to_dc(hdc, rw as i32, rh as i32, &pixels, rect);
            Ok(())
        })
    }
}

/// What the status bar shows for a PDF tab: the inputs of `status_segments`.
#[derive(Clone, Debug)]
pub struct PdfStatus<'a> {
    /// 1-based; 0 when the document has no pages.
    pub page: usize,
    pub total: usize,
    pub tool: String,
    /// Annotations not saved yet.
    pub edits: usize,
    /// The current page in points.
    pub page_pt: Option<(f64, f64)>,
    pub zoom: ZoomMode,
    pub zoom_pct: i32,
    pub file_size: u64,
    pub error: Option<&'a str>,
}

/// The six status segments of a PDF tab (pure).
pub fn status_segments(t: &i18n::Strings, s: &PdfStatus) -> crate::status::Segments {
    let size = crate::status::format_bytes(s.file_size);
    if let Some(e) = s.error {
        return crate::status::Segments { message: Some(e.to_string()), eol: size, encoding: "PDF".into(), ..Default::default() };
    }
    let has_pages = s.total > 0;
    let pos = if has_pages { t.status_page_of.replace("{p}", &s.page.to_string()).replace("{n}", &s.total.to_string()) } else { String::new() };
    let chars = match s.edits {
        0 => s.tool.clone(),
        1 => format!("{} · {}", s.tool, t.status_edit_one),
        n => format!("{} · {}", s.tool, t.status_edits.replace("{n}", &n.to_string())),
    };
    let mut message = s.page_pt.map_or_else(String::new, |(w, h)| t.status_page_pt.replace("{w}", &format!("{}", w.round())).replace("{h}", &format!("{}", h.round())));
    if s.edits > 0 {
        if !message.is_empty() {
            message.push_str(" · ");
        }
        message.push_str(t.status_unsaved_edits);
    }
    let zoom = match s.zoom {
        ZoomMode::FitWidth => t.status_fit_width.to_string(),
        ZoomMode::FitPage => t.status_fit_page.to_string(),
        ZoomMode::Manual(_) => format!("{}%", s.zoom_pct),
    };
    crate::status::Segments { pos, chars, message: Some(message), zoom: if has_pages { zoom } else { String::new() }, eol: size, encoding: "PDF".into(), pos_click: s.total > 1, zoom_click: has_pages }
}

fn with_state<R>(hwnd: HWND, f: impl FnOnce(&mut PdfState) -> R) -> Option<R> {
    unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PdfState).as_mut().map(f) }
}

/// The status bar segments of the PDF view `hwnd`.
pub fn segments(hwnd: HWND) -> crate::status::Segments {
    with_state(hwnd, |st| status_segments(i18n::tr(), &st.status_input())).unwrap_or_default()
}

/// (current page 1-based, page count).
pub fn page_info(hwnd: HWND) -> (usize, usize) {
    with_state(hwnd, |st| ((st.current_page + 1).min(st.page_count()), st.page_count())).unwrap_or((0, 0))
}

/// Parses a "Go to page" answer: a page number from 1 to `total`.
pub fn parse_page(s: &str, total: usize) -> Option<usize> {
    s.trim().parse::<usize>().ok().filter(|n| (1..=total).contains(n))
}

/// Scrolls page `page` (1-based) to the top of the view.
pub fn go_to_page(hwnd: HWND, page: usize) -> bool {
    with_state(hwnd, |st| page >= 1 && unsafe { st.go_to_page(hwnd, page - 1) }).unwrap_or(false)
}

/// The status bar's zoom click and View > Fit to window: Fit width, else 100 %.
pub fn zoom_toggle_fit(hwnd: HWND) {
    with_state(hwnd, |st| {
        let next = if st.zoom_mode == ZoomMode::FitWidth { ZoomMode::Manual(1.0) } else { ZoomMode::FitWidth };
        st.set_zoom_mode(hwnd, next);
    });
}

/// View > Restore default zoom: 100 %.
pub fn zoom_actual(hwnd: HWND) {
    with_state(hwnd, |st| st.set_zoom_mode(hwnd, ZoomMode::Manual(1.0)));
}

/// The facts of File > Properties for a PDF tab.
pub struct Info {
    pub pages: usize,
    /// The current page in points.
    pub page_pt: Option<(f64, f64)>,
    /// Annotations not saved yet.
    pub edits: usize,
}

pub fn info(hwnd: HWND) -> Option<Info> {
    with_state(hwnd, |st| {
        let s = st.status_input();
        Info { pages: s.total, page_pt: s.page_pt, edits: s.edits }
    })
}

unsafe extern "system" fn inline_edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let orig = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    match msg {
        WM_KEYDOWN => {
            let vk = wparam as u16;
            if vk == VK_RETURN {
                PostMessageW(GetParent(hwnd), WM_PDF_COMMIT_TEXT, hwnd as usize, 0);
                return 0;
            }
            if vk == VK_ESCAPE {
                PostMessageW(GetParent(hwnd), WM_PDF_CANCEL_TEXT, 0, 0);
                return 0;
            }
        }
        WM_KILLFOCUS => {
            PostMessageW(GetParent(hwnd), WM_PDF_COMMIT_TEXT, hwnd as usize, 0);
        }
        _ => {}
    }
    if orig != 0 {
        let f: WNDPROC = std::mem::transmute(orig);
        CallWindowProcW(f, hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        let slot = cs.lpCreateParams as *mut Option<Box<PdfState>>;
        if let Some(slot) = slot.as_mut() {
            if let Some(state) = slot.take() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            }
        }
        return 1;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PdfState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_ERASEBKGND => 1,
        WM_PDF_COMMIT_TEXT => {
            // The box that lost the focus can be gone, and a new one open.
            if st.pending_text.as_ref().is_some_and(|t| t.hwnd as usize == wparam) {
                st.commit_pending_text(hwnd);
            }
            0
        }
        WM_PDF_CANCEL_TEXT => {
            st.cancel_pending_text(hwnd);
            0
        }
        WM_SIZE => {
            st.commit_pending_text(hwnd);
            st.sync_scrollbars(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            st.paint(hwnd, hdc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_PRINTCLIENT => {
            st.paint(hwnd, wparam as HDC);
            0
        }
        WM_VSCROLL => {
            st.commit_pending_text(hwnd);
            let code = (wparam & 0xFFFF) as i32;
            let mut si = SCROLLINFO {
                cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
                fMask: SIF_ALL,
                ..std::mem::zeroed()
            };
            GetScrollInfo(hwnd, SB_VERT, &mut si);
            let step = st.s(48);
            match code {
                SB_LINEUP => st.scroll_y -= step,
                SB_LINEDOWN => st.scroll_y += step,
                SB_PAGEUP => st.scroll_y -= (si.nPage as i32 - step).max(step),
                SB_PAGEDOWN => st.scroll_y += (si.nPage as i32 - step).max(step),
                SB_THUMBTRACK | SB_THUMBPOSITION => st.scroll_y = si.nTrackPos,
                SB_TOP => st.scroll_y = 0,
                SB_BOTTOM => st.scroll_y = si.nMax,
                _ => {}
            }
            st.sync_scrollbars(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_HSCROLL => {
            st.commit_pending_text(hwnd);
            let code = (wparam & 0xFFFF) as i32;
            let mut si = SCROLLINFO {
                cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
                fMask: SIF_ALL,
                ..std::mem::zeroed()
            };
            GetScrollInfo(hwnd, SB_HORZ, &mut si);
            let step = st.s(48);
            match code {
                SB_LINELEFT => st.scroll_x -= step,
                SB_LINERIGHT => st.scroll_x += step,
                SB_PAGELEFT => st.scroll_x -= (si.nPage as i32 - step).max(step),
                SB_PAGERIGHT => st.scroll_x += (si.nPage as i32 - step).max(step),
                SB_THUMBTRACK | SB_THUMBPOSITION => st.scroll_x = si.nTrackPos,
                _ => {}
            }
            st.sync_scrollbars(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as u16 as i16) as i32;
            let ctrl = (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
            let mut pt = POINT {
                x: (lparam & 0xFFFF) as i16 as i32,
                y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
            };
            ScreenToClient(hwnd, &mut pt);
            if pt.y >= 0 && pt.y < st.tb_h() {
                // Over the ribbon the wheel scrolls it (when it overflows), as in the image editor.
                st.scroll_ribbon(hwnd, -delta * st.s(60) / 120);
                return 0;
            }
            if ctrl {
                let factor = if delta > 0 { 1.15 } else { 1.0 / 1.15 };
                st.zoom_at(hwnd, factor, pt.x, pt.y);
            } else {
                st.commit_pending_text(hwnd);
                st.scroll_y -= muldiv(delta, st.s(96), 120);
                st.sync_scrollbars(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_MOUSEHWHEEL => {
            let delta = ((wparam >> 16) as u16 as i16) as i32;
            let mut pt = POINT {
                x: (lparam & 0xFFFF) as i16 as i32,
                y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
            };
            ScreenToClient(hwnd, &mut pt);
            if pt.y >= 0 && pt.y < st.tb_h() {
                st.scroll_ribbon(hwnd, delta * st.s(60) / 120);
                return 0;
            }
            st.commit_pending_text(hwnd);
            st.scroll_x += muldiv(delta, st.s(96), 120);
            st.sync_scrollbars(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            if let Some((hit, at)) = st.hit_ribbon(rc.right, x, y) {
                if hit != Hit::Undo {
                    st.commit_pending_text(hwnd);
                }
                st.ribbon_click(hwnd, hit, at);
                return 0;
            }

            if y < st.tb_h() {
                return 0;
            }

            // Corner resize handle hit takes priority over panning/tools (except Erase).
            if st.tool != PdfTool::Erase {
                if let Some((idx, corner)) = st.hit_image_handle(hwnd, x, y) {
                    if let Some(PdfAnnotation::Image { page, x: ix, y: iy, w, h, .. }) = st.annotations.get(idx) {
                        let (page, orig_x, orig_y, orig_w, orig_h) = (*page, *ix, *iy, *w, *h);
                        st.commit_pending_text(hwnd);
                        SetCapture(hwnd);
                        st.drag_before = st.annotations.get(idx).cloned();
                        st.image_drag = Some(ImageDrag::Resize {
                            idx,
                            page,
                            corner,
                            orig_x,
                            orig_y,
                            orig_w,
                            orig_h,
                        });
                        return 0;
                    }
                }
            }

            match st.tool {
                PdfTool::Pan => {
                    st.commit_pending_text(hwnd);
                    if let Some((idx, page, px, py)) = st.hit_image_body(hwnd, x, y) {
                        if let Some(PdfAnnotation::Image { x: ix, y: iy, .. }) = st.annotations.get(idx) {
                            st.selected_ann = Some(idx);
                            SetCapture(hwnd);
                            st.drag_before = st.annotations.get(idx).cloned();
                            st.image_drag = Some(ImageDrag::Move {
                                idx,
                                page,
                                start_x: px,
                                start_y: py,
                                orig_x: *ix,
                                orig_y: *iy,
                            });
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                            return 0;
                        }
                    }
                    if st.selected_ann.take().is_some() {
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                    SetCapture(hwnd);
                    st.dragging = true;
                    st.drag_start = (x, y);
                    st.drag_scroll = (st.scroll_x, st.scroll_y);
                }
                PdfTool::Text => {
                    if let Some((page, px, py)) = st.client_to_page_dip(hwnd, x, y) {
                        st.open_inline_text(hwnd, page, px, py, x, y);
                    }
                }
                PdfTool::Draw => {
                    st.commit_pending_text(hwnd);
                    if let Some((page, px, py)) = st.client_to_page_dip(hwnd, x, y) {
                        SetCapture(hwnd);
                        st.active_ink = Some((page, vec![(px, py)]));
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                }
                PdfTool::Highlight => {
                    st.commit_pending_text(hwnd);
                    if let Some((page, px, py)) = st.client_to_page_dip(hwnd, x, y) {
                        SetCapture(hwnd);
                        st.active_hl = Some((page, px, py, px, py));
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                }
                PdfTool::Erase => {
                    st.commit_pending_text(hwnd);
                    if let Some((page, px, py)) = st.client_to_page_dip(hwnd, x, y) {
                        let tol = (10.0 / st.effective_scale.max(0.25)) as f32;
                        if let Some(pos) = st
                            .annotations
                            .iter()
                            .rposition(|a| pdf_edit::hit_test(a, page, px, py, tol))
                        {
                            st.remove_at(pos);
                            st.changed(hwnd);
                        }
                    }
                }
                PdfTool::Shape => {
                    st.commit_pending_text(hwnd);
                    if let Some((page, px, py)) = st.client_to_page_dip(hwnd, x, y) {
                        SetCapture(hwnd);
                        st.active_shape = Some((page, px, py, px, py));
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                }
            }
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            if let Some(drag) = st.image_drag {
                if let Some((page, px, py)) = st.client_to_page_dip(hwnd, x, y) {
                    match drag {
                        ImageDrag::Move { idx, page: dp, start_x, start_y, orig_x, orig_y } if dp == page => {
                            let (pw, ph) = st.page_sizes.get(page).copied().unwrap_or((612.0, 792.0));
                            if let Some(PdfAnnotation::Image { x: ix, y: iy, w, h, .. }) = st.annotations.get_mut(idx) {
                                *ix = (orig_x + (px - start_x)).clamp(0.0, (pw as f32 - *w).max(0.0));
                                *iy = (orig_y + (py - start_y)).clamp(0.0, (ph as f32 - *h).max(0.0));
                                InvalidateRect(hwnd, std::ptr::null(), 0);
                            }
                        }
                        ImageDrag::Resize { idx, page: dp, corner, orig_x, orig_y, orig_w, orig_h } if dp == page => {
                            let (nx, ny, nw, nh) = resize_image_rect(orig_x, orig_y, orig_w, orig_h, corner, px, py, 24.0);
                            if let Some(PdfAnnotation::Image { x: ix, y: iy, w, h, .. }) = st.annotations.get_mut(idx) {
                                *ix = nx;
                                *iy = ny;
                                *w = nw;
                                *h = nh;
                                InvalidateRect(hwnd, std::ptr::null(), 0);
                            }
                        }
                        _ => {}
                    }
                }
                return 0;
            }
            if st.dragging {
                st.scroll_x = st.drag_scroll.0 - (x - st.drag_start.0);
                st.scroll_y = st.drag_scroll.1 - (y - st.drag_start.1);
                st.sync_scrollbars(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                return 0;
            }
            if st.active_ink.is_some() {
                if let Some((page, px, py)) = st.client_to_page_dip(hwnd, x, y) {
                    if let Some((ink_page, ref mut pts)) = st.active_ink {
                        if ink_page == page {
                            let push = pts.last().is_none_or(|&(lx, ly)| {
                                let dx = px - lx;
                                let dy = py - ly;
                                dx * dx + dy * dy >= 2.25
                            });
                            if push {
                                pts.push((px, py));
                                InvalidateRect(hwnd, std::ptr::null(), 0);
                            }
                        }
                    }
                }
                return 0;
            }
            if st.active_hl.is_some() {
                if let Some((page, px, py)) = st.client_to_page_dip(hwnd, x, y) {
                    if let Some((hl_page, x0, y0, _, _)) = st.active_hl {
                        if hl_page == page {
                            st.active_hl = Some((hl_page, x0, y0, px, py));
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                        }
                    }
                }
                return 0;
            }
            if let Some((sp, x0, y0, _, _)) = st.active_shape {
                // The end point stays on the shape's page: past its edge it clamps to the edge.
                if let Some(r) = st.page_point_clamped(hwnd, sp, x, y) {
                    st.active_shape = Some((sp, x0, y0, r.0, r.1));
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                return 0;
            }
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let hover = st.hit_ribbon(rc.right, x, y).map(|(h, _)| h);
            if hover.is_some() && !st.tracking {
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                st.tracking = TrackMouseEvent(&mut tme) != 0;
            }
            if hover != st.hover_btn {
                st.hover_btn = hover;
                st.invalidate_ribbon(hwnd);
                PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
            }
            0
        }
        WM_MOUSELEAVE => {
            st.tracking = false;
            if st.hover_btn.take().is_some() {
                st.invalidate_ribbon(hwnd);
                PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
            }
            0
        }
        WM_PDF_CMD => test_cmd(hwnd, st, wparam, lparam),
        WM_LBUTTONUP => {
            if let Some(drag) = st.image_drag.take() {
                st.end_image_drag(hwnd, drag);
                ReleaseCapture();
            }
            if st.dragging {
                st.dragging = false;
                ReleaseCapture();
            }
            if let Some((page, pts)) = st.active_ink.take() {
                ReleaseCapture();
                if !pts.is_empty() {
                    let (color, stroke_width) = (st.active_color(), st.stroke());
                    st.add(PdfAnnotation::Ink { page, points: pts, stroke_width, color });
                    st.changed(hwnd);
                }
            }
            if let Some((page, x0, y0, x1, y1)) = st.active_hl.take() {
                ReleaseCapture();
                if (x1 - x0).abs() >= 3.0 || (y1 - y0).abs() >= 3.0 {
                    let (nx0, ny0, nx1, ny1) = normalize_highlight_band(x0, y0, x1, y1);
                    let color = st.active_color();
                    st.add(PdfAnnotation::Highlight {
                        page,
                        x0: nx0,
                        y0: ny0,
                        x1: nx1,
                        y1: ny1,
                        color,
                    });
                    st.changed(hwnd);
                }
            }
            if let Some((page, x0, y0, x1, y1)) = st.active_shape.take() {
                ReleaseCapture();
                if (x1 - x0).abs().max((y1 - y0).abs()) >= 3.0 {
                    let (color, stroke_width, kind) = (st.active_color(), st.stroke(), st.shape);
                    st.add(PdfAnnotation::Shape { page, kind, x0, y0, x1, y1, stroke_width, color });
                    st.changed(hwnd);
                } else {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            0
        }
        WM_CAPTURECHANGED => {
            st.dragging = false;
            (st.active_ink, st.active_hl, st.active_shape) = (None, None, None);
            if let Some(drag) = st.image_drag.take() {
                st.end_image_drag(hwnd, drag);
            }
            0
        }
        WM_SETCURSOR => {
            if (lparam & 0xFFFF) as u32 == HTCLIENT {
                let mut pt: POINT = std::mem::zeroed();
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                let cur_id = if pt.y < st.tb_h() {
                    if st.hit_ribbon(rc.right, pt.x, pt.y).is_some() { IDC_HAND } else { IDC_ARROW }
                } else if let Some(ImageDrag::Resize { corner, .. }) = st.image_drag {
                    match corner {
                        Corner::TopLeft | Corner::BottomRight => IDC_SIZENWSE,
                        Corner::TopRight | Corner::BottomLeft => IDC_SIZENESW,
                    }
                } else if matches!(st.image_drag, Some(ImageDrag::Move { .. })) {
                    IDC_SIZEALL
                } else if let Some((_, corner)) = (st.tool != PdfTool::Erase)
                    .then(|| st.hit_image_handle(hwnd, pt.x, pt.y))
                    .flatten()
                {
                    match corner {
                        Corner::TopLeft | Corner::BottomRight => IDC_SIZENWSE,
                        Corner::TopRight | Corner::BottomLeft => IDC_SIZENESW,
                    }
                } else if st.tool == PdfTool::Pan && st.hit_image_body(hwnd, pt.x, pt.y).is_some() {
                    IDC_SIZEALL
                } else {
                    match st.tool {
                        PdfTool::Pan => IDC_HAND,
                        PdfTool::Text => IDC_IBEAM,
                        PdfTool::Draw | PdfTool::Highlight | PdfTool::Shape => IDC_CROSS,
                        PdfTool::Erase => IDC_HAND,
                    }
                };
                SetCursor(LoadCursorW(std::ptr::null_mut(), cur_id));
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let page_step = (rc.bottom - st.tb_h() - st.s(40)).max(st.s(80));
            let line_step = st.s(48);
            match vk {
                v if v == VK_DELETE || v == VK_BACK => {
                    if let Some(idx) = st.selected_ann.take() {
                        if idx < st.annotations.len() {
                            st.remove_at(idx);
                            st.changed(hwnd);
                        }
                        return 0;
                    }
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                v if v == VK_ESCAPE => {
                    st.cancel_pending_text(hwnd);
                    st.selected_ann = None;
                    st.select_tool(PdfTool::Pan);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                    PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
                    return 0;
                }
                v if v == VK_DOWN => st.scroll_y += line_step,
                v if v == VK_UP => st.scroll_y -= line_step,
                v if v == VK_RIGHT => st.scroll_x += line_step,
                v if v == VK_LEFT => st.scroll_x -= line_step,
                v if v == VK_NEXT => st.scroll_y += page_step,
                v if v == VK_PRIOR => st.scroll_y -= page_step,
                v if v == VK_HOME => st.scroll_y = 0,
                v if v == VK_END => st.scroll_y = i32::MAX / 2,
                0x57 /* 'W' */ => {
                    st.set_zoom_mode(hwnd, ZoomMode::FitWidth);
                    return 0;
                }
                0x46 /* 'F' */ | 0x50 /* 'P' */ => {
                    st.set_zoom_mode(hwnd, ZoomMode::FitPage);
                    return 0;
                }
                _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
            }
            st.sync_scrollbars(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_DESTROY => {
            if let Some(pt) = st.pending_text.take() {
                DestroyWindow(pt.hwnd);
            }
            if !st.font.is_null() {
                DeleteObject(st.font);
                st.font = std::ptr::null_mut();
            }
            st.back_buf.release();
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// The ribbon buttons that tests/ui/pdf_ribbon.ps1 can click, by number (`WM_PDF_CMD` 11).
fn test_hit(code: isize) -> Option<Hit> {
    Some(match code {
        0..=5 => Hit::Tool(PdfTool::ALL[code as usize]),
        6..=10 => Hit::ShapeKind((code - 6) as usize),
        11..=13 => Hit::Stroke((code - 11) as usize),
        14 => Hit::Undo,
        15 => Hit::Redo,
        16 => Hit::Save,
        17 => Hit::Print,
        18 => Hit::ZoomIn,
        19 => Hit::ZoomOut,
        20 => Hit::FitWidth,
        21 => Hit::NextPage,
        22 => Hit::PrevPage,
        23..=32 => Hit::Palette((code - 23) as usize),
        33 => Hit::ScrollLeft,
        34 => Hit::ScrollRight,
        35 => Hit::EditColors,
        36 => Hit::Image,
        37 => Hit::FontSize,
        38 => Hit::ZoomLabel,
        _ => return None,
    })
}

fn pack(x: i32, y: i32) -> LRESULT {
    (x as LRESULT & 0xFFFF) | ((y as LRESULT & 0xFFFF) << 16)
}

fn rgb_code(c: [u8; 3]) -> LRESULT {
    (c[0] as LRESULT) << 16 | (c[1] as LRESULT) << 8 | c[2] as LRESULT
}

/// The automation commands behind WM_PDF_CMD (used by tests/ui/pdf_ribbon.ps1).
/// A command that reads an annotation takes its index in lparam, or -1 for the last one.
unsafe fn test_cmd(hwnd: HWND, st: &mut PdfState, cmd: usize, arg: isize) -> LRESULT {
    let ann = |st: &PdfState| -> Option<PdfAnnotation> {
        let i = if arg < 0 { st.annotations.len().checked_sub(1)? } else { arg as usize };
        st.annotations.get(i).cloned()
    };
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    match cmd {
        1 => {
            st.select_tool(PdfTool::ALL[(arg as usize).min(PdfTool::ALL.len() - 1)]);
            st.changed(hwnd);
            PdfTool::ALL.iter().position(|t| *t == st.tool).unwrap_or(0) as LRESULT
        }
        2 => {
            st.shape = ShapeKind::ALL[(arg as usize).min(ShapeKind::ALL.len() - 1)];
            st.select_tool(PdfTool::Shape);
            st.changed(hwnd);
            1
        }
        3 => {
            st.stroke_idx = (arg as usize).min(STROKES.len() - 1);
            1
        }
        4 => {
            st.font_idx = (arg as usize).min(FONT_PTS.len() - 1);
            1
        }
        5 => {
            st.set_color([(arg >> 16) as u8, (arg >> 8) as u8, arg as u8]);
            st.invalidate_ribbon(hwnd);
            1
        }
        6 => st.annotations.len() as LRESULT,
        7 => st.undo_redo(hwnd, false) as LRESULT,
        8 => st.undo_redo(hwnd, true) as LRESULT,
        9 => (st.history.can_undo() as LRESULT) | ((st.history.can_redo() as LRESULT) << 1),
        10 => {
            // Page 0 point (x | y << 16, in page DIPs) to client px.
            let (_cw, _ch, rects) = st.sync_scrollbars(hwnd);
            let Some(r) = rects.first() else { return -1 };
            let scale = st.effective_scale;
            let (x, y) = ((arg & 0xFFFF) as f64, ((arg >> 16) & 0xFFFF) as f64);
            pack(r.left - st.scroll_x + (x * scale).round() as i32, st.tb_h() + r.top - st.scroll_y + (y * scale).round() as i32)
        }
        11 => {
            let Some(want) = test_hit(arg) else { return -1 };
            let l = st.layout(cr.right);
            let shown = |r: &RECT| matches!(want, Hit::ScrollLeft | Hit::ScrollRight) || (r.left >= l.clip.left && r.right <= l.clip.right);
            l.items.iter().find(|(h, r)| *h == want && shown(r)).map_or(-1, |(_, r)| pack((r.left + r.right) / 2, (r.top + r.bottom) / 2))
        }
        12 => match ann(st) {
            Some(PdfAnnotation::Text { .. }) => 1,
            Some(PdfAnnotation::Ink { .. }) => 2,
            Some(PdfAnnotation::Highlight { .. }) => 3,
            Some(PdfAnnotation::Image { .. }) => 4,
            Some(PdfAnnotation::Shape { kind, .. }) => 10 + ShapeKind::ALL.iter().position(|k| *k == kind).unwrap_or(0) as LRESULT,
            None => -1,
        },
        13 => st.layout(cr.right).scroll_max as LRESULT,
        14 => PdfTool::ALL.iter().position(|t| *t == st.tool).unwrap_or(0) as LRESULT,
        15 => is_modified(hwnd) as LRESULT,
        16 => match ann(st) {
            Some(PdfAnnotation::Text { color, .. } | PdfAnnotation::Ink { color, .. } | PdfAnnotation::Highlight { color, .. } | PdfAnnotation::Shape { color, .. }) => rgb_code(color),
            _ => -1,
        },
        17 => match ann(st) {
            Some(PdfAnnotation::Ink { stroke_width, .. } | PdfAnnotation::Shape { stroke_width, .. }) => (stroke_width * 10.0).round() as LRESULT,
            _ => -1,
        },
        18 => match ann(st) {
            Some(PdfAnnotation::Text { font_size, .. }) => (font_size * 72.0 / 96.0).round() as LRESULT,
            _ => -1,
        },
        19 => rgb_code(st.color),
        20 => st.ribbon_scroll as LRESULT,
        21 => st.current_page as LRESULT,
        22 => st.stroke_idx as LRESULT,
        // 23 the zoom: 0 fit width, 1 fit page, 2 manual; the percent << 8.
        23 => {
            let mode = match st.zoom_mode {
                ZoomMode::FitWidth => 0,
                ZoomMode::FitPage => 1,
                ZoomMode::Manual(_) => 2,
            };
            mode | ((st.logical_zoom_pct() as LRESULT) << 8)
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ribbon_layout_fits_scrolls_and_hits_are_unique() {
        for (width, dpi) in [(952, 96), (1400, 96), (700, 96), (1900, 144), (480, 120)] {
            let l = ribbon_layout(width, dpi, 0);
            assert_eq!(l.groups.len(), 5, "Navigate, Annotate, Style, Colors, Actions");
            let h = muldiv(ribbon::HEIGHT, dpi as i32, 96);
            for (hit, r) in &l.items {
                assert!(r.bottom <= h && r.top >= 0 && r.right > r.left, "{hit:?} at {width}");
            }
            let arrows = l.items.iter().filter(|(h, _)| matches!(h, Hit::ScrollLeft | Hit::ScrollRight)).count();
            assert_eq!(arrows, if l.scroll_max > 0 { 2 } else { 0 }, "{width}");
            for (i, (a, ra)) in l.items.iter().enumerate() {
                for (b, rb) in &l.items[i + 1..] {
                    assert_ne!(a, b);
                    if [a, b].iter().any(|h| matches!(h, Hit::ScrollLeft | Hit::ScrollRight)) {
                        continue;
                    }
                    let overlap = ra.left < rb.right && rb.left < ra.right && ra.top < rb.bottom && rb.top < ra.bottom;
                    assert!(!overlap, "{a:?} overlaps {b:?} at {width}");
                }
            }
        }
        // A normal window shows every button with no arrows.
        let l = ribbon_layout(952, 96, 0);
        assert_eq!(l.scroll_max, 0);
        for code in 0..=38 {
            let h = test_hit(code).unwrap();
            if !matches!(h, Hit::ScrollLeft | Hit::ScrollRight) {
                assert!(l.items.iter().any(|(x, _)| *x == h), "{h:?} missing");
            }
        }
        // Narrow (folder pane open): the ribbon scrolls, and the far end reaches Print.
        let l = ribbon_layout(560, 96, 0);
        assert!(l.scroll_max > 0);
        assert!(l.items.iter().all(|(h, _)| *h != Hit::Print));
        let l = ribbon_layout(560, 96, l.scroll_max);
        let (_, r) = l.items.iter().find(|(h, _)| *h == Hit::Print).expect("Print shows at the far end");
        assert!(r.right <= l.clip.right && r.left >= l.clip.left);
    }

    #[test]
    fn every_pdf_icon_draws_something() {
        let mut ids: Vec<u32> = (IC_HAND..=IC_CHEVRON).collect();
        ids.extend((0..ShapeKind::ALL.len() as u32).map(|i| IC_SHAPE0 + i));
        ids.extend((0..STROKES.len() as u32).map(|i| IC_STROKE0 + i));
        for id in ids {
            let c = ribbon::render(&icon_ops(id), 20, 0xFFFF_FFFF);
            let ink = c.px.as_chunks::<4>().0.iter().filter(|p| p[3] > 64).count();
            assert!(ink > 8, "icon {id:#x} is empty ({ink})");
        }
    }

    #[test]
    fn pdf_strings_name_every_shape_and_button_in_both_languages() {
        for s in [i18n::EN.pdf_shape_names, i18n::ZH_CN.pdf_shape_names] {
            assert_eq!(s.split('|').count(), ShapeKind::ALL.len(), "{s}");
            assert!(s.split('|').all(|n| !n.trim().is_empty()));
        }
        for code in 0..=38 {
            assert!(!hit_name(test_hit(code).unwrap()).is_empty());
        }
    }

    #[test]
    fn resize_image_preserves_aspect_and_min_size() {
        let (x, y, w, h) = resize_image_rect(100.0, 50.0, 200.0, 100.0, Corner::BottomRight, 400.0, 200.0, 24.0);
        assert!((x - 100.0).abs() < 0.01);
        assert!((y - 50.0).abs() < 0.01);
        assert!((w - 300.0).abs() < 0.01);
        assert!((h - 150.0).abs() < 0.01);

        let (x2, y2, w2, h2) = resize_image_rect(100.0, 50.0, 200.0, 100.0, Corner::TopLeft, 295.0, 145.0, 24.0);
        assert!((h2 - 24.0).abs() < 0.01);
        assert!((w2 - 48.0).abs() < 0.01);
        assert!((x2 + w2 - 300.0).abs() < 0.01, "bottom-right anchor must stay fixed");
        assert!((y2 + h2 - 150.0).abs() < 0.01, "bottom-right anchor must stay fixed");
    }

    #[test]
    fn blend_image_rgba_respects_alpha_transparency() {
        let mut dib = vec![255u8; 2 * 4];
        let clip = RECT { left: 0, top: 0, right: 2, bottom: 1 };
        let rgba = vec![
            255, 0, 0, 0,
            0, 0, 255, 255,
        ];
        blend_image_rgba(&mut dib, 2, 1, clip, 0, 0, 2, 1, 2, 1, &rgba);
        assert_eq!(&dib[0..3], &[255, 255, 255]);
        assert_eq!(&dib[4..7], &[255, 0, 0]);
    }

    #[test]
    fn dynamic_loader_reports_missing_dll() {
        let err = load_pdf_create_renderer_from(
            "nonexistent_renotepad_pdf_dll_17.dll",
            PDF_CREATE_RENDERER_PROC,
        )
        .unwrap_err();
        assert!(
            err.contains("PDF viewing is not available on this Windows installation"),
            "unexpected error: {err}"
        );
        assert!(
            err.contains("nonexistent_renotepad_pdf_dll_17.dll not found"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn dynamic_loader_reports_missing_symbol() {
        let err = load_pdf_create_renderer_from(
            "kernel32.dll",
            b"RENotepadNonExistentPdfCreateRenderer\0",
        )
        .unwrap_err();
        assert!(
            err.contains("PDF viewing is not available on this Windows installation"),
            "unexpected error: {err}"
        );
        assert!(
            err.contains("RENotepadNonExistentPdfCreateRenderer not found in kernel32.dll"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn dynamic_loader_rejects_unterminated_symbol() {
        let err = load_pdf_create_renderer_from("kernel32.dll", b"GetCurrentProcessId").unwrap_err();
        assert!(err.contains("Invalid PDF renderer symbol name"), "unexpected error: {err}");
    }

    #[test]
    fn dynamic_loader_resolves_pdf_create_renderer_on_windows() {
        let resolved = pdf_create_renderer_fn();
        assert!(
            resolved.is_ok(),
            "expected windows.data.pdf.dll / PdfCreateRenderer to resolve on Windows 11: {:?}",
            resolved.err()
        );
    }

    #[test]
    fn pdf_state_drop_releases_font_handle() {
        use windows_sys::Win32::Graphics::Gdi::GetObjectW;
        let mut lf: LOGFONTW = unsafe { std::mem::zeroed() };
        lf.lfHeight = -12;
        let font = unsafe { CreateFontIndirectW(&lf) };
        assert!(!font.is_null());
        assert_ne!(unsafe { GetObjectW(font, 0, std::ptr::null_mut()) }, 0);
        let mut state = PdfState {
            path: String::new(),
            file_size: 0,
            doc: None,
            engine: None,
            error: None,
            page_sizes: Vec::new(),
            zoom_mode: ZoomMode::FitWidth,
            effective_scale: 1.0,
            dpi: 96,
            scroll_x: 0,
            scroll_y: 0,
            current_page: 0,
            dragging: false,
            drag_start: (0, 0),
            drag_scroll: (0, 0),
            cache: VecDeque::new(),
            cache_bytes: 0,
            font,
            back_buf: PdfBackBuffer::empty(),
            tool: PdfTool::Pan,
            color: BLACK,
            custom: [None; CUSTOM_SLOTS],
            cust16: [0; 16],
            shape: ShapeKind::Line,
            stroke_idx: 0,
            font_idx: 0,
            hover_btn: None,
            tracking: false,
            ribbon_scroll: 0,
            annotations: Vec::new(),
            history: History::default(),
            active_ink: None,
            active_hl: None,
            active_shape: None,
            pending_text: None,
            selected_ann: None,
            image_drag: None,
            drag_before: None,
        };
        assert!(state.release_font(), "PdfState::release_font must DeleteObject its font");
        assert!(state.font.is_null(), "PdfState::release_font must clear font handle");
        assert!(!state.release_font(), "second release_font must be a no-op");
    }
    #[test]
    fn pdf_back_buffer_reuses_on_same_size_and_releases_clean() {
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            assert!(!screen.is_null());
            let mut buf = PdfBackBuffer::empty();
            assert!(buf.is_empty());
            let mem1 = buf.ensure(screen, 64, 32);
            assert!(!mem1.is_null() && !buf.dib.is_null() && !buf.bits.is_null());
            assert!(!buf.old_bmp.is_null(), "stock bitmap must be saved for restore");
            assert_eq!(GetCurrentObject(mem1, OBJ_BITMAP as u32), buf.dib);
            assert_ne!(GetObjectW(buf.dib, 0, std::ptr::null_mut()), 0, "first DIB must be live");
            let (dib1, bits1) = (buf.dib, buf.bits);
            assert_eq!(buf.ensure(screen, 64, 32), mem1);
            assert_eq!((buf.dib, buf.bits), (dib1, bits1));
            let mem2 = buf.ensure(screen, 128, 64);
            assert!(!mem2.is_null());
            assert_eq!((buf.w, buf.h), (128, 64));
            assert_eq!(GetCurrentObject(mem2, OBJ_BITMAP as u32), buf.dib);
            assert_ne!(GetObjectW(buf.dib, 0, std::ptr::null_mut()), 0, "resized DIB must be live");
            buf.release();
            assert!(buf.is_empty() && buf.bits.is_null() && buf.old_bmp.is_null());
            assert_eq!((buf.w, buf.h), (0, 0));
            buf.release();
            assert!(buf.is_empty());
            ReleaseDC(std::ptr::null_mut(), screen);
        }
    }

    /// A 4-page PDF. Page 0 holds 7 images of different kinds (raw RGB, Flate RGB,
    /// gray, RGB with an SMask, a shared XObject drawn twice, an inline image),
    /// as the PDF that crashed the GPU path did. Returns the page-0 image boxes
    /// in PDF points (x, y from the bottom, w, h) with their RGB colors.
    fn write_multi_image_pdf(path: &std::path::Path) -> Vec<([f32; 4], [u8; 3])> {
        use lopdf::{dictionary, Document, Object, Stream};
        let mut doc = Document::with_version("1.4");
        let pages_id = doc.new_object_id();
        let n = 32usize;
        let solid = |c: [u8; 3]| -> Vec<u8> { c.iter().copied().cycle().take(n * n * 3).collect() };
        let rgb_img = |doc: &mut Document, c: [u8; 3], flate: bool, smask: Option<lopdf::ObjectId>| {
            let mut d = dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => n as i64, "Height" => n as i64,
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
            };
            if let Some(m) = smask {
                d.set("SMask", m);
            }
            let mut s = Stream::new(d, solid(c));
            if flate {
                s.compress().unwrap();
            }
            doc.add_object(s)
        };
        let colors: [[u8; 3]; 6] = [[255, 0, 0], [0, 160, 0], [0, 0, 255], [128, 128, 128], [255, 128, 0], [128, 0, 128]];
        let im0 = rgb_img(&mut doc, colors[0], false, None);
        let im1 = rgb_img(&mut doc, colors[1], true, None);
        let im2 = rgb_img(&mut doc, colors[2], true, None);
        let gray = doc.add_object(Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => n as i64, "Height" => n as i64,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 },
            vec![128u8; n * n],
        ));
        let mask = doc.add_object(Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => n as i64, "Height" => n as i64,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 },
            vec![255u8; n * n],
        ));
        let im4 = rgb_img(&mut doc, colors[4], true, Some(mask));
        // Boxes: 6 XObject draws (im2 drawn twice) and 1 inline image.
        let boxes: Vec<([f32; 4], [u8; 3])> = vec![
            ([40.0, 640.0, 120.0, 100.0], colors[0]),
            ([200.0, 640.0, 120.0, 100.0], colors[1]),
            ([360.0, 640.0, 120.0, 100.0], colors[2]),
            ([40.0, 480.0, 120.0, 100.0], colors[3]),
            ([200.0, 480.0, 120.0, 100.0], colors[4]),
            ([360.0, 480.0, 120.0, 100.0], colors[2]),
            ([40.0, 320.0, 120.0, 100.0], colors[5]),
        ];
        let names = ["Im0", "Im1", "Im2", "Im3", "Im4", "Im2"];
        let mut content = String::new();
        for (i, name) in names.iter().enumerate() {
            let [x, y, w, h] = boxes[i].0;
            content.push_str(&format!("q {w} 0 0 {h} {x} {y} cm /{name} Do Q\n"));
        }
        let [x, y, w, h] = boxes[6].0;
        let mut bytes = content.into_bytes();
        bytes.extend_from_slice(format!("q {w} 0 0 {h} {x} {y} cm BI /W 4 /H 4 /CS /RGB /BPC 8 ID ").as_bytes());
        bytes.extend(colors[5].iter().copied().cycle().take(4 * 4 * 3));
        bytes.extend_from_slice(b"\nEI Q\n");
        let c0 = doc.add_object(Stream::new(dictionary! {}, bytes));
        let res = dictionary! {
            "XObject" => dictionary! { "Im0" => im0, "Im1" => im1, "Im2" => im2, "Im3" => gray, "Im4" => im4 },
        };
        let mut kids: Vec<Object> = Vec::new();
        for pg in 0..4 {
            let contents = if pg == 0 {
                c0
            } else {
                doc.add_object(Stream::new(dictionary! {}, format!("q 0 0 1 rg 100 100 {} 200 re f Q\n", 100 + pg * 50).into_bytes()))
            };
            let page = doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => pages_id, "Contents" => contents, "Resources" => res.clone(),
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            });
            kids.push(page.into());
        }
        doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => 4 }));
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        doc.save(path).unwrap();
        boxes
    }

    fn open_pdf(path: &std::path::Path) -> PdfDocument {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.to_str().unwrap()))
            .unwrap()
            .join()
            .unwrap();
        PdfDocument::LoadFromFileAsync(&file).unwrap().join().unwrap()
    }

    #[test]
    fn d2d_engine_uses_warp_multithreaded_d2d_and_protected_d3d() {
        let _com = crate::TestCom::start();
        let engine = D2dPdfEngine::new().expect("engine must build");
        let slot = engine.dev.borrow();
        let dev = slot.as_ref().unwrap();
        unsafe {
            let d2d_mt: windows::Win32::Graphics::Direct2D::ID2D1Multithread = dev._d2d_factory.cast().unwrap();
            assert!(d2d_mt.GetMultithreadProtected().as_bool(), "the D2D factory must be multi-threaded");
            let mt: ID3D11Multithread = dev._d3d.GetImmediateContext().unwrap().cast().unwrap();
            assert!(mt.GetMultithreadProtected().as_bool(), "the D3D11 context must be multithread-protected");
            let dxgi: IDXGIDevice = dev._d3d.cast().unwrap();
            let desc = dxgi.GetAdapter().unwrap().GetDesc().unwrap();
            // Microsoft Basic Render Driver (WARP): vendor 0x1414, device 0x8C.
            assert_eq!((desc.VendorId, desc.DeviceId), (0x1414, 0x8C), "the device must be WARP, not the GPU");
        }
    }

    #[test]
    fn d2d_engine_renders_a_multi_image_pdf_cleanly() {
        let _com = crate::TestCom::start();
        let dir = std::env::temp_dir().join(format!("renotepad_pdf_view_render_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("multi-image.pdf");
        let boxes = write_multi_image_pdf(&path);
        let doc = open_pdf(&path);
        assert_eq!(doc.PageCount().unwrap(), 4);
        let engine = D2dPdfEngine::new().expect("engine must build");
        let sizes = collect_page_sizes(&doc);
        let (pw, ph) = sizes[0];
        assert!((pw - 816.0).abs() < 1.0 && (ph - 1056.0).abs() < 1.0, "612 x 792 pt = 816 x 1056 DIPs: {pw} x {ph}");
        let full = D2D_RECT_F { left: 0.0, top: 0.0, right: pw as f32, bottom: ph as f32 };

        // Several passes: the crash came on the first or a later render of page 0.
        for _ in 0..3 {
            let (w, h) = (pw as u32, ph as u32);
            let px = engine.render_region(&doc, 0, full, w, h).expect("page 0 must render");
            assert_eq!(px.len(), (w * h * 4) as usize);
            let s = 96.0 / 72.0;
            for ([x, y, bw, bh], rgb) in &boxes {
                let cx = ((x + bw / 2.0) * s) as usize;
                let cy = ((792.0 - (y + bh / 2.0)) * s) as usize;
                let i = (cy * w as usize + cx) * 4;
                let got = [px[i + 2], px[i + 1], px[i]];
                let close = got.iter().zip(rgb).all(|(a, b)| (*a as i32 - *b as i32).abs() <= 24);
                assert!(close, "image at ({x}, {y}) shows {got:?}, wants {rgb:?}");
            }
            for page in 1..4 {
                let px = engine.render_region(&doc, page, full, 408, 528).expect("pages 1-3 must render");
                assert!(px.as_chunks::<4>().0.iter().any(|p| p[0] > 200 && p[2] < 60), "page {page} shows its blue box");
            }
        }
        // A zoomed region (the big-page path of WM_PAINT) and a print-size page.
        let region = D2D_RECT_F { left: 40.0, top: 60.0, right: 400.0, bottom: 300.0 };
        engine.render_region(&doc, 0, region, 1440, 960).expect("region must render");
        engine.render_region(&doc, 0, full, 1700, 2200).expect("print size must render");

        // After a device loss the next render builds a new device.
        *engine.dev.borrow_mut() = None;
        engine.render_region(&doc, 0, full, 200, 260).expect("render must rebuild the device");
        assert!(engine.dev.borrow().is_some());

        // Bad source rectangles are errors, not a call into the renderer.
        for bad in [
            D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 10.0 },
            D2D_RECT_F { left: 5.0, top: 5.0, right: 1.0, bottom: 10.0 },
            D2D_RECT_F { left: 0.0, top: 0.0, right: f32::NAN, bottom: 10.0 },
            D2D_RECT_F { left: 0.0, top: 0.0, right: 10.0, bottom: f32::INFINITY },
        ] {
            assert!(engine.render_region(&doc, 0, bad, 10, 10).is_err());
        }
        assert!(engine.render_region(&doc, 99, full, 10, 10).is_err(), "a page past the end is an error");
        drop(doc);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn device_lost_codes_are_known() {
        for hr in [0x8899_000Cu32, 0x887A_0005, 0x887A_0006, 0x887A_0007, 0x887A_0020] {
            assert!(is_device_lost(HRESULT(hr as i32)), "{hr:#x}");
        }
        for hr in [0x8007_000Eu32, 0x8007_0057, 0] {
            assert!(!is_device_lost(HRESULT(hr as i32)), "{hr:#x}");
        }
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;

    fn en() -> &'static i18n::Strings {
        i18n::strings_for(i18n::Lang::En)
    }

    fn base() -> PdfStatus<'static> {
        PdfStatus { page: 2, total: 9, tool: "Hand (pan)".into(), edits: 0, page_pt: Some((612.0, 792.0)), zoom: ZoomMode::FitWidth, zoom_pct: 125, file_size: 1024 * 1024 * 6 / 5, error: None }
    }

    #[test]
    fn pdf_status_shows_page_tool_size_zoom_file_and_format() {
        let s = status_segments(en(), &base());
        assert_eq!((s.pos.as_str(), s.chars.as_str(), s.message.as_deref()), ("Page 2 of 9", "Hand (pan)", Some("612 x 792 pt")));
        assert_eq!((s.zoom.as_str(), s.eol.as_str(), s.encoding.as_str()), ("Fit width", "1.2 MB", "PDF"));
        assert!(s.pos_click && s.zoom_click, "the page opens Go to page; the zoom toggles Fit width / 100 %");
        let s = status_segments(en(), &PdfStatus { zoom: ZoomMode::Manual(1.25), tool: "Pen 4 px".into(), edits: 3, ..base() });
        assert_eq!((s.zoom.as_str(), s.chars.as_str()), ("125%", "Pen 4 px · 3 edits"));
        assert_eq!(s.message.as_deref(), Some("612 x 792 pt · Unsaved edits"));
        let s = status_segments(en(), &PdfStatus { edits: 1, zoom: ZoomMode::FitPage, ..base() });
        assert_eq!((s.chars.as_str(), s.zoom.as_str()), ("Hand (pan) · 1 edit", "Fit page"));
        // One page: nothing to go to.
        assert!(!status_segments(en(), &PdfStatus { page: 1, total: 1, ..base() }).pos_click);
        // A PDF that did not open: the error, the size and the format only.
        let s = status_segments(en(), &PdfStatus { error: Some("Password needed"), ..base() });
        assert_eq!((s.pos.as_str(), s.zoom.as_str(), s.message.as_deref(), s.encoding.as_str()), ("", "", Some("Password needed"), "PDF"));
        assert!(!s.pos_click && !s.zoom_click);
    }

    #[test]
    fn go_to_page_takes_only_a_page_of_the_document() {
        assert_eq!(parse_page("1", 9), Some(1));
        assert_eq!(parse_page(" 9 ", 9), Some(9));
        for bad in ["0", "10", "", "-1", "2.5", "two", "99999999999999999999"] {
            assert_eq!(parse_page(bad, 9), None, "{bad}");
        }
        assert_eq!(parse_page("1", 0), None, "an empty document has no page 1");
    }
}
