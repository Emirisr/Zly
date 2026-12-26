//! User settings model, saved places, custom app slots, and debounced save scheduler.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::persistence::save_settings;
use super::theme::{
    DockStyle, GlassMode, GpuPreference, MissionControlStyle, PopoverStyleMode, RimOpticsPreset,
    RimOpticsScope, SurfaceTheme, ThemePalette, TopBarOverflowStyle,
};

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
    /// When enabled (default `true`), Top Bar popovers & Notification Center automatically harmonize
    /// their glass translucency with the Top Bar for a seamless unified chrome look.
    pub sync_popover_with_topbar: bool,
    /// Top Bar popover design language (`Monolith` hairline dividers vs `FlatCards` borderless flat cards).
    pub popover_style: PopoverStyleMode,
    /// Optical edge reflection / refraction preset (`macOS Classic`, `macOS Tahoe`, `3D Crystal`, `Flat Clean`, `Custom`).
    pub rim_optics_preset: RimOpticsPreset,
    /// Surface scope where custom Rim Reflection / Refraction optics apply (`Dock Only`, `Dock & Popovers`, `All Glass`).
    pub rim_optics_scope: RimOpticsScope,
    /// Rim Snell refraction & reflection strength (`0..=100`).
    pub rim_refract_pct: u8,
    /// Rim curved bevel thickness (`0..=100`).
    pub rim_bevel_pct: u8,
    /// Rim specular edge highlight & macOS top-lit hairline strength (`0..=100`).
    pub rim_specular_pct: u8,
    /// Rim chromatic dispersion & inner TIR optical depth (`0..=100`).
    pub rim_depth_pct: u8,
    /// SINGLE unified Theme Color applied across EVERY Zly window, Top Bar, Dock, Popovers, Menus,
    /// Notifications, AND external app DWM titlebars/borders!
    pub surface_theme: SurfaceTheme,
    /// Optional independent theme override for Top Bar Popovers, Notifications, Desktop Right-Click
    /// Menu, and Dock Menu (`None` = match `surface_theme`).
    pub popover_theme: Option<SurfaceTheme>,
    /// Customizable Desktop Right-Click Menu item visibility & custom user commands (`context_menu.txt`).
    pub desktop_menu: DesktopMenuConfig,
    /// Mirrors `surface_theme` (kept in sync for backwards compatibility with saved configs).
    pub dock_theme: SurfaceTheme,
    /// 3-mode Dock layout: Floating Pill | Full-Width Glass Retina | Full-Width Flat Bar.
    pub dock_style: DockStyle,
    /// Optional Adaptive App Harmony: when an app is maximized (e.g. Antigravity IDE / Obsidian),
    /// blends a seamless app-color-matched Liquid Glass shelf at the bottom so bright wallpaper
    /// never clashes under dark apps!
    pub dock_app_harmony: bool,
    /// Customizable opacity (`0..=100`, default `94`) for the Adaptive App Harmony shelf:
    /// `100` = solid matte (zero wallpaper bleed), `50` = soft wallpaper peek, `0` = shelf hidden.
    pub dock_harmony_opacity: u8,
    /// When `true` (H2), samples live Dual-Kawase blurred wallpaper behind the Harmony shelf when
    /// opacity < 100%; when `false` (H1 default), uses pure clean alpha transparency.
    pub dock_harmony_blur: bool,
    /// Bottom air gap between Dock and monitor bottom edge in logical px (`0..=40`, default `2`).
    pub dock_bottom_gap: u8,
    /// Horizontal gap between Dock icons in logical px (`0..=28`, default `8`).
    pub dock_icon_spacing: u8,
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
    /// Custom user-defined ordering of pinned Dock items (`stable_id` keys persisted across restarts).
    pub dock_pinned_order: Vec<String>,
    /// Dedicated calm Top Menu Bar glass translucency (`0..=100`, default `24`).
    pub topbar_glass_percent: u8,
    /// Presentation style when Top Bar modules overflow horizontal space (`TrayGrid` | `DropdownList` | `InlinePager`).
    pub topbar_overflow_style: TopBarOverflowStyle,
    /// Global default for custom Top Bar shortcut pills: `true` = compact icon-only, `false` = icon + label.
    pub topbar_shortcuts_icon_only: bool,
    pub show_topbar_battery: bool,
    pub show_topbar_date: bool,
    /// Modular Top Bar widgets (ALL individually customizable in Zly Settings!):
    pub show_topbar_health: bool,
    pub show_topbar_cpu: bool,
    pub show_topbar_gpu: bool,
    pub show_topbar_ram: bool,
    pub show_topbar_vram: bool,
    pub show_topbar_gpu_temp: bool,
    pub show_topbar_gpu_power: bool,
    pub show_topbar_fps: bool,
    pub show_topbar_fps_value: bool,
    pub show_topbar_fps_1low: bool,
    pub show_topbar_fps_frametime: bool,
    pub show_fps_hud_overlay: bool,
    pub show_fps_graph: bool,
    pub show_fps_lows: bool,
    pub show_fps_stutters: bool,
    pub show_fps_usage_strip: bool,
    pub show_topbar_net: bool,
    pub show_topbar_net_jitter: bool,
    pub show_topbar_net_speed: bool,
    pub ping_target_idx: u8,
    pub show_topbar_media: bool,
    pub show_media_prev_next: bool,
    pub show_media_play_pause: bool,
    pub show_media_seek_btns: bool,
    pub media_seek_seconds: u8,
    pub audio_volume_step: u8,
    pub show_topbar_screenshot: bool,
    pub show_topbar_recorder: bool,
    pub recorder_fps: u8,
    pub recorder_quality: u8,
    pub recorder_cursor: bool,
    pub show_topbar_clipboard: bool,
    pub show_topbar_color_picker: bool,
    pub show_topbar_focus_timer: bool,
    pub focus_timer_minutes: u8,
    pub show_topbar_keep_awake: bool,
    pub show_topbar_terminal: bool,
    pub show_topbar_mixer_icon: bool,
    pub show_topbar_wifi: bool,
    pub show_topbar_volume: bool,
    pub show_topbar_switcher: bool,
    pub show_topbar_search: bool,
    pub show_topbar_dock_btn: bool,
    pub clock_24h: bool,
    pub clock_show_seconds: bool,
    pub telemetry_poll_ms: u16,
    /// Modular sub-UI toggles INSIDE System Monitor popover:
    pub show_mon_cpu: bool,
    pub show_mon_gpu: bool,
    pub show_mon_vram: bool,
    pub show_mon_ram: bool,
    pub show_mon_temps_fan: bool,
    pub show_mon_disk: bool,
    pub show_health_footer: bool,
    pub show_fps_footer: bool,
    pub show_net_footer: bool,
    pub show_cc_footer: bool,
    /// Modular sub-UI toggles INSIDE Network & Ping popover:
    pub show_net_speed: bool,
    pub show_net_ping: bool,
    pub show_net_stutters: bool,
    pub show_net_ip: bool,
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
    /// Visual presentation of Zly Mission Control (`LivePreview` default vs `IconCards`).
    pub mission_control_style: MissionControlStyle,
    /// Enables Zly's Liquid TopBar Morph Snap Drop-Zone + Ghost Preview when dragging windows upward.
    pub enable_topbar_snap_zone: bool,
    /// Shows Zly's Quick Second-Window Picker (Snap Assist) in the remaining empty zone after snapping.
    pub enable_snap_assist: bool,
    /// Intercepts 3/4-finger Precision Touchpad swipes to drive Zly Mission Control & window switching.
    pub enable_touchpad_gestures: bool,
    /// Applies unified Zly Theme Color to external captioned Windows apps' titlebars & borders (ZERO XAML popup touch!).
    pub style_external_windows: bool,
    /// Replaces Windows Desktop right-click with Zly's Liquid Glass Context Menu (Shift+RClick for Windows).
    pub enable_desktop_context_menu: bool,
    /// Plays real 12x24 curved macOS Genie minimize funnel into the Dock when minimizing windows.
    pub enable_genie_animation: bool,
    /// Intercepts Windows 11 Toast Notifications and renders Zly's own Liquid Glass macOS Banners.
    pub enable_zly_notifications: bool,
    /// Suppresses native Windows 11 side toast popups so notifications ONLY appear in Zly's UI.
    pub suppress_windows_native_toasts: bool,
    /// Controls whether floating notification banners appear on the main screen (when off, still logs to Notification Center).
    pub notif_show_banners: bool,
    /// Controls whether the sender application's native icon is displayed beside notifications.
    pub notif_show_app_icon: bool,
    /// Dedicated calm Liquid Glass intensity for Notification banners & drawer (`0..=100`, default `24` — matches Top Bar!).
    pub notif_glass_percent: u8,
    /// Compact 2-line minimal notification card layout.
    pub notif_compact_mode: bool,
    /// Auto-dismiss lifetime for floating notification banners in seconds (`3..=12`, default `5`).
    pub notif_duration_secs: u8,
    /// Maximum number of stacked floating banners visible on screen at once (`1..=5`, default `3`).
    pub notif_max_banners: u8,
    /// Graphics adapter preference (`WindowsDefault` iGPU matching DWM vs `HighPerformance` dGPU; applies on restart).
    pub gpu_preference: GpuPreference,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            squircle_icons: false,
            glass_mode: GlassMode::CarbonGlass,
            liquid_percent: 28,
            dock_liquid_percent: 34,
            popover_glass_percent: 28,
            sync_popover_with_topbar: true,
            popover_style: PopoverStyleMode::Monolith,
            rim_optics_preset: RimOpticsPreset::MacOsTahoe,
            rim_optics_scope: RimOpticsScope::DockOnly,
            rim_refract_pct: 42,
            rim_bevel_pct: 42,
            rim_specular_pct: 72,
            rim_depth_pct: 22,
            surface_theme: SurfaceTheme::AegisCarbon,
            popover_theme: None,
            desktop_menu: DesktopMenuConfig::default(),
            dock_theme: SurfaceTheme::AegisCarbon,
            dock_style: DockStyle::FloatingPill,
            dock_app_harmony: true,
            dock_harmony_opacity: 94,
            dock_harmony_blur: false,
            dock_bottom_gap: 2,
            dock_icon_spacing: 8,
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
            dock_pinned_order: Vec::new(),
            topbar_glass_percent: 24,
            topbar_overflow_style: TopBarOverflowStyle::TrayGrid,
            topbar_shortcuts_icon_only: false,
            show_topbar_battery: true,
            show_topbar_date: true,
            show_topbar_health: true,
            show_topbar_cpu: true,
            show_topbar_gpu: true,
            show_topbar_ram: true,
            show_topbar_vram: false,
            show_topbar_gpu_temp: false,
            show_topbar_gpu_power: false,
            show_topbar_fps: true,
            show_topbar_fps_value: true,
            show_topbar_fps_1low: false,
            show_topbar_fps_frametime: false,
            show_fps_hud_overlay: false,
            show_fps_graph: true,
            show_fps_lows: true,
            show_fps_stutters: true,
            show_fps_usage_strip: true,
            show_topbar_net: false,
            show_topbar_net_jitter: false,
            show_topbar_net_speed: false,
            ping_target_idx: 0,
            show_topbar_media: true,
            show_media_prev_next: true,
            show_media_play_pause: true,
            show_media_seek_btns: false,
            media_seek_seconds: 10,
            audio_volume_step: 5,
            show_topbar_screenshot: true,
            show_topbar_recorder: true,
            recorder_fps: 30,
            recorder_quality: 0,
            recorder_cursor: true,
            show_topbar_clipboard: true,
            show_topbar_color_picker: true,
            show_topbar_focus_timer: false,
            focus_timer_minutes: 25,
            show_topbar_keep_awake: false,
            show_topbar_terminal: false,
            show_topbar_mixer_icon: true,
            show_topbar_wifi: true,
            show_topbar_volume: true,
            show_topbar_switcher: true,
            show_topbar_search: false,
            show_topbar_dock_btn: false,
            clock_24h: true,
            clock_show_seconds: false,
            telemetry_poll_ms: 1000,
            show_mon_cpu: true,
            show_mon_gpu: true,
            show_mon_vram: true,
            show_mon_ram: true,
            show_mon_temps_fan: true,
            show_mon_disk: true,
            show_health_footer: true,
            show_fps_footer: true,
            show_net_footer: true,
            show_cc_footer: true,
            show_net_speed: true,
            show_net_ping: true,
            show_net_stutters: true,
            show_net_ip: true,
            show_net_wifi_list: true,
            show_net_bluetooth: true,
            keep_awake_enabled: false,
            show_hidden: false,
            show_topbar: true,
            show_dock: true,
            hide_native_taskbar: true,
            block_windows_snap_bar: true,
            mission_control_style: MissionControlStyle::LivePreview,
            enable_topbar_snap_zone: true,
            enable_snap_assist: true,
            enable_touchpad_gestures: true,
            style_external_windows: false,
            enable_desktop_context_menu: true,
            enable_genie_animation: true,
            enable_zly_notifications: true,
            suppress_windows_native_toasts: true,
            notif_show_banners: true,
            notif_show_app_icon: true,
            notif_glass_percent: 24,
            notif_compact_mode: false,
            notif_duration_secs: 5,
            notif_max_banners: 3,
            gpu_preference: GpuPreference::WindowsDefault,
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
        if self.sync_popover_with_topbar {
            self.topbar_glass_mix()
        } else {
            (self.popover_glass_percent as f32 / 100.0).clamp(0.0, 1.0)
        }
    }

    #[inline]
    pub fn topbar_glass_mix(&self) -> f32 {
        (self.topbar_glass_percent as f32 / 100.0).clamp(0.0, 1.0)
    }

    #[inline]
    pub fn notif_glass_mix(&self) -> f32 {
        if self.sync_popover_with_topbar {
            self.topbar_glass_mix()
        } else {
            (self.notif_glass_percent as f32 / 100.0).clamp(0.0, 1.0)
        }
    }

    /// Applies one of the 4 built-in Rim Reflection/Refraction presets and syncs all 4 sliders.
    pub fn apply_rim_preset(&mut self, preset: RimOpticsPreset) {
        self.rim_optics_preset = preset;
        if preset != RimOpticsPreset::Custom {
            let (r, b, s, d) = preset.slider_values();
            self.rim_refract_pct = r;
            self.rim_bevel_pct = b;
            self.rim_specular_pct = s;
            self.rim_depth_pct = d;
        }
    }

    /// Detects whether current sliders match a preset or `Custom`.
    pub fn sync_rim_preset_from_sliders(&mut self) {
        let cur = (
            self.rim_refract_pct,
            self.rim_bevel_pct,
            self.rim_specular_pct,
            self.rim_depth_pct,
        );
        for p in RimOpticsPreset::SELECTABLE {
            if p.slider_values() == cur {
                self.rim_optics_preset = p;
                return;
            }
        }
        self.rim_optics_preset = RimOpticsPreset::Custom;
    }

    #[inline]
    pub fn raw_rim_optics(&self) -> [f32; 4] {
        [
            (self.rim_refract_pct as f32 / 100.0).clamp(0.0, 1.0),
            (self.rim_bevel_pct as f32 / 100.0).clamp(0.0, 1.0),
            (self.rim_specular_pct as f32 / 100.0).clamp(0.0, 1.0),
            (self.rim_depth_pct as f32 / 100.0).clamp(0.0, 1.0),
        ]
    }

    /// Clean calm macOS Classic hairline fallback for surfaces excluded by `rim_optics_scope`.
    pub const CALM_CLASSIC_RIM: [f32; 4] = [0.0, 0.12, 0.48, 0.0];

    #[inline]
    pub fn dock_rim_optics(&self) -> [f32; 4] {
        self.raw_rim_optics()
    }

    #[inline]
    pub fn popover_rim_optics(&self) -> [f32; 4] {
        if self.rim_optics_scope.applies_to_popovers() {
            self.raw_rim_optics()
        } else {
            Self::CALM_CLASSIC_RIM
        }
    }

    #[inline]
    pub fn window_rim_optics(&self) -> [f32; 4] {
        if self.rim_optics_scope.applies_to_windows() {
            self.raw_rim_optics()
        } else {
            Self::CALM_CLASSIC_RIM
        }
    }

    #[inline]
    pub fn any_live_glass(&self) -> bool {
        self.liquid_percent > 0
            || self.dock_liquid_percent > 0
            || self.popover_glass_percent > 0
            || self.topbar_glass_percent > 0
            || self.notif_glass_percent > 0
            || self.dock_app_harmony
    }

    #[inline]
    pub fn palette(&self) -> ThemePalette {
        self.surface_theme.palette()
    }

    #[inline]
    pub fn popover_palette(&self) -> ThemePalette {
        self.popover_theme.unwrap_or(self.surface_theme).palette()
    }
}

/// Where a custom user-defined Desktop Right-Click Menu item appears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextMenuScope {
    EmptyDesktop = 0,
    FileOrFolder = 1,
    Both = 2,
}

impl ContextMenuScope {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::FileOrFolder,
            2 => Self::Both,
            _ => Self::EmptyDesktop,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn cycle_next(self) -> Self {
        match self {
            Self::EmptyDesktop => Self::FileOrFolder,
            Self::FileOrFolder => Self::Both,
            Self::Both => Self::EmptyDesktop,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::EmptyDesktop => "Desktop",
            Self::FileOrFolder => "Files",
            Self::Both => "Both",
        }
    }

    #[inline]
    pub fn matches_empty(self) -> bool {
        matches!(self, Self::EmptyDesktop | Self::Both)
    }

    #[inline]
    pub fn matches_item(self) -> bool {
        matches!(self, Self::FileOrFolder | Self::Both)
    }
}

/// Custom user-added Desktop Right-Click Menu action (executable, script, folder, or file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomContextMenuItem {
    pub label: String,
    pub command: String,
    pub args: String,
    pub scope: ContextMenuScope,
}

/// Full customization config for Zly's Liquid Glass Desktop Right-Click Menu (`context_menu.txt`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopMenuConfig {
    pub show_new_folder: bool,
    pub show_new_text_file: bool,
    pub show_spotlight: bool,
    pub show_terminal: bool,
    pub show_desktop_folder: bool,
    pub show_cycle_glass: bool,
    pub show_zly_settings: bool,
    pub show_personalize: bool,
    pub show_refresh: bool,
    pub show_item_terminal: bool,
    pub show_item_reveal: bool,
    pub show_item_copy_path: bool,
    pub show_item_properties: bool,
    pub custom_items: Vec<CustomContextMenuItem>,
}

impl Default for DesktopMenuConfig {
    fn default() -> Self {
        Self {
            show_new_folder: true,
            show_new_text_file: true,
            show_spotlight: true,
            show_terminal: true,
            show_desktop_folder: true,
            show_cycle_glass: true,
            show_zly_settings: true,
            show_personalize: true,
            show_refresh: true,
            show_item_terminal: true,
            show_item_reveal: true,
            show_item_copy_path: true,
            show_item_properties: true,
            custom_items: Vec::new(),
        }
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


#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomAppSlot {
    pub show_in_topbar: bool,
    pub label: String,
    pub command: String,
    /// Optional user-selected custom logo image/icon path (PNG/JPG/WEBP/BMP/ICO/EXE).
    /// When `None`, Zly automatically extracts the native file/exe/folder icon or website favicon!
    pub custom_icon: Option<String>,
    /// Optional per-shortcut override for Top Bar icon-only display:
    /// `None` inherits `settings.topbar_shortcuts_icon_only`, `Some(true)` = icon only, `Some(false)` = icon + label.
    pub icon_only: Option<bool>,
}

impl CustomAppSlot {
    /// Returns whether this shortcut should render as a compact icon-only button on the Top Bar.
    #[inline]
    pub fn effective_icon_only(&self, global_icon_only: bool) -> bool {
        self.icon_only.unwrap_or(global_icon_only)
    }

    /// Returns the active icon lookup key for `GlassRenderer` / `AsyncIconLoader`:
    /// user's manual custom logo override takes priority over auto-resolved `command` icon/favicon!
    pub fn effective_icon_key(&self) -> Option<String> {
        if let Some(ref custom) = self.custom_icon {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
        let cmd = self.command.trim();
        if cmd.is_empty() {
            None
        } else {
            Some(cmd.to_owned())
        }
    }
}

/// Detects whether a shortcut target looks like a web URL or bare domain (e.g. `youtube.com`, `https://github.com`).
/// Returns `Some(normalized_url)` with `https://` prefix if it's a web URL, else `None`.
pub fn detect_web_url(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.contains(' ') {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(t.to_owned());
    }
    if lower.starts_with("www.") {
        return Some(format!("https://{t}"));
    }
    // Bare domain like `github.com`, `youtube.com/watch?...` — never confuse with `.exe`/`.lnk`/local paths!
    if !t.contains('\\') && !t.contains(':') && !std::path::Path::new(t).exists() {
        let host = t.split('/').next().unwrap_or("");
        if let Some((_, tld)) = host.rsplit_once('.')
            && tld.len() >= 2
            && tld.len() <= 8
            && tld.chars().all(|c| c.is_ascii_alphabetic())
            && !matches!(
                tld.to_ascii_lowercase().as_str(),
                "exe" | "lnk" | "bat" | "cmd" | "msi" | "ps1" | "txt" | "pdf" | "png" | "jpg"
                    | "jpeg" | "ico" | "webp" | "zip" | "rar" | "dll" | "rs" | "py" | "js" | "ts"
            )
        {
            return Some(format!("https://{t}"));
        }
    }
    None
}

pub const APP_SLOT_PRESETS: [(&str, &str); 10] = [
    ("Terminal", "wt.exe"),
    ("CMD", "cmd.exe"),
    ("Explorer", "explorer.exe"),
    ("Task Mgr", "taskmgr.exe"),
    ("Calc", "calc.exe"),
    ("Notepad", "notepad.exe"),
    ("Chrome", "chrome.exe"),
    ("VS Code", "code"),
    ("Snip", "ms-screenclip:"),
    ("Control", "control.exe"),
];

pub fn default_app_slots() -> Vec<CustomAppSlot> {
    vec![
        CustomAppSlot { show_in_topbar: false, label: "Terminal".into(), command: "wt.exe".into(), custom_icon: None, icon_only: None },
        CustomAppSlot { show_in_topbar: false, label: "CMD".into(), command: "cmd.exe".into(), custom_icon: None, icon_only: None },
        CustomAppSlot { show_in_topbar: false, label: "Explorer".into(), command: "explorer.exe".into(), custom_icon: None, icon_only: None },
        CustomAppSlot { show_in_topbar: false, label: "Task Mgr".into(), command: "taskmgr.exe".into(), custom_icon: None, icon_only: None },
        CustomAppSlot { show_in_topbar: false, label: "Calc".into(), command: "calc.exe".into(), custom_icon: None, icon_only: None },
        CustomAppSlot { show_in_topbar: false, label: "Notepad".into(), command: "notepad.exe".into(), custom_icon: None, icon_only: None },
    ]
}

pub fn cycle_app_slot_preset(slot: &mut CustomAppSlot) {
    let cur = APP_SLOT_PRESETS
        .iter()
        .position(|(_, cmd)| cmd.eq_ignore_ascii_case(&slot.command))
        .unwrap_or(APP_SLOT_PRESETS.len() - 1);
    let (lbl, cmd) = APP_SLOT_PRESETS[(cur + 1) % APP_SLOT_PRESETS.len()];
    slot.label = lbl.to_owned();
    slot.command = cmd.to_owned();
    slot.custom_icon = None;
}


/// Debounced persistence guard preventing synchronous disk writes on every 144Hz slider drag frame.
/// Marks settings dirty during continuous drags and guarantees flush on mouse release, debounce expiry, or quit.
pub struct SettingsSaveScheduler {
    dirty_since: Option<Instant>,
    debounce: Duration,
}

impl SettingsSaveScheduler {
    pub fn new(debounce: Duration) -> Self {
        Self {
            dirty_since: None,
            debounce,
        }
    }

    #[inline]
    pub fn mark_dirty(&mut self) {
        self.dirty_since = Some(Instant::now());
    }

    #[cfg(test)]
    #[inline]
    pub fn is_dirty(&self) -> bool {
        self.dirty_since.is_some()
    }

    /// Flushes to disk if at least `debounce` has elapsed since the last mutation.
    pub fn flush_if_due(&mut self, settings: &UserSettings) -> bool {
        if let Some(since) = self.dirty_since
            && since.elapsed() >= self.debounce
        {
            self.dirty_since = None;
            save_settings(settings);
            return true;
        }
        false
    }

    /// Immediately flushes pending settings to disk (used on mouse-up and shell shutdown).
    pub fn flush_now(&mut self, settings: &UserSettings) -> bool {
        if self.dirty_since.take().is_some() {
            save_settings(settings);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_scheduler_tracks_dirty_and_respects_debounce() {
        let mut sched = SettingsSaveScheduler::new(Duration::from_secs(60));
        assert!(!sched.is_dirty());
        sched.mark_dirty();
        assert!(sched.is_dirty());
        // Not due yet with 60s debounce
        assert!(!sched.flush_if_due(&UserSettings::default()));
        assert!(sched.is_dirty());
    }

    #[test]
    fn default_settings_glass_mix_bounds_are_valid() {
        let s = UserSettings::default();
        assert!((0.0..=1.0).contains(&s.global_glass_mix()));
        assert!((0.0..=1.0).contains(&s.dock_glass_mix()));
        assert!((0.0..=1.0).contains(&s.popover_glass_mix()));
        assert!((0.0..=1.0).contains(&s.topbar_glass_mix()));
        assert!((0.0..=1.0).contains(&s.notif_glass_mix()));
        assert_eq!(s.popover_glass_mix(), s.topbar_glass_mix());
    }

    #[test]
    fn rim_optics_presets_and_scope_routing_work() {
        let mut s = UserSettings::default();
        s.apply_rim_preset(RimOpticsPreset::MacOsClassic);
        assert_eq!(s.rim_refract_pct, 0);
        assert_eq!(s.rim_depth_pct, 0);
        assert_eq!(s.rim_optics_preset, RimOpticsPreset::MacOsClassic);

        s.apply_rim_preset(RimOpticsPreset::ZlyCrystal);
        assert_eq!(s.rim_refract_pct, 100);
        s.rim_optics_scope = RimOpticsScope::DockOnly;
        assert_eq!(s.dock_rim_optics()[0], 1.0);
        assert_eq!(s.popover_rim_optics(), UserSettings::CALM_CLASSIC_RIM);
        assert_eq!(s.window_rim_optics(), UserSettings::CALM_CLASSIC_RIM);

        s.rim_optics_scope = RimOpticsScope::DockAndPopovers;
        assert_eq!(s.popover_rim_optics()[0], 1.0);
        assert_eq!(s.window_rim_optics(), UserSettings::CALM_CLASSIC_RIM);

        s.rim_optics_scope = RimOpticsScope::AllGlass;
        assert_eq!(s.window_rim_optics()[0], 1.0);

        s.rim_refract_pct = 55;
        s.sync_rim_preset_from_sliders();
        assert_eq!(s.rim_optics_preset, RimOpticsPreset::Custom);

        assert_eq!(s.popover_style, PopoverStyleMode::Monolith);
        assert_eq!(PopoverStyleMode::from_u8(1), PopoverStyleMode::FlatCards);
        assert_eq!(PopoverStyleMode::from_u8(0), PopoverStyleMode::Monolith);
    }

    #[test]
    fn ultra_dark_themes_and_independent_popover_theme_work() {
        assert_eq!(SurfaceTheme::ALL.len(), 10);
        assert_eq!(SurfaceTheme::from_u8(8), SurfaceTheme::VoidOled);
        assert_eq!(SurfaceTheme::from_u8(9), SurfaceTheme::PitchCarbon);
        assert_eq!(SurfaceTheme::VoidOled.palette().canvas, [0, 0, 0]);
        assert!(SurfaceTheme::PitchCarbon.palette().surface[0] < SurfaceTheme::AegisCarbon.palette().surface[0]);

        let mut s = UserSettings::default();
        assert_eq!(s.popover_palette().surface, s.palette().surface);
        s.popover_theme = Some(SurfaceTheme::VoidOled);
        assert_eq!(s.popover_palette().canvas, [0, 0, 0]);
        assert_ne!(s.popover_palette().surface, s.palette().surface);
    }

    #[test]
    fn url_detection_and_custom_slot_icon_priority_work() {
        assert_eq!(
            detect_web_url("https://github.com/Emirisr"),
            Some("https://github.com/Emirisr".to_owned())
        );
        assert_eq!(
            detect_web_url("youtube.com"),
            Some("https://youtube.com".to_owned())
        );
        assert_eq!(detect_web_url("wt.exe"), None);
        assert_eq!(detect_web_url(r"C:\Tools\app.exe"), None);

        let mut sl = CustomAppSlot {
            show_in_topbar: true,
            label: "GitHub".into(),
            command: "github.com".into(),
            custom_icon: None,
            icon_only: None,
        };
        assert_eq!(sl.effective_icon_key().as_deref(), Some("github.com"));
        assert!(!sl.effective_icon_only(false));
        assert!(sl.effective_icon_only(true));
        sl.icon_only = Some(true);
        assert!(sl.effective_icon_only(false));
        sl.icon_only = Some(false);
        assert!(!sl.effective_icon_only(true));
        sl.custom_icon = Some(r"C:\icons\gh.png".into());
        assert_eq!(sl.effective_icon_key().as_deref(), Some(r"C:\icons\gh.png"));
    }
}
