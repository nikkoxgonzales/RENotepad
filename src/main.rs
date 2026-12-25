//! RENotepad (RE:Notepad) by Nikko Gonzales: Windows 10 Notepad, reverse-engineered
//! and rebuilt in Rust, with the Windows 11 look. Dark by default.
#![windows_subsystem = "windows"]
// A big array in a window procedure is reserved on every (re-entrant) call; one
// 64 KB buffer in wnd_proc turned a short recursion into a stack overflow.
#![warn(clippy::large_stack_arrays)]

mod app;
mod arrows;
mod assoc;
mod bookmarks;
mod chrome;
mod closed_tabs;
mod commands;
mod complete;
mod content_dialog;
mod dialogs;
mod docx_view;
mod drag_picture;
mod dragdrop;
mod editorconfig;
mod encoding;
mod explorer;
mod file_search;
mod filedlg;
mod frontmatter;
mod gate;
mod gutter;
mod highlight;
mod i18n;
mod image_edit;
mod image_view;
mod ipc;
mod json;
mod jumplist;
mod lines;
mod markdown;
mod mdhtml;
mod ngram;
mod org;
mod outline;
mod pdf_edit;
mod pane_overlay;
mod pdf_view;
mod portable;
#[cfg(test)]
mod perf;
#[cfg(test)]
mod invariants;
#[cfg(test)]
mod test_dir;
mod preview;
mod print;
mod quick_open;
mod ribbon;
mod session;
mod settings;
mod setup;
mod smooth_list;
mod smooth_scroll;
mod split;
mod status;
mod syntax;
mod whitespace;
mod table_view;
mod text;
mod theme;
mod undo;
mod update;
mod vim;

use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows_sys::Win32::System::Environment::GetCommandLineW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, IsChild, IsDialogMessageW, TranslateAcceleratorW, TranslateMessage, MSG, SW_SHOWDEFAULT,
};

/// NUL-terminated UTF-16 for Win32.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// a * b / c, rounded, like Win32 MulDiv.
pub fn muldiv(a: i32, b: i32, c: i32) -> i32 {
    if c == 0 {
        return -1;
    }
    let p = a as i64 * b as i64;
    let half = (c as i64).abs() / 2;
    let r = if (p < 0) != (c < 0) { (p - half) / c as i64 } else { (p + half) / c as i64 };
    r as i32
}


fn main() {
    unsafe {
        CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
        // RENotepad-<version>-setup.exe is this exe: it installs or uninstalls itself.
        if let Some(code) = setup::dispatch() {
            CoUninitialize();
            std::process::exit(code);
        }
        let cmdline = {
            let p = GetCommandLineW();
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
        };
        let args = text::parse_args(&cmdline);
        if args.import_recent {
            let added = jumplist::import_notepad_recent();
            CoUninitialize();
            std::process::exit(added as i32);
        }
        if args.toggle_pin {
            let code = jumplist::toggle_pin(args.file.as_deref().unwrap_or("")).map_or(jumplist::FAILED, |t| t.code());
            CoUninitialize();
            std::process::exit(code as i32);
        }
        if args.list_pins {
            let code = jumplist::write_pinned(&mut std::io::stdout().lock());
            CoUninitialize();
            std::process::exit(code as i32);
        }
        if args.import_pins || args.pin {
            let result = if args.pin { jumplist::pin_file(args.file.as_deref().unwrap_or("")) } else { jumplist::import_notepad_pins() };
            let code = result.map_or(jumplist::FAILED, |t| t.code());
            CoUninitialize();
            std::process::exit(code as i32);
        }
        let startup_settings = settings::Settings::load();
        if ipc::should_forward(&args, startup_settings.open_in_existing_window, settings::is_test_mode()) {
            if let Some(target) = ipc::find_existing_window() {
                let payload = ipc::OpenFilesPayload {
                    force_ansi: args.force_ansi,
                    force_unicode: args.force_unicode,
                    paths: ipc::resolve_paths(&args.files),
                };
                if ipc::forward_to_existing(target, &payload) {
                    CoUninitialize();
                    return;
                }
            }
        }
        // Before any window: the taskbar button and jump list belong to this ID.
        jumplist::set_app_id();
        if app::create(SW_SHOWDEFAULT, &args, startup_settings).is_some() {
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                let a = app::app();
                let find = a.find_dlg;
                let taken = !find.is_null() && (msg.hwnd == find || IsChild(find, msg.hwnd) != 0)
                    && (app::find_key(find, &msg)
                        || TranslateAcceleratorW(a.hwnd, a.global_accel, &msg) != 0
                        || dialogs::check_mnemonic(find, &msg)
                        || IsDialogMessageW(find, &msg) != 0)
                    || TranslateAcceleratorW(a.hwnd, a.accel, &msg) != 0;
                if !taken {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                app::app().watch_settings();
            }
        }
        app::wait_shell_recent();
        CoUninitialize();
    }
}

/// COM on a test's own thread, as `main` starts it for the app. Hold it for the
/// whole test: `let _com = crate::TestCom::start();` before any COM object. It
/// ends COM only when its own start succeeded.
#[cfg(test)]
pub(crate) struct TestCom(bool);

#[cfg(test)]
impl TestCom {
    pub(crate) fn start() -> Self {
        let hr = unsafe { CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) };
        TestCom(hr >= 0)
    }
}

#[cfg(test)]
impl Drop for TestCom {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn muldiv_rounds_like_win32() {
        assert_eq!(super::muldiv(110, 96, 720), 15);
        assert_eq!(super::muldiv(110, 144, 720), 22);
        assert_eq!(super::muldiv(-7, 3, 2), -11);
    }
}
