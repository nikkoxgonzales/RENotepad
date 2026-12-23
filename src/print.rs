//! Page Setup and Print. Same page model as Windows 10 Notepad: margins in
//! thousandths of an inch, file name as header, "Page N" as footer, text
//! word-wrapped and paged with DrawTextEx.

use crate::settings::PrintPage;
use crate::wide;
use std::cell::Cell;
use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::Printing::{ClosePrinter, DocumentPropertiesW, GetDefaultPrinterW, OpenPrinterW, PRINTER_HANDLE};
use windows_sys::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GHND};
use windows_sys::Win32::UI::Controls::Dialogs::*;

thread_local! {
    static DEVMODE: Cell<HGLOBAL> = const { Cell::new(std::ptr::null_mut()) };
    static DEVNAMES: Cell<HGLOBAL> = const { Cell::new(std::ptr::null_mut()) };
}

/// Stores new in slot, freeing the previous handle when it differs.
/// The common-print-dialog APIs may return the very handle passed in;
/// freeing that one too would leave the slot dangling, so an unchanged
/// handle is kept as is.
fn replace_global(slot: &Cell<HGLOBAL>, new: HGLOBAL) {
    replace_global_with(slot, new, |h| unsafe {
        GlobalFree(h);
    });
}

fn replace_global_with(slot: &Cell<HGLOBAL>, new: HGLOBAL, mut free: impl FnMut(HGLOBAL)) {
    let old = slot.get();
    slot.set(new);
    if !old.is_null() && old != new {
        free(old);
    }
}

/// Frees a handle a dialog returned that the caller does not keep (the
/// silent /P path preserves the saved Page Setup handles). A returned
/// handle equal to the saved one stays owned by the slot, so it is kept.
fn discard_returned_global(saved: HGLOBAL, returned: HGLOBAL) {
    discard_returned_global_with(saved, returned, |h| unsafe {
        GlobalFree(h);
    });
}

fn discard_returned_global_with(saved: HGLOBAL, returned: HGLOBAL, mut free: impl FnMut(HGLOBAL)) {
    if !returned.is_null() && returned != saved {
        free(returned);
    }
}

/// Adopts the handles a successful dialog returned. With ask the dialog's
/// choices become the saved ones; without it (/P) newly returned handles
/// are freed and the saved Page Setup handles are preserved, as in
/// Windows 10 Notepad.
fn adopt_handles(ask: bool, dev_mode: HGLOBAL, dev_names: HGLOBAL) {
    if ask {
        DEVMODE.with(|s| replace_global(s, dev_mode));
        DEVNAMES.with(|s| replace_global(s, dev_names));
    } else {
        DEVMODE.with(|s| discard_returned_global(s.get(), dev_mode));
        DEVNAMES.with(|s| discard_returned_global(s.get(), dev_names));
    }
}

/// Frees handles left in a dialog struct by a failed or cancelled dialog,
/// but only ones it allocated; handles passed in (equal to the saved ones)
/// stay owned by the slots.
fn discard_dialog_handles(dev_mode: HGLOBAL, dev_names: HGLOBAL) {
    DEVMODE.with(|s| discard_returned_global(s.get(), dev_mode));
    DEVNAMES.with(|s| discard_returned_global(s.get(), dev_names));
}

/// How to close a started print job: commit it only when every page
/// succeeded, otherwise abort it so no partial or blank page spools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JobEnd {
    Commit,
    Abort,
}

fn job_end_decision(ok: bool) -> JobEnd {
    if ok { JobEnd::Commit } else { JobEnd::Abort }
}

unsafe fn end_job(hdc: HDC, ok: bool) -> bool {
    match job_end_decision(ok) {
        JobEnd::Commit => EndDoc(hdc) > 0,
        JobEnd::Abort => {
            AbortDoc(hdc);
            false
        }
    }
}

thread_local! {
    /// The choices of an earlier run, until a dialog needs them.
    static KEPT: std::cell::RefCell<Option<PrintPage>> = const { std::cell::RefCell::new(None) };
}

/// The saved printer and paper. They become handles at the first dialog: to ask a
/// printer driver takes time, and most runs never print.
pub fn set_page(page: &PrintPage) {
    if DEVMODE.get().is_null() && *page != PrintPage::default() {
        KEPT.set(Some(page.clone()));
    }
}

/// What the last dialog left: the values to save. None: no dialog had any, so
/// the saved page (of a printer that is away now, for example) stays.
pub fn page() -> Option<PrintPage> {
    (!DEVMODE.get().is_null()).then(|| unsafe { read_page(DEVMODE.get(), DEVNAMES.get()) })
}

unsafe fn read_page(dev_mode: HGLOBAL, dev_names: HGLOBAL) -> PrintPage {
    let mut p = PrintPage::default();
    let dn = if dev_names.is_null() { std::ptr::null() } else { GlobalLock(dev_names) as *const DEVNAMES_HEAD };
    if !dn.is_null() {
        // 1 = DN_DEFAULTPRN: follow the default printer, also when that changes.
        if (*dn).default & 1 == 0 {
            let s = (dn as *const u16).add((*dn).device as usize);
            let len = (0..).take_while(|&i| *s.add(i) != 0).count();
            p.printer = String::from_utf16_lossy(std::slice::from_raw_parts(s, len));
        }
        GlobalUnlock(dev_names);
    }
    let dm = if dev_mode.is_null() { std::ptr::null() } else { GlobalLock(dev_mode) as *const DEVMODEW };
    if !dm.is_null() {
        let d = &*dm;
        let f = d.Anonymous1.Anonymous1;
        let set = |bit: u32, v: i16| if d.dmFields & bit != 0 { v as i32 } else { 0 };
        p.orientation = set(DM_ORIENTATION, f.dmOrientation);
        p.paper = set(DM_PAPERSIZE, f.dmPaperSize);
        p.length = set(DM_PAPERLENGTH, f.dmPaperLength);
        p.width = set(DM_PAPERWIDTH, f.dmPaperWidth);
        p.source = set(DM_DEFAULTSOURCE, f.dmDefaultSource);
        GlobalUnlock(dev_mode);
    }
    p
}

/// Puts the saved page in a DEVMODE: only the fields that have a value.
fn apply_page(d: &mut DEVMODEW, p: &PrintPage) {
    let f = unsafe { &mut d.Anonymous1.Anonymous1 };
    for (bit, v, to) in [
        (DM_ORIENTATION, p.orientation, &mut f.dmOrientation),
        (DM_PAPERSIZE, p.paper, &mut f.dmPaperSize),
        (DM_PAPERLENGTH, p.length, &mut f.dmPaperLength),
        (DM_PAPERWIDTH, p.width, &mut f.dmPaperWidth),
        (DM_DEFAULTSOURCE, p.source, &mut f.dmDefaultSource),
    ] {
        if v != 0 {
            *to = v as i16;
            d.dmFields |= bit;
        }
    }
}

/// DEVNAMES without its strings: offsets in characters from its start.
#[repr(C)]
#[allow(non_camel_case_types)]
struct DEVNAMES_HEAD {
    driver: u16,
    device: u16,
    output: u16,
    default: u16,
}

/// The saved page as the handles that the dialogs take. A printer that is gone
/// leaves none, so the dialog starts with the default printer.
fn use_kept_page() {
    let Some(p) = KEPT.take() else { return };
    unsafe {
        let mut buf = [0u16; 512];
        let mut n = buf.len() as u32;
        let default = p.printer.is_empty();
        let name = if !default {
            wide(&p.printer)
        } else if GetDefaultPrinterW(buf.as_mut_ptr(), &mut n) != 0 {
            buf[..n as usize].to_vec()
        } else {
            return;
        };
        let mut h: PRINTER_HANDLE = std::mem::zeroed();
        if OpenPrinterW(name.as_ptr(), &mut h, std::ptr::null()) == 0 {
            return;
        }
        let null = std::ptr::null_mut();
        let size = DocumentPropertiesW(null, h, name.as_ptr(), null as _, null as _, 0);
        let mode = if size > 0 { GlobalAlloc(GHND, size as usize) } else { null };
        let dm = if mode.is_null() { std::ptr::null_mut() } else { GlobalLock(mode) as *mut DEVMODEW };
        let mut ok = false;
        if !dm.is_null() {
            if DocumentPropertiesW(null, h, name.as_ptr(), dm, null as _, DM_OUT_BUFFER) > 0 {
                apply_page(&mut *dm, &p);
                // The driver checks the values and fits its private part to them.
                ok = DocumentPropertiesW(null, h, name.as_ptr(), dm, dm, DM_IN_BUFFER | DM_OUT_BUFFER) > 0;
            }
            GlobalUnlock(mode);
        }
        ClosePrinter(h);
        if !ok {
            if !mode.is_null() {
                GlobalFree(mode);
            }
            return;
        }
        let head = std::mem::size_of::<DEVNAMES_HEAD>() / 2;
        let driver = wide("winspool");
        let names = GlobalAlloc(GHND, (head + driver.len() + name.len() + 1) * 2);
        let dn = if names.is_null() { std::ptr::null_mut() } else { GlobalLock(names) as *mut u16 };
        if !dn.is_null() {
            let device = head + driver.len();
            *(dn as *mut DEVNAMES_HEAD) = DEVNAMES_HEAD { driver: head as u16, device: device as u16, output: (device + name.len()) as u16, default: default as u16 };
            std::ptr::copy_nonoverlapping(driver.as_ptr(), dn.add(head), driver.len());
            std::ptr::copy_nonoverlapping(name.as_ptr(), dn.add(device), name.len());
            GlobalUnlock(names);
        }
        DEVMODE.with(|s| replace_global(s, mode));
        DEVNAMES.with(|s| replace_global(s, names));
    }
}

/// Returns new margins [left, top, right, bottom] if the user pressed OK.
pub fn page_setup(owner: HWND, margins: [i32; 4]) -> Option<[i32; 4]> {
    use_kept_page();
    unsafe {
        let mut psd: PAGESETUPDLGW = std::mem::zeroed();
        psd.lStructSize = std::mem::size_of::<PAGESETUPDLGW>() as u32;
        psd.hwndOwner = owner;
        psd.hDevMode = DEVMODE.get();
        psd.hDevNames = DEVNAMES.get();
        psd.Flags = PSD_INTHOUSANDTHSOFINCHES | PSD_MARGINS;
        psd.rtMargin = RECT { left: margins[0], top: margins[1], right: margins[2], bottom: margins[3] };
        if PageSetupDlgW(&mut psd) == 0 {
            discard_dialog_handles(psd.hDevMode, psd.hDevNames);
            return None;
        }
        adopt_handles(true, psd.hDevMode, psd.hDevNames);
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
    /// Settings › Tab width: columns (average character widths) between tab stops.
    pub tab_width: usize,
}

/// The DrawTextEx flags and tab length of the body text. DT_TABSTOP makes
/// DrawTextEx use `iTabLength` (without it the tab is always 8); it keeps
/// DT_NOPREFIX, so a `&` still prints (test `body_tabs_follow_the_tab_width`).
fn body_format(tab_width: usize) -> (u32, i32) {
    (DT_WORDBREAK | DT_EXPANDTABS | DT_TABSTOP | DT_NOPREFIX | DT_EDITCONTROL, tab_width.clamp(1, 64) as i32)
}

/// `ask` = show the Print dialog; otherwise the default printer (/P).
pub fn print(owner: HWND, job: &Job, ask: bool) -> Result<(), String> {
    if ask {
        use_kept_page();
    }
    unsafe {
        let mut pd: PRINTDLGW = std::mem::zeroed();
        pd.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
        pd.hwndOwner = owner;
        pd.hDevMode = DEVMODE.get();
        pd.hDevNames = DEVNAMES.get();
        pd.Flags = PD_RETURNDC | PD_NOPAGENUMS | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE;
        if !ask {
            // Silent /P print: no dialog, default printer. MSDN requires
            // hDevMode and hDevNames to be NULL when PD_RETURNDEFAULT is
            // set, or PrintDlgW fails with PDERR_RETDEFFAILURE. The saved
            // Page Setup handles therefore stay out of the dialog; handles
            // PrintDlgW allocates for the default printer are freed by
            // adopt_handles/discard_dialog_handles below.
            pd.Flags |= PD_RETURNDEFAULT;
            pd.hDevMode = std::ptr::null_mut();
            pd.hDevNames = std::ptr::null_mut();
        }
        if PrintDlgW(&mut pd) == 0 {
            discard_dialog_handles(pd.hDevMode, pd.hDevNames);
            return if CommDlgExtendedError() == 0 { Ok(()) } else { Err(crate::i18n::tr().print_no_printer.into()) };
        }
        adopt_handles(ask, pd.hDevMode, pd.hDevNames);
        let hdc = pd.hDC;
        if hdc.is_null() {
            return Err(crate::i18n::tr().print_cannot_open.into());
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
        return Err(crate::i18n::tr().print_margins.into());
    }

    let name = wide(job.title);
    let mut doc: DOCINFOW = std::mem::zeroed();
    doc.cbSize = std::mem::size_of::<DOCINFOW>() as i32;
    doc.lpszDocName = name.as_ptr();
    let mut result = Ok(());
    if StartDocW(hdc, &doc) <= 0 {
        result = Err(crate::i18n::tr().print_cannot_start.into());
    } else {
        let mut rest = job.text;
        let mut n = 1;
        loop {
            if StartPage(hdc) <= 0 {
                result = Err(crate::i18n::tr().print_failed.into());
                break;
            }
            let title: Vec<u16> = job.title.encode_utf16().collect();
            let mut h = header;
            DrawTextW(hdc, title.as_ptr(), title.len() as i32, &mut h, DT_CENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            let foot: Vec<u16> = format!("Page {n}").encode_utf16().collect();
            let mut f = footer;
            DrawTextW(hdc, foot.as_ptr(), foot.len() as i32, &mut f, DT_CENTER | DT_SINGLELINE | DT_NOPREFIX);
            let (flags, tab_len) = body_format(job.tab_width);
            let mut params = DRAWTEXTPARAMS { cbSize: std::mem::size_of::<DRAWTEXTPARAMS>() as u32, iTabLength: tab_len, ..std::mem::zeroed() };
            let mut body = page;
            if !rest.is_empty() {
                DrawTextExW(hdc, rest.as_ptr() as *mut u16, rest.len() as i32, &mut body, flags, &mut params as *mut DRAWTEXTPARAMS); // the API writes uiLengthDrawn
            }
            if EndPage(hdc) <= 0 {
                result = Err(crate::i18n::tr().print_failed.into());
                break;
            }
            let drawn = params.uiLengthDrawn as usize;
            if rest.is_empty() || drawn == 0 || drawn >= rest.len() {
                break;
            }
            rest = &rest[drawn..];
            n += 1;
        }
        if !end_job(hdc, result.is_ok()) && result.is_ok() {
            result = Err(crate::i18n::tr().print_failed.into());
        }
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
        return Err(crate::i18n::tr().print_no_image.into());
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
        return Err(crate::i18n::tr().print_no_pages.into());
    }
    let max_p = page_count.min(u16::MAX as u32) as u16;
    if ask {
        use_kept_page();
    }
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
            // Silent /P print: no dialog, default printer. MSDN requires
            // hDevMode and hDevNames to be NULL when PD_RETURNDEFAULT is
            // set, or PrintDlgW fails with PDERR_RETDEFFAILURE. The saved
            // Page Setup handles therefore stay out of the dialog; handles
            // PrintDlgW allocates for the default printer are freed by
            // adopt_handles/discard_dialog_handles below.
            pd.Flags |= PD_RETURNDEFAULT;
            pd.hDevMode = std::ptr::null_mut();
            pd.hDevNames = std::ptr::null_mut();
        }
        if PrintDlgW(&mut pd) == 0 {
            discard_dialog_handles(pd.hDevMode, pd.hDevNames);
            return if CommDlgExtendedError() == 0 {
                Ok(())
            } else {
                Err(crate::i18n::tr().print_no_printer.into())
            };
        }
        adopt_handles(ask, pd.hDevMode, pd.hDevNames);
        let hdc = pd.hDC;
        if hdc.is_null() {
            return Err(crate::i18n::tr().print_cannot_open.into());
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
            result = Err(crate::i18n::tr().print_cannot_start.into());
        } else {
            for p in from_page..=to_page {
                if StartPage(hdc) <= 0 {
                    result = Err(crate::i18n::tr().print_failed.into());
                    break;
                }
                if let Err(e) = render_page(p - 1, dpi_x, dpi_y, hdc, page_rect) {
                    // No EndPage: end_job aborts the job, so the partial
                    // page never reaches the printer.
                    result = Err(e);
                    break;
                }
                if EndPage(hdc) <= 0 {
                    result = Err(crate::i18n::tr().print_failed.into());
                    break;
                }
            }
            if !end_job(hdc, result.is_ok()) && result.is_ok() {
                result = Err(crate::i18n::tr().print_failed.into());
            }
        }
        DeleteDC(hdc);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Issue #123: the printed tab is Tab width average characters wide, and
    /// DT_TABSTOP does not lose DT_NOPREFIX.
    #[test]
    fn body_tabs_follow_the_tab_width() {
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let face = wide("Consolas");
            let font = CreateFontW(-15, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, 0, 0, face.as_ptr());
            let old = SelectObject(dc, font);
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            GetTextMetricsW(dc, &mut tm);
            let width = |s: &str, tab: usize| -> i32 {
                let t: Vec<u16> = s.encode_utf16().collect();
                let (flags, tab_len) = body_format(tab);
                let params = DRAWTEXTPARAMS { cbSize: std::mem::size_of::<DRAWTEXTPARAMS>() as u32, iTabLength: tab_len, ..std::mem::zeroed() };
                let mut r = RECT { left: 0, top: 0, right: 4000, bottom: 400 };
                DrawTextExW(dc, t.as_ptr() as *mut u16, t.len() as i32, &mut r, (flags & !DT_WORDBREAK) | DT_SINGLELINE | DT_CALCRECT, &params);
                r.right
            };
            let ch = width("X", 8);
            assert!(ch > 0);
            for tab in [2usize, 4, 8] {
                assert_eq!(width("\tX", tab), tab as i32 * tm.tmAveCharWidth + ch, "tab width {tab}");
            }
            assert_eq!(width("&&X", 4), 3 * ch, "DT_NOPREFIX kept: && is two characters");
            SelectObject(dc, old);
            DeleteObject(font);
            DeleteDC(dc);
        }
    }

    fn fake_handle(n: usize) -> HGLOBAL {
        n as HGLOBAL
    }

    #[test]
    fn replace_global_frees_only_the_replaced_handle() {
        let freed: RefCell<Vec<usize>> = RefCell::new(Vec::new());
        let mut free = |h: HGLOBAL| freed.borrow_mut().push(h as usize);
        let slot = Cell::new(std::ptr::null_mut());
        // null to h1: nothing to free.
        replace_global_with(&slot, fake_handle(1), &mut free);
        assert_eq!(slot.get(), fake_handle(1));
        assert!(freed.borrow().is_empty());
        // h1 to h1 (dialog returned the handle passed in): no double free.
        replace_global_with(&slot, fake_handle(1), &mut free);
        assert_eq!(slot.get(), fake_handle(1));
        assert!(freed.borrow().is_empty());
        // h1 to h2: the old handle is freed.
        replace_global_with(&slot, fake_handle(2), &mut free);
        assert_eq!(slot.get(), fake_handle(2));
        assert_eq!(&*freed.borrow(), &[1]);
        // h2 to null: the old handle is freed.
        replace_global_with(&slot, std::ptr::null_mut(), &mut free);
        assert!(slot.get().is_null());
        assert_eq!(&*freed.borrow(), &[1, 2]);
    }

    #[test]
    fn discard_returned_global_keeps_the_saved_handle() {
        let freed: RefCell<Vec<usize>> = RefCell::new(Vec::new());
        let mut free = |h: HGLOBAL| freed.borrow_mut().push(h as usize);
        // Same handle back: kept, not freed.
        discard_returned_global_with(fake_handle(1), fake_handle(1), &mut free);
        assert!(freed.borrow().is_empty());
        // A newly allocated handle on the /P path: freed, saved one kept.
        discard_returned_global_with(fake_handle(1), fake_handle(2), &mut free);
        assert_eq!(&*freed.borrow(), &[2]);
        // No handle returned: nothing freed.
        discard_returned_global_with(fake_handle(1), std::ptr::null_mut(), &mut free);
        assert_eq!(&*freed.borrow(), &[2]);
    }

    #[test]
    fn job_end_aborts_unfinished_jobs() {
        assert_eq!(job_end_decision(true), JobEnd::Commit);
        assert_eq!(job_end_decision(false), JobEnd::Abort);
    }

    #[test]
    fn fit_rect_preserves_aspect_and_centers() {
        // 1000x500 image inside 400x400 page -> 400x200 centered at y=100
        assert_eq!(fit_rect(1000, 500, 400, 400), (0, 100, 400, 200));
        // 500x1000 image inside 400x400 page -> 200x400 centered at x=100
        assert_eq!(fit_rect(500, 1000, 400, 400), (100, 0, 200, 400));
    }

    #[test]
    fn image_print_fits_the_page_in_both_directions_and_keeps_the_aspect() {
        // A 1920x1080 screenshot on A4 at 600 dpi (4960x7016 printable): full width, centered vertically.
        let (x, y, w, h) = fit_rect(1920, 1080, 4960, 7016);
        assert_eq!((x, w), (0, 4960));
        assert_eq!(h, 2790);
        assert_eq!(y, (7016 - 2790) / 2);
        // A small icon grows to the page (fit to page, not actual size).
        assert_eq!(fit_rect(16, 16, 4960, 7016), (0, 1028, 4960, 4960));
        // Landscape paper and a tall image: full height, centered horizontally.
        let (x, y, w, h) = fit_rect(1000, 3000, 7016, 4960);
        assert_eq!((y, h), (0, 4960));
        assert_eq!(w, 1653);
        assert_eq!(x, (7016 - 1653) / 2);
        // The aspect ratio holds within a pixel of rounding.
        assert!(((w as f64 / h as f64) - (1000.0 / 3000.0)).abs() < 0.001);
        // Nothing to fit: the whole page, never a zero rectangle.
        assert_eq!(fit_rect(0, 10, 100, 100), (0, 0, 100, 100));
        assert_eq!(fit_rect(10, 10, 0, 0), (0, 0, 1, 1));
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
