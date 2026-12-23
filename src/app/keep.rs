//! What the user chose reaches the store soon after the change, not only when the
//! window closes: a crash loses nothing, and a new window starts with it. The
//! store itself takes only the values that changed (`Settings::save`).

use super::*;

pub(super) const SETTINGS_TIMER: usize = 16;
/// Starts again at each change, so a zoom with the wheel is one write.
const SETTINGS_DELAY_MS: u32 = 500;

thread_local! {
    /// The settings after the last message.
    static SEEN: std::cell::RefCell<Option<Settings>> = const { std::cell::RefCell::new(None) };
}

impl App {
    /// After each message of the main loop: a changed setting starts the timer.
    /// One place for all of them, so a new switch cannot be forgotten.
    pub fn watch_settings(&mut self) {
        if self.explorer.take_folders_changed() {
            self.keep_open_folders();
        }
        SEEN.with_borrow_mut(|seen| {
            if seen.as_ref() == Some(&self.settings) {
                return;
            }
            if seen.replace(self.settings.clone()).is_some() {
                unsafe { SetTimer(self.hwnd, SETTINGS_TIMER, SETTINGS_DELAY_MS, None) };
            }
        });
    }

    pub(super) fn store_settings(&mut self) {
        unsafe { KillTimer(self.hwnd, SETTINGS_TIMER) };
        self.settings.save();
    }

    /// The open folders of the tree, then those that were open under other roots.
    fn keep_open_folders(&mut self) {
        const MAX: usize = 200;
        let Some(root) = self.explorer.root().map(std::path::Path::to_path_buf) else { return };
        let mut all = self.explorer.open_folders();
        all.extend(self.settings.open_folders.iter().filter(|p| explorer::rel_components(&root, std::path::Path::new(p)).is_none()).cloned());
        all.truncate(MAX);
        self.settings.open_folders = all;
    }
}
