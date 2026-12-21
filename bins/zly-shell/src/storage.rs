//! Lightweight, zero-dependency persistence for Zly user settings, unified whole-UI ThemePalettes, and Places.

use std::fs;
use std::path::PathBuf;

use zly_win32::{HotkeyActionId, HotkeyBinding, KeyChord, Win32Platform};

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

/// 3 Distinct Dock / Taskbar Layouts:
/// - `FloatingPill`: Compact centered 3D curved Liquid Glass Retina capsule (ZERO full-width bottom wall!)
/// - `FullWidthGlass`: Exact same 3D Liquid Glass Retina optical capsule stretched edge-to-edge across the monitor!
/// - `FullWidthFlat`: Classic flush edge-to-edge flat bar (`0px` corners, `0px` bottom gap, 1px top hairline).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockStyle {
    FloatingPill = 0,
    FullWidthGlass = 1,
    FullWidthFlat = 2,
}

impl DockStyle {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::FullWidthGlass,
            2 => Self::FullWidthFlat,
            _ => Self::FloatingPill,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn is_full_width(self) -> bool {
        matches!(self, Self::FullWidthGlass | Self::FullWidthFlat)
    }

    pub fn cycle_next(self) -> Self {
        match self {
            Self::FloatingPill => Self::FullWidthGlass,
            Self::FullWidthGlass => Self::FullWidthFlat,
            Self::FullWidthFlat => Self::FloatingPill,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::FloatingPill => "Floating Pill",
            Self::FullWidthGlass => "Full-Width Glass",
            Self::FullWidthFlat => "Full-Width Flat",
        }
    }
}

/// Complete coherent color hierarchy derived from ONE single universal Zly theme.
/// EVERY surface — Top Bar, Dock, Dock Menu, Settings, Spotlight, Control Center,
/// Network/BT Popover, Audio Mixer Popover, System Health Popover, Notifications,
/// Desktop Context Menu, Power Menu, Switcher, AND External App Windows — reads from here!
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

/// 8 Refined Architectural Whole-UI Theme Palettes — unmistakably distinct, never cheap neon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceTheme {
    AegisCarbon = 0,
    ObsidianPitch = 1,
    DeepCharcoal = 2,
    DarkZinc = 3,
    MatteGraphite = 4,
    SmokedAsh = 5,
    DeepCrimson = 6,
    NordicTeal = 7,
}

impl SurfaceTheme {
    pub const ALL: [SurfaceTheme; 8] = [
        Self::AegisCarbon,
        Self::ObsidianPitch,
        Self::DeepCharcoal,
        Self::DarkZinc,
        Self::DeepCrimson,
        Self::NordicTeal,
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
            6 => Self::DeepCrimson,
            7 => Self::NordicTeal,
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
            Self::DeepCrimson => "Crimson",
            Self::NordicTeal => "Teal",
            Self::MatteGraphite => "Espresso",
            Self::SmokedAsh => "Titanium",
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            // 1. Pure Architectural Obsidian Carbon (Linear / Vercel / AegisDL default)
            Self::AegisCarbon => ThemePalette {
                canvas: [0x09, 0x09, 0x0B],
                surface: [0x11, 0x11, 0x15],
                card: [0x18, 0x18, 0x1D],
                elevated: [0x20, 0x20, 0x27],
                hover: [0x29, 0x29, 0x32],
                pressed: [0x14, 0x14, 0x19],
                border: [0x27, 0x27, 0x30],
                border_hover: [0x3F, 0x3F, 0x4D],
                accent: [0xA1, 0xA1, 0xAA],
            },
            // 2. Deep Midnight Sapphire (unmistakable rich cobalt slate!)
            Self::ObsidianPitch => ThemePalette {
                canvas: [0x0D, 0x18, 0x2E],
                surface: [0x13, 0x25, 0x47],
                card: [0x1B, 0x33, 0x5E],
                elevated: [0x24, 0x42, 0x76],
                hover: [0x2E, 0x52, 0x8F],
                pressed: [0x16, 0x2A, 0x50],
                border: [0x32, 0x55, 0x8F],
                border_hover: [0x4D, 0x7D, 0xC7],
                accent: [0x60, 0xA5, 0xFA],
            },
            // 3. Deep Botanical Emerald (unmistakable rich forest jade!)
            Self::DeepCharcoal => ThemePalette {
                canvas: [0x0A, 0x1E, 0x17],
                surface: [0x11, 0x31, 0x26],
                card: [0x18, 0x42, 0x34],
                elevated: [0x20, 0x55, 0x43],
                hover: [0x29, 0x69, 0x54],
                pressed: [0x13, 0x38, 0x2C],
                border: [0x2B, 0x68, 0x54],
                border_hover: [0x41, 0x99, 0x7B],
                accent: [0x34, 0xD3, 0x99],
            },
            // 4. Deep Royal Amethyst (unmistakable cosmic plum!)
            Self::DarkZinc => ThemePalette {
                canvas: [0x19, 0x10, 0x2E],
                surface: [0x26, 0x18, 0x45],
                card: [0x34, 0x21, 0x5C],
                elevated: [0x43, 0x2C, 0x73],
                hover: [0x53, 0x37, 0x8C],
                pressed: [0x2B, 0x1B, 0x4D],
                border: [0x55, 0x3A, 0x8B],
                border_hover: [0x7C, 0x59, 0xC2],
                accent: [0xB4, 0x8E, 0xFF],
            },
            // 5. Deep Oxblood Crimson (rich architectural burgundy!)
            Self::DeepCrimson => ThemePalette {
                canvas: [0x22, 0x0E, 0x13],
                surface: [0x34, 0x16, 0x1E],
                card: [0x46, 0x1E, 0x29],
                elevated: [0x59, 0x27, 0x35],
                hover: [0x6E, 0x31, 0x42],
                pressed: [0x3C, 0x19, 0x22],
                border: [0x6E, 0x31, 0x42],
                border_hover: [0xA3, 0x4B, 0x62],
                accent: [0xF8, 0x71, 0x71],
            },
            // 6. Nordic Deep Teal (crisp ocean cyan-slate!)
            Self::NordicTeal => ThemePalette {
                canvas: [0x0A, 0x1F, 0x26],
                surface: [0x11, 0x32, 0x3D],
                card: [0x18, 0x45, 0x54],
                elevated: [0x20, 0x58, 0x6B],
                hover: [0x29, 0x6C, 0x82],
                pressed: [0x14, 0x39, 0x46],
                border: [0x2B, 0x6B, 0x80],
                border_hover: [0x41, 0x9B, 0xB8],
                accent: [0x22, 0xD3, 0xEE],
            },
            // 7. Warm Architectural Espresso Bronze
            Self::MatteGraphite => ThemePalette {
                canvas: [0x20, 0x15, 0x10],
                surface: [0x32, 0x21, 0x19],
                card: [0x44, 0x2D, 0x22],
                elevated: [0x57, 0x3B, 0x2D],
                hover: [0x6B, 0x49, 0x38],
                pressed: [0x3A, 0x26, 0x1D],
                border: [0x6B, 0x49, 0x38],
                border_hover: [0x9E, 0x6D, 0x54],
                accent: [0xF5, 0xA9, 0x62],
            },
            // 8. Brushed Cool Titanium Silver
            Self::SmokedAsh => ThemePalette {
                canvas: [0x21, 0x24, 0x2C],
                surface: [0x2F, 0x33, 0x3E],
                card: [0x3D, 0x42, 0x50],
                elevated: [0x4B, 0x52, 0x63],
                hover: [0x5A, 0x62, 0x76],
                pressed: [0x36, 0x3B, 0x47],
                border: [0x5D, 0x65, 0x78],
                border_hover: [0x82, 0x8C, 0xA3],
                accent: [0xE4, 0xE7, 0xF5],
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
    /// Independent Dock Liquid Glass percentage (`0..=100`, default `34`).
    pub dock_liquid_percent: u8,
    /// Independent Liquid Glass percentage for Top Bar popovers & Desktop Right-Click Menu (`0..=100`, default `52`).
    pub popover_glass_percent: u8,
    /// SINGLE unified Theme Color applied across EVERY Zly window, Top Bar, Dock, Popovers, Menus,
    /// Notifications, AND external app DWM titlebars/borders!
    pub surface_theme: SurfaceTheme,
    /// Mirrors `surface_theme` (kept in sync for backwards compatibility with saved configs).
    pub dock_theme: SurfaceTheme,
    /// 3-mode Dock layout: Floating Pill | Full-Width Glass Retina | Full-Width Flat Bar.
    pub dock_style: DockStyle,
    /// Optional Adaptive App Harmony: when an app is maximized (e.g. Antigravity IDE / Obsidian),
    /// blends a seamless app-color-matched Liquid Glass shelf at the bottom so bright wallpaper
    /// never clashes under dark apps!
    pub dock_app_harmony: bool,
    /// Bottom air gap between Dock and monitor bottom edge in logical px (`0..=16`, default `2`).
    pub dock_bottom_gap: u8,
    /// Dock bar height in logical px (`42..=84`, default `54` — tight zero-gap proportion!).
    pub dock_capsule_height: u8,
    /// Dock base icon size in logical px (`28..=64`, default `38`).
    pub dock_icon_size: u8,
    /// Master toggle for Dock hover magnification (`true` by default).
    pub dock_mag_enabled: bool,
    /// Dock hover magnification strength (`0..=100`, default `55`).
    pub dock_magnification: u8,
    /// Dock magnification wave spread (`10..=100`, default `48`).
    pub dock_mag_spread: u8,
    /// Dock hover icon lift height in logical px (`0..=20`, default `8`).
    pub dock_mag_lift: u8,
    /// Spotlight Search icon on Dock (default `true` — Search lives on Taskbar!).
    pub show_dock_spotlight: bool,
    /// Settings icon on Dock (default `false` — Settings lives on Top Bar, zero duplication!).
    pub show_dock_settings: bool,
    /// Show floating app name label pill above Dock icons on hover.
    pub show_dock_tooltips: bool,
    /// Reserve desktop work-area space strictly above Dock (tight zero-gap height!).
    pub reserve_dock_work_area: bool,
    /// Lowercase labels/paths of pinned Dock apps hidden/removed by the user.
    pub hidden_pinned_apps: Vec<String>,
    /// Dedicated calm Top Menu Bar glass translucency (`0..=100`, default `24`).
    pub topbar_glass_percent: u8,
    pub show_topbar_battery: bool,
    pub show_topbar_date: bool,
    /// Modular Top Bar widgets (ALL individually customizable in Zly Settings!):
    pub show_topbar_health: bool,
    pub show_topbar_gpu: bool,
    pub show_topbar_net: bool,
    pub show_topbar_media: bool,
    pub show_topbar_screenshot: bool,
    pub show_topbar_recorder: bool,
    pub show_topbar_keep_awake: bool,
    pub show_topbar_terminal: bool,
    pub show_topbar_mixer_icon: bool,
    pub show_topbar_wifi: bool,
    pub show_topbar_volume: bool,
    pub show_topbar_switcher: bool,
    pub show_topbar_search: bool,
    pub show_topbar_dock_btn: bool,
    /// Modular sub-UI toggles INSIDE System Monitor popover:
    pub show_mon_cpu: bool,
    pub show_mon_gpu: bool,
    pub show_mon_vram: bool,
    pub show_mon_ram: bool,
    pub show_mon_temps_fan: bool,
    /// Modular sub-UI toggles INSIDE Network & Ping popover:
    pub show_net_speed: bool,
    pub show_net_ping: bool,
    pub show_net_wifi_list: bool,
    pub show_net_bluetooth: bool,
    /// Keep Screen Awake active state (strictly serious wording — ZERO silly labels!).
    pub keep_awake_enabled: bool,
    pub show_hidden: bool,
    pub show_topbar: bool,
    pub show_dock: bool,
    pub hide_native_taskbar: bool,
    /// Blocks Windows 11's top-of-screen Snap Bar drop-down when dragging windows near Top Bar.
    pub block_windows_snap_bar: bool,
    /// Applies unified Zly Theme Color to external captioned Windows apps' titlebars & borders (ZERO XAML popup touch!).
    pub style_external_windows: bool,
    /// Replaces Windows Desktop right-click with Zly's Liquid Glass Context Menu (Shift+RClick for Windows).
    pub enable_desktop_context_menu: bool,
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
            dock_liquid_percent: 34,
            popover_glass_percent: 52,
            surface_theme: SurfaceTheme::AegisCarbon,
            dock_theme: SurfaceTheme::AegisCarbon,
            dock_style: DockStyle::FloatingPill,
            dock_app_harmony: true,
            dock_bottom_gap: 2,
            dock_capsule_height: 54,
            dock_icon_size: 38,
            dock_mag_enabled: true,
            dock_magnification: 55,
            dock_mag_spread: 48,
            dock_mag_lift: 8,
            show_dock_spotlight: true,
            show_dock_settings: false,
            show_dock_tooltips: true,
            // Default FALSE in Floating Pill so Desktop lasso & maximized apps NEVER hit an
            // invisible full-width horizontal wall! Full-Width modes automatically reserve exact bar height!
            reserve_dock_work_area: false,
            hidden_pinned_apps: Vec::new(),
            topbar_glass_percent: 24,
            show_topbar_battery: true,
            show_topbar_date: true,
            show_topbar_health: true,
            show_topbar_gpu: true,
            show_topbar_net: false,
            show_topbar_media: true,
            show_topbar_screenshot: true,
            show_topbar_recorder: true,
            show_topbar_keep_awake: false,
            show_topbar_terminal: false,
            show_topbar_mixer_icon: true,
            show_topbar_wifi: true,
            show_topbar_volume: true,
            show_topbar_switcher: true,
            show_topbar_search: false,
            show_topbar_dock_btn: false,
            show_mon_cpu: true,
            show_mon_gpu: true,
            show_mon_vram: true,
            show_mon_ram: true,
            show_mon_temps_fan: true,
            show_net_speed: true,
            show_net_ping: true,
            show_net_wifi_list: true,
            show_net_bluetooth: true,
            keep_awake_enabled: false,
            show_hidden: false,
            show_topbar: true,
            show_dock: true,
            hide_native_taskbar: true,
            block_windows_snap_bar: true,
            style_external_windows: true,
            enable_desktop_context_menu: true,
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
        self.liquid_percent > 0
            || self.dock_liquid_percent > 0
            || self.popover_glass_percent > 0
            || self.topbar_glass_percent > 0
            || self.dock_app_harmony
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
                    s.dock_liquid_percent = v.trim().parse::<u8>().unwrap_or(34).min(100)
                }
                "popover_glass_percent" => {
                    s.popover_glass_percent = v.trim().parse::<u8>().unwrap_or(52).min(100)
                }
                "surface_theme" => {
                    let th = SurfaceTheme::from_u8(v.trim().parse().unwrap_or(0));
                    s.surface_theme = th;
                    s.dock_theme = th;
                }
                "dock_style" => {
                    s.dock_style = DockStyle::from_u8(v.trim().parse().unwrap_or(0))
                }
                "dock_app_harmony" => s.dock_app_harmony = b,
                "dock_full_width" if version < 10 => {
                    if b {
                        s.dock_style = DockStyle::FullWidthFlat;
                    }
                }
                "dock_bottom_gap" => {
                    s.dock_bottom_gap = v.trim().parse::<u8>().unwrap_or(2).min(16)
                }
                "dock_capsule_height" if version >= 9 => {
                    s.dock_capsule_height = v.trim().parse::<u8>().unwrap_or(54).clamp(42, 84)
                }
                "dock_icon_size" if version >= 9 => {
                    s.dock_icon_size = v.trim().parse::<u8>().unwrap_or(38).clamp(28, 64)
                }
                "dock_mag_enabled" => s.dock_mag_enabled = b,
                "dock_magnification" => {
                    s.dock_magnification = v.trim().parse::<u8>().unwrap_or(55).min(100)
                }
                "dock_mag_spread" => {
                    s.dock_mag_spread = v.trim().parse::<u8>().unwrap_or(48).clamp(10, 100)
                }
                "dock_mag_lift" => {
                    s.dock_mag_lift = v.trim().parse::<u8>().unwrap_or(8).min(20)
                }
                "show_dock_spotlight" => s.show_dock_spotlight = b,
                "show_dock_settings" if version >= 9 => s.show_dock_settings = b,
                "show_dock_tooltips" => s.show_dock_tooltips = b,
                "reserve_dock_work_area" if version >= 10 => s.reserve_dock_work_area = b,
                "hidden_pinned_apps" => {
                    s.hidden_pinned_apps = v
                        .split('|')
                        .map(|x| x.trim().to_ascii_lowercase())
                        .filter(|x| !x.is_empty())
                        .collect();
                }
                "topbar_glass_percent" => {
                    s.topbar_glass_percent = v.trim().parse::<u8>().unwrap_or(24).min(100)
                }
                "show_topbar_battery" => s.show_topbar_battery = b,
                "show_topbar_date" => s.show_topbar_date = b,
                "show_topbar_health" => s.show_topbar_health = b,
                "show_topbar_gpu" => s.show_topbar_gpu = b,
                "show_topbar_net" => s.show_topbar_net = b,
                "show_topbar_media" => s.show_topbar_media = b,
                "show_topbar_screenshot" => s.show_topbar_screenshot = b,
                "show_topbar_recorder" => s.show_topbar_recorder = b,
                "show_topbar_keep_awake" => s.show_topbar_keep_awake = b,
                "show_topbar_terminal" => s.show_topbar_terminal = b,
                "show_topbar_mixer_icon" => s.show_topbar_mixer_icon = b,
                "show_topbar_wifi" => s.show_topbar_wifi = b,
                "show_topbar_volume" => s.show_topbar_volume = b,
                "show_topbar_switcher" => s.show_topbar_switcher = b,
                "show_topbar_search" => s.show_topbar_search = b,
                "show_topbar_dock_btn" => s.show_topbar_dock_btn = b,
                "show_mon_cpu" => s.show_mon_cpu = b,
                "show_mon_gpu" => s.show_mon_gpu = b,
                "show_mon_vram" => s.show_mon_vram = b,
                "show_mon_ram" => s.show_mon_ram = b,
                "show_mon_temps_fan" => s.show_mon_temps_fan = b,
                "show_net_speed" => s.show_net_speed = b,
                "show_net_ping" => s.show_net_ping = b,
                "show_net_wifi_list" => s.show_net_wifi_list = b,
                "show_net_bluetooth" => s.show_net_bluetooth = b,
                "show_hidden" => s.show_hidden = b,
                "show_topbar" => s.show_topbar = b,
                "show_dock" => s.show_dock = b,
                "hide_native_taskbar" if version >= 2 => s.hide_native_taskbar = b,
                "block_windows_snap_bar" => s.block_windows_snap_bar = b,
                "style_external_windows" if version >= 9 => s.style_external_windows = b,
                "enable_desktop_context_menu" => s.enable_desktop_context_menu = b,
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
    let b = |v: bool| if v { 1 } else { 0 };
    let body = format!(
        "settings_version=11\nsquircle_icons={}\nglass_mode={}\nliquid_percent={}\ndock_liquid_percent={}\npopover_glass_percent={}\nsurface_theme={}\ndock_theme={}\ndock_style={}\ndock_app_harmony={}\ndock_bottom_gap={}\ndock_capsule_height={}\ndock_icon_size={}\ndock_mag_enabled={}\ndock_magnification={}\ndock_mag_spread={}\ndock_mag_lift={}\nshow_dock_spotlight={}\nshow_dock_settings={}\nshow_dock_tooltips={}\nreserve_dock_work_area={}\nhidden_pinned_apps={}\ntopbar_glass_percent={}\nshow_topbar_battery={}\nshow_topbar_date={}\nshow_topbar_health={}\nshow_topbar_gpu={}\nshow_topbar_net={}\nshow_topbar_media={}\nshow_topbar_screenshot={}\nshow_topbar_recorder={}\nshow_topbar_keep_awake={}\nshow_topbar_terminal={}\nshow_topbar_mixer_icon={}\nshow_topbar_wifi={}\nshow_topbar_volume={}\nshow_topbar_switcher={}\nshow_topbar_search={}\nshow_topbar_dock_btn={}\nshow_mon_cpu={}\nshow_mon_gpu={}\nshow_mon_vram={}\nshow_mon_ram={}\nshow_mon_temps_fan={}\nshow_net_speed={}\nshow_net_ping={}\nshow_net_wifi_list={}\nshow_net_bluetooth={}\nshow_hidden={}\nshow_topbar={}\nshow_dock={}\nhide_native_taskbar={}\nblock_windows_snap_bar={}\nstyle_external_windows={}\nenable_desktop_context_menu={}\nenable_genie_animation={}\nenable_zly_notifications={}\n",
        b(s.squircle_icons),
        s.glass_mode.as_u8(),
        s.liquid_percent,
        s.dock_liquid_percent,
        s.popover_glass_percent,
        s.surface_theme.as_u8(),
        s.surface_theme.as_u8(),
        s.dock_style.as_u8(),
        b(s.dock_app_harmony),
        s.dock_bottom_gap,
        s.dock_capsule_height,
        s.dock_icon_size,
        b(s.dock_mag_enabled),
        s.dock_magnification,
        s.dock_mag_spread,
        s.dock_mag_lift,
        b(s.show_dock_spotlight),
        b(s.show_dock_settings),
        b(s.show_dock_tooltips),
        b(s.reserve_dock_work_area),
        hidden_joined,
        s.topbar_glass_percent,
        b(s.show_topbar_battery),
        b(s.show_topbar_date),
        b(s.show_topbar_health),
        b(s.show_topbar_gpu),
        b(s.show_topbar_net),
        b(s.show_topbar_media),
        b(s.show_topbar_screenshot),
        b(s.show_topbar_recorder),
        b(s.show_topbar_keep_awake),
        b(s.show_topbar_terminal),
        b(s.show_topbar_mixer_icon),
        b(s.show_topbar_wifi),
        b(s.show_topbar_volume),
        b(s.show_topbar_switcher),
        b(s.show_topbar_search),
        b(s.show_topbar_dock_btn),
        b(s.show_mon_cpu),
        b(s.show_mon_gpu),
        b(s.show_mon_vram),
        b(s.show_mon_ram),
        b(s.show_mon_temps_fan),
        b(s.show_net_speed),
        b(s.show_net_ping),
        b(s.show_net_wifi_list),
        b(s.show_net_bluetooth),
        b(s.show_hidden),
        b(s.show_topbar),
        b(s.show_dock),
        b(s.hide_native_taskbar),
        b(s.block_windows_snap_bar),
        b(s.style_external_windows),
        b(s.enable_desktop_context_menu),
        b(s.enable_genie_animation),
        b(s.enable_zly_notifications),
    );
    let _ = fs::write(dir.join("settings.txt"), body);
}

pub fn default_hotkeys() -> Vec<HotkeyBinding> {
    HotkeyActionId::ALL
        .into_iter()
        .map(|action| HotkeyBinding {
            action,
            chord: action.default_chord(),
        })
        .collect()
}

pub fn load_hotkeys() -> Vec<HotkeyBinding> {
    let mut bindings = default_hotkeys();
    let path = config_dir().join("hotkeys.txt");
    let Ok(content) = fs::read_to_string(path) else {
        return bindings;
    };
    for line in content.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let k = k.trim();
            if let Some(b) = bindings.iter_mut().find(|b| b.action.key_name() == k) {
                b.chord = KeyChord::deserialize(v.trim());
            }
        }
    }
    bindings
}

pub fn save_hotkeys(bindings: &[HotkeyBinding]) {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    let mut out = String::new();
    for b in bindings {
        out.push_str(&format!("{}={}\n", b.action.key_name(), b.chord.serialize()));
    }
    let _ = fs::write(dir.join("hotkeys.txt"), out);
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
