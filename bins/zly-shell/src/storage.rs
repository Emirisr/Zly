//! Lightweight, zero-dependency persistence for Zly user settings, full-UI ThemePalettes, and Places.

use std::fs;
use std::path::PathBuf;

use zly_win32::Win32Platform;

/// Quick appearance presets (synced with continuous `liquid_percent` 0..=100).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassMode {
    Matte = 0,
    CarbonGlass = 1,
    ClearGlass = 2,
}

impl GlassMode {
    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "0" | "matte" => Self::Matte,
            "2" | "clear" => Self::ClearGlass,
            _ => Self::CarbonGlass,
        }
    }

    pub fn default_percent(self) -> u8 {
        match self {
            Self::Matte => 0,
            Self::CarbonGlass => 28,
            Self::ClearGlass => 100,
        }
    }
}

/// Complete coherent matte color hierarchy derived from a single chosen theme.
/// Every panel, sidebar, card, input, button, hover state, border, Top Bar, Dock,
/// Control Center, Switcher, AND external app DWM border reads directly from this struct!
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub canvas: [u8; 3],
    pub surface: [u8; 3],
    pub card: [u8; 3],
    pub elevated: [u8; 3],
    pub hover: [u8; 3],
    pub pressed: [u8; 3],
    pub border: [u8; 3],
    pub border_hover: [u8; 3],
    pub accent: [u8; 3],
}

/// Strictly Neutral Matte Carbon / Zinc / Charcoal Palettes (Linear / Vercel / AegisDL lineage).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceTheme {
    AegisCarbon = 0,
    ObsidianPitch = 1,
    DeepCharcoal = 2,
    DarkZinc = 3,
    MatteGraphite = 4,
    SmokedAsh = 5,
}

impl SurfaceTheme {
    pub const ALL: [SurfaceTheme; 6] = [
        Self::AegisCarbon,
        Self::ObsidianPitch,
        Self::DeepCharcoal,
        Self::DarkZinc,
        Self::MatteGraphite,
        Self::SmokedAsh,
    ];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::ObsidianPitch,
            2 => Self::DeepCharcoal,
            3 => Self::DarkZinc,
            4 => Self::MatteGraphite,
            5 => Self::SmokedAsh,
            _ => Self::AegisCarbon,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AegisCarbon => "Obsidian",
            Self::ObsidianPitch => "Sapphire",
            Self::DeepCharcoal => "Emerald",
            Self::DarkZinc => "Amethyst",
            Self::MatteGraphite => "Espresso",
            Self::SmokedAsh => "Titanium",
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            // 1. Pure Architectural Obsidian Carbon
            Self::AegisCarbon => ThemePalette {
                canvas: [0x09, 0x09, 0x0C],
                surface: [0x11, 0x11, 0x15],
                card: [0x17, 0x17, 0x1C],
                elevated: [0x1E, 0x1E, 0x25],
                hover: [0x27, 0x27, 0x30],
                pressed: [0x14, 0x14, 0x19],
                border: [0x24, 0x24, 0x2D],
                border_hover: [0x3A, 0x3A, 0x47],
                accent: [0x9A, 0x9A, 0xA8],
            },
            // 2. Deep Midnight Sapphire Blue
            Self::ObsidianPitch => ThemePalette {
                canvas: [0x0A, 0x13, 0x24],
                surface: [0x10, 0x1F, 0x3A],
                card: [0x16, 0x29, 0x4C],
                elevated: [0x1E, 0x36, 0x62],
                hover: [0x26, 0x43, 0x78],
                pressed: [0x12, 0x22, 0x40],
                border: [0x29, 0x46, 0x7A],
                border_hover: [0x42, 0x6C, 0xB8],
                accent: [0x5E, 0xA4, 0xFF],
            },
            // 3. Deep Botanical Emerald
            Self::DeepCharcoal => ThemePalette {
                canvas: [0x09, 0x19, 0x14],
                surface: [0x0F, 0x28, 0x1F],
                card: [0x15, 0x36, 0x2B],
                elevated: [0x1D, 0x47, 0x38],
                hover: [0x26, 0x58, 0x46],
                pressed: [0x11, 0x2D, 0x23],
                border: [0x25, 0x56, 0x44],
                border_hover: [0x3A, 0x82, 0x68],
                accent: [0x4A, 0xDE, 0x80],
            },
            // 4. Deep Cosmic Amethyst Purple
            Self::DarkZinc => ThemePalette {
                canvas: [0x14, 0x0C, 0x24],
                surface: [0x20, 0x14, 0x38],
                card: [0x2B, 0x1C, 0x4A],
                elevated: [0x38, 0x25, 0x60],
                hover: [0x46, 0x30, 0x76],
                pressed: [0x24, 0x17, 0x3F],
                border: [0x46, 0x30, 0x74],
                border_hover: [0x6A, 0x4B, 0xAB],
                accent: [0xB6, 0x8C, 0xFF],
            },
            // 5. Warm Architectural Espresso Bronze
            Self::MatteGraphite => ThemePalette {
                canvas: [0x1A, 0x11, 0x0D],
                surface: [0x29, 0x1B, 0x15],
                card: [0x36, 0x24, 0x1C],
                elevated: [0x45, 0x2F, 0x25],
                hover: [0x54, 0x3A, 0x2E],
                pressed: [0x2E, 0x1F, 0x18],
                border: [0x54, 0x3A, 0x2E],
                border_hover: [0x7D, 0x58, 0x46],
                accent: [0xEA, 0xA8, 0x6E],
            },
            // 6. Brushed Natural Silver Titanium
            Self::SmokedAsh => ThemePalette {
                canvas: [0x1D, 0x1F, 0x25],
                surface: [0x2A, 0x2D, 0x35],
                card: [0x35, 0x39, 0x43],
                elevated: [0x42, 0x47, 0x54],
                hover: [0x4F, 0x55, 0x64],
                pressed: [0x30, 0x33, 0x3C],
                border: [0x52, 0x57, 0x66],
                border_hover: [0x72, 0x79, 0x8C],
                accent: [0xE4, 0xE4, 0xF0],
            },
        }
    }

    pub fn surface_rgb(self) -> [u8; 3] {
        self.palette().elevated
    }
}

#[derive(Debug, Clone)]
pub struct UserSettings {
    pub squircle_icons: bool,
    pub glass_mode: GlassMode,
    /// Global Liquid Glass percentage (`0..=100`, default `28`).
    pub liquid_percent: u8,
    /// Independent Dock Liquid Glass percentage (`0..=100`, default `38`).
    pub dock_liquid_percent: u8,
    /// Independent Liquid Glass percentage for Top Bar popovers (Window Switcher, Control Center)
    /// & Desktop Right-Click Menu (`0..=100`, default `60`).
    pub popover_glass_percent: u8,
    /// Unified matte color palette applied across Spotlight, Top Bar, Control Center, Switcher & borders.
    pub surface_theme: SurfaceTheme,
    /// Dock matte tint palette (automatically synced when changing Shell theme, or customized independently).
    pub dock_theme: SurfaceTheme,
    /// Dock capsule bar height in logical px (`50..=108`, default `70`) — INDEPENDENT of icon size!
    pub dock_capsule_height: u8,
    /// Dock base icon size in logical px (`28..=68`, default `48`) — INDEPENDENT of Dock bar size!
    pub dock_icon_size: u8,
    /// Master toggle for Dock hover magnification (`true` by default).
    pub dock_mag_enabled: bool,
    /// Dock hover magnification strength (`0..=100`, default `65`).
    pub dock_magnification: u8,
    /// Dock magnification wave spread (`10..=100`: Focused single icon -> Wide macOS wave, default `48`).
    pub dock_mag_spread: u8,
    /// Dock hover icon lift height in logical px (`0..=20`, default `10`).
    pub dock_mag_lift: u8,
    /// Whether the built-in Spotlight icon is shown in the Dock (removable!).
    pub show_dock_spotlight: bool,
    /// Whether the built-in Settings icon is shown in the Dock (removable!).
    pub show_dock_settings: bool,
    /// Show floating app name label pill above Dock icons on hover.
    pub show_dock_tooltips: bool,
    /// Reserve desktop work-area space above the Dock (macOS style: maximized windows stop above Dock!).
    pub reserve_dock_work_area: bool,
    /// Lowercase labels/paths of pinned Dock apps hidden/removed by the user.
    pub hidden_pinned_apps: Vec<String>,
    /// Dedicated calm Top Menu Bar glass translucency (`0..=100`, default `25` — zero white glare!).
    pub topbar_glass_percent: u8,
    pub show_topbar_battery: bool,
    pub show_topbar_date: bool,
    pub show_hidden: bool,
    pub show_topbar: bool,
    pub show_dock: bool,
    pub hide_native_taskbar: bool,
    /// Blocks Windows 11's top-of-screen Snap Bar drop-down when dragging windows near Top Bar.
    pub block_windows_snap_bar: bool,
    pub style_external_windows: bool,
    /// Replaces Windows Desktop right-click with Zly's Liquid Glass Context Menu (Shift+RClick for Windows).
    pub enable_desktop_context_menu: bool,
    /// Floats macOS Traffic-Light (`● ● ●`) window controls on the active app's top-left title bar.
    pub enable_macos_window_chrome: bool,
    /// Plays real 12x24 curved macOS Genie minimize funnel into the Dock when minimizing windows.
    pub enable_genie_animation: bool,
    /// Intercepts Windows 11 Toast Notifications and renders Zly's own Liquid Glass macOS Banners.
    pub enable_zly_notifications: bool,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            squircle_icons: false,
            glass_mode: GlassMode::CarbonGlass,
            liquid_percent: 28,
            dock_liquid_percent: 38,
            popover_glass_percent: 60,
            surface_theme: SurfaceTheme::AegisCarbon,
            dock_theme: SurfaceTheme::AegisCarbon,
            dock_capsule_height: 70,
            dock_icon_size: 48,
            dock_mag_enabled: true,
            dock_magnification: 65,
            dock_mag_spread: 48,
            dock_mag_lift: 10,
            show_dock_spotlight: true,
            show_dock_settings: true,
            show_dock_tooltips: true,
            reserve_dock_work_area: true,
            hidden_pinned_apps: Vec::new(),
            topbar_glass_percent: 25,
            show_topbar_battery: true,
            show_topbar_date: true,
            show_hidden: false,
            show_topbar: true,
            show_dock: true,
            hide_native_taskbar: true,
            block_windows_snap_bar: true,
            style_external_windows: false,
            enable_desktop_context_menu: true,
            enable_macos_window_chrome: false,
            enable_genie_animation: true,
            enable_zly_notifications: true,
        }
    }
}

impl UserSettings {
    #[inline]
    pub fn global_glass_mix(&self) -> f32 {
        (self.liquid_percent as f32 / 100.0).clamp(0.0, 1.0)
    }

    #[inline]
    pub fn dock_glass_mix(&self) -> f32 {
        (self.dock_liquid_percent as f32 / 100.0).clamp(0.0, 1.0)
    }

    #[inline]
    pub fn popover_glass_mix(&self) -> f32 {
        (self.popover_glass_percent as f32 / 100.0).clamp(0.0, 1.0)
    }

    #[inline]
    pub fn topbar_glass_mix(&self) -> f32 {
        (self.topbar_glass_percent as f32 / 100.0).clamp(0.0, 1.0)
    }

    #[inline]
    pub fn any_live_glass(&self) -> bool {
        self.liquid_percent > 0 || self.dock_liquid_percent > 0 || self.popover_glass_percent > 0
    }

    #[inline]
    pub fn palette(&self) -> ThemePalette {
        self.surface_theme.palette()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaceKind {
    Spotlight,
    Apps,
    Folder(PathBuf),
}

#[derive(Debug, Clone)]
pub struct SavedPlace {
    pub label: String,
    pub kind: PlaceKind,
    pub glyph_kind: u32,
}

fn config_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("Zly")
    } else {
        std::env::temp_dir().join("Zly")
    }
}

pub fn load_settings() -> UserSettings {
    let mut s = UserSettings::default();
    let path = config_dir().join("settings.txt");
    let Ok(content) = fs::read_to_string(path) else {
        return s;
    };
    let mut version = 1u32;
    for line in content.lines() {
        if let Some((k, v)) = line.split_once('=')
            && k.trim() == "settings_version"
        {
            version = v.trim().parse().unwrap_or(1);
        }
    }
    for line in content.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let b = v.trim() == "1" || v.trim().eq_ignore_ascii_case("true");
            match k.trim() {
                "squircle_icons" if version >= 4 => s.squircle_icons = b,
                "glass_mode" => s.glass_mode = GlassMode::from_str(v),
                "liquid_percent" => s.liquid_percent = v.trim().parse::<u8>().unwrap_or(28).min(100),
                "dock_liquid_percent" => {
                    s.dock_liquid_percent = v.trim().parse::<u8>().unwrap_or(38).min(100)
                }
                "popover_glass_percent" => {
                    s.popover_glass_percent = v.trim().parse::<u8>().unwrap_or(60).min(100)
                }
                "surface_theme" => {
                    s.surface_theme = SurfaceTheme::from_u8(v.trim().parse().unwrap_or(0))
                }
                "dock_theme" => s.dock_theme = SurfaceTheme::from_u8(v.trim().parse().unwrap_or(0)),
                "dock_capsule_height" => {
                    s.dock_capsule_height = v.trim().parse::<u8>().unwrap_or(70).clamp(50, 108)
                }
                "dock_icon_size" => {
                    s.dock_icon_size = v.trim().parse::<u8>().unwrap_or(48).clamp(28, 68)
                }
                "dock_mag_enabled" => s.dock_mag_enabled = b,
                "dock_magnification" => {
                    s.dock_magnification = v.trim().parse::<u8>().unwrap_or(65).min(100)
                }
                "dock_mag_spread" => {
                    s.dock_mag_spread = v.trim().parse::<u8>().unwrap_or(48).clamp(10, 100)
                }
                "dock_mag_lift" => {
                    s.dock_mag_lift = v.trim().parse::<u8>().unwrap_or(10).min(20)
                }
                "show_dock_spotlight" => s.show_dock_spotlight = b,
                "show_dock_settings" => s.show_dock_settings = b,
                "show_dock_tooltips" => s.show_dock_tooltips = b,
                "reserve_dock_work_area" => s.reserve_dock_work_area = b,
                "hidden_pinned_apps" => {
                    s.hidden_pinned_apps = v
                        .split('|')
                        .map(|x| x.trim().to_ascii_lowercase())
                        .filter(|x| !x.is_empty())
                        .collect();
                }
                "topbar_glass_percent" => {
                    s.topbar_glass_percent = v.trim().parse::<u8>().unwrap_or(25).min(100)
                }
                "show_topbar_battery" => s.show_topbar_battery = b,
                "show_topbar_date" => s.show_topbar_date = b,
                "show_hidden" => s.show_hidden = b,
                "show_topbar" => s.show_topbar = b,
                "show_dock" => s.show_dock = b,
                "hide_native_taskbar" if version >= 2 => s.hide_native_taskbar = b,
                "block_windows_snap_bar" => s.block_windows_snap_bar = b,
                "style_external_windows" if version >= 5 => s.style_external_windows = b,
                "enable_desktop_context_menu" => s.enable_desktop_context_menu = b,
                "enable_macos_window_chrome" => s.enable_macos_window_chrome = b,
                "enable_genie_animation" => s.enable_genie_animation = b,
                "enable_zly_notifications" => s.enable_zly_notifications = b,
                _ => {}
            }
        }
    }
    s
}

pub fn save_settings(s: &UserSettings) {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    let hidden_joined = s.hidden_pinned_apps.join("|");
    let body = format!(
        "settings_version=8\nsquircle_icons={}\nglass_mode={}\nliquid_percent={}\ndock_liquid_percent={}\npopover_glass_percent={}\nsurface_theme={}\ndock_theme={}\ndock_capsule_height={}\ndock_icon_size={}\ndock_mag_enabled={}\ndock_magnification={}\ndock_mag_spread={}\ndock_mag_lift={}\nshow_dock_spotlight={}\nshow_dock_settings={}\nshow_dock_tooltips={}\nreserve_dock_work_area={}\nhidden_pinned_apps={}\ntopbar_glass_percent={}\nshow_topbar_battery={}\nshow_topbar_date={}\nshow_hidden={}\nshow_topbar={}\nshow_dock={}\nhide_native_taskbar={}\nblock_windows_snap_bar={}\nstyle_external_windows={}\nenable_desktop_context_menu={}\nenable_macos_window_chrome={}\nenable_genie_animation={}\nenable_zly_notifications={}\n",
        if s.squircle_icons { 1 } else { 0 },
        s.glass_mode.as_u8(),
        s.liquid_percent,
        s.dock_liquid_percent,
        s.popover_glass_percent,
        s.surface_theme.as_u8(),
        s.dock_theme.as_u8(),
        s.dock_capsule_height,
        s.dock_icon_size,
        if s.dock_mag_enabled { 1 } else { 0 },
        s.dock_magnification,
        s.dock_mag_spread,
        s.dock_mag_lift,
        if s.show_dock_spotlight { 1 } else { 0 },
        if s.show_dock_settings { 1 } else { 0 },
        if s.show_dock_tooltips { 1 } else { 0 },
        if s.reserve_dock_work_area { 1 } else { 0 },
        hidden_joined,
        s.topbar_glass_percent,
        if s.show_topbar_battery { 1 } else { 0 },
        if s.show_topbar_date { 1 } else { 0 },
        if s.show_hidden { 1 } else { 0 },
        if s.show_topbar { 1 } else { 0 },
        if s.show_dock { 1 } else { 0 },
        if s.hide_native_taskbar { 1 } else { 0 },
        if s.block_windows_snap_bar { 1 } else { 0 },
        if s.style_external_windows { 1 } else { 0 },
        if s.enable_desktop_context_menu { 1 } else { 0 },
        if s.enable_macos_window_chrome { 1 } else { 0 },
        if s.enable_genie_animation { 1 } else { 0 },
        if s.enable_zly_notifications { 1 } else { 0 },
    );
    let _ = fs::write(dir.join("settings.txt"), body);
}

pub fn default_places() -> Vec<SavedPlace> {
    let mut places = vec![
        SavedPlace {
            label: "Spotlight".into(),
            kind: PlaceKind::Spotlight,
            glyph_kind: 1,
        },
        SavedPlace {
            label: "Applications".into(),
            kind: PlaceKind::Apps,
            glyph_kind: 3,
        },
    ];

    if let Ok(profile) = std::env::var("USERPROFILE") {
        let base = PathBuf::from(profile);
        for (label, sub, glyph) in [
            ("Desktop", "Desktop", 7u32),
            ("Downloads", "Downloads", 2u32),
            ("Documents", "Documents", 4u32),
        ] {
            let p = base.join(sub);
            if p.exists() {
                places.push(SavedPlace {
                    label: label.into(),
                    kind: PlaceKind::Folder(p),
                    glyph_kind: glyph,
                });
            }
        }
    }

    let proj = PathBuf::from(r"C:\antigravityKod");
    if proj.exists() {
        places.push(SavedPlace {
            label: "Projects".into(),
            kind: PlaceKind::Folder(proj),
            glyph_kind: 4,
        });
    }

    for drv in Win32Platform::list_drives() {
        let label = drv.to_string_lossy().trim_end_matches('\\').to_owned();
        places.push(SavedPlace {
            label,
            kind: PlaceKind::Folder(drv),
            glyph_kind: 6,
        });
    }

    places
}

pub fn load_places() -> Vec<SavedPlace> {
    let path = config_dir().join("places.txt");
    let Ok(content) = fs::read_to_string(path) else {
        return default_places();
    };
    let mut places = Vec::new();
    for line in content.lines() {
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() < 3 {
            continue;
        }
        let kind = match parts[0] {
            "spotlight" => PlaceKind::Spotlight,
            "apps" => PlaceKind::Apps,
            "folder" if parts.len() >= 4 => {
                let pb = PathBuf::from(parts[3]);
                if !pb.exists() {
                    continue;
                }
                PlaceKind::Folder(pb)
            }
            _ => continue,
        };
        let label = parts[1].to_owned();
        let glyph_kind = parts[2].parse::<u32>().unwrap_or(2);
        places.push(SavedPlace {
            label,
            kind,
            glyph_kind,
        });
    }
    if places.is_empty() {
        default_places()
    } else {
        places
    }
}

pub fn save_places(places: &[SavedPlace]) {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    let mut out = String::new();
    for p in places {
        match &p.kind {
            PlaceKind::Spotlight => {
                out.push_str(&format!("spotlight|{}|{}\n", p.label, p.glyph_kind));
            }
            PlaceKind::Apps => {
                out.push_str(&format!("apps|{}|{}\n", p.label, p.glyph_kind));
            }
            PlaceKind::Folder(pb) => {
                out.push_str(&format!(
                    "folder|{}|{}|{}\n",
                    p.label,
                    p.glyph_kind,
                    pb.to_string_lossy()
                ));
            }
        }
    }
    let _ = fs::write(dir.join("places.txt"), out);
}
