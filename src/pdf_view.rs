//! Native Windows 10/11 Direct2D PDF viewer.
//! Uses built-in Windows.Data.Pdf (PdfDocument) + Win32 COM PdfCreateRenderer ->
//! IPdfRendererNative::RenderPageToDeviceContext directly into Direct2D.
//! Zero external PDF DLLs, zero RenderToStreamAsync PNG/WIC round-trips.

use crate::{dialogs, muldiv, theme, wide};
use std::collections::VecDeque;
use windows::core::{Interface, HSTRING};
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
use windows::Win32::System::WinRT::Pdf::{IPdfRendererNative, PdfCreateRenderer, PDF_RENDER_PARAMS};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::SetScrollInfo;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_DOWN, VK_END, VK_HOME,
    VK_LEFT, VK_NEXT, VK_PRIOR, VK_RIGHT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Posted to main window when page or zoom changes (wparam = pdf_view HWND).
pub const WM_PDF_STATUS: u32 = WM_APP + 13;

const CLASS: &str = "RENotepadPdfView";
const MIN_ZOOM: f64 = 0.25;
const MAX_ZOOM: f64 = 8.0; // >400% crisp vector zoom
const PAGE_GAP: i32 = 16;
const CANVAS_PAD: i32 = 20;
const MAX_FULL_PAGE_DIM: u32 = 2800;
const MAX_CACHE_BYTES: usize = 64 * 1024 * 1024;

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
            let renderer = PdfCreateRenderer(&dxgi)
                .map_err(|e| format!("PdfCreateRenderer failed: {e}"))?;
            Ok(Self {
                _d3d: d3d,
                _d2d_factory: d2d_factory,
                _d2d_device: d2d_device,
                d2d_ctx,
                renderer,
            })
        }
    }

    /// Renders a PDF page (or sub-rect slice for >400% zoom) directly via Direct2D COM.
    fn render_region(
        &self,
        doc: &PdfDocument,
        page_index: u32,
        src_rect: D2D_RECT_F,
        dst_w: u32,
        dst_h: u32,
    ) -> Result<Vec<u8>, String> {
        let w = dst_w.max(1);
        let h = dst_h.max(1);
        unsafe {
            let page = doc
                .GetPage(page_index)
                .map_err(|e| format!("GetPage({page_index}) failed: {e}"))?;
            let page_unk: windows::core::IUnknown =
                page.cast().map_err(|e| format!("PdfPage cast failed: {e}"))?;

            let pixel_format = D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            };
            let target_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: pixel_format,
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let target: ID2D1Bitmap1 = self
                .d2d_ctx
                .CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &target_props)
                .map_err(|e| format!("CreateBitmap target failed: {e}"))?;

            let staging_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: pixel_format,
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let staging: ID2D1Bitmap1 = self
                .d2d_ctx
                .CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &staging_props)
                .map_err(|e| format!("CreateBitmap staging failed: {e}"))?;

            let white = D2D_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
            let params = PDF_RENDER_PARAMS {
                SourceRect: src_rect,
                DestinationWidth: w,
                DestinationHeight: h,
                BackgroundColor: white,
                IgnoreHighContrast: true,
            };

            self.d2d_ctx.SetTarget(&target);
            self.d2d_ctx.BeginDraw();
            let clear_white = D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
            self.d2d_ctx.Clear(Some(&clear_white));
            let render_res = self
                .renderer
                .RenderPageToDeviceContext(&page_unk, &self.d2d_ctx, Some(&params));
            let end_res = self.d2d_ctx.EndDraw(None, None);
            self.d2d_ctx.SetTarget(None);

            render_res.map_err(|e| format!("RenderPageToDeviceContext failed: {e}"))?;
            end_res.map_err(|e| format!("D2D EndDraw failed: {e}"))?;

            staging
                .CopyFromBitmap(None, &target, None)
                .map_err(|e| format!("CopyFromBitmap failed: {e}"))?;
            let mapped = staging
                .Map(D2D1_MAP_OPTIONS_READ)
                .map_err(|e| format!("Staging map failed: {e}"))?;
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

struct PdfState {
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
}

impl PdfState {
    fn s(&self, px: i32) -> i32 {
        muldiv(px, self.dpi as i32, 96)
    }

    fn dpi_factor(&self) -> f64 {
        (self.dpi.max(96) as f64) / 96.0
    }

    fn page_count(&self) -> usize {
        self.page_sizes.len()
    }

    fn compute_scale(&self, vp_w: i32, vp_h: i32) -> f64 {
        let pad = self.s(CANVAS_PAD);
        let avail_w = (vp_w - pad * 2).max(64) as f64;
        let avail_h = (vp_h - pad * 2).max(64) as f64;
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
    fn compute_layout(&mut self, vp_w: i32, vp_h: i32) -> (i32, i32, Vec<RECT>) {
        self.effective_scale = self.compute_scale(vp_w, vp_h);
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
        let content_h = (y + pad).max(vp_h);
        (content_w, content_h, rects)
    }

    fn sync_scrollbars(&mut self, hwnd: HWND) -> (i32, i32, Vec<RECT>) {
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let vp_w = rc.right.max(1);
            let vp_h = rc.bottom.max(1);
            let (cw, ch, rects) = self.compute_layout(vp_w, vp_h);

            let max_y = (ch - vp_h).max(0);
            let max_x = (cw - vp_w).max(0);
            self.scroll_y = self.scroll_y.clamp(0, max_y);
            self.scroll_x = self.scroll_x.clamp(0, max_x);

            let si_v = SCROLLINFO {
                cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                nMin: 0,
                nMax: ch.saturating_sub(1),
                nPage: vp_h as u32,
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

            // Determine current visible page (page intersecting viewport vertical center).
            let mid_y = self.scroll_y + vp_h / 2;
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
        let old_scale = self.effective_scale.max(0.01);
        let cur_logical = old_scale / self.dpi_factor();
        let next = (cur_logical * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let new_scale = next * self.dpi_factor();
        let ratio = new_scale / old_scale;
        let doc_x = (self.scroll_x + mx) as f64;
        let doc_y = (self.scroll_y + my) as f64;
        self.zoom_mode = ZoomMode::Manual(next);
        self.scroll_x = (doc_x * ratio - mx as f64).round() as i32;
        self.scroll_y = (doc_y * ratio - my as f64).round() as i32;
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
        match self.zoom_mode {
            ZoomMode::FitWidth => format!("PDF · Page {page} of {total} · {pct}% (Fit width)"),
            ZoomMode::FitPage => format!("PDF · Page {page} of {total} · {pct}% (Fit page)"),
            ZoomMode::Manual(_) => format!("PDF · Page {page} of {total} · {pct}%"),
        }
    }

    fn paint(&mut self, hwnd: HWND, hdc: HDC) {
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let vp_w = rc.right.max(1);
            let vp_h = rc.bottom.max(1);

            let mem = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, vp_w, vp_h);
            let old_bmp = SelectObject(mem, bmp);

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
                SelectObject(mem, old_bmp);
                DeleteObject(bmp);
                DeleteDC(mem);
                return;
            }

            let (_cw, _ch, rects) = self.sync_scrollbars(hwnd);
            let sx = self.scroll_x;
            let sy = self.scroll_y;
            let scale = self.effective_scale;
            let border_col = if theme::is_dark() {
                theme::rgb(16, 16, 16)
            } else {
                theme::rgb(195, 195, 195)
            };

            for (i, doc_r) in rects.iter().enumerate() {
                let scr_r = RECT {
                    left: doc_r.left - sx,
                    top: doc_r.top - sy,
                    right: doc_r.right - sx,
                    bottom: doc_r.bottom - sy,
                };
                if scr_r.bottom < 0 || scr_r.top >= vp_h || scr_r.right < 0 || scr_r.left >= vp_w {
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
                    // High zoom (>400%): render only the visible viewport slice at full crisp DPI.
                    let vis_l = scr_r.left.max(0);
                    let vis_t = scr_r.top.max(0);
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
            }

            BitBlt(hdc, 0, 0, vp_w, vp_h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old_bmp);
            DeleteObject(bmp);
            DeleteDC(mem);
        }
    }
}

unsafe fn blit_bgra(hdc: HDC, x: i32, y: i32, w: u32, h: u32, pixels: &[u8]) {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down DIB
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
            // Password-protected PDFs fail LoadFromFileAsync with ERROR_WRONG_PASSWORD (0x8007052B),
            // ERROR_INVALID_PASSWORD (0x80070056), or E_ACCESSDENIED (0x80070005).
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
    let (doc, engine, page_sizes, error) = match load_pdf_document(parent, path) {
        Ok(doc) => match D2dPdfEngine::new() {
            Ok(engine) => {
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
                (Some(doc), Some(engine), sizes, None)
            }
            Err(e) => (None, None, Vec::new(), Some(e)),
        },
        Err(e) => (None, None, Vec::new(), Some(e)),
    };

    unsafe {
        let dpi = GetDpiForWindow(parent).max(96);
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfHeight = -muldiv(100, dpi as i32, 720);
        lf.lfWeight = 400;
        lf.lfQuality = CLEARTYPE_QUALITY;
        for (d, s) in lf.lfFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
            *d = s;
        }
        let font = CreateFontIndirectW(&lf);
        let state = Box::new(PdfState {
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
        });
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
            Box::into_raw(state) as _,
        );
        theme::apply_control(hwnd, "DarkMode_Explorer");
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



pub fn status_text(hwnd: HWND) -> String {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PdfState;
        match ptr.as_ref() {
            Some(st) => st.status_string(),
            None => String::new(),
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return 1;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PdfState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_ERASEBKGND => 1,
        WM_SIZE => {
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
                st.scroll_y -= muldiv(delta, st.s(96), 120);
                st.sync_scrollbars(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_MOUSEHWHEEL => {
            let delta = ((wparam >> 16) as u16 as i16) as i32;
            st.scroll_x += muldiv(delta, st.s(96), 120);
            st.sync_scrollbars(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            SetCapture(hwnd);
            st.dragging = true;
            st.drag_start = ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32);
            st.drag_scroll = (st.scroll_x, st.scroll_y);
            0
        }
        WM_MOUSEMOVE => {
            if st.dragging {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                st.scroll_x = st.drag_scroll.0 - (x - st.drag_start.0);
                st.scroll_y = st.drag_scroll.1 - (y - st.drag_start.1);
                st.sync_scrollbars(hwnd);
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
            let vk = wparam as u16;
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let page_step = (rc.bottom - st.s(40)).max(st.s(80));
            let line_step = st.s(48);
            match vk {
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
            if !st.font.is_null() {
                DeleteObject(st.font);
                st.font = std::ptr::null_mut();
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
