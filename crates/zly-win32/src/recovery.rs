//! RAII `SafeRecoveryGuard` ensuring native taskbar (including Windows 11 `StuckRects3[8]`),
//! work area, AppBar, toast, and desktop icon state are always restored on normal exit,
//! emergency quit, panic, Ctrl+C, console close, Windows logoff, or system shutdown.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::System::Console::{
    CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT, SetConsoleCtrlHandler,
};
use windows::core::BOOL;

use crate::{ExplorerRestartReport, OsShellPolicyBackup, Win32Shell};

struct RecoveryInner {
    restore_taskbar: AtomicBool,
    orig_autohide: AtomicBool,
    autohide_saved: AtomicBool,
    orig_toasts_enabled: AtomicBool,
    toasts_saved: AtomicBool,
    orig_min_animate: AtomicBool,
    min_animate_saved: AtomicBool,
    os_policy_saved: AtomicBool,
    os_policy_modified: AtomicBool,
    orig_os_policy: Mutex<OsShellPolicyBackup>,
    appbar_hwnd: AtomicIsize,
    bottom_appbar_hwnd: AtomicIsize,
    orig_work_area: Mutex<Option<[i32; 4]>>,
    desktop_icons: Mutex<Vec<(String, i32, i32)>>,
}

impl RecoveryInner {
    fn restore_all(&self, allow_explorer_restart: bool) {
        let h = self.appbar_hwnd.swap(0, Ordering::AcqRel);
        if h != 0 {
            Win32Shell::unregister_appbar(h);
        }
        let bh = self.bottom_appbar_hwnd.swap(0, Ordering::AcqRel);
        if bh != 0 {
            Win32Shell::unregister_appbar(bh);
        }
        // Clear any temporary work-area override BEFORE restoring native taskbar so Explorer's
        // taskbar restoration sets the final, authoritative monitor work area!
        if let Ok(mut g) = self.orig_work_area.lock()
            && let Some([l, t, r, b]) = g.take()
        {
            Win32Shell::set_work_area(l, t, r, b);
        }
        if self.restore_taskbar.swap(false, Ordering::AcqRel) {
            let orig = if self.autohide_saved.swap(false, Ordering::AcqRel) {
                self.orig_autohide.load(Ordering::Acquire)
            } else {
                Win32Shell::read_taskbar_autohide_backup().unwrap_or(false)
            };
            Win32Shell::restore_native_taskbar_state(orig);
            Win32Shell::clear_taskbar_autohide_backup();
        }
        if self.toasts_saved.swap(false, Ordering::AcqRel) {
            Win32Shell::restore_native_windows_toast_host();
            Win32Shell::set_windows_toasts_enabled(
                self.orig_toasts_enabled.load(Ordering::Acquire),
            );
        }
        if self.min_animate_saved.swap(false, Ordering::AcqRel) {
            Win32Shell::set_min_animate(self.orig_min_animate.load(Ordering::Acquire));
        }
        if let Ok(mut ig) = self.desktop_icons.lock() {
            let saved = std::mem::take(&mut *ig);
            if !saved.is_empty() {
                let _ = Win32Shell::restore_desktop_icon_layout_settled(&saved, 450);
                Win32Shell::clear_desktop_icon_backup_file();
            }
        }
        // Restore Windows 11 Snap Bar & Precision Touchpad policy LAST (and refresh explorer.exe
        // once if anything changed) so twinui.dll reloads the exact original user configuration!
        if self.os_policy_saved.swap(false, Ordering::AcqRel) {
            let was_modified = self.os_policy_modified.swap(false, Ordering::AcqRel);
            let orig = self
                .orig_os_policy
                .lock()
                .map(|g| *g)
                .unwrap_or_default();
            let changed = Win32Shell::restore_os_shell_policy(orig);
            Win32Shell::clear_os_shell_policy_backup_file();
            if allow_explorer_restart && (changed || was_modified) {
                let _ = Win32Shell::restart_explorer_preserving_folders();
            }
        }
    }
}

static ACTIVE_RECOVERY: OnceLock<Mutex<Option<Arc<RecoveryInner>>>> = OnceLock::new();
static CTRL_HANDLER_INSTALLED: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn console_ctrl_recovery_handler(ctrl_type: u32) -> BOOL {
    if let Some(lock) = ACTIVE_RECOVERY.get()
        && let Ok(g) = lock.lock()
        && let Some(inner) = g.as_ref()
    {
        let allow_restart = ctrl_type != CTRL_LOGOFF_EVENT && ctrl_type != CTRL_SHUTDOWN_EVENT;
        inner.restore_all(allow_restart);
    }
    // Return FALSE so Windows proceeds with default termination/logoff/shutdown cleanly
    // AFTER Zly has already restored the native taskbar and work area!
    BOOL(0)
}

/// RAII safety guard guaranteeing native Windows restoration if the process exits, panics,
/// receives Ctrl+C/console close, or Windows logs off / shuts down.
pub struct SafeRecoveryGuard {
    inner: Arc<RecoveryInner>,
}

impl SafeRecoveryGuard {
    pub fn new(restore_taskbar: bool) -> Self {
        let inner = Arc::new(RecoveryInner {
            restore_taskbar: AtomicBool::new(restore_taskbar),
            orig_autohide: AtomicBool::new(false),
            autohide_saved: AtomicBool::new(false),
            orig_toasts_enabled: AtomicBool::new(true),
            toasts_saved: AtomicBool::new(false),
            orig_min_animate: AtomicBool::new(true),
            min_animate_saved: AtomicBool::new(false),
            os_policy_saved: AtomicBool::new(false),
            os_policy_modified: AtomicBool::new(false),
            orig_os_policy: Mutex::new(OsShellPolicyBackup::default()),
            appbar_hwnd: AtomicIsize::new(0),
            bottom_appbar_hwnd: AtomicIsize::new(0),
            orig_work_area: Mutex::new(None),
            desktop_icons: Mutex::new(Vec::new()),
        });

        let slot = ACTIVE_RECOVERY.get_or_init(|| Mutex::new(None));
        if let Ok(mut g) = slot.lock() {
            *g = Some(Arc::clone(&inner));
        }

        if !CTRL_HANDLER_INSTALLED.swap(true, Ordering::AcqRel) {
            unsafe {
                let _ = SetConsoleCtrlHandler(Some(console_ctrl_recovery_handler), true);
            }
        }

        let panic_inner = Arc::clone(&inner);
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // Persist crash diagnostics to `%LOCALAPPDATA%\Zly\last_panic.txt` for instant GUI debugging
            if let Ok(local) = std::env::var("LOCALAPPDATA") {
                let dir = std::path::PathBuf::from(local).join("Zly");
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join("last_panic.txt"), format!("{info}\n"));
            }
            panic_inner.restore_all(true);
            prev(info);
        }));

        Self { inner }
    }

    /// Stores the latest known-good Desktop icon layout inside `SafeRecoveryGuard` AND writes
    /// a crash-recovery backup file so panic, `Drop`, or hard termination can restore exact positions.
    pub fn save_desktop_icon_layout(&self, icons: Vec<(String, i32, i32)>) {
        if icons.is_empty() {
            return;
        }
        Win32Shell::write_desktop_icon_backup_file(&icons);
        if let Ok(mut g) = self.inner.desktop_icons.lock() {
            *g = icons;
        }
    }

    /// Marks Desktop icons as cleanly restored during normal shutdown so `Drop` doesn't repeat it.
    pub fn clear_saved_desktop_icons(&self) {
        if let Ok(mut g) = self.inner.desktop_icons.lock() {
            g.clear();
        }
        Win32Shell::clear_desktop_icon_backup_file();
    }

    /// Snapshots original Windows native toast popup state once before Zly silences duplicates.
    pub fn track_windows_toasts(&self) {
        if !self.inner.toasts_saved.swap(true, Ordering::AcqRel) {
            // Keep `NOC_GLOBAL_SETTING_TOASTS_ENABLED = 1` as restore default so Windows always
            // returns to normal toast delivery cleanly after Zly exits!
            self.inner.orig_toasts_enabled.store(true, Ordering::Release);
        }
    }

    /// Snapshots original Windows minimize/maximize animation flag once before Zly Quartz Genie takes over.
    pub fn track_min_animate(&self) {
        if !self.inner.min_animate_saved.swap(true, Ordering::AcqRel) {
            let orig = Win32Shell::get_min_animate();
            self.inner.orig_min_animate.store(orig, Ordering::Release);
        }
    }

    /// Restores original Windows minimize/maximize animation flag immediately.
    pub fn restore_min_animate_now(&self) {
        if self.inner.min_animate_saved.swap(false, Ordering::AcqRel) {
            Win32Shell::set_min_animate(self.inner.orig_min_animate.load(Ordering::Acquire));
        }
    }

    /// Restores original Windows native toast popup host & registry state immediately.
    pub fn restore_windows_toasts_now(&self) {
        Win32Shell::restore_native_windows_toast_host();
        if self.inner.toasts_saved.swap(false, Ordering::AcqRel) {
            Win32Shell::set_windows_toasts_enabled(
                self.inner.orig_toasts_enabled.load(Ordering::Acquire),
            );
        }
    }

    /// Snapshots the user's true pre-Zly Windows 11 Snap Bar & Precision Touchpad slide policy
    /// once per session (preferring any crash-recovery disk backup over live registry values so
    /// a prior hard crash NEVER overwrites the true original Windows settings!).
    pub fn track_os_shell_policy(&self) -> OsShellPolicyBackup {
        if !self.inner.os_policy_saved.swap(true, Ordering::AcqRel) {
            let orig = Win32Shell::read_os_shell_policy_backup_file()
                .unwrap_or_else(Win32Shell::read_live_os_shell_policy);
            Win32Shell::write_os_shell_policy_backup_file(orig);
            if let Ok(mut g) = self.inner.orig_os_policy.lock() {
                *g = orig;
            }
            orig
        } else {
            self.inner
                .orig_os_policy
                .lock()
                .map(|g| *g)
                .unwrap_or_default()
        }
    }

    /// Snapshots original policy once, writes HKCU diff if needed, and returns `true` ONLY when
    /// at least one registry value actually changed (meaning `explorer.exe` must be refreshed).
    pub fn prepare_os_shell_policy_change(
        &self,
        disable_snap_bar: bool,
        disable_touchpad_slides: bool,
    ) -> bool {
        let orig = self.track_os_shell_policy();
        let changed =
            Win32Shell::apply_os_shell_policy(disable_snap_bar, disable_touchpad_slides, orig);
        if changed {
            self.inner.os_policy_modified.store(true, Ordering::Release);
        }
        changed
    }

    /// Returns `true` if Zly modified Windows Snap Bar / Touchpad registry keys during this session.
    pub fn has_modified_os_shell_policy(&self) -> bool {
        self.inner.os_policy_saved.load(Ordering::Acquire)
            && self.inner.os_policy_modified.load(Ordering::Acquire)
    }

    /// Applies Zly's active Snap Bar & Precision Touchpad policy to HKCU Registry and performs
    /// a controlled `explorer.exe` restart ONLY if at least one registry value actually changed.
    pub fn apply_os_shell_policy_and_refresh(
        &self,
        disable_snap_bar: bool,
        disable_touchpad_slides: bool,
    ) -> Option<ExplorerRestartReport> {
        if self.prepare_os_shell_policy_change(disable_snap_bar, disable_touchpad_slides) {
            Some(Win32Shell::restart_explorer_preserving_folders())
        } else {
            None
        }
    }

    /// Restores the exact original pre-Zly Snap Bar & Precision Touchpad policy immediately
    /// and restarts `explorer.exe` once if any value changed (preserving open Explorer folders).
    pub fn restore_os_shell_policy_now(&self, restart_explorer: bool) -> Option<ExplorerRestartReport> {
        if !self.inner.os_policy_saved.swap(false, Ordering::AcqRel) {
            return None;
        }
        let was_modified = self.inner.os_policy_modified.swap(false, Ordering::AcqRel);
        let orig = self
            .inner
            .orig_os_policy
            .lock()
            .map(|g| *g)
            .unwrap_or_default();
        let changed = Win32Shell::restore_os_shell_policy(orig);
        Win32Shell::clear_os_shell_policy_backup_file();
        if restart_explorer && (changed || was_modified) {
            Some(Win32Shell::restart_explorer_preserving_folders())
        } else {
            None
        }
    }

    /// Arms the guard and snapshots the taskbar's TRUE pre-Zly auto-hide state once.
    /// If a prior unclean shutdown left `taskbar_state_backup.txt` on disk, trusts that persisted
    /// pre-Zly original state rather than Zly's own leftover `ABS_AUTOHIDE = true`!
    pub fn arm(&self) {
        if !self.inner.autohide_saved.swap(true, Ordering::AcqRel) {
            let was_autohide = Win32Shell::read_taskbar_autohide_backup()
                .unwrap_or_else(Win32Shell::get_taskbar_autohide);
            self.inner.orig_autohide.store(was_autohide, Ordering::Release);
            Win32Shell::write_taskbar_autohide_backup(was_autohide);
        }
        self.inner.restore_taskbar.store(true, Ordering::Release);
    }

    /// Restores the taskbar's exact original visibility, `ABM_SETSTATE`, and `StuckRects3[8]`
    /// state immediately, then clears the crash-recovery backup file.
    pub fn restore_taskbar_now(&self) {
        let orig = if self.inner.autohide_saved.swap(false, Ordering::AcqRel) {
            self.inner.orig_autohide.load(Ordering::Acquire)
        } else {
            Win32Shell::read_taskbar_autohide_backup().unwrap_or(false)
        };
        self.inner.restore_taskbar.store(false, Ordering::Release);
        Win32Shell::restore_native_taskbar_state(orig);
        Win32Shell::clear_taskbar_autohide_backup();
    }

    /// Saves the original Windows desktop work area once so exit/panic always restores it cleanly.
    pub fn save_original_work_area(&self, left: i32, top: i32, right: i32, bottom: i32) {
        if let Ok(mut g) = self.inner.orig_work_area.lock()
            && g.is_none()
        {
            *g = Some([left, top, right, bottom]);
        }
    }

    /// Restores the saved original Windows desktop work area immediately.
    pub fn restore_work_area_now(&self) {
        if let Ok(g) = self.inner.orig_work_area.lock()
            && let Some([l, t, r, b]) = *g
        {
            Win32Shell::set_work_area(l, t, r, b);
        }
    }

    /// Registers the Top Bar HWND so its AppBar desktop work-area reservation is always removed on exit/panic.
    pub fn track_appbar(&self, hwnd_raw: isize) {
        self.inner.appbar_hwnd.store(hwnd_raw, Ordering::Release);
    }

    /// Registers the Dock bottom AppBar HWND so it is always removed cleanly on exit/panic.
    pub fn track_bottom_appbar(&self, hwnd_raw: isize) {
        self.inner
            .bottom_appbar_hwnd
            .store(hwnd_raw, Ordering::Release);
    }
}

impl Drop for SafeRecoveryGuard {
    fn drop(&mut self) {
        self.inner.restore_all(true);
    }
}
