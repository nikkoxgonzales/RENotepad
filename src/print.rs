//! Page Setup and Print. Same page model as Windows 10 Notepad: margins in
//! thousandths of an inch, file name as header, "Page N" as footer, text
//! word-wrapped and paged with DrawTextEx.

use crate::wide;
use std::cell::Cell;
use windows_sys::Win32::Foundation::{HGLOBAL, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::Xps::{EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
use windows_sys::Win32::UI::Controls::Dialogs::*;

thread_local! {
    static DEVMODE: Cell<HGLOBAL> = const { Cell::new(std::ptr::null_mut()) };
    static DEVNAMES: Cell<HGLOBAL> = const { Cell::new(std::ptr::null_mut()) };
}

/// Returns new margins [left, top, right, bottom] if the user pressed OK.
pub fn page_setup(owner: HWND, margins: [i32; 4]) -> Option<[i32; 4]> {
    unsafe {
        let mut psd: PAGESETUPDLGW = std::mem::zeroed();
        psd.lStructSize = std::mem::size_of::<PAGESETUPDLGW>() as u32;
        psd.hwndOwner = owner;
        psd.hDevMode = DEVMODE.get();
        psd.hDevNames = DEVNAMES.get();
        psd.Flags = PSD_INTHOUSANDTHSOFINCHES | PSD_MARGINS;
        psd.rtMargin = RECT { left: margins[0], top: margins[1], right: margins[2], bottom: margins[3] };
        if PageSetupDlgW(&mut psd) == 0 {
            return None;
        }
        DEVMODE.set(psd.hDevMode);
        DEVNAMES.set(psd.hDevNames);
        let m = psd.rtMargin;
        Some([m.left, m.top, m.right, m.bottom])
    }
}

pub struct Job<'a> {
    pub text: &'a [u16],
    pub title: &'a str,
    pub face: &'a str,
    pub point_size: i32,
    pub weight: i32,
    pub italic: bool,
    pub margins: [i32; 4],
}

/// `ask` = show the Print dialog; otherwise the default printer (/P).
pub fn print(owner: HWND, job: &Job, ask: bool) -> Result<(), String> {
    unsafe {
        let mut pd: PRINTDLGW = std::mem::zeroed();
        pd.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
        pd.hwndOwner = owner;
        pd.hDevMode = DEVMODE.get();
        pd.hDevNames = DEVNAMES.get();
        pd.Flags = PD_RETURNDC | PD_NOPAGENUMS | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE;
        if !ask {
            pd.Flags |= PD_RETURNDEFAULT;
            pd.hDevMode = std::ptr::null_mut();
            pd.hDevNames = std::ptr::null_mut();
        }
        if PrintDlgW(&mut pd) == 0 {
            return if CommDlgExtendedError() == 0 { Ok(()) } else { Err("No printer is available.".into()) };
        }
        if ask {
            DEVMODE.set(pd.hDevMode);
            DEVNAMES.set(pd.hDevNames);
        }
        let hdc = pd.hDC;
        if hdc.is_null() {
            return Err("Could not open the printer.".into());
        }
        let r = print_dc(hdc, job);
        DeleteDC(hdc);
        r
    }
}

unsafe fn print_dc(hdc: HDC, job: &Job) -> Result<(), String> {
    let dpi_x = GetDeviceCaps(hdc, LOGPIXELSX as i32);
    let dpi_y = GetDeviceCaps(hdc, LOGPIXELSY as i32);
    let off_x = GetDeviceCaps(hdc, PHYSICALOFFSETX as i32);
    let off_y = GetDeviceCaps(hdc, PHYSICALOFFSETY as i32);
    let phys_w = GetDeviceCaps(hdc, PHYSICALWIDTH as i32);
    let phys_h = GetDeviceCaps(hdc, PHYSICALHEIGHT as i32);
    let printable_w = GetDeviceCaps(hdc, HORZRES as i32);
    let printable_h = GetDeviceCaps(hdc, VERTRES as i32);
    let [ml, mt, mr, mb] = job.margins;
    let mut page = RECT {
        left: (crate::muldiv(ml, dpi_x, 1000) - off_x).max(0),
        top: (crate::muldiv(mt, dpi_y, 1000) - off_y).max(0),
        right: (phys_w - crate::muldiv(mr, dpi_x, 1000) - off_x).min(printable_w),
        bottom: (phys_h - crate::muldiv(mb, dpi_y, 1000) - off_y).min(printable_h),
    };

    let mut lf: LOGFONTW = std::mem::zeroed();
    lf.lfHeight = -crate::muldiv(job.point_size, dpi_y, 720);
    lf.lfWeight = job.weight;
    lf.lfItalic = job.italic as u8;
    lf.lfCharSet = DEFAULT_CHARSET;
    for (d, s) in lf.lfFaceName.iter_mut().zip(job.face.encode_utf16().take(31)) {
        *d = s;
    }
    let font = CreateFontIndirectW(&lf);
    let old = SelectObject(hdc, font);
    SetBkMode(hdc, TRANSPARENT as i32);
    let mut tm: TEXTMETRICW = std::mem::zeroed();
    GetTextMetricsW(hdc, &mut tm);
    let line_h = tm.tmHeight + tm.tmExternalLeading;

    // Header line at the top of the margin box, footer line at the bottom.
    let header = RECT { bottom: page.top + line_h, ..page };
    let footer = RECT { top: page.bottom - line_h, ..page };
    page.top += line_h * 2;
    page.bottom -= line_h * 2;
    if page.bottom - page.top < line_h {
        SelectObject(hdc, old);
        DeleteObject(font);
        return Err("The page margins leave no room for text.".into());
    }

    let name = wide(job.title);
    let mut doc: DOCINFOW = std::mem::zeroed();
    doc.cbSize = std::mem::size_of::<DOCINFOW>() as i32;
    doc.lpszDocName = name.as_ptr();
    let mut result = Ok(());
    if StartDocW(hdc, &doc) <= 0 {
        result = Err("Printing could not start.".into());
    } else {
        let mut rest = job.text;
        let mut n = 1;
        loop {
            if StartPage(hdc) <= 0 {
                result = Err("Printing failed.".into());
                break;
            }
            let title: Vec<u16> = job.title.encode_utf16().collect();
            let mut h = header;
            DrawTextW(hdc, title.as_ptr(), title.len() as i32, &mut h, DT_CENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            let foot: Vec<u16> = format!("Page {n}").encode_utf16().collect();
            let mut f = footer;
            DrawTextW(hdc, foot.as_ptr(), foot.len() as i32, &mut f, DT_CENTER | DT_SINGLELINE | DT_NOPREFIX);
            let mut params = DRAWTEXTPARAMS { cbSize: std::mem::size_of::<DRAWTEXTPARAMS>() as u32, iTabLength: 8, ..std::mem::zeroed() };
            let mut body = page;
            if !rest.is_empty() {
                DrawTextExW(hdc, rest.as_ptr() as *mut u16, rest.len() as i32, &mut body, DT_WORDBREAK | DT_EXPANDTABS | DT_NOPREFIX | DT_EDITCONTROL, &mut params as *mut DRAWTEXTPARAMS); // the API writes uiLengthDrawn
            }
            if EndPage(hdc) <= 0 {
                result = Err("Printing failed.".into());
                break;
            }
            let drawn = params.uiLengthDrawn as usize;
            if rest.is_empty() || drawn == 0 || drawn >= rest.len() {
                break;
            }
            rest = &rest[drawn..];
            n += 1;
        }
        EndDoc(hdc);
    }
    SelectObject(hdc, old);
    DeleteObject(font);
    result
}


/// Computes a centered, aspect-ratio-preserving destination rectangle `(x, y, w, h)`
/// fitting `src_w x src_h` inside `dst_w x dst_h`.
pub fn fit_rect(src_w: i32, src_h: i32, dst_w: i32, dst_h: i32) -> (i32, i32, i32, i32) {
    if src_w <= 0 || src_h <= 0 || dst_w <= 0 || dst_h <= 0 {
        return (0, 0, dst_w.max(1), dst_h.max(1));
    }
    let sx = dst_w as f64 / src_w as f64;
    let sy = dst_h as f64 / src_h as f64;
    let s = sx.min(sy);
    let w = ((src_w as f64 * s).round() as i32).clamp(1, dst_w);
    let h = ((src_h as f64 * s).round() as i32).clamp(1, dst_h);
    let x = (dst_w - w) / 2;
    let y = (dst_h - h) / 2;
    (x, y, w, h)
}

/// Composites premultiplied 32bpp BGRA pixels onto opaque white paper.
pub fn composite_pbgra_on_white(pbgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pbgra.len());
    for px in pbgra.as_chunks::<4>().0 {
        let inv_a = 255u16.saturating_sub(px[3] as u16);
        out.push((px[0] as u16 + inv_a).min(255) as u8);
        out.push((px[1] as u16 + inv_a).min(255) as u8);
        out.push((px[2] as u16 + inv_a).min(255) as u8);
        out.push(255);
    }
    out
}

/// Blits a top-down 32bpp BGRA buffer scaled proportionally into `dst_rect` on a printer DC.
pub unsafe fn stretch_bgra_to_dc(
    hdc: HDC,
    src_w: i32,
    src_h: i32,
    bgra: &[u8],
    dst_rect: RECT,
) {
    let dst_w = (dst_rect.right - dst_rect.left).max(1);
    let dst_h = (dst_rect.bottom - dst_rect.top).max(1);
    let (ox, oy, w, h) = fit_rect(src_w, src_h, dst_w, dst_h);
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = src_w;
    bmi.bmiHeader.biHeight = -src_h; // top-down
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    SetStretchBltMode(hdc, HALFTONE);
    SetBrushOrgEx(hdc, 0, 0, std::ptr::null_mut());
    StretchDIBits(
        hdc,
        dst_rect.left + ox,
        dst_rect.top + oy,
        w,
        h,
        0,
        0,
        src_w,
        src_h,
        bgra.as_ptr() as *const _,
        &bmi,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}

/// Prints a single premultiplied 32bpp BGRA image using the standard Windows Print dialog.
pub fn print_bgra_image(
    owner: HWND,
    title: &str,
    width: i32,
    height: i32,
    pbgra_top_down: &[u8],
    ask: bool,
) -> Result<(), String> {
    if width <= 0 || height <= 0 || pbgra_top_down.len() < (width as usize * height as usize * 4) {
        return Err("There is no image to print.".into());
    }
    let flat = composite_pbgra_on_white(pbgra_top_down);
    print_pages(owner, title, 1, ask, |_page_idx, _dpi_x, _dpi_y, hdc, rect| {
        unsafe {
            stretch_bgra_to_dc(hdc, width, height, &flat, rect);
        }
        Ok(())
    })
}

/// Prints `page_count` pages via the standard Windows Print dialog (supporting page ranges).
/// `render_page` receives `(0-based page_index, dpi_x, dpi_y, printer_hdc, printable_rect)`.
pub fn print_pages<F>(
    owner: HWND,
    title: &str,
    page_count: u32,
    ask: bool,
    mut render_page: F,
) -> Result<(), String>
where
    F: FnMut(u32, i32, i32, HDC, RECT) -> Result<(), String>,
{
    if page_count == 0 {
        return Err("There are no pages to print.".into());
    }
    let max_p = page_count.min(u16::MAX as u32) as u16;
    unsafe {
        let mut pd: PRINTDLGW = std::mem::zeroed();
        pd.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
        pd.hwndOwner = owner;
        pd.hDevMode = DEVMODE.get();
        pd.hDevNames = DEVNAMES.get();
        pd.Flags = PD_RETURNDC | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE;
        if page_count <= 1 {
            pd.Flags |= PD_NOPAGENUMS;
        } else {
            pd.nMinPage = 1;
            pd.nMaxPage = max_p;
            pd.nFromPage = 1;
            pd.nToPage = max_p;
        }
        if !ask {
            pd.Flags |= PD_RETURNDEFAULT;
            pd.hDevMode = std::ptr::null_mut();
            pd.hDevNames = std::ptr::null_mut();
        }
        if PrintDlgW(&mut pd) == 0 {
            return if CommDlgExtendedError() == 0 {
                Ok(())
            } else {
                Err("No printer is available.".into())
            };
        }
        if ask {
            DEVMODE.set(pd.hDevMode);
            DEVNAMES.set(pd.hDevNames);
        }
        let hdc = pd.hDC;
        if hdc.is_null() {
            return Err("Could not open the printer.".into());
        }

        let (from_page, to_page) = if page_count > 1 && (pd.Flags & PD_PAGENUMS) != 0 {
            let f = (pd.nFromPage as u32).clamp(1, page_count);
            let t = (pd.nToPage as u32).clamp(f, page_count);
            (f, t)
        } else {
            (1, page_count)
        };

        let dpi_x = GetDeviceCaps(hdc, LOGPIXELSX as i32).max(72);
        let dpi_y = GetDeviceCaps(hdc, LOGPIXELSY as i32).max(72);
        let printable_w = GetDeviceCaps(hdc, HORZRES as i32).max(1);
        let printable_h = GetDeviceCaps(hdc, VERTRES as i32).max(1);
        let page_rect = RECT {
            left: 0,
            top: 0,
            right: printable_w,
            bottom: printable_h,
        };

        let name = wide(title);
        let mut doc: DOCINFOW = std::mem::zeroed();
        doc.cbSize = std::mem::size_of::<DOCINFOW>() as i32;
        doc.lpszDocName = name.as_ptr();

        let mut result = Ok(());
        if StartDocW(hdc, &doc) <= 0 {
            result = Err("Printing could not start.".into());
        } else {
            for p in from_page..=to_page {
                if StartPage(hdc) <= 0 {
                    result = Err("Printing failed.".into());
                    break;
                }
                if let Err(e) = render_page(p - 1, dpi_x, dpi_y, hdc, page_rect) {
                    let _ = EndPage(hdc);
                    result = Err(e);
                    break;
                }
                if EndPage(hdc) <= 0 {
                    result = Err("Printing failed.".into());
                    break;
                }
            }
            EndDoc(hdc);
        }
        DeleteDC(hdc);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_rect_preserves_aspect_and_centers() {
        // 1000x500 image inside 400x400 page -> 400x200 centered at y=100
        assert_eq!(fit_rect(1000, 500, 400, 400), (0, 100, 400, 200));
        // 500x1000 image inside 400x400 page -> 200x400 centered at x=100
        assert_eq!(fit_rect(500, 1000, 400, 400), (100, 0, 200, 400));
    }

    #[test]
    fn composite_pbgra_on_white_blends_transparency() {
        // Transparent pixel -> opaque white; opaque red -> opaque red; 50% black -> mid gray
        let input = [
            0u8, 0, 0, 0,       // fully transparent
            0, 0, 255, 255,     // opaque red (BGRA)
            0, 0, 0, 128,       // 50% black premultiplied
        ];
        let out = composite_pbgra_on_white(&input);
        assert_eq!(&out[0..4], &[255, 255, 255, 255]);
        assert_eq!(&out[4..8], &[0, 0, 255, 255]);
        assert_eq!(&out[8..12], &[127, 127, 127, 255]);
    }
}
