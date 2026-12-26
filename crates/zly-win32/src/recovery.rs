//! RAII `SafeRecoveryGuard` ensuring native taskbar, work area, AppBar, and toast state are
//! always restored on normal exit, emergency quit, or unexpected panic.

use crate::Win32Shell;

/// RAII safety guard guaranteeing native Windows restoration if the process exits or panics.
pub struct SafeRecoveryGuard {
    restore_taskbar: std::sync::Arc<std::sync::atomic::AtomicBool>,
    orig_autohide: std::sync::Arc<std::sync::atomic::AtomicBool>,
    autohide_saved: std::sync::Arc<std::sync::atomic::AtomicBool>,
    orig_win_arranging: std::sync::Arc<std::sync::atomic::AtomicBool>,
    win_arranging_saved: std::sync::Arc<std::sync::atomic::AtomicBool>,
    orig_toasts_enabled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    toasts_saved: std::sync::Arc<std::sync::atomic::AtomicBool>,
    orig_min_animate: std::sync::Arc<std::sync::atomic::AtomicBool>,
    min_animate_saved: std::sync::Arc<std::sync::atomic::AtomicBool>,
    appbar_hwnd: std::sync::Arc<std::sync::atomic::AtomicIsize>,
    bottom_appbar_hwnd: std::sync::Arc<std::sync::atomic::AtomicIsize>,
    orig_work_area: std::sync::Arc<std::sync::Mutex<Option<[i32; 4]>>>,
    desktop_icons: std::sync::Arc<std::sync::Mutex<Vec<(String, i32, i32)>>>,
}

impl SafeRecoveryGuard {
    pub fn new(restore_taskbar: bool) -> Self {
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(restore_taskbar));
        let orig_ah = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ah_saved = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let orig_wa_snap = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let wa_snap_saved = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let orig_toasts = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let toasts_sv = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let orig_min_anim = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let min_anim_sv = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ab_hwnd = std::sync::Arc::new(std::sync::atomic::AtomicIsize::new(0));
        let bot_ab_hwnd = std::sync::Arc::new(std::sync::atomic::AtomicIsize::new(0));
        let orig_wa: std::sync::Arc<std::sync::Mutex<Option<[i32; 4]>>> =
            std::sync::Arc::new(std::sync::Mutex::new(None));
        let desk_icons: std::sync::Arc<std::sync::Mutex<Vec<(String, i32, i32)>>> =
            std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let panic_flag = std::sync::Arc::clone(&flag);
        let panic_ah = std::sync::Arc::clone(&orig_ah);
        let panic_ah_saved = std::sync::Arc::clone(&ah_saved);
        let panic_snap = std::sync::Arc::clone(&orig_wa_snap);
        let panic_snap_saved = std::sync::Arc::clone(&wa_snap_saved);
        let panic_toasts = std::sync::Arc::clone(&orig_toasts);
        let panic_toasts_saved = std::sync::Arc::clone(&toasts_sv);
        let panic_min_anim = std::sync::Arc::clone(&orig_min_anim);
        let panic_min_anim_saved = std::sync::Arc::clone(&min_anim_sv);
        let panic_ab = std::sync::Arc::clone(&ab_hwnd);
        let panic_bot_ab = std::sync::Arc::clone(&bot_ab_hwnd);
        let panic_wa = std::sync::Arc::clone(&orig_wa);
        let panic_icons = std::sync::Arc::clone(&desk_icons);
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // Persist crash diagnostics to `%LOCALAPPDATA%\Zly\last_panic.txt` for instant GUI debugging
            if let Ok(local) = std::env::var("LOCALAPPDATA") {
                let dir = std::path::PathBuf::from(local).join("Zly");
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join("last_panic.txt"), format!("{info}\n"));
            }
            let h = panic_ab.swap(0, std::sync::atomic::Ordering::AcqRel);
            if h != 0 {
                Win32Shell::unregister_appbar(h);
            }
            let bh = panic_bot_ab.swap(0, std::sync::atomic::Ordering::AcqRel);
            if bh != 0 {
                Win32Shell::unregister_appbar(bh);
            }
            if panic_flag.load(std::sync::atomic::Ordering::Acquire) {
                if panic_ah_saved.load(std::sync::atomic::Ordering::Acquire) {
                    Win32Shell::set_taskbar_autohide(
                        panic_ah.load(std::sync::atomic::Ordering::Acquire),
                    );
                }
                Win32Shell::set_native_taskbar_visible(true);
            }
            if panic_snap_saved.load(std::sync::atomic::Ordering::Acquire) {
                Win32Shell::set_win_arranging(
                    panic_snap.load(std::sync::atomic::Ordering::Acquire),
                );
            }
            if panic_toasts_saved.load(std::sync::atomic::Ordering::Acquire) {
                Win32Shell::restore_native_windows_toast_host();
                Win32Shell::set_windows_toasts_enabled(
                    panic_toasts.load(std::sync::atomic::Ordering::Acquire),
                );
            }
            if panic_min_anim_saved.load(std::sync::atomic::Ordering::Acquire) {
                Win32Shell::set_min_animate(
                    panic_min_anim.load(std::sync::atomic::Ordering::Acquire),
                );
            }
            if let Ok(mut g) = panic_wa.lock()
                && let Some([l, t, r, b]) = g.take()
            {
                Win32Shell::set_work_area(l, t, r, b);
            }
            if let Ok(mut ig) = panic_icons.lock() {
                let saved = std::mem::take(&mut *ig);
                if !saved.is_empty() {
                    let _ = Win32Shell::restore_desktop_icon_layout_settled(&saved, 450);
                }
            }
            prev(info);
        }));
        Self {
            restore_taskbar: flag,
            orig_autohide: orig_ah,
            autohide_saved: ah_saved,
            orig_win_arranging: orig_wa_snap,
            win_arranging_saved: wa_snap_saved,
            orig_toasts_enabled: orig_toasts,
            toasts_saved: toasts_sv,
            orig_min_animate: orig_min_anim,
            min_animate_saved: min_anim_sv,
            appbar_hwnd: ab_hwnd,
            bottom_appbar_hwnd: bot_ab_hwnd,
            orig_work_area: orig_wa,
            desktop_icons: desk_icons,
        }
    }

    /// Stores the latest known-good Desktop icon layout inside `SafeRecoveryGuard` AND writes
    /// a crash-recovery backup file so panic, `Drop`, or hard termination can restore exact positions.
    pub fn save_desktop_icon_layout(&self, icons: Vec<(String, i32, i32)>) {
        if icons.is_empty() {
            return;
        }
        Win32Shell::write_desktop_icon_backup_file(&icons);
        if let Ok(mut g) = self.desktop_icons.lock() {
            *g = icons;
        }
    }

    /// Marks Desktop icons as cleanly restored during normal shutdown so `Drop` doesn't repeat it.
    pub fn clear_saved_desktop_icons(&self) {
        if let Ok(mut g) = self.desktop_icons.lock() {
            g.clear();
        }
        Win32Shell::clear_desktop_icon_backup_file();
    }

    /// Snapshots original Windows native toast popup state once before Zly silences duplicates.
    pub fn track_windows_toasts(&self) {
        if !self
            .toasts_saved
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            // Keep `NOC_GLOBAL_SETTING_TOASTS_ENABLED = 1` as restore default so Windows always
            // returns to normal toast delivery cleanly after Zly exits!
            self.orig_toasts_enabled
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }

    /// Snapshots original Windows minimize/maximize animation flag once before Zly Quartz Genie takes over.
    pub fn track_min_animate(&self) {
        if !self
            .min_animate_saved
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            let orig = Win32Shell::get_min_animate();
            self.orig_min_animate
                .store(orig, std::sync::atomic::Ordering::Release);
        }
    }

    /// Restores original Windows minimize/maximize animation flag immediately.
    pub fn restore_min_animate_now(&self) {
        if self
            .min_animate_saved
            .load(std::sync::atomic::Ordering::Acquire)
        {
            Win32Shell::set_min_animate(
                self.orig_min_animate
                    .load(std::sync::atomic::Ordering::Acquire),
            );
        }
    }

    /// Restores original Windows native toast popup host & registry state immediately.
    pub fn restore_windows_toasts_now(&self) {
        Win32Shell::restore_native_windows_toast_host();
        if self
            .toasts_saved
            .load(std::sync::atomic::Ordering::Acquire)
        {
            Win32Shell::set_windows_toasts_enabled(
                self.orig_toasts_enabled
                    .load(std::sync::atomic::Ordering::Acquire),
            );
        }
    }

    /// Snapshots original Windows Snap/Arranging state once before Zly blocks the top Snap Bar.
    pub fn track_win_arranging(&self) {
        if !self
            .win_arranging_saved
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            let orig = Win32Shell::get_win_arranging();
            self.orig_win_arranging
                .store(orig, std::sync::atomic::Ordering::Release);
        }
    }

    /// Restores the original Windows Snap/Arranging state immediately.
    pub fn restore_win_arranging_now(&self) {
        if self
            .win_arranging_saved
            .load(std::sync::atomic::Ordering::Acquire)
        {
            Win32Shell::set_win_arranging(
                self.orig_win_arranging
                    .load(std::sync::atomic::Ordering::Acquire),
            );
        }
    }

    /// Arms the guard and snapshots the taskbar's original autohide state once.
    pub fn arm(&self) {
        if !self
            .autohide_saved
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            let was_autohide = Win32Shell::get_taskbar_autohide();
            self.orig_autohide
                .store(was_autohide, std::sync::atomic::Ordering::Release);
        }
        self.restore_taskbar
            .store(true, std::sync::atomic::Ordering::Release);
    }

    /// Restores the taskbar's original autohide state & visibility immediately.
    pub fn restore_taskbar_now(&self) {
        if self
            .autohide_saved
            .load(std::sync::atomic::Ordering::Acquire)
        {
            Win32Shell::set_taskbar_autohide(
                self.orig_autohide.load(std::sync::atomic::Ordering::Acquire),
            );
        }
        Win32Shell::set_native_taskbar_visible(true);
    }

    /// Saves the original Windows desktop work area once so exit/panic always restores it cleanly.
    pub fn save_original_work_area(&self, left: i32, top: i32, right: i32, bottom: i32) {
        if let Ok(mut g) = self.orig_work_area.lock()
            && g.is_none()
        {
            *g = Some([left, top, right, bottom]);
        }
    }

    /// Restores the saved original Windows desktop work area immediately.
    pub fn restore_work_area_now(&self) {
        if let Ok(g) = self.orig_work_area.lock()
            && let Some([l, t, r, b]) = *g
        {
            Win32Shell::set_work_area(l, t, r, b);
        }
    }

    /// Registers the Top Bar HWND so its AppBar desktop work-area reservation is always removed on exit/panic.
    pub fn track_appbar(&self, hwnd_raw: isize) {
        self.appbar_hwnd
            .store(hwnd_raw, std::sync::atomic::Ordering::Release);
    }

    /// Registers the Dock bottom AppBar HWND so it is always removed cleanly on exit/panic.
    pub fn track_bottom_appbar(&self, hwnd_raw: isize) {
        self.bottom_appbar_hwnd
            .store(hwnd_raw, std::sync::atomic::Ordering::Release);
    }
}

impl Drop for SafeRecoveryGuard {
    fn drop(&mut self) {
        let h = self.appbar_hwnd.swap(0, std::sync::atomic::Ordering::AcqRel);
        if h != 0 {
            Win32Shell::unregister_appbar(h);
        }
        let bh = self.bottom_appbar_hwnd.swap(0, std::sync::atomic::Ordering::AcqRel);
        if bh != 0 {
            Win32Shell::unregister_appbar(bh);
        }
        if self.restore_taskbar.load(std::sync::atomic::Ordering::Acquire) {
            self.restore_taskbar_now();
        }
        self.restore_win_arranging_now();
        self.restore_windows_toasts_now();
        self.restore_min_animate_now();
        if let Ok(mut g) = self.orig_work_area.lock()
            && let Some([l, t, r, b]) = g.take()
        {
            Win32Shell::set_work_area(l, t, r, b);
        }
        if let Ok(mut ig) = self.desktop_icons.lock() {
            let saved = std::mem::take(&mut *ig);
            if !saved.is_empty() {
                let _ = Win32Shell::restore_desktop_icon_layout_settled(&saved, 450);
                Win32Shell::clear_desktop_icon_backup_file();
            }
        }
    }
}

