//! Open / Save As: the Vista file dialog with Notepad's "Encoding" combo.
//! (Win10 Notepad gets the same UI via GetSaveFileName + a template that comdlg
//! auto-upgrades; IFileDialogCustomize is the documented way to get there.)

use crate::encoding::Encoding;
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileDialog, IFileDialogCustomize, IFileOpenDialog, IFileSaveDialog, IShellItem,
    SHCreateItemFromParsingName, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    SIGDN_FILESYSPATH,
};

const COMBO: u32 = 1;
const GROUP: u32 = 2;
/// Open dialog: item 0 = Auto-Detect, then each encoding at index + 1.
const AUTO: u32 = 0;

pub struct Picked {
    pub path: String,
    /// None = auto-detect (open only).
    pub encoding: Option<Encoding>,
}

pub fn open(owner: *mut core::ffi::c_void, current: Option<&str>) -> Option<Picked> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
        let base: IFileDialog = dlg.cast().ok()?;
        prepare(&base, current, false)?;
        let cust: IFileDialogCustomize = dlg.cast().ok()?;
        cust.StartVisualGroup(GROUP, &HSTRING::from(crate::i18n::tr().dlg_encoding)).ok()?;
        cust.AddComboBox(COMBO).ok()?;
        cust.AddControlItem(COMBO, AUTO, &HSTRING::from(crate::i18n::tr().enc_auto_detect)).ok()?;
        for e in Encoding::ALL {
            cust.AddControlItem(COMBO, e.to_index() + 1, &HSTRING::from(e.label())).ok()?;
        }
        cust.SetSelectedControlItem(COMBO, AUTO).ok()?;
        cust.EndVisualGroup().ok()?;
        dlg.Show(Some(HWND(owner))).ok()?;
        let path = result_path(&dlg.GetResult().ok()?)?;
        let sel = cust.GetSelectedControlItem(COMBO).unwrap_or(AUTO);
        let encoding = if sel == AUTO { None } else { Encoding::from_index(sel - 1) };
        Some(Picked { path, encoding })
    }
}

pub fn save_as(owner: *mut core::ffi::c_void, current: Option<&str>, enc: Encoding) -> Option<Picked> {
    unsafe {
        let dlg: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
        let base: IFileDialog = dlg.cast().ok()?;
        prepare(&base, current, true)?;
        let cust: IFileDialogCustomize = dlg.cast().ok()?;
        cust.StartVisualGroup(GROUP, &HSTRING::from(crate::i18n::tr().dlg_encoding)).ok()?;
        cust.AddComboBox(COMBO).ok()?;
        for e in Encoding::ALL {
            cust.AddControlItem(COMBO, e.to_index(), &HSTRING::from(e.label())).ok()?;
        }
        cust.SetSelectedControlItem(COMBO, enc.to_index()).ok()?;
        cust.EndVisualGroup().ok()?;
        dlg.Show(Some(HWND(owner))).ok()?;
        let path = result_path(&dlg.GetResult().ok()?)?;
        let sel = cust.GetSelectedControlItem(COMBO).ok().and_then(Encoding::from_index).unwrap_or(enc);
        Some(Picked { path, encoding: Some(sel) })
    }
}

/// File › Open folder: the folder picker, starting in `start` when it exists.
/// Save As dialog for PDF documents (PDF filter, default .pdf extension, no Encoding combo).
pub fn save_pdf_as(owner: *mut core::ffi::c_void, current: Option<&str>) -> Option<String> {
    unsafe {
        let dlg: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
        let base: IFileDialog = dlg.cast().ok()?;
        let pdf_name = HSTRING::from(format!("{} (*.pdf)", crate::i18n::tr().filter_pdf));
        let pdf_spec = HSTRING::from("*.pdf");
        let all_name = HSTRING::from(format!("{} (*.*)", crate::i18n::tr().filter_all));
        let all_spec = HSTRING::from("*.*");
        let specs = [
            COMDLG_FILTERSPEC { pszName: PCWSTR(pdf_name.as_ptr()), pszSpec: PCWSTR(pdf_spec.as_ptr()) },
            COMDLG_FILTERSPEC { pszName: PCWSTR(all_name.as_ptr()), pszSpec: PCWSTR(all_spec.as_ptr()) },
        ];
        base.SetFileTypes(&specs).ok()?;
        base.SetFileTypeIndex(1).ok()?;
        base.SetDefaultExtension(&HSTRING::from("pdf")).ok()?;
        if let Some(path) = current {
            let p = std::path::Path::new(path);
            if let Some(dir) = p.parent().filter(|d| d.is_dir()) {
                if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir.as_os_str()), None) {
                    let _ = base.SetFolder(&item);
                }
            }
            if let Some(name) = p.file_name() {
                let _ = base.SetFileName(&HSTRING::from(name));
            }
        }
        dlg.Show(Some(HWND(owner))).ok()?;
        result_path(&dlg.GetResult().ok()?)
    }
}

/// Save As for an edited image: PNG, JPEG or BMP. A file in another format
/// (SVG, GIF, WebP...) is offered as a PNG next to it, so its source stays.
pub fn save_image_as(owner: *mut core::ffi::c_void, current: Option<&str>) -> Option<String> {
    unsafe {
        let dlg: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
        let base: IFileDialog = dlg.cast().ok()?;
        let names = [
            (HSTRING::from("PNG (*.png)"), HSTRING::from("*.png"), "png"),
            (HSTRING::from("JPEG (*.jpg;*.jpeg)"), HSTRING::from("*.jpg;*.jpeg;*.jfif"), "jpg"),
            (HSTRING::from(format!("{} (*.bmp)", crate::i18n::tr().filter_bmp)), HSTRING::from("*.bmp;*.dib"), "bmp"),
        ];
        let specs: Vec<COMDLG_FILTERSPEC> = names.iter().map(|(n, s, _)| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(s.as_ptr()) }).collect();
        base.SetFileTypes(&specs).ok()?;
        let fmt = current.and_then(crate::image_edit::format_for_path);
        let idx = match fmt {
            Some(crate::image_edit::SaveFormat::Jpeg) => 2,
            Some(crate::image_edit::SaveFormat::Bmp) => 3,
            _ => 1,
        };
        base.SetFileTypeIndex(idx).ok()?;
        base.SetDefaultExtension(&HSTRING::from(names[idx as usize - 1].2)).ok()?;
        if let Some(path) = current {
            let p = std::path::Path::new(path);
            if let Some(dir) = p.parent().filter(|d| d.is_dir()) {
                if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir.as_os_str()), None) {
                    let _ = base.SetFolder(&item);
                }
            }
            let name = if fmt.is_some() { p.file_name().map(|n| n.to_os_string()) } else { p.file_stem().map(|s| { let mut s = s.to_os_string(); s.push(".png"); s }) };
            if let Some(name) = name {
                let _ = base.SetFileName(&HSTRING::from(name));
            }
        }
        dlg.Show(Some(HWND(owner))).ok()?;
        let mut path = result_path(&dlg.GetResult().ok()?)?;
        if crate::image_edit::format_for_path(&path).is_none() {
            let ext = names[(base.GetFileTypeIndex().unwrap_or(1).clamp(1, 3) - 1) as usize].2;
            path.push('.');
            path.push_str(ext);
        }
        Some(path)
    }
}

pub fn pick_folder(owner: *mut core::ffi::c_void, start: Option<&std::path::Path>) -> Option<String> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
        if let Some(dir) = start.filter(|d| d.is_dir()) {
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir.as_os_str()), None) {
                let _ = dlg.SetFolder(&item);
            }
        }
        dlg.Show(Some(HWND(owner))).ok()?;
        result_path(&dlg.GetResult().ok()?)
    }
}

/// Filters "Text Documents (*.txt)" / "All Files (*.*)", default extension .txt,
/// starting in the current file's folder.
unsafe fn prepare(dlg: &IFileDialog, current: Option<&str>, saving: bool) -> Option<()> {
    let txt_name = HSTRING::from(format!("{} (*.txt)", crate::i18n::tr().filter_txt));
    let txt_spec = HSTRING::from("*.txt");
    let all_name = HSTRING::from(format!("{} (*.*)", crate::i18n::tr().filter_all));
    let all_spec = HSTRING::from("*.*");
    let specs = [
        COMDLG_FILTERSPEC { pszName: PCWSTR(txt_name.as_ptr()), pszSpec: PCWSTR(txt_spec.as_ptr()) },
        COMDLG_FILTERSPEC { pszName: PCWSTR(all_name.as_ptr()), pszSpec: PCWSTR(all_spec.as_ptr()) },
    ];
    dlg.SetFileTypes(&specs).ok()?;
    dlg.SetFileTypeIndex(1).ok()?;
    dlg.SetDefaultExtension(&HSTRING::from("txt")).ok()?;
    match current {
        Some(path) => {
            let p = std::path::Path::new(path);
            if let Some(dir) = p.parent().filter(|d| d.is_dir()) {
                if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir.as_os_str()), None) {
                    let _ = dlg.SetFolder(&item);
                }
            }
            if let Some(name) = p.file_name() {
                let _ = dlg.SetFileName(&HSTRING::from(name));
            }
        }
        None if saving => {
            let _ = dlg.SetFileName(&HSTRING::from("*.txt"));
        }
        None => {}
    }
    Some(())
}

unsafe fn result_path(item: &IShellItem) -> Option<String> {
    let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}
