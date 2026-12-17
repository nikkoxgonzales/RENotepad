//! Native Windows 10/11 Direct2D PDF viewer with Firefox-style basic editing and printing.
//! Uses built-in Windows.Data.Pdf (PdfDocument) + Win32 COM PdfCreateRenderer ->
//! IPdfRendererNative::RenderPageToDeviceContext directly into Direct2D, and lopdf
//! (src/pdf_edit.rs) to save Text, Draw (Ink), and Highlight annotations back into PDFs.

use crate::pdf_edit::{self, PdfAnnotation};
use crate::{dialogs, muldiv, theme, wide};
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
    D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_MAP_OPTIONS_READ,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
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
use windows_sys::Win32::UI::Controls::SetScrollInfo;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN,
    VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Posted to main window when page, zoom, tool, or modified state changes (wparam = pdf_view HWND).
pub const WM_PDF_STATUS: u32 = WM_APP + 13;
/// Posted to main window when user clicks Save on the PDF toolbar.
pub const WM_PDF_SAVE: u32 = WM_APP + 14;
/// Posted to main window when user clicks Print on the PDF toolbar.
pub const WM_PDF_PRINT: u32 = WM_APP + 15;

const WM_PDF_COMMIT_TEXT: u32 = WM_APP + 30;
const WM_PDF_CANCEL_TEXT: u32 = WM_APP + 31;

const CLASS: &str = "RENotepadPdfView";
const TOOLBAR_H: i32 = 34;
const MIN_ZOOM: f64 = 0.25;
const MAX_ZOOM: f64 = 8.0; // >400% crisp vector zoom
const PAGE_GAP: i32 = 16;
const CANVAS_PAD: i32 = 20;
const MAX_FULL_PAGE_DIM: u32 = 2800;
const MAX_CACHE_BYTES: usize = 64 * 1024 * 1024;

const SWATCH_COLORS: [[u8; 3]; 4] = [
    [31, 31, 31],   // Ink Black
    [217, 48, 37],  // Red
    [26, 115, 232], // Blue
    [251, 192, 45], // Highlight Yellow
];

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

#[derive(Clone, Copy, PartialEq, Debug)]
enum PdfTool {
    Pan,
    Text,
    Draw,
    Highlight,
    Erase,
}

impl PdfTool {
    fn label(self) -> &'static str {
        match self {
            PdfTool::Pan => "Hand",
            PdfTool::Text => "Text",
            PdfTool::Draw => "Draw",
            PdfTool::Highlight => "Highlight",
            PdfTool::Erase => "Erase",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum ToolbarHit {
    Tool(PdfTool),
    Image,
    Color(usize),
    Undo,
    Save,
    Print,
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

struct D2dPdfEngine {
    _d3d: ID3D11Device,
    _d2d_factory: ID2D1Factory1,
    _d2d_device: ID2D1Device,
    d2d_ctx: ID2D1DeviceContext,
    renderer: IPdfRendererNative,
}

impl D2dPdfEngine {
    fn new() -> Result<Self, String> {
        unsafe {
            let mut d3d: Option<ID3D11Device> = None;
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
            let hr = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                windows::Win32::Foundation::HMODULE::default(),
                flags,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            );
            if hr.is_err() || d3d.is_none() {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    windows::Win32::Foundation::HMODULE::default(),
                    flags,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut d3d),
                    None,
                    None,
                )
                .map_err(|e| format!("D3D11 device creation failed: {e}"))?;
            }
            let d3d = d3d.ok_or("D3D11 device missing")?;
            let dxgi: IDXGIDevice = d3d.cast().map_err(|e| format!("IDXGIDevice cast failed: {e}"))?;
            let d2d_factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;
            let d2d_device = d2d_factory
                .CreateDevice(&dxgi)
                .map_err(|e| format!("D2D1 CreateDevice failed: {e}"))?;
            let d2d_ctx = d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| format!("D2D1 CreateDeviceContext failed: {e}"))?;
            let renderer = create_pdf_renderer(&dxgi)?;
            Ok(Self {
                _d3d: d3d,
                _d2d_factory: d2d_factory,
                _d2d_device: d2d_device,
                d2d_ctx,
                renderer,
            })
        }
    }

    fn render_region(
        &self,
        doc: &PdfDocument,
        page_index: u32,
        src_rect: D2D_RECT_F,
        out_w: u32,
        out_h: u32,
    ) -> Result<Vec<u8>, String> {
        let w = out_w.max(1);
        let h = out_h.max(1);
        let page = doc
            .GetPage(page_index)
            .map_err(|e| format!("GetPage({page_index}) failed: {e}"))?;
        let page_unk: windows::core::IUnknown = page
            .cast()
            .map_err(|e| format!("PdfPage IUnknown cast failed: {e}"))?;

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
                .map_err(|e| format!("CreateBitmap(target) failed: {e}"))?;

            let staging_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let staging: ID2D1Bitmap1 = self
                .d2d_ctx
                .CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &staging_props)
                .map_err(|e| format!("CreateBitmap(staging) failed: {e}"))?;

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
                .RenderPageToDeviceContext(&page_unk, &self.d2d_ctx, Some(&params));
            let end_res = self.d2d_ctx.EndDraw(None, None);
            self.d2d_ctx.SetTarget(None);

            render_res.map_err(|e| format!("RenderPageToDeviceContext failed: {e}"))?;
            end_res.map_err(|e| format!("Direct2D EndDraw failed: {e}"))?;

            staging
                .CopyFromBitmap(None, &target, None)
                .map_err(|e| format!("CopyFromBitmap failed: {e}"))?;
            let mapped = staging
                .Map(D2D1_MAP_OPTIONS_READ)
                .map_err(|e| format!("staging Map failed: {e}"))?;

            let row_bytes = (w as usize) * 4;
            let mut pixels = vec![0u8; row_bytes * (h as usize)];
            for y in 0..(h as usize) {
                let src = mapped.bits.add(y * mapped.pitch as usize);
                let dst = pixels.as_mut_ptr().add(y * row_bytes);
                std::ptr::copy_nonoverlapping(src, dst, row_bytes);
            }
            let _ = staging.Unmap();
            Ok(pixels)
        }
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
    color_idx: usize,
    hover_btn: Option<ToolbarHit>,
    annotations: Vec<PdfAnnotation>,
    active_ink: Option<(usize, Vec<(f32, f32)>)>,
    active_hl: Option<(usize, f32, f32, f32, f32)>,
    pending_text: Option<PendingText>,
    selected_ann: Option<usize>,
    image_drag: Option<ImageDrag>,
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
        if self.error.is_some() { 0 } else { self.s(TOOLBAR_H) }
    }

    fn dpi_factor(&self) -> f64 {
        (self.dpi.max(96) as f64) / 96.0
    }

    fn page_count(&self) -> usize {
        self.page_sizes.len()
    }

    fn active_color(&self) -> [u8; 3] {
        SWATCH_COLORS[self.color_idx.min(SWATCH_COLORS.len() - 1)]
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

    fn toolbar_items(&self, vp_w: i32) -> Vec<(ToolbarHit, RECT)> {
        let tb_h = self.tb_h();
        if tb_h <= 0 {
            return Vec::new();
        }
        let compact = vp_w < self.s(600);
        let mut out = Vec::with_capacity(16);
        let pad_x = self.s(if compact { 6 } else { 8 });
        let gap = self.s(if compact { 3 } else { 4 });
        let btn_h = self.s(24);
        let y0 = (tb_h - btn_h) / 2;
        let y1 = y0 + btn_h;

        // Reserve right-aligned actions first so Save/Undo/Print stay accessible in narrow windows.
        let mut right_items = Vec::with_capacity(3);
        let mut rx = vp_w - pad_x;
        let right_specs = if compact {
            [(ToolbarHit::Print, 36), (ToolbarHit::Save, 44), (ToolbarHit::Undo, 40)]
        } else {
            [(ToolbarHit::Print, 46), (ToolbarHit::Save, 50), (ToolbarHit::Undo, 46)]
        };
        for (hit, w_dp) in right_specs {
            let w = self.s(w_dp);
            if rx - w >= pad_x {
                right_items.push((hit, RECT { left: rx - w, top: y0, right: rx, bottom: y1 }));
                rx -= w + gap;
            }
        }
        let max_left_x = rx - self.s(4);

        let mut x = pad_x;
        let left_specs: [(ToolbarHit, i32); 6] = if compact {
            [
                (ToolbarHit::Tool(PdfTool::Pan), 38),
                (ToolbarHit::Tool(PdfTool::Text), 36),
                (ToolbarHit::Tool(PdfTool::Draw), 38),
                (ToolbarHit::Tool(PdfTool::Highlight), 30),
                (ToolbarHit::Tool(PdfTool::Erase), 40),
                (ToolbarHit::Image, 34),
            ]
        } else {
            [
                (ToolbarHit::Tool(PdfTool::Pan), 46),
                (ToolbarHit::Tool(PdfTool::Text), 42),
                (ToolbarHit::Tool(PdfTool::Draw), 44),
                (ToolbarHit::Tool(PdfTool::Highlight), 62),
                (ToolbarHit::Tool(PdfTool::Erase), 46),
                (ToolbarHit::Image, 48),
            ]
        };
        for (hit, w_dp) in left_specs {
            let w = self.s(w_dp);
            if x + w <= max_left_x {
                out.push((hit, RECT { left: x, top: y0, right: x + w, bottom: y1 }));
                x += w + gap;
            }
        }

        // Color swatches (hidden only if window is extremely narrow)
        let sw_sz = self.s(if compact { 14 } else { 18 });
        let sw_gap = self.s(if compact { 4 } else { 5 });
        let sw_total = (SWATCH_COLORS.len() as i32) * (sw_sz + sw_gap);
        if x + self.s(4) + sw_total <= max_left_x {
            x += self.s(4);
            let sy0 = (tb_h - sw_sz) / 2;
            for i in 0..SWATCH_COLORS.len() {
                out.push((
                    ToolbarHit::Color(i),
                    RECT { left: x, top: sy0, right: x + sw_sz, bottom: sy0 + sw_sz },
                ));
                x += sw_sz + sw_gap;
            }
        }

        out.extend(right_items);
        out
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

        self.annotations.push(PdfAnnotation::Image {
            page,
            x: x_dip,
            y: y_dip,
            w: w_dip,
            h: h_dip,
            img_w,
            img_h,
            rgba,
        });
        self.selected_ann = Some(self.annotations.len() - 1);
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

    fn hit_toolbar(&self, vp_w: i32, cx: i32, cy: i32) -> Option<ToolbarHit> {
        if cy < 0 || cy >= self.tb_h() {
            return None;
        }
        for (hit, r) in self.toolbar_items(vp_w) {
            if cx >= r.left && cx <= r.right && cy >= r.top && cy <= r.bottom {
                return Some(hit);
            }
        }
        None
    }

    fn select_tool(&mut self, tool: PdfTool) {
        self.tool = tool;
        // Smart default color per tool: Yellow for Highlight, Black for Text/Draw if currently Yellow.
        if tool == PdfTool::Highlight && self.color_idx == 0 {
            self.color_idx = 3;
        } else if matches!(tool, PdfTool::Text | PdfTool::Draw) && self.color_idx == 3 {
            self.color_idx = 0;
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
                    self.annotations.push(PdfAnnotation::Text {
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
        let font_size = 15.0f32;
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
        self.zoom_mode = mode;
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

    fn status_string(&self) -> String {
        if let Some(ref e) = self.error {
            return format!("PDF · {e}");
        }
        let total = self.page_count();
        if total == 0 {
            return "PDF · Empty document".into();
        }
        let page = (self.current_page + 1).min(total);
        let pct = self.logical_zoom_pct();
        let zoom_part = match self.zoom_mode {
            ZoomMode::FitWidth => format!("{pct}% (Fit width)"),
            ZoomMode::FitPage => format!("{pct}% (Fit page)"),
            ZoomMode::Manual(_) => format!("{pct}%"),
        };
        let edits = self.annotations.len();
        if edits > 0 {
            format!("PDF · Page {page} of {total} · {zoom_part} · {} · {edits} unsaved edit(s)", self.tool.label())
        } else {
            format!("PDF · Page {page} of {total} · {zoom_part} · {}", self.tool.label())
        }
    }

    unsafe fn paint_toolbar(&self, mem: HDC, vp_w: i32) {
        let tb_h = self.tb_h();
        if tb_h <= 0 {
            return;
        }
        let p = theme::palette();
        let dark = theme::is_dark();
        let tb_bg = if dark { theme::rgb(37, 37, 38) } else { theme::rgb(245, 245, 245) };
        let tb_rect = RECT { left: 0, top: 0, right: vp_w, bottom: tb_h };
        SetDCBrushColor(mem, tb_bg);
        FillRect(mem, &tb_rect, GetStockObject(DC_BRUSH) as HBRUSH);

        // 1 px bottom hairline
        let line_col = if dark { theme::rgb(56, 56, 56) } else { theme::rgb(218, 218, 218) };
        let line_r = RECT { left: 0, top: tb_h - 1, right: vp_w, bottom: tb_h };
        SetDCBrushColor(mem, line_col);
        FillRect(mem, &line_r, GetStockObject(DC_BRUSH) as HBRUSH);

        let old_f = SelectObject(mem, self.font);
        let rad = self.s(4);
        SetBkMode(mem, TRANSPARENT as i32);

        for (hit, r) in self.toolbar_items(vp_w) {
            let hovered = self.hover_btn == Some(hit);
            match hit {
                ToolbarHit::Color(idx) => {
                    let c = SWATCH_COLORS[idx];
                    let active = self.color_idx == idx;
                    let col = theme::rgb(c[0], c[1], c[2]);
                    let border = if active {
                        p.accent
                    } else if hovered {
                        p.text
                    } else if dark {
                        theme::rgb(95, 95, 95)
                    } else {
                        theme::rgb(175, 175, 175)
                    };
                    let pen = CreatePen(PS_SOLID, if active { 2 } else { 1 }, border);
                    let brush = CreateSolidBrush(col);
                    let old_p = SelectObject(mem, pen);
                    let old_b = SelectObject(mem, brush);
                    RoundRect(mem, r.left, r.top, r.right, r.bottom, rad, rad);
                    SelectObject(mem, old_b);
                    SelectObject(mem, old_p);
                    DeleteObject(brush);
                    DeleteObject(pen);
                }
                _ => {
                    let narrow_btn = (r.right - r.left) < self.s(40);
                    let (label, active, enabled, accent_fill) = match hit {
                        ToolbarHit::Tool(PdfTool::Highlight) if narrow_btn => ("Hi", self.tool == PdfTool::Highlight, true, false),
                        ToolbarHit::Tool(t) => (t.label(), self.tool == t, true, false),
                        ToolbarHit::Image => (if narrow_btn { "Img" } else { "Image" }, false, true, false),
                        ToolbarHit::Undo => ("Undo", false, !self.annotations.is_empty(), false),
                        ToolbarHit::Save => (
                            if self.annotations.is_empty() { "Save" } else { "Save*" },
                            false,
                            !self.annotations.is_empty(),
                            !self.annotations.is_empty(),
                        ),
                        ToolbarHit::Print => (if narrow_btn { "Prt" } else { "Print" }, false, true, false),
                        ToolbarHit::Color(_) => unreachable!(),
                    };
                    let bg = if accent_fill {
                        p.accent
                    } else if active {
                        if dark { theme::rgb(62, 62, 66) } else { theme::rgb(218, 228, 242) }
                    } else if hovered && enabled {
                        if dark { theme::rgb(52, 52, 54) } else { theme::rgb(229, 229, 229) }
                    } else {
                        tb_bg
                    };
                    let border = if accent_fill || active {
                        p.accent
                    } else if hovered && enabled {
                        line_col
                    } else {
                        tb_bg
                    };
                    let pen = CreatePen(PS_SOLID, 1, border);
                    let brush = CreateSolidBrush(bg);
                    let old_p = SelectObject(mem, pen);
                    let old_b = SelectObject(mem, brush);
                    RoundRect(mem, r.left, r.top, r.right, r.bottom, rad, rad);
                    SelectObject(mem, old_b);
                    SelectObject(mem, old_p);
                    DeleteObject(brush);
                    DeleteObject(pen);

                    let fg = if accent_fill {
                        theme::rgb(255, 255, 255)
                    } else if !enabled {
                        p.text_secondary
                    } else {
                        p.text
                    };
                    SetTextColor(mem, fg);
                    let mut tr = r;
                    let wlbl = wide(label);
                    DrawTextW(mem, wlbl.as_ptr(), -1, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                }
            }
        }
        SelectObject(mem, old_f);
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
                    self.active_ink.as_ref(),
                    self.active_hl,
                    self.active_color(),
                    self.selected_ann,
                    self.dpi,
                );
            }

            RestoreDC(mem, saved_dc);
            self.paint_toolbar(mem, vp_w);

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
    let title = wide("Insert image or signature");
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
    active_ink: Option<&(usize, Vec<(f32, f32)>)>,
    active_hl: Option<(usize, f32, f32, f32, f32)>,
    active_color: [u8; 3],
    selected_ann: Option<usize>,
    dpi: u32,
) {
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
            draw_ink(pts, 2.5, active_color);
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
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfHeight = -muldiv(90, dpi as i32, 720);
        lf.lfWeight = 400;
        lf.lfQuality = CLEARTYPE_QUALITY;
        for (d, s) in lf.lfFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
            *d = s;
        }
        let font = CreateFontIndirectW(&lf);
        let state = Box::new(PdfState {
            path: path.to_string(),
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
            color_idx: 0,
            hover_btn: None,
            annotations: Vec::new(),
            active_ink: None,
            active_hl: None,
            pending_text: None,
            selected_ann: None,
            image_drag: None,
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

pub fn undo(hwnd: HWND) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PdfState;
        if let Some(st) = ptr.as_mut() {
            if st.pending_text.is_some() {
                st.cancel_pending_text(hwnd);
            } else if st.annotations.pop().is_some() {
                if st.selected_ann.is_some_and(|idx| idx >= st.annotations.len()) {
                    st.selected_ann = None;
                }
                st.image_drag = None;
                InvalidateRect(hwnd, std::ptr::null(), 0);
                PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
            }
        }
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
        // Release WinRT PdfDocument handle before replacing the file on disk.
        let src_path = st.path.clone();
        let sizes = st.page_sizes.clone();
        let anns = st.annotations.clone();
        st.doc = None;
        let res = pdf_edit::save_annotations_to_pdf(&src_path, dst_path, &sizes, &anns);
        // Reload PdfDocument from dst_path (or src_path if save failed).
        let reload_path = if res.is_ok() { dst_path } else { &src_path };
        if let Ok(new_doc) = load_pdf_document(GetParent(hwnd), reload_path) {
            st.page_sizes = collect_page_sizes(&new_doc);
            st.doc = Some(new_doc);
        }
        if res.is_ok() {
            st.path = dst_path.to_string();
            st.annotations.clear();
            st.selected_ann = None;
            st.image_drag = None;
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
                        None,
                        None,
                        [0, 0, 0],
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

pub fn status_text(hwnd: HWND) -> String {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PdfState;
        match ptr.as_ref() {
            Some(st) => st.status_string(),
            None => String::new(),
        }
    }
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
                PostMessageW(GetParent(hwnd), WM_PDF_COMMIT_TEXT, 0, 0);
                return 0;
            }
            if vk == VK_ESCAPE {
                PostMessageW(GetParent(hwnd), WM_PDF_CANCEL_TEXT, 0, 0);
                return 0;
            }
        }
        WM_KILLFOCUS => {
            PostMessageW(GetParent(hwnd), WM_PDF_COMMIT_TEXT, 0, 0);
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
            st.commit_pending_text(hwnd);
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
            if ctrl {
                let mut pt = POINT {
                    x: (lparam & 0xFFFF) as i16 as i32,
                    y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut pt);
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
            st.commit_pending_text(hwnd);
            let delta = ((wparam >> 16) as u16 as i16) as i32;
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
            if let Some(hit) = st.hit_toolbar(rc.right, x, y) {
                st.commit_pending_text(hwnd);
                match hit {
                    ToolbarHit::Tool(t) => {
                        st.select_tool(t);
                        if t != PdfTool::Pan {
                            st.selected_ann = None;
                        }
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
                    }
                    ToolbarHit::Image => {
                        let owner = GetParent(hwnd);
                        if let Some(img_path) = pick_image_file(owner) {
                            if let Err(e) = st.insert_image_from_path(hwnd, &img_path) {
                                dialogs::message_box(owner, crate::app::APP_NAME, &e, &[("OK", IDOK)]);
                            }
                        }
                    }
                    ToolbarHit::Color(idx) => {
                        st.color_idx = idx;
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                    ToolbarHit::Undo => {
                        if st.annotations.pop().is_some() {
                            if st.selected_ann.is_some_and(|idx| idx >= st.annotations.len()) {
                                st.selected_ann = None;
                            }
                            st.image_drag = None;
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                            PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
                        }
                    }
                    ToolbarHit::Save => {
                        if !st.annotations.is_empty() {
                            PostMessageW(GetParent(hwnd), WM_PDF_SAVE, hwnd as usize, 0);
                        }
                    }
                    ToolbarHit::Print => {
                        PostMessageW(GetParent(hwnd), WM_PDF_PRINT, hwnd as usize, 0);
                    }
                }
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
                            st.annotations.remove(pos);
                            st.selected_ann = match st.selected_ann {
                                Some(sel) if sel == pos => None,
                                Some(sel) if sel > pos => Some(sel - 1),
                                other => other,
                            };
                            st.image_drag = None;
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                            PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
                        }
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
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let hover = st.hit_toolbar(rc.right, x, y);
            if hover != st.hover_btn {
                st.hover_btn = hover;
                let tb_r = RECT { left: 0, top: 0, right: rc.right, bottom: st.tb_h() };
                InvalidateRect(hwnd, &tb_r, 0);
            }
            0
        }
        WM_LBUTTONUP => {
            if st.image_drag.take().is_some() {
                ReleaseCapture();
            }
            if st.dragging {
                st.dragging = false;
                ReleaseCapture();
            }
            if let Some((page, pts)) = st.active_ink.take() {
                ReleaseCapture();
                if !pts.is_empty() {
                    let color = st.active_color();
                    st.annotations.push(PdfAnnotation::Ink {
                        page,
                        points: pts,
                        stroke_width: 2.5,
                        color,
                    });
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                    PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
                }
            }
            if let Some((page, x0, y0, x1, y1)) = st.active_hl.take() {
                ReleaseCapture();
                if (x1 - x0).abs() >= 3.0 || (y1 - y0).abs() >= 3.0 {
                    let (nx0, ny0, nx1, ny1) = normalize_highlight_band(x0, y0, x1, y1);
                    let color = st.active_color();
                    st.annotations.push(PdfAnnotation::Highlight {
                        page,
                        x0: nx0,
                        y0: ny0,
                        x1: nx1,
                        y1: ny1,
                        color,
                    });
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                    PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
                }
            }
            0
        }
        WM_CAPTURECHANGED => {
            st.dragging = false;
            st.image_drag = None;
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
                    if st.hit_toolbar(rc.right, pt.x, pt.y).is_some() { IDC_HAND } else { IDC_ARROW }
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
                        PdfTool::Draw | PdfTool::Highlight => IDC_CROSS,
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
                            st.annotations.remove(idx);
                            st.image_drag = None;
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                            PostMessageW(GetParent(hwnd), WM_PDF_STATUS, hwnd as usize, 0);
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

#[cfg(test)]
mod tests {
    use super::*;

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
            color_idx: 0,
            hover_btn: None,
            annotations: Vec::new(),
            active_ink: None,
            active_hl: None,
            pending_text: None,
            selected_ann: None,
            image_drag: None,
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
}