//! Standalone Dedicated Zly Settings Window (`856 x 636` logical px) with Hierarchical Navigation!
//!
//! Architecture:
//! - True `< Back` and `> Forward` navigation history stack (`Alt+Left/Right` + header buttons) + Breadcrumb trail!
//! - 5 Clean Sidebar Roots: Appearance | Dock & Taskbar | Modules Hub | Shortcuts | System & Alerts
//! - Modules Hub drills cleanly into 8 Dedicated Deep Module Sub-Pages (Hardware, FPS Telemetry,
//!   Network & Ping, Media & Audio, Capture Studio, Dev & Analyst Tools, Custom App Shortcuts, Clock & Bar)
//!   — each with granular Top Bar readouts (icon-only when all text readouts are off!), Popover UI cards,
//!   deep behavior controls (Seek seconds, FPS/Quality, Ping Target, Poll Rate, Focus duration, App slots),
//!   AND module-specific shortcuts right inline!
//! - Global Shortcuts page organizes all 40 bindable actions across 5 filter pills with live key-hold
//!   preview (`Recording: LCtrl + LAlt — release keys to save`) and instant conflict detection!

use zly_gpu::{FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};
use zly_win32::{HotkeyActionId, HotkeyBinding, KeyChord, PingMonitor};

use crate::icons::AsyncIconLoader;
use crate::storage::{
    ContextMenuScope, CustomAppSlot, DockStyle, MissionControlStyle, PopoverStyleMode,
    RimOpticsPreset, RimOpticsScope, SurfaceTheme, ThemePalette, TopBarOverflowStyle, UserSettings,
};
use crate::ui_kit::{HitBox, slider_frac as kit_slider_frac};

pub const SETTINGS_W_LOGICAL: f32 = 856.0;
pub const SETTINGS_H_LOGICAL: f32 = 636.0;
const SIDEBAR_W: f32 = 184.0;
const HEADER_H: f32 = 46.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];
const TEXT_WARN: [u8; 4] = [0xF8, 0x71, 0x71, 0xFF];
const TEXT_LIVE: [u8; 4] = [0x60, 0xA5, 0xFA, 0xFF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleSubPage {
    Hardware,
    FpsTelemetry,
    NetworkPing,
    MediaAudio,
    CaptureStudio,
    DevAnalyst,
    AppShortcuts,
    ClockBar,
}

impl ModuleSubPage {
    pub fn title(self) -> &'static str {
        match self {
            Self::Hardware => "Hardware Monitor",
            Self::FpsTelemetry => "FPS & Frame Telemetry",
            Self::NetworkPing => "Network & Ping",
            Self::MediaAudio => "Media & Audio",
            Self::CaptureStudio => "Capture Studio",
            Self::DevAnalyst => "Dev & Analyst Tools",
            Self::AppShortcuts => "App Shortcut Modules",
            Self::ClockBar => "Clock, Bar & Power",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutCategory {
    Core = 0,
    HardwareFps = 1,
    MediaAudio = 2,
    CaptureDev = 3,
    WindowsApps = 4,
}

impl ShortcutCategory {
    pub const ALL: [(ShortcutCategory, &'static str); 5] = [
        (Self::Core, "Core & Shell"),
        (Self::HardwareFps, "Hardware & FPS"),
        (Self::MediaAudio, "Media & Audio"),
        (Self::CaptureDev, "Capture & Dev"),
        (Self::WindowsApps, "Windows & Apps"),
    ];

    pub fn actions(self) -> &'static [HotkeyActionId] {
        match self {
            Self::Core => &[
                HotkeyActionId::ToggleSpotlight,
                HotkeyActionId::OpenSettings,
                HotkeyActionId::ToggleSwitcher,
                HotkeyActionId::ToggleDoNotDisturb,
                HotkeyActionId::ToggleKeepAwake,
                HotkeyActionId::EmergencyQuit,
            ],
            Self::HardwareFps => &[
                HotkeyActionId::ToggleSystemMonitor,
                HotkeyActionId::OpenTaskManager,
                HotkeyActionId::ToggleFpsPopover,
                HotkeyActionId::ToggleFpsHud,
                HotkeyActionId::ResetFpsStats,
                HotkeyActionId::ToggleNetworkPopover,
                HotkeyActionId::CopyLocalIp,
            ],
            Self::MediaAudio => &[
                HotkeyActionId::ToggleAudioPopover,
                HotkeyActionId::MediaPlayPause,
                HotkeyActionId::MediaNextTrack,
                HotkeyActionId::MediaPrevTrack,
                HotkeyActionId::MediaSeekBack,
                HotkeyActionId::MediaSeekForward,
                HotkeyActionId::VolumeUp,
                HotkeyActionId::VolumeDown,
                HotkeyActionId::VolumeMute,
            ],
            Self::CaptureDev => &[
                HotkeyActionId::TakeScreenshot,
                HotkeyActionId::ToggleScreenRecord,
                HotkeyActionId::OpenRecordingsFolder,
                HotkeyActionId::ToggleClipboardHistory,
                HotkeyActionId::PickScreenColor,
                HotkeyActionId::ToggleFocusTimer,
            ],
            Self::WindowsApps => &[
                HotkeyActionId::CloseActiveTab,
                HotkeyActionId::CloseActiveWindow,
                HotkeyActionId::MinimizeAllWindows,
                HotkeyActionId::SnapWindowLeft,
                HotkeyActionId::SnapWindowRight,
                HotkeyActionId::SnapWindowMax,
                HotkeyActionId::LaunchAppSlot(0),
                HotkeyActionId::LaunchAppSlot(1),
                HotkeyActionId::LaunchAppSlot(2),
                HotkeyActionId::LaunchAppSlot(3),
                HotkeyActionId::LaunchAppSlot(4),
                HotkeyActionId::LaunchAppSlot(5),
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Appearance,
    RimOptics,
    PopoverAppearance,
    Dock,
    WindowsSnap,
    Notifications,
    ModulesHub,
    ModuleDetail(ModuleSubPage),
    Shortcuts,
    System,
    DesktopMenuCustomize,
}

impl SettingsSection {
    pub const SIDEBAR: [(SettingsSection, &'static str, u32); 7] = [
        (Self::Appearance, "Appearance", 20),
        (Self::Dock, "Dock & Taskbar", 3),
        (Self::WindowsSnap, "Windows & Snap", 21),
        (Self::Notifications, "Notifications", 43),
        (Self::ModulesHub, "Modules", 25),
        (Self::Shortcuts, "Shortcuts", 35),
        (Self::System, "System", 11),
    ];

    pub fn sidebar_matches(self, item: SettingsSection) -> bool {
        match (self, item) {
            (Self::ModuleDetail(_), Self::ModulesHub) => true,
            (Self::RimOptics | Self::PopoverAppearance, Self::Appearance) => true,
            (Self::DesktopMenuCustomize, Self::System) => true,
            (a, b) => a == b,
        }
    }

    pub fn breadcrumb(self) -> String {
        match self {
            Self::Appearance => "Appearance & Theme".to_owned(),
            Self::RimOptics => "Appearance  ›  Edge Reflection & Refraction".to_owned(),
            Self::PopoverAppearance => "Appearance  ›  Popovers & Menus Theme".to_owned(),
            Self::Dock => "Dock & Taskbar".to_owned(),
            Self::WindowsSnap => "Windows, Snap & Gestures".to_owned(),
            Self::Notifications => "Notifications & Banners".to_owned(),
            Self::ModulesHub => "Modules Hub".to_owned(),
            Self::ModuleDetail(sub) => format!("Modules  ›  {}", sub.title()),
            Self::Shortcuts => "Global Multi-Key Shortcuts".to_owned(),
            Self::System => "System & Animations".to_owned(),
            Self::DesktopMenuCustomize => "System  ›  Desktop Right-Click Menu".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSliderKind {
    GlobalLiquid,
    DockLiquid,
    PopoverGlass,
    TopBarGlass,
    NotifGlass,
    RimRefract,
    RimBevel,
    RimSpecular,
    RimDepth,
    DockCapsuleHeight,
    DockIconSize,
    DockIconSpacing,
    DockBottomGap,
    DockMagStrength,
    DockMagSpread,
    DockHarmonyOpacity,
    #[allow(dead_code)]
    DockMagLift,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotEditField {
    Label,
    Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsWinAction {
    CloseWindow,
    NavBack,
    #[allow(dead_code)]
    NavForward,
    SelectSection(SettingsSection),
    SelectShortcutCategory(ShortcutCategory),
    SetUnifiedTheme(SurfaceTheme),
    SetPopoverTheme(Option<SurfaceTheme>),
    SetRimOpticsPreset(RimOpticsPreset),
    SetRimOpticsScope(RimOpticsScope),
    SetPopoverStyle(PopoverStyleMode),
    ToggleSyncPopoverWithTopBar,
    // Desktop Right-Click Menu Customization (M1)
    ToggleCtxNewFolder,
    ToggleCtxNewTextFile,
    ToggleCtxSpotlight,
    ToggleCtxTerminal,
    ToggleCtxDesktopFolder,
    ToggleCtxCycleGlass,
    ToggleCtxZlySettings,
    ToggleCtxPersonalize,
    ToggleCtxRefresh,
    ToggleCtxItemTerminal,
    ToggleCtxItemReveal,
    ToggleCtxItemCopyPath,
    ToggleCtxItemProperties,
    AddCtxCustomFile,
    AddCtxCustomFolder,
    CycleCtxCustomScope(usize),
    RemoveCtxCustomItem(usize),
    ResetDesktopMenuDefaults,
    StartSlider(SettingsSliderKind),
    SetDockStyle(DockStyle),
    ToggleDockAppHarmony,
    ToggleDockHarmonyBlur,
    ToggleSquircleIcons,
    ToggleExternalWindowBorders,
    ToggleDockMagEnabled,
    ToggleDockTooltips,
    ToggleReserveDockWorkArea,
    ToggleHideNativeTaskbar,
    ToggleDockSpotlight,
    RestoreDockItems,
    // Master & Hardware Module
    ToggleShowTopBar,
    ToggleTopBarHealth,
    ToggleTopBarCpu,
    ToggleTopBarGpu,
    ToggleTopBarRam,
    ToggleTopBarVram,
    ToggleTopBarGpuTemp,
    ToggleTopBarGpuPower,
    ToggleMonCpu,
    ToggleMonGpu,
    ToggleMonVram,
    ToggleMonRam,
    ToggleMonTempsFan,
    ToggleMonDisk,
    ToggleHealthFooter,
    CycleTelemetryPollRate,
    // FPS Telemetry Module
    ToggleTopBarFps,
    ToggleTopBarFpsValue,
    ToggleTopBarFps1Low,
    ToggleTopBarFpsFrameTime,
    ToggleFpsGraph,
    ToggleFpsLows,
    ToggleFpsStutters,
    ToggleFpsUsageStrip,
    ToggleFpsFooter,
    ResetFpsStats,
    // Network & Ping Module
    ToggleTopBarWifi,
    ToggleTopBarNet,
    ToggleTopBarNetJitter,
    ToggleTopBarNetSpeed,
    CyclePingTarget,
    ToggleNetSpeed,
    ToggleNetPing,
    ToggleNetStutters,
    ToggleNetIp,
    ToggleNetWifiList,
    ToggleNetBluetooth,
    ToggleNetFooter,
    ToggleCcFooter,
    // Media & Audio Module
    ToggleTopBarMedia,
    ToggleMediaPrevNext,
    ToggleMediaPlayPause,
    ToggleMediaSeekBtns,
    CycleMediaSeekSeconds,
    ToggleTopBarVolume,
    ToggleTopBarMixerIcon,
    CycleAudioVolumeStep,
    // Capture Studio Module
    ToggleTopBarScreenshot,
    ToggleTopBarRecorder,
    ToggleRecorderFps,
    CycleRecorderQuality,
    ToggleRecorderCursor,
    OpenRecordingsFolder,
    // Dev & Analyst Tools Module
    ToggleTopBarClipboard,
    ToggleTopBarColorPicker,
    ToggleTopBarFocusTimer,
    CycleFocusDuration,
    ToggleTopBarTerminal,
    ToggleTopBarKeepAwake,
    // Unlimited Custom Shortcut Modules (S2: Add/Delete, Browse, URL/Inline Edit, Custom Logo!)
    AddAppSlotFile,
    AddAppSlotFolder,
    AddAppSlotUrl,
    ToggleGlobalShortcutsIconOnly,
    ToggleAppSlotTopBar(usize),
    ToggleAppSlotIconOnly(usize),
    #[allow(dead_code)]
    CycleAppSlotPreset(usize),
    BrowseAppSlotTarget(usize),
    PickAppSlotLogo(usize),
    ResetAppSlotLogo(usize),
    EditAppSlotField(usize, SlotEditField),
    DeleteAppSlot(usize),
    LaunchAppSlotNow(usize),
    // Clock, Switcher & Bar
    SetTopBarOverflowStyle(TopBarOverflowStyle),
    ToggleTopBarSwitcher,
    ToggleTopBarBattery,
    ToggleTopBarDate,
    ToggleClock24h,
    ToggleClockSeconds,
    ToggleTopBarSearch,
    // Shortcuts
    StartRecordHotkey(HotkeyActionId),
    ClearHotkey(HotkeyActionId),
    ResetDefaultHotkeys,
    // System & Notifications
    ToggleDesktopMenu,
    ToggleGenieAnim,
    ToggleBlockSnapBar,
    SetMissionControlStyle(MissionControlStyle),
    ToggleTopBarSnapZone,
    ToggleSnapAssist,
    ToggleTouchpadGestures,
    OpenMissionControl,
    ToggleHideRecycleBin,
    ToggleZlyNotifications,
    ToggleSuppressWindowsToasts,
    ToggleNotifShowBanners,
    ToggleNotifShowAppIcon,
    ToggleNotifCompactMode,
    CycleNotifDuration,
    CycleNotifMaxBanners,
    OpenNotificationCenter,
    ToggleDoNotDisturb,
    ToggleStartup,
    SetGpuPreference(crate::storage::GpuPreference),
    ToggleKeepAwakeState,
    PreviewNotification,
    OpenWindowsSettings,
    QuitShell,
}

pub type SettingsHit = HitBox<SettingsWinAction>;

pub struct SettingsWindowState {
    pub section: SettingsSection,
    pub nav_back: Vec<SettingsSection>,
    pub nav_fwd: Vec<SettingsSection>,
    pub shortcut_cat: ShortcutCategory,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub dragging_slider: Option<SettingsSliderKind>,
    pub dragging_window_offset: Option<(i32, i32)>,
    pub recording_hotkey: Option<HotkeyActionId>,
    pub recording_preview: Option<KeyChord>,
    pub hotkey_warning: Option<String>,
    pub app_slots_scroll: usize,
    pub editing_slot: Option<(usize, SlotEditField)>,
    pub editing_buffer: String,
    pub recycle_bin_hidden: bool,
    pub launch_at_startup: bool,
    pub slider_tracks: Vec<(SettingsSliderKind, [f32; 4])>,
    pub hits: Vec<SettingsHit>,
}

impl SettingsWindowState {
    pub fn new() -> Self {
        Self {
            section: SettingsSection::Appearance,
            nav_back: Vec::with_capacity(16),
            nav_fwd: Vec::with_capacity(16),
            shortcut_cat: ShortcutCategory::Core,
            cursor_log: [-100.0, -100.0],
            hovered: false,
            dragging_slider: None,
            dragging_window_offset: None,
            recording_hotkey: None,
            recording_preview: None,
            hotkey_warning: None,
            app_slots_scroll: 0,
            editing_slot: None,
            editing_buffer: String::new(),
            recycle_bin_hidden: false,
            launch_at_startup: false,
            slider_tracks: Vec::with_capacity(10),
            hits: Vec::with_capacity(96),
        }
    }

    pub fn sync_os_flags(&mut self, recycle_bin_hidden: bool, launch_at_startup: bool) {
        self.recycle_bin_hidden = recycle_bin_hidden;
        self.launch_at_startup = launch_at_startup;
    }

    pub fn navigate_to(&mut self, target: SettingsSection) {
        if self.section != target {
            self.nav_back.push(self.section);
            if self.nav_back.len() > 24 {
                self.nav_back.remove(0);
            }
            self.nav_fwd.clear();
            self.section = target;
        }
    }

    pub fn go_back(&mut self) -> bool {
        if let Some(prev) = self.nav_back.pop() {
            self.nav_fwd.push(self.section);
            self.section = prev;
            true
        } else {
            false
        }
    }

    pub fn go_forward(&mut self) -> bool {
        if let Some(next) = self.nav_fwd.pop() {
            self.nav_back.push(self.section);
            self.section = next;
            true
        } else {
            false
        }
    }

    pub fn is_in_drag_header(&self, lx: f32, ly: f32) -> bool {
        ly >= 0.0 && ly <= HEADER_H && lx > SIDEBAR_W + 76.0 && lx < SETTINGS_W_LOGICAL - 24.0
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
        kit_slider_frac(track, lx)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_scene(
        &mut self,
        renderer: &GlassRenderer,
        icon_loader: &mut AsyncIconLoader,
        scale: f32,
        settings: &UserSettings,
        hotkeys: &[HotkeyBinding],
        app_slots: &[CustomAppSlot],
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
        scene.rim_optics = settings.window_rim_optics();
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

        // 1. Main Window Frame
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

        // 2. Left Sidebar
        scene.quads.push(UiQuad::squircle(
            1.0 * s,
            1.0 * s,
            (SIDEBAR_W - 1.0) * s,
            h - 2.0 * s,
            13.0 * s,
            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 1.0 - glass_mix * 0.72),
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

        // Flat TopBar-Matched Close Button ("×") — zero red dot, zero surrounding box;
        // calm `#A1A1AA` at rest, crisp `#EF4444` red ONLY on hover (W1)!
        let close_hit = SettingsHit {
            x: 12.0,
            y: 11.0,
            w: 24.0,
            h: 24.0,
            action: SettingsWinAction::CloseWindow,
        };
        let close_hov = self.hovered && close_hit.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::glyph(
            (close_hit.x + 6.0) * s,
            (close_hit.y + 6.0) * s,
            12.0 * s,
            8,
            if close_hov {
                srgb_rgba(0xEF, 0x44, 0x44, 1.0)
            } else {
                srgb_rgba(0xA1, 0xA1, 0xAA, 0.92)
            },
        ));
        self.hits.push(close_hit);

        scene.texts.push(
            UiTextRun::single_line(
                "Zly Settings".to_owned(),
                40.0 * s,
                14.5 * s,
                132.0 * s,
                14.0 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );

        // Sidebar Items
        let mut sy = 62.0f32;
        for (sec, label, glyph) in SettingsSection::SIDEBAR {
            let active = self.section.sidebar_matches(sec);
            let hr = SettingsHit {
                x: 10.0,
                y: sy,
                w: SIDEBAR_W - 20.0,
                h: 34.0,
                action: SettingsWinAction::SelectSection(sec),
            };
            let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
            if active {
                scene.quads.push(UiQuad::squircle(
                    hr.x * s,
                    hr.y * s,
                    hr.w * s,
                    hr.h * s,
                    6.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.55),
                    1.0 * s,
                    0.0,
                ));
            } else if hov {
                scene.quads.push(UiQuad::squircle(
                    hr.x * s,
                    hr.y * s,
                    hr.w * s,
                    hr.h * s,
                    6.0 * s,
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.60),
                    [0.0; 4],
                    0.0,
                    0.0,
                ));
            }
            scene.quads.push(UiQuad::glyph(
                (hr.x + 11.0) * s,
                (hr.y + 9.5) * s,
                14.0 * s,
                glyph,
                if active {
                    srgb_rgba(0xF4, 0xF4, 0xF5, 1.0)
                } else {
                    srgb_rgba(0x84, 0x84, 0x8E, 0.92)
                },
            ));
            scene.texts.push(UiTextRun::single_line(
                label.to_owned(),
                (hr.x + 32.0) * s,
                (hr.y + 8.5) * s,
                (hr.w - 40.0) * s,
                12.5 * s,
                17.0 * s,
                if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
            ));
            self.hits.push(hr);
            sy += 38.0;
        }

        // Bottom Windows Settings button in sidebar
        let ws_hit = SettingsHit {
            x: 10.0,
            y: SETTINGS_H_LOGICAL - 44.0,
            w: SIDEBAR_W - 20.0,
            h: 32.0,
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
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.92)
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
                (ws_hit.y + 8.0) * s,
                ws_hit.w * s,
                11.8 * s,
                16.0 * s,
                TEXT_PRIMARY,
            )
            .centered(),
        );
        self.hits.push(ws_hit);

        // 3. Content Header with ONE Single Sleek Frameless Back Arrow (glows on hover!) + Breadcrumb!
        let cx = SIDEBAR_W + 22.0;
        let cw = SETTINGS_W_LOGICAL - SIDEBAR_W - 44.0;
        scene.quads.push(UiQuad::squircle(
            (SIDEBAR_W + 1.0) * s,
            HEADER_H * s,
            (SETTINGS_W_LOGICAL - SIDEBAR_W - 2.0) * s,
            1.0 * s,
            0.0,
            bdr,
            [0.0; 4],
            0.0,
            0.0,
        ));

        let can_back = !self.nav_back.is_empty();
        let title_x = if can_back {
            let nr = SettingsHit {
                x: cx - 6.0,
                y: 8.0,
                w: 30.0,
                h: 30.0,
                action: SettingsWinAction::NavBack,
            };
            let hov = self.hovered && nr.contains(self.cursor_log[0], self.cursor_log[1]);
            // Completely frameless & integrated with header at rest; softly illuminates on hover!
            if hov {
                scene.quads.push(UiQuad::squircle(
                    nr.x * s,
                    nr.y * s,
                    nr.w * s,
                    nr.h * s,
                    7.0 * s,
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.85),
                    srgb_rgba(0xFF, 0xFF, 0xFF, 0.14),
                    1.0 * s,
                    0.0,
                ));
            }
            scene.quads.push(UiQuad::glyph(
                (nr.x + 8.0) * s,
                (nr.y + 8.0) * s,
                14.0 * s,
                5, // Crisp left vector back arrow!
                if hov {
                    srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
                } else {
                    srgb_rgba(0xA1, 0xA1, 0xAA, 0.92)
                },
            ));
            self.hits.push(nr);
            cx + 32.0
        } else {
            cx
        };

        scene.texts.push(
            UiTextRun::single_line(
                self.section.breadcrumb(),
                title_x * s,
                14.0 * s,
                (cw - (title_x - cx) - 12.0) * s,
                14.8 * s,
                20.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );

        let y0 = HEADER_H + 16.0;
        let col_gap = 12.0;
        let half = (cw - col_gap) * 0.5;

        match self.section {
            SettingsSection::Appearance => {
                let mut y = y0;
                self.draw_theme_swatches(scene, s, pal, card_a, bdr, settings, cx, y, cw);
                y += 82.0;
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "Global Liquid Glass",
                    &if settings.liquid_percent == 0 { "Matte".into() } else { format!("{}%", settings.liquid_percent) },
                    settings.liquid_percent as f32 / 100.0,
                    SettingsSliderKind::GlobalLiquid,
                );
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "Dock Liquid Glass",
                    &if settings.dock_liquid_percent == 0 { "Matte".into() } else { format!("{}%", settings.dock_liquid_percent) },
                    settings.dock_liquid_percent as f32 / 100.0,
                    SettingsSliderKind::DockLiquid,
                );
                y += 62.0;
                let pop_pct_val = if settings.sync_popover_with_topbar {
                    format!("TopBar {}%", settings.topbar_glass_percent)
                } else if settings.popover_glass_percent == 0 {
                    "Matte".into()
                } else {
                    format!("{}%", settings.popover_glass_percent)
                };
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "Popovers & Menus Glass",
                    &pop_pct_val,
                    if settings.sync_popover_with_topbar {
                        settings.topbar_glass_percent as f32 / 100.0
                    } else {
                        settings.popover_glass_percent as f32 / 100.0
                    },
                    SettingsSliderKind::PopoverGlass,
                );
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "Top Bar Glass",
                    &if settings.topbar_glass_percent == 0 { "Matte".into() } else { format!("{}%", settings.topbar_glass_percent) },
                    settings.topbar_glass_percent as f32 / 100.0,
                    SettingsSliderKind::TopBarGlass,
                );
                y += 64.0;

                // Quick Rim Reflection / Refraction Preset Bar + Drill-Down to Custom Sliders & Scope
                let rim_h = 62.0;
                scene.quads.push(UiQuad::squircle(
                    cx * s, y * s, cw * s, rim_h * s, 9.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
                ));
                scene.texts.push(UiTextRun::single_line(
                    format!(
                        "Edge Reflection & Refraction  ·  {} ({})",
                        settings.rim_optics_preset.label(),
                        settings.rim_optics_scope.label()
                    ),
                    (cx + 12.0) * s, (y + 8.0) * s, (cw - 148.0) * s,
                    11.5 * s, 15.0 * s, TEXT_SECONDARY,
                ));
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr,
                    cx + cw - 134.0, y + 5.0, 122.0, 21.0,
                    "Customize ›",
                    SettingsWinAction::SelectSection(SettingsSection::RimOptics),
                );
                let p_gap = 7.0;
                let p_w = (cw - 24.0 - p_gap * 3.0) / 4.0;
                for (i, preset) in RimOpticsPreset::SELECTABLE.into_iter().enumerate() {
                    let px = cx + 12.0 + i as f32 * (p_w + p_gap);
                    let py = y + 31.0;
                    let active = settings.rim_optics_preset == preset;
                    let hr = SettingsHit {
                        x: px, y: py, w: p_w, h: 24.0,
                        action: SettingsWinAction::SetRimOpticsPreset(preset),
                    };
                    let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::squircle(
                        px * s, py * s, p_w * s, 24.0 * s, 6.0 * s,
                        if active {
                            srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.96)
                        } else if hov {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.85)
                        } else {
                            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.72)
                        },
                        if active {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85)
                        } else {
                            bdr
                        },
                        1.0 * s, 0.0,
                    ));
                    scene.texts.push(
                        UiTextRun::single_line(
                            preset.label().to_owned(), px * s, (py + 4.5) * s, p_w * s,
                            11.2 * s, 15.0 * s, if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
                        )
                        .centered(),
                    );
                    self.hits.push(hr);
                }
                y += rim_h + 10.0;

                self.draw_toggle_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "Sync Popovers with Top Bar",
                    "Matches Top Bar glass tone across all menus",
                    settings.sync_popover_with_topbar,
                    SettingsWinAction::ToggleSyncPopoverWithTopBar,
                );
                self.draw_toggle_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "Theme External App Frames",
                    "Applies unified Zly theme to app borders",
                    settings.style_external_windows,
                    SettingsWinAction::ToggleExternalWindowBorders,
                );
                y += 56.0;
                self.draw_toggle_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "macOS Squircle Icon Plates",
                    "Soft rounded tiles behind app icons",
                    settings.squircle_icons,
                    SettingsWinAction::ToggleSquircleIcons,
                );
                self.draw_toggle_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "Control Center Footer Tiles",
                    "Bottom quick-layout buttons in popover",
                    settings.show_cc_footer,
                    SettingsWinAction::ToggleCcFooter,
                );
                y += 58.0;

                // Popover Design Style Picker + Drill-Down to Independent Popover Theme Customization
                let ps_h = 62.0;
                scene.quads.push(UiQuad::squircle(
                    cx * s, y * s, cw * s, ps_h * s, 9.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
                ));
                let pop_theme_lbl = settings
                    .popover_theme
                    .map(|t| t.label().to_owned())
                    .unwrap_or_else(|| format!("Match Global ({})", settings.surface_theme.label()));
                scene.texts.push(UiTextRun::single_line(
                    format!("Popovers & Menus  ·  Theme: {pop_theme_lbl}"),
                    (cx + 12.0) * s, (y + 8.0) * s, (cw - 160.0) * s,
                    11.4 * s, 15.0 * s, TEXT_SECONDARY,
                ));
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr,
                    cx + cw - 146.0, y + 5.0, 134.0, 21.0,
                    "Popover Theme ›",
                    SettingsWinAction::SelectSection(SettingsSection::PopoverAppearance),
                );
                let ps_gap = 8.0;
                let ps_w = (cw - 24.0 - ps_gap) * 0.5;
                for (i, mode) in PopoverStyleMode::ALL.into_iter().enumerate() {
                    let px = cx + 12.0 + i as f32 * (ps_w + ps_gap);
                    let py = y + 31.0;
                    let active = settings.popover_style == mode;
                    let hr = SettingsHit {
                        x: px, y: py, w: ps_w, h: 24.0,
                        action: SettingsWinAction::SetPopoverStyle(mode),
                    };
                    let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::squircle(
                        px * s, py * s, ps_w * s, 24.0 * s, 6.0 * s,
                        if active {
                            srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.96)
                        } else if hov {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.85)
                        } else {
                            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.72)
                        },
                        if active {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85)
                        } else {
                            bdr
                        },
                        1.0 * s, 0.0,
                    ));
                    scene.texts.push(
                        UiTextRun::single_line(
                            mode.label().to_owned(), px * s, (py + 4.5) * s, ps_w * s,
                            11.4 * s, 15.0 * s, if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
                        )
                        .centered(),
                    );
                    self.hits.push(hr);
                }
            }
            SettingsSection::PopoverAppearance => {
                let mut y = y0;
                self.draw_section_lbl(scene, s, cx, y, "POPOVER, NOTIFICATION & RIGHT-CLICK MENU THEME");
                y += 18.0;

                // Popover Independent Theme Card (`Match Global` + all 10 Theme Swatches)
                let th_h = 84.0;
                scene.quads.push(UiQuad::squircle(
                    cx * s, y * s, cw * s, th_h * s, 9.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
                ));
                let cur_pop_lbl = settings
                    .popover_theme
                    .map(|t| format!("Custom: {}", t.label()))
                    .unwrap_or_else(|| format!("Match Global ({})", settings.surface_theme.label()));
                scene.texts.push(UiTextRun::single_line(
                    cur_pop_lbl,
                    (cx + 12.0) * s, (y + 10.0) * s, (cw - 148.0) * s,
                    12.0 * s, 16.0 * s, TEXT_PRIMARY,
                ));
                self.draw_small_pill(
                    scene, s, pal, bdr,
                    cx + cw - 126.0, y + 6.0, 114.0, 24.0,
                    "Match Global",
                    settings.popover_theme.is_none(),
                    SettingsWinAction::SetPopoverTheme(None),
                );
                let gap = 7.0;
                let n = SurfaceTheme::ALL.len() as f32;
                let sw = (cw - 24.0 - gap * (n - 1.0)) / n;
                for (i, th) in SurfaceTheme::ALL.into_iter().enumerate() {
                    let sx = cx + 12.0 + i as f32 * (sw + gap);
                    let sy = y + 42.0;
                    let active = settings.popover_theme == Some(th);
                    let rgb = th.surface_rgb();
                    scene.quads.push(UiQuad::squircle(
                        sx * s, sy * s, sw * s, 30.0 * s, 6.0 * s,
                        srgb_rgba(rgb[0], rgb[1], rgb[2], 1.0),
                        if active { srgb_rgba(0xF4, 0xF4, 0xF5, 0.96) } else { srgb_rgba(0xFF, 0xFF, 0xFF, 0.16) },
                        if active { 2.0 * s } else { 1.0 * s }, 0.0,
                    ));
                    self.hits.push(SettingsHit {
                        x: sx, y: sy, w: sw, h: 30.0,
                        action: SettingsWinAction::SetPopoverTheme(Some(th)),
                    });
                }
                y += th_h + 12.0;

                // Popover Design Language (`Monolith` vs `Flat Cards`)
                let ps_h = 58.0;
                scene.quads.push(UiQuad::squircle(
                    cx * s, y * s, cw * s, ps_h * s, 9.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
                ));
                scene.texts.push(UiTextRun::single_line(
                    "Popover Layout Style  ·  Zero Gradients, Calm Flat Surfaces".to_owned(),
                    (cx + 12.0) * s, (y + 7.5) * s, (cw - 24.0) * s,
                    11.4 * s, 15.0 * s, TEXT_SECONDARY,
                ));
                let ps_gap = 8.0;
                let ps_w = (cw - 24.0 - ps_gap) * 0.5;
                for (i, mode) in PopoverStyleMode::ALL.into_iter().enumerate() {
                    let px = cx + 12.0 + i as f32 * (ps_w + ps_gap);
                    let py = y + 27.0;
                    let active = settings.popover_style == mode;
                    let hr = SettingsHit {
                        x: px, y: py, w: ps_w, h: 24.0,
                        action: SettingsWinAction::SetPopoverStyle(mode),
                    };
                    let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::squircle(
                        px * s, py * s, ps_w * s, 24.0 * s, 6.0 * s,
                        if active {
                            srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.96)
                        } else if hov {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.85)
                        } else {
                            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.72)
                        },
                        if active {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85)
                        } else {
                            bdr
                        },
                        1.0 * s, 0.0,
                    ));
                    scene.texts.push(
                        UiTextRun::single_line(
                            mode.label().to_owned(), px * s, (py + 4.5) * s, ps_w * s,
                            11.4 * s, 15.0 * s, if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
                        )
                        .centered(),
                    );
                    self.hits.push(hr);
                }
                y += ps_h + 12.0;

                let pop_pct_val = if settings.sync_popover_with_topbar {
                    format!("TopBar {}%", settings.topbar_glass_percent)
                } else if settings.popover_glass_percent == 0 {
                    "Matte".into()
                } else {
                    format!("{}%", settings.popover_glass_percent)
                };
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "Popovers & Menus Glass",
                    &pop_pct_val,
                    if settings.sync_popover_with_topbar {
                        settings.topbar_glass_percent as f32 / 100.0
                    } else {
                        settings.popover_glass_percent as f32 / 100.0
                    },
                    SettingsSliderKind::PopoverGlass,
                );
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "Notification Banners Glass",
                    &if settings.notif_glass_percent == 0 { "Matte".into() } else { format!("{}%", settings.notif_glass_percent) },
                    settings.notif_glass_percent as f32 / 100.0,
                    SettingsSliderKind::NotifGlass,
                );
                y += 64.0;

                self.draw_toggle_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "Sync Glass % with Top Bar",
                    "Keep popovers & Top Bar at identical translucency",
                    settings.sync_popover_with_topbar,
                    SettingsWinAction::ToggleSyncPopoverWithTopBar,
                );
                self.draw_toggle_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "Control Center Footer Tiles",
                    "Show quick-layout actions at bottom of popover",
                    settings.show_cc_footer,
                    SettingsWinAction::ToggleCcFooter,
                );
                y += 64.0;

                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx, y, half, 34.0,
                    "Edge Reflection & Refraction  ›",
                    SettingsWinAction::SelectSection(SettingsSection::RimOptics),
                );
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half, 34.0,
                    "Customize Right-Click Menu  ›",
                    SettingsWinAction::SelectSection(SettingsSection::DesktopMenuCustomize),
                );
            }
            SettingsSection::RimOptics => {
                let mut y = y0;
                self.draw_section_lbl(scene, s, cx, y, "OPTICAL RIM PRESETS (LIVE PREVIEW ON DOCK & GLASS)");
                y += 18.0;

                let seg_h = 56.0;
                scene.quads.push(UiQuad::squircle(
                    cx * s, y * s, cw * s, seg_h * s, 9.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
                ));
                scene.texts.push(UiTextRun::single_line(
                    format!("Active Profile: {}", settings.rim_optics_preset.label()),
                    (cx + 12.0) * s, (y + 7.0) * s, 260.0 * s,
                    11.5 * s, 15.0 * s, TEXT_SECONDARY,
                ));
                let p_gap = 7.0;
                let p_w = (cw - 24.0 - p_gap * 3.0) / 4.0;
                for (i, preset) in RimOpticsPreset::SELECTABLE.into_iter().enumerate() {
                    let px = cx + 12.0 + i as f32 * (p_w + p_gap);
                    let py = y + 25.0;
                    let active = settings.rim_optics_preset == preset;
                    let hr = SettingsHit {
                        x: px, y: py, w: p_w, h: 24.0,
                        action: SettingsWinAction::SetRimOpticsPreset(preset),
                    };
                    let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::squircle(
                        px * s, py * s, p_w * s, 24.0 * s, 6.0 * s,
                        if active {
                            srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.96)
                        } else if hov {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.85)
                        } else {
                            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.72)
                        },
                        if active {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85)
                        } else {
                            bdr
                        },
                        1.0 * s, 0.0,
                    ));
                    scene.texts.push(
                        UiTextRun::single_line(
                            preset.label().to_owned(), px * s, (py + 4.5) * s, p_w * s,
                            11.3 * s, 15.0 * s, if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
                        )
                        .centered(),
                    );
                    self.hits.push(hr);
                }
                y += seg_h + 14.0;

                // Target Scope Picker (Customizable Application Area!)
                self.draw_section_lbl(scene, s, cx, y, "APPLY REFLECTION & REFRACTION TO");
                y += 18.0;
                scene.quads.push(UiQuad::squircle(
                    cx * s, y * s, cw * s, seg_h * s, 9.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
                ));
                scene.texts.push(UiTextRun::single_line(
                    "Choose which glass surfaces receive the custom rim optics (others stay calm macOS Classic)".to_owned(),
                    (cx + 12.0) * s, (y + 7.0) * s, (cw - 24.0) * s,
                    11.0 * s, 14.5 * s, TEXT_SECONDARY,
                ));
                let sc_gap = 8.0;
                let sc_w = (cw - 24.0 - sc_gap * 2.0) / 3.0;
                for (i, scope) in RimOpticsScope::ALL.into_iter().enumerate() {
                    let sx = cx + 12.0 + i as f32 * (sc_w + sc_gap);
                    let sy = y + 25.0;
                    let active = settings.rim_optics_scope == scope;
                    let hr = SettingsHit {
                        x: sx, y: sy, w: sc_w, h: 24.0,
                        action: SettingsWinAction::SetRimOpticsScope(scope),
                    };
                    let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::squircle(
                        sx * s, sy * s, sc_w * s, 24.0 * s, 6.0 * s,
                        if active {
                            srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.96)
                        } else if hov {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.85)
                        } else {
                            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.72)
                        },
                        if active {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85)
                        } else {
                            bdr
                        },
                        1.0 * s, 0.0,
                    ));
                    scene.texts.push(
                        UiTextRun::single_line(
                            scope.label().to_owned(), sx * s, (sy + 4.5) * s, sc_w * s,
                            11.5 * s, 15.0 * s, if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
                        )
                        .centered(),
                    );
                    self.hits.push(hr);
                }
                y += seg_h + 16.0;

                // 4 Live Optical Fine-Tuning Sliders
                self.draw_section_lbl(scene, s, cx, y, "FINE-TUNE EDGE OPTICS (DRAGGING SWITCHES TO CUSTOM)");
                y += 18.0;
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "Lens Refraction & Reflection",
                    &if settings.rim_refract_pct == 0 { "Off".into() } else { format!("{}%", settings.rim_refract_pct) },
                    settings.rim_refract_pct as f32 / 100.0,
                    SettingsSliderKind::RimRefract,
                );
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "Curved Bevel Width",
                    &if settings.rim_bevel_pct == 0 { "Flat".into() } else { format!("{}%", settings.rim_bevel_pct) },
                    settings.rim_bevel_pct as f32 / 100.0,
                    SettingsSliderKind::RimBevel,
                );
                y += 64.0;
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "Edge Specular & Rim Hairline",
                    &format!("{}%", settings.rim_specular_pct),
                    settings.rim_specular_pct as f32 / 100.0,
                    SettingsSliderKind::RimSpecular,
                );
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "Chromatic Prism & Inner Depth",
                    &if settings.rim_depth_pct == 0 { "Off".into() } else { format!("{}%", settings.rim_depth_pct) },
                    settings.rim_depth_pct as f32 / 100.0,
                    SettingsSliderKind::RimDepth,
                );
                y += 72.0;

                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx, y, half, 34.0,
                    "Use Authentic macOS Classic",
                    SettingsWinAction::SetRimOpticsPreset(RimOpticsPreset::MacOsClassic),
                );
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half, 34.0,
                    "Use macOS Tahoe Liquid",
                    SettingsWinAction::SetRimOpticsPreset(RimOpticsPreset::MacOsTahoe),
                );
            }
            SettingsSection::Dock => {
                let mut y = y0;
                // 3-Mode Dock Style Segmented Picker
                let seg_h = 56.0;
                scene.quads.push(UiQuad::squircle(
                    cx * s, y * s, cw * s, seg_h * s, 9.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
                ));
                scene.texts.push(UiTextRun::single_line(
                    "Dock Bar Style".to_owned(), (cx + 12.0) * s, (y + 7.0) * s, 200.0 * s,
                    11.5 * s, 15.0 * s, TEXT_SECONDARY,
                ));
                let opt_w = (cw - 24.0 - 16.0) / 3.0;
                for (i, st) in [
                    DockStyle::FloatingPill,
                    DockStyle::FullWidthGlass,
                    DockStyle::FullWidthFlat,
                ]
                .into_iter()
                .enumerate()
                {
                    let ox = cx + 12.0 + i as f32 * (opt_w + 8.0);
                    let oy = y + 25.0;
                    let active = settings.dock_style == st;
                    let hr = SettingsHit {
                        x: ox, y: oy, w: opt_w, h: 24.0,
                        action: SettingsWinAction::SetDockStyle(st),
                    };
                    let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::squircle(
                        ox * s, oy * s, opt_w * s, 24.0 * s, 6.0 * s,
                        if active {
                            srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.96)
                        } else if hov {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.85)
                        } else {
                            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.72)
                        },
                        if active {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85)
                        } else {
                            bdr
                        },
                        1.0 * s, 0.0,
                    ));
                    scene.texts.push(
                        UiTextRun::single_line(
                            st.label().to_owned(), ox * s, (oy + 4.5) * s, opt_w * s,
                            11.5 * s, 15.0 * s, if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
                        )
                        .centered(),
                    );
                    self.hits.push(hr);
                }
                y += seg_h + 10.0;

                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "Bottom Screen Gap",
                    &format!("{} px", settings.dock_bottom_gap),
                    settings.dock_bottom_gap as f32 / 40.0,
                    SettingsSliderKind::DockBottomGap,
                );
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "Icon Spacing",
                    &format!("{} px", settings.dock_icon_spacing),
                    settings.dock_icon_spacing as f32 / 28.0,
                    SettingsSliderKind::DockIconSpacing,
                );
                y += 60.0;

                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "Dock Bar Height",
                    &format!("{} px", settings.dock_capsule_height),
                    (settings.dock_capsule_height as f32 - 42.0) / 42.0,
                    SettingsSliderKind::DockCapsuleHeight,
                );
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "Dock Icon Size",
                    &format!("{} px", settings.dock_icon_size),
                    (settings.dock_icon_size as f32 - 28.0) / 36.0,
                    SettingsSliderKind::DockIconSize,
                );
                y += 60.0;

                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "Hover Magnification",
                    &format!("{}%", settings.dock_magnification),
                    settings.dock_magnification as f32 / 100.0,
                    SettingsSliderKind::DockMagStrength,
                );
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "Wave Spread & Lift",
                    &format!("{}% · {}px", settings.dock_mag_spread, settings.dock_mag_lift),
                    (settings.dock_mag_spread as f32 - 10.0) / 90.0,
                    SettingsSliderKind::DockMagSpread,
                );
                y += 58.0;

                let harm_op_lbl = if settings.dock_harmony_opacity == 0 {
                    "0% (Off)".into()
                } else if settings.dock_harmony_opacity == 100 {
                    "100% Matte".into()
                } else {
                    format!("{}%", settings.dock_harmony_opacity)
                };
                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "App Harmony Opacity",
                    &harm_op_lbl,
                    settings.dock_harmony_opacity as f32 / 100.0,
                    SettingsSliderKind::DockHarmonyOpacity,
                );
                self.draw_toggle_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "App Harmony Live Blur",
                    "Frosted Dual-Kawase blur under shelf",
                    settings.dock_harmony_blur,
                    SettingsWinAction::ToggleDockHarmonyBlur,
                );
                y += 58.0;

                let dock_toggles = [
                    ("Adaptive App Harmony", "Matches maximized app tone on shelf", settings.dock_app_harmony, SettingsWinAction::ToggleDockAppHarmony),
                    ("Enable Hover Magnification", "Smooth macOS parabolic icon wave", settings.dock_mag_enabled, SettingsWinAction::ToggleDockMagEnabled),
                    ("Dock Hover Tooltips", "Floating app title pill above icons", settings.show_dock_tooltips, SettingsWinAction::ToggleDockTooltips),
                    ("Hide Native Windows Taskbar", "Safe auto-restored Zly replacement", settings.hide_native_taskbar, SettingsWinAction::ToggleHideNativeTaskbar),
                    ("Reserve Floating Pill Space", "Stops apps above pill (off = full lasso)", settings.reserve_dock_work_area, SettingsWinAction::ToggleReserveDockWorkArea),
                    ("Spotlight Icon on Dock", "Quick search button in Dock", settings.show_dock_spotlight, SettingsWinAction::ToggleDockSpotlight),
                ];
                for (i, (t, sub, on, act)) in dock_toggles.into_iter().enumerate() {
                    let col = i % 2;
                    let row = i / 2;
                    let tx = cx + col as f32 * (half + col_gap);
                    let ty = y + row as f32 * 49.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                let opt_y = y + 3.0 * 49.0 + 4.0;
                self.draw_action_btn(
                    scene,
                    s,
                    pal,
                    card_a,
                    bdr,
                    cx,
                    opt_y,
                    cw,
                    32.0,
                    &format!(
                        "Customize Edge Reflection & Refraction ({} · {})  ›",
                        settings.rim_optics_preset.label(),
                        settings.rim_optics_scope.label()
                    ),
                    SettingsWinAction::SelectSection(SettingsSection::RimOptics),
                );
            }
            SettingsSection::Notifications => {
                let mut y = y0;
                self.draw_section_lbl(scene, s, cx, y, "DELIVERY & WINDOWS NATIVE POPUP CONTROL");
                y += 18.0;
                let delivery = [
                    ("Zly Liquid Glass Notifications", "Capture & display alerts in Zly UI", settings.enable_zly_notifications, SettingsWinAction::ToggleZlyNotifications),
                    ("Disable Windows Side Popups", "Hide native Windows banners (Zly UI only)", settings.suppress_windows_native_toasts, SettingsWinAction::ToggleSuppressWindowsToasts),
                    ("Show Popups on Main Screen", "Off = silent Notification Center history only", settings.notif_show_banners, SettingsWinAction::ToggleNotifShowBanners),
                    ("Do Not Disturb", "Temporarily pause floating banners", dnd_active, SettingsWinAction::ToggleDoNotDisturb),
                ];
                for (i, (t, sub, on, act)) in delivery.into_iter().enumerate() {
                    let tx = cx + (i % 2) as f32 * (half + col_gap);
                    let ty = y + (i / 2) as f32 * 56.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                y += 2.0 * 56.0 + 12.0;

                self.draw_section_lbl(scene, s, cx, y, "CARD DESIGN, APP ICON & LIQUID GLASS");
                y += 18.0;
                self.draw_toggle_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "Show App Icon",
                    "Real sender app logo beside each message",
                    settings.notif_show_app_icon,
                    SettingsWinAction::ToggleNotifShowAppIcon,
                );
                self.draw_toggle_card(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half,
                    "Compact Minimal Layout",
                    "Slim 2-line cards for maximum calm",
                    settings.notif_compact_mode,
                    SettingsWinAction::ToggleNotifCompactMode,
                );
                y += 58.0;

                self.draw_slider_card(
                    scene, s, pal, card_a, bdr, cx, y, half,
                    "Notification Liquid Glass",
                    &if settings.notif_glass_percent == 0 {
                        "Matte".into()
                    } else {
                        format!("{}%", settings.notif_glass_percent)
                    },
                    settings.notif_glass_percent as f32 / 100.0,
                    SettingsSliderKind::NotifGlass,
                );
                let dur_lbl = format!("Duration: {}s (Click)", settings.notif_duration_secs);
                let max_lbl = format!("Max Banners: {} (Click)", settings.notif_max_banners);
                let sub_btn_w = (half - 8.0) * 0.5;
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y + 10.0, sub_btn_w, 34.0,
                    &dur_lbl, SettingsWinAction::CycleNotifDuration,
                );
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx + half + col_gap + sub_btn_w + 8.0, y + 10.0, sub_btn_w, 34.0,
                    &max_lbl, SettingsWinAction::CycleNotifMaxBanners,
                );
                y += 68.0;

                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx, y, half, 34.0,
                    "Preview Notification Banner", SettingsWinAction::PreviewNotification,
                );
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx + half + col_gap, y, half, 34.0,
                    "Open Notification Center", SettingsWinAction::OpenNotificationCenter,
                );
            }
            SettingsSection::ModulesHub => {
                let mut y = y0;
                self.draw_toggle_card(
                    scene, s, pal, card_a, bdr, cx, y, cw,
                    "Enable Top Menu Bar",
                    "Click any module category below to configure granular Top Bar readouts, Popover UI & Shortcuts",
                    settings.show_topbar,
                    SettingsWinAction::ToggleShowTopBar,
                );
                y += 60.0;

                let hw_status = if settings.show_topbar_health { "Active · CPU/GPU/RAM/VRAM/Disk" } else { "Hidden in Top Bar" };
                let fps_status = if settings.show_topbar_fps { "Active · FPS · 1% · 0.1% · Graph" } else { "Hidden in Top Bar" };
                let net_status = if settings.show_topbar_wifi { "Active · Ping · Jitter · ↑/↓ · IP" } else { "Hidden in Top Bar" };
                let med_status = if settings.show_topbar_media {
                    "Active · Transport · Seek · Mixer"
                } else {
                    "Media hidden · Audio active"
                };
                let cap_status = format!(
                    "Screenshot · {}fps MP4 Recorder",
                    settings.recorder_fps
                );
                let dev_status = "Clipboard · Color Picker · Focus Timer";
                let app_cnt = app_slots.iter().filter(|a| a.show_in_topbar).count();
                let app_status = format!("{app_cnt}/{} custom shortcuts on bar (unlimited)", app_slots.len());
                let clk_status = format!(
                    "{} · Overflow: {}",
                    if settings.clock_24h { "24h Clock" } else { "12h Clock" },
                    settings.topbar_overflow_style.label()
                );

                let cards: [(ModuleSubPage, u32, &str, &str); 8] = [
                    (ModuleSubPage::Hardware, 25, "Hardware Monitor", hw_status),
                    (ModuleSubPage::FpsTelemetry, 36, "FPS & Frame Telemetry", fps_status),
                    (ModuleSubPage::NetworkPing, 16, "Network & Ping", net_status),
                    (ModuleSubPage::MediaAudio, 28, "Media & Audio", med_status),
                    (ModuleSubPage::CaptureStudio, 34, "Capture Studio", &cap_status),
                    (ModuleSubPage::DevAnalyst, 38, "Dev & Analyst Tools", dev_status),
                    (ModuleSubPage::AppShortcuts, 42, "App Shortcut Modules", &app_status),
                    (ModuleSubPage::ClockBar, 20, "Clock, Bar & Power", &clk_status),
                ];

                for (i, (sub, glyph, title, desc)) in cards.into_iter().enumerate() {
                    let col = i % 2;
                    let row = i / 2;
                    let bx = cx + col as f32 * (half + col_gap);
                    let by = y + row as f32 * 80.0;
                    self.draw_module_hub_card(scene, s, pal, card_a, bdr, bx, by, half, 70.0, glyph, title, desc, sub);
                }

                let ov_y = y + 4.0 * 80.0 + 10.0;
                self.draw_section_lbl(scene, s, cx, ov_y, "TOP BAR OVERFLOW BEHAVIOR (WHEN MODULES EXCEED BAR WIDTH)");
                let pill_gap = 8.0;
                let pill_w = (cw - pill_gap * 2.0) / 3.0;
                for (i, mode) in TopBarOverflowStyle::ALL.into_iter().enumerate() {
                    let bx = cx + i as f32 * (pill_w + pill_gap);
                    let active = settings.topbar_overflow_style == mode;
                    self.draw_small_pill(
                        scene,
                        s,
                        pal,
                        bdr,
                        bx,
                        ov_y + 18.0,
                        pill_w,
                        32.0,
                        mode.label(),
                        active,
                        SettingsWinAction::SetTopBarOverflowStyle(mode),
                    );
                }
            }
            SettingsSection::ModuleDetail(sub) => {
                self.build_module_detail(
                    renderer,
                    icon_loader,
                    scene,
                    s,
                    pal,
                    card_a,
                    bdr,
                    settings,
                    hotkeys,
                    app_slots,
                    sub,
                    cx,
                    y0,
                    cw,
                    half,
                    col_gap,
                );
            }
            SettingsSection::Shortcuts => {
                self.build_shortcuts_page(scene, s, pal, card_a, bdr, hotkeys, cx, y0, cw, half, col_gap);
            }
            SettingsSection::WindowsSnap => {
                let mut y = y0;
                self.draw_section_lbl(scene, s, cx, y, "MISSION CONTROL VIEW STYLE");
                y += 18.0;
                for (i, mode) in MissionControlStyle::ALL.into_iter().enumerate() {
                    let bx = cx + i as f32 * (half + col_gap);
                    let active = settings.mission_control_style == mode;
                    let lbl = match mode {
                        MissionControlStyle::LivePreview => "Live Preview (Default · 60-240Hz)",
                        MissionControlStyle::IconCards => "Icon Cards (Ultra-Fast · Minimal RAM)",
                    };
                    self.draw_small_pill(
                        scene,
                        s,
                        pal,
                        bdr,
                        bx,
                        y,
                        half,
                        34.0,
                        lbl,
                        active,
                        SettingsWinAction::SetMissionControlStyle(mode),
                    );
                }
                y += 50.0;
                self.draw_section_lbl(scene, s, cx, y, "TOP BAR LIQUID SNAP & TOUCHPAD GESTURES");
                y += 18.0;
                let items = [
                    (
                        "Liquid TopBar Snap Bar",
                        "Flows down to cursor when dragging windows up",
                        settings.enable_topbar_snap_zone,
                        SettingsWinAction::ToggleTopBarSnapZone,
                    ),
                    (
                        "Zly Quick Snap Assist",
                        "Pick a 2nd window inside the remaining zone",
                        settings.enable_snap_assist,
                        SettingsWinAction::ToggleSnapAssist,
                    ),
                    (
                        "Block Windows Grey Snap Bar",
                        "Hides Windows 11 top snap pill cleanly",
                        settings.block_windows_snap_bar,
                        SettingsWinAction::ToggleBlockSnapBar,
                    ),
                    (
                        "3/4-Finger Touchpad Gestures",
                        "Swipe up: Mission Control · Left/Right: switch",
                        settings.enable_touchpad_gestures,
                        SettingsWinAction::ToggleTouchpadGestures,
                    ),
                    (
                        "Show 'Windows' on Top Bar",
                        "Quick access button beside Settings",
                        settings.show_topbar_switcher,
                        SettingsWinAction::ToggleTopBarSwitcher,
                    ),
                    (
                        "Global macOS Genie Minimize",
                        "20x40 Quartz funnel on every app",
                        settings.enable_genie_animation,
                        SettingsWinAction::ToggleGenieAnim,
                    ),
                ];
                for (i, (t, sub, on, act)) in items.into_iter().enumerate() {
                    let col = i % 2;
                    let row = i / 2;
                    let tx = cx + col as f32 * (half + col_gap);
                    let ty = y + row as f32 * 58.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                y += 3.0 * 58.0 + 16.0;
                self.draw_action_btn(
                    scene,
                    s,
                    pal,
                    card_a,
                    bdr,
                    cx,
                    y,
                    half,
                    34.0,
                    "Open Mission Control Now",
                    SettingsWinAction::OpenMissionControl,
                );
            }
            SettingsSection::System => {
                let mut y = y0;
                let items = [
                    ("Global macOS Genie Minimize", "20x40 Quartz funnel on EVERY app", settings.enable_genie_animation, SettingsWinAction::ToggleGenieAnim),
                    ("Liquid Glass Desktop Menu", "Creates folders/files right at cursor", settings.enable_desktop_context_menu, SettingsWinAction::ToggleDesktopMenu),
                    ("Zly Liquid Glass Notifications", "Deduplicated live WAL toast banners", settings.enable_zly_notifications, SettingsWinAction::ToggleZlyNotifications),
                    ("Do Not Disturb", "Silence popups (still logs to drawer)", dnd_active, SettingsWinAction::ToggleDoNotDisturb),
                    ("Keep Screen Awake", "Prevent display and system sleep", settings.keep_awake_enabled, SettingsWinAction::ToggleKeepAwakeState),
                    ("Block Windows Top Snap Bar", "Prevents snap bar hitting Top Bar", settings.block_windows_snap_bar, SettingsWinAction::ToggleBlockSnapBar),
                    ("Hide Desktop Recycle Bin", "Instant HKCU override (reversible)", self.recycle_bin_hidden, SettingsWinAction::ToggleHideRecycleBin),
                    ("Launch at Windows Startup", "Zero-Admin automatic logon start", self.launch_at_startup, SettingsWinAction::ToggleStartup),
                ];
                for (i, (t, sub, on, act)) in items.into_iter().enumerate() {
                    let col = i % 2;
                    let row = i / 2;
                    let tx = cx + col as f32 * (half + col_gap);
                    let ty = y + row as f32 * 56.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                y += 4.0 * 56.0 + 14.0;
                self.draw_section_lbl(scene, s, cx, y, "GRAPHICS ADAPTER (APPLIES ON NEXT LAUNCH)");
                y += 18.0;
                for (i, pref) in [
                    crate::storage::GpuPreference::WindowsDefault,
                    crate::storage::GpuPreference::HighPerformance,
                ]
                .into_iter()
                .enumerate()
                {
                    let bx = cx + i as f32 * (half + col_gap);
                    let active = settings.gpu_preference == pref;
                    self.draw_small_pill(
                        scene,
                        s,
                        pal,
                        bdr,
                        bx,
                        y,
                        half,
                        32.0,
                        pref.label(),
                        active,
                        SettingsWinAction::SetGpuPreference(pref),
                    );
                }
                y += 44.0;
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx, y, half, 34.0, "Customize Right-Click Menu  ›", SettingsWinAction::SelectSection(SettingsSection::DesktopMenuCustomize));
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx + half + col_gap, y, half, 34.0, "Restore Removed Dock Apps", SettingsWinAction::RestoreDockItems);
                y += 44.0;
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx, y, half, 34.0, "Preview Liquid Glass Notification", SettingsWinAction::PreviewNotification);
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx + half + col_gap, y, half, 34.0, "Quit Zly & Restore Taskbar", SettingsWinAction::QuitShell);
            }
            SettingsSection::DesktopMenuCustomize => {
                let mut y = y0;
                let cfg = &settings.desktop_menu;
                self.draw_section_lbl(scene, s, cx, y, "EMPTY DESKTOP RIGHT-CLICK OPTIONS (TOGGLE VISIBILITY)");
                y += 16.0;
                let empty_items = [
                    ("New Folder", cfg.show_new_folder, SettingsWinAction::ToggleCtxNewFolder),
                    ("New Text Note", cfg.show_new_text_file, SettingsWinAction::ToggleCtxNewTextFile),
                    ("Spotlight Search", cfg.show_spotlight, SettingsWinAction::ToggleCtxSpotlight),
                    ("Open Terminal", cfg.show_terminal, SettingsWinAction::ToggleCtxTerminal),
                    ("Desktop Folder", cfg.show_desktop_folder, SettingsWinAction::ToggleCtxDesktopFolder),
                    ("Cycle Liquid Glass", cfg.show_cycle_glass, SettingsWinAction::ToggleCtxCycleGlass),
                    ("Zly Settings", cfg.show_zly_settings, SettingsWinAction::ToggleCtxZlySettings),
                    ("Personalize Display", cfg.show_personalize, SettingsWinAction::ToggleCtxPersonalize),
                    ("Refresh Desktop", cfg.show_refresh, SettingsWinAction::ToggleCtxRefresh),
                ];
                let col3_gap = 8.0;
                let col3_w = (cw - col3_gap * 2.0) / 3.0;
                for (i, (lbl, on, act)) in empty_items.into_iter().enumerate() {
                    let bx = cx + (i % 3) as f32 * (col3_w + col3_gap);
                    let by = y + (i / 3) as f32 * 38.0;
                    self.draw_compact_check_chip(scene, s, pal, card_a, bdr, bx, by, col3_w, 32.0, lbl, on, act);
                }
                y += 3.0 * 38.0 + 10.0;

                self.draw_section_lbl(scene, s, cx, y, "FILE & FOLDER OPTIONS (OPEN & MOVE TO TRASH STAY ALWAYS AVAILABLE)");
                y += 16.0;
                let file_items = [
                    ("Open in Terminal (Folders)", cfg.show_item_terminal, SettingsWinAction::ToggleCtxItemTerminal),
                    ("Show in Explorer (Files)", cfg.show_item_reveal, SettingsWinAction::ToggleCtxItemReveal),
                    ("Copy Path", cfg.show_item_copy_path, SettingsWinAction::ToggleCtxItemCopyPath),
                    ("Properties", cfg.show_item_properties, SettingsWinAction::ToggleCtxItemProperties),
                ];
                for (i, (lbl, on, act)) in file_items.into_iter().enumerate() {
                    let bx = cx + (i % 2) as f32 * (half + col_gap);
                    let by = y + (i / 2) as f32 * 38.0;
                    self.draw_compact_check_chip(scene, s, pal, card_a, bdr, bx, by, half, 32.0, lbl, on, act);
                }
                y += 2.0 * 38.0 + 12.0;

                self.draw_section_lbl(
                    scene, s, cx, y,
                    &format!("CUSTOM RIGHT-CLICK ACTIONS ({} ADDED)", cfg.custom_items.len()),
                );
                y += 16.0;
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx, y, 176.0, 30.0, "+ Add App / File...", SettingsWinAction::AddCtxCustomFile);
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx + 184.0, y, 152.0, 30.0, "+ Add Folder...", SettingsWinAction::AddCtxCustomFolder);
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx + cw - 134.0, y, 134.0, 30.0, "Reset Defaults", SettingsWinAction::ResetDesktopMenuDefaults);
                y += 38.0;

                if cfg.custom_items.is_empty() {
                    scene.texts.push(UiTextRun::single_line(
                        "No custom right-click actions yet. Click '+ Add App / File...' to launch any tool or open right-clicked files with it.".to_owned(),
                        cx * s, (y + 8.0) * s, cw * s, 11.2 * s, 15.0 * s, TEXT_SECONDARY,
                    ));
                } else {
                    for (idx, item) in cfg.custom_items.iter().take(6).enumerate() {
                        let rh = 34.0;
                        scene.quads.push(UiQuad::squircle(
                            cx * s, y * s, cw * s, rh * s, 7.0 * s,
                            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
                        ));
                        scene.texts.push(
                            UiTextRun::single_line(
                                item.label.clone(),
                                (cx + 10.0) * s, (y + 9.0) * s, 150.0 * s, 11.8 * s, 15.0 * s, TEXT_PRIMARY,
                            )
                            .bold(),
                        );
                        scene.texts.push(UiTextRun::single_line(
                            item.command.clone(),
                            (cx + 166.0) * s, (y + 9.5) * s, (cw - 294.0) * s, 10.6 * s, 14.0 * s, TEXT_SECONDARY,
                        ));
                        let scope_lbl = format!("Show: {}", item.scope.label());
                        self.draw_small_pill(
                            scene, s, pal, bdr,
                            cx + cw - 120.0, y + 4.0, 88.0, 26.0,
                            &scope_lbl, item.scope == ContextMenuScope::Both,
                            SettingsWinAction::CycleCtxCustomScope(idx),
                        );
                        let rm_hit = SettingsHit {
                            x: cx + cw - 26.0, y: y + 4.0, w: 22.0, h: 26.0,
                            action: SettingsWinAction::RemoveCtxCustomItem(idx),
                        };
                        let rm_hov = self.hovered && rm_hit.contains(self.cursor_log[0], self.cursor_log[1]);
                        scene.quads.push(UiQuad::glyph(
                            (rm_hit.x + 6.0) * s, (rm_hit.y + 8.0) * s, 10.0 * s, 8,
                            if rm_hov { srgb_rgba(0xF8, 0x71, 0x71, 1.0) } else { srgb_rgba(0x84, 0x84, 0x8E, 0.92) },
                        ));
                        self.hits.push(rm_hit);
                        y += rh + 6.0;
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_module_detail(
        &mut self,
        renderer: &GlassRenderer,
        icon_loader: &mut AsyncIconLoader,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        card_a: f32,
        bdr: [f32; 4],
        settings: &UserSettings,
        hotkeys: &[HotkeyBinding],
        app_slots: &[CustomAppSlot],
        sub: ModuleSubPage,
        cx: f32,
        y0: f32,
        cw: f32,
        half: f32,
        col_gap: f32,
    ) {
        let mut y = y0;
        match sub {
            ModuleSubPage::Hardware => {
                self.draw_section_lbl(scene, s, cx, y, "TOP BAR READOUTS (ALL OFF = COMPACT ICON ONLY)");
                y += 18.0;
                let tb_items = [
                    ("Show Hardware Module", "Master pill / icon in Top Bar", settings.show_topbar_health, SettingsWinAction::ToggleTopBarHealth),
                    ("Show CPU %", "Display live processor load %", settings.show_topbar_cpu, SettingsWinAction::ToggleTopBarCpu),
                    ("Show GPU % (NVML)", "Display live NVIDIA GPU usage", settings.show_topbar_gpu, SettingsWinAction::ToggleTopBarGpu),
                    ("Show RAM %", "Display system memory load %", settings.show_topbar_ram, SettingsWinAction::ToggleTopBarRam),
                    ("Show VRAM %", "Display GPU video memory %", settings.show_topbar_vram, SettingsWinAction::ToggleTopBarVram),
                    ("Show GPU Temp (°C)", "Display live GPU temperature", settings.show_topbar_gpu_temp, SettingsWinAction::ToggleTopBarGpuTemp),
                    ("Show GPU Power (W)", "Display live board power draw", settings.show_topbar_gpu_power, SettingsWinAction::ToggleTopBarGpuPower),
                ];
                for (i, (t, sub, on, act)) in tb_items.into_iter().enumerate() {
                    let tx = cx + (i % 2) as f32 * (half + col_gap);
                    let ty = y + (i / 2) as f32 * 52.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                // Put Polling Rate selector in the 8th slot
                let poll_lbl = format!("Poll Rate: {:.1}s (Click)", settings.telemetry_poll_ms as f32 / 1000.0);
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx + half + col_gap, y + 3.0 * 52.0 + 7.0, half, 36.0, &poll_lbl, SettingsWinAction::CycleTelemetryPollRate);
                y += 4.0 * 52.0 + 12.0;

                self.draw_section_lbl(scene, s, cx, y, "POPOVER UI CARDS");
                y += 18.0;
                let pop_items = [
                    ("CPU & Threads Card", "Live core/thread usage bar", settings.show_mon_cpu, SettingsWinAction::ToggleMonCpu),
                    ("GPU Load Card", "Live NVIDIA NVML utilization", settings.show_mon_gpu, SettingsWinAction::ToggleMonGpu),
                    ("GPU VRAM Card", "Used / Total GB video memory", settings.show_mon_vram, SettingsWinAction::ToggleMonVram),
                    ("System RAM Card", "Used / Total GB memory bar", settings.show_mon_ram, SettingsWinAction::ToggleMonRam),
                    ("Temp, Fan & Power Trio", "°C · Fan RPM/Auto · Wattage", settings.show_mon_temps_fan, SettingsWinAction::ToggleMonTempsFan),
                    ("Disk Storage Card (C:)", "Used / Total & Free GB", settings.show_mon_disk, SettingsWinAction::ToggleMonDisk),
                    ("Footer Action Buttons", "Task Manager & Customize buttons", settings.show_health_footer, SettingsWinAction::ToggleHealthFooter),
                ];
                for (i, (t, sub, on, act)) in pop_items.into_iter().enumerate() {
                    let tx = cx + (i % 2) as f32 * (half + col_gap);
                    let ty = y + (i / 2) as f32 * 52.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                // Put inline shortcut right next to Footer Action Buttons cleanly!
                self.draw_inline_shortcuts(scene, s, pal, card_a, bdr, hotkeys, &[HotkeyActionId::ToggleSystemMonitor], cx + half + col_gap, y + 3.0 * 52.0 + 5.0, half, col_gap);
            }
            ModuleSubPage::FpsTelemetry => {
                self.draw_section_lbl(scene, s, cx, y, "TOP BAR READOUTS (ALL OFF = SPEEDOMETER ICON ONLY)");
                y += 18.0;
                let tb_items = [
                    ("Enable FPS Telemetry Module", "Real Ring-3 DWM compositor FPS", settings.show_topbar_fps, SettingsWinAction::ToggleTopBarFps),
                    ("Show AVG FPS in Top Bar", "Live smoothed FPS numeral", settings.show_topbar_fps_value, SettingsWinAction::ToggleTopBarFpsValue),
                    ("Show 1% Low in Top Bar", "99th percentile low FPS readout", settings.show_topbar_fps_1low, SettingsWinAction::ToggleTopBarFps1Low),
                    ("Show Frame Time (ms)", "Sub-millisecond pacing readout", settings.show_topbar_fps_frametime, SettingsWinAction::ToggleTopBarFpsFrameTime),
                ];
                for (i, (t, sub, on, act)) in tb_items.into_iter().enumerate() {
                    let tx = cx + (i % 2) as f32 * (half + col_gap);
                    let ty = y + (i / 2) as f32 * 54.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                y += 2.0 * 54.0 + 14.0;

                self.draw_section_lbl(scene, s, cx, y, "FPS POPOVER TELEMETRY SECTIONS");
                y += 18.0;
                let pop_items = [
                    ("1% Low & 0.1% Low Cards", "Highlight frame-time drops clearly", settings.show_fps_lows, SettingsWinAction::ToggleFpsLows),
                    ("Live Frame-Time Sparkline", "48-sample real-time pacing graph", settings.show_fps_graph, SettingsWinAction::ToggleFpsGraph),
                    ("Stutters & Ping Spikes Card", "Frame hitches + network stutters", settings.show_fps_stutters, SettingsWinAction::ToggleFpsStutters),
                    ("Hardware & Net Strip", "CPU · GPU · RAM · Ping · ↑/↓ speed", settings.show_fps_usage_strip, SettingsWinAction::ToggleFpsUsageStrip),
                    ("Footer Action Buttons", "Reset & Configure buttons at bottom", settings.show_fps_footer, SettingsWinAction::ToggleFpsFooter),
                ];
                for (i, (t, sub, on, act)) in pop_items.into_iter().enumerate() {
                    let tx = cx + (i % 2) as f32 * (half + col_gap);
                    let ty = y + (i / 2) as f32 * 54.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx + half + col_gap, y + 2.0 * 54.0 + 7.0, half, 34.0, "Reset 1% / 0.1% / Stutter Counters", SettingsWinAction::ResetFpsStats);
                y += 3.0 * 54.0 + 14.0;
                self.draw_section_lbl(scene, s, cx, y, "MODULE SHORTCUTS");
                y += 18.0;
                self.draw_inline_shortcuts(scene, s, pal, card_a, bdr, hotkeys, &[HotkeyActionId::ToggleFpsPopover, HotkeyActionId::ResetFpsStats], cx, y, half, col_gap);
            }
            ModuleSubPage::NetworkPing => {
                self.draw_section_lbl(scene, s, cx, y, "TOP BAR READOUTS (ALL OFF = WI-FI ICON ONLY)");
                y += 18.0;
                let tb_items = [
                    ("Enable Network Module", "Wi-Fi, Ping & Bluetooth module", settings.show_topbar_wifi, SettingsWinAction::ToggleTopBarWifi),
                    ("Show Ping (ms) in Top Bar", "Live latency beside Wi-Fi icon", settings.show_topbar_net, SettingsWinAction::ToggleTopBarNet),
                    ("Show Jitter (±ms) in Top Bar", "Latency variance indicator", settings.show_topbar_net_jitter, SettingsWinAction::ToggleTopBarNetJitter),
                    ("Show ↓/↑ Speed in Top Bar", "Live download & upload rate", settings.show_topbar_net_speed, SettingsWinAction::ToggleTopBarNetSpeed),
                ];
                for (i, (t, sub, on, act)) in tb_items.into_iter().enumerate() {
                    let tx = cx + (i % 2) as f32 * (half + col_gap);
                    let ty = y + (i / 2) as f32 * 54.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                y += 2.0 * 54.0 + 12.0;

                self.draw_section_lbl(scene, s, cx, y, "POPOVER UI SECTIONS & PROBE TARGET");
                y += 18.0;
                let pop_items = [
                    ("Live Throughput (↓ / ↑)", "Download & upload transfer rates", settings.show_net_speed, SettingsWinAction::ToggleNetSpeed),
                    ("Latency Ping & Jitter", "Live ms & stability jitter card", settings.show_net_ping, SettingsWinAction::ToggleNetPing),
                    ("Packet Loss & Ping Spikes", "Stutter & loss analyst readout", settings.show_net_stutters, SettingsWinAction::ToggleNetStutters),
                    ("Local IPv4 Copy Card", "1-click LAN IP copy for devs", settings.show_net_ip, SettingsWinAction::ToggleNetIp),
                    ("Nearby Wi-Fi List", "Scannable connect/disconnect list", settings.show_net_wifi_list, SettingsWinAction::ToggleNetWifiList),
                    ("Bluetooth Devices", "Paired & connected BT gear", settings.show_net_bluetooth, SettingsWinAction::ToggleNetBluetooth),
                    ("Footer Action Buttons", "Wi-Fi & Bluetooth Settings buttons", settings.show_net_footer, SettingsWinAction::ToggleNetFooter),
                ];
                for (i, (t, sub, on, act)) in pop_items.into_iter().enumerate() {
                    let tx = cx + (i % 2) as f32 * (half + col_gap);
                    let ty = y + (i / 2) as f32 * 52.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                let tgt = format!("Ping Target: {} (Click)", PingMonitor::target_name(settings.ping_target_idx));
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx + half + col_gap, y + 3.0 * 52.0 + 7.0, half, 34.0, &tgt, SettingsWinAction::CyclePingTarget);
            }
            ModuleSubPage::MediaAudio => {
                self.draw_section_lbl(scene, s, cx, y, "MEDIA TRANSPORT & CONFIGURABLE SEEKING");
                y += 18.0;
                let m_items = [
                    ("Enable Media Controls", "Compact playback cluster in Top Bar", settings.show_topbar_media, SettingsWinAction::ToggleTopBarMedia),
                    ("Prev / Next Track Buttons", "Show |< and >| track skip buttons", settings.show_media_prev_next, SettingsWinAction::ToggleMediaPrevNext),
                    ("Play / Pause Button", "Show central playback toggle", settings.show_media_play_pause, SettingsWinAction::ToggleMediaPlayPause),
                    ("Rewind / Forward Seek Buttons", "Show << and >> seek step buttons", settings.show_media_seek_btns, SettingsWinAction::ToggleMediaSeekBtns),
                ];
                for (i, (t, sub, on, act)) in m_items.into_iter().enumerate() {
                    let tx = cx + (i % 2) as f32 * (half + col_gap);
                    let ty = y + (i / 2) as f32 * 54.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                y += 2.0 * 54.0 + 10.0;
                let seek_lbl = format!("Seek Step: {} Seconds (5s / 10s / 15s / 30s)", settings.media_seek_seconds);
                let vol_lbl = format!("Volume Hotkey Step: {}% (2% / 5% / 10%)", settings.audio_volume_step);
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx, y, half, 34.0, &seek_lbl, SettingsWinAction::CycleMediaSeekSeconds);
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx + half + col_gap, y, half, 34.0, &vol_lbl, SettingsWinAction::CycleAudioVolumeStep);
                y += 46.0;

                self.draw_section_lbl(scene, s, cx, y, "AUDIO & MIXER ICONS");
                y += 18.0;
                self.draw_toggle_card(scene, s, pal, card_a, bdr, cx, y, half, "Audio Volume Icon", "Right-click mutes · left-click mixer", settings.show_topbar_volume, SettingsWinAction::ToggleTopBarVolume);
                self.draw_toggle_card(scene, s, pal, card_a, bdr, cx + half + col_gap, y, half, "Standalone Volume Mixer", "Dedicated per-app faders button", settings.show_topbar_mixer_icon, SettingsWinAction::ToggleTopBarMixerIcon);
                y += 62.0;

                self.draw_section_lbl(scene, s, cx, y, "MEDIA & SEEK SHORTCUTS");
                y += 18.0;
                self.draw_inline_shortcuts(
                    scene, s, pal, card_a, bdr, hotkeys,
                    &[
                        HotkeyActionId::MediaPlayPause,
                        HotkeyActionId::MediaNextTrack,
                        HotkeyActionId::MediaSeekBack,
                        HotkeyActionId::MediaSeekForward,
                        HotkeyActionId::VolumeUp,
                        HotkeyActionId::VolumeDown,
                    ],
                    cx, y, half, col_gap,
                );
            }
            ModuleSubPage::CaptureStudio => {
                self.draw_section_lbl(scene, s, cx, y, "SCREENSHOT & MP4 SCREEN RECORDER");
                y += 18.0;
                self.draw_toggle_card(scene, s, pal, card_a, bdr, cx, y, half, "Screenshot Module", "1-click capture icon in Top Bar", settings.show_topbar_screenshot, SettingsWinAction::ToggleTopBarScreenshot);
                self.draw_toggle_card(scene, s, pal, card_a, bdr, cx + half + col_gap, y, half, "Screen Recorder Module", "1st click records · 2nd click saves MP4", settings.show_topbar_recorder, SettingsWinAction::ToggleTopBarRecorder);
                y += 58.0;
                self.draw_toggle_card(scene, s, pal, card_a, bdr, cx, y, half, "Capture Mouse Cursor", "Show live cursor inside recordings", settings.recorder_cursor, SettingsWinAction::ToggleRecorderCursor);
                let fps_lbl = format!("Recording Framerate: {} FPS (30 / 60)", settings.recorder_fps);
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx + half + col_gap, y + 7.0, half, 36.0, &fps_lbl, SettingsWinAction::ToggleRecorderFps);
                y += 62.0;
                let qual = match settings.recorder_quality {
                    1 => "Balanced (Veryfast)",
                    2 => "Crisp (Medium)",
                    _ => "Low-CPU (Ultrafast)",
                };
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx, y, half, 34.0, &format!("Encoder Preset: {qual}"), SettingsWinAction::CycleRecorderQuality);
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx + half + col_gap, y, half, 34.0, "Open Recordings Folder", SettingsWinAction::OpenRecordingsFolder);
                y += 52.0;
                self.draw_section_lbl(scene, s, cx, y, "CAPTURE SHORTCUTS");
                y += 18.0;
                self.draw_inline_shortcuts(
                    scene, s, pal, card_a, bdr, hotkeys,
                    &[HotkeyActionId::TakeScreenshot, HotkeyActionId::ToggleScreenRecord, HotkeyActionId::OpenRecordingsFolder],
                    cx, y, half, col_gap,
                );
            }
            ModuleSubPage::DevAnalyst => {
                self.draw_section_lbl(scene, s, cx, y, "DEVELOPER & ANALYST POWER MODULES");
                y += 18.0;
                let d_items = [
                    ("Clipboard History Module", "Last 25 snippets + pinning in Top Bar", settings.show_topbar_clipboard, SettingsWinAction::ToggleTopBarClipboard),
                    ("Pixel Color Picker Module", "1-click HEX & RGB under cursor", settings.show_topbar_color_picker, SettingsWinAction::ToggleTopBarColorPicker),
                    ("Focus / Pomodoro Timer", "Countdown timer pill in Top Bar", settings.show_topbar_focus_timer, SettingsWinAction::ToggleTopBarFocusTimer),
                    ("Terminal Quick Module", "1-click Windows Terminal / PowerShell", settings.show_topbar_terminal, SettingsWinAction::ToggleTopBarTerminal),
                    ("Keep Screen Awake Module", "Dedicated stay-awake toggle on Bar", settings.show_topbar_keep_awake, SettingsWinAction::ToggleTopBarKeepAwake),
                ];
                for (i, (t, sub, on, act)) in d_items.into_iter().enumerate() {
                    let tx = cx + (i % 2) as f32 * (half + col_gap);
                    let ty = y + (i / 2) as f32 * 56.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                let focus_lbl = format!("Focus Duration: {} min (15/25/45/60)", settings.focus_timer_minutes);
                self.draw_action_btn(scene, s, pal, card_a, bdr, cx + half + col_gap, y + 2.0 * 56.0 + 7.0, half, 36.0, &focus_lbl, SettingsWinAction::CycleFocusDuration);
                y += 3.0 * 56.0 + 18.0;
                self.draw_section_lbl(scene, s, cx, y, "DEV & ANALYST SHORTCUTS");
                y += 18.0;
                self.draw_inline_shortcuts(
                    scene, s, pal, card_a, bdr, hotkeys,
                    &[
                        HotkeyActionId::ToggleClipboardHistory,
                        HotkeyActionId::PickScreenColor,
                        HotkeyActionId::ToggleFocusTimer,
                        HotkeyActionId::ToggleKeepAwake,
                    ],
                    cx, y, half, col_gap,
                );
            }
            ModuleSubPage::AppShortcuts => {
                // Top action toolbar: unlimited apps, files, folders, URLs + Global Icon-Only toggle!
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx, y, 134.0, 30.0,
                    "+ Add App / File...", SettingsWinAction::AddAppSlotFile,
                );
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx + 140.0, y, 114.0, 30.0,
                    "+ Add Folder...", SettingsWinAction::AddAppSlotFolder,
                );
                self.draw_action_btn(
                    scene, s, pal, card_a, bdr, cx + 260.0, y, 102.0, 30.0,
                    "+ Add URL", SettingsWinAction::AddAppSlotUrl,
                );
                let global_ico_lbl = if settings.topbar_shortcuts_icon_only {
                    "All: Icon Only"
                } else {
                    "All: Icon + Name"
                };
                self.draw_small_pill(
                    scene, s, pal, bdr, cx + 368.0, y, 132.0, 30.0,
                    global_ico_lbl, settings.topbar_shortcuts_icon_only,
                    SettingsWinAction::ToggleGlobalShortcutsIconOnly,
                );

                let visible_rows = 6usize;
                let max_scroll = app_slots.len().saturating_sub(visible_rows);
                if self.app_slots_scroll > max_scroll {
                    self.app_slots_scroll = max_scroll;
                }
                let status_txt = if app_slots.len() > visible_rows {
                    format!(
                        "{}–{} of {} · Scroll",
                        self.app_slots_scroll + 1,
                        (self.app_slots_scroll + visible_rows).min(app_slots.len()),
                        app_slots.len()
                    )
                } else {
                    format!("{} shortcuts", app_slots.len())
                };
                scene.texts.push(
                    UiTextRun::single_line(
                        status_txt,
                        (cx + 506.0) * s, (y + 7.5) * s, (cw - 506.0) * s,
                        10.6 * s, 14.0 * s, TEXT_SECONDARY,
                    )
                    .right(),
                );
                y += 38.0;

                if app_slots.is_empty() {
                    scene.texts.push(UiTextRun::single_line(
                        "No shortcut modules yet. Add any .exe, file, folder, or website URL above.".to_owned(),
                        cx * s, (y + 12.0) * s, cw * s, 11.6 * s, 16.0 * s, TEXT_SECONDARY,
                    ));
                }

                let end = (self.app_slots_scroll + visible_rows).min(app_slots.len());
                for idx in self.app_slots_scroll..end {
                    let sl = &app_slots[idx];
                    let rh = 76.0;
                    scene.quads.push(UiQuad::squircle(
                        cx * s, y * s, cw * s, rh * s, 8.0 * s,
                        srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
                    ));

                    // 1. Live Auto-Detected / Favicon / Custom Logo Tile (Click to pick custom logo; right-click resets!)
                    let icon_hit = SettingsHit {
                        x: cx + 10.0, y: y + 16.0, w: 44.0, h: 44.0,
                        action: SettingsWinAction::PickAppSlotLogo(idx),
                    };
                    let icon_hov = self.hovered && icon_hit.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::squircle(
                        icon_hit.x * s, icon_hit.y * s, icon_hit.w * s, icon_hit.h * s, 9.0 * s,
                        if icon_hov {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.92)
                        } else {
                            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.88)
                        },
                        if sl.custom_icon.is_some() {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.72)
                        } else {
                            bdr
                        },
                        1.0 * s, 0.0,
                    ));
                    if let Some(icon_key) = sl.effective_icon_key() {
                        if let Some(atlas_slot) = renderer.get_icon(&icon_key) {
                            scene.icon_sprites.push(UiSprite {
                                rect: [
                                    (icon_hit.x + 6.0) * s,
                                    (icon_hit.y + 6.0) * s,
                                    32.0 * s,
                                    32.0 * s,
                                ],
                                uv_rect: atlas_slot.uv_rect,
                                clip_rect: FULL_CLIP,
                                params: [6.0 * s, 1.0, 0.0, 0.0],
                            });
                        } else {
                            icon_loader.request_icon(&icon_key);
                            scene.quads.push(UiQuad::glyph(
                                (icon_hit.x + 13.0) * s, (icon_hit.y + 13.0) * s, 18.0 * s, 42,
                                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90),
                            ));
                        }
                    } else {
                        scene.quads.push(UiQuad::glyph(
                            (icon_hit.x + 13.0) * s, (icon_hit.y + 13.0) * s, 18.0 * s, 42,
                            srgb_rgba(0x84, 0x84, 0x8E, 0.90),
                        ));
                    }
                    self.hits.push(icon_hit);

                    // 2. Inline-Editable Label Field (top-left)
                    let edit_lbl = self.editing_slot == Some((idx, SlotEditField::Label));
                    let lbl_hit = SettingsHit {
                        x: cx + 62.0, y: y + 8.0, w: 138.0, h: 26.0,
                        action: SettingsWinAction::EditAppSlotField(idx, SlotEditField::Label),
                    };
                    let lbl_hov = self.hovered && lbl_hit.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::squircle(
                        lbl_hit.x * s, lbl_hit.y * s, lbl_hit.w * s, lbl_hit.h * s, 5.0 * s,
                        if edit_lbl {
                            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.98)
                        } else if lbl_hov {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.55)
                        } else {
                            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.52)
                        },
                        if edit_lbl {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.92)
                        } else {
                            bdr
                        },
                        1.0 * s, 0.0,
                    ));
                    let lbl_display = if edit_lbl {
                        format!("{}|", self.editing_buffer)
                    } else if sl.label.is_empty() {
                        "Name...".to_owned()
                    } else {
                        sl.label.clone()
                    };
                    scene.texts.push(
                        UiTextRun::single_line(
                            lbl_display,
                            (lbl_hit.x + 8.0) * s, (lbl_hit.y + 5.0) * s, (lbl_hit.w - 16.0) * s,
                            12.0 * s, 16.0 * s,
                            if !edit_lbl && sl.label.is_empty() { TEXT_SECONDARY } else { TEXT_PRIMARY },
                        )
                        .bold(),
                    );
                    self.hits.push(lbl_hit);

                    // 3. Inline-Editable Command / Path / URL Field (bottom-left)
                    let edit_cmd = self.editing_slot == Some((idx, SlotEditField::Command));
                    let cmd_hit = SettingsHit {
                        x: cx + 62.0, y: y + 40.0, w: 278.0, h: 26.0,
                        action: SettingsWinAction::EditAppSlotField(idx, SlotEditField::Command),
                    };
                    let cmd_hov = self.hovered && cmd_hit.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::squircle(
                        cmd_hit.x * s, cmd_hit.y * s, cmd_hit.w * s, cmd_hit.h * s, 5.0 * s,
                        if edit_cmd {
                            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.98)
                        } else if cmd_hov {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.55)
                        } else {
                            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.52)
                        },
                        if edit_cmd {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.92)
                        } else {
                            bdr
                        },
                        1.0 * s, 0.0,
                    ));
                    let cmd_display = if edit_cmd {
                        format!("{}|", self.editing_buffer)
                    } else if sl.command.is_empty() {
                        "Type URL, path, or .exe (Ctrl+V)...".to_owned()
                    } else {
                        sl.command.clone()
                    };
                    scene.texts.push(UiTextRun::single_line(
                        cmd_display,
                        (cmd_hit.x + 8.0) * s, (cmd_hit.y + 6.0) * s, (cmd_hit.w - 16.0) * s,
                        10.8 * s, 14.0 * s,
                        if edit_cmd { TEXT_PRIMARY } else { TEXT_SECONDARY },
                    ));
                    self.hits.push(cmd_hit);

                    // 4. Top-Right Row Controls: On Bar | Icon Only | Browse | Logo | Run | [Auto] | Delete
                    let tb_lbl = if sl.show_in_topbar { "On Bar" } else { "Off" };
                    self.draw_small_pill(
                        scene, s, pal, bdr, cx + 206.0, y + 8.0, 62.0, 26.0,
                        tb_lbl, sl.show_in_topbar, SettingsWinAction::ToggleAppSlotTopBar(idx),
                    );
                    let eff_icon_only = sl.effective_icon_only(settings.topbar_shortcuts_icon_only);
                    let ico_mode_lbl = if eff_icon_only { "Icon Only" } else { "With Text" };
                    self.draw_small_pill(
                        scene, s, pal, bdr, cx + 273.0, y + 8.0, 72.0, 26.0,
                        ico_mode_lbl, eff_icon_only, SettingsWinAction::ToggleAppSlotIconOnly(idx),
                    );
                    self.draw_small_pill(
                        scene, s, pal, bdr, cx + 350.0, y + 8.0, 62.0, 26.0,
                        "Browse", false, SettingsWinAction::BrowseAppSlotTarget(idx),
                    );
                    let logo_lbl = if sl.custom_icon.is_some() { "Logo *" } else { "Logo" };
                    self.draw_small_pill(
                        scene, s, pal, bdr, cx + 417.0, y + 8.0, 58.0, 26.0,
                        logo_lbl, sl.custom_icon.is_some(), SettingsWinAction::PickAppSlotLogo(idx),
                    );
                    self.draw_small_pill(
                        scene, s, pal, bdr, cx + 480.0, y + 8.0, 46.0, 26.0,
                        "Run", false, SettingsWinAction::LaunchAppSlotNow(idx),
                    );
                    if sl.custom_icon.is_some() {
                        self.draw_small_pill(
                            scene, s, pal, bdr, cx + 531.0, y + 8.0, 44.0, 26.0,
                            "Auto", false, SettingsWinAction::ResetAppSlotLogo(idx),
                        );
                    }
                    let del_hit = SettingsHit {
                        x: cx + cw - 30.0, y: y + 8.0, w: 22.0, h: 26.0,
                        action: SettingsWinAction::DeleteAppSlot(idx),
                    };
                    let del_hov = self.hovered && del_hit.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(UiQuad::glyph(
                        (del_hit.x + 6.0) * s, (del_hit.y + 8.0) * s, 10.0 * s, 8,
                        if del_hov { srgb_rgba(0xF8, 0x71, 0x71, 1.0) } else { srgb_rgba(0x84, 0x84, 0x8E, 0.90) },
                    ));
                    self.hits.push(del_hit);

                    // 5. Bottom-Right Unlimited Global Hotkey Recorder Badge
                    let act = HotkeyActionId::LaunchAppSlot(idx as u16);
                    let is_rec = self.recording_hotkey == Some(act);
                    let cur_txt = if is_rec {
                        self.recording_preview
                            .as_ref()
                            .filter(|c| !c.is_empty())
                            .map(|c| c.format_human())
                            .unwrap_or_else(|| "Press keys, then click...".into())
                    } else {
                        hotkeys
                            .iter()
                            .find(|b| b.action == act)
                            .map(|b| b.chord.format_human())
                            .unwrap_or_else(|| "Unassigned (Click to bind)".into())
                    };
                    self.draw_small_pill(
                        scene, s, pal, bdr, cx + 346.0, y + 40.0, cw - 356.0, 26.0,
                        &cur_txt, is_rec, SettingsWinAction::StartRecordHotkey(act),
                    );

                    y += rh + 8.0;
                }
            }
            ModuleSubPage::ClockBar => {
                self.draw_section_lbl(scene, s, cx, y, "CLOCK, CALENDAR & BAR UTILITIES");
                y += 18.0;
                let items = [
                    ("24-Hour Clock Format", "Off switches to 12-hour AM/PM", settings.clock_24h, SettingsWinAction::ToggleClock24h),
                    ("Show Live Seconds", "Display HH:MM:SS on Top Bar", settings.clock_show_seconds, SettingsWinAction::ToggleClockSeconds),
                    ("Show Day & Date", "Display weekday & date by clock", settings.show_topbar_date, SettingsWinAction::ToggleTopBarDate),
                    ("Battery Percentage", "Numeric % beside battery gauge", settings.show_topbar_battery, SettingsWinAction::ToggleTopBarBattery),
                    ("Window Switcher Button", "Mission Control & BSP tiling hub", settings.show_topbar_switcher, SettingsWinAction::ToggleTopBarSwitcher),
                    ("Spotlight Icon on Top Bar", "Optional (Dock already has Search)", settings.show_topbar_search, SettingsWinAction::ToggleTopBarSearch),
                ];
                for (i, (t, sub, on, act)) in items.into_iter().enumerate() {
                    let tx = cx + (i % 2) as f32 * (half + col_gap);
                    let ty = y + (i / 2) as f32 * 56.0;
                    self.draw_toggle_card(scene, s, pal, card_a, bdr, tx, ty, half, t, sub, on, act);
                }
                y += 3.0 * 56.0 + 18.0;
                self.draw_section_lbl(scene, s, cx, y, "TOP BAR OVERFLOW BEHAVIOR (WHEN MODULES EXCEED BAR WIDTH)");
                y += 18.0;
                let pill_gap = 8.0;
                let pill_w = (cw - pill_gap * 2.0) / 3.0;
                for (i, mode) in TopBarOverflowStyle::ALL.into_iter().enumerate() {
                    let bx = cx + i as f32 * (pill_w + pill_gap);
                    let active = settings.topbar_overflow_style == mode;
                    self.draw_small_pill(
                        scene,
                        s,
                        pal,
                        bdr,
                        bx,
                        y,
                        pill_w,
                        34.0,
                        mode.label(),
                        active,
                        SettingsWinAction::SetTopBarOverflowStyle(mode),
                    );
                }
                y += 46.0;
                self.draw_toggle_card(
                    scene,
                    s,
                    pal,
                    card_a,
                    bdr,
                    cx,
                    y,
                    cw,
                    "Shortcut Pills: Icon Only (Global Default)",
                    "Hide text labels on Top Bar shortcut pills (also customizable per shortcut)",
                    settings.topbar_shortcuts_icon_only,
                    SettingsWinAction::ToggleGlobalShortcutsIconOnly,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_shortcuts_page(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        card_a: f32,
        bdr: [f32; 4],
        hotkeys: &[HotkeyBinding],
        cx: f32,
        y0: f32,
        cw: f32,
        half: f32,
        col_gap: f32,
    ) {
        let mut y = y0;

        // Live Recording / Conflict Status Banner
        let (banner_txt, banner_col, banner_bdr) = if let Some(rec_act) = self.recording_hotkey {
            let live = self
                .recording_preview
                .as_ref()
                .filter(|c| !c.is_empty())
                .map(|c| format!("Captured: {}  —  CLICK (Right or Left) to save (Esc cancels)", c.format_human()))
                .unwrap_or_else(|| format!("Recording [{}] — Press 1–8 keys, then CLICK (Right or Left) to save", rec_act.label()));
            (live, TEXT_LIVE, srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85))
        } else if let Some(ref w) = self.hotkey_warning {
            (w.clone(), TEXT_WARN, srgb_rgba(0xF8, 0x71, 0x71, 0.72))
        } else {
            (
                "Click any badge, press your keys (1–8 keys), then CLICK (Right or Left) to save (Esc cancels).".to_owned(),
                TEXT_SECONDARY,
                bdr,
            )
        };
        scene.quads.push(UiQuad::squircle(
            cx * s, y * s, cw * s, 32.0 * s, 6.0 * s,
            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), banner_bdr, 1.0 * s, 0.0,
        ));
        scene.texts.push(UiTextRun::single_line(
            banner_txt, (cx + 12.0) * s, (y + 8.0) * s, (cw - 24.0) * s, 11.4 * s, 15.0 * s, banner_col,
        ));
        y += 40.0;

        // 5 Category Filter Pills
        let pill_gap = 6.0;
        let pw = (cw - pill_gap * 4.0) / 5.0;
        for (i, (cat, lbl)) in ShortcutCategory::ALL.into_iter().enumerate() {
            let px = cx + i as f32 * (pw + pill_gap);
            let active = self.shortcut_cat == cat;
            let hr = SettingsHit {
                x: px, y, w: pw, h: 28.0,
                action: SettingsWinAction::SelectShortcutCategory(cat),
            };
            let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
            scene.quads.push(UiQuad::squircle(
                px * s, y * s, pw * s, 28.0 * s, 6.0 * s,
                if active {
                    srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.96)
                } else if hov {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.85)
                } else {
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
                },
                if active { srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.80) } else { bdr },
                1.0 * s, 0.0,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    lbl.to_owned(), px * s, (y + 6.5) * s, pw * s, 11.0 * s, 15.0 * s,
                    if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
                )
                .centered(),
            );
            self.hits.push(hr);
        }
        y += 38.0;

        let actions = self.shortcut_cat.actions();
        self.draw_inline_shortcuts(scene, s, pal, card_a, bdr, hotkeys, actions, cx, y, half, col_gap);

        self.draw_action_btn(
            scene, s, pal, card_a, bdr, cx, SETTINGS_H_LOGICAL - 46.0, 196.0, 32.0,
            "Reset Default Shortcuts", SettingsWinAction::ResetDefaultHotkeys,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_inline_shortcuts(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        card_a: f32,
        bdr: [f32; 4],
        hotkeys: &[HotkeyBinding],
        actions: &[HotkeyActionId],
        cx: f32,
        y0: f32,
        half: f32,
        col_gap: f32,
    ) {
        for (i, &act) in actions.iter().enumerate() {
            let col = i % 2;
            let row = i / 2;
            let rx = cx + col as f32 * (half + col_gap);
            let ry = y0 + row as f32 * 44.0;
            let rh = 38.0;
            let is_rec = self.recording_hotkey == Some(act);
            let chord_txt = if is_rec {
                self.recording_preview
                    .as_ref()
                    .filter(|c| !c.is_empty())
                    .map(|c| c.format_human())
                    .unwrap_or_else(|| "Press keys...".to_owned())
            } else {
                hotkeys
                    .iter()
                    .find(|b| b.action == act)
                    .map(|b| b.chord.format_human())
                    .unwrap_or_else(|| "Unassigned".to_owned())
            };
            let is_assigned = !is_rec && chord_txt != "Unassigned";

            scene.quads.push(UiQuad::squircle(
                rx * s, ry * s, half * s, rh * s, 7.0 * s,
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                if is_rec { srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90) } else { bdr },
                1.0 * s, 0.0,
            ));

            let badge_w = if is_assigned { 104.0 } else { 122.0 };
            let label_w = half - badge_w - 30.0;
            scene.texts.push(UiTextRun::single_line(
                act.label().into_owned(), (rx + 10.0) * s, (ry + 11.0) * s, label_w * s,
                11.4 * s, 15.0 * s, TEXT_PRIMARY,
            ));

            let badge_x = rx + half - badge_w - if is_assigned { 24.0 } else { 8.0 };
            let rec_hit = SettingsHit {
                x: badge_x, y: ry + 6.0, w: badge_w, h: 26.0,
                action: SettingsWinAction::StartRecordHotkey(act),
            };
            let rec_hov = self.hovered && rec_hit.contains(self.cursor_log[0], self.cursor_log[1]);
            scene.quads.push(UiQuad::squircle(
                rec_hit.x * s, rec_hit.y * s, rec_hit.w * s, rec_hit.h * s, 5.0 * s,
                if is_rec {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.25)
                } else if rec_hov {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.92)
                } else {
                    srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.85)
                },
                if is_rec { srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85) } else { bdr },
                1.0 * s, 0.0,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    chord_txt, (rec_hit.x + 4.0) * s, (rec_hit.y + 6.0) * s, (rec_hit.w - 8.0) * s,
                    10.4 * s, 14.0 * s, if is_rec || is_assigned { TEXT_PRIMARY } else { TEXT_SECONDARY },
                )
                .centered(),
            );
            self.hits.push(rec_hit);

            if is_assigned {
                let clr_hit = SettingsHit {
                    x: rx + half - 22.0, y: ry + 8.0, w: 18.0, h: 22.0,
                    action: SettingsWinAction::ClearHotkey(act),
                };
                scene.quads.push(UiQuad::glyph(
                    (clr_hit.x + 4.5) * s, (clr_hit.y + 6.5) * s, 8.5 * s, 8,
                    srgb_rgba(0x9A, 0x9A, 0xA6, 0.90),
                ));
                self.hits.push(clr_hit);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_module_hub_card(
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
        glyph: u32,
        title: &str,
        desc: &str,
        target: ModuleSubPage,
    ) {
        let hr = SettingsHit {
            x, y, w, h,
            action: SettingsWinAction::SelectSection(SettingsSection::ModuleDetail(target)),
        };
        let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            x * s, y * s, w * s, h * s, 9.0 * s,
            if hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.92)
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
            },
            if hov { srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.65) } else { bdr },
            1.0 * s, 0.0,
        ));
        // Icon tile
        scene.quads.push(UiQuad::squircle(
            (x + 12.0) * s, (y + 18.0) * s, 36.0 * s, 36.0 * s, 8.0 * s,
            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.86), bdr, 1.0 * s, 0.0,
        ));
        scene.quads.push(UiQuad::glyph(
            (x + 21.0) * s, (y + 27.0) * s, 18.0 * s, glyph,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.96),
        ));
        scene.texts.push(
            UiTextRun::single_line(
                title.to_owned(), (x + 58.0) * s, (y + 16.0) * s, (w - 86.0) * s,
                13.0 * s, 17.0 * s, TEXT_PRIMARY,
            )
            .bold(),
        );
        scene.texts.push(UiTextRun::single_line(
            desc.to_owned(), (x + 58.0) * s, (y + 38.0) * s, (w - 84.0) * s,
            10.8 * s, 14.0 * s, TEXT_SECONDARY,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "›".to_owned(), (x + w - 24.0) * s, (y + 23.0) * s, 16.0 * s,
                18.0 * s, 22.0 * s, if hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
            )
            .centered(),
        );
        self.hits.push(hr);
    }

    fn draw_section_lbl(&self, scene: &mut UiScene, s: f32, x: f32, y: f32, text: &str) {
        scene.texts.push(UiTextRun::single_line(
            text.to_owned(), x * s, y * s, 560.0 * s, 10.2 * s, 13.0 * s, TEXT_SECONDARY,
        ));
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_small_pill(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        bdr: [f32; 4],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: &str,
        active: bool,
        action: SettingsWinAction,
    ) {
        let hr = SettingsHit { x, y, w, h, action };
        let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            x * s, y * s, w * s, h * s, 6.0 * s,
            if active {
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.25)
            } else if hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.92)
            } else {
                srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.85)
            },
            if active { srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85) } else { bdr },
            1.0 * s, 0.0,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                label.to_owned(), (x + 4.0) * s, (y + 6.5) * s, (w - 8.0) * s,
                10.8 * s, 14.0 * s, if active || hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
            )
            .centered(),
        );
        self.hits.push(hr);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_theme_swatches(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        card_a: f32,
        bdr: [f32; 4],
        settings: &UserSettings,
        x: f32,
        y: f32,
        w: f32,
    ) {
        let h = 72.0;
        scene.quads.push(UiQuad::squircle(
            x * s, y * s, w * s, h * s, 9.0 * s,
            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
        ));
        scene.texts.push(UiTextRun::single_line(
            "Unified Global Theme Color (Applies Everywhere)".to_owned(),
            (x + 12.0) * s, (y + 8.0) * s, 360.0 * s, 11.8 * s, 15.0 * s, TEXT_SECONDARY,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                settings.surface_theme.label().to_owned(),
                (x + w - 130.0) * s, (y + 8.0) * s, 118.0 * s, 11.8 * s, 15.0 * s, TEXT_PRIMARY,
            )
            .right(),
        );
        let gap = 7.0;
        let n = SurfaceTheme::ALL.len() as f32;
        let sw = (w - 24.0 - gap * (n - 1.0)) / n;
        for (i, th) in SurfaceTheme::ALL.into_iter().enumerate() {
            let sx = x + 12.0 + i as f32 * (sw + gap);
            let sy = y + 32.0;
            let active = settings.surface_theme == th;
            let rgb = th.surface_rgb();
            scene.quads.push(UiQuad::squircle(
                sx * s, sy * s, sw * s, 28.0 * s, 6.0 * s,
                srgb_rgba(rgb[0], rgb[1], rgb[2], 1.0),
                if active { srgb_rgba(0xF4, 0xF4, 0xF5, 0.96) } else { srgb_rgba(0xFF, 0xFF, 0xFF, 0.16) },
                if active { 2.0 * s } else { 1.0 * s }, 0.0,
            ));
            self.hits.push(SettingsHit {
                x: sx, y: sy, w: sw, h: 28.0,
                action: SettingsWinAction::SetUnifiedTheme(th),
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_compact_check_chip(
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
        on: bool,
        action: SettingsWinAction,
    ) {
        let hr = SettingsHit { x, y, w, h, action };
        let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            x * s, y * s, w * s, h * s, 7.0 * s,
            if hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.90)
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
            },
            bdr, 1.0 * s, 0.0,
        ));
        let bx = x + 10.0;
        let by = y + (h - 15.0) * 0.5;
        scene.quads.push(UiQuad::squircle(
            bx * s, by * s, 15.0 * s, 15.0 * s, 4.0 * s,
            if on {
                srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 1.0)
            } else {
                srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 1.0)
            },
            if on { srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90) } else { bdr },
            1.0 * s, 0.0,
        ));
        if on {
            scene.quads.push(UiQuad::glyph(
                (bx + 2.5) * s, (by + 2.5) * s, 10.0 * s, 12,
                srgb_rgba(0xF4, 0xF4, 0xF5, 1.0),
            ));
        }
        scene.texts.push(UiTextRun::single_line(
            label.to_owned(),
            (x + 32.0) * s, (y + (h - 15.0) * 0.5) * s, (w - 40.0) * s,
            11.4 * s, 15.0 * s, if on { TEXT_PRIMARY } else { TEXT_SECONDARY },
        ));
        self.hits.push(hr);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_card(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        card_a: f32,
        bdr: [f32; 4],
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        val_txt: &str,
        frac: f32,
        kind: SettingsSliderKind,
    ) {
        let h = 54.0;
        scene.quads.push(UiQuad::squircle(
            x * s, y * s, w * s, h * s, 8.0 * s,
            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a), bdr, 1.0 * s, 0.0,
        ));
        scene.texts.push(UiTextRun::single_line(
            label.to_owned(), (x + 12.0) * s, (y + 8.0) * s, (w - 94.0) * s, 11.8 * s, 15.0 * s, TEXT_PRIMARY,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                val_txt.to_owned(), (x + w - 92.0) * s, (y + 8.0) * s, 80.0 * s, 11.4 * s, 15.0 * s, TEXT_SECONDARY,
            )
            .right(),
        );
        let tx = x + 12.0;
        let ty = y + 34.0;
        let tw = w - 24.0;
        let th = 6.0;
        self.slider_tracks.push((kind, [tx, ty - 8.0, tw, 22.0]));
        scene.quads.push(UiQuad::squircle(
            tx * s, ty * s, tw * s, th * s, 3.0 * s,
            srgb_rgba(0x09, 0x09, 0x0B, 1.0),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.85), 1.0 * s, 0.0,
        ));
        let fw = (tw * frac.clamp(0.0, 1.0)).clamp(0.0, tw);
        if fw > 1.0 {
            scene.quads.push(UiQuad::squircle(
                tx * s, ty * s, fw * s, th * s, 3.0 * s,
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90), [0.0; 4], 0.0, 0.0,
            ));
        }
        let kx = tx + fw - 6.0;
        scene.quads.push(UiQuad::squircle(
            kx * s, (ty - 3.0) * s, 12.0 * s, 12.0 * s, 6.0 * s,
            srgb_rgba(0xE4, 0xE4, 0xEC, 1.0), srgb_rgba(0x09, 0x09, 0x0B, 0.65), 1.0 * s, 0.0,
        ));
        self.hits.push(SettingsHit {
            x: tx - 4.0, y: ty - 8.0, w: tw + 8.0, h: 22.0,
            action: SettingsWinAction::StartSlider(kind),
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_toggle_card(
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
        sub: &str,
        on: bool,
        action: SettingsWinAction,
    ) {
        let h = 48.0;
        let hr = SettingsHit { x, y, w, h, action };
        let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            x * s, y * s, w * s, h * s, 8.0 * s,
            if hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.90)
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
            },
            bdr, 1.0 * s, 0.0,
        ));
        scene.texts.push(UiTextRun::single_line(
            title.to_owned(), (x + 12.0) * s, (y + 7.5) * s, (w - 46.0) * s, 11.8 * s, 15.0 * s, TEXT_PRIMARY,
        ));
        scene.texts.push(UiTextRun::single_line(
            sub.to_owned(), (x + 12.0) * s, (y + 25.0) * s, (w - 46.0) * s, 10.2 * s, 13.5 * s, TEXT_SECONDARY,
        ));

        // Crisp 4px rounded-square checkbox
        let bx = x + w - 28.0;
        let by = y + 15.0;
        scene.quads.push(UiQuad::squircle(
            bx * s, by * s, 17.0 * s, 17.0 * s, 4.0 * s,
            if on {
                srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 1.0)
            } else {
                srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 1.0)
            },
            if on {
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90)
            } else {
                bdr
            },
            1.0 * s, 0.0,
        ));
        if on {
            scene.quads.push(UiQuad::glyph(
                (bx + 3.0) * s, (by + 3.0) * s, 11.0 * s, 12,
                srgb_rgba(0xF4, 0xF4, 0xF5, 1.0),
            ));
        }
        self.hits.push(hr);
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
        action: SettingsWinAction,
    ) {
        let hr = SettingsHit { x, y, w, h, action };
        let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            x * s, y * s, w * s, h * s, 6.0 * s,
            if hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.92)
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
            },
            bdr, 1.0 * s, 0.0,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                label.to_owned(), (x + 8.0) * s, (y + (h - 15.0) * 0.5) * s, (w - 16.0) * s,
                11.6 * s, 15.0 * s, TEXT_PRIMARY,
            )
            .centered(),
        );
        self.hits.push(hr);
    }
}
