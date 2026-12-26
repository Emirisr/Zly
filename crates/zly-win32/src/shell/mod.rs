//! Official Ring-3 Windows 11 Desktop Shell APIs for Zly.

use std::path::PathBuf;

mod app_icons;
mod curtain;
mod desktop;
mod explorer_sync;
mod hooks;
mod live_thumb;
mod taskbar;
mod touchpad;
mod wm;
mod wpn;

pub use curtain::DesktopTransitionCurtain;
pub use explorer_sync::{ExplorerRestartReport, OsShellPolicyBackup};
pub use hooks::{DesktopRightClickHook, GlobalMinimizeHook, WindowDragEvent, WindowDragHook};
pub use live_thumb::{DwmThumbnailHost, LiveThumbPlacement};
pub use touchpad::{TouchpadGesture, TouchpadGestureWatcher};
pub use wpn::{AsyncWpnWatcher, WpnNotificationWatcher};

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
    /// Sender Windows NotificationHandler `PrimaryId` (UWP/MSIX AUMID like
    /// `5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App` or Win32 exe/AppUserModelId).
    pub primary_id: Option<String>,
    /// Toast `<toast launch="...">` payload (e.g. `ms-screensketch:edit?filePath=...` or
    /// WhatsApp deep-link `action=Click&key=msg...`) or local file path (e.g. saved MP4).
    pub launch_arg: Option<String>,
    /// True when `<toast activationType="protocol">` or `launch_arg` is a protocol URI.
    pub is_protocol_launch: bool,
}

impl CapturedNotification {
    /// Convenience builder for internal Zly notifications (Network, Color Picker, Recorder, etc.).
    pub fn local(
        app_name: impl Into<String>,
        title: impl Into<String>,
        body: impl Into<String>,
        icon_key: Option<String>,
        launch_arg: Option<String>,
    ) -> Self {
        let is_protocol_launch = launch_arg
            .as_deref()
            .is_some_and(wpn::looks_like_protocol_uri);
        Self {
            app_name: app_name.into(),
            title: title.into(),
            body: body.into(),
            icon_key,
            primary_id: None,
            launch_arg,
            is_protocol_launch,
        }
    }
}

/// Loop / GlazeWM / macOS-inspired quick snap target for Zly's Hybrid Window Manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowSnapMode {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    Left65,
    Right35,
    ThirdLeft,
    ThirdCenter,
    ThirdRight,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center75,
    Maximize,
}

impl WindowSnapMode {
    /// Human-readable short label for Snap Bar / Ghost Preview / Snap Assist headers.
    pub fn label(self) -> &'static str {
        match self {
            Self::LeftHalf => "Left Half",
            Self::RightHalf => "Right Half",
            Self::TopHalf => "Top Half",
            Self::BottomHalf => "Bottom Half",
            Self::Left65 => "Primary 65%",
            Self::Right35 => "Side 35%",
            Self::ThirdLeft => "Left Third",
            Self::ThirdCenter => "Center Third",
            Self::ThirdRight => "Right Third",
            Self::TopLeft => "Top Left",
            Self::TopRight => "Top Right",
            Self::BottomLeft => "Bottom Left",
            Self::BottomRight => "Bottom Right",
            Self::Center75 => "Centered",
            Self::Maximize => "Maximize",
        }
    }

    /// Returns the natural remaining empty zone to offer in Zly Snap Assist after snapping here.
    pub fn companion_zone(self) -> Option<Self> {
        match self {
            Self::LeftHalf => Some(Self::RightHalf),
            Self::RightHalf => Some(Self::LeftHalf),
            Self::TopHalf => Some(Self::BottomHalf),
            Self::BottomHalf => Some(Self::TopHalf),
            Self::Left65 => Some(Self::Right35),
            Self::Right35 => Some(Self::Left65),
            Self::ThirdLeft => Some(Self::ThirdRight),
            Self::ThirdRight => Some(Self::ThirdLeft),
            Self::ThirdCenter => Some(Self::ThirdRight),
            Self::TopLeft => Some(Self::TopRight),
            Self::TopRight => Some(Self::TopLeft),
            Self::BottomLeft => Some(Self::BottomRight),
            Self::BottomRight => Some(Self::BottomLeft),
            Self::Center75 | Self::Maximize => None,
        }
    }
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
        assert_eq!(parsed.launch_arg.as_deref(), Some("ScreenSketch"));
    }

    #[test]
    fn parses_snipping_tool_protocol_and_whatsapp_deeplink_xml() {
        let snip_xml = r#"<toast activationType="protocol" launch="ms-screensketch:edit?filePath=C%3A%5CUsers%5Cemiri%5Cshot.png&amp;isTemporary=false"><visual><binding template="ToastGeneric"><text>Ekran görüntüsü kaydedildi</text><text>İşaretlemek için tıklayın</text></binding></visual></toast>"#;
        let snip = wpn::parse_toast_xml_with_handler(
            snip_xml,
            "Microsoft.ScreenSketch_8wekyb3d8bbwe!App",
            "Snipping Tool",
            &[],
        )
        .expect("parse snip toast");
        assert!(snip.is_protocol_launch);
        assert_eq!(
            snip.launch_arg.as_deref(),
            Some("ms-screensketch:edit?filePath=C%3A%5CUsers%5Cemiri%5Cshot.png&isTemporary=false")
        );
        assert_eq!(
            snip.primary_id.as_deref(),
            Some("Microsoft.ScreenSketch_8wekyb3d8bbwe!App")
        );

        let wa_xml = r#"<toast launch="action=Click&amp;key=msg%3Afalse_12345%40g.us&amp;tag=12345"><visual><binding template="ToastGeneric"><text>Emir</text><text>Merhaba</text></binding></visual></toast>"#;
        let wa = wpn::parse_toast_xml_with_handler(
            wa_xml,
            "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App",
            "WhatsApp",
            &[],
        )
        .expect("parse whatsapp toast");
        assert!(!wa.is_protocol_launch);
        assert_eq!(
            wa.launch_arg.as_deref(),
            Some("action=Click&key=msg%3Afalse_12345%40g.us&tag=12345")
        );
        assert_eq!(
            wa.primary_id.as_deref(),
            Some("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App")
        );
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

    #[test]
    fn snap_zone_rects_and_companion_zones_partition_work_area_cleanly() {
        let m = MonitorMetrics {
            mon_x: 0,
            mon_y: 0,
            mon_w: 1920,
            mon_h: 1080,
            work_x: 0,
            work_y: 48,
            work_w: 1920,
            work_h: 1032,
        };
        let left = Win32Shell::snap_zone_rect(WindowSnapMode::LeftHalf, m, 10);
        let right = Win32Shell::snap_zone_rect(WindowSnapMode::RightHalf, m, 10);
        assert_eq!(left[0], 10);
        assert_eq!(left[1], 58);
        assert_eq!(left[0] + left[2] + 10, right[0]);
        assert_eq!(right[0] + right[2] + 10, 1920);
        assert_eq!(WindowSnapMode::LeftHalf.companion_zone(), Some(WindowSnapMode::RightHalf));
        assert_eq!(WindowSnapMode::Left65.companion_zone(), Some(WindowSnapMode::Right35));
        assert_eq!(WindowSnapMode::TopLeft.companion_zone(), Some(WindowSnapMode::TopRight));
        assert_eq!(WindowSnapMode::Maximize.companion_zone(), None);
    }
}
