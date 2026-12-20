//! OLE drag and drop. The main window is a drop target: files from File
//! Explorer or the desktop, files from the folder pane and tabs of this window.
//! The folder pane and the tab strip are drag sources. Both sides use the
//! shell's drag image helper, so a drag shows the half see-through picture of
//! File Explorer: the file icon and name under the pointer, and over this
//! window the label "Open here". The app (`app::drop_over`, `app::drop_apply`)
//! chooses the pane under the pointer and paints its outline.
//!
//! A tab drag carries only a private format: it opens nowhere but in this
//! window. A folder pane drag is a normal file drag (CF_HDROP and the shell's
//! formats) that allows copy and link, never move, so a drop on File Explorer
//! copies the file and the original stays where it is.

use std::cell::{Cell, RefCell};
use windows::core::{implement, Interface, Ref, Result, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, POINTL, SIZE};
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::System::Com::{CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT};
use windows::Win32::System::Ole::{
    IDropSource, IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    BHID_DataObject, CLSID_DragDropHelper, DragQueryFileW, IDragSourceHelper, IDragSourceHelper2, IDropTargetHelper, IShellItem, SHCreateDataObject, SHCreateItemFromParsingName, SHDoDragDrop,
    DROPDESCRIPTION, DROPIMAGETYPE, DROPIMAGE_INVALID, DROPIMAGE_LABEL, DROPIMAGE_NONE, DSH_ALLOWDROPDESCRIPTIONTEXT, HDROP, SHDRAGIMAGE,
};

/// What a drag carries, as this window reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    /// Files (CF_HDROP): from File Explorer, the desktop or the folder pane.
    Files(Vec<String>),
    /// Tab k of this window.
    Tab(usize),
}

fn format_id(name: &str) -> u16 {
    let w = crate::wide(name);
    unsafe { windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW(w.as_ptr()) as u16 }
}

fn tab_format() -> u16 {
    format_id("RENotepad.Tab")
}

fn hglobal_format(cf: u16) -> FORMATETC {
    FORMATETC { cfFormat: cf, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

/// The bytes of a tab drag: this process, this window, the tab.
pub fn encode_tab(pid: u32, hwnd: usize, tab: usize) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..4].copy_from_slice(&pid.to_le_bytes());
    b[4..8].copy_from_slice(&(tab as u32).to_le_bytes());
    b[8..].copy_from_slice(&(hwnd as u64).to_le_bytes());
    b
}

/// The tab of a tab drag, when it comes from this process and this window.
pub fn decode_tab(b: &[u8], pid: u32, hwnd: usize) -> Option<usize> {
    if b.len() < 16 {
        return None;
    }
    let p = u32::from_le_bytes(b[..4].try_into().ok()?);
    let t = u32::from_le_bytes(b[4..8].try_into().ok()?);
    let h = u64::from_le_bytes(b[8..16].try_into().ok()?);
    (p == pid && h == hwnd as u64).then_some(t as usize)
}

unsafe fn read_hglobal(data: &IDataObject, cf: u16) -> Option<Vec<u8>> {
    let mut m: STGMEDIUM = data.GetData(&hglobal_format(cf)).ok()?;
    let h = m.u.hGlobal;
    let p = GlobalLock(h) as *const u8;
    let out = (!p.is_null()).then(|| std::slice::from_raw_parts(p, GlobalSize(h)).to_vec());
    let _ = GlobalUnlock(h);
    ReleaseStgMedium(&mut m);
    out
}

unsafe fn read_files(data: &IDataObject) -> Option<Vec<String>> {
    let mut m: STGMEDIUM = data.GetData(&hglobal_format(CF_HDROP.0)).ok()?;
    let drop = HDROP(m.u.hGlobal.0);
    let n = DragQueryFileW(drop, u32::MAX, None);
    let mut out = Vec::new();
    for i in 0..n {
        let len = DragQueryFileW(drop, i, None) as usize;
        let mut buf = vec![0u16; len + 1];
        let got = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
        if got > 0 {
            out.push(String::from_utf16_lossy(&buf[..got]));
        }
    }
    ReleaseStgMedium(&mut m);
    (!out.is_empty()).then_some(out)
}

/// What `data` carries for window `hwnd`: a tab of this window first, else files.
unsafe fn read_payload(data: &IDataObject, hwnd: usize) -> Option<Payload> {
    let pid = windows_sys::Win32::System::Threading::GetCurrentProcessId();
    if let Some(t) = read_hglobal(data, tab_format()).and_then(|b| decode_tab(&b, pid, hwnd)) {
        return Some(Payload::Tab(t));
    }
    read_files(data).map(Payload::Files)
}

unsafe fn set_hglobal(data: &IDataObject, cf: u16, bytes: &[u8]) -> bool {
    let Ok(h) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len().max(1)) else { return false };
    let p = GlobalLock(h) as *mut u8;
    if p.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
    let _ = GlobalUnlock(h);
    let m = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: h }, pUnkForRelease: std::mem::ManuallyDrop::new(None) };
    // fRelease: the data object owns the memory from now on.
    data.SetData(&hglobal_format(cf), &m, true).is_ok()
}

/// The text next to the drag picture (Windows draws it under the picture).
unsafe fn describe(data: &IDataObject, kind: DROPIMAGETYPE, msg: &str) {
    let mut d: DROPDESCRIPTION = std::mem::zeroed();
    d.r#type = kind;
    let mut text = [0u16; 260];
    for (dst, src) in text.iter_mut().zip(msg.encode_utf16().take(259)) {
        *dst = src;
    }
    d.szMessage = text;
    let bytes = std::slice::from_raw_parts(&d as *const DROPDESCRIPTION as *const u8, std::mem::size_of::<DROPDESCRIPTION>());
    set_hglobal(data, format_id("DropDescription"), bytes);
}

fn hwnd_of(h: windows_sys::Win32::Foundation::HWND) -> HWND {
    HWND(h)
}

#[implement(IDropTarget)]
struct Target {
    hwnd: windows_sys::Win32::Foundation::HWND,
    helper: Option<IDropTargetHelper>,
    data: RefCell<Option<IDataObject>>,
    payload: RefCell<Option<Payload>>,
    /// The last drop description: on a target or not (None = not set yet).
    described: Cell<Option<bool>>,
}

impl Target {
    fn client(&self, pt: &POINTL) -> (i32, i32) {
        let mut p = windows_sys::Win32::Foundation::POINT { x: pt.x, y: pt.y };
        unsafe { windows_sys::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut p) };
        (p.x, p.y)
    }

    /// Choose the target under `pt`, show it, and answer the effect.
    fn over(&self, pt: &POINTL, allowed: DROPEFFECT) -> DROPEFFECT {
        let (x, y) = self.client(pt);
        let tab = matches!(*self.payload.borrow(), Some(Payload::Tab(_)));
        let has = self.payload.borrow().is_some();
        let on = has && crate::app::drop_over(x, y, tab);
        let effect = if !on {
            DROPEFFECT_NONE
        } else if allowed.0 & DROPEFFECT_COPY.0 != 0 {
            DROPEFFECT_COPY
        } else if allowed.0 & DROPEFFECT_LINK.0 != 0 {
            DROPEFFECT_LINK
        } else {
            // Never DROPEFFECT_MOVE: the source would delete its file.
            DROPEFFECT_NONE
        };
        let on = effect != DROPEFFECT_NONE;
        if self.described.get() != Some(on) {
            if let Some(d) = self.data.borrow().as_ref() {
                let label = crate::i18n::tr().drop_open_here;
                unsafe { describe(d, if on { DROPIMAGE_LABEL } else { DROPIMAGE_NONE }, if on { label } else { "" }) };
            }
            self.described.set(Some(on));
        }
        effect
    }

    fn end(&self) {
        if let Some(d) = self.data.borrow_mut().take() {
            unsafe { describe(&d, DROPIMAGE_INVALID, "") };
        }
        self.payload.borrow_mut().take();
        self.described.set(None);
        crate::app::drop_over_end();
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, pdataobj: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, pdweffect: *mut DROPEFFECT) -> Result<()> {
        let allowed = unsafe { *pdweffect };
        let data = pdataobj.ok()?;
        *self.payload.borrow_mut() = unsafe { read_payload(data, self.hwnd as usize) };
        *self.data.borrow_mut() = Some(data.clone());
        self.described.set(None);
        let effect = self.over(pt, allowed);
        unsafe { *pdweffect = effect };
        if let Some(h) = &self.helper {
            unsafe {
                let _ = h.DragEnter(hwnd_of(self.hwnd), data, &POINT { x: pt.x, y: pt.y }, effect);
            }
        }
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, pdweffect: *mut DROPEFFECT) -> Result<()> {
        let allowed = unsafe { *pdweffect };
        let effect = self.over(pt, allowed);
        unsafe { *pdweffect = effect };
        if let Some(h) = &self.helper {
            unsafe {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, effect);
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if let Some(h) = &self.helper {
            unsafe {
                let _ = h.DragLeave();
            }
        }
        self.end();
        Ok(())
    }

    fn Drop(&self, pdataobj: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, pdweffect: *mut DROPEFFECT) -> Result<()> {
        let allowed = unsafe { *pdweffect };
        let effect = self.over(pt, allowed);
        let (x, y) = self.client(pt);
        let payload = self.payload.borrow_mut().take();
        if let (Some(h), Ok(data)) = (&self.helper, pdataobj.ok()) {
            unsafe {
                let _ = h.Drop(data, &POINT { x: pt.x, y: pt.y }, effect);
            }
        }
        self.end();
        // No target: DROPEFFECT_NONE, and the picture goes back to the source.
        let done = effect != DROPEFFECT_NONE && payload.is_some_and(|p| crate::app::drop_apply(x, y, p));
        unsafe { *pdweffect = if done { effect } else { DROPEFFECT_NONE } };
        Ok(())
    }
}

/// Make `hwnd` an OLE drop target. False when OLE refuses: WM_DROPFILES
/// (DragAcceptFiles) stays the way in for files, as before.
pub fn register(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    unsafe {
        if OleInitialize(None).is_err() {
            return false;
        }
        let helper: Option<IDropTargetHelper> = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { hwnd, helper, data: RefCell::new(None), payload: RefCell::new(None), described: Cell::new(None) }.into();
        RegisterDragDrop(hwnd_of(hwnd), &t).is_ok()
    }
}

/// Undo `register` (WM_DESTROY).
pub fn revoke(hwnd: windows_sys::Win32::Foundation::HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd_of(hwnd));
    }
}

/// A child window that registered its own drop target (RichEdit does) would
/// keep drops from the main window: take that registration away.
pub fn unregister_child(hwnd: windows_sys::Win32::Foundation::HWND) {
    if !hwnd.is_null() {
        revoke(hwnd);
    }
}

/// Drag file `path` out of the folder pane, with its picture. Runs the OLE
/// drag loop and returns when the drop is done or cancelled. False when the
/// drag could not start (no shell data object for the file): the caller
/// falls back to the old capture drag.
pub fn drag_file(hwnd: windows_sys::Win32::Foundation::HWND, path: &std::path::Path, dpi: u32) -> bool {
    unsafe {
        let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(path.as_os_str()), None) else { return false };
        let Ok(data) = item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) else { return false };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        run(hwnd, &data, &path.to_string_lossy(), &name, dpi, DROPEFFECT_COPY | DROPEFFECT_LINK);
        true
    }
}

/// Drag tab `tab` (named `name`; `icon_of` gives its icon by extension)
/// out of the tab strip. It opens only in this window.
pub fn drag_tab(hwnd: windows_sys::Win32::Foundation::HWND, tab: usize, name: &str, icon_of: &str, dpi: u32) -> bool {
    unsafe {
        let made: Result<IDataObject> = SHCreateDataObject(None, None, None::<&IDataObject>);
        let Ok(data) = made else { return false };
        let pid = windows_sys::Win32::System::Threading::GetCurrentProcessId();
        if !set_hglobal(&data, tab_format(), &encode_tab(pid, hwnd as usize, tab)) {
            return false;
        }
        run(hwnd, &data, icon_of, name, dpi, DROPEFFECT_COPY);
        true
    }
}

unsafe fn run(hwnd: windows_sys::Win32::Foundation::HWND, data: &IDataObject, icon_of: &str, name: &str, dpi: u32, effects: DROPEFFECT) {
    if let Ok(helper) = CoCreateInstance::<_, IDragSourceHelper>(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) {
        if let Ok(h2) = helper.cast::<IDragSourceHelper2>() {
            let _ = h2.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32);
        }
        if let Some((bmp, w, h, off)) = crate::drag_picture::render(icon_of, name, dpi) {
            let shdi = SHDRAGIMAGE {
                sizeDragImage: SIZE { cx: w, cy: h },
                ptOffset: POINT { x: off.0, y: off.1 },
                hbmpDragImage: HBITMAP(bmp),
                crColorKey: COLORREF(0xFFFF_FFFF),
            };
            // On success the helper owns the bitmap.
            if helper.InitializeFromBitmap(&shdi, data).is_err() {
                windows_sys::Win32::Graphics::Gdi::DeleteObject(bmp);
            }
        }
    }
    let _ = SHDoDragDrop(Some(hwnd_of(hwnd)), data, None::<&IDropSource>, effects);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_drag_opens_only_in_its_own_window() {
        let b = encode_tab(42, 0x1234_5678, 3);
        assert_eq!(decode_tab(&b, 42, 0x1234_5678), Some(3));
        assert_eq!(decode_tab(&b, 43, 0x1234_5678), None, "another process");
        assert_eq!(decode_tab(&b, 42, 0x1234_5679), None, "another window of this process");
        assert_eq!(decode_tab(&b[..15], 42, 0x1234_5678), None, "short data");
    }
}
