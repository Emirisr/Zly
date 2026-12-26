//! Lightweight, zero-dependency persistence for Zly user settings, unified whole-UI ThemePalettes, and Places.

mod persistence;
mod settings;
mod theme;

pub use persistence::{
    default_hotkeys, default_places, load_app_slots, load_hotkeys, load_places, load_settings,
    save_app_slots, save_desktop_menu_config, save_hotkeys, save_places, save_settings,
};
pub use settings::{
    ContextMenuScope, CustomAppSlot, CustomContextMenuItem, DesktopMenuConfig, PlaceKind,
    SavedPlace, SettingsSaveScheduler, UserSettings, cycle_app_slot_preset, detect_web_url,
};
pub use theme::{
    DockStyle, GlassMode, GpuPreference, MissionControlStyle, PopoverStyleMode, RimOpticsPreset,
    RimOpticsScope, SurfaceTheme, ThemePalette, TopBarOverflowStyle,
};
