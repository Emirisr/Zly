//! Theme palettes, glass modes, and dock style enums.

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

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::FloatingPill => "Floating Pill",
            Self::FullWidthGlass => "Full-Width Glass",
            Self::FullWidthFlat => "Full-Width Flat",
        }
    }
}

/// Customizable optical rim reflection / refraction presets (plus automatic `Custom` when sliders move).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RimOpticsPreset {
    /// Authentic macOS Sequoia/Sonoma Frosted Dock: crisp 1px top-lit inner hairline, zero lens distortion.
    MacOsClassic = 0,
    /// Authentic macOS Tahoe Liquid Glass: gentle curved edge refraction + soft specular lip.
    MacOsTahoe = 1,
    /// Sculpted 3D Crystal: bold curved bevel, Snell refraction, subtle chromatic dispersion & TIR depth.
    ZlyCrystal = 2,
    /// Minimal architectural flat frosted/matte surface with whisper-thin hairline.
    FlatClean = 3,
    /// User fine-tuned custom slider values.
    Custom = 4,
}

impl RimOpticsPreset {
    pub const SELECTABLE: [RimOpticsPreset; 4] = [
        Self::MacOsClassic,
        Self::MacOsTahoe,
        Self::ZlyCrystal,
        Self::FlatClean,
    ];

    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::MacOsClassic,
            1 => Self::MacOsTahoe,
            2 => Self::ZlyCrystal,
            3 => Self::FlatClean,
            4 => Self::Custom,
            _ => Self::MacOsTahoe,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::MacOsClassic => "macOS Classic",
            Self::MacOsTahoe => "macOS Tahoe",
            Self::ZlyCrystal => "3D Crystal",
            Self::FlatClean => "Flat Clean",
            Self::Custom => "Custom",
        }
    }

    /// Returns `(refract_pct, bevel_pct, specular_pct, depth_pct)` in `0..=100`.
    pub fn slider_values(self) -> (u8, u8, u8, u8) {
        match self {
            Self::MacOsClassic => (0, 12, 55, 0),
            Self::MacOsTahoe => (42, 42, 72, 22),
            Self::ZlyCrystal => (100, 68, 100, 100),
            Self::FlatClean => (0, 0, 15, 0),
            Self::Custom => (42, 42, 72, 22),
        }
    }
}

/// Target surface scope where custom Rim Reflection / Refraction optics apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RimOpticsScope {
    DockOnly = 0,
    DockAndPopovers = 1,
    AllGlass = 2,
}

impl RimOpticsScope {
    pub const ALL: [RimOpticsScope; 3] = [
        Self::DockOnly,
        Self::DockAndPopovers,
        Self::AllGlass,
    ];

    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::DockOnly,
            2 => Self::AllGlass,
            _ => Self::DockAndPopovers,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::DockOnly => "Dock Only",
            Self::DockAndPopovers => "Dock & Popovers",
            Self::AllGlass => "All Glass",
        }
    }

    #[inline]
    pub fn applies_to_popovers(self) -> bool {
        matches!(self, Self::DockAndPopovers | Self::AllGlass)
    }

    #[inline]
    pub fn applies_to_windows(self) -> bool {
        matches!(self, Self::AllGlass)
    }
}

/// Top Bar popover visual design language (100% zero gradients, calm 1-2 flat matte/smoked tones):
/// - `Monolith`: Seamless TopBar flat surface with subtle 1px hairline dividers and zero inner card boxes.
/// - `FlatCards`: Borderless soft flat 2nd-tone cards on TopBar surface with zero gradients or outlines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverStyleMode {
    Monolith = 0,
    FlatCards = 1,
}

impl PopoverStyleMode {
    pub const ALL: [PopoverStyleMode; 2] = [Self::Monolith, Self::FlatCards];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::FlatCards,
            _ => Self::Monolith,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::Monolith => "Monolith (Dividers)",
            Self::FlatCards => "Flat Cards",
        }
    }
}

/// Top Bar overflow presentation when enabled modules exceed horizontal space:
/// - `TrayGrid` (O2): Windows-tray compact 4-col icon grid popover + hover label footer
/// - `DropdownList` (O1): Vertical icon + label/live-value dropdown popover
/// - `InlinePager` (O3): In-bar page switcher with smooth horizontal slide & crossfade
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopBarOverflowStyle {
    TrayGrid = 0,
    DropdownList = 1,
    InlinePager = 2,
}

impl TopBarOverflowStyle {
    pub const ALL: [TopBarOverflowStyle; 3] = [
        Self::TrayGrid,
        Self::DropdownList,
        Self::InlinePager,
    ];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::DropdownList,
            2 => Self::InlinePager,
            _ => Self::TrayGrid,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::TrayGrid => "Tray Grid",
            Self::DropdownList => "List Menu",
            Self::InlinePager => "Inline Pager",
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

/// 10 Refined Architectural Whole-UI Theme Palettes — from true OLED black to smoked mineral tones.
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
    VoidOled = 8,
    PitchCarbon = 9,
}

impl SurfaceTheme {
    pub const ALL: [SurfaceTheme; 10] = [
        Self::VoidOled,
        Self::PitchCarbon,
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
            8 => Self::VoidOled,
            9 => Self::PitchCarbon,
            _ => Self::AegisCarbon,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::VoidOled => "Void OLED",
            Self::PitchCarbon => "Pitch",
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
            // 0. True Void OLED Black (pure #000000 canvas, ultra-deep #050506 surface)
            Self::VoidOled => ThemePalette {
                canvas: [0x00, 0x00, 0x00],
                surface: [0x05, 0x05, 0x06],
                card: [0x0A, 0x0A, 0x0D],
                elevated: [0x11, 0x11, 0x15],
                hover: [0x18, 0x18, 0x1E],
                pressed: [0x07, 0x07, 0x09],
                border: [0x17, 0x17, 0x1C],
                border_hover: [0x2C, 0x2C, 0x36],
                accent: [0x9A, 0x9A, 0xA4],
            },
            // 0b. Deep Pitch Carbon (darker than Obsidian, softer than pure #000000)
            Self::PitchCarbon => ThemePalette {
                canvas: [0x05, 0x05, 0x07],
                surface: [0x0B, 0x0B, 0x0E],
                card: [0x12, 0x12, 0x17],
                elevated: [0x19, 0x19, 0x20],
                hover: [0x22, 0x22, 0x2B],
                pressed: [0x0E, 0x0E, 0x12],
                border: [0x1E, 0x1E, 0x26],
                border_hover: [0x36, 0x36, 0x42],
                accent: [0xA1, 0xA1, 0xAA],
            },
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
        match self {
            Self::VoidOled => [0x03, 0x03, 0x04],
            Self::PitchCarbon => [0x0E, 0x0E, 0x13],
            _ => self.palette().elevated,
        }
    }
}

/// Mission Control (`Windows` tab & 3/4-finger touchpad swipe) visual presentation mode:
/// - `LivePreview` (Default — Approach 3): Real-time 60-240Hz GPU-to-GPU DWM live window previews.
/// - `IconCards` (Approach 1): Ultra-fast `<1ms` minimal-RAM 256x256 native icon cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissionControlStyle {
    LivePreview = 0,
    IconCards = 1,
}

impl MissionControlStyle {
    pub const ALL: [MissionControlStyle; 2] = [Self::LivePreview, Self::IconCards];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::IconCards,
            _ => Self::LivePreview,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::LivePreview => "Live Preview",
            Self::IconCards => "Icon Cards",
        }
    }
}

/// GPU adapter preference for Zly's DirectComposition shell.
/// - `WindowsDefault`: Matches Windows Desktop/DWM (`LowPower` — display-connected iGPU on hybrid
///   laptops so discrete gaming GPUs stay idle; automatically selects the dGPU on single-GPU PCs).
/// - `HighPerformance`: Runs Zly's compositor on the discrete high-performance GPU (`HighPerformance`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuPreference {
    WindowsDefault = 0,
    HighPerformance = 1,
}

impl GpuPreference {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::HighPerformance,
            _ => Self::WindowsDefault,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::WindowsDefault => "Windows Default (iGPU)",
            Self::HighPerformance => "High Performance (dGPU)",
        }
    }
}
