//! The Paint-style editing layer of the image view: the ribbon (Selection,
//! Image, Tools, Brushes, Shapes, Size, Colors, and Layers at the right end),
//! the Layers panel, the tools and their mouse and key handling, the text box,
//! and the Resize and color dialogs. The pixels, the layers and the undo
//! history live in image_edit::Editor; the ribbon look comes from ribbon.rs.

use super::{geom, notify, sync, zoom_at, Geom, State};
use crate::image_edit::{self as ie, BrushKind, Editor, Pen, Rect, Rgba, Rotation, Shape, ShapeStyle};
use crate::ribbon::{self, arc, circle, BtnState, Op};
use crate::{dialogs, i18n, muldiv, theme, wide};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{CheckDlgButton, CheckRadioButton, IsDlgButtonChecked, BST_CHECKED, EM_SETSEL, EM_UNDO, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Ribbon height at 96 DPI.
pub const RIBBON_H: i32 = ribbon::HEIGHT;
/// Drives the editor without the mouse (UI tests): wparam = command, lparam = argument.
pub const WM_IMAGE_CMD: u32 = WM_APP + 50;
/// From the text box: wparam 1 = commit, 0 = cancel.
const WM_TEXT_DONE: u32 = WM_APP + 51;
const TEXT_BOX_ID: usize = 0x7E1;

const fn c(r: u8, g: u8, b: u8) -> Rgba {
    ie::rgba(r, g, b, 255)
}

/// The 20 standard colors of Windows 11 Paint (two rows of ten).
pub const PALETTE: [Rgba; 20] = [
    c(0, 0, 0),
    c(127, 127, 127),
    c(136, 0, 21),
    c(237, 28, 36),
    c(255, 127, 39),
    c(255, 242, 0),
    c(34, 177, 76),
    c(0, 162, 232),
    c(63, 72, 204),
    c(163, 73, 164),
    c(255, 255, 255),
    c(195, 195, 195),
    c(185, 122, 87),
    c(255, 174, 201),
    c(255, 201, 14),
    c(239, 228, 176),
    c(181, 230, 29),
    c(153, 217, 234),
    c(112, 146, 190),
    c(200, 191, 231),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    /// View: drag pans, the wheel zooms. Nothing changes the image.
    Hand,
    Select,
    Pencil,
    Fill,
    Text,
    Eraser,
    Picker,
    Magnifier,
    Brush,
    Shape,
}

impl Tool {
    pub const ALL: [Tool; 10] = [Tool::Hand, Tool::Select, Tool::Pencil, Tool::Fill, Tool::Text, Tool::Eraser, Tool::Picker, Tool::Magnifier, Tool::Brush, Tool::Shape];

    fn name(self) -> &'static str {
        let t = i18n::tr();
        match self {
            Tool::Hand => t.img_tool_hand,
            Tool::Select => t.img_select_rect,
            Tool::Pencil => t.img_tool_pencil,
            Tool::Fill => t.img_tool_fill,
            Tool::Text => t.img_tool_text,
            Tool::Eraser => t.img_tool_eraser,
            Tool::Picker => t.img_tool_picker,
            Tool::Magnifier => t.img_tool_magnifier,
            Tool::Brush => t.img_brush_brush,
            Tool::Shape => t.img_group_shapes,
        }
    }
}

/// The Edit menu commands that the app routes to the image editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditCmd {
    Undo,
    Redo,
    SelectAll,
    Cut,
    Copy,
    Paste,
    Delete,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    SelectTool,
    SelectMenu,
    Crop,
    Resize,
    Rotate,
    Flip,
    Tool(Tool),
    BrushMain,
    BrushMenu,
    Shape(usize),
    GalleryUp,
    GalleryDown,
    Outline,
    Fill,
    Size,
    Color1,
    Color2,
    Palette(usize),
    Custom(usize),
    EditColors,
    /// The arrows at the ends of a ribbon too wide for the view.
    ScrollLeft,
    ScrollRight,
    /// Opens and closes the Layers panel (pinned at the right end of the ribbon).
    Layers,
    Panel(PHit),
}

/// The parts of the Layers panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PHit {
    Add,
    Close,
    /// A layer card (index into the layers, bottom = 0).
    Card(usize),
    Eye(usize),
    Up,
    Down,
    Duplicate,
    Merge,
    Delete,
    Opacity,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    None,
    Pan(i32, i32),
    /// Rubber band: anchor and current image pixel.
    Band((i32, i32), (i32, i32)),
    /// Moving the selection: mouse offset from its top-left corner.
    Move(i32, i32),
    Stroke((i32, i32), Pen),
    /// Dragging a shape: anchor pixel, right button.
    Shape((i32, i32), bool),
    Curve,
    Poly,
}

#[derive(Clone, Copy, Debug)]
struct CurveOp {
    p0: (i32, i32),
    p3: (i32, i32),
    c1: (i32, i32),
    c2: (i32, i32),
    stage: u8,
    right: bool,
}

#[derive(Clone, Debug)]
struct PolyOp {
    pts: Vec<(i32, i32)>,
    right: bool,
}

pub struct EditState {
    pub editor: Editor,
    pub tool: Tool,
    prev_tool: Tool,
    brush: BrushKind,
    shape: Shape,
    outline: bool,
    fill: bool,
    size_idx: usize,
    text_size_idx: usize,
    /// Palette clicks set Color 2 (else Color 1).
    slot2: bool,
    custom: [Option<Rgba>; 10],
    cust16: [u32; 16],
    drag: Drag,
    curve: Option<CurveOp>,
    poly: Option<PolyOp>,
    hover: Option<Hit>,
    tracking: bool,
    gallery_row: usize,
    /// How far (px) the ribbon is scrolled left when it overflows the view.
    ribbon_scroll: i32,
    text_box: HWND,
    text_at: (i32, i32),
    text_w: i32,
    text_font: HFONT,
    text_brush: HBRUSH,
    sel_bmp: HBITMAP,
    sel_dirty: bool,
    /// The Layers panel shows at the right of the image (closed by default).
    pub layers_open: bool,
    panel_scroll: i32,
    /// The number of the last "Layer n" name.
    layer_seq: u32,
}

/// Erased and vacated pixels are transparent unless the file can't hold alpha.
pub fn transparent_for(path: &str) -> bool {
    !matches!(ie::format_for_path(path), Some(ie::SaveFormat::Jpeg | ie::SaveFormat::Bmp))
}

impl EditState {
    pub fn new(canvas: ie::Canvas, path: &str) -> EditState {
        let mut editor = Editor::new(canvas);
        editor.transparent_bg = transparent_for(path);
        editor.set_layer_name(0, i18n::tr().img_layer_name.replace("{n}", "1"));
        let mut state = EditState {
            editor,
            tool: Tool::Hand,
            prev_tool: Tool::Hand,
            brush: BrushKind::Brush,
            shape: Shape::Rect,
            outline: true,
            fill: false,
            size_idx: 1,
            text_size_idx: 2,
            slot2: false,
            custom: [None; 10],
            cust16: [0x00FF_FFFF; 16],
            drag: Drag::None,
            curve: None,
            poly: None,
            hover: None,
            tracking: false,
            gallery_row: 0,
            ribbon_scroll: 0,
            text_box: std::ptr::null_mut(),
            text_at: (0, 0),
            text_w: 0,
            text_font: std::ptr::null_mut(),
            text_brush: std::ptr::null_mut(),
            sel_bmp: std::ptr::null_mut(),
            sel_dirty: true,
            // As the user left it, also after a restart.
            layers_open: crate::app::try_app().is_some_and(|a| a.settings.layers_panel),
            panel_scroll: 0,
            layer_seq: 1,
        };
        if let Some(a) = crate::app::try_app() {
            state.apply_ribbon(&a.settings.image_ribbon);
        }
        state
    }

    /// The tool, colors and sizes, for the next image and the next start. The
    /// color picker counts as the tool before it, as a pick goes back to that.
    fn ribbon_state(&self) -> String {
        let tool = if self.tool == Tool::Picker { self.prev_tool } else { self.tool };
        let at = |n: Option<usize>| n.unwrap_or(0) as u32;
        let mut v = vec![
            at(Tool::ALL.iter().position(|&t| t == tool)),
            at(BrushKind::ALL.iter().position(|&b| b == self.brush)),
            at(Shape::ALL.iter().position(|&s| s == self.shape)),
            self.outline as u32,
            self.fill as u32,
            self.size_idx as u32,
            self.text_size_idx as u32,
            self.slot2 as u32,
            self.editor.color1,
            self.editor.color2,
        ];
        v.extend(self.custom.iter().map(|c| c.unwrap_or(0)));
        v.extend(self.cust16);
        ribbon::pack(&v)
    }

    /// Takes a `ribbon_state`. Another text changes nothing.
    fn apply_ribbon(&mut self, s: &str) {
        let v = ribbon::unpack(s);
        if v.len() != 10 + self.custom.len() + self.cust16.len() {
            return;
        }
        let i = |k: usize| v[k] as usize;
        self.tool = Tool::ALL.get(i(0)).copied().unwrap_or(self.tool);
        self.prev_tool = self.tool;
        self.brush = BrushKind::ALL.get(i(1)).copied().unwrap_or(self.brush);
        self.shape = Shape::ALL.get(i(2)).copied().unwrap_or(self.shape);
        (self.outline, self.fill, self.slot2) = (v[3] != 0, v[4] != 0, v[7] != 0);
        self.size_idx = i(5).min(ie::SIZES.len() - 1);
        self.text_size_idx = i(6).min(ie::TEXT_SIZES.len() - 1);
        (self.editor.color1, self.editor.color2) = (v[8], v[9]);
        for (c, &n) in self.custom.iter_mut().zip(&v[10..]) {
            *c = (n != 0).then_some(n);
        }
        let from = 10 + self.custom.len();
        self.cust16.copy_from_slice(&v[from..]);
    }

    /// After an input of the user: the ribbon goes to the settings.
    fn keep_ribbon(&self) {
        if let Some(a) = crate::app::try_app() {
            a.settings.image_ribbon = self.ribbon_state();
        }
    }

    fn size(&self) -> i32 {
        ie::SIZES[self.size_idx.min(ie::SIZES.len() - 1)]
    }

    fn text_px(&self) -> i32 {
        ie::TEXT_SIZES[self.text_size_idx.min(ie::TEXT_SIZES.len() - 1)]
    }

    fn pen(&self, right: bool) -> Pen {
        let c = if right { self.editor.color2 } else { self.editor.color1 };
        match self.tool {
            Tool::Pencil => Pen::pencil(self.size(), c),
            Tool::Eraser => Pen::eraser(self.size(), self.editor.bg_px()),
            _ => Pen::brush(self.brush, self.size(), c),
        }
    }

    fn style(&self, right: bool) -> ShapeStyle {
        let (o, f) = if right { (self.editor.color2, self.editor.color1) } else { (self.editor.color1, self.editor.color2) };
        ShapeStyle { outline: self.outline || !self.fill, fill: self.fill, size: self.size(), outline_color: o, fill_color: f }
    }

    /// The ribbon button under the mouse, else the active tool with its size: "Brush 4 px".
    pub fn tool_label(&self) -> String {
        if let Some(h) = self.hover {
            return hit_name(self, h);
        }
        let name = self.tool.name().replace('&', "");
        match self.tool {
            Tool::Pencil | Tool::Brush | Tool::Eraser | Tool::Shape => format!("{name} {} px", self.size()),
            Tool::Text => format!("{name} {} px", self.text_px()),
            _ => name,
        }
    }

    /// The size of the rectangle being dragged out (selection band), or of the selection.
    pub fn sel_size(&self) -> Option<(i32, i32)> {
        if let Drag::Band(a, b) = self.drag {
            let r = Rect::from_corners(a.0, a.1, b.0, b.1);
            return Some((r.w, r.h));
        }
        self.editor.selection().map(|s| (s.rect.w, s.rect.h))
    }

    /// True while a mouse drag is under way (the status shows the drag, not the pixel).
    pub fn dragging(&self) -> bool {
        matches!(self.drag, Drag::Band(..) | Drag::Move(..))
    }
}

impl Drop for EditState {
    fn drop(&mut self) {
        unsafe {
            for h in [self.sel_bmp as HGDIOBJ, self.text_font as HGDIOBJ, self.text_brush as HGDIOBJ] {
                if !h.is_null() {
                    DeleteObject(h);
                }
            }
        }
    }
}

fn es(st: &mut State) -> &mut EditState {
    st.ed.as_deref_mut().expect("image editor")
}

fn shape_name(i: usize) -> String {
    i18n::tr().img_shape_names.split('|').nth(i).unwrap_or("").to_string()
}

fn hit_name(es: &EditState, h: Hit) -> String {
    let t = i18n::tr();
    let s = match h {
        Hit::SelectTool | Hit::SelectMenu => t.img_group_selection,
        Hit::Crop => t.img_crop,
        Hit::Resize => t.img_resize,
        Hit::Rotate => t.img_rotate,
        Hit::Flip => t.img_flip,
        Hit::Tool(tool) => tool.name(),
        Hit::BrushMain | Hit::BrushMenu => brush_name(es.brush),
        Hit::Shape(i) => return shape_name(i),
        Hit::GalleryUp | Hit::GalleryDown => t.img_group_shapes,
        Hit::Outline => t.img_outline,
        Hit::Fill => t.img_fill,
        Hit::Size => t.img_group_size,
        Hit::Color1 => t.img_color1,
        Hit::Color2 => t.img_color2,
        Hit::Palette(i) => return format!("#{:06X}", PALETTE[i] & 0xFF_FFFF),
        Hit::Custom(i) => return es.custom[i].map_or_else(|| t.img_edit_colors.to_string(), |c| format!("#{:06X}", c & 0xFF_FFFF)),
        Hit::EditColors => t.img_edit_colors,
        Hit::ScrollLeft => t.img_scroll_left,
        Hit::ScrollRight => t.img_scroll_right,
        Hit::Layers => t.img_group_layers,
        Hit::Panel(p) => match p {
            PHit::Add => t.img_layer_add,
            PHit::Close => t.img_layers_close,
            PHit::Card(i) => return es.editor.layers().get(i).map(|l| l.name.clone()).unwrap_or_default(),
            PHit::Eye(_) => t.img_layer_show_hide,
            PHit::Up => t.img_layer_up,
            PHit::Down => t.img_layer_down,
            PHit::Duplicate => t.img_layer_duplicate,
            PHit::Merge => t.img_layer_merge,
            PHit::Delete => t.img_layer_delete,
            PHit::Opacity => t.img_layer_opacity,
        },
    };
    s.replace('&', "")
}

fn brush_name(k: BrushKind) -> &'static str {
    let t = i18n::tr();
    match k {
        BrushKind::Brush => t.img_brush_brush,
        BrushKind::Marker => t.img_brush_marker,
        BrushKind::Highlighter => t.img_brush_highlighter,
        BrushKind::Pencil => t.img_brush_pencil,
    }
}

// ------------------------------------------------------------------ layout

type Items = Vec<(Hit, RECT)>;

struct Layout {
    items: Items,
    groups: Vec<(&'static str, i32, i32)>,
    /// Where the groups may paint: the whole ribbon, or the part between the scroll arrows.
    clip: RECT,
    /// 0 = the ribbon fits; else the largest `ribbon_scroll`.
    scroll_max: i32,
    /// The Layers group, pinned at the right end: (label, left, right).
    pinned: (&'static str, i32, i32),
}

fn rc(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

const GALLERY_ROWS: usize = 3;

fn gallery_cols(width: i32, dpi: u32) -> usize {
    let s = |v: i32| muldiv(v, dpi as i32, 96);
    let t = i18n::tr();
    // Every group but the gallery itself, with the gaps, and the pinned Layers group.
    let groups = [(t.img_group_selection, 48), (t.img_group_image, 66), (t.img_group_tools, 100), (t.img_group_brushes, 48), (t.img_group_size, 48), (t.img_group_colors, 88 + 200 + 4 + 44)];
    let fixed = s(6) + groups.map(|(label, w)| ribbon::group_width(label, s(w), dpi)).iter().sum::<i32>() + s(16 + 4 + 46) + s(20) * 7 + layers_pin(dpi);
    (((width - fixed) / s(20)).clamp(4, 8)) as usize
}

/// The width of the Layers button.
fn layers_w(dpi: u32) -> i32 {
    ribbon::group_width(i18n::tr().img_group_layers, muldiv(48, dpi as i32, 96), dpi)
}

/// The width of the pinned Layers group: its button, the margin and a separator gap.
fn layers_pin(dpi: u32) -> i32 {
    layers_w(dpi) + muldiv(6 + 20, dpi as i32, 96)
}

fn layout(es: &EditState, width: i32, dpi: u32) -> Layout {
    let s = |v: i32| muldiv(v, dpi as i32, 96);
    let t = i18n::tr();
    let (top, full, small, row2, gap) = (s(4), s(60), s(28), s(4) + s(32), s(10));
    let mut items = Vec::new();
    let mut groups = Vec::new();
    let mut x = s(6);
    let mut group = |items: &mut Items, x: &mut i32, label: &'static str, f: &mut dyn FnMut(&mut Items, i32) -> i32| {
        let first = items.len();
        let content = f(items, *x);
        let w = ribbon::fit_group(&mut items[first..], label, content, dpi);
        groups.push((label, *x, *x + w));
        *x += w + gap * 2;
    };
    group(&mut items, &mut x, t.img_group_selection, &mut |it, x| {
        it.push((Hit::SelectTool, rc(x, top, s(48), s(40))));
        it.push((Hit::SelectMenu, rc(x, top + s(40), s(48), s(20))));
        s(48)
    });
    group(&mut items, &mut x, t.img_group_image, &mut |it, x| {
        it.push((Hit::Crop, rc(x, top, s(32), small)));
        it.push((Hit::Resize, rc(x + s(34), top, s(32), small)));
        it.push((Hit::Rotate, rc(x, row2, s(32), small)));
        it.push((Hit::Flip, rc(x + s(34), row2, s(32), small)));
        s(66)
    });
    group(&mut items, &mut x, t.img_group_tools, &mut |it, x| {
        let tools = [Tool::Pencil, Tool::Fill, Tool::Text, Tool::Eraser, Tool::Picker, Tool::Magnifier];
        for (i, tool) in tools.iter().enumerate() {
            let (col, row) = ((i % 3) as i32, i / 3);
            it.push((Hit::Tool(*tool), rc(x + col * s(34), if row == 0 { top } else { row2 }, s(32), small)));
        }
        s(100)
    });
    group(&mut items, &mut x, t.img_group_brushes, &mut |it, x| {
        it.push((Hit::BrushMain, rc(x, top, s(48), s(40))));
        it.push((Hit::BrushMenu, rc(x, top + s(40), s(48), s(20))));
        s(48)
    });
    let cols = gallery_cols(width, dpi);
    let rows_total = Shape::ALL.len().div_ceil(cols);
    let first_row = es.gallery_row.min(rows_total.saturating_sub(GALLERY_ROWS));
    group(&mut items, &mut x, t.img_group_shapes, &mut |it, x| {
        let cell = s(20);
        for r in 0..GALLERY_ROWS {
            for col in 0..cols {
                let i = (first_row + r) * cols + col;
                if i < Shape::ALL.len() {
                    it.push((Hit::Shape(i), rc(x + col as i32 * cell, top + r as i32 * cell, cell, cell)));
                }
            }
        }
        let mut w = cols as i32 * cell;
        if rows_total > GALLERY_ROWS {
            it.push((Hit::GalleryUp, rc(x + w + s(2), top, s(14), s(30))));
            it.push((Hit::GalleryDown, rc(x + w + s(2), top + s(30), s(14), s(30))));
            w += s(16);
        }
        w += s(4);
        it.push((Hit::Outline, rc(x + w, top, s(46), small)));
        it.push((Hit::Fill, rc(x + w, row2, s(46), small)));
        w + s(46)
    });
    group(&mut items, &mut x, t.img_group_size, &mut |it, x| {
        it.push((Hit::Size, rc(x, top, s(48), full)));
        s(48)
    });
    group(&mut items, &mut x, t.img_group_colors, &mut |it, x| {
        it.push((Hit::Color1, rc(x, top, s(42), full)));
        it.push((Hit::Color2, rc(x + s(44), top, s(42), full)));
        let x0 = x + s(90);
        for i in 0..20 {
            let (col, row) = ((i % 10) as i32, (i / 10) as i32);
            it.push((Hit::Palette(i), rc(x0 + col * s(20), top + row * s(20), s(20), s(20))));
        }
        for j in 0..10 {
            it.push((Hit::Custom(j), rc(x0 + j as i32 * s(20), top + s(40), s(20), s(20))));
        }
        it.push((Hit::EditColors, rc(x0 + s(204), top, s(44), full)));
        s(90 + 204 + 44)
    });
    let total = x - gap * 2 + s(6);
    // Layers stays at the right end, as in Windows 11 Paint; the groups use the rest.
    // Too narrow (for example with the folder pane open): scroll the groups between two arrows.
    let avail = (width - layers_pin(dpi)).max(s(64));
    let ov = ribbon::overflow(&mut items, &mut groups, total, avail, es.ribbon_scroll, dpi);
    if ov.scroll_max > 0 {
        items.push((Hit::ScrollLeft, ov.left));
        items.push((Hit::ScrollRight, ov.right));
    }
    let lw = layers_w(dpi);
    let lx = width - s(6) - lw;
    items.push((Hit::Layers, rc(lx, top, lw, full)));
    Layout { items, groups, clip: ov.clip, scroll_max: ov.scroll_max, pinned: (t.img_group_layers, lx, lx + lw) }
}

unsafe fn ribbon_layout_of(hwnd: HWND, es: &EditState) -> Layout {
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    layout(es, cr.right, GetDpiForWindow(hwnd).max(96))
}

/// Scrolls an overflowing ribbon by `delta` px (negative = toward the left end).
unsafe fn scroll_ribbon(hwnd: HWND, st: &mut State, delta: i32) {
    let max = ribbon_layout_of(hwnd, es(st)).scroll_max;
    let e = es(st);
    let next = (e.ribbon_scroll.clamp(0, max) + delta).clamp(0, max);
    if next != e.ribbon_scroll {
        e.ribbon_scroll = next;
        e.hover = None;
        invalidate_ribbon(hwnd);
    }
}

unsafe fn ribbon_height(hwnd: HWND) -> i32 {
    muldiv(RIBBON_H, GetDpiForWindow(hwnd).max(96) as i32, 96)
}

unsafe fn hit_test(hwnd: HWND, es: &EditState, x: i32, y: i32) -> Option<Hit> {
    if y >= ribbon_height(hwnd) {
        if !es.layers_open {
            return None;
        }
        let (cw, ch) = client_size(hwnd);
        return panel_hit_at(&panel_layout(es, cw, ch, GetDpiForWindow(hwnd).max(96)), x, y).map(Hit::Panel);
    }
    let l = ribbon_layout_of(hwnd, es);
    let in_clip = x >= l.clip.left && x < l.clip.right;
    l.items
        .iter()
        .filter(|(h, _)| in_clip || matches!(h, Hit::ScrollLeft | Hit::ScrollRight | Hit::Layers))
        .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
        .map(|(h, _)| *h)
}

unsafe fn invalidate_ribbon(hwnd: HWND) {
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    cr.bottom = ribbon_height(hwnd);
    InvalidateRect(hwnd, &cr, 0);
}

// ------------------------------------------------------------------ icons

const IC_SELECT: u32 = 1;
const IC_CROP: u32 = 2;
const IC_RESIZE: u32 = 3;
const IC_ROTATE: u32 = 4;
const IC_FLIP: u32 = 5;
const IC_PENCIL: u32 = 6;
const IC_FILL: u32 = 7;
const IC_TEXT: u32 = 8;
const IC_ERASER: u32 = 9;
const IC_PICKER: u32 = 10;
const IC_ZOOM: u32 = 11;
const IC_BRUSH: u32 = 12;
const IC_SIZE: u32 = 13;
const IC_OUTLINE: u32 = 14;
const IC_FILLSHAPE: u32 = 15;
const IC_WHEEL: u32 = 16;
const IC_CHEVRON: u32 = 17;
const IC_UP: u32 = 18;
const IC_DOWN: u32 = 19;
const IC_LEFT: u32 = 20;
const IC_RIGHT: u32 = 21;
const IC_LAYERS: u32 = 22;
const IC_PLUS: u32 = 23;
const IC_CLOSE: u32 = 24;
const IC_EYE: u32 = 25;
const IC_EYE_OFF: u32 = 26;
const IC_DUPLICATE: u32 = 27;
const IC_MERGE: u32 = 28;
const IC_DELETE: u32 = 29;
const IC_SHAPE0: u32 = 100;

/// An eye: an almond outline and a pupil.
fn eye_ops() -> Vec<Op> {
    let mut outline = ie::bezier((2.0, 10.0), (6.0, 3.5), (14.0, 3.5), (18.0, 10.0));
    outline.extend(ie::bezier((18.0, 10.0), (14.0, 16.5), (6.0, 16.5), (2.0, 10.0)));
    vec![Op::Line(outline, true, 1.4), Op::Fill(circle(10.0, 10.0, 2.6, 2.6))]
}

fn dashes(pts: &[(f32, f32)], dash: f32) -> Vec<Op> {
    let mut ops = Vec::new();
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let steps = (len / dash).floor() as usize;
        for k in (0..steps).step_by(2) {
            let t0 = k as f32 * dash / len;
            let t1 = ((k + 1) as f32 * dash / len).min(1.0);
            ops.push(Op::Line(vec![(a.0 + (b.0 - a.0) * t0, a.1 + (b.1 - a.1) * t0), (a.0 + (b.0 - a.0) * t1, a.1 + (b.1 - a.1) * t1)], false, 1.4));
        }
    }
    ops
}

fn shape_icon(i: usize) -> Vec<Op> {
    let shape = Shape::ALL[i];
    let w = 1.4;
    match shape {
        Shape::Line => vec![Op::Line(vec![(3.0, 17.0), (17.0, 3.0)], false, w)],
        Shape::Curve => vec![Op::Line(ie::bezier((2.0, 15.0), (6.0, 0.0), (12.0, 22.0), (18.0, 5.0)), false, w)],
        Shape::Polygon => vec![Op::Line(vec![(3.0, 6.0), (11.0, 3.0), (17.0, 9.0), (13.0, 17.0), (4.0, 15.0)], true, w)],
        _ => {
            let pts = ie::shape_points(shape, (2, 3), (16, 16));
            vec![Op::Line(pts.iter().map(|&(x, y)| (x + 0.5, y)).collect(), true, w)]
        }
    }
}

fn icon_ops(id: u32) -> Vec<Op> {
    let w = 1.5;
    match id {
        IC_SELECT => dashes(&[(2.0, 4.0), (18.0, 4.0), (18.0, 16.0), (2.0, 16.0)], 2.0),
        IC_CROP => vec![Op::Line(vec![(5.5, 1.5), (5.5, 14.5), (18.5, 14.5)], false, w), Op::Line(vec![(1.5, 5.5), (14.5, 5.5), (14.5, 18.5)], false, w)],
        IC_RESIZE => vec![
            Op::Line(vec![(2.0, 9.0), (11.0, 9.0), (11.0, 18.0), (2.0, 18.0)], true, w),
            Op::Line(vec![(7.0, 5.0), (7.0, 2.0), (18.0, 2.0), (18.0, 13.0), (15.0, 13.0)], false, w),
            Op::Line(vec![(10.0, 10.0), (15.5, 4.5)], false, w),
            Op::Fill(vec![(16.5, 3.5), (16.5, 8.5), (11.5, 3.5)]),
        ],
        IC_ROTATE => vec![Op::Line(arc(10.0, 10.5, 6.5, -80.0, 200.0), false, w), Op::Fill(vec![(8.5, 0.5), (13.0, 4.0), (8.0, 7.5)])],
        IC_FLIP => {
            let mut v = vec![Op::Fill(vec![(8.5, 4.0), (8.5, 16.0), (1.5, 16.0)]), Op::Line(vec![(11.5, 4.0), (11.5, 16.0), (18.5, 16.0)], true, w)];
            v.extend(dashes(&[(10.0, 1.0), (10.0, 19.0)], 1.5).into_iter().take(5));
            v
        }
        IC_PENCIL => vec![
            Op::Line(vec![(3.0, 17.0), (4.5, 12.5), (13.5, 3.5), (16.5, 6.5), (7.5, 15.5)], true, w),
            Op::Fill(vec![(3.0, 17.0), (4.0, 14.0), (6.0, 16.0)]),
            Op::Line(vec![(11.5, 5.5), (14.5, 8.5)], false, w),
        ],
        IC_FILL => vec![Op::Line(vec![(3.0, 9.0), (9.5, 2.5), (16.0, 9.0), (9.5, 15.5)], true, w), Op::Line(vec![(3.0, 9.0), (16.0, 9.0)], false, w), Op::Fill(circle(17.0, 15.0, 1.8, 2.2))],
        IC_TEXT => vec![Op::Line(vec![(4.0, 17.0), (10.0, 3.0), (16.0, 17.0)], false, 1.7), Op::Line(vec![(6.5, 12.0), (13.5, 12.0)], false, 1.7)],
        IC_ERASER => vec![
            Op::Line(vec![(2.5, 12.5), (10.5, 4.5), (16.5, 10.5), (8.5, 18.5)], true, w),
            Op::Fill(vec![(2.5, 12.5), (6.5, 8.5), (12.5, 14.5), (8.5, 18.5)]),
            Op::Line(vec![(9.0, 18.5), (18.0, 18.5)], false, 1.2),
        ],
        IC_PICKER => vec![Op::Line(vec![(3.0, 17.0), (11.5, 8.5)], false, 2.0), Op::Fill(circle(14.5, 5.5, 3.2, 3.2)), Op::Line(vec![(9.5, 6.5), (13.5, 10.5)], false, 2.0)],
        IC_ZOOM => vec![Op::Line(circle(8.5, 8.5, 5.5, 5.5), true, w), Op::Line(vec![(12.5, 12.5), (18.0, 18.0)], false, 2.2)],
        IC_BRUSH => vec![Op::Line(vec![(17.5, 2.5), (10.0, 10.0)], false, 2.4), Op::Fill(vec![(8.0, 9.5), (10.5, 12.0), (8.0, 16.0), (2.0, 18.0), (3.5, 13.0)])],
        IC_SIZE => vec![
            Op::Line(vec![(3.0, 4.5), (17.0, 4.5)], false, 0.8),
            Op::Line(vec![(3.0, 9.0), (17.0, 9.0)], false, 1.8),
            Op::Line(vec![(3.0, 15.0), (17.0, 15.0)], false, 3.4),
        ],
        IC_OUTLINE => vec![Op::Line(vec![(3.0, 5.0), (17.0, 5.0), (17.0, 15.0), (3.0, 15.0)], true, 1.6)],
        IC_FILLSHAPE => vec![Op::Fill(vec![(3.0, 5.0), (17.0, 5.0), (17.0, 15.0), (3.0, 15.0)])],
        IC_WHEEL => ribbon::wheel_ops(),
        IC_CHEVRON => ribbon::chevron_ops(),
        IC_UP => vec![Op::Line(vec![(5.0, 12.0), (10.0, 7.0), (15.0, 12.0)], false, 1.6)],
        IC_DOWN => vec![Op::Line(vec![(5.0, 8.0), (10.0, 13.0), (15.0, 8.0)], false, 1.6)],
        IC_LEFT => ribbon::arrow_ops(true),
        IC_RIGHT => ribbon::arrow_ops(false),
        IC_LAYERS => vec![
            Op::Line(vec![(10.0, 2.5), (18.0, 6.5), (10.0, 10.5), (2.0, 6.5)], true, 1.4),
            Op::Line(vec![(2.0, 10.0), (10.0, 14.0), (18.0, 10.0)], false, 1.4),
            Op::Line(vec![(2.0, 13.5), (10.0, 17.5), (18.0, 13.5)], false, 1.4),
        ],
        IC_PLUS => vec![Op::Line(vec![(10.0, 3.0), (10.0, 17.0)], false, 1.6), Op::Line(vec![(3.0, 10.0), (17.0, 10.0)], false, 1.6)],
        IC_CLOSE => vec![Op::Line(vec![(4.5, 4.5), (15.5, 15.5)], false, 1.5), Op::Line(vec![(15.5, 4.5), (4.5, 15.5)], false, 1.5)],
        IC_EYE => eye_ops(),
        IC_EYE_OFF => {
            let mut v = eye_ops();
            v.push(Op::Line(vec![(3.5, 16.5), (16.5, 3.5)], false, 1.5));
            v
        }
        IC_DUPLICATE => vec![Op::Line(vec![(7.0, 7.0), (17.0, 7.0), (17.0, 17.0), (7.0, 17.0)], true, 1.4), Op::Line(vec![(3.0, 13.0), (3.0, 3.0), (13.0, 3.0)], false, 1.4)],
        IC_MERGE => vec![
            Op::Line(vec![(10.0, 2.5), (10.0, 10.0)], false, 1.5),
            Op::Fill(vec![(5.5, 8.5), (14.5, 8.5), (10.0, 13.5)]),
            Op::Line(vec![(3.0, 16.5), (17.0, 16.5)], false, 1.8),
        ],
        IC_DELETE => vec![
            Op::Line(vec![(3.0, 5.0), (17.0, 5.0)], false, 1.4),
            Op::Line(vec![(8.0, 5.0), (8.0, 2.8), (12.0, 2.8), (12.0, 5.0)], false, 1.3),
            Op::Line(vec![(5.0, 5.0), (6.0, 17.5), (14.0, 17.5), (15.0, 5.0)], false, 1.4),
            Op::Line(vec![(8.5, 8.0), (8.5, 15.0)], false, 1.1),
            Op::Line(vec![(11.5, 8.0), (11.5, 15.0)], false, 1.1),
        ],
        id if id >= IC_SHAPE0 => shape_icon((id - IC_SHAPE0) as usize),
        _ => Vec::new(),
    }
}

fn draw_icon(dc: HDC, r: RECT, id: u32, px: i32, color: u32) {
    ribbon::icon(dc, r, id, px, color, &|| icon_ops(id));
}

// ------------------------------------------------------------------ painting

/// Paints the ribbon across the top of the view.
pub unsafe fn paint_ribbon(dc: HDC, st: &mut State, width: i32, dpi: u32) {
    let es = es(st);
    let s = |v: i32| muldiv(v, dpi as i32, 96);
    let col = ribbon::colors();
    ribbon::paint_frame(dc, width, dpi);
    let l = layout(es, width, dpi);
    let font = ribbon::group_font(dpi);
    let saved = SaveDC(dc);
    IntersectClipRect(dc, l.clip.left, l.clip.top, l.clip.right, l.clip.bottom);
    ribbon::paint_groups(dc, &l.groups, font, dpi);
    let has_sel = es.editor.selection().is_some();
    let big = s(24);
    let mid = s(18);
    for (hit, r) in &l.items {
        let r = *r;
        if matches!(hit, Hit::ScrollLeft | Hit::ScrollRight | Hit::Layers | Hit::Panel(_)) {
            continue;
        }
        let selected = match hit {
            Hit::SelectTool => es.tool == Tool::Select,
            Hit::Tool(t) => es.tool == *t,
            Hit::BrushMain => es.tool == Tool::Brush,
            Hit::Shape(i) => es.tool == Tool::Shape && Shape::ALL[*i] == es.shape,
            Hit::Color1 => !es.slot2,
            Hit::Color2 => es.slot2,
            _ => false,
        };
        let state = BtnState { hover: es.hover == Some(*hit), pressed: false, selected };
        if !matches!(hit, Hit::Palette(_) | Hit::Custom(_)) {
            ribbon::button_bg(dc, r, state, s(4));
        }
        let fg = col.text;
        match hit {
            Hit::SelectTool => draw_icon(dc, r, IC_SELECT, big, fg),
            Hit::BrushMain => draw_icon(dc, r, IC_BRUSH, big, fg),
            Hit::SelectMenu | Hit::BrushMenu => draw_icon(dc, r, IC_CHEVRON, s(12), fg),
            Hit::Crop => draw_icon(dc, r, IC_CROP, mid, if has_sel { fg } else { col.label }),
            Hit::Resize => draw_icon(dc, r, IC_RESIZE, mid, fg),
            Hit::Rotate => draw_icon(dc, r, IC_ROTATE, mid, fg),
            Hit::Flip => draw_icon(dc, r, IC_FLIP, mid, fg),
            Hit::Tool(t) => {
                let id = match t {
                    Tool::Pencil => IC_PENCIL,
                    Tool::Fill => IC_FILL,
                    Tool::Text => IC_TEXT,
                    Tool::Eraser => IC_ERASER,
                    Tool::Picker => IC_PICKER,
                    _ => IC_ZOOM,
                };
                draw_icon(dc, r, id, mid, fg);
            }
            Hit::Shape(i) => draw_icon(dc, r, IC_SHAPE0 + *i as u32, s(16), fg),
            Hit::GalleryUp => draw_icon(dc, r, IC_UP, s(12), fg),
            Hit::GalleryDown => draw_icon(dc, r, IC_DOWN, s(12), fg),
            Hit::Outline | Hit::Fill => {
                let left = RECT { right: r.left + s(28), ..r };
                let right = RECT { left: r.left + s(28), ..r };
                draw_icon(dc, left, if *hit == Hit::Outline { IC_OUTLINE } else { IC_FILLSHAPE }, mid, fg);
                draw_icon(dc, right, IC_CHEVRON, s(10), fg);
            }
            Hit::Size => {
                draw_icon(dc, RECT { bottom: r.top + s(40), ..r }, IC_SIZE, big, fg);
                draw_icon(dc, RECT { top: r.top + s(40), ..r }, IC_CHEVRON, s(12), fg);
            }
            Hit::Color1 | Hit::Color2 => {
                let c = if *hit == Hit::Color1 { es.editor.color1 } else { es.editor.color2 };
                let cx = (r.left + r.right) / 2;
                ribbon::swatch(dc, cx, r.top + s(22), s(28), c, if selected { col.accent } else { col.sep });
                let tiny = theme::font(theme::ui_face(), 10, dpi);
                let n = if *hit == Hit::Color1 { "1" } else { "2" };
                ribbon::label(dc, RECT { top: r.top + s(40), ..r }, n, tiny, col.label);
                DeleteObject(tiny);
            }
            Hit::Palette(i) => {
                if state.hover {
                    ribbon::button_bg(dc, r, state, s(4));
                }
                ribbon::swatch(dc, (r.left + r.right) / 2, (r.top + r.bottom) / 2, s(16), PALETTE[*i], col.sep);
            }
            Hit::Custom(j) => {
                if state.hover {
                    ribbon::button_bg(dc, r, state, s(4));
                }
                ribbon::swatch(dc, (r.left + r.right) / 2, (r.top + r.bottom) / 2, s(16), es.custom[*j].unwrap_or(0), col.sep);
            }
            Hit::EditColors => {
                draw_icon(dc, RECT { bottom: r.top + s(40), ..r }, IC_WHEEL, big, fg);
            }
            Hit::ScrollLeft | Hit::ScrollRight | Hit::Layers | Hit::Panel(_) => {}
        }
        if selected && matches!(hit, Hit::SelectTool | Hit::Tool(_) | Hit::BrushMain) {
            ribbon::selected_bar(dc, r, dpi);
        }
    }
    RestoreDC(dc, saved);
    let scroll = es.ribbon_scroll.clamp(0, l.scroll_max);
    for (hit, r) in &l.items {
        let (left, live) = match hit {
            Hit::ScrollLeft => (true, scroll > 0),
            Hit::ScrollRight => (false, scroll < l.scroll_max),
            _ => continue,
        };
        ribbon::paint_arrow(dc, *r, left, live, es.hover == Some(*hit), dpi);
    }
    // The pinned Layers group: a separator, the button and its label.
    let (label, x0, x1) = l.pinned;
    ribbon::paint_groups(dc, &[(label, x0, x1)], font, dpi);
    ribbon::separator(dc, x0 - s(10), s(8), s(84));
    if let Some(&(_, r)) = l.items.iter().find(|(h, _)| *h == Hit::Layers) {
        let state = BtnState { hover: es.hover == Some(Hit::Layers), pressed: false, selected: es.layers_open };
        ribbon::button_bg(dc, r, state, s(4));
        draw_icon(dc, r, IC_LAYERS, big, col.text);
        if es.layers_open {
            ribbon::selected_bar(dc, r, dpi);
        }
    }
    DeleteObject(font);
}

unsafe fn dashed_frame(dc: HDC, r: RECT) {
    let white = CreatePen(PS_SOLID, 1, 0x00FF_FFFF);
    let black = CreatePen(PS_DOT, 1, 0);
    let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
    let old_pen = SelectObject(dc, white);
    Rectangle(dc, r.left - 1, r.top - 1, r.right + 1, r.bottom + 1);
    SelectObject(dc, black);
    SetBkMode(dc, TRANSPARENT as i32);
    Rectangle(dc, r.left - 1, r.top - 1, r.right + 1, r.bottom + 1);
    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
    DeleteObject(white);
    DeleteObject(black);
}

/// The floating selection, the rubber band and the dashed frames, over the image.
pub unsafe fn paint_overlay(dc: HDC, st: &mut State, g: &Geom) {
    let checker = st.checker_brush;
    let es = es(st);
    // With layers the composite already shows the moved selection in its place.
    let simple = es.editor.is_simple();
    if let Some(sel) = es.editor.selection() {
        let r = g.rect_to_client(sel.rect);
        if sel.moved && simple {
            if let Some(o) = sel.origin {
                let orc = g.rect_to_client(o);
                if es.editor.transparent_bg && !checker.is_null() {
                    SetBrushOrgEx(dc, g.dx, g.dy, std::ptr::null_mut());
                    FillRect(dc, &orc, checker);
                } else {
                    theme::fill(dc, &orc, ie::colorref(es.editor.color2));
                }
            }
            if es.sel_dirty || es.sel_bmp.is_null() {
                if !es.sel_bmp.is_null() {
                    DeleteObject(es.sel_bmp);
                }
                es.sel_bmp = ribbon::dib_of(&sel.pixels);
                es.sel_dirty = false;
            }
            let src = CreateCompatibleDC(dc);
            let old = SelectObject(src, es.sel_bmp);
            let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            GdiAlphaBlend(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, src, 0, 0, sel.pixels.w, sel.pixels.h, bf);
            SelectObject(src, old);
            DeleteDC(src);
        }
        dashed_frame(dc, r);
    }
    if let Drag::Band(a, b) = es.drag {
        dashed_frame(dc, g.rect_to_client(Rect::from_corners(a.0, a.1, b.0, b.1)));
    }
}

// ------------------------------------------------------------------ actions

/// Pixels changed: copy them to the screen bitmap, repaint, tell the app.
unsafe fn changed(hwnd: HWND, st: &mut State, r: Option<Rect>) {
    es(st).sel_dirty = true;
    sync(st, r);
    InvalidateRect(hwnd, std::ptr::null(), 0);
    notify(hwnd, st);
}

/// Ends any multi-step operation (text box, curve, polygon) so the next one starts clean.
unsafe fn finish_pending(hwnd: HWND, st: &mut State) {
    commit_text(hwnd, st, true);
    let e = es(st);
    if e.curve.take().is_some() {
        e.editor.end();
    }
    if let Some(p) = e.poly.take() {
        let style = e.style(p.right);
        e.editor.preview_reset();
        let pts: Vec<(f32, f32)> = p.pts.iter().map(|&(x, y)| (x as f32 + 0.5, y as f32 + 0.5)).collect();
        e.editor.draw_polyline(&pts, pts.len() >= 3, &style);
        e.editor.end();
    }
    if e.editor.in_op() {
        e.editor.end();
    }
    e.drag = Drag::None;
    changed(hwnd, st, None);
}

unsafe fn set_tool(hwnd: HWND, st: &mut State, tool: Tool) {
    finish_pending(hwnd, st);
    let e = es(st);
    let tool = if e.tool == tool && tool != Tool::Hand && tool != Tool::Shape && tool != Tool::Brush { Tool::Hand } else { tool };
    if tool != Tool::Select && e.editor.selection().is_some() {
        e.editor.commit_selection();
    }
    if tool != Tool::Picker {
        e.prev_tool = tool;
    }
    e.tool = tool;
    changed(hwnd, st, None);
}

unsafe fn popup(hwnd: HWND, at: RECT, items: &[(u32, String, bool, bool)]) -> u32 {
    let m = CreatePopupMenu();
    for (id, text, checked, enabled) in items {
        let w = i18n::menu_text(text);
        let flags = MF_STRING | if *checked { MF_CHECKED } else { 0 } | if *enabled { 0 } else { MF_GRAYED };
        AppendMenuW(m, flags, *id as usize, w.as_ptr());
    }
    let mut pt = POINT { x: at.left, y: at.bottom };
    ClientToScreen(hwnd, &mut pt);
    let cmd = TrackPopupMenuEx(m, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_NONOTIFY, pt.x, pt.y, hwnd, std::ptr::null()) as u32;
    DestroyMenu(m);
    cmd
}

unsafe fn ribbon_click(hwnd: HWND, st: &mut State, hit: Hit, at: RECT, right: bool) {
    let t = i18n::tr();
    match hit {
        Hit::SelectTool => set_tool(hwnd, st, Tool::Select),
        Hit::SelectMenu => {
            let has = es(st).editor.selection().is_some();
            let items = [(1, t.img_select_rect.to_string(), es(st).tool == Tool::Select, true), (2, t.img_select_all.to_string(), false, true), (3, t.img_select_delete.to_string(), false, has)];
            match popup(hwnd, at, &items) {
                1 => set_tool(hwnd, st, Tool::Select),
                2 => {
                    command(hwnd, st, EditCmd::SelectAll);
                }
                3 => {
                    command(hwnd, st, EditCmd::Delete);
                }
                _ => {}
            }
        }
        Hit::Crop => {
            finish_pending(hwnd, st);
            if es(st).editor.crop_to_selection() {
                st.pan_x = 0.0;
                st.pan_y = 0.0;
            }
            changed(hwnd, st, None); // also with no crop: the selection is stamped
        }
        Hit::Resize => resize_with_dialog(hwnd, st),
        Hit::Rotate => {
            let items = [(1, t.img_rotate_right.to_string(), false, true), (2, t.img_rotate_left.to_string(), false, true), (3, t.img_rotate_180.to_string(), false, true)];
            let rot = match popup(hwnd, at, &items) {
                1 => Some(Rotation::Right90),
                2 => Some(Rotation::Left90),
                3 => Some(Rotation::Half),
                _ => None,
            };
            if let Some(r) = rot {
                finish_pending(hwnd, st);
                es(st).editor.rotate(r);
                changed(hwnd, st, None);
            }
        }
        Hit::Flip => {
            let items = [(1, t.img_flip_vertical.to_string(), false, true), (2, t.img_flip_horizontal.to_string(), false, true)];
            let pick = popup(hwnd, at, &items);
            if pick == 1 || pick == 2 {
                finish_pending(hwnd, st);
                es(st).editor.flip(pick == 2);
                changed(hwnd, st, None);
            }
        }
        Hit::Tool(tool) => set_tool(hwnd, st, tool),
        Hit::BrushMain => set_tool(hwnd, st, Tool::Brush),
        Hit::BrushMenu => {
            let cur = es(st).brush;
            let items: Vec<_> = BrushKind::ALL.iter().enumerate().map(|(i, k)| (i as u32 + 1, brush_name(*k).to_string(), *k == cur, true)).collect();
            let pick = popup(hwnd, at, &items) as usize;
            if (1..=BrushKind::ALL.len()).contains(&pick) {
                es(st).brush = BrushKind::ALL[pick - 1];
                set_tool(hwnd, st, Tool::Brush);
            }
        }
        Hit::Shape(i) => {
            es(st).shape = Shape::ALL[i];
            set_tool(hwnd, st, Tool::Shape);
        }
        Hit::GalleryUp => {
            let e = es(st);
            e.gallery_row = e.gallery_row.saturating_sub(1);
        }
        Hit::GalleryDown => {
            let mut cr: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut cr);
            let cols = gallery_cols(cr.right, GetDpiForWindow(hwnd).max(96));
            let rows = Shape::ALL.len().div_ceil(cols);
            let e = es(st);
            e.gallery_row = (e.gallery_row + 1).min(rows.saturating_sub(GALLERY_ROWS));
        }
        Hit::Outline | Hit::Fill => {
            let outline = hit == Hit::Outline;
            let on = if outline { es(st).outline } else { es(st).fill };
            let (none, solid) = if outline { (t.img_outline_none, t.img_outline_solid) } else { (t.img_fill_none, t.img_fill_solid) };
            let items = [(1, none.to_string(), !on, true), (2, solid.to_string(), on, true)];
            let pick = popup(hwnd, at, &items);
            if pick == 1 || pick == 2 {
                let e = es(st);
                if outline {
                    e.outline = pick == 2;
                } else {
                    e.fill = pick == 2;
                }
            }
        }
        Hit::Size => {
            let text_mode = es(st).tool == Tool::Text;
            let (list, cur): (&[i32], usize) = if text_mode { (&ie::TEXT_SIZES, es(st).text_size_idx) } else { (&ie::SIZES, es(st).size_idx) };
            let items: Vec<_> = list.iter().enumerate().map(|(i, n)| (i as u32 + 1, t.img_size_px.replace("{n}", &n.to_string()), i == cur, true)).collect();
            let pick = popup(hwnd, at, &items) as usize;
            if (1..=list.len()).contains(&pick) {
                let e = es(st);
                if text_mode {
                    e.text_size_idx = pick - 1;
                    restyle_text_box(hwnd, st);
                } else {
                    e.size_idx = pick - 1;
                }
            }
        }
        Hit::Color1 => es(st).slot2 = false,
        Hit::Color2 => es(st).slot2 = true,
        Hit::Palette(i) => set_color(hwnd, st, PALETTE[i], right),
        Hit::Custom(j) => {
            if let Some(c) = es(st).custom[j] {
                set_color(hwnd, st, c, right);
            } else {
                edit_colors(hwnd, st);
            }
        }
        Hit::EditColors => edit_colors(hwnd, st),
        Hit::ScrollLeft => scroll_ribbon(hwnd, st, -muldiv(120, GetDpiForWindow(hwnd).max(96) as i32, 96)),
        Hit::ScrollRight => scroll_ribbon(hwnd, st, muldiv(120, GetDpiForWindow(hwnd).max(96) as i32, 96)),
        Hit::Layers => {
            let open = !es(st).layers_open;
            toggle_layers(hwnd, st, open);
        }
        Hit::Panel(p) => panel_click(hwnd, st, p, at),
    }
    invalidate_ribbon(hwnd);
    notify(hwnd, st);
}

unsafe fn set_color(hwnd: HWND, st: &mut State, c: Rgba, right: bool) {
    let e = es(st);
    if right || e.slot2 {
        e.editor.color2 = c;
    } else {
        e.editor.color1 = c;
    }
    if !e.text_box.is_null() {
        InvalidateRect(e.text_box, std::ptr::null(), 1);
    }
    invalidate_ribbon(hwnd);
}

unsafe fn edit_colors(hwnd: HWND, st: &mut State) {
    let e = es(st);
    let init = if e.slot2 { e.editor.color2 } else { e.editor.color1 };
    let mut cust = e.cust16;
    let picked = ribbon::choose_color(GetParent(hwnd), ie::colorref(init), &mut cust);
    let e = es(st);
    e.cust16 = cust;
    if let Some(cref) = picked {
        let c = ie::from_colorref(cref);
        if !e.custom.contains(&Some(c)) {
            e.custom.rotate_right(1);
            e.custom[0] = Some(c);
        }
        let slot2 = e.slot2;
        set_color(hwnd, st, c, slot2);
    }
}

/// An Edit-menu command. True when it did something.
pub unsafe fn command(hwnd: HWND, st: &mut State, cmd: EditCmd) -> bool {
    let tb = es(st).text_box;
    if !tb.is_null() {
        match cmd {
            EditCmd::Undo => SendMessageW(tb, EM_UNDO, 0, 0),
            EditCmd::SelectAll => SendMessageW(tb, EM_SETSEL, 0, -1),
            EditCmd::Cut => SendMessageW(tb, WM_CUT, 0, 0),
            EditCmd::Copy => SendMessageW(tb, WM_COPY, 0, 0),
            EditCmd::Paste => SendMessageW(tb, WM_PASTE, 0, 0),
            EditCmd::Delete => SendMessageW(tb, WM_CLEAR, 0, 0),
            EditCmd::Redo => 0,
        };
        return true;
    }
    let owner = GetParent(hwnd);
    let done = match cmd {
        EditCmd::Undo => {
            let e = es(st);
            e.curve = None;
            e.poly = None;
            e.drag = Drag::None;
            // The first press began the operation, so undo drops only the curve or polygon.
            e.editor.undo()
        }
        EditCmd::Redo => es(st).editor.redo(),
        EditCmd::SelectAll => {
            if es(st).tool != Tool::Select {
                set_tool(hwnd, st, Tool::Select);
            }
            es(st).editor.select_all();
            true
        }
        EditCmd::Copy => match es(st).editor.selection_pixels() {
            Some(px) => ie::copy_to_clipboard(owner, &px),
            None => ie::copy_to_clipboard(owner, &es(st).editor.composite()),
        },
        EditCmd::Cut => match es(st).editor.selection_pixels() {
            Some(px) => ie::copy_to_clipboard(owner, &px) && es(st).editor.cut_selection().is_some(),
            None => false,
        },
        EditCmd::Paste => match ie::paste_from_clipboard(owner) {
            Some(img) => {
                finish_pending(hwnd, st);
                let g = geom(hwnd, st);
                let (x, y) = g.to_img(g.dx.max(0), g.dy.max(g.top));
                if es(st).tool != Tool::Select {
                    set_tool(hwnd, st, Tool::Select);
                }
                es(st).editor.paste(img, x.max(0), y.max(0))
            }
            None => false,
        },
        EditCmd::Delete => !es(st).editor.delete_selection().is_empty() || es(st).editor.selection().is_none(),
    };
    changed(hwnd, st, None);
    done
}

pub fn can(st: &mut State, cmd: EditCmd) -> bool {
    let e = es(st);
    if !e.text_box.is_null() {
        return cmd != EditCmd::Redo;
    }
    match cmd {
        EditCmd::Undo => e.editor.can_undo(),
        EditCmd::Redo => e.editor.can_redo(),
        EditCmd::SelectAll | EditCmd::Copy => true,
        EditCmd::Cut | EditCmd::Delete => e.editor.selection().is_some(),
        EditCmd::Paste => ie::clipboard_has_image(),
    }
}

/// Text, a curve, a polygon or a stroke is not finished: Save would write it.
pub fn pending(es: &EditState) -> bool {
    es.curve.is_some() || es.poly.is_some() || es.editor.in_op() || (!es.text_box.is_null() && !dialogs::get_text(es.text_box).trim().is_empty())
}

/// Before Save, zoom or a tab switch: stamp text and pending shapes.
pub unsafe fn settle(hwnd: HWND, st: &mut State) {
    if es(st).text_box.is_null() && es(st).curve.is_none() && es(st).poly.is_none() && !es(st).editor.in_op() {
        return;
    }
    finish_pending(hwnd, st);
}

// ------------------------------------------------------------------ text box

unsafe extern "system" fn text_box_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_KEYDOWN {
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        if wp as u16 == VK_ESCAPE {
            PostMessageW(GetParent(h), WM_TEXT_DONE, 0, 0);
            return 0;
        }
        if wp as u16 == VK_RETURN && ctrl {
            PostMessageW(GetParent(h), WM_TEXT_DONE, 1, 0);
            return 0;
        }
    }
    if msg == WM_CHAR && (wp == 0x1B || wp == 0x0A) {
        return 0;
    }
    DefSubclassProc(h, msg, wp, lp)
}

unsafe fn text_font(px: i32) -> HFONT {
    theme::font("Segoe UI", px.max(1), 96)
}

unsafe fn open_text_box(hwnd: HWND, st: &mut State, p: (i32, i32)) {
    let g = geom(hwnd, st);
    let e = es(st);
    let px = e.text_px();
    e.text_at = p;
    e.text_w = (px * 12).min(e.editor.width() - p.0).max(px * 2);
    let font = text_font((px as f64 * g.z).round() as i32);
    let (cx, cy) = g.to_client(p.0, p.1);
    let w = ((e.text_w as f64) * g.z).round() as i32;
    let h = ((px as f64 * 1.5) * g.z).round() as i32 + 4;
    let cls = wide("EDIT");
    let tb = CreateWindowExW(
        0,
        cls.as_ptr(),
        std::ptr::null(),
        WS_CHILD | WS_VISIBLE | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
        cx,
        cy,
        w.max(8),
        h.max(8),
        hwnd,
        TEXT_BOX_ID as _,
        dialogs::hinstance(),
        std::ptr::null(),
    );
    if tb.is_null() {
        DeleteObject(font);
        return;
    }
    SendMessageW(tb, WM_SETFONT, font as usize, 1);
    SetWindowSubclass(tb, Some(text_box_proc), 1, 0);
    let e = es(st);
    e.text_box = tb;
    e.text_font = font;
    SetFocus(tb);
}

unsafe fn restyle_text_box(hwnd: HWND, st: &mut State) {
    let tb = es(st).text_box;
    if tb.is_null() {
        return;
    }
    let g = geom(hwnd, st);
    let e = es(st);
    let font = text_font((e.text_px() as f64 * g.z).round() as i32);
    SendMessageW(tb, WM_SETFONT, font as usize, 1);
    if !e.text_font.is_null() {
        DeleteObject(e.text_font);
    }
    e.text_font = font;
    fit_text_box(hwnd, st);
}

unsafe fn fit_text_box(hwnd: HWND, st: &mut State) {
    let tb = es(st).text_box;
    if tb.is_null() {
        return;
    }
    let g = geom(hwnd, st);
    let e = es(st);
    let text = dialogs::get_text(tb);
    let (_, h) = ie::measure_text(e.text_w, &text, e.text_px());
    let h = ((h.max(e.text_px()) as f64 + e.text_px() as f64 * 0.5) * g.z).round() as i32 + 4;
    let w = ((e.text_w as f64) * g.z).round() as i32;
    SetWindowPos(tb, std::ptr::null_mut(), 0, 0, w.max(8), h.max(8), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
}

/// Stamps (or drops) the text box's text onto the image.
unsafe fn commit_text(hwnd: HWND, st: &mut State, keep: bool) {
    let e = es(st);
    let tb = e.text_box;
    if tb.is_null() {
        return;
    }
    let text = dialogs::get_text(tb);
    e.text_box = std::ptr::null_mut();
    DestroyWindow(tb);
    if !e.text_font.is_null() {
        DeleteObject(e.text_font);
        e.text_font = std::ptr::null_mut();
    }
    let px = e.text_px();
    let (_, h) = ie::measure_text(e.text_w, &text, px);
    let r = Rect::new(e.text_at.0, e.text_at.1, e.text_w, h + px / 2 + 2);
    let color = e.editor.color1;
    if keep && !text.trim().is_empty() {
        let d = e.editor.draw_text(r, &text, px, color);
        changed(hwnd, st, Some(d));
    } else {
        notify(hwnd, st); // the unsaved mark goes with the text
    }
    SetFocus(hwnd);
}

// ------------------------------------------------------------------ mouse

fn constrain(anchor: (i32, i32), p: (i32, i32), line: bool) -> (i32, i32) {
    let (dx, dy) = (p.0 - anchor.0, p.1 - anchor.1);
    if line {
        // Snap to 0, 45 or 90 degrees.
        let (ax, ay) = (dx.abs(), dy.abs());
        if ax > ay * 2 {
            (p.0, anchor.1)
        } else if ay > ax * 2 {
            (anchor.0, p.1)
        } else {
            let m = ax.max(ay);
            (anchor.0 + m * dx.signum(), anchor.1 + m * dy.signum())
        }
    } else {
        let m = dx.abs().max(dy.abs());
        (anchor.0 + m * if dx < 0 { -1 } else { 1 }, anchor.1 + m * if dy < 0 { -1 } else { 1 })
    }
}

fn shift() -> bool {
    unsafe { GetKeyState(VK_SHIFT as i32) < 0 }
}

fn fpt(p: (i32, i32)) -> (f32, f32) {
    (p.0 as f32 + 0.5, p.1 as f32 + 0.5)
}

unsafe fn preview_curve(st: &mut State) -> Rect {
    let e = es(st);
    let Some(cv) = e.curve else { return Rect::default() };
    let style = e.style(cv.right);
    let old = e.editor.preview_reset();
    let pts = ie::bezier(fpt(cv.p0), fpt(cv.c1), fpt(cv.c2), fpt(cv.p3));
    old.union(&e.editor.draw_polyline(&pts, false, &style))
}

unsafe fn preview_poly(st: &mut State) -> Rect {
    let e = es(st);
    let Some(p) = &e.poly else { return Rect::default() };
    let style = e.style(p.right);
    let pts: Vec<(f32, f32)> = p.pts.iter().map(|&q| fpt(q)).collect();
    let old = e.editor.preview_reset();
    old.union(&e.editor.draw_polyline(&pts, false, &style))
}

unsafe fn button_down(hwnd: HWND, st: &mut State, x: i32, y: i32, right: bool, dbl: bool) {
    SetFocus(hwnd);
    // A second button during a drag: the drag goes on, and its operation stays one step.
    if !matches!(es(st).drag, Drag::None) {
        return;
    }
    if let Some(hit) = hit_test(hwnd, es(st), x, y) {
        if let Hit::Panel(p) = hit {
            if !right {
                let at = panel_rect(hwnd, es(st), p).unwrap_or(rc(x, y, 0, 0));
                panel_click(hwnd, st, p, at);
            }
            return;
        }
        let l = ribbon_layout_of(hwnd, es(st));
        let at = l.items.iter().find(|(h, _)| *h == hit).map_or(rc(x, y, 0, 0), |(_, r)| *r);
        ribbon_click(hwnd, st, hit, at, right);
        return;
    }
    if y < ribbon_height(hwnd) || in_panel(hwnd, es(st), x, y) {
        return;
    }
    let g = geom(hwnd, st);
    let p = g.to_img(x, y);
    if !es(st).text_box.is_null() {
        commit_text(hwnd, st, true);
        if es(st).tool == Tool::Text {
            return;
        }
    }
    let tool = es(st).tool;
    // A hidden layer takes no paint: the result could not be seen.
    let paints = matches!(tool, Tool::Pencil | Tool::Brush | Tool::Eraser | Tool::Fill | Tool::Text | Tool::Shape);
    if paints && !es(st).editor.active_visible() {
        return;
    }
    match tool {
        Tool::Hand => {
            if dbl {
                if st.fit {
                    super::set_zoom(hwnd, st, 1.0, false);
                } else {
                    super::set_zoom(hwnd, st, 1.0, true);
                }
                return;
            }
            if !right {
                es(st).drag = Drag::Pan(x, y);
            }
        }
        Tool::Magnifier => {
            let next = (g.z * if right { 0.5 } else { 2.0 }).clamp(super::MIN_ZOOM, super::MAX_ZOOM);
            zoom_at(hwnd, st, next, x, y);
            return;
        }
        Tool::Picker => {
            if let Some(c) = es(st).editor.pick(p.0, p.1) {
                let c = if c >> 24 == 0 { es(st).editor.color2 } else { c | 0xFF00_0000 };
                let e = es(st);
                if right {
                    e.editor.color2 = c;
                } else {
                    e.editor.color1 = c;
                }
                let back = e.prev_tool;
                set_tool(hwnd, st, back);
            }
            return;
        }
        Tool::Fill => {
            let e = es(st);
            let c = if right { e.editor.color2 } else { e.editor.color1 };
            let d = e.editor.flood_fill(p.0, p.1, c, 0);
            if !d.is_empty() {
                changed(hwnd, st, Some(d));
            }
            return;
        }
        Tool::Text => {
            if es(st).editor.canvas.bounds().contains(p.0, p.1) {
                open_text_box(hwnd, st, p);
            }
            return;
        }
        Tool::Select => {
            let e = es(st);
            match e.editor.selection().map(|s| s.rect) {
                Some(r) if r.contains(p.0, p.1) => e.drag = Drag::Move(p.0 - r.x, p.1 - r.y),
                _ => {
                    let d = e.editor.commit_selection();
                    e.drag = Drag::Band(p, p);
                    changed(hwnd, st, Some(d));
                }
            }
        }
        Tool::Pencil | Tool::Brush | Tool::Eraser => {
            let e = es(st);
            let pen = e.pen(right);
            e.editor.begin();
            let d = e.editor.stroke(&pen, p, p);
            e.drag = Drag::Stroke(p, pen);
            changed(hwnd, st, Some(d));
        }
        Tool::Shape => {
            let e = es(st);
            match e.shape {
                Shape::Curve => match e.curve {
                    None => {
                        e.editor.begin();
                        e.curve = Some(CurveOp { p0: p, p3: p, c1: p, c2: p, stage: 0, right });
                        e.drag = Drag::Curve;
                    }
                    Some(ref mut cv) => {
                        if cv.stage == 1 {
                            cv.c1 = p;
                            cv.c2 = p;
                        } else {
                            cv.c2 = p;
                        }
                        e.drag = Drag::Curve;
                        let d = preview_curve(st);
                        changed(hwnd, st, Some(d));
                    }
                },
                Shape::Polygon => {
                    let first = e.poly.as_ref().and_then(|q| q.pts.first().copied());
                    match first {
                        None => {
                            e.editor.begin();
                            e.poly = Some(PolyOp { pts: vec![p, p], right });
                            e.drag = Drag::Poly;
                        }
                        Some(f) => {
                            let (fx, fy) = g.to_client(f.0, f.1);
                            let near = (fx - x).abs() <= 6 && (fy - y).abs() <= 6;
                            if dbl || near {
                                finish_pending(hwnd, st);
                                return;
                            }
                            if let Some(q) = e.poly.as_mut() {
                                q.pts.push(p);
                            }
                            e.drag = Drag::Poly;
                            let d = preview_poly(st);
                            changed(hwnd, st, Some(d));
                        }
                    }
                }
                _ => {
                    e.editor.begin();
                    e.drag = Drag::Shape(p, right);
                }
            }
        }
    }
    SetCapture(hwnd);
}

unsafe fn mouse_move(hwnd: HWND, st: &mut State, x: i32, y: i32) {
    let g = geom(hwnd, st);
    let p = g.to_img(x, y);
    let drag = es(st).drag;
    match drag {
        Drag::None => {
            let hit = hit_test(hwnd, es(st), x, y);
            if hit != es(st).hover {
                let panel = matches!(hit, Some(Hit::Panel(_))) || matches!(es(st).hover, Some(Hit::Panel(_)));
                es(st).hover = hit;
                if panel {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                } else {
                    invalidate_ribbon(hwnd);
                }
                notify(hwnd, st);
            }
            if !es(st).tracking {
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut tme);
                es(st).tracking = true;
            }
        }
        Drag::Pan(px, py) => {
            st.pan_x += (x - px) as f64;
            st.pan_y += (y - py) as f64;
            es(st).drag = Drag::Pan(x, y);
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
        Drag::Band(a, _) => {
            let b = if shift() { constrain(a, p, false) } else { p };
            es(st).drag = Drag::Band(a, b);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            notify(hwnd, st);
        }
        Drag::Move(ox, oy) => {
            let e = es(st);
            let before = e.editor.selection().map_or(Rect::default(), |s| s.rect.union(&s.origin.unwrap_or_default()));
            e.editor.move_selection_to(p.0 - ox, p.1 - oy);
            if !e.editor.is_simple() {
                let after = e.editor.selection().map_or(Rect::default(), |s| s.rect);
                sync(st, Some(before.union(&after)));
            }
            InvalidateRect(hwnd, std::ptr::null(), 0);
            notify(hwnd, st);
        }
        Drag::Stroke(last, pen) => {
            let e = es(st);
            let d = e.editor.stroke(&pen, last, p);
            e.drag = Drag::Stroke(p, pen);
            sync(st, Some(d));
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
        Drag::Shape(a, right) => {
            let e = es(st);
            let b = if shift() { constrain(a, p, e.shape == Shape::Line) } else { p };
            let style = e.style(right);
            let old = e.editor.preview_reset();
            let d = e.editor.draw_shape(e.shape, a, b, &style);
            sync(st, Some(old.union(&d)));
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
        Drag::Curve => {
            if let Some(cv) = es(st).curve.as_mut() {
                match cv.stage {
                    0 => {
                        cv.p3 = if shift() { constrain(cv.p0, p, true) } else { p };
                        cv.c1 = cv.p0;
                        cv.c2 = cv.p3;
                    }
                    1 => {
                        cv.c1 = p;
                        cv.c2 = p;
                    }
                    _ => cv.c2 = p,
                }
            }
            let d = preview_curve(st);
            sync(st, Some(d));
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
        Drag::Poly => {
            if let Some(q) = es(st).poly.as_mut() {
                let n = q.pts.len();
                let anchor = q.pts[n.saturating_sub(2)];
                q.pts[n - 1] = if shift() { constrain(anchor, p, true) } else { p };
            }
            let d = preview_poly(st);
            sync(st, Some(d));
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

unsafe fn button_up(hwnd: HWND, st: &mut State) {
    let drag = es(st).drag;
    es(st).drag = Drag::None;
    if GetCapture() == hwnd {
        ReleaseCapture();
    }
    match drag {
        Drag::Band(a, b) => {
            let e = es(st);
            if a != b {
                e.editor.select(Rect::from_corners(a.0, a.1, b.0, b.1));
            }
            changed(hwnd, st, None);
        }
        Drag::Move(..) => changed(hwnd, st, None),
        Drag::Stroke(..) | Drag::Shape(..) => {
            let d = es(st).editor.end();
            changed(hwnd, st, Some(d));
        }
        Drag::Curve => {
            let e = es(st);
            if let Some(cv) = e.curve.as_mut() {
                cv.stage += 1;
                if cv.stage >= 3 {
                    e.curve = None;
                    let d = e.editor.end();
                    changed(hwnd, st, Some(d));
                    return;
                }
            }
            notify(hwnd, st);
        }
        Drag::Poly => notify(hwnd, st),
        _ => {}
    }
}

unsafe fn set_cursor(hwnd: HWND, st: &mut State) -> bool {
    let mut pt: POINT = std::mem::zeroed();
    GetCursorPos(&mut pt);
    ScreenToClient(hwnd, &mut pt);
    if pt.y < ribbon_height(hwnd) || in_panel(hwnd, es(st), pt.x, pt.y) {
        SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_ARROW));
        return true;
    }
    let g = geom(hwnd, st);
    let p = g.to_img(pt.x, pt.y);
    let e = es(st);
    let id = match e.tool {
        Tool::Hand => {
            if matches!(e.drag, Drag::Pan(..)) {
                IDC_SIZEALL
            } else {
                IDC_HAND
            }
        }
        Tool::Select if e.editor.selection().is_some_and(|s| s.rect.contains(p.0, p.1)) => IDC_SIZEALL,
        Tool::Text => IDC_IBEAM,
        _ => IDC_CROSS,
    };
    SetCursor(LoadCursorW(std::ptr::null_mut(), id));
    true
}

unsafe fn key_down(hwnd: HWND, st: &mut State, vk: u16) -> bool {
    let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
    match vk {
        VK_ESCAPE => {
            let e = es(st);
            if e.curve.is_some() || e.poly.is_some() || e.editor.in_op() {
                finish_pending(hwnd, st);
            } else if matches!(e.drag, Drag::Band(..)) {
                e.drag = Drag::None;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            } else if e.editor.selection().is_some() {
                let d = e.editor.commit_selection();
                changed(hwnd, st, Some(d));
            } else if e.tool != Tool::Hand {
                set_tool(hwnd, st, Tool::Hand);
                invalidate_ribbon(hwnd);
            }
            true
        }
        VK_DELETE | VK_BACK => {
            command(hwnd, st, EditCmd::Delete);
            true
        }
        0x43 if ctrl => command(hwnd, st, EditCmd::Copy) || true,
        0x58 if ctrl => command(hwnd, st, EditCmd::Cut) || true,
        0x56 if ctrl => command(hwnd, st, EditCmd::Paste) || true,
        VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
            let e = es(st);
            let Some(r) = e.editor.selection().map(|s| s.rect) else { return false };
            let (dx, dy) = match vk {
                VK_LEFT => (-1, 0),
                VK_RIGHT => (1, 0),
                VK_UP => (0, -1),
                _ => (0, 1),
            };
            e.editor.move_selection_to(r.x + dx, r.y + dy);
            if !e.editor.is_simple() {
                sync(st, Some(r.inflate(1)));
            }
            InvalidateRect(hwnd, std::ptr::null(), 0);
            notify(hwnd, st);
            true
        }
        _ => false,
    }
}

/// The editor's share of the view's messages. None = not handled.
pub unsafe fn handle(hwnd: HWND, st: &mut State, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let x = (lp as u32 & 0xFFFF) as i16 as i32;
    let y = ((lp as u32 >> 16) & 0xFFFF) as i16 as i32;
    match msg {
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            button_down(hwnd, st, x, y, msg == WM_RBUTTONDOWN, false);
            es(st).keep_ribbon();
            Some(0)
        }
        WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK => {
            button_down(hwnd, st, x, y, msg == WM_RBUTTONDBLCLK, true);
            es(st).keep_ribbon();
            Some(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            // Over the ribbon the wheel scrolls it; elsewhere the view zooms.
            let mut pt = POINT { x, y };
            ScreenToClient(hwnd, &mut pt);
            let delta = ((wp >> 16) as u16) as i16 as i32;
            let step = muldiv(60, GetDpiForWindow(hwnd).max(96) as i32, 96);
            if in_panel(hwnd, es(st), pt.x, pt.y) {
                // Over the Layers panel the wheel scrolls its list.
                scroll_panel(hwnd, st, -delta * step / 120);
                return Some(0);
            }
            if pt.y >= ribbon_height(hwnd) {
                return None;
            }
            let dir = if msg == WM_MOUSEHWHEEL { delta } else { -delta };
            scroll_ribbon(hwnd, st, dir * step / 120);
            Some(0)
        }
        WM_MBUTTONDOWN => {
            if matches!(es(st).drag, Drag::None) {
                es(st).drag = Drag::Pan(x, y);
                SetCapture(hwnd);
            }
            Some(0)
        }
        WM_MOUSEMOVE => {
            mouse_move(hwnd, st, x, y);
            Some(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            // Another button is still down (MK_LBUTTON, MK_RBUTTON, MK_MBUTTON): the drag goes on.
            if wp & 0x13 == 0 {
                button_up(hwnd, st);
            }
            Some(0)
        }
        WM_CAPTURECHANGED => {
            if lp as HWND != hwnd && !matches!(es(st).drag, Drag::None) {
                button_up(hwnd, st);
            }
            Some(0)
        }
        WM_MOUSELEAVE => {
            let e = es(st);
            e.tracking = false;
            if e.hover.take().is_some() {
                InvalidateRect(hwnd, std::ptr::null(), 0);
                notify(hwnd, st);
            }
            Some(0)
        }
        WM_SETCURSOR if (lp as u32 & 0xFFFF) == HTCLIENT => set_cursor(hwnd, st).then_some(1),
        WM_KEYDOWN => {
            let done = key_down(hwnd, st, wp as u16);
            es(st).keep_ribbon();
            done.then_some(0)
        }
        WM_COMMAND => {
            if lp != 0 && lp as HWND == es(st).text_box && (wp >> 16) as u32 == EN_CHANGE {
                fit_text_box(hwnd, st);
                notify(hwnd, st);
                return Some(0);
            }
            None
        }
        WM_CTLCOLOREDIT => {
            let e = es(st);
            if lp as HWND != e.text_box {
                return None;
            }
            let dc = wp as HDC;
            let bg = ie::colorref(e.editor.color2);
            SetTextColor(dc, ie::colorref(e.editor.color1));
            SetBkColor(dc, bg);
            if e.text_brush.is_null() {
                e.text_brush = CreateSolidBrush(bg);
            } else {
                let mut lb: LOGBRUSH = std::mem::zeroed();
                GetObjectW(e.text_brush, std::mem::size_of::<LOGBRUSH>() as i32, &mut lb as *mut LOGBRUSH as *mut _);
                if lb.lbColor != bg {
                    DeleteObject(e.text_brush);
                    e.text_brush = CreateSolidBrush(bg);
                }
            }
            Some(e.text_brush as LRESULT)
        }
        WM_TEXT_DONE => {
            commit_text(hwnd, st, wp == 1);
            Some(0)
        }
        WM_IMAGE_CMD => Some(test_cmd(hwnd, st, wp, lp)),
        _ => None,
    }
}

/// The automation commands behind WM_IMAGE_CMD (used by tests/ui/image_edit.ps1).
unsafe fn test_cmd(hwnd: HWND, st: &mut State, cmd: usize, arg: isize) -> LRESULT {
    let lo = |a: isize, shift: u32| ((a >> shift) & 0xFFFF) as i32;
    match cmd {
        1 => {
            set_tool(hwnd, st, Tool::ALL.get(arg as usize).copied().unwrap_or(Tool::Hand));
            es(st).tool as LRESULT
        }
        2 => {
            es(st).editor.rotate([Rotation::Right90, Rotation::Left90, Rotation::Half][(arg as usize).min(2)]);
            changed(hwnd, st, None);
            1
        }
        3 => {
            es(st).editor.flip(arg == 0);
            changed(hwnd, st, None);
            1
        }
        4 => {
            let ok = es(st).editor.crop_to_selection();
            changed(hwnd, st, None);
            ok as LRESULT
        }
        5 => {
            let ok = es(st).editor.resize(lo(arg, 0), lo(arg, 16)).is_ok();
            changed(hwnd, st, None);
            ok as LRESULT
        }
        6 => {
            es(st).editor.select(Rect::new(lo(arg, 0), lo(arg, 16), lo(arg, 32), lo(arg, 48)));
            changed(hwnd, st, None);
            es(st).editor.selection().is_some() as LRESULT
        }
        7 => {
            es(st).editor.color1 = arg as u32;
            1
        }
        8 => {
            es(st).shape = Shape::ALL[(arg as usize).min(Shape::ALL.len() - 1)];
            1
        }
        9 => {
            es(st).brush = BrushKind::ALL[(arg as usize).min(3)];
            1
        }
        10 => {
            es(st).size_idx = (arg as usize).min(ie::SIZES.len() - 1);
            1
        }
        11 => command(hwnd, st, EditCmd::Delete) as LRESULT,
        12 => command(hwnd, st, EditCmd::Undo) as LRESULT,
        13 => command(hwnd, st, EditCmd::Redo) as LRESULT,
        14 => es(st).editor.pick(lo(arg, 0), lo(arg, 16)).map_or(-1, |c| c as LRESULT),
        15 => (es(st).editor.width() as LRESULT) | ((es(st).editor.height() as LRESULT) << 16),
        16 => es(st).editor.is_modified() as LRESULT,
        17 => {
            let g = geom(hwnd, st);
            let (cx, cy) = g.to_client(lo(arg, 0), lo(arg, 16));
            let (cx, cy) = (cx + (g.z / 2.0) as i32, cy + (g.z / 2.0) as i32);
            (cx as LRESULT & 0xFFFF) | ((cy as LRESULT & 0xFFFF) << 16)
        }
        18 => {
            let e = es(st);
            e.outline = arg & 1 != 0;
            e.fill = arg & 2 != 0;
            1
        }
        19 => {
            es(st).editor.color2 = arg as u32;
            1
        }
        20 => {
            let e = es(st);
            e.editor.move_selection_to(lo(arg, 0), lo(arg, 16));
            changed(hwnd, st, None);
            1
        }
        21 => Tool::ALL.iter().position(|t| *t == es(st).tool).map_or(-1, |i| i as LRESULT),
        // Layers: 22 panel (0 close, 1 open, 2 toggle), 23 add, 24 delete, 25 duplicate,
        // 26 visible (index, on), 27 move (1 up), 28 merge down, 29 opacity (index, 0..255),
        // 30 state, 31 make active, 32 the client point of a ribbon or panel button.
        22 => {
            let open = match arg {
                0 => false,
                1 => true,
                _ => !es(st).layers_open,
            };
            toggle_layers(hwnd, st, open);
            es(st).layers_open as LRESULT
        }
        23..=29 | 31 => {
            finish_pending(hwnd, st);
            let t = i18n::tr();
            let e = es(st);
            let a = e.editor.active_layer();
            let done = match cmd {
                23 => {
                    e.layer_seq += 1;
                    let name = t.img_layer_name.replace("{n}", &e.layer_seq.to_string());
                    e.editor.add_layer(name)
                }
                24 => e.editor.delete_layer(),
                25 => {
                    let name = t.img_layer_copy_name.replace("{name}", &e.editor.layers()[a].name);
                    e.editor.duplicate_layer(name)
                }
                26 => e.editor.set_layer_visible(lo(arg, 0) as usize, lo(arg, 16) != 0),
                27 => e.editor.move_layer(arg != 0),
                28 => e.editor.merge_down(),
                29 => e.editor.set_layer_opacity(lo(arg, 0) as usize, lo(arg, 16).clamp(0, 255) as u8),
                _ => e.editor.set_active_layer(arg as usize),
            };
            changed(hwnd, st, None);
            done as LRESULT
        }
        // 33 the canvas color (premultiplied BGRA) of a pixel of the active layer.
        33 => {
            let c = &es(st).editor.canvas;
            let (x, y) = (lo(arg, 0), lo(arg, 16));
            if x < c.w && y < c.h { u32::from_le_bytes(c.get(x, y)) as LRESULT } else { -1 }
        }
        // 34 the zoom: percent | fit << 16.
        34 => {
            let g = geom(hwnd, st);
            ((g.z * 100.0).round() as LRESULT) | ((st.fit as LRESULT) << 16)
        }
        30 => {
            // Count | active << 8 | visible flags (first 16 layers) << 16.
            let e = &es(st).editor;
            let vis = e.layers().iter().take(16).enumerate().fold(0, |m, (i, l)| m | ((l.visible as LRESULT) << i));
            e.layer_count() as LRESULT | ((e.active_layer() as LRESULT) << 8) | (vis << 16)
        }
        32 => {
            let (cw, _) = client_size(hwnd);
            let dpi = GetDpiForWindow(hwnd).max(96);
            let i = (arg >> 8) as usize;
            let r = if arg & 0xFF == 0 {
                layout(es(st), cw, dpi).items.iter().find(|(h, _)| *h == Hit::Layers).map(|(_, r)| *r)
            } else {
                let want = match arg & 0xFF {
                    1 => PHit::Add,
                    2 => PHit::Close,
                    3 => PHit::Eye(i),
                    4 => PHit::Card(i),
                    5 => PHit::Up,
                    6 => PHit::Down,
                    7 => PHit::Duplicate,
                    8 => PHit::Merge,
                    9 => PHit::Delete,
                    _ => PHit::Opacity,
                };
                panel_rect(hwnd, es(st), want)
            };
            r.map_or(-1, |r| {
                let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                (x as LRESULT & 0xFFFF) | ((y as LRESULT & 0xFFFF) << 16)
            })
        }
        _ => 0,
    }
}

// ------------------------------------------------------------------ Layers panel

/// The panel's width, the header's height, and a card's height (+ its action row when active), at 96 DPI.
const PANEL_W: i32 = 256;
const HEADER_H: i32 = 44;
const CARD_H: i32 = 60;
const ACTIONS_H: i32 = 36;
/// The opacity steps of the Opacity menu.
const OPACITY_STEPS: [u8; 4] = [255, 191, 128, 64];

unsafe fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut cr: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut cr);
    (cr.right, cr.bottom)
}

fn panel_w(client_w: i32, dpi: u32) -> i32 {
    muldiv(PANEL_W, dpi as i32, 96).min(client_w / 2).max(0)
}

/// The width that the open Layers panel takes from the image area (0 when closed).
pub fn panel_width(st: &State, client_w: i32, dpi: u32) -> i32 {
    match st.ed.as_deref() {
        Some(e) if e.layers_open => panel_w(client_w, dpi),
        _ => 0,
    }
}

struct Panel {
    area: RECT,
    /// The scrolling list of cards, under the header.
    list: RECT,
    /// Buttons first, cards last: the first hit wins.
    items: Vec<(PHit, RECT)>,
    /// Top to bottom on screen: the top layer first, as in Windows 11 Paint.
    cards: Vec<(usize, RECT)>,
    scroll_max: i32,
}

fn panel_layout(es: &EditState, cw: i32, ch: i32, dpi: u32) -> Panel {
    let s = |v: i32| muldiv(v, dpi as i32, 96);
    let top = s(RIBBON_H);
    let area = RECT { left: cw - panel_w(cw, dpi), top, right: cw, bottom: ch.max(top) };
    let mut items = vec![
        (PHit::Add, rc(area.right - s(76), top + s(8), s(32), s(28))),
        (PHit::Close, rc(area.right - s(40), top + s(8), s(32), s(28))),
    ];
    let list = RECT { left: area.left, top: (top + s(HEADER_H)).min(area.bottom), right: area.right, bottom: area.bottom };
    let n = es.editor.layer_count();
    let active = es.editor.active_layer();
    let content = n as i32 * (s(CARD_H) + s(4)) + s(ACTIONS_H) + s(8);
    let scroll_max = (content - (list.bottom - list.top)).max(0);
    let mut y = list.top + s(4) - es.panel_scroll.clamp(0, scroll_max);
    let (l, r) = (area.left + s(8), area.right - s(8));
    let mut cards = Vec::with_capacity(n);
    for i in (0..n).rev() {
        let h = s(CARD_H) + if i == active { s(ACTIONS_H) } else { 0 };
        cards.push((i, RECT { left: l, top: y, right: r, bottom: y + h }));
        items.push((PHit::Eye(i), rc(r - s(40), y + s(14), s(32), s(32))));
        if i == active {
            // Five icon buttons and the opacity button; a narrow panel packs them closer.
            let ay = y + s(CARD_H) - s(2);
            let step = ((r - l - s(16) - s(44)) / 5).clamp(s(20), s(34));
            for (k, a) in [PHit::Up, PHit::Down, PHit::Duplicate, PHit::Merge, PHit::Delete].into_iter().enumerate() {
                items.push((a, rc(l + s(8) + k as i32 * step, ay, step - s(2), s(30))));
            }
            let ox = l + s(8) + 5 * step;
            items.push((PHit::Opacity, rc(ox, ay, (r - s(8) - ox).max(s(20)), s(30))));
        }
        y += h + s(4);
    }
    items.extend(cards.iter().map(|&(i, c)| (PHit::Card(i), c)));
    Panel { area, list, items, cards, scroll_max }
}

fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn panel_hit_at(p: &Panel, x: i32, y: i32) -> Option<PHit> {
    if !inside(&p.area, x, y) {
        return None;
    }
    let in_list = inside(&p.list, x, y);
    p.items.iter().filter(|(h, _)| in_list || matches!(h, PHit::Add | PHit::Close)).find(|(_, r)| inside(r, x, y)).map(|(h, _)| *h)
}

/// The point (x, y) is over the open Layers panel.
unsafe fn in_panel(hwnd: HWND, es: &EditState, x: i32, y: i32) -> bool {
    if !es.layers_open || y < ribbon_height(hwnd) {
        return false;
    }
    let (cw, _) = client_size(hwnd);
    x >= cw - panel_w(cw, GetDpiForWindow(hwnd).max(96))
}

unsafe fn panel_rect(hwnd: HWND, es: &EditState, h: PHit) -> Option<RECT> {
    if !es.layers_open {
        return None;
    }
    let (cw, ch) = client_size(hwnd);
    panel_layout(es, cw, ch, GetDpiForWindow(hwnd).max(96)).items.iter().find(|(k, _)| *k == h).map(|(_, r)| *r)
}

/// Can the panel button act now?
fn phit_enabled(e: &Editor, h: PHit) -> bool {
    let (n, a) = (e.layer_count(), e.active_layer());
    match h {
        PHit::Add | PHit::Duplicate => e.can_add_layer(),
        PHit::Up => a + 1 < n,
        PHit::Down | PHit::Merge => a > 0,
        PHit::Delete => n > 1,
        PHit::Close | PHit::Card(_) | PHit::Eye(_) | PHit::Opacity => true,
    }
}

fn opacity_pct(o: u8) -> u32 {
    (o as u32 * 100 + 127) / 255
}

/// The ribbon's Resize and the Resize button of File > Properties.
pub unsafe fn resize_with_dialog(hwnd: HWND, st: &mut State) {
    finish_pending(hwnd, st);
    let t = i18n::tr();
    let (w, h) = (es(st).editor.width(), es(st).editor.height());
    if let Some((nw, nh)) = resize_dialog(hwnd, w, h) {
        match es(st).editor.resize(nw, nh) {
            Ok(()) => changed(hwnd, st, None),
            Err(e) => {
                dialogs::message_box(GetParent(hwnd), crate::app::APP_NAME, &format!("{}{e}", t.img_resize_err), &[(t.dlg_ok, IDOK)]);
            }
        }
    }
}

/// Edit > Paste as new layer: a new layer on top with the clipboard image as a
/// floating selection at its top-left corner.
pub unsafe fn paste_as_layer(hwnd: HWND, st: &mut State) -> bool {
    let Some(img) = ie::paste_from_clipboard(GetParent(hwnd)) else { return false };
    finish_pending(hwnd, st);
    let e = es(st);
    e.layer_seq += 1;
    let name = i18n::tr().img_layer_name.replace("{n}", &e.layer_seq.to_string());
    if !e.editor.add_layer(name) {
        changed(hwnd, st, None);
        return false;
    }
    if es(st).tool != Tool::Select {
        set_tool(hwnd, st, Tool::Select);
    }
    let ok = es(st).editor.paste(img, 0, 0);
    changed(hwnd, st, None);
    ok
}

/// Can Paste as new layer run: an image on the clipboard and room for a layer.
pub fn can_paste_as_layer(st: &mut State) -> bool {
    let e = es(st);
    e.text_box.is_null() && e.editor.can_add_layer() && ie::clipboard_has_image()
}

/// Edit > Clear canvas: erase the whole active layer (one undo step). The bottom
/// layer of a JPEG or BMP erases to Color 2, every other layer to transparent.
pub unsafe fn clear_canvas(hwnd: HWND, st: &mut State) -> bool {
    finish_pending(hwnd, st);
    let e = es(st);
    e.editor.select_all();
    let done = !e.editor.delete_selection().is_empty();
    changed(hwnd, st, None);
    done
}

pub fn layers_open(st: &mut State) -> bool {
    es(st).layers_open
}

pub unsafe fn set_layers_open(hwnd: HWND, st: &mut State, open: bool) {
    toggle_layers(hwnd, st, open);
}

unsafe fn toggle_layers(hwnd: HWND, st: &mut State, open: bool) {
    finish_pending(hwnd, st);
    let e = es(st);
    e.layers_open = open;
    if let Some(a) = crate::app::try_app() {
        a.settings.layers_panel = open;
    }
    e.hover = None;
    InvalidateRect(hwnd, std::ptr::null(), 0);
    notify(hwnd, st);
}

unsafe fn scroll_panel(hwnd: HWND, st: &mut State, delta: i32) {
    let (cw, ch) = client_size(hwnd);
    let max = panel_layout(es(st), cw, ch, GetDpiForWindow(hwnd).max(96)).scroll_max;
    let e = es(st);
    let next = (e.panel_scroll.clamp(0, max) + delta).clamp(0, max);
    if next != e.panel_scroll {
        e.panel_scroll = next;
        e.hover = None;
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

unsafe fn panel_click(hwnd: HWND, st: &mut State, h: PHit, at: RECT) {
    if !phit_enabled(&es(st).editor, h) {
        return;
    }
    if h == PHit::Close {
        toggle_layers(hwnd, st, false);
        return;
    }
    finish_pending(hwnd, st);
    let t = i18n::tr();
    let e = es(st);
    let a = e.editor.active_layer();
    let done = match h {
        PHit::Add => {
            e.layer_seq += 1;
            let name = t.img_layer_name.replace("{n}", &e.layer_seq.to_string());
            e.editor.add_layer(name)
        }
        PHit::Card(i) => e.editor.set_active_layer(i),
        PHit::Eye(i) => {
            let v = !e.editor.layers().get(i).is_some_and(|l| l.visible);
            e.editor.set_layer_visible(i, v)
        }
        PHit::Up => e.editor.move_layer(true),
        PHit::Down => e.editor.move_layer(false),
        PHit::Duplicate => {
            let name = t.img_layer_copy_name.replace("{name}", &e.editor.layers()[a].name);
            e.editor.duplicate_layer(name)
        }
        PHit::Merge => e.editor.merge_down(),
        PHit::Delete => e.editor.delete_layer(),
        PHit::Opacity => {
            let cur = e.editor.layers()[a].opacity;
            let items: Vec<_> = OPACITY_STEPS.iter().enumerate().map(|(k, v)| (k as u32 + 1, format!("{}%", opacity_pct(*v)), *v == cur, true)).collect();
            let pick = popup(hwnd, at, &items) as usize;
            (1..=OPACITY_STEPS.len()).contains(&pick) && es(st).editor.set_layer_opacity(a, OPACITY_STEPS[pick - 1])
        }
        PHit::Close => false,
    };
    if done {
        changed(hwnd, st, None);
    }
}

unsafe fn text_left(dc: HDC, r: RECT, s: &str, font: HFONT, color: u32) {
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    let w = wide(s);
    let mut r = r;
    DrawTextW(dc, w.as_ptr(), -1, &mut r, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
    SelectObject(dc, old);
}

unsafe fn panel_button(dc: HDC, es: &EditState, h: PHit, r: RECT, dpi: u32, font: HFONT) {
    let s = |v: i32| muldiv(v, dpi as i32, 96);
    let col = ribbon::colors();
    let on = phit_enabled(&es.editor, h);
    let hover = on && es.hover == Some(Hit::Panel(h));
    ribbon::button_bg(dc, r, BtnState { hover, pressed: false, selected: false }, s(4));
    let fg = if on { col.text } else { theme::mix(col.bg, col.label, 0.55) };
    let id = match h {
        PHit::Add => IC_PLUS,
        PHit::Close => IC_CLOSE,
        PHit::Eye(i) => {
            if es.editor.layers().get(i).is_some_and(|l| l.visible) {
                IC_EYE
            } else {
                IC_EYE_OFF
            }
        }
        PHit::Up => IC_UP,
        PHit::Down => IC_DOWN,
        PHit::Duplicate => IC_DUPLICATE,
        PHit::Merge => IC_MERGE,
        PHit::Delete => IC_DELETE,
        PHit::Opacity => {
            let o = es.editor.layers()[es.editor.active_layer()].opacity;
            ribbon::label(dc, r, &format!("{}%", opacity_pct(o)), font, fg);
            return;
        }
        PHit::Card(_) => return,
    };
    draw_icon(dc, r, id, s(if matches!(h, PHit::Up | PHit::Down) { 18 } else { 16 }), fg);
}

/// Paints the open Layers panel at the right of the image, under the ribbon.
pub unsafe fn paint_layers(dc: HDC, st: &mut State, cw: i32, ch: i32, dpi: u32) {
    let checker = st.checker_brush;
    let es = es(st);
    if !es.layers_open {
        return;
    }
    let s = |v: i32| muldiv(v, dpi as i32, 96);
    let t = i18n::tr();
    let col = ribbon::colors();
    let line = theme::palette().line;
    let p = panel_layout(es, cw, ch, dpi);
    theme::fill(dc, &p.area, col.bg);
    theme::fill(dc, &RECT { right: p.area.left + 1, ..p.area }, line);
    let title = theme::font(theme::ui_face(), 15, dpi);
    let font = theme::font(theme::ui_face(), 13, dpi);
    let small = theme::font(theme::ui_face(), 11, dpi);
    text_left(dc, rc(p.area.left + s(14), p.area.top, s(150), s(HEADER_H)), &t.img_group_layers.replace('&', ""), title, col.text);
    for &(h, r) in &p.items {
        if matches!(h, PHit::Add | PHit::Close) {
            panel_button(dc, es, h, r, dpi, font);
        }
    }
    theme::fill(dc, &RECT { left: p.area.left + 1, top: p.list.top - 1, right: p.area.right, bottom: p.list.top }, line);
    let saved = SaveDC(dc);
    IntersectClipRect(dc, p.list.left, p.list.top, p.list.right, p.list.bottom);
    let frame = CreateSolidBrush(col.sep);
    let e = &es.editor;
    let thumb = s(44);
    for &(i, r) in &p.cards {
        if r.bottom < p.list.top || r.top > p.list.bottom {
            continue;
        }
        let active = i == e.active_layer();
        if active {
            theme::round_rect(dc, r, s(6), false, col.selected, col.bg);
            theme::round_rect(dc, rc(r.left, r.top + s(18), s(3), s(24)), s(1), false, col.accent, col.selected);
        } else if es.hover == Some(Hit::Panel(PHit::Card(i))) {
            theme::round_rect(dc, r, s(6), false, col.hover, col.bg);
        }
        let layer = &e.layers()[i];
        let tb = rc(r.left + s(10), r.top + s(8), thumb, thumb);
        if checker.is_null() {
            theme::fill(dc, &tb, col.bg);
        } else {
            SetBrushOrgEx(dc, tb.left, tb.top, std::ptr::null_mut());
            FillRect(dc, &tb, checker);
        }
        let th = e.thumbnail(i, thumb);
        if th.w > 0 {
            let bmp = ribbon::dib_of(&th);
            ribbon::blend(dc, bmp, tb.left + (thumb - th.w) / 2, tb.top + (thumb - th.h) / 2, th.w, th.h);
            DeleteObject(bmp);
        }
        FrameRect(dc, &tb.inflate_rect(1), frame);
        let tx = tb.right + s(10);
        let fg = if layer.visible { col.text } else { col.label };
        text_left(dc, RECT { left: tx, top: r.top + s(9), right: r.right - s(44), bottom: r.top + s(31) }, &layer.name, font, fg);
        let sub = if layer.visible { format!("{}%", opacity_pct(layer.opacity)) } else { t.img_layer_hidden.to_string() };
        text_left(dc, RECT { left: tx, top: r.top + s(31), right: r.right - s(44), bottom: r.top + s(50) }, &sub, small, col.label);
    }
    for &(h, r) in &p.items {
        if !matches!(h, PHit::Add | PHit::Close | PHit::Card(_)) {
            panel_button(dc, es, h, r, dpi, font);
        }
    }
    DeleteObject(frame);
    RestoreDC(dc, saved);
    for f in [title, font, small] {
        DeleteObject(f);
    }
}

trait Inflate {
    fn inflate_rect(&self, d: i32) -> RECT;
}

impl Inflate for RECT {
    fn inflate_rect(&self, d: i32) -> RECT {
        RECT { left: self.left - d, top: self.top - d, right: self.right + d, bottom: self.bottom + d }
    }
}

// ------------------------------------------------------------------ Resize dialog

const IDC_PERCENT: u16 = 101;
const IDC_PIXELS: u16 = 102;
const IDC_HORZ: u16 = 103;
const IDC_VERT: u16 = 104;
const IDC_KEEP: u16 = 105;

struct ResizeDlg {
    w: i32,
    h: i32,
    out: Option<(i32, i32)>,
    busy: bool,
}

unsafe fn dlg_num(dlg: HWND, id: u16) -> Option<i32> {
    dialogs::get_text(GetDlgItem(dlg, id as i32)).trim().parse::<i32>().ok()
}

unsafe fn dlg_set(dlg: HWND, id: u16, v: i32) {
    dialogs::set_text(GetDlgItem(dlg, id as i32), &v.to_string());
}

unsafe fn checked(dlg: HWND, id: u16) -> bool {
    IsDlgButtonChecked(dlg, id as i32) == BST_CHECKED
}

unsafe extern "system" fn resize_proc(dlg: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    let d = GetWindowLongPtrW(dlg, GWLP_USERDATA) as *mut ResizeDlg;
    match msg {
        WM_INITDIALOG => {
            SetWindowLongPtrW(dlg, GWLP_USERDATA, lp);
            CheckRadioButton(dlg, IDC_PERCENT as i32, IDC_PIXELS as i32, IDC_PERCENT as i32);
            CheckDlgButton(dlg, IDC_KEEP as i32, BST_CHECKED);
            dlg_set(dlg, IDC_HORZ, 100);
            dlg_set(dlg, IDC_VERT, 100);
            theme::apply_dialog(dlg);
            dialogs::center_on_owner(dlg);
            let e = GetDlgItem(dlg, IDC_HORZ as i32);
            SetFocus(e);
            SendMessageW(e, EM_SETSEL, 0, -1);
            0
        }
        WM_COMMAND => {
            let Some(d) = d.as_mut() else { return 0 };
            let id = (wp & 0xFFFF) as u16;
            let code = (wp >> 16) as u32;
            if dialogs::forward_label_click(dlg, id, code) {
                return 1;
            }
            let pct = checked(dlg, IDC_PERCENT);
            match id {
                IDC_PERCENT | IDC_PIXELS if code == BN_CLICKED => {
                    // Show the same size in the other unit.
                    let (h0, v0) = (dlg_num(dlg, IDC_HORZ).unwrap_or(0), dlg_num(dlg, IDC_VERT).unwrap_or(0));
                    d.busy = true;
                    if id == IDC_PIXELS {
                        dlg_set(dlg, IDC_HORZ, ((d.w as i64 * h0 as i64 + 50) / 100) as i32);
                        dlg_set(dlg, IDC_VERT, ((d.h as i64 * v0 as i64 + 50) / 100) as i32);
                    } else {
                        dlg_set(dlg, IDC_HORZ, ((h0 as i64 * 100 + d.w as i64 / 2) / d.w.max(1) as i64) as i32);
                        dlg_set(dlg, IDC_VERT, ((v0 as i64 * 100 + d.h as i64 / 2) / d.h.max(1) as i64) as i32);
                    }
                    d.busy = false;
                }
                IDC_HORZ | IDC_VERT if code == EN_CHANGE && !d.busy && checked(dlg, IDC_KEEP) => {
                    if let Some(v) = dlg_num(dlg, id) {
                        let other = if id == IDC_HORZ { IDC_VERT } else { IDC_HORZ };
                        let o = if pct {
                            v
                        } else if id == IDC_HORZ {
                            ((v as i64 * d.h as i64 + d.w as i64 / 2) / d.w.max(1) as i64) as i32
                        } else {
                            ((v as i64 * d.w as i64 + d.h as i64 / 2) / d.h.max(1) as i64) as i32
                        };
                        d.busy = true;
                        dlg_set(dlg, other, o.max(1));
                        d.busy = false;
                    }
                }
                x if x == IDOK as u16 => {
                    let (a, b) = (dlg_num(dlg, IDC_HORZ), dlg_num(dlg, IDC_VERT));
                    let size = match (a, b) {
                        (Some(a), Some(b)) if pct && a > 0 && b > 0 && a <= 1000 && b <= 1000 => {
                            Some((((d.w as i64 * a as i64 + 50) / 100).max(1) as i32, ((d.h as i64 * b as i64 + 50) / 100).max(1) as i32))
                        }
                        (Some(a), Some(b)) if !pct => Some((a, b)),
                        _ => None,
                    };
                    match size.filter(|&(w, h)| ie::size_ok(w, h)) {
                        Some(s) => {
                            d.out = Some(s);
                            EndDialog(dlg, IDOK as isize);
                        }
                        None => {
                            let t = i18n::tr();
                            dialogs::message_box(dlg, t.img_resize_title, t.img_resize_err.trim_end_matches([' ', ':', '：']), &[(t.dlg_ok, IDOK)]);
                        }
                    }
                }
                x if x == IDCANCEL as u16 => {
                    EndDialog(dlg, IDCANCEL as isize);
                }
                _ => {}
            }
            1
        }
        WM_CLOSE => {
            EndDialog(dlg, IDCANCEL as isize);
            1
        }
        _ => theme::dialog_color_msg(msg, wp).unwrap_or(0),
    }
}

/// The Resize dialog in the size of its texts.
fn resize_template() -> dialogs::Template {
    let t = i18n::tr();
    let r = dialogs::Ruler::new();
    let radio = r.check(t.img_resize_percent, 85).max(r.check(t.img_resize_pixels, 85));
    let label = 70.max(r.text(t.img_resize_horizontal)).max(r.text(t.img_resize_vertical));
    let keep = r.check(t.img_resize_keep, 170);
    let button = r.button(t.dlg_ok, 52).max(r.button(t.dlg_cancel, 52));
    let w = 190.max(10 + radio * 2 + 10).max(10 + label + 5 + 95 + 10).max(10 + keep + 10);
    let (field, style) = (10 + label + 5, WS_TABSTOP | WS_BORDER | 0x2000 | 0x80);
    let mut tpl = dialogs::Template::new(&t.img_resize_title.replace('&', ""), 0, w, 112);
    tpl.check(t.img_resize_percent, IDC_PERCENT, true, true, 10, 10, radio);
    tpl.check(t.img_resize_pixels, IDC_PIXELS, true, false, 10 + radio + 5, 10, w - 10 - radio - 5);
    tpl.label(t.img_resize_horizontal, 10, 31, label, 9);
    tpl.item(dialogs::EDIT, "", IDC_HORZ, style, field, 29, w - 10 - field, 12);
    tpl.label(t.img_resize_vertical, 10, 49, label, 9);
    tpl.item(dialogs::EDIT, "", IDC_VERT, style, field, 47, w - 10 - field, 12);
    tpl.check(t.img_resize_keep, IDC_KEEP, false, true, 10, 68, keep);
    tpl.button_sized(t.dlg_ok, IDOK as u16, true, w - 10 - button * 2 - 4, 90, button);
    tpl.button_sized(t.dlg_cancel, IDCANCEL as u16, false, w - 10 - button, 90, button);
    tpl
}

/// The Resize dialog: by percentage or pixels, aspect ratio kept by default.
pub unsafe fn resize_dialog(view: HWND, w: i32, h: i32) -> Option<(i32, i32)> {
    let bytes = resize_template().build();
    let mut d = ResizeDlg { w, h, out: None, busy: false };
    DialogBoxIndirectParamW(dialogs::hinstance(), bytes.as_ptr() as *const DLGTEMPLATE, GetParent(view), Some(resize_proc), &mut d as *mut ResizeDlg as LPARAM);
    d.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_fits_and_hits_are_unique() {
        let canvas = ie::Canvas::new(4, 4, [0; 4]);
        let es = EditState::new(canvas, "a.png");
        assert!(es.editor.transparent_bg);
        assert!(!EditState::new(ie::Canvas::new(1, 1, [0; 4]), "a.jpg").editor.transparent_bg);
        for (width, dpi) in [(952, 96), (1400, 96), (600, 96), (1900, 144)] {
            let l = layout(&es, width, dpi);
            assert_eq!(l.groups.len(), 7);
            let h = muldiv(RIBBON_H, dpi as i32, 96);
            for (hit, r) in &l.items {
                assert!(r.bottom <= h && r.top >= 0, "{hit:?} leaves the ribbon");
                assert!(r.right > r.left, "{hit:?}");
            }
            let arrows = l.items.iter().filter(|(h, _)| matches!(h, Hit::ScrollLeft | Hit::ScrollRight)).count();
            assert_eq!(arrows, if l.scroll_max > 0 { 2 } else { 0 }, "{width}");
            let (_, lr) = l.items.iter().find(|(h, _)| *h == Hit::Layers).expect("Layers is always on the ribbon");
            assert!(lr.right <= width && lr.left >= l.clip.right, "Layers is pinned right of the groups at {width}");
            for (i, (a, ra)) in l.items.iter().enumerate() {
                for (b, rb) in &l.items[i + 1..] {
                    assert_ne!(a, b);
                    if [a, b].iter().any(|h| matches!(h, Hit::ScrollLeft | Hit::ScrollRight | Hit::Layers)) {
                        continue; // Groups scroll under the arrows and the pinned Layers button; the clip hides them.
                    }
                    let overlap = ra.left < rb.right && rb.left < ra.right && ra.top < rb.bottom && rb.top < ra.bottom;
                    assert!(!overlap, "{a:?} overlaps {b:?}");
                }
            }
            let shapes = l.items.iter().filter(|(h, _)| matches!(h, Hit::Shape(_))).count();
            assert!(shapes >= 12, "{shapes} shapes visible at {width}");
        }
        // Wide enough: every shape shows without scrolling.
        let l = layout(&es, 1400, 96);
        assert_eq!(l.items.iter().filter(|(h, _)| matches!(h, Hit::Shape(_))).count(), Shape::ALL.len());
        assert!(l.items.iter().all(|(h, _)| *h != Hit::GalleryUp));
        assert_eq!(l.scroll_max, 0);
        // Narrow (folder pane open): the ribbon scrolls, and the far end reaches Edit colors.
        let mut es = es;
        let l = layout(&es, 700, 96);
        assert!(l.scroll_max > 0);
        assert!(l.items.iter().all(|(h, _)| *h != Hit::EditColors));
        es.ribbon_scroll = l.scroll_max;
        let l = layout(&es, 700, 96);
        let (_, r) = l.items.iter().find(|(h, _)| *h == Hit::EditColors).expect("Edit colors shows at the far end");
        assert!(r.right <= l.clip.right && r.left >= l.clip.left, "{}..{} outside {}..{}", r.left, r.right, l.clip.left, l.clip.right);
    }

    #[test]
    fn no_text_of_the_ribbon_or_the_resize_dialog_is_cut_in_any_language() {
        let es = EditState::new(ie::Canvas::new(4, 4, [0; 4]), "a.png");
        i18n::in_each_language(|lang| {
            for dpi in [96, 120, 144, 192] {
                let l = layout(&es, muldiv(1400, dpi as i32, 96), dpi);
                assert_eq!(l.scroll_max, 0, "{lang:?} at {dpi}: every group shows in a wide window");
                ribbon::assert_labels_fit(&l.groups, dpi);
                ribbon::assert_labels_fit(&[l.pinned], dpi);
            }
            dialogs::assert_layout_fits(&resize_template(), "", &format!("{lang:?} Resize"));
        });
    }

    #[test]
    fn the_ribbon_comes_back_and_a_bad_text_changes_nothing() {
        let mut a = EditState::new(ie::Canvas::new(4, 4, [0; 4]), "a.png");
        (a.tool, a.shape, a.size_idx, a.slot2) = (Tool::Brush, Shape::ALL[5], 0, true);
        a.editor.color1 = c(1, 2, 3);
        a.custom[0] = Some(c(9, 9, 9));
        let mut b = EditState::new(ie::Canvas::new(4, 4, [0; 4]), "b.png");
        b.apply_ribbon(&a.ribbon_state());
        assert_eq!(b.ribbon_state(), a.ribbon_state());
        assert_eq!((b.tool, b.editor.color1, b.custom[0]), (Tool::Brush, c(1, 2, 3), Some(c(9, 9, 9))));
        let before = b.ribbon_state();
        for bad in ["", "1,2", "zz"] {
            b.apply_ribbon(bad);
        }
        assert_eq!(b.ribbon_state(), before);
    }

    #[test]
    fn layers_panel_lists_the_top_layer_first() {
        let mut es = EditState::new(ie::Canvas::new(8, 8, [0; 4]), "a.png");
        assert!(!es.layers_open, "closed by default");
        assert_eq!(es.editor.layers()[0].name, i18n::tr().img_layer_name.replace("{n}", "1"));
        es.editor.add_layer("two".into());
        es.editor.add_layer("three".into());
        es.layers_open = true;
        for dpi in [96, 144] {
            let p = panel_layout(&es, 1200, 700, dpi);
            assert_eq!(p.area.right - p.area.left, muldiv(PANEL_W, dpi as i32, 96));
            let order: Vec<usize> = p.cards.iter().map(|(i, _)| *i).collect();
            assert_eq!(order, [2, 1, 0], "top layer first");
            assert!(p.cards.windows(2).all(|w| w[0].1.bottom <= w[1].1.top), "cards do not overlap");
            // The action row belongs to the active (top) card only.
            let (_, top_card) = p.cards[0];
            for h in [PHit::Up, PHit::Down, PHit::Duplicate, PHit::Merge, PHit::Delete, PHit::Opacity] {
                let (_, r) = p.items.iter().find(|(k, _)| *k == h).unwrap();
                assert!(r.top >= top_card.top && r.bottom <= top_card.bottom && r.right <= top_card.right, "{h:?} in the active card");
                let c = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                assert_eq!(panel_hit_at(&p, c.0, c.1), Some(h));
            }
            let (_, eye) = p.items.iter().find(|(k, _)| *k == PHit::Eye(0)).unwrap();
            assert_eq!(panel_hit_at(&p, (eye.left + eye.right) / 2, (eye.top + eye.bottom) / 2), Some(PHit::Eye(0)));
            let (_, add) = p.items.iter().find(|(k, _)| *k == PHit::Add).unwrap();
            assert_eq!(panel_hit_at(&p, add.left + 2, add.top + 2), Some(PHit::Add));
            assert_eq!(panel_hit_at(&p, p.area.left - 5, p.list.top + 10), None, "left of the panel is the image");
        }
        // Many layers in a short window: the list scrolls.
        for i in 0..12 {
            es.editor.add_layer(format!("x{i}"));
        }
        assert!(panel_layout(&es, 1200, 500, 96).scroll_max > 0);
        // A narrow view: the panel takes half of it, and the action row stays inside the card.
        for cw in [440, 520, 700] {
            let p = panel_layout(&es, cw, 600, 96);
            let (_, card) = p.cards.iter().find(|(i, _)| *i == es.editor.active_layer()).unwrap();
            let (_, op) = p.items.iter().find(|(k, _)| *k == PHit::Opacity).unwrap();
            assert!(op.right <= card.right && op.right - op.left >= 40, "{cw}: opacity {}..{} card ..{}", op.left, op.right, card.right);
        }
        assert!(phit_enabled(&es.editor, PHit::Delete) && !phit_enabled(&es.editor, PHit::Up));
        es.editor.set_active_layer(0);
        assert!(!phit_enabled(&es.editor, PHit::Merge) && !phit_enabled(&es.editor, PHit::Down));
        assert_eq!(opacity_pct(255), 100);
        assert_eq!(OPACITY_STEPS.map(opacity_pct), [100, 75, 50, 25]);
    }

    #[test]
    fn every_icon_draws_something() {
        let mut ids: Vec<u32> = (IC_SELECT..=IC_DELETE).collect();
        ids.extend((0..Shape::ALL.len() as u32).map(|i| IC_SHAPE0 + i));
        for id in ids {
            let c = ribbon::render(&icon_ops(id), 20, 0xFFFF_FFFF);
            let ink = c.px.as_chunks::<4>().0.iter().filter(|p| p[3] > 64).count();
            assert!(ink > 8, "icon {id} is empty ({ink})");
        }
    }

    #[test]
    fn shape_names_cover_every_shape_in_each_language() {
        for s in i18n::ALL.map(|l| i18n::strings_for(l).img_shape_names) {
            assert_eq!(s.split('|').count(), Shape::ALL.len(), "{s}");
            assert!(s.split('|').all(|n| !n.trim().is_empty()));
        }
    }

    #[test]
    fn constrain_snaps_lines_and_squares() {
        assert_eq!(constrain((0, 0), (10, 2), true), (10, 0));
        assert_eq!(constrain((0, 0), (2, 10), true), (0, 10));
        assert_eq!(constrain((0, 0), (9, 7), true), (9, 9));
        assert_eq!(constrain((5, 5), (0, 12), false), (-2, 12));
    }
}
