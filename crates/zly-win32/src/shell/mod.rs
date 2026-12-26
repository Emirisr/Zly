//! Official Ring-3 Windows 11 Desktop Shell APIs for Zly.

use std::path::PathBuf;

mod app_icons;
mod desktop;
mod hooks;
mod taskbar;
mod wm;
mod wpn;

pub use hooks::{DesktopRightClickHook, GlobalMinimizeHook};
pub use wpn::WpnNotificationWatcher;

pub(self) use app_icons::{friendly_app_name_from_path, friendly_app_name_from_primary_id, friendly_uwp_name, is_aumid_char, resolve_icon_key_for_app};
pub(self) use wm::{query_window_exe_path, window_class_name, window_title};
#[cfg(test)]
use wpn::{extract_toast_xmls_from_bytes, parse_toast_xml};

/// Information about a live top-level user application window on Windows 11.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningAppInfo {
    pub hwnd: isize,
    pub title: String,
    pub exe_path: String,
    /// Icon lookup key: `shell:AppsFolder\<AUMID>` for Store/UWP/MSIX apps (WhatsApp, Snipping Tool, etc.)
    /// or `exe_path` for classic Win32 apps — guarantees crisp 256x256 native icons for EVERY app!
    pub icon_key: String,
    pub app_name: String,
    pub is_minimized: bool,
    pub is_focused: bool,
}

/// What sits right under the cursor when the user right-clicks on the Windows Desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopHitTarget {
    EmptyDesktop,
    RecycleBin {
        name: String,
    },
    FileOrFolder {
        name: String,
        path: PathBuf,
        is_dir: bool,
    },
    MultipleItems {
        paths: Vec<PathBuf>,
    },
}

/// Live Windows 11 Toast Notification captured from WPN and routed to Zly's Liquid Glass UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedNotification {
    pub app_name: String,
    pub title: String,
    pub body: String,
    /// Native icon lookup key (`shell:AppsFolder\<AUMID>` or executable/shortcut path)
    /// so Zly renders the sender app's real 256x256 icon instead of any placeholder badge!
    pub icon_key: Option<String>,
}

/// Loop / GlazeWM-inspired quick snap target for Zly's Hybrid Window Manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSnapMode {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    Center75,
    Maximize,
}

/// Live local time and hardware battery telemetry for the macOS Top Menu Bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemStatus {
    pub time_str: String,
    pub date_str: String,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
}

/// Primary monitor full rect and work-area rect (excluding native taskbar when visible).
#[derive(Debug, Clone, Copy)]
pub struct MonitorMetrics {
    pub mon_x: i32,
    pub mon_y: i32,
    pub mon_w: u32,
    pub mon_h: u32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_w: u32,
    pub work_h: u32,
}

/// Stateless Ring-3 Windows 11 Shell API namespace.
pub struct Win32Shell;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_windows11_toast_xml() {
        let xml = r#"<toast launch="ScreenSketch"><visual><binding template="ToastGeneric"><text>Ekran görüntüsü panoya kopyalandı</text><text>Ekran görüntüleri klasörüne otomatik olarak kaydedildi.</text></binding></visual></toast>"#;
        let parsed = parse_toast_xml(xml).expect("parse toast");
        assert_eq!(parsed.app_name, "Snipping Tool");
        assert_eq!(parsed.title, "Ekran görüntüsü panoya kopyalandı");
        assert!(parsed.body.contains("kaydedildi"));
    }

    #[test]
    fn binary_wal_scan_never_panics_on_non_utf8_boundaries() {
        let mut raw = vec![0xFFu8; 9000];
        let xml = b"<toast><visual><binding><text>Merhaba G\xC3\xB6rsel</text></binding></visual></toast>";
        raw[10..10 + xml.len()].copy_from_slice(xml);
        // Unclosed <toast right before invalid UTF-8 bytes crossing 8192 boundary
        raw[500..506].copy_from_slice(b"<toast");
        let found = extract_toast_xmls_from_bytes(&raw);
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("Merhaba"));
        // Also verify real WpnNotificationWatcher::new() initializes cleanly without panicking!
        let _watcher = WpnNotificationWatcher::new();
    }

    #[test]
    fn ifolderview_detects_desktop_icons_vs_empty_space() {
        crate::Win32Platform::init_com_thread();
        let empty = Win32Shell::inspect_desktop_item_at(1400, 600);
        assert_eq!(empty, DesktopHitTarget::EmptyDesktop);
    }

    #[test]
    fn double_null_path_encoding_handles_batch_deletes() {
        let empty = desktop::encode_double_null_paths(&[]);
        assert_eq!(empty, vec![0u16]);

        let batch = desktop::encode_double_null_paths(&[
            PathBuf::from(r"C:\a.txt"),
            PathBuf::from(r"C:\b.txt"),
        ]);
        let decoded = String::from_utf16_lossy(&batch);
        assert_eq!(decoded, "C:\\a.txt\0C:\\b.txt\0\0");
    }

    #[test]
    fn stuck_rects_autohide_bit_preserves_other_taskbar_flags() {
        // Default Windows 11 AlwaysShow is 0x02; AutoHide is 0x03 (bit 0 = autohide, bit 1 = ontop)
        assert_eq!(taskbar::apply_stuck_rects_autohide_bit(0x02, true), 0x03);
        assert_eq!(taskbar::apply_stuck_rects_autohide_bit(0x03, false), 0x02);
        assert_eq!(taskbar::apply_stuck_rects_autohide_bit(0x02, false), 0x02);
        assert_eq!(taskbar::apply_stuck_rects_autohide_bit(0x03, true), 0x03);
    }
}
