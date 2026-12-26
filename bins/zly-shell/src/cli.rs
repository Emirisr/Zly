//! Command-line argument parsing and startup override application for `zly-shell`.

use std::path::PathBuf;

use crate::settings_window::{ModuleSubPage, SettingsSection};
use crate::spotlight::SettingsTab;
use crate::storage::{
    DockStyle, GlassMode, PopoverStyleMode, RimOpticsPreset, SurfaceTheme, UserSettings,
};

#[derive(Debug, Default)]
pub struct CliOptions {
    pub screenshot_out: Option<PathBuf>,
    pub screenshot_topbar: Option<PathBuf>,
    pub screenshot_dock: Option<PathBuf>,
    pub screenshot_cc: Option<PathBuf>,
    pub screenshot_switcher: Option<PathBuf>,
    pub screenshot_context_menu: Option<PathBuf>,
    pub screenshot_chrome: Option<PathBuf>,
    pub screenshot_notif: Option<PathBuf>,
    pub screenshot_notif_center: Option<PathBuf>,
    pub screenshot_settings_win: Option<PathBuf>,
    pub screenshot_network: Option<PathBuf>,
    pub screenshot_audio: Option<PathBuf>,
    pub screenshot_health: Option<PathBuf>,
    pub screenshot_fps: Option<PathBuf>,
    pub screenshot_clipboard: Option<PathBuf>,
    pub screenshot_power: Option<PathBuf>,
    pub screenshot_overflow: Option<PathBuf>,
    pub overflow_style_override: Option<crate::storage::TopBarOverflowStyle>,
    pub screenshot_snap: Option<PathBuf>,
    pub mission_style_override: Option<crate::storage::MissionControlStyle>,
    pub muted_preview: bool,
    pub screenshot_genie: Option<PathBuf>,
    pub genie_progress_override: f32,
    pub harmony_preview: bool,
    pub dock_style_override: Option<DockStyle>,
    pub rim_preset_override: Option<RimOpticsPreset>,
    pub popover_style_override: Option<PopoverStyleMode>,
    pub settings_section_override: Option<SettingsSection>,
    pub initial_query: Option<String>,
    pub browse_folder: Option<PathBuf>,
    pub open_settings: bool,
    pub settings_tab_override: Option<SettingsTab>,
    pub safe_preview: bool,
    pub diag_trace: bool,
    pub bench_notifs: u32,
    pub glass_override: Option<GlassMode>,
    pub liquid_override: Option<u8>,
    pub mag_override: Option<u8>,
    pub theme_override: Option<SurfaceTheme>,
}

impl CliOptions {
    pub fn parse(args: &[String]) -> Self {
        let mut opts = Self {
            genie_progress_override: 0.55,
            harmony_preview: args.iter().any(|a| a == "--harmony-preview"),
            muted_preview: args.iter().any(|a| a == "--muted-preview"),
            ..Self::default()
        };

        let mut i = 1;
        while i < args.len() {
            match args[i].as_str() {
                "--screenshot" if i + 1 < args.len() => {
                    opts.screenshot_out = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-topbar" if i + 1 < args.len() => {
                    opts.screenshot_topbar = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-dock" if i + 1 < args.len() => {
                    opts.screenshot_dock = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-cc" if i + 1 < args.len() => {
                    opts.screenshot_cc = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-switcher" if i + 1 < args.len() => {
                    opts.screenshot_switcher = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-context-menu" if i + 1 < args.len() => {
                    opts.screenshot_context_menu = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-chrome" if i + 1 < args.len() => {
                    opts.screenshot_chrome = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-notifications" if i + 1 < args.len() => {
                    opts.screenshot_notif = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-notif-center" if i + 1 < args.len() => {
                    opts.screenshot_notif_center = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-settings-win" if i + 1 < args.len() => {
                    opts.screenshot_settings_win = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-network" if i + 1 < args.len() => {
                    opts.screenshot_network = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-audio" if i + 1 < args.len() => {
                    opts.screenshot_audio = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-health" if i + 1 < args.len() => {
                    opts.screenshot_health = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-fps" if i + 1 < args.len() => {
                    opts.screenshot_fps = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-clipboard" if i + 1 < args.len() => {
                    opts.screenshot_clipboard = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-power" if i + 1 < args.len() => {
                    opts.screenshot_power = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-overflow" if i + 1 < args.len() => {
                    opts.screenshot_overflow = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--screenshot-snap" if i + 1 < args.len() => {
                    opts.screenshot_snap = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--mission-style" if i + 1 < args.len() => {
                    opts.mission_style_override = Some(match args[i + 1].as_str() {
                        "icons" | "1" => crate::storage::MissionControlStyle::IconCards,
                        _ => crate::storage::MissionControlStyle::LivePreview,
                    });
                    i += 2;
                }
                "--overflow-style" if i + 1 < args.len() => {
                    opts.overflow_style_override = Some(match args[i + 1].as_str() {
                        "list" | "1" => crate::storage::TopBarOverflowStyle::DropdownList,
                        "pager" | "2" => crate::storage::TopBarOverflowStyle::InlinePager,
                        _ => crate::storage::TopBarOverflowStyle::TrayGrid,
                    });
                    i += 2;
                }
                "--screenshot-genie" if i + 1 < args.len() => {
                    opts.screenshot_genie = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--genie-progress" if i + 1 < args.len() => {
                    if let Ok(v) = args[i + 1].parse::<f32>() {
                        opts.genie_progress_override = v.clamp(0.0, 0.99);
                    }
                    i += 2;
                }
                "--full-width-dock" => {
                    opts.dock_style_override = Some(DockStyle::FullWidthFlat);
                    i += 1;
                }
                "--dock-style" if i + 1 < args.len() => {
                    opts.dock_style_override = match args[i + 1].as_str() {
                        "glass" | "1" => Some(DockStyle::FullWidthGlass),
                        "flat" | "2" => Some(DockStyle::FullWidthFlat),
                        _ => Some(DockStyle::FloatingPill),
                    };
                    i += 2;
                }
                "--rim-preset" if i + 1 < args.len() => {
                    opts.rim_preset_override = match args[i + 1].as_str() {
                        "classic" | "macos" | "0" => Some(RimOpticsPreset::MacOsClassic),
                        "tahoe" | "1" => Some(RimOpticsPreset::MacOsTahoe),
                        "crystal" | "3d" | "2" => Some(RimOpticsPreset::ZlyCrystal),
                        "flat" | "3" => Some(RimOpticsPreset::FlatClean),
                        _ => None,
                    };
                    i += 2;
                }
                "--popover-style" if i + 1 < args.len() => {
                    opts.popover_style_override = match args[i + 1].as_str() {
                        "cards" | "flat" | "1" => Some(PopoverStyleMode::FlatCards),
                        _ => Some(PopoverStyleMode::Monolith),
                    };
                    i += 2;
                }
                "--section" if i + 1 < args.len() => {
                    opts.settings_section_override = match args[i + 1].as_str() {
                        "rim" | "optics" => Some(SettingsSection::RimOptics),
                        "popovers" | "popover" => Some(SettingsSection::PopoverAppearance),
                        "context-menu" | "rclick" | "menu" => {
                            Some(SettingsSection::DesktopMenuCustomize)
                        }
                        "dock" | "1" => Some(SettingsSection::Dock),
                        "windows" | "snap" => Some(SettingsSection::WindowsSnap),
                        "notifications" | "notif" => Some(SettingsSection::Notifications),
                        "modules" | "topbar" | "2" => Some(SettingsSection::ModulesHub),
                        "hardware" => Some(SettingsSection::ModuleDetail(ModuleSubPage::Hardware)),
                        "fps" => Some(SettingsSection::ModuleDetail(ModuleSubPage::FpsTelemetry)),
                        "network" => {
                            Some(SettingsSection::ModuleDetail(ModuleSubPage::NetworkPing))
                        }
                        "media" => Some(SettingsSection::ModuleDetail(ModuleSubPage::MediaAudio)),
                        "capture" => {
                            Some(SettingsSection::ModuleDetail(ModuleSubPage::CaptureStudio))
                        }
                        "dev" => Some(SettingsSection::ModuleDetail(ModuleSubPage::DevAnalyst)),
                        "apps" => Some(SettingsSection::ModuleDetail(ModuleSubPage::AppShortcuts)),
                        "clock" => Some(SettingsSection::ModuleDetail(ModuleSubPage::ClockBar)),
                        "shortcuts" | "keys" | "4" => Some(SettingsSection::Shortcuts),
                        "system" | "5" => Some(SettingsSection::System),
                        _ => Some(SettingsSection::Appearance),
                    };
                    i += 2;
                }
                "--query" if i + 1 < args.len() => {
                    opts.initial_query = Some(args[i + 1].clone());
                    i += 2;
                }
                "--folder" if i + 1 < args.len() => {
                    opts.browse_folder = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--glass" if i + 1 < args.len() => {
                    opts.glass_override = Some(GlassMode::from_str(&args[i + 1]));
                    i += 2;
                }
                "--liquid" if i + 1 < args.len() => {
                    if let Ok(v) = args[i + 1].parse::<u8>() {
                        opts.liquid_override = Some(v.min(100));
                    }
                    i += 2;
                }
                "--mag" if i + 1 < args.len() => {
                    if let Ok(v) = args[i + 1].parse::<u8>() {
                        opts.mag_override = Some(v.min(100));
                    }
                    i += 2;
                }
                "--theme" if i + 1 < args.len() => {
                    if let Ok(v) = args[i + 1].parse::<u8>() {
                        opts.theme_override = Some(SurfaceTheme::from_u8(v));
                    }
                    i += 2;
                }
                "--settings" => {
                    opts.open_settings = true;
                    i += 1;
                }
                "--tab" if i + 1 < args.len() => {
                    opts.settings_tab_override = match args[i + 1].as_str() {
                        "1" | "dock" => Some(SettingsTab::Dock),
                        "2" | "system" | "topbar" => Some(SettingsTab::TopBarSystem),
                        _ => Some(SettingsTab::Appearance),
                    };
                    i += 2;
                }
                "--safe-preview" => {
                    opts.safe_preview = true;
                    i += 1;
                }
                "--diag" => {
                    opts.diag_trace = true;
                    i += 1;
                }
                "--bench-notifs" if i + 1 < args.len() => {
                    if let Ok(n) = args[i + 1].parse::<u32>() {
                        opts.bench_notifs = n;
                        opts.diag_trace = true;
                    }
                    i += 2;
                }
                _ => i += 1,
            }
        }
        opts
    }

    pub fn apply_overrides(&self, settings: &mut UserSettings) {
        if self.safe_preview {
            settings.hide_native_taskbar = false;
            settings.block_windows_snap_bar = false;
            settings.reserve_dock_work_area = false;
            settings.enable_zly_notifications = false;
        }
        if self.bench_notifs > 0 {
            settings.hide_native_taskbar = false;
            settings.reserve_dock_work_area = false;
            settings.enable_zly_notifications = true;
            settings.notif_show_banners = true;
        }
        if let Some(g) = self.glass_override {
            settings.glass_mode = g;
            settings.liquid_percent = g.default_percent();
            settings.dock_liquid_percent = g.default_percent();
        }
        if let Some(pct) = self.liquid_override {
            settings.liquid_percent = pct;
            settings.dock_liquid_percent = pct;
            settings.popover_glass_percent = pct;
            settings.glass_mode = if pct == 0 {
                GlassMode::Matte
            } else if pct >= 85 {
                GlassMode::ClearGlass
            } else {
                GlassMode::CarbonGlass
            };
        }
        if let Some(m) = self.mag_override {
            settings.dock_magnification = m;
        }
        if let Some(th) = self.theme_override {
            settings.surface_theme = th;
            settings.dock_theme = th;
        }
        if let Some(ds) = self.dock_style_override {
            settings.dock_style = ds;
        }
        if let Some(rp) = self.rim_preset_override {
            settings.apply_rim_preset(rp);
        }
        if let Some(ps) = self.popover_style_override {
            settings.popover_style = ps;
        }
        if let Some(ms) = self.mission_style_override {
            settings.mission_control_style = ms;
        }
    }
}
