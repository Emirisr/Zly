//! Standalone Dedicated Zly UI Settings Window (`812 x 600` logical px).
//!
//! 6 Clean, Non-Duplicated Sections:
//! 1. Appearance — Unified 8-palette Theme Color + 4 Liquid Glass sliders
//! 2. Dock & Taskbar — Floating Pill | Full-Width Glass | Full-Width Flat + Adaptive App Harmony + Bottom Gap
//! 3. Top Bar Modules — Individually add/remove every independent Top Bar module
//! 4. Module UI — Modular sub-UI toggles INSIDE Hardware Monitor & Network/Ping popovers!
//! 5. Shortcuts — Interactive Arbitrary Multi-Key Chord Recorder with Live Conflict Detection!
//! 6. System & Alerts — Global Quartz Genie, Desktop Menu, Notifications, Startup & Safe Quit!

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::{HotkeyActionId, HotkeyBinding, Win32Shell};

use crate::storage::{DockStyle, SurfaceTheme, ThemePalette, UserSettings};

pub const SETTINGS_W_LOGICAL: f32 = 816.0;
pub const SETTINGS_H_LOGICAL: f32 = 604.0;
const SIDEBAR_W: f32 = 186.0;
const HEADER_H: f32 = 44.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];
const TEXT_WARN: [u8; 4] = [0xF8, 0x71, 0x71, 0xFF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Appearance,
    Dock,
    TopBar,
    ModuleUi,
    Shortcuts,
    System,
}

impl SettingsSection {
    pub const ALL: [(SettingsSection, &'static str, u32); 6] = [
        (Self::Appearance, "Appearance", 20),
        (Self::Dock, "Dock & Taskbar", 3),
        (Self::TopBar, "Top Bar Modules", 25),
        (Self::ModuleUi, "Module UI", 24),
        (Self::Shortcuts, "Shortcuts", 35),
        (Self::System, "System & Alerts", 11),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSliderKind {
    GlobalLiquid,
    DockLiquid,
    PopoverGlass,
    TopBarGlass,
    DockCapsuleHeight,
    DockIconSize,
    DockBottomGap,
    DockMagStrength,
    DockMagSpread,
    DockMagLift,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsWinAction {
    CloseWindow,
    SelectSection(SettingsSection),
    SetUnifiedTheme(SurfaceTheme),
    StartSlider(SettingsSliderKind),
    SetDockStyle(DockStyle),
    ToggleDockAppHarmony,
    ToggleSquircleIcons,
    ToggleExternalWindowBorders,
    ToggleDockMagEnabled,
    ToggleDockTooltips,
    ToggleReserveDockWorkArea,
    ToggleHideNativeTaskbar,
    ToggleDockSpotlight,
    RestoreDockItems,
    // Top Bar Independent Modules
    ToggleShowTopBar,
    ToggleTopBarHealth,
    ToggleTopBarGpu,
    ToggleTopBarNet,
    ToggleTopBarMedia,
    ToggleTopBarScreenshot,
    ToggleTopBarRecorder,
    ToggleTopBarKeepAwake,
    ToggleTopBarTerminal,
    ToggleTopBarMixerIcon,
    ToggleTopBarWifi,
    ToggleTopBarVolume,
    ToggleTopBarSwitcher,
    ToggleTopBarBattery,
    ToggleTopBarDate,
    ToggleTopBarSearch,
    // Modular Sub-UI Inside Hardware Monitor & Network Popovers
    ToggleMonCpu,
    ToggleMonGpu,
    ToggleMonVram,
    ToggleMonRam,
    ToggleMonTempsFan,
    ToggleNetSpeed,
    ToggleNetPing,
    ToggleNetWifiList,
    ToggleNetBluetooth,
    // Universal Arbitrary Multi-Key Shortcuts
    StartRecordHotkey(HotkeyActionId),
    ClearHotkey(HotkeyActionId),
    ResetDefaultHotkeys,
    // System & Alerts
    ToggleDesktopMenu,
    ToggleGenieAnim,
    ToggleBlockSnapBar,
    ToggleHideRecycleBin,
    ToggleZlyNotifications,
    ToggleDoNotDisturb,
    ToggleStartup,
    ToggleKeepAwakeState,
    PreviewNotification,
    OpenWindowsSettings,
    QuitShell,
}

#[derive(Debug, Clone, Copy)]
pub struct SettingsHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: SettingsWinAction,
}

impl SettingsHit {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct SettingsWindowState {
    pub section: SettingsSection,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub dragging_slider: Option<SettingsSliderKind>,
    pub dragging_window_offset: Option<(i32, i32)>,
    pub recording_hotkey: Option<HotkeyActionId>,
    pub hotkey_warning: Option<String>,
    pub slider_tracks: Vec<(SettingsSliderKind, [f32; 4])>,
    pub hits: Vec<SettingsHit>,
}

impl SettingsWindowState {
    pub fn new() -> Self {
        Self {
            section: SettingsSection::Appearance,
            cursor_log: [-100.0, -100.0],
            hovered: false,
            dragging_slider: None,
            dragging_window_offset: None,
            recording_hotkey: None,
            hotkey_warning: None,
            slider_tracks: Vec::with_capacity(10),
            hits: Vec::with_capacity(64),
        }
    }

    pub fn is_in_drag_header(&self, lx: f32, ly: f32) -> bool {
        ly >= 0.0 && ly <= HEADER_H && lx > 44.0 && lx < SETTINGS_W_LOGICAL - 148.0
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<SettingsWinAction> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action)
    }

    pub fn track_for(&self, kind: SettingsSliderKind) -> Option<[f32; 4]> {
        self.slider_tracks
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, tr)| *tr)
    }

    pub fn slider_frac(track: [f32; 4], lx: f32) -> f32 {
        if track[2] <= 1.0 {
            return 0.0;
        }
        ((lx - track[0]) / track[2]).clamp(0.0, 1.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_scene(
        &mut self,
        scale: f32,
        settings: &UserSettings,
        hotkeys: &[HotkeyBinding],
        dnd_active: bool,
        win_rect_norm: [f32; 4],
        dcomp_active: bool,
        time_sec: f32,
        anim_scale: f32,
        anim_opacity: f32,
        scene: &mut UiScene,
    ) {
        scene.quads.clear();
        scene.icon_sprites.clear();
        scene.preview_sprite = None;
        scene.genie_sprite = None;
        scene.texts.clear();
        scene.caret = None;
        self.hits.clear();
        self.slider_tracks.clear();

        let s = scale;
        let w = SETTINGS_W_LOGICAL * s;
        let h = SETTINGS_H_LOGICAL * s;
        let glass_mix = settings.global_glass_mix();
        let pal = settings.palette();
        let card_a = 1.0 - glass_mix * 0.52;
        let bdr = if glass_mix > 0.15 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.13)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
        };

        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.cursor_px = [self.cursor_log[0] * s, self.cursor_log[1] * s];
        scene.win_anim = [anim_scale, anim_opacity, 0.0, 0.0];
        scene.win_rect_norm = win_rect_norm;
        scene.glass_mode = if glass_mix > 0.005 { 1 } else { 0 };
        scene.glass_mix = glass_mix;
        scene.clear_color = if dcomp_active {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.0056, 0.0056, 0.0070, 1.0]
        };

        if !dcomp_active {
            scene.quads.push(UiQuad::backdrop_preview(w, h));
        }

        // Main Liquid Glass Window Frame
        scene.quads.push(UiQuad::squircle(
            0.0,
            0.0,
            w,
            h,
            14.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            1.0 * s,
            if glass_mix > 0.005 { 1.0 } else { 0.0 },
        ));

        // Left Sidebar Background + Hairline Divider
        scene.quads.push(UiQuad::squircle(
            1.0 * s,
            1.0 * s,
            (SIDEBAR_W - 1.0) * s,
            h - 2.0 * s,
            13.0 * s,
            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], (card_a + 0.12).min(0.95)),
            [0.0; 4],
            0.0,
            0.0,
        ));
        scene.quads.push(UiQuad::squircle(
            SIDEBAR_W * s,
            0.0,
            1.0 * s,
            h,
            0.0,
            bdr,
            [0.0; 4],
            0.0,
            0.0,
        ));
        scene.quads.push(UiQuad::squircle(
            SIDEBAR_W * s,
            HEADER_H * s,
            (SETTINGS_W_LOGICAL - SIDEBAR_W) * s,
            1.0 * s,
            0.0,
            bdr,
            [0.0; 4],
            0.0,
            0.0,
        ));

        // Close Traffic Light Circle
        let close_hit = SettingsHit {
            x: 16.0,
            y: 15.0,
            w: 14.0,
            h: 14.0,
            action: SettingsWinAction::CloseWindow,
        };
        let close_hov = self.hovered && close_hit.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            close_hit.x * s,
            close_hit.y * s,
            13.0 * s,
            13.0 * s,
            6.5 * s,
            srgb_rgba(0xFF, 0x5F, 0x56, if close_hov { 1.0 } else { 0.88 }),
            [0.0; 4],
            0.0,
            0.0,
        ));
        self.hits.push(close_hit);

        scene.texts.push(
            UiTextRun::single_line(
                "Zly Settings".to_owned(),
                38.0 * s,
                13.5 * s,
                136.0 * s,
                13.0 * s,
                17.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );

        // Sidebar Navigation Items
        let mut sy = HEADER_H + 10.0;
        for (sec, label, glyph) in SettingsSection::ALL {
            let hit = SettingsHit {
                x: 10.0,
                y: sy,
                w: SIDEBAR_W - 20.0,
                h: 32.0,
                action: SettingsWinAction::SelectSection(sec),
            };
            let active = self.section == sec;
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            if active || hov {
                scene.quads.push(UiQuad::squircle(
                    hit.x * s,
                    hit.y * s,
                    hit.w * s,
                    hit.h * s,
                    6.0 * s,
                    if active {
                        srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], (card_a + 0.22).min(1.0))
                    } else {
                        srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a * 0.8)
                    },
                    if active {
                        srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.55)
                    } else {
                        [0.0; 4]
                    },
                    if active { 1.0 * s } else { 0.0 },
                    0.0,
                ));
            }
            scene.quads.push(UiQuad::glyph(
                (hit.x + 10.0) * s,
                (hit.y + 9.0) * s,
                14.0 * s,
                glyph,
                if active {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0)
                } else {
                    srgb_rgba(0xA1, 0xA1, 0xAA, 0.90)
                },
            ));
            scene.texts.push(UiTextRun::single_line(
                label.to_owned(),
                (hit.x + 31.0) * s,
                (hit.y + 8.0) * s,
                (hit.w - 38.0) * s,
                12.0 * s,
                16.0 * s,
                if active || hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
            ));
            self.hits.push(hit);
            sy += 36.0;
        }

        // Bottom Sidebar Native Windows Settings Button
        let ws_hit = SettingsHit {
            x: 10.0,
            y: SETTINGS_H_LOGICAL - 44.0,
            w: SIDEBAR_W - 20.0,
            h: 30.0,
            action: SettingsWinAction::OpenWindowsSettings,
        };
        let ws_hov = self.hovered && ws_hit.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            ws_hit.x * s,
            ws_hit.y * s,
            ws_hit.w * s,
            ws_hit.h * s,
            6.0 * s,
            if ws_hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], (card_a + 0.16).min(1.0))
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
            },
            bdr,
            1.0 * s,
            0.0,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "Windows Settings".to_owned(),
                ws_hit.x * s,
                (ws_hit.y + 7.0) * s,
                ws_hit.w * s,
                11.6 * s,
                16.0 * s,
                TEXT_PRIMARY,
            )
            .centered(),
        );
        self.hits.push(ws_hit);

        // Right Content Area Header
        let cx = SIDEBAR_W + 22.0;
        let cw = SETTINGS_W_LOGICAL - SIDEBAR_W - 44.0;
        let sec_title = match self.section {
            SettingsSection::Appearance => "Appearance & Global Theme",
            SettingsSection::Dock => "Dock & Taskbar Layout",
            SettingsSection::TopBar => "Independent Top Bar Modules",
            SettingsSection::ModuleUi => "Modular Popover Sub-UI",
            SettingsSection::Shortcuts => "Global Multi-Key Shortcuts",
            SettingsSection::System => "System, Animations & Alerts",
        };
        scene.texts.push(
            UiTextRun::single_line(
                sec_title.to_owned(),
                cx * s,
                13.0 * s,
                cw * s,
                14.0 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );

        let mut y = HEADER_H + 14.0;
        let gap = 10.0f32;
        let half_w = (cw - gap) * 0.5;

        match self.section {
            SettingsSection::Appearance => {
                let th_h = 74.0f32;
                scene.quads.push(UiQuad::squircle(
                    cx * s, y * s, cw * s, th_h * s, 8.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
                ));
                scene.texts.push(
                    UiTextRun::single_line(
                        "Unified Global Theme Color".to_owned(),
                        (cx + 12.0) * s, (y + 8.0) * s, 240.0 * s, 12.2 * s, 16.0 * s, TEXT_PRIMARY,
                    )
                    .bold(),
                );
                scene.texts.push(
                    UiTextRun::single_line(
                        format!("{} · Applies to ALL Zly UI & Windows", settings.surface_theme.label()),
                        (cx + cw - 270.0) * s, (y + 8.5) * s, 258.0 * s, 11.0 * s, 15.0 * s, TEXT_SECONDARY,
                    )
                    .right(),
                );
                let sw_gap = 8.0f32;
                let sw_w = (cw - 24.0 - sw_gap * 7.0) / 8.0;
                let sw_y = y + 32.0;
                for (i, theme) in SurfaceTheme::ALL.into_iter().enumerate() {
                    let sx = cx + 12.0 + i as f32 * (sw_w + sw_gap);
                    let active = settings.surface_theme == theme;
                    let tpal = theme.palette();
                    let hit = SettingsHit {
                        x: sx, y: sw_y, w: sw_w, h: 30.0,
                        action: SettingsWinAction::SetUnifiedTheme(theme),
                    };
                    let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::squircle(
                        sx * s, sw_y * s, sw_w * s, 30.0 * s, 6.0 * s,
                        srgb_rgba(tpal.elevated[0], tpal.elevated[1], tpal.elevated[2], 1.0),
                        if active {
                            srgb_rgba(tpal.accent[0], tpal.accent[1], tpal.accent[2], 1.0)
                        } else if hov {
                            srgb_rgba(0xFF, 0xFF, 0xFF, 0.45)
                        } else {
                            srgb_rgba(tpal.border[0], tpal.border[1], tpal.border[2], 1.0)
                        },
                        if active { 2.0 * s } else { 1.0 * s }, 0.0,
                    ));
                    scene.quads.push(UiQuad::squircle(
                        (sx + sw_w * 0.5 - 6.0) * s, (sw_y + 21.0) * s, 12.0 * s, 3.5 * s, 1.75 * s,
                        srgb_rgba(tpal.accent[0], tpal.accent[1], tpal.accent[2], 0.95), [0.0; 4], 0.0, 0.0,
                    ));
                    self.hits.push(hit);
                }
                y += th_h + 12.0;

                self.draw_slider(
                    scene, s, pal, card_a, bdr, cx, y, half_w,
                    "Global Windows Glass",
                    if settings.liquid_percent == 0 { "Matte".into() } else { format!("{}%", settings.liquid_percent) },
                    settings.liquid_percent as f32 / 100.0,
                    SettingsSliderKind::GlobalLiquid,
                );
                self.draw_slider(
                    scene, s, pal, card_a, bdr, cx + half_w + gap, y, half_w,
                    "Dock / Taskbar Glass",
                    if settings.dock_liquid_percent == 0 { "Matte".into() } else { format!("{}%", settings.dock_liquid_percent) },
                    settings.dock_liquid_percent as f32 / 100.0,
                    SettingsSliderKind::DockLiquid,
                );
                y += 64.0;

                self.draw_slider(
                    scene, s, pal, card_a, bdr, cx, y, half_w,
                    "Popovers & Menus Glass",
                    if settings.popover_glass_percent == 0 { "Matte".into() } else { format!("{}%", settings.popover_glass_percent) },
                    settings.popover_glass_percent as f32 / 100.0,
                    SettingsSliderKind::PopoverGlass,
                );
                self.draw_slider(
                    scene, s, pal, card_a, bdr, cx + half_w + gap, y, half_w,
                    "Top Menu Bar Glass",
                    if settings.topbar_glass_percent == 0 { "Solid".into() } else { format!("{}%", settings.topbar_glass_percent) },
                    settings.topbar_glass_percent as f32 / 100.0,
                    SettingsSliderKind::TopBarGlass,
                );
                y += 66.0;

                self.draw_toggle_grid(
                    scene, s, pal, card_a, bdr, cx, y, half_w, gap,
                    &[
                        ("Theme External App Windows", "Apply unified color to captioned app frames", settings.style_external_windows, SettingsWinAction::ToggleExternalWindowBorders),
                        ("Squircle Icon Frames", "Wrap Dock & Spotlight icons in tiles", settings.squircle_icons, SettingsWinAction::ToggleSquircleIcons),
                    ],
                );
            }
            SettingsSection::Dock => {
                let seg_h = 44.0f32;
                let third_w = (cw - gap * 2.0) / 3.0;
                for (i, (label, sub, style)) in [
                    ("Floating Pill", "Compact centered glass", DockStyle::FloatingPill),
                    ("Full-Width Glass", "Edge-to-edge 3D glass", DockStyle::FullWidthGlass),
                    ("Full-Width Flat", "Flush edge-to-edge bar", DockStyle::FullWidthFlat),
                ]
                .into_iter()
                .enumerate()
                {
                    let bx = cx + i as f32 * (third_w + gap);
                    let active = settings.dock_style == style;
                    let hit = SettingsHit {
                        x: bx, y, w: third_w, h: seg_h,
                        action: SettingsWinAction::SetDockStyle(style),
                    };
                    let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::squircle(
                        bx * s, y * s, third_w * s, seg_h * s, 8.0 * s,
                        if active {
                            srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], (card_a + 0.22).min(1.0))
                        } else if hov {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], card_a)
                        } else {
                            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
                        },
                        if active { srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85) } else { bdr },
                        if active { 1.3 * s } else { 1.0 * s }, 0.0,
                    ));
                    scene.texts.push(
                        UiTextRun::single_line(label.to_owned(), (bx + 10.0) * s, (y + 6.5) * s, (third_w - 20.0) * s, 11.8 * s, 15.0 * s, TEXT_PRIMARY).bold(),
                    );
                    scene.texts.push(UiTextRun::single_line(sub.to_owned(), (bx + 10.0) * s, (y + 23.0) * s, (third_w - 20.0) * s, 10.0 * s, 14.0 * s, TEXT_SECONDARY));
                    self.hits.push(hit);
                }
                y += seg_h + 12.0;

                self.draw_slider(
                    scene, s, pal, card_a, bdr, cx, y, half_w,
                    "Dock Bar Height", format!("{} px", settings.dock_capsule_height),
                    ((settings.dock_capsule_height as f32 - 42.0) / 42.0).clamp(0.0, 1.0),
                    SettingsSliderKind::DockCapsuleHeight,
                );
                self.draw_slider(
                    scene, s, pal, card_a, bdr, cx + half_w + gap, y, half_w,
                    "Dock Icon Size", format!("{} px", settings.dock_icon_size),
                    ((settings.dock_icon_size as f32 - 28.0) / 36.0).clamp(0.0, 1.0),
                    SettingsSliderKind::DockIconSize,
                );
                y += 62.0;

                self.draw_slider(
                    scene, s, pal, card_a, bdr, cx, y, half_w,
                    "Magnification Strength",
                    if !settings.dock_mag_enabled || settings.dock_magnification == 0 { "Off".into() } else { format!("{}%", settings.dock_magnification) },
                    settings.dock_magnification as f32 / 100.0,
                    SettingsSliderKind::DockMagStrength,
                );
                self.draw_slider(
                    scene, s, pal, card_a, bdr, cx + half_w + gap, y, half_w,
                    "Hover Wave Spread", format!("{}%", settings.dock_mag_spread),
                    ((settings.dock_mag_spread as f32 - 10.0) / 90.0).clamp(0.0, 1.0),
                    SettingsSliderKind::DockMagSpread,
                );
                y += 62.0;

                self.draw_slider(
                    scene, s, pal, card_a, bdr, cx, y, half_w,
                    "Bottom Screen Gap", format!("{} px", settings.dock_bottom_gap),
                    (settings.dock_bottom_gap as f32 / 16.0).clamp(0.0, 1.0),
                    SettingsSliderKind::DockBottomGap,
                );
                self.draw_slider(
                    scene, s, pal, card_a, bdr, cx + half_w + gap, y, half_w,
                    "Hover Icon Lift", format!("{} px", settings.dock_mag_lift),
                    (settings.dock_mag_lift as f32 / 20.0).clamp(0.0, 1.0),
                    SettingsSliderKind::DockMagLift,
                );
                y += 64.0;

                self.draw_toggle_grid(
                    scene, s, pal, card_a, bdr, cx, y, half_w, gap,
                    &[
                        ("Adaptive App Harmony", "Match active maximized app color seamlessly", settings.dock_app_harmony, SettingsWinAction::ToggleDockAppHarmony),
                        ("Hover Icon Magnification", "Smooth raised-cosine icon zoom", settings.dock_mag_enabled, SettingsWinAction::ToggleDockMagEnabled),
                        ("Show Icon Labels", "Floating app name pill on hover", settings.show_dock_tooltips, SettingsWinAction::ToggleDockTooltips),
                        ("Reserve Space in Floating", "Off lets Desktop lasso reach screen bottom", settings.reserve_dock_work_area, SettingsWinAction::ToggleReserveDockWorkArea),
                        ("Hide Windows Taskbar", "Replace native taskbar (safe restore)", settings.hide_native_taskbar, SettingsWinAction::ToggleHideNativeTaskbar),
                        ("Spotlight Search in Dock", "Default search launcher on taskbar", settings.show_dock_spotlight, SettingsWinAction::ToggleDockSpotlight),
                    ],
                );
            }
            SettingsSection::TopBar => {
                self.draw_toggle_grid(
                    scene, s, pal, card_a, bdr, cx, y, half_w, gap,
                    &[
                        ("Enable Top Menu Bar", "32px Retina full-width top bar", settings.show_topbar, SettingsWinAction::ToggleShowTopBar),
                        ("Hardware Monitor Pill", "Live CPU / GPU / RAM hardware telemetry", settings.show_topbar_health, SettingsWinAction::ToggleTopBarHealth),
                        ("Show GPU % in Top Bar", "Display live NVIDIA GPU usage in pill", settings.show_topbar_gpu, SettingsWinAction::ToggleTopBarGpu),
                        ("Show Ping ms Beside Wi-Fi", "Display live network latency in Top Bar", settings.show_topbar_net, SettingsWinAction::ToggleTopBarNet),
                        ("Screenshot Module", "Dedicated 1-click capture icon in Top Bar", settings.show_topbar_screenshot, SettingsWinAction::ToggleTopBarScreenshot),
                        ("Screen Recorder Module", "1st click records MP4, 2nd click saves", settings.show_topbar_recorder, SettingsWinAction::ToggleTopBarRecorder),
                        ("Keep Screen Awake Module", "Dedicated stay-awake toggle in Top Bar", settings.show_topbar_keep_awake, SettingsWinAction::ToggleTopBarKeepAwake),
                        ("Terminal Module", "Dedicated 1-click Terminal icon in Top Bar", settings.show_topbar_terminal, SettingsWinAction::ToggleTopBarTerminal),
                        ("Media Transport Controls", "Compact Prev / Play / Next buttons", settings.show_topbar_media, SettingsWinAction::ToggleTopBarMedia),
                        ("Standalone Volume Mixer", "Dedicated per-app audio mixer icon", settings.show_topbar_mixer_icon, SettingsWinAction::ToggleTopBarMixerIcon),
                        ("Wi-Fi & Bluetooth Module", "Dedicated network & ping popover", settings.show_topbar_wifi, SettingsWinAction::ToggleTopBarWifi),
                        ("Audio Volume Module", "Sound & mixer (Right-click mutes)", settings.show_topbar_volume, SettingsWinAction::ToggleTopBarVolume),
                        ("Window Switcher Module", "Mission Control & BSP tiling hub", settings.show_topbar_switcher, SettingsWinAction::ToggleTopBarSwitcher),
                        ("Battery Percentage", "Numeric % beside live battery gauge", settings.show_topbar_battery, SettingsWinAction::ToggleTopBarBattery),
                        ("Day & Date Readout", "Display date next to Top Bar clock", settings.show_topbar_date, SettingsWinAction::ToggleTopBarDate),
                        ("Spotlight Icon in Top Bar", "Optional (Dock already has Search)", settings.show_topbar_search, SettingsWinAction::ToggleTopBarSearch),
                    ],
                );
            }
            SettingsSection::ModuleUi => {
                scene.texts.push(UiTextRun::single_line(
                    "HARDWARE MONITOR POPOVER UI".to_owned(),
                    (cx + 2.0) * s, y * s, 260.0 * s, 10.4 * s, 14.0 * s, TEXT_SECONDARY,
                ));
                y += 18.0;
                y = self.draw_toggle_grid(
                    scene, s, pal, card_a, bdr, cx, y, half_w, gap,
                    &[
                        ("CPU Utilization & Threads", "Show live processor load bar", settings.show_mon_cpu, SettingsWinAction::ToggleMonCpu),
                        ("GPU Utilization (NVML)", "Show live GPU load (zero process spawn)", settings.show_mon_gpu, SettingsWinAction::ToggleMonGpu),
                        ("GPU VRAM Allocation", "Show used / total video memory bar", settings.show_mon_vram, SettingsWinAction::ToggleMonVram),
                        ("System Memory (RAM)", "Show used / total RAM bar", settings.show_mon_ram, SettingsWinAction::ToggleMonRam),
                        ("GPU Temp, Fan & Power", "Show live °C, Fan RPM/Auto & Wattage", settings.show_mon_temps_fan, SettingsWinAction::ToggleMonTempsFan),
                    ],
                ) + 14.0;

                scene.texts.push(UiTextRun::single_line(
                    "NETWORK & PING POPOVER UI".to_owned(),
                    (cx + 2.0) * s, y * s, 260.0 * s, 10.4 * s, 14.0 * s, TEXT_SECONDARY,
                ));
                y += 18.0;
                self.draw_toggle_grid(
                    scene, s, pal, card_a, bdr, cx, y, half_w, gap,
                    &[
                        ("Live Throughput (↓ / ↑)", "Show real-time download & upload rates", settings.show_net_speed, SettingsWinAction::ToggleNetSpeed),
                        ("Live Latency Ping & Jitter", "Show live ping ms & stability jitter", settings.show_net_ping, SettingsWinAction::ToggleNetPing),
                        ("Nearby Wi-Fi Networks", "Show scannable available Wi-Fi list", settings.show_net_wifi_list, SettingsWinAction::ToggleNetWifiList),
                        ("Bluetooth Devices Section", "Show paired & connected Bluetooth gear", settings.show_net_bluetooth, SettingsWinAction::ToggleNetBluetooth),
                    ],
                );
            }
            SettingsSection::Shortcuts => {
                // Header instruction / Live Conflict Warning banner
                let banner_h = 34.0f32;
                let (b_text, b_col, b_bdr) = if let Some(ref warn) = self.hotkey_warning {
                    (warn.clone(), TEXT_WARN, srgb_rgba(0xF8, 0x71, 0x71, 0.75))
                } else if let Some(rec) = self.recording_hotkey {
                    (
                        format!(
                            "Recording '{}': Hold ANY keys (e.g. Alt+LShift+RShift+Enter), release to save · Esc cancels",
                            rec.label()
                        ),
                        TEXT_PRIMARY,
                        srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85),
                    )
                } else {
                    (
                        "Click any shortcut badge to record ANY arbitrary multi-key combo (1–8 keys, L/R modifiers supported)".to_owned(),
                        TEXT_SECONDARY,
                        bdr,
                    )
                };
                scene.quads.push(UiQuad::squircle(
                    cx * s, y * s, cw * s, banner_h * s, 7.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                    b_bdr, 1.0 * s, 0.0,
                ));
                scene.texts.push(UiTextRun::single_line(
                    b_text, (cx + 10.0) * s, (y + 9.0) * s, (cw - 20.0) * s, 10.8 * s, 15.0 * s, b_col,
                ));
                y += banner_h + 10.0;

                // 2-column compact grid of all 15 global bindable module/window actions
                let row_h = 34.0f32;
                let row_step = 39.0f32;
                for (idx, binding) in hotkeys.iter().enumerate() {
                    let col = (idx % 2) as f32;
                    let row = (idx / 2) as f32;
                    let rx = cx + col * (half_w + gap);
                    let ry = y + row * row_step;
                    let is_rec = self.recording_hotkey == Some(binding.action);

                    scene.quads.push(UiQuad::squircle(
                        rx * s, ry * s, half_w * s, row_h * s, 7.0 * s,
                        srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                        if is_rec { srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90) } else { bdr },
                        1.0 * s, 0.0,
                    ));
                    scene.texts.push(UiTextRun::single_line(
                        binding.action.label().to_owned(),
                        (rx + 10.0) * s, (ry + 9.0) * s, (half_w - 134.0) * s, 11.2 * s, 15.0 * s, TEXT_PRIMARY,
                    ));

                    // Clear button (`×`) when assigned
                    let has_chord = !binding.chord.is_empty();
                    let badge_w = if has_chord { 96.0 } else { 114.0 };
                    let badge_x = rx + half_w - (if has_chord { 120.0 } else { 120.0 });
                    let rec_hit = SettingsHit {
                        x: badge_x, y: ry + 5.0, w: badge_w, h: 24.0,
                        action: SettingsWinAction::StartRecordHotkey(binding.action),
                    };
                    let rhov = self.hovered && rec_hit.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::squircle(
                        rec_hit.x * s, rec_hit.y * s, rec_hit.w * s, rec_hit.h * s, 5.0 * s,
                        if is_rec {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.35)
                        } else if rhov {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.95)
                        } else {
                            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.92)
                        },
                        if is_rec { srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90) } else { bdr },
                        1.0 * s, 0.0,
                    ));
                    let badge_lbl = if is_rec {
                        "Press keys...".to_owned()
                    } else {
                        binding.chord.format_human()
                    };
                    scene.texts.push(
                        UiTextRun::single_line(
                            badge_lbl, rec_hit.x * s, (rec_hit.y + 5.0) * s, rec_hit.w * s, 10.2 * s, 14.0 * s,
                            if is_rec || has_chord { TEXT_PRIMARY } else { TEXT_SECONDARY },
                        )
                        .centered(),
                    );
                    self.hits.push(rec_hit);

                    if has_chord {
                        let clr_hit = SettingsHit {
                            x: badge_x + badge_w + 4.0, y: ry + 5.0, w: 18.0, h: 24.0,
                            action: SettingsWinAction::ClearHotkey(binding.action),
                        };
                        scene.quads.push(UiQuad::glyph(
                            (clr_hit.x + 4.0) * s, (clr_hit.y + 7.0) * s, 10.0 * s, 8,
                            srgb_rgba(0xA1, 0xA1, 0xAA, 0.85),
                        ));
                        self.hits.push(clr_hit);
                    }
                }

                // Bottom Reset Defaults button
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx, SETTINGS_H_LOGICAL - 44.0, 176.0, 30.0,
                    "Reset Default Shortcuts", SettingsWinAction::ResetDefaultHotkeys,
                );
            }
            SettingsSection::System => {
                y = self.draw_toggle_grid(
                    scene, s, pal, card_a, bdr, cx, y, half_w, gap,
                    &[
                        ("Global macOS Genie Minimize", "20x40 Quartz funnel on EVERY app", settings.enable_genie_animation, SettingsWinAction::ToggleGenieAnim),
                        ("Liquid Glass Desktop Menu", "Creates folders/files right at cursor", settings.enable_desktop_context_menu, SettingsWinAction::ToggleDesktopMenu),
                        ("Zly Liquid Glass Notifications", "Deduplicated live WAL toast banners", settings.enable_zly_notifications, SettingsWinAction::ToggleZlyNotifications),
                        ("Do Not Disturb", "Silence popups (still logs to drawer)", dnd_active, SettingsWinAction::ToggleDoNotDisturb),
                        ("Keep Screen Awake", "Prevent display and system sleep", settings.keep_awake_enabled, SettingsWinAction::ToggleKeepAwakeState),
                        ("Block Windows Top Snap Bar", "Prevents snap bar hitting Top Bar", settings.block_windows_snap_bar, SettingsWinAction::ToggleBlockSnapBar),
                        ("Hide Desktop Recycle Bin", "Instant HKCU override (reversible)", Win32Shell::is_recycle_bin_hidden(), SettingsWinAction::ToggleHideRecycleBin),
                        ("Launch at Windows Startup", "Zero-Admin automatic logon start", Win32Shell::is_launch_at_startup_enabled(), SettingsWinAction::ToggleStartup),
                    ],
                ) + 12.0;

                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx, y, half_w, 34.0,
                    "Preview Liquid Glass Notification", SettingsWinAction::PreviewNotification,
                );
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx + half_w + gap, y, half_w, 34.0,
                    "Restore Removed Dock Apps", SettingsWinAction::RestoreDockItems,
                );
                y += 44.0;
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx, y, cw, 34.0,
                    "Quit Zly & Restore Windows Taskbar", SettingsWinAction::QuitShell,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        card_a: f32,
        bdr: [f32; 4],
        x: f32,
        y: f32,
        w: f32,
        title: &str,
        val: String,
        frac: f32,
        kind: SettingsSliderKind,
    ) {
        let h = 54.0f32;
        scene.quads.push(UiQuad::squircle(
            x * s, y * s, w * s, h * s, 8.0 * s,
            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
        ));
        scene.texts.push(UiTextRun::single_line(
            title.to_owned(), (x + 12.0) * s, (y + 8.0) * s, (w - 92.0) * s, 11.8 * s, 15.0 * s, TEXT_PRIMARY,
        ));
        scene.texts.push(
            UiTextRun::single_line(val, (x + w - 84.0) * s, (y + 8.0) * s, 72.0 * s, 11.4 * s, 15.0 * s, TEXT_SECONDARY).right(),
        );
        let tx = x + 12.0;
        let ty = y + 34.0;
        let tw = w - 24.0;
        let th = 6.0;
        scene.quads.push(UiQuad::squircle(
            tx * s, ty * s, tw * s, th * s, 3.0 * s,
            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 1.0),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0), 1.0 * s, 0.0,
        ));
        let f = frac.clamp(0.0, 1.0);
        let fw = (tw * f).clamp(0.0, tw);
        if fw > 1.0 {
            scene.quads.push(UiQuad::squircle(
                tx * s, ty * s, fw * s, th * s, 3.0 * s,
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90), [0.0; 4], 0.0, 0.0,
            ));
        }
        let knob = 12.0f32;
        scene.quads.push(UiQuad::squircle(
            (tx + (tw - knob) * f) * s, (ty + (th - knob) * 0.5) * s, knob * s, knob * s, 6.0 * s,
            srgb_rgba(0xF4, 0xF4, 0xF8, 1.0),
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90), 1.2 * s, 0.0,
        ));
        self.slider_tracks.push((kind, [tx, ty, tw, th]));
        self.hits.push(SettingsHit {
            x: tx - 4.0, y: ty - 10.0, w: tw + 8.0, h: th + 20.0,
            action: SettingsWinAction::StartSlider(kind),
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_toggle_grid(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        card_a: f32,
        bdr: [f32; 4],
        cx: f32,
        start_y: f32,
        half_w: f32,
        gap: f32,
        rows: &[(&str, &str, bool, SettingsWinAction)],
    ) -> f32 {
        for (idx, (title, desc, checked, act)) in rows.iter().enumerate() {
            let col = (idx % 2) as f32;
            let row = (idx / 2) as f32;
            let rx = cx + col * (half_w + gap);
            let ry = start_y + row * 48.0;
            let hit = SettingsHit { x: rx, y: ry, w: half_w, h: 42.0, action: *act };
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            scene.quads.push(UiQuad::squircle(
                rx * s, ry * s, half_w * s, 42.0 * s, 8.0 * s,
                if hov {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], (card_a + 0.14).min(1.0))
                } else {
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
                },
                bdr, 1.0 * s, 0.0,
            ));
            scene.texts.push(UiTextRun::single_line(
                (*title).to_owned(), (rx + 12.0) * s, (ry + 6.0) * s, (half_w - 42.0) * s, 11.8 * s, 15.0 * s, TEXT_PRIMARY,
            ));
            scene.texts.push(UiTextRun::single_line(
                (*desc).to_owned(), (rx + 12.0) * s, (ry + 22.0) * s, (half_w - 42.0) * s, 10.2 * s, 13.0 * s, TEXT_SECONDARY,
            ));
            let cb_x = rx + half_w - 28.0;
            let cb_y = ry + 13.0;
            scene.quads.push(UiQuad::squircle(
                cb_x * s, cb_y * s, 16.0 * s, 16.0 * s, 4.0 * s,
                if *checked {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.34)
                } else {
                    srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 1.0)
                },
                if *checked {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.88)
                } else {
                    srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
                },
                1.0 * s, 0.0,
            ));
            if *checked {
                scene.quads.push(UiQuad::glyph(
                    (cb_x + 3.0) * s, (cb_y + 3.0) * s, 10.0 * s, 12,
                    srgb_rgba(0xF4, 0xF4, 0xF5, 1.0),
                ));
            }
            self.hits.push(hit);
        }
        start_y + rows.len().div_ceil(2) as f32 * 48.0
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_action_btn(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        card_a: f32,
        bdr: [f32; 4],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: &str,
        act: SettingsWinAction,
    ) {
        let hit = SettingsHit { x, y, w, h, action: act };
        let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            x * s, y * s, w * s, h * s, 6.0 * s,
            if hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], (card_a + 0.16).min(1.0))
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
            },
            bdr, 1.0 * s, 0.0,
        ));
        scene.texts.push(
            UiTextRun::single_line(label.to_owned(), x * s, (y + 8.0) * s, w * s, 11.8 * s, 16.0 * s, TEXT_PRIMARY).centered(),
        );
        self.hits.push(hit);
    }
}
