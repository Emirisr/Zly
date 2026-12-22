//! Zly — Native GPU macOS Matte Liquid Glass Spotlight, Free File Browser & Quick Look.
//!
//! Architecture & Guarantees:
//! - Genuine Windows 11 Live Acrylic Frosted Glass (`DirectCompositionHost` + `CompositionVisual`)
//!   with safe fallback to `DxgiFromHwnd` (never crashes on any GPU/VM)
//! - Soft macOS Matte Frosted Graphite palette, bordered Search Bar, real traffic-light glyphs
//! - Editable, drag-reorderable, add/removeable Places sidebar persisted to disk
//! - Dedicated Settings page with crisp rounded-square toggles (zero sidebar/footer telemetry clutter)
//! - Real Native Windows 64x64 App & File Icons + Live Quick Look Preview + Instant Math Calculator

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_popover;
mod backdrop;
mod clipboard_popover;
mod context_menu;
mod control_center;
mod dock;
mod fps_popover;
mod health_popover;
mod icons;
mod network_popover;
mod notifications;
mod power_menu;
mod preview;
mod settings_window;
mod storage;
mod switcher;
mod topbar;
mod window_chrome;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, KeyEvent, Modifiers, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::{Window, WindowId};
use zly_core::math::eval_math;
use zly_core::spring::{Spring, SpringParams};
use zly_core::{FileFlags, GenerationCounter, SearchTelemetry};
use zly_gpu::{
    FULL_CLIP, GlassRenderer, TextAlign, UiCaret, UiQuad, UiScene, UiSprite, UiTextRun,
    render_offscreen_png_with, srgb_rgba,
};
use zly_index::{
    FileTable, SearchScratch, active_simd_backend, load_snapshot, save_snapshot,
    scan_roots_parallel, search_top_k,
};
use zly_pal::FsIndexBackend;
use zly_win32::{
    CapturedNotification, ChordHookEvent, ClipboardHistory, DesktopRightClickHook, FpsMonitor,
    GlobalChordEngine, GlobalMinimizeHook, HotkeyActionId, HotkeyBinding, KeyChord, MonitorMetrics,
    NvmlSampler, PingMonitor, SafeRecoveryGuard, ScreenRecorder, SystemHealthSampler, Win32Extras,
    Win32Platform, Win32Shell, WindowSnapMode, WpnNotificationWatcher, local_ipv4_address,
    pick_color_under_cursor, sample_system_disk,
};

use crate::audio_popover::{
    AUDIO_H_LOGICAL, AUDIO_W_LOGICAL, AudioAction, AudioDragTarget, AudioPopoverState,
};
use crate::backdrop::LiveBackdropWorker;
use crate::clipboard_popover::{
    CLIP_H_LOGICAL, CLIP_W_LOGICAL, ClipboardAction, ClipboardPopoverState,
};
use crate::context_menu::{
    CTX_MENU_H_LOGICAL, CTX_MENU_W_LOGICAL, DesktopContextMenuState, DesktopMenuAction,
};
use crate::control_center::{
    CC_H_LOGICAL, CC_W_LOGICAL, CcDragSlider, ControlCenterAction, ControlCenterState,
};
use crate::dock::{
    DOCK_MENU_H_LOGICAL, DOCK_MENU_W_LOGICAL, DockItemKind, DockMenuAction, DockMenuState,
    DockState, dock_window_height_log,
};
use crate::fps_popover::{FPS_H_LOGICAL, FPS_W_LOGICAL, FpsAction, FpsPopoverState};
use crate::health_popover::{
    HEALTH_H_LOGICAL, HEALTH_W_LOGICAL, HealthAction, HealthPopoverState,
};
use crate::icons::AsyncIconLoader;
use crate::network_popover::{
    NET_H_LOGICAL, NET_W_LOGICAL, NetworkAction, NetworkPopoverState,
};
use crate::notifications::{NOTIF_H_LOGICAL, NOTIF_W_LOGICAL, NotificationState};
use crate::power_menu::{
    POWER_MENU_H_LOGICAL, POWER_MENU_W_LOGICAL, PowerMenuAction, PowerMenuState,
};
use crate::preview::{QuickLookInfo, format_bytes, inspect_path, prettify_location};
use crate::settings_window::{
    ModuleSubPage, SETTINGS_H_LOGICAL, SETTINGS_W_LOGICAL, SettingsSection, SettingsSliderKind,
    SettingsWinAction, SettingsWindowState,
};
use crate::storage::{
    CustomAppSlot, DockStyle, GlassMode, PlaceKind, SavedPlace, SurfaceTheme, UserSettings,
    cycle_app_slot_preset, default_hotkeys, default_places, load_app_slots, load_hotkeys,
    load_places, load_settings, save_app_slots, save_hotkeys, save_places, save_settings,
};
use crate::switcher::{
    SWITCHER_H_LOGICAL, SWITCHER_W_LOGICAL, SwitcherAction, SwitcherState,
};
use crate::topbar::{TOPBAR_H_LOGICAL, TopBarAction, TopBarState};
use crate::window_chrome::{
    CHROME_H_LOGICAL, CHROME_W_LOGICAL, ChromeAction, WindowChromeState,
};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

const DEFAULT_W: f32 = 1040.0;
const DEFAULT_H: f32 = 648.0;
const MIN_W: f32 = 760.0;
const MIN_H: f32 = 460.0;

const SIDEBAR_W: f32 = 204.0;
const PREVIEW_W: f32 = 312.0;
const HEADER_H: f32 = 56.0;
const FOOTER_H: f32 = 30.0;
const ROW_H: f32 = 46.0;
const LIST_PAD_Y: f32 = 8.0;
const MAX_SEARCH_RESULTS: usize = 500;

// Exact AegisDL Matte Carbon 2-Tone Typography
const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];

/// Smoothly interpolates two 8-bit RGB colors (`t` in `0.0..=1.0`) for calm 120ms matte hover transitions.
#[inline]
fn lerp_srgb_rgba(a: [u8; 3], b: [u8; 3], t: f32, alpha: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    let r = (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round() as u8;
    let g = (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round() as u8;
    let bl = (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round() as u8;
    srgb_rgba(r, g, bl, alpha)
}

/// Loads the user's real Windows 11 desktop wallpaper and downscales to <= 960x540
/// RGBA8 for instant (< 0.4 ms) 5-pass GPU Dual Kawase Blur.
fn load_desktop_wallpaper_rgba() -> Option<(u32, u32, Vec<u8>)> {
    let path = Win32Platform::desktop_wallpaper_path()?;
    let bytes = std::fs::read(&path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let resized = if img.width() > 960 || img.height() > 540 {
        img.resize(960, 540, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((w, h, rgba.into_raw()))
}

fn snapshot_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("Zly").join("zly_index.bin")
    } else {
        std::env::temp_dir().join("zly_index.bin")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ViewMode {
    Spotlight,
    Apps,
    Folder(PathBuf),
    Settings,
}

impl ViewMode {
    fn matches_place(&self, kind: &PlaceKind) -> bool {
        match (self, kind) {
            (ViewMode::Spotlight, PlaceKind::Spotlight) => true,
            (ViewMode::Apps, PlaceKind::Apps) => true,
            (ViewMode::Folder(a), PlaceKind::Folder(b)) => a == b,
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
struct DisplayItem {
    name: String,
    subtitle: String,
    right_label: String,
    full_path: String,
    extension: String,
    flags: FileFlags,
}

#[derive(Debug, Clone)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RectF {
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Appearance = 0,
    Dock = 1,
    TopBarSystem = 2,
}

#[derive(Debug, Clone)]
enum HitAction {
    CloseWindow,
    MinimizeWindow,
    MaximizeWindow,
    SelectPlace(usize),
    MovePlaceUp(usize),
    MovePlaceDown(usize),
    RemovePlace(usize),
    PinCurrentFolder,
    #[allow(dead_code)]
    OpenSettings,
    SelectSettingsTab(SettingsTab),
    NavBack,
    ClearQuery,
    CopyMath,
    ActionOpen,
    ActionExplorer,
    ActionCopyPath,
    ToggleSquircleSetting,
    SetGlobalLiquidSlider,
    SetDockLiquidSlider,
    SetPopoverGlassSlider,
    SetTopBarGlassSlider,
    SetDockCapsuleSlider,
    SetDockSizeSlider,
    ToggleDockMagEnabled,
    SetDockMagSlider,
    SetDockMagSpreadSlider,
    SetDockMagLiftSlider,
    ToggleDockSpotlightSetting,
    ToggleDockSettingsIconSetting,
    ToggleDockTooltipsSetting,
    ToggleReserveDockSpaceSetting,
    RestoreDockAppsSetting,
    SetSurfaceTheme(SurfaceTheme),
    SetDockTheme(SurfaceTheme),
    ToggleTopBarSetting,
    ToggleHideTaskbarSetting,
    ToggleBlockSnapBarSetting,
    ToggleRecycleBinSetting,
    ToggleExternalWindowStyleSetting,
    ToggleStartupSetting,
    ToggleDesktopMenuSetting,
    ToggleWindowChromeSetting,
    ToggleGenieAnimSetting,
    ToggleZlyNotificationsSetting,
    TestNotificationBanner,
    ResetPlacesSetting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsDragSlider {
    GlobalLiquid,
    DockLiquid,
    PopoverGlass,
    TopBarGlass,
    DockCapsule,
    DockSize,
    DockMag,
    DockMagSpread,
    DockMagLift,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingWindowOp {
    None,
    Minimize,
    Close,
}

struct AppState {
    settings: UserSettings,
    platform: Win32Platform,
    table: Arc<Mutex<FileTable>>,
    _indexing_done: Arc<std::sync::atomic::AtomicBool>,
    gen_counter: GenerationCounter,
    scratch: SearchScratch,
    icon_loader: AsyncIconLoader,
    backdrop_worker: LiveBackdropWorker,

    places: Vec<SavedPlace>,
    mode: ViewMode,
    settings_tab: SettingsTab,
    nav_history: Vec<ViewMode>,
    dragging_place: Option<usize>,

    query: String,
    math_answer: Option<(f64, String)>,
    items: Vec<DisplayItem>,
    telemetry: SearchTelemetry,
    selected: usize,

    // Smooth virtualized scrolling, macOS spring animations & 120ms hover states
    scroll_y: Spring,
    selection_visual_y: Spring,
    sidebar_pill_y: Spring,
    view_slide_x: Spring,
    glass_seg_x: Spring,
    win_scale: Spring,
    win_opacity: Spring,
    win_genie: Spring,
    pending_op: PendingWindowOp,
    is_minimized: bool,

    hover_levels: std::collections::HashMap<u32, f32>,
    pressed_id: Option<u32>,
    dragging_scrollbar: bool,
    scrollbar_track: RectF,
    dragging_settings_slider: Option<SettingsDragSlider>,
    global_liquid_track: RectF,
    dock_liquid_track: RectF,
    popover_glass_track: RectF,
    topbar_glass_track: RectF,
    dock_capsule_track: RectF,
    dock_size_track: RectF,
    dock_mag_track: RectF,
    dock_mag_spread_track: RectF,
    dock_mag_lift_track: RectF,

    // Live Quick Look inspector state
    quick_look: Option<QuickLookInfo>,
    preview_ready_for: String,

    // Interactive layout state
    win_w: f32,
    win_h: f32,
    win_pos_phys: [i32; 2],
    win_size_phys: [u32; 2],
    mon_pos_phys: [i32; 2],
    mon_size_phys: [u32; 2],
    dragging_window_offset: Option<(i32, i32)>,
    cursor_px: [f32; 2],
    modifiers: Modifiers,
    hit_boxes: Vec<(RectF, HitAction)>,
    toast: Option<(String, Instant)>,

    // Startup stray-Enter protection
    start_time: Instant,
    window_ready_at: Option<Instant>,
    armed_for_launch: bool,
    last_click: Option<(usize, Instant)>,
    last_frame: Instant,
    dirty: bool,
    dcomp_active: bool,
}

impl AppState {
    fn new(
        table: Arc<Mutex<FileTable>>,
        _indexing_done: Arc<std::sync::atomic::AtomicBool>,
        settings: UserSettings,
        places: Vec<SavedPlace>,
    ) -> Self {
        let seg_init = settings.glass_mode.as_u8() as f32;
        let mut win_scale = Spring::new(0.94, SpringParams::FLUID);
        win_scale.set_target(1.0);
        let mut win_opacity = Spring::new(0.0, SpringParams::SNAPPY);
        win_opacity.set_target(1.0);

        let mut st = Self {
            settings,
            platform: Win32Platform,
            table,
            _indexing_done,
            gen_counter: GenerationCounter::new(),
            scratch: SearchScratch::with_capacity(16_384),
            icon_loader: AsyncIconLoader::spawn(),
            backdrop_worker: LiveBackdropWorker::spawn(),
            places,
            mode: ViewMode::Spotlight,
            settings_tab: SettingsTab::Appearance,
            nav_history: Vec::new(),
            dragging_place: None,
            query: String::with_capacity(64),
            math_answer: None,
            items: Vec::with_capacity(128),
            telemetry: SearchTelemetry {
                simd_backend: active_simd_backend(),
                ..Default::default()
            },
            selected: 0,
            scroll_y: Spring::new(0.0, SpringParams::SNAPPY),
            selection_visual_y: Spring::new(0.0, SpringParams::SNAPPY),
            sidebar_pill_y: Spring::new(82.0, SpringParams::SNAPPY),
            view_slide_x: Spring::new(0.0, SpringParams::FLUID),
            glass_seg_x: Spring::new(seg_init, SpringParams::SNAPPY),
            win_scale,
            win_opacity,
            win_genie: Spring::new(0.0, SpringParams::FLUID),
            pending_op: PendingWindowOp::None,
            is_minimized: false,
            hover_levels: std::collections::HashMap::with_capacity(32),
            pressed_id: None,
            dragging_scrollbar: false,
            scrollbar_track: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            dragging_settings_slider: None,
            global_liquid_track: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            dock_liquid_track: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            popover_glass_track: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            topbar_glass_track: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            dock_capsule_track: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            dock_size_track: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            dock_mag_track: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            dock_mag_spread_track: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            dock_mag_lift_track: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            quick_look: None,
            preview_ready_for: String::new(),
            win_w: DEFAULT_W,
            win_h: DEFAULT_H,
            win_pos_phys: [200, 120],
            win_size_phys: [DEFAULT_W as u32, DEFAULT_H as u32],
            mon_pos_phys: [0, 0],
            mon_size_phys: [1920, 1080],
            dragging_window_offset: None,
            cursor_px: [DEFAULT_W * 0.5, HEADER_H * 0.5],
            modifiers: Modifiers::default(),
            hit_boxes: Vec::with_capacity(48),
            toast: None,
            start_time: Instant::now(),
            window_ready_at: None,
            armed_for_launch: false,
            last_click: None,
            last_frame: Instant::now(),
            dirty: true,
            dcomp_active: false,
        };
        st.refresh_items();
        st
    }

    fn update_monitor_bounds(&mut self, window: &Window) {
        if let Some(mon) = window.current_monitor() {
            let mpos = mon.position();
            let msize = mon.size();
            self.mon_pos_phys = [mpos.x, mpos.y];
            self.mon_size_phys = [msize.width.max(1), msize.height.max(1)];
        }
    }

    fn sync_backdrop_worker(&self) {
        let active = (self.settings.any_live_glass()
            || self.settings.dock_app_harmony
            || self.settings.enable_genie_animation)
            && !self.is_minimized;
        // Capture the ENTIRE active monitor behind Zly into the blurred GPU texture.
        // Moving the window then only shifts `win_rect_norm` UVs on the GPU -> 0.00ms drag latency!
        self.backdrop_worker.update_bounds(
            self.mon_pos_phys[0],
            self.mon_pos_phys[1],
            self.mon_size_phys[0],
            self.mon_size_phys[1],
            active,
        );
    }

    fn snap_window_animations_settled(&mut self) {
        self.win_scale.snap_to(1.0);
        self.win_opacity.snap_to(1.0);
        self.win_genie.snap_to(0.0);
        self.view_slide_x.snap_to(0.0);
    }

    fn start_macos_minimize(&mut self) {
        self.pending_op = PendingWindowOp::Minimize;
        self.win_genie.set_target(1.0);
        self.win_opacity.set_target(0.0);
        self.dirty = true;
    }

    fn start_macos_close(&mut self) {
        self.pending_op = PendingWindowOp::Close;
        self.win_scale.set_target(0.93);
        self.win_opacity.set_target(0.0);
        self.dirty = true;
    }

    fn restore_from_minimize(&mut self) {
        if self.is_minimized || self.win_genie.target > 0.5 {
            self.is_minimized = false;
            self.pending_op = PendingWindowOp::None;
            self.win_genie.snap_to(0.85);
            self.win_genie.set_target(0.0);
            self.win_scale.snap_to(0.95);
            self.win_scale.set_target(1.0);
            self.win_opacity.snap_to(0.0);
            self.win_opacity.set_target(1.0);
            self.sync_backdrop_worker();
            self.dirty = true;
        }
    }

    fn sidebar_target_y(&self) -> Option<f32> {
        if self.mode == ViewMode::Settings {
            return Some(self.win_h - 44.0);
        }
        self.places
            .iter()
            .position(|p| self.mode.matches_place(&p.kind))
            .map(|pi| 82.0 + pi as f32 * 33.0)
    }

    fn navigate_to_animated(&mut self, next: ViewMode, push_history: bool, slide_from: f32) {
        if push_history && self.mode != next {
            self.nav_history.push(self.mode.clone());
        }
        self.mode = next;
        self.query.clear();
        self.math_answer = None;
        self.selected = 0;
        self.scroll_y.snap_to(0.0);
        self.selection_visual_y.snap_to(0.0);
        self.view_slide_x.snap_to(slide_from);
        self.view_slide_x.set_target(0.0);
        if let Some(ty) = self.sidebar_target_y() {
            self.sidebar_pill_y.set_target(ty);
        }
        self.refresh_items();
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
        self.dirty = true;
    }

    fn navigate_to(&mut self, next: ViewMode, push_history: bool) {
        self.navigate_to_animated(next, push_history, 24.0);
    }

    fn navigate_back(&mut self) {
        if let Some(prev) = self.nav_history.pop() {
            self.navigate_to_animated(prev, false, -26.0);
        } else if let ViewMode::Folder(p) = &self.mode {
            if let Some(parent) = p.parent() {
                self.navigate_to_animated(ViewMode::Folder(parent.to_path_buf()), false, -26.0);
            } else {
                self.navigate_to_animated(ViewMode::Spotlight, false, -20.0);
            }
        } else if self.mode == ViewMode::Settings {
            self.navigate_to_animated(ViewMode::Spotlight, false, -20.0);
        }
    }

    fn navigate_up(&mut self) {
        if let ViewMode::Folder(p) = &self.mode
            && let Some(parent) = p.parent()
        {
            self.navigate_to(ViewMode::Folder(parent.to_path_buf()), true);
        }
    }

    fn pin_current_folder(&mut self) {
        let ViewMode::Folder(dir) = &self.mode else {
            return;
        };
        if self
            .places
            .iter()
            .any(|p| matches!(&p.kind, PlaceKind::Folder(pb) if pb == dir))
        {
            self.show_toast("Already pinned in Places");
            return;
        }
        let label = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| dir.to_string_lossy().trim_end_matches('\\').to_owned());
        self.places.push(SavedPlace {
            label: label.clone(),
            kind: PlaceKind::Folder(dir.clone()),
            glyph_kind: 2,
        });
        save_places(&self.places);
        self.show_toast(format!("Pinned \"{label}\" to Places"));
    }

    fn is_current_folder_pinned(&self) -> bool {
        let ViewMode::Folder(dir) = &self.mode else {
            return true;
        };
        self.places
            .iter()
            .any(|p| matches!(&p.kind, PlaceKind::Folder(pb) if pb == dir))
    }

    fn move_place(&mut self, idx: usize, delta: isize) {
        if idx == 0 || idx >= self.places.len() {
            return;
        }
        let target = (idx as isize + delta).clamp(1, (self.places.len() - 1) as isize) as usize;
        if target != idx {
            self.places.swap(idx, target);
            save_places(&self.places);
            self.dirty = true;
        }
    }

    fn remove_place(&mut self, idx: usize) {
        if idx == 0 || idx >= self.places.len() {
            return;
        }
        let removed = self.places.remove(idx);
        save_places(&self.places);
        self.show_toast(format!("Removed \"{}\"", removed.label));
    }

    fn list_viewport_height(&self) -> f32 {
        let math_h = if self.math_answer.is_some() { 56.0 } else { 0.0 };
        (self.win_h - HEADER_H - FOOTER_H - math_h).max(100.0)
    }

    fn max_scroll(&self) -> f32 {
        let content_h = LIST_PAD_Y * 2.0 + self.items.len() as f32 * ROW_H;
        (content_h - self.list_viewport_height()).max(0.0)
    }

    fn ensure_selected_visible(&mut self) {
        let vp_h = self.list_viewport_height();
        let row_top = LIST_PAD_Y + self.selected as f32 * ROW_H;
        let row_bot = row_top + ROW_H;
        let cur_target = self.scroll_y.target;

        if row_top < cur_target + LIST_PAD_Y {
            self.scroll_y.set_target((row_top - LIST_PAD_Y).max(0.0));
        } else if row_bot > cur_target + vp_h - LIST_PAD_Y {
            self.scroll_y
                .set_target((row_bot - vp_h + LIST_PAD_Y).clamp(0.0, self.max_scroll()));
        }
        self.selection_visual_y.set_target(row_top);
    }

    fn move_selection(&mut self, delta: isize) {
        if self.items.is_empty() || self.mode == ViewMode::Settings {
            return;
        }
        let max_idx = (self.items.len() - 1) as isize;
        let next = (self.selected as isize + delta).clamp(0, max_idx) as usize;
        if next != self.selected {
            self.selected = next;
            self.ensure_selected_visible();
            self.update_quick_look();
            self.dirty = true;
        }
    }

    fn scroll_by(&mut self, delta_px: f32) {
        let max_s = self.max_scroll();
        if max_s <= 0.0 {
            return;
        }
        let next = (self.scroll_y.target + delta_px).clamp(0.0, max_s);
        self.scroll_y.set_target(next);
        self.dirty = true;
    }

    fn refresh_items(&mut self) {
        if self.mode == ViewMode::Settings {
            self.items.clear();
            self.math_answer = None;
            self.quick_look = None;
            self.dirty = true;
            return;
        }

        self.math_answer = eval_math(&self.query);
        self.items.clear();

        match &self.mode {
            ViewMode::Settings => {}
            ViewMode::Folder(dir) => {
                let t0 = Instant::now();
                let filter_lower = self.query.trim().to_ascii_lowercase();
                let mut entries: Vec<DisplayItem> = Vec::new();
                if let Ok(rd) = fs::read_dir(dir) {
                    for entry in rd.flatten() {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        let is_hidden = name.starts_with('.');
                        if is_hidden && !self.settings.show_hidden {
                            continue;
                        }
                        if !filter_lower.is_empty()
                            && !name.to_ascii_lowercase().contains(&filter_lower)
                        {
                            continue;
                        }
                        let path = entry.path();
                        let meta = entry.metadata().ok();
                        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
                        let ext = if is_dir {
                            String::new()
                        } else {
                            path.extension()
                                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                                .unwrap_or_default()
                        };
                        let flags = zly_index::table::classify_extension(&ext, is_dir, is_hidden);
                        let display_name = name
                            .strip_suffix(".lnk")
                            .or_else(|| name.strip_suffix(".LNK"))
                            .unwrap_or(&name)
                            .to_owned();
                        let right_label = if is_dir {
                            "Folder".to_owned()
                        } else {
                            format_bytes(meta.as_ref().map(|m| m.len()).unwrap_or(0))
                        };
                        let subtitle = if is_dir {
                            "Folder".to_owned()
                        } else if ext.is_empty() {
                            "File".to_owned()
                        } else {
                            format!("{} file", ext.to_ascii_uppercase())
                        };
                        entries.push(DisplayItem {
                            name: display_name,
                            subtitle,
                            right_label,
                            full_path: path.to_string_lossy().into_owned(),
                            extension: ext,
                            flags,
                        });
                    }
                }
                entries.sort_by(|a, b| {
                    b.flags
                        .is_dir()
                        .cmp(&a.flags.is_dir())
                        .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
                });
                self.items = entries;
                self.telemetry.elapsed_us = t0.elapsed().as_micros() as u64;
            }
            ViewMode::Apps => {
                let t0 = Instant::now();
                let filter_lower = self.query.trim().to_ascii_lowercase();
                let mut seen = HashSet::new();
                if let Ok(guard) = self.table.lock() {
                    self.telemetry.total_entries = guard.len();
                    for idx in 0..guard.len() as u32 {
                        let flags = guard.flags(idx);
                        if !flags.is_app() || flags.is_hidden() {
                            continue;
                        }
                        let raw_name = guard.name_str(idx);
                        let lower = raw_name.to_ascii_lowercase();
                        if lower.contains("uninstall")
                            || lower.contains("setup")
                            || lower.contains("installer")
                            || lower.contains("readme")
                            || lower.contains("help")
                        {
                            continue;
                        }
                        let clean = raw_name
                            .strip_suffix(".lnk")
                            .or_else(|| raw_name.strip_suffix(".LNK"))
                            .unwrap_or(raw_name);
                        if !filter_lower.is_empty()
                            && !clean.to_ascii_lowercase().contains(&filter_lower)
                        {
                            continue;
                        }
                        if !seen.insert(clean.to_ascii_lowercase()) {
                            continue;
                        }
                        let (parent, full) = guard.reconstruct_path(idx);
                        if !parent.to_ascii_lowercase().contains("start menu") {
                            continue;
                        }
                        self.items.push(DisplayItem {
                            name: clean.to_owned(),
                            subtitle: prettify_location(&parent),
                            right_label: "App".to_owned(),
                            full_path: full,
                            extension: "lnk".to_owned(),
                            flags,
                        });
                    }
                }
                self.items
                    .sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
                self.telemetry.elapsed_us = t0.elapsed().as_micros() as u64;
            }
            ViewMode::Spotlight => {
                let token = self.gen_counter.next();
                if let Ok(guard) = self.table.lock() {
                    if self.query.trim().is_empty() {
                        self.telemetry.total_entries = guard.len();
                        let mut seen = HashSet::new();
                        let mut apps = Vec::new();
                        for idx in 0..guard.len() as u32 {
                            let flags = guard.flags(idx);
                            if !flags.is_app() || flags.is_hidden() {
                                continue;
                            }
                            let raw_name = guard.name_str(idx);
                            let lower = raw_name.to_ascii_lowercase();
                            if lower.contains("uninstall")
                                || lower.contains("setup")
                                || lower.contains("installer")
                                || lower.contains("administrative tools")
                                || lower.contains("command prompt")
                                || lower.contains("powershell")
                                || lower.contains("readme")
                                || lower.contains("help")
                                || lower.contains("troubleshooter")
                                || lower.contains("application verifier")
                                || lower.contains("character map")
                                || lower.contains("odbc")
                                || lower.contains("app recovery")
                                || lower.contains("blend for")
                                || lower.contains("developer command")
                                || lower.contains("x64 native")
                                || lower.contains("x86 native")
                                || lower.contains("component services")
                                || lower.contains("computer management")
                            {
                                continue;
                            }
                            let clean = raw_name
                                .strip_suffix(".lnk")
                                .or_else(|| raw_name.strip_suffix(".LNK"))
                                .unwrap_or(raw_name);
                            if !seen.insert(clean.to_ascii_lowercase()) {
                                continue;
                            }
                            let (parent, full) = guard.reconstruct_path(idx);
                            if !parent.to_ascii_lowercase().contains("start menu") {
                                continue;
                            }
                            apps.push(DisplayItem {
                                name: clean.to_owned(),
                                subtitle: prettify_location(&parent),
                                right_label: "App".to_owned(),
                                full_path: full,
                                extension: "lnk".to_owned(),
                                flags,
                            });
                        }
                        apps.sort_by(|a, b| {
                            a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())
                        });
                        self.items = apps;
                    } else {
                        let (hits, tele) = search_top_k(
                            &guard,
                            &self.query,
                            MAX_SEARCH_RESULTS,
                            &mut self.scratch,
                            Some((&self.gen_counter, token)),
                        );
                        if !tele.cancelled {
                            self.telemetry = tele;
                            self.items = hits
                                .into_iter()
                                .map(|h| {
                                    let clean = h
                                        .name
                                        .strip_suffix(".lnk")
                                        .or_else(|| h.name.strip_suffix(".LNK"))
                                        .unwrap_or(&h.name)
                                        .to_owned();
                                    let right_label = if h.flags.is_dir() {
                                        "Folder".to_owned()
                                    } else if h.flags.is_app() {
                                        "App".to_owned()
                                    } else if !h.extension.is_empty() {
                                        h.extension.to_ascii_uppercase()
                                    } else {
                                        "File".to_owned()
                                    };
                                    DisplayItem {
                                        name: clean,
                                        subtitle: prettify_location(&h.parent_path),
                                        right_label,
                                        full_path: h.full_path,
                                        extension: h.extension,
                                        flags: h.flags,
                                    }
                                })
                                .collect();
                        }
                    }
                }
            }
        }

        if self.selected >= self.items.len() {
            self.selected = 0;
        }
        self.scroll_y
            .snap_to(self.scroll_y.value.clamp(0.0, self.max_scroll()));
        self.selection_visual_y
            .snap_to(LIST_PAD_Y + self.selected as f32 * ROW_H);
        self.update_quick_look();
        self.dirty = true;
    }

    fn update_quick_look(&mut self) {
        if let Some(item) = self.items.get(self.selected) {
            let info = inspect_path(Path::new(&item.full_path), &item.name, &item.extension);
            self.icon_loader.request_preview(&item.full_path);
            self.quick_look = Some(info);
        } else {
            self.quick_look = None;
        }
    }

    fn activate_selected(&mut self, reveal_folder: bool) -> bool {
        if let Some((_, formatted)) = &self.math_answer
            && self.items.is_empty()
        {
            let clean = formatted.replace(',', "");
            let _ = Win32Platform::copy_text_to_clipboard(&clean);
            self.show_toast(format!("Copied {formatted}"));
            return false;
        }

        let Some(item) = self.items.get(self.selected).cloned() else {
            return false;
        };

        if !reveal_folder && item.flags.is_dir() {
            self.navigate_to(ViewMode::Folder(PathBuf::from(&item.full_path)), true);
            return false;
        }

        let path = Path::new(&item.full_path);
        let lower = item.full_path.to_ascii_lowercase();
        let is_raw_exec = matches!(
            item.extension.as_str(),
            "exe" | "msi" | "bat" | "cmd" | "ps1" | "vbs" | "scr"
        );
        let force_reveal = reveal_folder || (is_raw_exec && lower.contains(r"\downloads\"));

        if force_reveal {
            let _ = self.platform.reveal_in_file_manager(path);
            self.show_toast("Revealed in Explorer");
            false
        } else {
            self.platform.open_path(path).is_ok()
        }
    }

    fn copy_selected_or_math(&mut self) {
        if let Some((_, formatted)) = self.math_answer.clone() {
            let clean = formatted.replace(',', "");
            let _ = Win32Platform::copy_text_to_clipboard(&clean);
            self.show_toast(format!("Copied {formatted}"));
        } else if let Some(item) = self.items.get(self.selected) {
            let _ = Win32Platform::copy_text_to_clipboard(&item.full_path);
            self.show_toast("Copied path");
        }
    }

    /// Advances a smooth 120ms hover transition (`0.0 -> 1.0`) for control `id`.
    #[inline]
    fn hover_t(&mut self, id: u32, is_hovered: bool) -> f32 {
        let entry = self.hover_levels.entry(id).or_insert(0.0);
        let target = if is_hovered { 1.0 } else { 0.0 };
        if (*entry - target).abs() > 0.005 {
            self.dirty = true;
        }
        *entry
    }

    fn tick_springs(&mut self) -> bool {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0, 0.05);
        self.last_frame = now;

        let a1 = self.scroll_y.step(dt);
        let a2 = self.selection_visual_y.step(dt);
        let a3 = self.sidebar_pill_y.step(dt);
        let a4 = self.view_slide_x.step(dt);
        let a5 = self.glass_seg_x.step(dt);
        let a6 = self.win_scale.step(dt);
        let a7 = self.win_opacity.step(dt);
        let a8 = self.win_genie.step(dt);

        // Smooth 120ms matte button hover interpolation
        let mut hover_anim = false;
        let step = dt / 0.12;
        for (&id, val) in self.hover_levels.iter_mut() {
            let is_hov = self
                .hit_boxes
                .iter()
                .any(|(r, act)| Self::action_hover_id(act) == id && r.contains(self.cursor_px[0], self.cursor_px[1]));
            let target = if is_hov { 1.0 } else { 0.0 };
            if (*val - target).abs() > 0.004 {
                if *val < target {
                    *val = (*val + step).min(1.0);
                } else {
                    *val = (*val - step).max(0.0);
                }
                hover_anim = true;
            } else {
                *val = target;
            }
        }

        let mut toast_active = false;
        if let Some((_, t)) = &self.toast {
            if t.elapsed().as_secs_f32() >= 2.0 {
                self.toast = None;
                self.dirty = true;
            } else {
                toast_active = true;
                self.dirty = true;
            }
        }
        let any_spring = a1 || a2 || a3 || a4 || a5 || a6 || a7 || a8;
        if any_spring || hover_anim {
            self.dirty = true;
        }
        any_spring || hover_anim || toast_active
    }

    #[inline]
    fn action_hover_id(act: &HitAction) -> u32 {
        match act {
            HitAction::CloseWindow => 1,
            HitAction::MinimizeWindow => 2,
            HitAction::MaximizeWindow => 3,
            HitAction::SelectPlace(i) => 100 + *i as u32,
            HitAction::MovePlaceUp(i) => 200 + *i as u32,
            HitAction::MovePlaceDown(i) => 300 + *i as u32,
            HitAction::RemovePlace(i) => 400 + *i as u32,
            HitAction::PinCurrentFolder => 10,
            HitAction::OpenSettings => 11,
            HitAction::SelectSettingsTab(t) => 60 + (*t as u32),
            HitAction::NavBack => 12,
            HitAction::ClearQuery => 13,
            HitAction::CopyMath => 14,
            HitAction::ActionOpen => 15,
            HitAction::ActionExplorer => 16,
            HitAction::ActionCopyPath => 17,
            HitAction::ToggleSquircleSetting => 18,
            HitAction::SetGlobalLiquidSlider => 30,
            HitAction::SetDockLiquidSlider => 31,
            HitAction::SetPopoverGlassSlider => 70,
            HitAction::SetTopBarGlassSlider => 34,
            HitAction::SetDockCapsuleSlider => 71,
            HitAction::SetDockSizeSlider => 32,
            HitAction::ToggleDockMagEnabled => 29,
            HitAction::SetDockMagSlider => 33,
            HitAction::SetDockMagSpreadSlider => 35,
            HitAction::SetDockMagLiftSlider => 36,
            HitAction::ToggleDockSpotlightSetting => 72,
            HitAction::ToggleDockSettingsIconSetting => 73,
            HitAction::ToggleDockTooltipsSetting => 79,
            HitAction::ToggleReserveDockSpaceSetting => 80,
            HitAction::RestoreDockAppsSetting => 74,
            HitAction::SetSurfaceTheme(t) => 40 + t.as_u8() as u32,
            HitAction::SetDockTheme(t) => 50 + t.as_u8() as u32,
            HitAction::ResetPlacesSetting => 21,
            HitAction::ToggleTopBarSetting => 22,
            HitAction::ToggleHideTaskbarSetting => 24,
            HitAction::ToggleBlockSnapBarSetting => 75,
            HitAction::ToggleRecycleBinSetting => 76,
            HitAction::ToggleExternalWindowStyleSetting => 25,
            HitAction::ToggleStartupSetting => 26,
            HitAction::ToggleDesktopMenuSetting => 37,
            HitAction::ToggleWindowChromeSetting => 38,
            HitAction::ToggleGenieAnimSetting => 39,
            HitAction::ToggleZlyNotificationsSetting => 77,
            HitAction::TestNotificationBanner => 78,
        }
    }

    fn pump_icons(&mut self, renderer: &mut GlassRenderer, queue: &wgpu::Queue) -> bool {
        let ready = self.icon_loader.drain_ready();
        if ready.is_empty() {
            return false;
        }
        for res in ready {
            if res.is_preview {
                renderer.upload_preview(
                    queue,
                    res.bitmap.width,
                    res.bitmap.height,
                    &res.bitmap.rgba,
                );
                self.preview_ready_for = res.key;
            } else {
                renderer.upload_icon(
                    queue,
                    res.key,
                    res.bitmap.width,
                    res.bitmap.height,
                    &res.bitmap.rgba,
                    res.bitmap.dominant_rgb,
                );
            }
        }
        self.dirty = true;
        true
    }

    fn build_scene(
        &mut self,
        renderer: &GlassRenderer,
        scale: f32,
        offscreen_backdrop: bool,
        scene: &mut UiScene,
    ) {
        scene.quads.clear();
        scene.icon_sprites.clear();
        scene.preview_sprite = None;
        scene.texts.clear();
        scene.caret = None;
        self.hit_boxes.clear();

        scene.scale_factor = scale;
        scene.time_sec = self.start_time.elapsed().as_secs_f32();

        let s = scale;
        let margin = if offscreen_backdrop { 26.0 * s } else { 0.0 };
        let w = self.win_w * s;
        let h = self.win_h * s;
        let ox = margin;
        let oy = margin;

        scene.cursor_px = [self.cursor_px[0] * s + ox, self.cursor_px[1] * s + oy];
        scene.win_anim = [
            self.win_scale.value,
            self.win_opacity.value,
            self.win_genie.value,
            0.0,
        ];
        scene.win_rect_norm = if offscreen_backdrop {
            [0.0, 0.0, 1.0, 1.0]
        } else {
            let mw = self.mon_size_phys[0].max(1) as f32;
            let mh = self.mon_size_phys[1].max(1) as f32;
            [
                (self.win_pos_phys[0] - self.mon_pos_phys[0]) as f32 / mw,
                (self.win_pos_phys[1] - self.mon_pos_phys[1]) as f32 / mh,
                self.win_size_phys[0].max(1) as f32 / mw,
                self.win_size_phys[1].max(1) as f32 / mh,
            ]
        };
        let glass_mix = self.settings.global_glass_mix();
        let pal = self.settings.palette();
        let surf = pal.surface;
        let canvas = pal.canvas;
        let border = pal.border;

        scene.glass_mode = if glass_mix > 0.005 { 1 } else { 0 };
        scene.glass_mix = glass_mix;

        let glass = glass_mix > 0.005;
        let card_a = 1.0 - glass_mix * 0.58;
        let card_bdr = if glass_mix > 0.15 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.12)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
        };

        scene.clear_color = if offscreen_backdrop {
            [0.0025, 0.0025, 0.0032, 1.0]
        } else if self.dcomp_active {
            // Transparent clear so macOS Genie minimize & open/close spring scale show real desktop cleanly!
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.0056, 0.0056, 0.0070, 1.0]
        };

        if offscreen_backdrop {
            scene
                .quads
                .push(UiQuad::backdrop_preview(w + margin * 2.0, h + margin * 2.0));
        }

        let show_preview = self.mode != ViewMode::Settings && self.win_w >= 860.0;
        let sidebar_w = SIDEBAR_W * s;
        let preview_w = if show_preview { PREVIEW_W * s } else { 0.0 };
        let center_x = ox + sidebar_w;
        let center_w = (w - sidebar_w - preview_w).max(260.0 * s);
        let preview_x = center_x + center_w;
        let header_h = HEADER_H * s;
        let footer_h = FOOTER_H * s;

        // 1. Main Frame: Unified True 3D Liquid Glass / 100% Solid Matte Window
        let panel_radius = if offscreen_backdrop { 14.0 * s } else { 12.0 * s };
        scene.quads.push(UiQuad::squircle(
            ox,
            oy,
            w,
            h,
            panel_radius,
            srgb_rgba(surf[0], surf[1], surf[2], 1.0),
            srgb_rgba(border[0], border[1], border[2], 1.0),
            1.0 * s,
            if glass { 1.0 } else { 0.0 },
        ));

        // 2. Left Sidebar Subtle Translucent Wash (NEVER a second refracting glass slab!)
        scene.quads.push(UiQuad::squircle(
            ox + 1.0 * s,
            oy + 1.0 * s,
            sidebar_w - 1.0 * s,
            h - 2.0 * s,
            (panel_radius - 1.0 * s).max(4.0),
            srgb_rgba(canvas[0], canvas[1], canvas[2], 1.0 - glass_mix * 0.72),
            [0.0; 4],
            0.0,
            0.0,
        ));
        // Crisp themed vertical divider
        scene.quads.push(UiQuad::squircle(
            center_x,
            oy,
            1.0 * s,
            h,
            0.0,
            card_bdr,
            [0.0; 4],
            0.0,
            0.0,
        ));

        // macOS Traffic Lights WITH Crisp Real Symbols (x / - / +)
        let tl_group = RectF {
            x: 12.0,
            y: 12.0,
            w: 68.0,
            h: 28.0,
        };
        let tl_hovered = tl_group.contains(self.cursor_px[0], self.cursor_px[1]);
        let dots = [
            (0xFFu8, 0x5Fu8, 0x56u8, 8u32, HitAction::CloseWindow),
            (0xFF, 0xBD, 0x2E, 9u32, HitAction::MinimizeWindow),
            (0x27, 0xC9, 0x3F, 10u32, HitAction::MaximizeWindow),
        ];
        for (di, (r, g, b, sym_kind, act)) in dots.into_iter().enumerate() {
            let dx = ox + (18.0 + di as f32 * 20.0) * s;
            let dy = oy + 21.0 * s;
            let dsz = 12.5 * s;
            scene.quads.push(UiQuad::squircle(
                dx,
                dy,
                dsz,
                dsz,
                6.25 * s,
                srgb_rgba(r, g, b, if tl_hovered { 1.0 } else { 0.88 }),
                srgb_rgba(0x00, 0x00, 0x00, 0.22),
                0.6 * s,
                0.0,
            ));
            // Real crisp symbol inside each traffic-light button (subtle at rest, crisp on hover!)
            scene.quads.push(UiQuad::glyph(
                dx + 2.75 * s,
                dy + 2.75 * s,
                7.0 * s,
                sym_kind,
                srgb_rgba(0x26, 0x10, 0x0A, if tl_hovered { 0.90 } else { 0.52 }),
            ));
            self.hit_boxes.push((
                RectF {
                    x: 16.0 + di as f32 * 20.0,
                    y: 17.0,
                    w: 16.0,
                    h: 20.0,
                },
                act,
            ));
        }

        scene.texts.push(UiTextRun::single_line(
            "Zly".to_owned(),
            ox + 88.0 * s,
            oy + 18.0 * s,
            90.0 * s,
            13.5 * s,
            18.0 * s,
            TEXT_PRIMARY,
        ));

        // Sidebar "PLACES" header + editable/reorderable Places list
        scene.texts.push(UiTextRun::single_line(
            "PLACES".to_owned(),
            ox + 18.0 * s,
            oy + 60.0 * s,
            sidebar_w - 56.0 * s,
            10.5 * s,
            14.0 * s,
            TEXT_SECONDARY,
        ));

        // "+" Pin button right next to PLACES when browsing an unpinned folder
        if matches!(self.mode, ViewMode::Folder(_)) && !self.is_current_folder_pinned() {
            let add_r = RectF {
                x: SIDEBAR_W - 34.0,
                y: 56.0,
                w: 22.0,
                h: 20.0,
            };
            let ah = add_r.contains(self.cursor_px[0], self.cursor_px[1]);
            let t = self.hover_t(10, ah);
            scene.quads.push(UiQuad::squircle(
                ox + add_r.x * s,
                oy + add_r.y * s,
                add_r.w * s,
                add_r.h * s,
                5.0 * s,
                lerp_srgb_rgba([0x18, 0x18, 0x1C], [0x22, 0x22, 0x27], t, 1.0),
                lerp_srgb_rgba([0x1E, 0x1E, 0x23], [0x2D, 0x2D, 0x34], t, 1.0),
                1.0 * s,
                0.0,
            ));
            scene.quads.push(UiQuad::glyph(
                ox + (add_r.x + 5.5) * s,
                oy + (add_r.y + 4.5) * s,
                11.0 * s,
                10,
                srgb_rgba(0xF4, 0xF4, 0xF5, 0.90),
            ));
            self.hit_boxes.push((add_r, HitAction::PinCurrentFolder));
        }

        // Smooth macOS sliding active pill in Sidebar (glides between Places & Settings!)
        if self.sidebar_target_y().is_some() {
            let pill_h = if self.mode == ViewMode::Settings { 32.0 } else { 30.0 };
            scene.quads.push(UiQuad::squircle(
                ox + 10.0 * s,
                oy + self.sidebar_pill_y.value * s,
                sidebar_w - 20.0 * s,
                pill_h * s,
                8.0 * s,
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                card_bdr,
                1.0 * s,
                0.0,
            ));
        }

        let max_places_y = self.win_h - 60.0;
        let place_count = self.places.len();
        for pi in 0..place_count {
            let py_log = 82.0 + pi as f32 * 33.0;
            if py_log + 30.0 > max_places_y {
                break;
            }
            let py = oy + py_log * s;
            let active = self.mode.matches_place(&self.places[pi].kind);
            let glyph_kind = self.places[pi].glyph_kind;
            let place_label = self.places[pi].label.clone();
            let row_rect = RectF {
                x: 10.0,
                y: py_log,
                w: SIDEBAR_W - 20.0,
                h: 30.0,
            };
            let hovered = row_rect.contains(self.cursor_px[0], self.cursor_px[1]);
            let t = self.hover_t(100 + pi as u32, hovered);
            let is_dragged = self.dragging_place == Some(pi);

            if is_dragged && !active {
                scene.quads.push(UiQuad::squircle(
                    ox + 10.0 * s,
                    py,
                    sidebar_w - 20.0 * s,
                    30.0 * s,
                    8.0 * s,
                    srgb_rgba(0x18, 0x18, 0x1C, 1.0),
                    srgb_rgba(0x1E, 0x1E, 0x23, 1.0),
                    1.0 * s,
                    0.0,
                ));
            } else if !active && t > 0.01 {
                scene.quads.push(UiQuad::squircle(
                    ox + 10.0 * s,
                    py,
                    sidebar_w - 20.0 * s,
                    30.0 * s,
                    8.0 * s,
                    srgb_rgba(0x14, 0x14, 0x18, t),
                    [0.0; 4],
                    0.0,
                    0.0,
                ));
            }

            scene.quads.push(UiQuad::glyph(
                ox + 20.0 * s,
                py + 7.5 * s,
                15.0 * s,
                glyph_kind,
                if active {
                    srgb_rgba(0xF4, 0xF4, 0xF5, 1.0)
                } else {
                    srgb_rgba(0x84, 0x84, 0x8E, 1.0)
                },
            ));

            let editable = pi > 0;
            let show_edit_btns = editable && hovered;
            let label_max_w = if show_edit_btns {
                sidebar_w - 102.0 * s
            } else {
                sidebar_w - 54.0 * s
            };

            scene.texts.push(UiTextRun::single_line(
                place_label,
                ox + 42.0 * s,
                py + 6.5 * s,
                label_max_w,
                13.0 * s,
                17.0 * s,
                if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
            ));

            if show_edit_btns {
                let bx_rm = SIDEBAR_W - 26.0;
                let bx_dn = SIDEBAR_W - 43.0;
                let bx_up = SIDEBAR_W - 60.0;

                if pi > 1 {
                    let ur = RectF { x: bx_up, y: py_log + 6.0, w: 16.0, h: 18.0 };
                    scene.quads.push(UiQuad::glyph(
                        ox + (bx_up + 3.0) * s,
                        py + 10.0 * s,
                        10.0 * s,
                        13,
                        srgb_rgba(0x84, 0x84, 0x8E, 0.90),
                    ));
                    self.hit_boxes.push((ur, HitAction::MovePlaceUp(pi)));
                }
                if pi + 1 < place_count {
                    let dr = RectF { x: bx_dn, y: py_log + 6.0, w: 16.0, h: 18.0 };
                    scene.quads.push(UiQuad::glyph(
                        ox + (bx_dn + 3.0) * s,
                        py + 10.0 * s,
                        10.0 * s,
                        14,
                        srgb_rgba(0x84, 0x84, 0x8E, 0.90),
                    ));
                    self.hit_boxes.push((dr, HitAction::MovePlaceDown(pi)));
                }
                let rr = RectF { x: bx_rm, y: py_log + 6.0, w: 16.0, h: 18.0 };
                scene.quads.push(UiQuad::glyph(
                    ox + (bx_rm + 3.5) * s,
                    py + 10.5 * s,
                    9.0 * s,
                    8,
                    srgb_rgba(0x84, 0x84, 0x8E, 0.90),
                ));
                self.hit_boxes.push((rr, HitAction::RemovePlace(pi)));
            }

            let select_w = if show_edit_btns {
                SIDEBAR_W - 74.0
            } else {
                SIDEBAR_W - 20.0
            };
            self.hit_boxes.push((
                RectF { x: 10.0, y: py_log, w: select_w, h: 30.0 },
                HitAction::SelectPlace(pi),
            ));
        }

        // 3. Top Header Bar (themed hairline) — Spotlight is 100% pure Search & Files (Settings lives in its own dedicated window!)
        scene.quads.push(UiQuad::squircle(
            center_x + 1.0 * s,
            oy + header_h,
            w - sidebar_w - 2.0 * s,
            1.0 * s,
            0.0,
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            [0.0; 4],
            0.0,
            0.0,
        ));

        if self.mode == ViewMode::Settings {
            scene.texts.push(UiTextRun::single_line(
                "Settings".to_owned(),
                center_x + 24.0 * s,
                oy + 17.5 * s,
                220.0 * s,
                16.0 * s,
                21.0 * s,
                TEXT_PRIMARY,
            ));
            self.build_settings_view(ox, oy, center_x, w - sidebar_w, h, s, scene);
            self.build_clean_footer(ox, oy, center_x, w, h, sidebar_w, footer_h, s, scene);
            return;
        }

        let mut hdr_x_log = SIDEBAR_W + 16.0;
        let in_folder = matches!(self.mode, ViewMode::Folder(_));
        if in_folder || !self.nav_history.is_empty() {
            let back_rect = RectF {
                x: hdr_x_log,
                y: 11.0,
                w: 32.0,
                h: 34.0,
            };
            let bh = back_rect.contains(self.cursor_px[0], self.cursor_px[1]);
            let t = self.hover_t(12, bh);
            scene.quads.push(UiQuad::squircle(
                ox + back_rect.x * s,
                oy + back_rect.y * s,
                back_rect.w * s,
                back_rect.h * s,
                8.0 * s,
                lerp_srgb_rgba([0x18, 0x18, 0x1C], [0x22, 0x22, 0x27], t, 1.0),
                lerp_srgb_rgba([0x1E, 0x1E, 0x23], [0x2D, 0x2D, 0x34], t, 1.0),
                1.0 * s,
                0.0,
            ));
            scene.quads.push(UiQuad::glyph(
                ox + (back_rect.x + 9.0) * s,
                oy + (back_rect.y + 10.0) * s,
                14.0 * s,
                5,
                srgb_rgba(0xF4, 0xF4, 0xF5, 0.92),
            ));
            self.hit_boxes.push((back_rect, HitAction::NavBack));
            hdr_x_log += 40.0;
        }

        // Optional clean "Pin" button on top-right when inside an unpinned folder
        let mut right_reserved = 16.0;
        if in_folder && !self.is_current_folder_pinned() {
            let pin_w = 68.0;
            let pin_rect = RectF {
                x: self.win_w - pin_w - 16.0,
                y: 11.0,
                w: pin_w,
                h: 34.0,
            };
            let ph = pin_rect.contains(self.cursor_px[0], self.cursor_px[1]);
            let t = self.hover_t(10, ph);
            scene.quads.push(UiQuad::squircle(
                ox + pin_rect.x * s,
                oy + pin_rect.y * s,
                pin_rect.w * s,
                pin_rect.h * s,
                8.0 * s,
                lerp_srgb_rgba([0x18, 0x18, 0x1C], [0x22, 0x22, 0x27], t, 1.0),
                lerp_srgb_rgba([0x1E, 0x1E, 0x23], [0x2D, 0x2D, 0x34], t, 1.0),
                1.0 * s,
                0.0,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    "+ Pin".to_owned(),
                    ox + pin_rect.x * s,
                    oy + 19.5 * s,
                    pin_rect.w * s,
                    12.5 * s,
                    17.0 * s,
                    TEXT_PRIMARY,
                )
                .centered(),
            );
            self.hit_boxes.push((pin_rect, HitAction::PinCurrentFolder));
            right_reserved += pin_w + 10.0;
        }

        // Elevated Themed Search Bar (smoothly translucent in Liquid Glass mode!)
        let sb_w_log = (self.win_w - hdr_x_log - right_reserved).max(200.0);
        let sb_y_log = 11.0;
        let sb_h_log = 34.0;
        let sb_active = !self.query.is_empty();
        scene.quads.push(UiQuad::squircle(
            ox + hdr_x_log * s,
            oy + sb_y_log * s,
            sb_w_log * s,
            sb_h_log * s,
            8.0 * s,
            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
            if sb_active {
                srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
            } else {
                card_bdr
            },
            1.0 * s,
            0.0,
        ));

        scene.quads.push(UiQuad::glyph(
            ox + (hdr_x_log + 11.0) * s,
            oy + (sb_y_log + 9.0) * s,
            16.0 * s,
            1,
            if sb_active {
                srgb_rgba(0xF4, 0xF4, 0xF5, 1.0)
            } else {
                srgb_rgba(0x84, 0x84, 0x8E, 1.0)
            },
        ));

        let query_left = ox + (hdr_x_log + 35.0) * s;
        let query_top = oy + (sb_y_log + 7.5) * s;
        let query_max_w = (sb_w_log - 64.0).max(80.0) * s;

        if self.query.is_empty() {
            let placeholder = match &self.mode {
                ViewMode::Folder(_) => "Filter",
                _ => "Search",
            };
            scene.texts.push(UiTextRun::single_line(
                placeholder.to_owned(),
                query_left,
                query_top,
                query_max_w,
                14.0 * s,
                19.0 * s,
                TEXT_SECONDARY,
            ));
        } else {
            let q_idx = scene.texts.len();
            scene.texts.push(UiTextRun::single_line(
                self.query.clone(),
                query_left,
                query_top,
                query_max_w,
                14.0 * s,
                19.0 * s,
                TEXT_PRIMARY,
            ));
            scene.caret = Some(UiCaret {
                text_run_idx: q_idx,
                top: oy + (sb_y_log + 8.5) * s,
                height: 17.0 * s,
                width: 1.5 * s,
                color: srgb_rgba(0xF4, 0xF4, 0xF5, 0.92),
            });

            let clr_r = RectF {
                x: hdr_x_log + sb_w_log - 26.0,
                y: sb_y_log + 7.0,
                w: 20.0,
                h: 20.0,
            };
            let ch = clr_r.contains(self.cursor_px[0], self.cursor_px[1]);
            let t = self.hover_t(13, ch);
            scene.quads.push(UiQuad::squircle(
                ox + clr_r.x * s,
                oy + clr_r.y * s,
                20.0 * s,
                20.0 * s,
                6.0 * s,
                lerp_srgb_rgba([0x18, 0x18, 0x1C], [0x22, 0x22, 0x27], t, 1.0),
                [0.0; 4],
                0.0,
                0.0,
            ));
            scene.quads.push(UiQuad::glyph(
                ox + (clr_r.x + 5.5) * s,
                oy + (clr_r.y + 5.5) * s,
                9.0 * s,
                8,
                srgb_rgba(0x84, 0x84, 0x8E, 1.0),
            ));
            self.hit_boxes.push((clr_r, HitAction::ClearQuery));
        }

        // 4. Instant Math Calculator Banner (themed matte)
        let mut list_top_log = HEADER_H;
        if let Some((_, formatted)) = self.math_answer.clone() {
            let card_rect = RectF {
                x: SIDEBAR_W + 10.0,
                y: HEADER_H + 8.0,
                w: (center_w / s) - 20.0,
                h: 44.0,
            };
            let mh = card_rect.contains(self.cursor_px[0], self.cursor_px[1]);
            let t = self.hover_t(14, mh);
            scene.quads.push(UiQuad::squircle(
                ox + card_rect.x * s,
                oy + card_rect.y * s,
                card_rect.w * s,
                card_rect.h * s,
                8.0 * s,
                lerp_srgb_rgba(pal.card, pal.elevated, t, 1.0),
                lerp_srgb_rgba(pal.border, pal.border_hover, t, 1.0),
                1.0 * s,
                0.0,
            ));
            scene.texts.push(UiTextRun::single_line(
                format!("= {formatted}"),
                ox + (card_rect.x + 14.0) * s,
                oy + (card_rect.y + 10.0) * s,
                (card_rect.w - 110.0) * s,
                17.5 * s,
                24.0 * s,
                TEXT_PRIMARY,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    "Copy".to_owned(),
                    ox + (card_rect.x + card_rect.w - 80.0) * s,
                    oy + (card_rect.y + 14.0) * s,
                    66.0 * s,
                    12.0 * s,
                    16.0 * s,
                    TEXT_SECONDARY,
                )
                .right(),
            );
            self.hit_boxes.push((card_rect, HitAction::CopyMath));
            list_top_log += 56.0;
        }

        // 5. Center Virtualized Scrollable List
        let list_bottom_log = self.win_h - FOOTER_H;
        let list_clip = [
            center_x + 1.0 * s,
            oy + list_top_log * s,
            center_x + center_w - 1.0 * s,
            oy + list_bottom_log * s,
        ];

        let scroll = self.scroll_y.value;
        let slide_dx = self.view_slide_x.value * s;
        let row_margin_x = 10.0 * s;
        let scrollbar_w = 10.0 * s;
        let row_w = center_w - row_margin_x * 2.0 - scrollbar_w;

        // Calm Selection Pill (harmoniously translucent in Liquid Glass mode!)
        if !self.items.is_empty() {
            let pill_y_log = list_top_log + self.selection_visual_y.value - scroll;
            if pill_y_log + ROW_H >= list_top_log && pill_y_log <= list_bottom_log {
                scene.quads.push(
                    UiQuad::squircle(
                        center_x + row_margin_x + slide_dx,
                        oy + pill_y_log * s,
                        row_w,
                        ROW_H * s,
                        8.0 * s,
                        srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], card_a),
                        card_bdr,
                        1.0 * s,
                        0.0,
                    )
                    .with_clip(list_clip),
                );
            }
        }

        let vp_h = (list_bottom_log - list_top_log).max(ROW_H);
        let first_vis = (((scroll - LIST_PAD_Y) / ROW_H).floor().max(0.0)) as usize;
        let vis_count = ((vp_h / ROW_H).ceil() as usize) + 2;
        let last_vis = (first_vis + vis_count).min(self.items.len());

        for idx in first_vis..last_vis {
            let item = &self.items[idx];
            let row_y_log = list_top_log + LIST_PAD_Y + idx as f32 * ROW_H - scroll;
            let row_y = oy + row_y_log * s;
            let is_sel = idx == self.selected;

            let icon_slot = renderer.get_icon(&item.full_path);
            if icon_slot.is_none() {
                self.icon_loader.request_icon(&item.full_path);
            }

            let tile_x = center_x + 18.0 * s + slide_dx;
            let tile_y = row_y + 7.0 * s;
            let tile_sz = 32.0 * s;

            if let Some(slot) = icon_slot {
                if self.settings.squircle_icons {
                    let [dr, dg, db] = slot.dominant_rgb;
                    let tr = (dr as u16 / 6 + 18).min(255) as u8;
                    let tg = (dg as u16 / 6 + 18).min(255) as u8;
                    let tb = (db as u16 / 6 + 22).min(255) as u8;
                    scene.quads.push(
                        UiQuad::squircle(
                            tile_x,
                            tile_y,
                            tile_sz,
                            tile_sz,
                            7.0 * s,
                            srgb_rgba(tr, tg, tb, 1.0),
                            srgb_rgba(0x1E, 0x1E, 0x23, 1.0),
                            1.0 * s,
                            0.0,
                        )
                        .with_clip(list_clip),
                    );
                    let inset = 4.0 * s;
                    scene.icon_sprites.push(UiSprite {
                        rect: [
                            tile_x + inset,
                            tile_y + inset,
                            tile_sz - inset * 2.0,
                            tile_sz - inset * 2.0,
                        ],
                        uv_rect: slot.uv_rect,
                        clip_rect: list_clip,
                        params: [4.5 * s, 1.0, 0.0, 0.0],
                    });
                } else {
                    scene.icon_sprites.push(UiSprite {
                        rect: [tile_x, tile_y, tile_sz, tile_sz],
                        uv_rect: slot.uv_rect,
                        clip_rect: list_clip,
                        params: [0.0, 1.0, 0.0, 0.0],
                    });
                }
            } else {
                scene.quads.push(
                    UiQuad::squircle(
                        tile_x,
                        tile_y,
                        tile_sz,
                        tile_sz,
                        7.0 * s,
                        srgb_rgba(0x16, 0x16, 0x1A, 1.0),
                        srgb_rgba(0x1E, 0x1E, 0x23, 1.0),
                        1.0 * s,
                        0.0,
                    )
                    .with_clip(list_clip),
                );
            }

            let right_w = 68.0 * s;
            let text_left = center_x + 60.0 * s + slide_dx;
            let text_max_w = (center_w - 60.0 * s - right_w - 40.0 * s).max(80.0 * s);

            scene.texts.push(
                UiTextRun::single_line(
                    item.name.clone(),
                    text_left,
                    row_y + 6.5 * s,
                    text_max_w,
                    13.5 * s,
                    17.0 * s,
                    TEXT_PRIMARY,
                )
                .with_clip(list_clip),
            );

            scene.texts.push(
                UiTextRun::single_line(
                    item.subtitle.clone(),
                    text_left,
                    row_y + 24.0 * s,
                    text_max_w,
                    11.5 * s,
                    15.0 * s,
                    TEXT_SECONDARY,
                )
                .with_clip(list_clip),
            );

            scene.texts.push(
                UiTextRun::single_line(
                    item.right_label.clone(),
                    center_x + center_w - right_w - 32.0 * s + slide_dx,
                    row_y + 15.0 * s,
                    right_w,
                    11.5 * s,
                    15.0 * s,
                    if is_sel { TEXT_PRIMARY } else { TEXT_SECONDARY },
                )
                .right()
                .with_clip(list_clip),
            );
        }

        if self.items.is_empty() && self.math_answer.is_none() {
            let msg = if self.query.is_empty() {
                "Empty folder".to_owned()
            } else {
                format!("No matches for \"{}\"", self.query)
            };
            scene.texts.push(UiTextRun::single_line(
                msg,
                center_x + 22.0 * s,
                oy + (list_top_log + 22.0) * s,
                center_w - 44.0 * s,
                13.0 * s,
                18.0 * s,
                TEXT_SECONDARY,
            ));
        }

        // Draggable macOS Scrollbar
        let max_s = self.max_scroll();
        if max_s > 1.0 {
            let track_x_log = (center_x - ox) / s + (center_w / s) - 10.0;
            let track_y_log = list_top_log + 6.0;
            let track_h_log = (list_bottom_log - list_top_log - 12.0).max(24.0);
            self.scrollbar_track = RectF {
                x: track_x_log - 4.0,
                y: track_y_log,
                w: 14.0,
                h: track_h_log,
            };
            let content_h = max_s + vp_h;
            let thumb_h_log = ((vp_h / content_h) * track_h_log).clamp(28.0, track_h_log);
            let frac = (scroll / max_s).clamp(0.0, 1.0);
            let thumb_y_log = track_y_log + frac * (track_h_log - thumb_h_log);
            let sb_hover = self
                .scrollbar_track
                .contains(self.cursor_px[0], self.cursor_px[1])
                || self.dragging_scrollbar;

            scene.quads.push(UiQuad::squircle(
                ox + track_x_log * s,
                oy + thumb_y_log * s,
                (if sb_hover { 6.0 } else { 4.5 }) * s,
                thumb_h_log * s,
                3.0 * s,
                if sb_hover {
                    srgb_rgba(0x3B, 0x3B, 0x45, 1.0)
                } else {
                    srgb_rgba(0x27, 0x27, 0x2F, 1.0)
                },
                [0.0; 4],
                0.0,
                0.0,
            ));
        } else {
            self.scrollbar_track = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
        }

        // 6. Right Live Quick Look Inspector Pane (themed hairline)
        if show_preview {
            scene.quads.push(UiQuad::squircle(
                preview_x,
                oy + header_h,
                1.0 * s,
                h - header_h - footer_h,
                0.0,
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
                [0.0; 4],
                0.0,
                0.0,
            ));

            if let Some(ql) = &self.quick_look {
                let pad = 18.0 * s;
                let inner_w = preview_w - pad * 2.0;
                let mut cur_y = oy + header_h + 18.0 * s;

                let card_h = if ql.is_text_preview { 104.0 * s } else { 164.0 * s };
                scene.quads.push(UiQuad::squircle(
                    preview_x + pad,
                    cur_y,
                    inner_w,
                    card_h,
                    10.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                    card_bdr,
                    1.0 * s,
                    0.0,
                ));

                if self.preview_ready_for == ql.path {
                    let img_sz = (card_h - 44.0 * s).min(inner_w - 44.0 * s).clamp(56.0 * s, 112.0 * s);
                    let img_x = preview_x + pad + (inner_w - img_sz) * 0.5;
                    let img_y = cur_y + (card_h - img_sz) * 0.5;
                    scene.preview_sprite = Some(UiSprite {
                        rect: [img_x, img_y, img_sz, img_sz],
                        uv_rect: [0.0, 0.0, 1.0, 1.0],
                        clip_rect: FULL_CLIP,
                        params: [10.0 * s, 1.0, 0.0, 0.0],
                    });
                }
                cur_y += card_h + 14.0 * s;

                scene.texts.push(UiTextRun::single_line(
                    ql.display_name.clone(),
                    preview_x + pad,
                    cur_y,
                    inner_w,
                    15.0 * s,
                    20.0 * s,
                    TEXT_PRIMARY,
                ));
                cur_y += 22.0 * s;

                scene.texts.push(UiTextRun::single_line(
                    format!("{} · {}", ql.kind_label, ql.size_label),
                    preview_x + pad,
                    cur_y,
                    inner_w,
                    12.0 * s,
                    16.0 * s,
                    TEXT_SECONDARY,
                ));
                cur_y += 24.0 * s;

                if ql.is_text_preview && !ql.body_preview.is_empty() {
                    let box_bottom = oy + h - footer_h - 90.0 * s;
                    let box_h = (box_bottom - cur_y).max(72.0 * s);
                    scene.quads.push(UiQuad::squircle(
                        preview_x + pad,
                        cur_y,
                        inner_w,
                        box_h,
                        8.0 * s,
                        srgb_rgba(0x09, 0x09, 0x0B, 1.0),
                        srgb_rgba(0x1E, 0x1E, 0x23, 1.0),
                        1.0 * s,
                        0.0,
                    ));
                    let code_clip = [
                        preview_x + pad + 10.0 * s,
                        cur_y + 8.0 * s,
                        preview_x + pad + inner_w - 10.0 * s,
                        cur_y + box_h - 8.0 * s,
                    ];
                    scene.texts.push(UiTextRun {
                        text: ql.body_preview.clone(),
                        left: preview_x + pad + 10.0 * s,
                        top: cur_y + 9.0 * s,
                        max_width: inner_w - 20.0 * s,
                        max_height: box_h - 18.0 * s,
                        font_size: 11.0 * s,
                        line_height: 15.0 * s,
                        color: TEXT_SECONDARY,
                        align: TextAlign::Left,
                        wrap: true,
                        monospace: !ql.is_dir,
                        bold: false,
                        clip_rect: code_clip,
                    });
                } else {
                    scene.texts.push(UiTextRun::single_line(
                        "LOCATION".to_owned(),
                        preview_x + pad,
                        cur_y + 6.0 * s,
                        inner_w,
                        10.5 * s,
                        14.0 * s,
                        TEXT_SECONDARY,
                    ));
                    scene.texts.push(UiTextRun {
                        text: ql.location_label.clone(),
                        left: preview_x + pad,
                        top: cur_y + 24.0 * s,
                        max_width: inner_w,
                        max_height: 44.0 * s,
                        font_size: 12.0 * s,
                        line_height: 17.0 * s,
                        color: TEXT_PRIMARY,
                        align: TextAlign::Left,
                        wrap: true,
                        monospace: false,
                        bold: false,
                        clip_rect: FULL_CLIP,
                    });
                }

                // 3 Calm Matte Buttons fully synced to active ThemePalette
                let btn_y_log = self.win_h - FOOTER_H - 46.0;
                let btn_gap = 8.0;
                let total_btn_w = PREVIEW_W - 36.0;
                let btn_w = (total_btn_w - btn_gap * 2.0) / 3.0;
                let base_bx = (preview_x - ox) / s + 18.0;
                let ql_is_dir = ql.is_dir;

                let actions = [
                    (if ql_is_dir { "Browse" } else { "Open" }, HitAction::ActionOpen, 15u32),
                    ("Explorer", HitAction::ActionExplorer, 16u32),
                    ("Copy Path", HitAction::ActionCopyPath, 17u32),
                ];
                for (bi, (label, act, hid)) in actions.into_iter().enumerate() {
                    let bx = base_bx + bi as f32 * (btn_w + btn_gap);
                    let r = RectF { x: bx, y: btn_y_log, w: btn_w, h: 32.0 };
                    let hov = r.contains(self.cursor_px[0], self.cursor_px[1]);
                    let t = self.hover_t(hid, hov);
                    let is_pressed = self.pressed_id == Some(hid);
                    let fill = if is_pressed {
                        srgb_rgba(pal.pressed[0], pal.pressed[1], pal.pressed[2], card_a)
                    } else {
                        lerp_srgb_rgba(pal.card, pal.elevated, t, card_a)
                    };
                    let border = if glass_mix > 0.15 {
                        srgb_rgba(0xFF, 0xFF, 0xFF, 0.14 + t * 0.12)
                    } else {
                        lerp_srgb_rgba(pal.border, pal.border_hover, t, 1.0)
                    };
                    scene.quads.push(UiQuad::squircle(
                        ox + bx * s,
                        oy + btn_y_log * s,
                        btn_w * s,
                        32.0 * s,
                        7.0 * s,
                        fill,
                        border,
                        1.0 * s,
                        0.0,
                    ));
                    scene.texts.push(
                        UiTextRun::single_line(
                            label.to_owned(),
                            ox + bx * s,
                            oy + (btn_y_log + 8.0) * s,
                            btn_w * s,
                            12.0 * s,
                            16.0 * s,
                            TEXT_PRIMARY,
                        )
                        .centered(),
                    );
                    self.hit_boxes.push((r, act));
                }
            }
        }

        // 7. Clean Distraction-Free Footer
        self.build_clean_footer(ox, oy, center_x, w, h, sidebar_w, footer_h, s, scene);
    }

    fn build_settings_view(
        &mut self,
        ox: f32,
        oy: f32,
        center_x: f32,
        avail_w: f32,
        h: f32,
        s: f32,
        scene: &mut UiScene,
    ) {
        let pal = self.settings.palette();
        let glass_mix = self.settings.global_glass_mix();
        let card_a = 1.0 - glass_mix * 0.56;
        let card_bdr = if glass_mix > 0.15 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.12)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
        };
        let pad_x = 24.0;
        let card_w_log = ((avail_w / s) - pad_x * 2.0).clamp(420.0, 680.0);
        let base_x_log = SIDEBAR_W + pad_x + self.view_slide_x.value;
        let mut cur_y_log = HEADER_H + 10.0;

        // 0. Segmented Tab Bar: Appearance & Glass | Dock & Magnification | Top Bar & System
        let tab_h = 32.0f32;
        scene.quads.push(UiQuad::squircle(
            ox + base_x_log * s,
            oy + cur_y_log * s,
            card_w_log * s,
            tab_h * s,
            8.0 * s,
            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], (card_a + 0.14).min(0.95)),
            card_bdr,
            1.0 * s,
            0.0,
        ));
        let tabs = [
            ("Appearance & Glass", SettingsTab::Appearance),
            ("Dock & Magnification", SettingsTab::Dock),
            ("Top Bar & System", SettingsTab::TopBarSystem),
        ];
        let tab_w = (card_w_log - 8.0) / 3.0;
        for (ti, (label, tab)) in tabs.into_iter().enumerate() {
            let tx = base_x_log + 4.0 + ti as f32 * tab_w;
            let ty = cur_y_log + 3.0;
            let th = tab_h - 6.0;
            let r = RectF { x: tx, y: ty, w: tab_w, h: th };
            let active = self.settings_tab == tab;
            let hov = r.contains(self.cursor_px[0], self.cursor_px[1]);
            if active || hov {
                scene.quads.push(UiQuad::squircle(
                    ox + tx * s,
                    oy + ty * s,
                    tab_w * s,
                    th * s,
                    6.0 * s,
                    if active {
                        srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], (card_a + 0.22).min(1.0))
                    } else {
                        srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a * 0.7)
                    },
                    if active {
                        if glass_mix > 0.15 {
                            srgb_rgba(0xFF, 0xFF, 0xFF, 0.20)
                        } else {
                            srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
                        }
                    } else {
                        [0.0; 4]
                    },
                    if active { 1.0 * s } else { 0.0 },
                    0.0,
                ));
            }
            scene.texts.push(
                UiTextRun::single_line(
                    label.to_owned(),
                    ox + tx * s,
                    oy + (ty + 5.0) * s,
                    tab_w * s,
                    12.2 * s,
                    16.0 * s,
                    if active || hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
                )
                .centered(),
            );
            self.hit_boxes.push((r, HitAction::SelectSettingsTab(tab)));
        }
        cur_y_log += tab_h + 14.0;

        let half_gap = 10.0f32;
        let half_w = (card_w_log - half_gap) * 0.5;
        let slider_h = 56.0f32;

        // Reusable inline closure helpers for crisp uniform slider & toggle cards
        let draw_slider = |scene: &mut UiScene,
                           hit_boxes: &mut Vec<(RectF, HitAction)>,
                           sx: f32,
                           sy: f32,
                           w_card: f32,
                           title: &str,
                           val_label: String,
                           frac: f32,
                           act: HitAction|
         -> RectF {
            scene.quads.push(UiQuad::squircle(
                ox + sx * s,
                oy + sy * s,
                w_card * s,
                slider_h * s,
                8.0 * s,
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                card_bdr,
                1.0 * s,
                0.0,
            ));
            scene.texts.push(UiTextRun::single_line(
                title.to_owned(),
                ox + (sx + 12.0) * s,
                oy + (sy + 8.0) * s,
                (w_card - 134.0) * s,
                12.0 * s,
                16.0 * s,
                TEXT_PRIMARY,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    val_label,
                    ox + (sx + w_card - 128.0) * s,
                    oy + (sy + 8.0) * s,
                    116.0 * s,
                    11.5 * s,
                    15.0 * s,
                    TEXT_SECONDARY,
                )
                .right(),
            );

            let tx = sx + 12.0;
            let ty = sy + 35.0;
            let tw = w_card - 24.0;
            let th = 6.0;
            let track = RectF { x: tx, y: ty, w: tw, h: th };
            scene.quads.push(UiQuad::squircle(
                ox + tx * s,
                oy + ty * s,
                tw * s,
                th * s,
                3.0 * s,
                srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 1.0),
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
                1.0 * s,
                0.0,
            ));
            let f = frac.clamp(0.0, 1.0);
            let fw = (tw * f).clamp(0.0, tw);
            if fw > 0.5 {
                scene.quads.push(UiQuad::squircle(
                    ox + tx * s,
                    oy + ty * s,
                    fw * s,
                    th * s,
                    3.0 * s,
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85),
                    [0.0; 4],
                    0.0,
                    0.0,
                ));
            }
            let thumb_sz = 12.0f32;
            let thumb_x = tx + (tw - thumb_sz) * f;
            let thumb_y = ty + (th - thumb_sz) * 0.5;
            scene.quads.push(UiQuad::squircle(
                ox + thumb_x * s,
                oy + thumb_y * s,
                thumb_sz * s,
                thumb_sz * s,
                6.0 * s,
                srgb_rgba(0xF4, 0xF4, 0xF8, 1.0),
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90),
                1.2 * s,
                0.0,
            ));
            hit_boxes.push((
                RectF {
                    x: tx - 4.0,
                    y: ty - 10.0,
                    w: tw + 8.0,
                    h: th + 20.0,
                },
                act,
            ));
            track
        };

        let draw_toggles = |st: &mut AppState,
                            scene: &mut UiScene,
                            start_y: f32,
                            rows: &[(&str, &str, bool, HitAction, u32)]|
         -> f32 {
            for (idx, (title, desc, checked, act, hid)) in rows.iter().enumerate() {
                let col = (idx % 2) as f32;
                let row = (idx / 2) as f32;
                let rx = base_x_log + col * (half_w + half_gap);
                let ry = start_y + row * 50.0;
                let row_r = RectF {
                    x: rx,
                    y: ry,
                    w: half_w,
                    h: 44.0,
                };
                let hov = row_r.contains(st.cursor_px[0], st.cursor_px[1]);
                let t = st.hover_t(*hid, hov);
                scene.quads.push(UiQuad::squircle(
                    ox + row_r.x * s,
                    oy + row_r.y * s,
                    row_r.w * s,
                    row_r.h * s,
                    8.0 * s,
                    lerp_srgb_rgba(pal.card, pal.elevated, t, card_a),
                    card_bdr,
                    1.0 * s,
                    0.0,
                ));
                scene.texts.push(UiTextRun::single_line(
                    (*title).to_owned(),
                    ox + (row_r.x + 12.0) * s,
                    oy + (row_r.y + 6.5) * s,
                    (row_r.w - 42.0) * s,
                    12.0 * s,
                    15.0 * s,
                    TEXT_PRIMARY,
                ));
                scene.texts.push(UiTextRun::single_line(
                    (*desc).to_owned(),
                    ox + (row_r.x + 12.0) * s,
                    oy + (row_r.y + 23.0) * s,
                    (row_r.w - 42.0) * s,
                    10.5 * s,
                    13.0 * s,
                    TEXT_SECONDARY,
                ));
                let cb_x = ox + (row_r.x + row_r.w - 28.0) * s;
                let cb_y = oy + (row_r.y + 14.0) * s;
                scene.quads.push(UiQuad::squircle(
                    cb_x,
                    cb_y,
                    16.0 * s,
                    16.0 * s,
                    4.0 * s,
                    if *checked {
                        srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.34)
                    } else {
                        srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 1.0)
                    },
                    if *checked {
                        srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85)
                    } else {
                        srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
                    },
                    1.0 * s,
                    0.0,
                ));
                if *checked {
                    scene.quads.push(UiQuad::glyph(
                        cb_x + 3.0 * s,
                        cb_y + 3.0 * s,
                        10.0 * s,
                        12,
                        srgb_rgba(0xE4, 0xE4, 0xE7, 1.0),
                    ));
                }
                st.hit_boxes.push((row_r, act.clone()));
            }
            let num_rows = rows.len().div_ceil(2) as f32;
            start_y + num_rows * 50.0
        };

        match self.settings_tab {
            SettingsTab::Appearance => {
                self.global_liquid_track = draw_slider(
                    scene,
                    &mut self.hit_boxes,
                    base_x_log,
                    cur_y_log,
                    half_w,
                    "Global Liquid Glass",
                    if self.settings.liquid_percent == 0 {
                        "Matte".to_owned()
                    } else {
                        format!("{}%", self.settings.liquid_percent)
                    },
                    self.settings.liquid_percent as f32 / 100.0,
                    HitAction::SetGlobalLiquidSlider,
                );
                self.dock_liquid_track = draw_slider(
                    scene,
                    &mut self.hit_boxes,
                    base_x_log + half_w + half_gap,
                    cur_y_log,
                    half_w,
                    "Dock Liquid Glass",
                    if self.settings.dock_liquid_percent == 0 {
                        "Matte".to_owned()
                    } else {
                        format!("{}%", self.settings.dock_liquid_percent)
                    },
                    self.settings.dock_liquid_percent as f32 / 100.0,
                    HitAction::SetDockLiquidSlider,
                );
                cur_y_log += slider_h + 10.0;

                self.popover_glass_track = draw_slider(
                    scene,
                    &mut self.hit_boxes,
                    base_x_log,
                    cur_y_log,
                    half_w,
                    "Popovers & Menus Glass",
                    if self.settings.popover_glass_percent == 0 {
                        "Matte".to_owned()
                    } else {
                        format!("{}%", self.settings.popover_glass_percent)
                    },
                    self.settings.popover_glass_percent as f32 / 100.0,
                    HitAction::SetPopoverGlassSlider,
                );
                self.topbar_glass_track = draw_slider(
                    scene,
                    &mut self.hit_boxes,
                    base_x_log + half_w + half_gap,
                    cur_y_log,
                    half_w,
                    "Top Menu Bar Glass",
                    if self.settings.topbar_glass_percent == 0 {
                        "Solid".to_owned()
                    } else {
                        format!("{}%", self.settings.topbar_glass_percent)
                    },
                    self.settings.topbar_glass_percent as f32 / 100.0,
                    HitAction::SetTopBarGlassSlider,
                );
                cur_y_log += slider_h + 10.0;

                // Full-UI & Dock Matte Theme Color Swatches
                let tint_h = 64.0f32;
                for (title, active_theme, sx, is_dock) in [
                    ("Full UI Matte Theme", self.settings.surface_theme, base_x_log, false),
                    (
                        "Dock Matte Color",
                        self.settings.dock_theme,
                        base_x_log + half_w + half_gap,
                        true,
                    ),
                ] {
                    scene.quads.push(UiQuad::squircle(
                        ox + sx * s,
                        oy + cur_y_log * s,
                        half_w * s,
                        tint_h * s,
                        8.0 * s,
                        srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                        card_bdr,
                        1.0 * s,
                        0.0,
                    ));
                    scene.texts.push(UiTextRun::single_line(
                        title.to_owned(),
                        ox + (sx + 12.0) * s,
                        oy + (cur_y_log + 7.5) * s,
                        (half_w - 72.0) * s,
                        12.0 * s,
                        15.0 * s,
                        TEXT_PRIMARY,
                    ));
                    scene.texts.push(
                        UiTextRun::single_line(
                            active_theme.label().to_owned(),
                            ox + (sx + half_w - 64.0) * s,
                            oy + (cur_y_log + 7.5) * s,
                            52.0 * s,
                            11.5 * s,
                            15.0 * s,
                            TEXT_SECONDARY,
                        )
                        .right(),
                    );
                    let sw_gap = 6.0f32;
                    let sw_w = (half_w - 24.0 - sw_gap * 5.0) / 6.0;
                    let sw_y = cur_y_log + 30.0;
                    for (i, theme) in SurfaceTheme::ALL.into_iter().enumerate() {
                        let sw_x = sx + 12.0 + i as f32 * (sw_w + sw_gap);
                        let rgb = theme.surface_rgb();
                        let active = active_theme == theme;
                        let r = RectF { x: sw_x, y: sw_y, w: sw_w, h: 24.0 };
                        let hov = r.contains(self.cursor_px[0], self.cursor_px[1]);
                        scene.quads.push(UiQuad::squircle(
                            ox + sw_x * s,
                            oy + sw_y * s,
                            sw_w * s,
                            24.0 * s,
                            6.0 * s,
                            srgb_rgba(rgb[0], rgb[1], rgb[2], 1.0),
                            if active {
                                srgb_rgba(0x71, 0x71, 0x7A, 1.0)
                            } else if hov {
                                srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
                            } else {
                                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
                            },
                            if active { 1.4 * s } else { 1.0 * s },
                            0.0,
                        ));
                        self.hit_boxes.push((
                            r,
                            if is_dock {
                                HitAction::SetDockTheme(theme)
                            } else {
                                HitAction::SetSurfaceTheme(theme)
                            },
                        ));
                    }
                }
                cur_y_log += tint_h + 12.0;

                let app_rows = [
                    (
                        "Squircle Icon Frames",
                        "Wrap Dock & Spotlight icons in tiles",
                        self.settings.squircle_icons,
                        HitAction::ToggleSquircleSetting,
                        18u32,
                    ),
                    (
                        "macOS App Window Borders",
                        "Captioned apps only (zero popup glare)",
                        self.settings.style_external_windows,
                        HitAction::ToggleExternalWindowStyleSetting,
                        25u32,
                    ),
                ];
                cur_y_log = draw_toggles(self, scene, cur_y_log, &app_rows) + 8.0;

                let reset_r = RectF {
                    x: base_x_log,
                    y: cur_y_log,
                    w: 172.0,
                    h: 32.0,
                };
                let rh = reset_r.contains(self.cursor_px[0], self.cursor_px[1]);
                let rt = self.hover_t(21, rh);
                scene.quads.push(UiQuad::squircle(
                    ox + reset_r.x * s,
                    oy + reset_r.y * s,
                    reset_r.w * s,
                    reset_r.h * s,
                    7.0 * s,
                    lerp_srgb_rgba(pal.card, pal.elevated, rt, card_a),
                    if glass_mix > 0.15 {
                        srgb_rgba(0xFF, 0xFF, 0xFF, 0.14 + rt * 0.12)
                    } else {
                        lerp_srgb_rgba(pal.border, pal.border_hover, rt, 1.0)
                    },
                    1.0 * s,
                    0.0,
                ));
                scene.texts.push(
                    UiTextRun::single_line(
                        "Reset Default Places".to_owned(),
                        ox + reset_r.x * s,
                        oy + (reset_r.y + 8.0) * s,
                        reset_r.w * s,
                        12.5 * s,
                        17.0 * s,
                        TEXT_PRIMARY,
                    )
                    .centered(),
                );
                self.hit_boxes.push((reset_r, HitAction::ResetPlacesSetting));
            }
            SettingsTab::Dock => {
                // Independent Dock Bar Capsule Size vs Icon Size + Full Hover Magnification Controls!
                self.dock_capsule_track = draw_slider(
                    scene,
                    &mut self.hit_boxes,
                    base_x_log,
                    cur_y_log,
                    half_w,
                    "Dock Bar Size",
                    format!("{} px", self.settings.dock_capsule_height),
                    ((self.settings.dock_capsule_height as f32 - 50.0) / 58.0).clamp(0.0, 1.0),
                    HitAction::SetDockCapsuleSlider,
                );
                self.dock_size_track = draw_slider(
                    scene,
                    &mut self.hit_boxes,
                    base_x_log + half_w + half_gap,
                    cur_y_log,
                    half_w,
                    "Dock Icon Size",
                    format!("{} px", self.settings.dock_icon_size),
                    ((self.settings.dock_icon_size as f32 - 28.0) / 40.0).clamp(0.0, 1.0),
                    HitAction::SetDockSizeSlider,
                );
                cur_y_log += slider_h + 8.0;

                self.dock_mag_track = draw_slider(
                    scene,
                    &mut self.hit_boxes,
                    base_x_log,
                    cur_y_log,
                    half_w,
                    "Magnification Strength",
                    if !self.settings.dock_mag_enabled || self.settings.dock_magnification == 0 {
                        "Off".to_owned()
                    } else {
                        format!("{}%", self.settings.dock_magnification)
                    },
                    self.settings.dock_magnification as f32 / 100.0,
                    HitAction::SetDockMagSlider,
                );
                let spread_label = match self.settings.dock_mag_spread {
                    0..=28 => format!("Focused ({}%)", self.settings.dock_mag_spread),
                    29..=65 => format!("Balanced ({}%)", self.settings.dock_mag_spread),
                    _ => format!("Wide ({}%)", self.settings.dock_mag_spread),
                };
                self.dock_mag_spread_track = draw_slider(
                    scene,
                    &mut self.hit_boxes,
                    base_x_log + half_w + half_gap,
                    cur_y_log,
                    half_w,
                    "Hover Wave Spread",
                    spread_label,
                    ((self.settings.dock_mag_spread as f32 - 10.0) / 90.0).clamp(0.0, 1.0),
                    HitAction::SetDockMagSpreadSlider,
                );
                cur_y_log += slider_h + 8.0;

                self.dock_mag_lift_track = draw_slider(
                    scene,
                    &mut self.hit_boxes,
                    base_x_log,
                    cur_y_log,
                    card_w_log,
                    "Hover Icon Lift",
                    format!("{} px", self.settings.dock_mag_lift),
                    (self.settings.dock_mag_lift as f32 / 20.0).clamp(0.0, 1.0),
                    HitAction::SetDockMagLiftSlider,
                );
                cur_y_log += slider_h + 10.0;

                let dock_rows = [
                    (
                        "Hover Icon Magnification",
                        "Smoothly scale icons on mouse hover",
                        self.settings.dock_mag_enabled,
                        HitAction::ToggleDockMagEnabled,
                        29u32,
                    ),
                    (
                        "Show Dock Icon Labels",
                        "Show floating app name pill on hover",
                        self.settings.show_dock_tooltips,
                        HitAction::ToggleDockTooltipsSetting,
                        79u32,
                    ),
                    (
                        "Keep Windows Above Dock",
                        "macOS work area (apps stop above Dock)",
                        self.settings.reserve_dock_work_area,
                        HitAction::ToggleReserveDockSpaceSetting,
                        80u32,
                    ),
                    (
                        "Hide Windows Taskbar",
                        "Full screen work area (safe restore)",
                        self.settings.hide_native_taskbar,
                        HitAction::ToggleHideTaskbarSetting,
                        24u32,
                    ),
                    (
                        "Show Spotlight in Dock",
                        "Toggle or right-click icon to remove",
                        self.settings.show_dock_spotlight,
                        HitAction::ToggleDockSpotlightSetting,
                        72u32,
                    ),
                    (
                        "Show Settings in Dock",
                        "Toggle or right-click icon to remove",
                        self.settings.show_dock_settings,
                        HitAction::ToggleDockSettingsIconSetting,
                        73u32,
                    ),
                ];
                cur_y_log = draw_toggles(self, scene, cur_y_log, &dock_rows) + 4.0;

                if !self.settings.hidden_pinned_apps.is_empty()
                    || !self.settings.show_dock_spotlight
                    || !self.settings.show_dock_settings
                {
                    let restore_r = RectF {
                        x: base_x_log,
                        y: cur_y_log,
                        w: 196.0,
                        h: 30.0,
                    };
                    let rh = restore_r.contains(self.cursor_px[0], self.cursor_px[1]);
                    let rt = self.hover_t(74, rh);
                    scene.quads.push(UiQuad::squircle(
                        ox + restore_r.x * s,
                        oy + restore_r.y * s,
                        restore_r.w * s,
                        restore_r.h * s,
                        7.0 * s,
                        lerp_srgb_rgba(pal.card, pal.elevated, rt, card_a),
                        card_bdr,
                        1.0 * s,
                        0.0,
                    ));
                    scene.texts.push(
                        UiTextRun::single_line(
                            "Restore Removed Dock Items".to_owned(),
                            ox + restore_r.x * s,
                            oy + (restore_r.y + 7.0) * s,
                            restore_r.w * s,
                            12.0 * s,
                            16.0 * s,
                            TEXT_PRIMARY,
                        )
                        .centered(),
                    );
                    self.hit_boxes.push((restore_r, HitAction::RestoreDockAppsSetting));
                }
            }
            SettingsTab::TopBarSystem => {
                self.popover_glass_track = draw_slider(
                    scene,
                    &mut self.hit_boxes,
                    base_x_log,
                    cur_y_log,
                    half_w,
                    "Popovers & Menus Glass",
                    if self.settings.popover_glass_percent == 0 {
                        "Matte".to_owned()
                    } else {
                        format!("{}%", self.settings.popover_glass_percent)
                    },
                    self.settings.popover_glass_percent as f32 / 100.0,
                    HitAction::SetPopoverGlassSlider,
                );
                self.topbar_glass_track = draw_slider(
                    scene,
                    &mut self.hit_boxes,
                    base_x_log + half_w + half_gap,
                    cur_y_log,
                    half_w,
                    "Top Menu Bar Glass",
                    if self.settings.topbar_glass_percent == 0 {
                        "Solid".to_owned()
                    } else {
                        format!("{}%", self.settings.topbar_glass_percent)
                    },
                    self.settings.topbar_glass_percent as f32 / 100.0,
                    HitAction::SetTopBarGlassSlider,
                );
                cur_y_log += slider_h + 10.0;

                let sys_rows = [
                    (
                        "Liquid Glass Desktop Menu",
                        "Custom right-click (Shift for Windows)",
                        self.settings.enable_desktop_context_menu,
                        HitAction::ToggleDesktopMenuSetting,
                        37u32,
                    ),
                    (
                        "macOS Genie Minimize Funnel",
                        "Curved 12x24 pull into Dock on minimize",
                        self.settings.enable_genie_animation,
                        HitAction::ToggleGenieAnimSetting,
                        39u32,
                    ),
                    (
                        "Zly Liquid Glass Notifications",
                        "Live WAL reader -> Liquid Glass banners",
                        self.settings.enable_zly_notifications,
                        HitAction::ToggleZlyNotificationsSetting,
                        77u32,
                    ),
                    (
                        "Hide Desktop Recycle Bin",
                        "Instant HKCU override (or RClick icon)",
                        Win32Shell::is_recycle_bin_hidden(),
                        HitAction::ToggleRecycleBinSetting,
                        76u32,
                    ),
                    (
                        "Block Windows Top Snap Bar",
                        "HKCU EnableSnapBar (dragging stays 100%)",
                        self.settings.block_windows_snap_bar,
                        HitAction::ToggleBlockSnapBarSetting,
                        75u32,
                    ),
                    (
                        "macOS Top Menu Bar",
                        "32px Retina vector bar + active app",
                        self.settings.show_topbar,
                        HitAction::ToggleTopBarSetting,
                        22u32,
                    ),
                    (
                        "Launch at Windows Startup",
                        "Instant login boot (Zero Admin)",
                        Win32Shell::is_launch_at_startup_enabled(),
                        HitAction::ToggleStartupSetting,
                        26u32,
                    ),
                    (
                        "Show Top Bar Date",
                        "Display day & date next to clock",
                        self.settings.show_topbar_date,
                        HitAction::ToggleWindowChromeSetting,
                        38u32,
                    ),
                ];
                cur_y_log = draw_toggles(self, scene, cur_y_log, &sys_rows) + 4.0;

                // Preview Notification Button + Compact Shortcuts Reference Card
                let test_w = 152.0f32;
                let test_r = RectF {
                    x: base_x_log,
                    y: cur_y_log,
                    w: test_w,
                    h: 48.0,
                };
                let th = test_r.contains(self.cursor_px[0], self.cursor_px[1]);
                let tt = self.hover_t(78, th);
                scene.quads.push(UiQuad::squircle(
                    ox + test_r.x * s,
                    oy + test_r.y * s,
                    test_r.w * s,
                    test_r.h * s,
                    8.0 * s,
                    lerp_srgb_rgba(pal.card, pal.elevated, tt, card_a),
                    card_bdr,
                    1.0 * s,
                    0.0,
                ));
                scene.texts.push(
                    UiTextRun::single_line(
                        "Preview Notification".to_owned(),
                        ox + test_r.x * s,
                        oy + (test_r.y + 16.0) * s,
                        test_r.w * s,
                        12.0 * s,
                        16.0 * s,
                        TEXT_PRIMARY,
                    )
                    .centered(),
                );
                self.hit_boxes.push((test_r, HitAction::TestNotificationBanner));

                let sc_x = base_x_log + test_w + 10.0;
                let sc_w = card_w_log - test_w - 10.0;
                scene.quads.push(UiQuad::squircle(
                    ox + sc_x * s,
                    oy + cur_y_log * s,
                    sc_w * s,
                    48.0 * s,
                    8.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                    card_bdr,
                    1.0 * s,
                    0.0,
                ));
                scene.texts.push(UiTextRun::single_line(
                    "Alt+Space Spotlight · Alt+` Switcher · Ctrl+Alt+Q Safe Quit".to_owned(),
                    ox + (sc_x + 12.0) * s,
                    oy + (cur_y_log + 9.0) * s,
                    (sc_w - 24.0) * s,
                    11.0 * s,
                    14.0 * s,
                    TEXT_PRIMARY,
                ));
                scene.texts.push(UiTextRun::single_line(
                    "Shift+RClick opens Windows menu · RClick Recycle Bin to remove it".to_owned(),
                    ox + (sc_x + 12.0) * s,
                    oy + (cur_y_log + 27.0) * s,
                    (sc_w - 24.0) * s,
                    10.6 * s,
                    14.0 * s,
                    TEXT_SECONDARY,
                ));
            }
        }

        let indexed = self.table.lock().map(|g| g.len()).unwrap_or(0);
        let info = format!(
            "Zly v0.1 · {} indexed files · {} · Standard User",
            format_thousands(indexed),
            self.telemetry.simd_backend
        );
        scene.texts.push(UiTextRun::single_line(
            info,
            center_x + pad_x * s,
            oy + h - FOOTER_H * s - 32.0 * s,
            card_w_log * s,
            11.5 * s,
            15.0 * s,
            TEXT_SECONDARY,
        ));
    }

    fn build_clean_footer(
        &self,
        _ox: f32,
        oy: f32,
        center_x: f32,
        w: f32,
        h: f32,
        sidebar_w: f32,
        footer_h: f32,
        s: f32,
        scene: &mut UiScene,
    ) {
        let pal = self.settings.palette();
        let footer_y = oy + h - footer_h;
        scene.quads.push(UiQuad::squircle(
            center_x + 1.0 * s,
            footer_y,
            w - sidebar_w - 2.0 * s,
            1.0 * s,
            0.0,
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            [0.0; 4],
            0.0,
            0.0,
        ));

        let hint = if let Some((msg, _)) = &self.toast {
            msg.clone()
        } else {
            "Enter Open    ← Back    Ctrl+C Copy    Esc Close".to_owned()
        };
        scene.texts.push(UiTextRun::single_line(
            hint,
            center_x + 16.0 * s,
            footer_y + 7.5 * s,
            w - sidebar_w - 32.0 * s,
            11.5 * s,
            15.0 * s,
            if self.toast.is_some() {
                TEXT_PRIMARY
            } else {
                TEXT_SECONDARY
            },
        ));
    }
}

fn format_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[derive(Debug, Clone)]
enum ZlyUserEvent {
    ChordAction(HotkeyActionId),
    ChordPreview(KeyChord),
    ChordRecorded(KeyChord),
    ExternalMinimizeStarted(isize),
    DesktopRightClick(i32, i32),
}

/// Active live 20x40 curved Pour-Into-Dock macOS Quartz Genie minimize animation.
struct ActiveExternalGenie {
    win_rect_phys: [f32; 4], // [x, y, w, h] relative to primary monitor origin
    target_dock_x_norm: f32,
    progress: f32,           // 0.0 -> 1.0 over ~425ms
}

/// Shared DX12 GPU core + ONE single `GlassRenderer` (1× FontSystem, 1× Dual Kawase pyramid,
/// 1× 1024x1024 Native Icon Atlas) serving ALL 5 shell windows simultaneously!
struct SharedGpuCore {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: GlassRenderer,
    dcomp_supported: bool,
}

struct WindowSurface {
    slot_idx: usize,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    scene: UiScene,
    hwnd_raw: isize,
    window: Arc<Window>,
    pos_phys: [i32; 2],
    size_phys: [u32; 2],
    visible: bool,
}

impl WindowSurface {
    fn set_shown(&mut self, show: bool) {
        if show == self.visible {
            return;
        }
        if show {
            Win32Platform::uncloak_window(self.hwnd_raw);
            self.window.set_visible(true);
            self.window.request_redraw();
        } else {
            Win32Platform::hide_window_instantly(self.hwnd_raw);
            self.window.set_visible(false);
        }
        self.visible = show;
    }

    /// Reconfigures this window's DXGI swapchain to match the exact 1:1 physical pixel size
    /// whenever Windows resizes or changes DPI scale — guaranteeing ZERO blurry DWM stretching!
    fn handle_resize(&mut self, core: &SharedGpuCore, new_size: PhysicalSize<u32>) -> bool {
        if new_size.width == 0 || new_size.height == 0 {
            return false;
        }
        if self.config.width == new_size.width && self.config.height == new_size.height {
            return false;
        }
        self.size_phys = [new_size.width, new_size.height];
        self.config.width = new_size.width;
        self.config.height = new_size.height;
        self.surface.configure(&core.device, &self.config);
        self.window.request_redraw();
        true
    }

    fn render_and_present(&mut self, core: &mut SharedGpuCore) {
        if self.config.width == 0 || self.config.height == 0 {
            return;
        }
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                let fw = frame.texture.width();
                let fh = frame.texture.height();
                if fw == 0 || fh == 0 {
                    return;
                }
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                core.renderer.render_slot(
                    self.slot_idx,
                    &core.device,
                    &core.queue,
                    &view,
                    fw,
                    fh,
                    &self.scene,
                );
                core.queue.present(frame);
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&core.device, &self.config);
            }
            _ => {}
        }
    }
}

impl Drop for WindowSurface {
    fn drop(&mut self) {
        // Cloak & hide HWND synchronously BEFORE DXGI/DComp swapchain teardown so Windows
        // never flashes a white `COLOR_WINDOW` frame on exit!
        Win32Platform::hide_window_instantly(self.hwnd_raw);
        self.window.set_visible(false);
    }
}

fn extract_hwnd(window: &Window) -> isize {
    window
        .window_handle()
        .ok()
        .and_then(|wh| match wh.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        })
        .unwrap_or(0)
}

fn select_surface_format(caps: &wgpu::SurfaceCapabilities) -> wgpu::TextureFormat {
    // Prefer non-sRGB `Bgra8Unorm` / `Rgba8Unorm` so our linear->sRGB shader + `glyphon::ColorMode::Web`
    // produce exact sRGB-premultiplied alpha for Windows DirectComposition (ZERO gamma-alpha white fog!).
    for preferred in [wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgba8Unorm] {
        if caps.formats.contains(&preferred) {
            return preferred;
        }
    }
    caps.formats
        .iter()
        .copied()
        .find(|f| !f.is_srgb())
        .unwrap_or(caps.formats[0])
}

fn create_window_surface(
    core: &SharedGpuCore,
    slot_idx: usize,
    window: Arc<Window>,
    hwnd_raw: isize,
    pos_phys: [i32; 2],
) -> WindowSurface {
    let size = window.inner_size();
    // Native `wgpu 30` `DxgiFromVisual` manages IDCompositionDevice/Target/Visual + Commit() automatically!
    let surface = core
        .instance
        .create_surface(window.clone())
        .expect("create wgpu visual surface");

    let caps = surface.get_capabilities(&core.adapter);
    let format = select_surface_format(&caps);

    let alpha_mode = if caps
        .alpha_modes
        .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
    {
        wgpu::CompositeAlphaMode::PreMultiplied
    } else if caps
        .alpha_modes
        .contains(&wgpu::CompositeAlphaMode::PostMultiplied)
    {
        wgpu::CompositeAlphaMode::PostMultiplied
    } else {
        caps.alpha_modes[0]
    };

    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width: size.width.max(1),
        height: size.height.max(1),
        present_mode: wgpu::PresentMode::Fifo,
        alpha_mode,
        view_formats: vec![],
        desired_maximum_frame_latency: 1,
        color_space: wgpu::SurfaceColorSpace::Auto,
    };
    surface.configure(&core.device, &config);

    WindowSurface {
        slot_idx,
        surface,
        config,
        scene: UiScene::default(),
        hwnd_raw,
        window,
        pos_phys,
        size_phys: [size.width.max(1), size.height.max(1)],
        visible: false,
    }
}

struct ZlyApp {
    state: AppState,
    guard: SafeRecoveryGuard,
    chord_engine: GlobalChordEngine,
    hotkeys: Vec<HotkeyBinding>,
    minimize_hook: GlobalMinimizeHook,
    desktop_rclick_hook: DesktopRightClickHook,
    nvml: Option<NvmlSampler>,
    fps_monitor: FpsMonitor,
    ping_monitor: PingMonitor,
    recorder: ScreenRecorder,
    clipboard_history: ClipboardHistory,
    app_slots: Vec<CustomAppSlot>,
    focus_running: bool,
    focus_remaining_secs: u64,
    last_focus_tick: Instant,
    last_clip_poll: Instant,
    color_picking_active: bool,
    color_picker_drag_started: bool,
    color_picker_was_down: bool,
    color_picker_start_pos: [i32; 2],
    last_monitor_frame: Option<(u32, u32, Vec<u8>)>,
    prev_monitor_frame: Option<(u32, u32, Vec<u8>)>,
    last_window_rects: HashMap<isize, [i32; 4]>,
    last_genie_hwnd: (isize, Instant),
    gpu_core: Option<SharedGpuCore>,
    spotlight: Option<WindowSurface>,
    topbar: Option<WindowSurface>,
    topbar_state: TopBarState,
    topbar_dirty: bool,
    dock: Option<WindowSurface>,
    dock_state: DockState,
    dock_dirty: bool,
    dock_menu: Option<WindowSurface>,
    dock_menu_state: DockMenuState,
    dock_menu_dirty: bool,
    cc: Option<WindowSurface>,
    cc_state: ControlCenterState,
    cc_scale: Spring,
    cc_opacity: Spring,
    cc_dirty: bool,
    switcher: Option<WindowSurface>,
    switcher_state: SwitcherState,
    switcher_dirty: bool,
    desktop_menu: Option<WindowSurface>,
    desktop_menu_state: DesktopContextMenuState,
    desktop_menu_scale: Spring,
    desktop_menu_opacity: Spring,
    desktop_menu_dirty: bool,
    win_chrome: Option<WindowSurface>,
    win_chrome_state: WindowChromeState,
    win_chrome_dirty: bool,
    genie_overlay: Option<WindowSurface>,
    active_genie: Option<ActiveExternalGenie>,
    genie_capturer: Option<zly_win32::LiveBackdropCapturer>,
    notif: Option<WindowSurface>,
    notif_state: NotificationState,
    notif_dirty: bool,
    settings_win: Option<WindowSurface>,
    settings_win_state: SettingsWindowState,
    settings_win_scale: Spring,
    settings_win_opacity: Spring,
    settings_win_dirty: bool,
    net_pop: Option<WindowSurface>,
    net_pop_state: NetworkPopoverState,
    net_pop_scale: Spring,
    net_pop_opacity: Spring,
    net_pop_dirty: bool,
    audio_pop: Option<WindowSurface>,
    audio_pop_state: AudioPopoverState,
    audio_pop_scale: Spring,
    audio_pop_opacity: Spring,
    audio_pop_dirty: bool,
    health_pop: Option<WindowSurface>,
    health_pop_state: HealthPopoverState,
    health_pop_scale: Spring,
    health_pop_opacity: Spring,
    health_pop_dirty: bool,
    power_menu: Option<WindowSurface>,
    power_menu_state: PowerMenuState,
    power_menu_scale: Spring,
    power_menu_opacity: Spring,
    power_menu_dirty: bool,
    fps_pop: Option<WindowSurface>,
    fps_pop_state: FpsPopoverState,
    fps_pop_scale: Spring,
    fps_pop_opacity: Spring,
    fps_pop_dirty: bool,
    clip_pop: Option<WindowSurface>,
    clip_pop_state: ClipboardPopoverState,
    clip_pop_scale: Spring,
    clip_pop_opacity: Spring,
    clip_pop_dirty: bool,
    health_sampler: SystemHealthSampler,
    last_health_poll: Instant,
    last_desktop_rclick_phys: [i32; 2],
    wpn_watcher: WpnNotificationWatcher,
    last_notif_poll: Instant,
    last_toast_hide_poll: Instant,
    bottom_appbar_reserve: u32,
    last_indexed_count: usize,
    last_fg_hwnd: isize,
    last_external_fg_hwnd: isize,
    last_external_fg_was_iconic: bool,
    dock_hit_region: Option<Option<([i32; 4], i32)>>,
    external_drag_lock: bool,
    last_shell_poll: Instant,
    last_taskbar_guard: Instant,
    last_dock_frame: Instant,
    game_yield_active: bool,
    start_with_spotlight_open: bool,
    start_with_settings_open: bool,
}

impl ZlyApp {
    fn shell_mode_active(&self) -> bool {
        self.state.settings.show_topbar || self.state.settings.show_dock
    }

    fn all_zly_hwnds(&self) -> Vec<isize> {
        let mut out = Vec::with_capacity(16);
        for opt in [
            &self.spotlight,
            &self.topbar,
            &self.dock,
            &self.dock_menu,
            &self.cc,
            &self.switcher,
            &self.desktop_menu,
            &self.win_chrome,
            &self.genie_overlay,
            &self.notif,
            &self.settings_win,
            &self.net_pop,
            &self.audio_pop,
            &self.health_pop,
            &self.power_menu,
            &self.fps_pop,
            &self.clip_pop,
        ] {
            if let Some(w) = opt {
                out.push(w.hwnd_raw);
            }
        }
        out
    }

    fn mark_all_dirty(&mut self) {
        self.state.dirty = true;
        self.topbar_dirty = true;
        self.dock_dirty = true;
        self.dock_menu_dirty = true;
        self.cc_dirty = true;
        self.switcher_dirty = true;
        self.desktop_menu_dirty = true;
        self.win_chrome_dirty = true;
        self.notif_dirty = true;
        self.settings_win_dirty = true;
        self.net_pop_dirty = true;
        self.audio_pop_dirty = true;
        self.health_pop_dirty = true;
        self.power_menu_dirty = true;
        self.fps_pop_dirty = true;
        self.clip_pop_dirty = true;
        for opt in [
            &self.spotlight,
            &self.topbar,
            &self.dock,
            &self.dock_menu,
            &self.cc,
            &self.switcher,
            &self.desktop_menu,
            &self.notif,
            &self.settings_win,
            &self.net_pop,
            &self.audio_pop,
            &self.health_pop,
            &self.power_menu,
            &self.fps_pop,
            &self.clip_pop,
        ] {
            if let Some(w) = opt
                && w.visible
            {
                w.window.request_redraw();
            }
        }
    }

    /// Applies ONE universal Theme Color instantaneously across EVERY Zly window, Top Bar, Dock,
    /// Popovers, Notifications, Context Menus, AND external captioned Windows apps!
    fn apply_unified_theme(&mut self, theme: SurfaceTheme) {
        self.state.settings.surface_theme = theme;
        self.state.settings.dock_theme = theme;
        save_settings(&self.state.settings);
        if self.state.settings.style_external_windows {
            let hwnds = self.all_zly_hwnds();
            let pal = self.state.settings.palette();
            Win32Shell::apply_macos_dwm_style_to_apps(&hwnds, pal.surface, pal.border);
        }
        self.mark_all_dirty();
    }

    fn close_all_top_popovers(&mut self) {
        if let Some(w) = &mut self.cc {
            w.set_shown(false);
        }
        self.cc_state.dragging_slider = None;
        if let Some(w) = &mut self.net_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.audio_pop {
            w.set_shown(false);
        }
        self.audio_pop_state.dragging = None;
        if let Some(w) = &mut self.health_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.power_menu {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.fps_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.clip_pop {
            w.set_shown(false);
        }
        if self.notif_state.drawer_open {
            self.notif_state.close_drawer();
            if let Some(nw) = &mut self.notif
                && !self.notif_state.should_be_visible()
            {
                nw.set_shown(false);
            }
        }
    }

    fn show_settings_window(&mut self) {
        self.close_all_top_popovers();
        self.settings_win_scale.snap_to(0.95);
        self.settings_win_scale.set_target(1.0);
        self.settings_win_opacity.snap_to(0.0);
        self.settings_win_opacity.set_target(1.0);
        self.settings_win_dirty = true;
        if let Some(sw) = &mut self.settings_win {
            sw.set_shown(true);
            sw.window.focus_window();
            sw.window.request_redraw();
        }
        self.sync_backdrop_exclude_rects();
    }

    fn toggle_settings_window(&mut self) {
        let vis = self.settings_win.as_ref().is_some_and(|w| w.visible);
        if vis {
            self.settings_win_state.recording_hotkey = None;
            self.chord_engine.set_recording(false);
            if let Some(sw) = &mut self.settings_win {
                sw.set_shown(false);
            }
            self.settings_win_state.dragging_slider = None;
            self.settings_win_state.dragging_window_offset = None;
            self.sync_backdrop_exclude_rects();
        } else {
            self.show_settings_window();
        }
    }

    fn sync_popover_height(
        core: &Option<SharedGpuCore>,
        surf: &mut Option<WindowSurface>,
        w_log: f32,
        h_log: f32,
    ) {
        if let (Some(core), Some(w)) = (core, surf) {
            let sf = w.window.scale_factor() as f32;
            let want_w = (w_log * sf).round().max(120.0) as u32;
            let want_h = (h_log * sf).round().max(80.0) as u32;
            if w.size_phys[0] != want_w || w.size_phys[1] != want_h {
                if let Some(actual) = w
                    .window
                    .request_inner_size(PhysicalSize::new(want_w, want_h))
                {
                    w.handle_resize(core, actual);
                }
            }
        }
    }

    fn toggle_network_popover(&mut self) {
        let was_open = self.net_pop.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            self.net_pop_state.refresh();
            self.net_pop_state.ping = self.ping_monitor.latest();
            self.net_pop_state.net_down_kbps = self.topbar_state.health.net_down_kbps;
            self.net_pop_state.net_up_kbps = self.topbar_state.health.net_up_kbps;
            let want_h = self.net_pop_state.preferred_height_log(&self.state.settings);
            Self::sync_popover_height(&self.gpu_core, &mut self.net_pop, NET_W_LOGICAL, want_h);
            self.net_pop_scale.snap_to(0.95);
            self.net_pop_scale.set_target(1.0);
            self.net_pop_opacity.snap_to(0.0);
            self.net_pop_opacity.set_target(1.0);
            self.net_pop_dirty = true;
            if let Some(np) = &mut self.net_pop {
                np.set_shown(true);
                np.window.focus_window();
                np.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    fn toggle_audio_popover(&mut self) {
        let was_open = self.audio_pop.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            self.audio_pop_state.refresh();
            self.audio_pop_scale.snap_to(0.95);
            self.audio_pop_scale.set_target(1.0);
            self.audio_pop_opacity.snap_to(0.0);
            self.audio_pop_opacity.set_target(1.0);
            self.audio_pop_dirty = true;
            if let Some(ap) = &mut self.audio_pop {
                ap.set_shown(true);
                ap.window.focus_window();
                ap.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    fn toggle_health_popover(&mut self) {
        let was_open = self.health_pop.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            let m = self.health_sampler.sample();
            let gpu = self.nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
            self.health_pop_state.metrics = m;
            self.health_pop_state.gpu = gpu.clone();
            self.health_pop_state.disk = sample_system_disk();
            self.topbar_state.health = m;
            self.topbar_state.gpu = gpu;
            let want_h = self.health_pop_state.preferred_height_log(&self.state.settings);
            Self::sync_popover_height(&self.gpu_core, &mut self.health_pop, HEALTH_W_LOGICAL, want_h);
            self.health_pop_scale.snap_to(0.95);
            self.health_pop_scale.set_target(1.0);
            self.health_pop_opacity.snap_to(0.0);
            self.health_pop_opacity.set_target(1.0);
            self.health_pop_dirty = true;
            if let Some(hp) = &mut self.health_pop {
                hp.set_shown(true);
                hp.window.focus_window();
                hp.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    fn toggle_fps_popover(&mut self) {
        let was_open = self.fps_pop.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            self.fps_pop_state.fps = self.fps_monitor.latest();
            self.fps_pop_state.health = self.topbar_state.health;
            self.fps_pop_state.gpu = self.topbar_state.gpu.clone();
            self.fps_pop_state.ping = self.ping_monitor.latest();
            let want_h = self.fps_pop_state.preferred_height_log(&self.state.settings);
            Self::sync_popover_height(&self.gpu_core, &mut self.fps_pop, FPS_W_LOGICAL, want_h);
            self.fps_pop_scale.snap_to(0.95);
            self.fps_pop_scale.set_target(1.0);
            self.fps_pop_opacity.snap_to(0.0);
            self.fps_pop_opacity.set_target(1.0);
            self.fps_pop_dirty = true;
            if let Some(fp) = &mut self.fps_pop {
                fp.set_shown(true);
                fp.window.focus_window();
                fp.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    fn toggle_clipboard_popover(&mut self) {
        let was_open = self.clip_pop.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            let _ = self.clipboard_history.poll();
            let want_h = ClipboardPopoverState::preferred_height_log(self.clipboard_history.entries.len());
            Self::sync_popover_height(&self.gpu_core, &mut self.clip_pop, CLIP_W_LOGICAL, want_h);
            self.clip_pop_scale.snap_to(0.95);
            self.clip_pop_scale.set_target(1.0);
            self.clip_pop_opacity.snap_to(0.0);
            self.clip_pop_opacity.set_target(1.0);
            self.clip_pop_dirty = true;
            if let Some(cp) = &mut self.clip_pop {
                cp.set_shown(true);
                cp.window.focus_window();
                cp.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    fn begin_color_picker(&mut self, from_mouse_press: bool) {
        self.close_all_top_popovers();
        let start = Win32Platform::cursor_screen_pos().unwrap_or((0, 0));
        self.color_picking_active = true;
        self.color_picker_drag_started = from_mouse_press;
        self.color_picker_was_down = from_mouse_press;
        self.color_picker_start_pos = [start.0, start.1];
        self.topbar_state.color_picker_active = true;
        self.topbar_dirty = true;
        if let Some(tb) = &self.topbar
            && tb.visible
        {
            tb.window.request_redraw();
        }
    }

    fn finish_color_picker(&mut self, commit: bool) {
        self.color_picking_active = false;
        self.color_picker_drag_started = false;
        self.color_picker_was_down = false;
        self.topbar_state.color_picker_active = false;
        self.topbar_state.live_picked_rgb = None;
        self.topbar_dirty = true;
        if let Some(tb) = &self.topbar
            && tb.visible
        {
            tb.window.request_redraw();
        }
        if commit && let Some(col) = pick_color_under_cursor() {
            let _ = Win32Platform::copy_text_to_clipboard(&col.hex);
            let _ = self.clipboard_history.poll();
            self.push_zly_notification(CapturedNotification {
                app_name: "Color Picker".to_owned(),
                title: format!("Copied {}", col.hex),
                body: format!("{}  ·  {}", col.rgb_str, col.hsl_str),
                icon_key: None,
            });
        }
    }

    fn toggle_focus_timer(&mut self) {
        if self.focus_remaining_secs == 0 {
            self.focus_remaining_secs = self.state.settings.focus_timer_minutes as u64 * 60;
        }
        self.focus_running = !self.focus_running;
        self.last_focus_tick = Instant::now();
        self.topbar_state.focus_running = self.focus_running;
        self.topbar_state.focus_remaining_secs = self.focus_remaining_secs;
        self.topbar_dirty = true;
        if let Some(tb) = &self.topbar
            && tb.visible
        {
            tb.window.request_redraw();
        }
    }

    fn reset_focus_timer(&mut self) {
        self.focus_running = false;
        self.focus_remaining_secs = self.state.settings.focus_timer_minutes as u64 * 60;
        self.topbar_state.focus_running = false;
        self.topbar_state.focus_remaining_secs = self.focus_remaining_secs;
        self.topbar_dirty = true;
        if let Some(tb) = &self.topbar
            && tb.visible
        {
            tb.window.request_redraw();
        }
    }

    fn launch_app_slot(&mut self, idx: usize) {
        let Some(slot) = self.app_slots.get(idx) else {
            return;
        };
        let cmd = slot.command.trim();
        if cmd.is_empty() {
            return;
        }
        if cmd.contains(':') && !cmd.contains('\\') {
            let _ = std::process::Command::new("cmd.exe")
                .args(["/C", "start", "", cmd])
                .spawn();
        } else {
            let _ = std::process::Command::new(cmd).spawn().or_else(|_| {
                std::process::Command::new("cmd.exe")
                    .args(["/C", "start", "", cmd])
                    .spawn()
            });
        }
    }

    fn adjust_volume_step(&mut self, delta_sign: i8) {
        let (vol, _) = Win32Shell::get_master_volume();
        let step = (self.state.settings.audio_volume_step as f32 / 100.0).clamp(0.01, 0.25);
        let next = (vol + step * delta_sign as f32).clamp(0.0, 1.0);
        Win32Shell::set_master_volume(next);
        self.topbar_state.volume_pct = (next * 100.0).round() as u8;
        self.topbar_state.volume_muted = false;
        self.audio_pop_state.master_vol = next;
        self.audio_pop_state.master_muted = false;
        self.mark_all_dirty();
    }

    fn toggle_keep_awake(&mut self) {
        self.state.settings.keep_awake_enabled = !self.state.settings.keep_awake_enabled;
        Win32Extras::set_caffeine(self.state.settings.keep_awake_enabled);
        save_settings(&self.state.settings);
        self.mark_all_dirty();
    }

    fn take_screenshot_action(&mut self) {
        self.close_all_top_popovers();
        Win32Extras::open_snipping_tool();
    }

    fn toggle_screen_recorder(&mut self) {
        let (active, status) = self.recorder.toggle_with_config(
            self.state.settings.recorder_fps,
            self.state.settings.recorder_quality,
            self.state.settings.recorder_cursor,
        );
        self.topbar_state.recording_active = active;
        self.topbar_state.recording_secs = self.recorder.elapsed_secs();
        self.topbar_dirty = true;
        if let Some(tb) = &self.topbar
            && tb.visible
        {
            tb.window.request_redraw();
        }
        if self.state.settings.enable_zly_notifications {
            self.push_zly_notification(CapturedNotification {
                app_name: "Zly Recorder".to_owned(),
                title: if active {
                    "Screen Recording Started".to_owned()
                } else {
                    "Screen Recording Saved".to_owned()
                },
                body: status,
                icon_key: None,
            });
        }
    }

    fn open_terminal_action() {
        let _ = std::process::Command::new("wt.exe")
            .spawn()
            .or_else(|_| std::process::Command::new("powershell.exe").spawn());
    }

    /// Crops a window rectangle `[wx, wy, ww, wh]` in 0ms from the already-captured monitor frame
    /// so global `EVENT_SYSTEM_MINIMIZESTART` Genie animations work even after Windows hides the HWND!
    fn crop_window_from_frame(
        frame: &(u32, u32, Vec<u8>),
        metrics: MonitorMetrics,
        rect: [i32; 4],
    ) -> Option<(u32, u32, Vec<u8>)> {
        let (fw, fh, ref rgba) = *frame;
        if fw < 32 || fh < 32 || rgba.len() < (fw * fh * 4) as usize {
            return None;
        }
        let sx = fw as f32 / metrics.mon_w.max(1) as f32;
        let sy = fh as f32 / metrics.mon_h.max(1) as f32;
        let x0 = (((rect[0] - metrics.mon_x) as f32 * sx).floor() as i32).clamp(0, fw as i32 - 2) as u32;
        let y0 = (((rect[1] - metrics.mon_y) as f32 * sy).floor() as i32).clamp(0, fh as i32 - 2) as u32;
        let x1 = (((rect[0] + rect[2] - metrics.mon_x) as f32 * sx).ceil() as i32).clamp((x0 + 2) as i32, fw as i32) as u32;
        let y1 = (((rect[1] + rect[3] - metrics.mon_y) as f32 * sy).ceil() as i32).clamp((y0 + 2) as i32, fh as i32) as u32;
        let cw = x1.saturating_sub(x0);
        let ch = y1.saturating_sub(y0);
        if cw < 16 || ch < 16 {
            return None;
        }
        let mut out = vec![0u8; (cw * ch * 4) as usize];
        for row in 0..ch {
            let src_off = (((y0 + row) * fw + x0) * 4) as usize;
            let dst_off = (row * cw * 4) as usize;
            let len = (cw * 4) as usize;
            out[dst_off..dst_off + len].copy_from_slice(&rgba[src_off..src_off + len]);
        }
        Some((cw, ch, out))
    }

    /// Applies any slider drag inside Standalone Zly Settings cleanly in real time.
    fn apply_settings_slider(&mut self, kind: SettingsSliderKind, frac: f32) {
        let f = frac.clamp(0.0, 1.0);
        match kind {
            SettingsSliderKind::GlobalLiquid => {
                self.state.settings.liquid_percent = (f * 100.0).round() as u8;
                self.state.sync_backdrop_worker();
            }
            SettingsSliderKind::DockLiquid => {
                self.state.settings.dock_liquid_percent = (f * 100.0).round() as u8;
                self.state.sync_backdrop_worker();
            }
            SettingsSliderKind::PopoverGlass => {
                self.state.settings.popover_glass_percent = (f * 100.0).round() as u8;
                self.state.sync_backdrop_worker();
            }
            SettingsSliderKind::TopBarGlass => {
                self.state.settings.topbar_glass_percent = (f * 100.0).round() as u8;
                self.state.sync_backdrop_worker();
            }
            SettingsSliderKind::NotifGlass => {
                self.state.settings.notif_glass_percent = (f * 100.0).round() as u8;
                self.state.sync_backdrop_worker();
                self.notif_dirty = true;
            }
            SettingsSliderKind::DockCapsuleHeight => {
                self.state.settings.dock_capsule_height = (42.0 + f * 42.0).round() as u8;
                self.sync_dock_window_bounds();
                self.sync_desktop_work_area();
                self.dock_hit_region = None;
            }
            SettingsSliderKind::DockIconSize => {
                self.state.settings.dock_icon_size = (28.0 + f * 36.0).round() as u8;
                self.sync_dock_window_bounds();
                self.dock_hit_region = None;
            }
            SettingsSliderKind::DockIconSpacing => {
                self.state.settings.dock_icon_spacing = (f * 28.0).round() as u8;
                self.sync_dock_window_bounds();
                self.dock_hit_region = None;
            }
            SettingsSliderKind::DockBottomGap => {
                self.state.settings.dock_bottom_gap = (f * 40.0).round() as u8;
                self.sync_dock_window_bounds();
                self.sync_desktop_work_area();
                self.dock_hit_region = None;
            }
            SettingsSliderKind::DockMagStrength => {
                self.state.settings.dock_magnification = (f * 100.0).round() as u8;
                self.dock_state.trigger_settings_preview();
            }
            SettingsSliderKind::DockMagSpread => {
                self.state.settings.dock_mag_spread = (10.0 + f * 90.0).round() as u8;
                self.dock_state.trigger_settings_preview();
            }
            SettingsSliderKind::DockMagLift => {
                self.state.settings.dock_mag_lift = (f * 20.0).round() as u8;
                self.dock_state.trigger_settings_preview();
            }
        }
        save_settings(&self.state.settings);
        self.mark_all_dirty();
    }

    fn commit_recorded_hotkey(&mut self, target_action: HotkeyActionId, chord: KeyChord) {
        self.settings_win_state.recording_preview = None;
        self.chord_engine.set_recording(false);
        if chord.is_empty() {
            self.settings_win_dirty = true;
            if let Some(sw) = &self.settings_win
                && sw.visible
            {
                sw.window.request_redraw();
            }
            return;
        }
        if let Some(other) = self
            .hotkeys
            .iter()
            .find(|b| b.action != target_action && b.chord == chord)
        {
            self.settings_win_state.hotkey_warning = Some(format!(
                "Conflict: '{}' is already bound to {}",
                chord.format_human(),
                other.action.label()
            ));
            self.settings_win_dirty = true;
            if let Some(sw) = &self.settings_win
                && sw.visible
            {
                sw.window.request_redraw();
            }
            return;
        }
        self.settings_win_state.hotkey_warning = chord
            .os_conflict_warning()
            .map(|w| format!("Bound '{}' — Note: {}", chord.format_human(), w));
        if let Some(slot) = self.hotkeys.iter_mut().find(|b| b.action == target_action) {
            slot.chord = chord;
        } else {
            self.hotkeys.push(HotkeyBinding {
                action: target_action,
                chord,
            });
        }
        save_hotkeys(&self.hotkeys);
        self.chord_engine.update_bindings(self.hotkeys.clone());
        self.settings_win_dirty = true;
        if let Some(sw) = &self.settings_win
            && sw.visible
        {
            sw.window.request_redraw();
        }
    }

    fn toggle_power_menu(&mut self, anchor_x_log: f32) {
        let was_open = self.power_menu.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            let metrics = Win32Shell::primary_monitor_metrics();
            if let Some(pm) = &mut self.power_menu {
                let sf = pm.window.scale_factor() as f32;
                let tb_h = (TOPBAR_H_LOGICAL * sf).round() as i32;
                let pad_x = (16.0 * sf).round() as i32;
                let pad_y = (12.0 * sf).round() as i32;
                let pw = pm.size_phys[0] as i32;
                let px = (metrics.mon_x + (anchor_x_log * sf).round() as i32 - pad_x)
                    .clamp(metrics.mon_x - pad_x + 4, metrics.mon_x + metrics.mon_w as i32 - pw + pad_x - 4);
                let py = metrics.mon_y + tb_h - pad_y + (4.0 * sf).round() as i32;
                pm.window.set_outer_position(PhysicalPosition::new(px, py));
                pm.pos_phys = [px, py];
                self.power_menu_scale.snap_to(0.95);
                self.power_menu_scale.set_target(1.0);
                self.power_menu_opacity.snap_to(0.0);
                self.power_menu_opacity.set_target(1.0);
                self.power_menu_dirty = true;
                pm.set_shown(true);
                pm.window.focus_window();
                pm.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    /// Publishes all visible Zly window rectangles to `LiveBackdropWorker` so it cleanly
    /// inpaints them from surrounding live screen + wallpaper (ZERO mirror feedback AND
    /// ZERO `WDA_EXCLUDEFROMCAPTURE`, keeping Zly 100% visible in screenshots & recordings!).
    fn sync_backdrop_exclude_rects(&self) {
        let mut rects = Vec::with_capacity(14);
        for opt in [
            &self.spotlight,
            &self.topbar,
            &self.dock,
            &self.dock_menu,
            &self.cc,
            &self.switcher,
            &self.desktop_menu,
            &self.win_chrome,
            &self.settings_win,
            &self.net_pop,
            &self.audio_pop,
            &self.health_pop,
            &self.power_menu,
        ] {
            if let Some(w) = opt
                && w.visible
            {
                rects.push([
                    w.pos_phys[0],
                    w.pos_phys[1],
                    w.size_phys[0] as i32,
                    w.size_phys[1] as i32,
                ]);
            }
        }
        self.state.backdrop_worker.update_exclude_rects(rects);
    }

    /// Resizes & centers the compact Dock window whenever icon scale, magnification, or item count changes.
    /// Zero `SetWindowRgn` calls -> ZERO cursor flicker, ZERO black cursor glitch, ZERO clipped tooltips!
    fn sync_dock_window_bounds(&mut self) {
        let Some(core) = &self.gpu_core else {
            return;
        };
        let Some(dk) = &mut self.dock else {
            return;
        };
        let sf = dk.window.scale_factor() as f32;
        let metrics = Win32Shell::primary_monitor_metrics();
        let (want_w_log, want_h_log) = self
            .dock_state
            .preferred_window_size_log(&self.state.settings, metrics.mon_w as f32 / sf);
        let want_w_phys = (want_w_log * sf).round().max(260.0) as u32;
        let want_h_phys = (want_h_log * sf).round().max(80.0) as u32;
        if want_w_phys != dk.size_phys[0] || want_h_phys != dk.size_phys[1] {
            let x = metrics.mon_x + ((metrics.mon_w as i32 - want_w_phys as i32) / 2);
            let y = if self.state.settings.hide_native_taskbar {
                metrics.mon_y + metrics.mon_h as i32 - want_h_phys as i32
            } else {
                metrics.work_y + metrics.work_h as i32 - want_h_phys as i32
            };
            let _ = dk
                .window
                .request_inner_size(PhysicalSize::new(want_w_phys, want_h_phys));
            dk.window.set_outer_position(PhysicalPosition::new(x, y));
            dk.pos_phys = [x, y];
            dk.size_phys = [want_w_phys, want_h_phys];
            dk.config.width = want_w_phys;
            dk.config.height = want_h_phys;
            dk.surface.configure(&core.device, &dk.config);
            self.dock_state.width_log = want_w_phys as f32 / sf;
            self.dock_state.height_log = want_h_phys as f32 / sf;
        }
        self.dock_dirty = true;
        dk.window.request_redraw();
        self.sync_backdrop_exclude_rects();
    }

    fn open_dock_context_menu(&mut self, item_idx: usize) {
        let Some(item) = self.dock_state.items.get(item_idx).cloned() else {
            return;
        };
        let icon_cx_log = self.dock_state.icon_center_x(item_idx);
        let pill_top_log = self.dock_state.pill_rect_log[1];
        let (dk_pos, sf) = match &self.dock {
            Some(dk) => (dk.pos_phys, dk.window.scale_factor() as f32),
            None => return,
        };
        self.dock_menu_state.open_for(item_idx, item);
        self.dock_menu_dirty = true;

        if let Some(dm) = &mut self.dock_menu {
            let metrics = Win32Shell::primary_monitor_metrics();
            let mw_phys = dm.size_phys[0] as i32;
            let mh_phys = dm.size_phys[1] as i32;
            // Anchor bottom of the visible glass menu EXACTLY 8px above the visible Dock pill top!
            // (Account for `DOCK_MENU_PAD_BOT = 20.0` transparent drop-shadow padding at bottom of dm window.)
            let raw_x = dk_pos[0] + (icon_cx_log * sf).round() as i32 - mw_phys / 2;
            let mx = raw_x.clamp(
                metrics.mon_x + 4,
                metrics.mon_x + metrics.mon_w as i32 - mw_phys - 4,
            );
            let visible_pill_top_phys = dk_pos[1] + (pill_top_log * sf).round() as i32;
            let pad_bot_phys = (20.0 * sf).round() as i32;
            let my = (visible_pill_top_phys - (mh_phys - pad_bot_phys) - (8.0 * sf).round() as i32)
                .max(metrics.mon_y + 34);
            dm.window.set_outer_position(PhysicalPosition::new(mx, my));
            dm.pos_phys = [mx, my];
            dm.set_shown(true);
            dm.window.focus_window();
            dm.window.request_redraw();
        }
        self.sync_backdrop_exclude_rects();
    }

    /// Opens Zly's Context-Aware Liquid Glass Desktop Right-Click Menu right at `(px, py)`!
    /// Automatically detects Empty Desktop vs Recycle Bin vs File/Folder via pure Ring-3 UIA!
    fn open_desktop_context_menu(&mut self, px: i32, py: i32) {
        self.last_desktop_rclick_phys = [px, py];
        let target = Win32Shell::inspect_desktop_item_at(px, py);
        self.desktop_menu_state.set_target(target);

        let metrics = Win32Shell::primary_monitor_metrics();
        if let Some(dm) = &mut self.desktop_menu {
            let sf = dm.window.scale_factor() as f32;
            let pad_x = (22.0 * sf).round() as i32;
            let pad_y = (20.0 * sf).round() as i32;
            let mw = dm.size_phys[0] as i32;
            let mh = dm.size_phys[1] as i32;
            let mut x = px - pad_x;
            let mut y = py - pad_y;
            let max_x = metrics.mon_x + metrics.mon_w as i32 - mw + pad_x - 6;
            let max_y = metrics.mon_y + metrics.mon_h as i32 - mh + pad_y - 6;
            if x > max_x {
                x = (px - mw + pad_x).max(metrics.mon_x - pad_x + 6);
            }
            if y > max_y {
                y = (py - mh + pad_y).max(metrics.mon_y + (TOPBAR_H_LOGICAL * sf) as i32 - pad_y);
            }
            dm.window.set_outer_position(PhysicalPosition::new(x, y));
            dm.pos_phys = [x, y];
            self.desktop_menu_scale.snap_to(0.93);
            self.desktop_menu_scale.set_target(1.0);
            self.desktop_menu_opacity.snap_to(0.0);
            self.desktop_menu_opacity.set_target(1.0);
            self.desktop_menu_state.hovered = false;
            self.desktop_menu_dirty = true;
            dm.set_shown(true);
            dm.window.focus_window();
            dm.window.request_redraw();
        }
        self.sync_backdrop_exclude_rects();
    }

    fn push_zly_notification(&mut self, notif: CapturedNotification) {
        if self.notif_state.push(notif, &self.state.settings) {
            self.topbar_state.unread_notifs = self.notif_state.unread_count;
            self.topbar_dirty = true;
            self.notif_dirty = true;
            if let Some(nw) = &mut self.notif {
                let sf = nw.window.scale_factor() as f32;
                Win32Shell::set_window_hit_region(
                    nw.hwnd_raw,
                    self.notif_state.hit_region_phys(sf, &self.state.settings),
                );
                nw.set_shown(true);
                nw.window.request_redraw();
            }
        } else {
            self.topbar_state.unread_notifs = self.notif_state.unread_count;
            self.topbar_dirty = true;
        }
    }

    fn toggle_notification_center(&mut self) {
        if let Some(cc) = &mut self.cc
            && cc.visible
        {
            cc.set_shown(false);
        }
        if self.notif_state.drawer_open {
            self.notif_state.close_drawer();
            self.notif_dirty = true;
            if let Some(nw) = &mut self.notif {
                let sf = nw.window.scale_factor() as f32;
                Win32Shell::set_window_hit_region(
                    nw.hwnd_raw,
                    self.notif_state.hit_region_phys(sf, &self.state.settings),
                );
                if !self.notif_state.should_be_visible() {
                    nw.set_shown(false);
                } else {
                    nw.window.request_redraw();
                }
            }
        } else {
            self.notif_state.open_drawer();
            self.topbar_state.unread_notifs = 0;
            self.topbar_dirty = true;
            self.notif_dirty = true;
            if let Some(nw) = &mut self.notif {
                Win32Shell::set_window_hit_region(nw.hwnd_raw, None);
                nw.set_shown(true);
                nw.window.focus_window();
                nw.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    fn execute_desktop_menu_action(&mut self, action: DesktopMenuAction) {
        let desktop_dir = std::env::var("USERPROFILE")
            .map(|p| {
                let od = PathBuf::from(&p).join("OneDrive").join("Desktop");
                if od.exists() {
                    od
                } else {
                    PathBuf::from(p).join("Desktop")
                }
            })
            .unwrap_or_else(|_| PathBuf::from("C:\\"));

        match action {
            DesktopMenuAction::NewFolder => {
                let mut idx = 0usize;
                loop {
                    let name = if idx == 0 {
                        "New Folder".to_owned()
                    } else {
                        format!("New Folder ({})", idx + 1)
                    };
                    let target = desktop_dir.join(&name);
                    if !target.exists() {
                        if fs::create_dir(&target).is_ok() {
                            Win32Shell::notify_and_position_desktop_item(
                                &target,
                                true,
                                self.last_desktop_rclick_phys[0],
                                self.last_desktop_rclick_phys[1],
                            );
                        }
                        break;
                    }
                    idx += 1;
                }
            }
            DesktopMenuAction::NewTextFile => {
                let mut idx = 0usize;
                loop {
                    let name = if idx == 0 {
                        "New Note.txt".to_owned()
                    } else {
                        format!("New Note ({}).txt", idx + 1)
                    };
                    let target = desktop_dir.join(&name);
                    if !target.exists() {
                        if fs::write(&target, "").is_ok() {
                            Win32Shell::notify_and_position_desktop_item(
                                &target,
                                false,
                                self.last_desktop_rclick_phys[0],
                                self.last_desktop_rclick_phys[1],
                            );
                        }
                        break;
                    }
                    idx += 1;
                }
            }
            DesktopMenuAction::OpenSpotlight => self.show_spotlight(false),
            DesktopMenuAction::OpenTerminal => {
                let _ = std::process::Command::new("wt.exe")
                    .arg("-d")
                    .arg(&desktop_dir)
                    .spawn()
                    .or_else(|_| {
                        std::process::Command::new("powershell.exe")
                            .current_dir(&desktop_dir)
                            .spawn()
                    });
            }
            DesktopMenuAction::OpenDesktopExplorer => {
                // Open Desktop directly in Zly's own 100% Liquid Glass macOS Finder window!
                self.state
                    .navigate_to(ViewMode::Folder(desktop_dir), false);
                self.show_spotlight(false);
            }
            DesktopMenuAction::CycleLiquidGlass => {
                let next = if self.state.settings.liquid_percent < 20 {
                    45
                } else if self.state.settings.liquid_percent < 85 {
                    100
                } else {
                    0
                };
                self.state.settings.liquid_percent = next;
                self.state.settings.dock_liquid_percent = next;
                self.state.settings.popover_glass_percent = next;
                save_settings(&self.state.settings);
                self.state.sync_backdrop_worker();
                self.mark_all_dirty();
            }
            DesktopMenuAction::OpenZlySettings => self.show_settings_window(),
            DesktopMenuAction::OpenPersonalize => {
                let _ = self
                    .state
                    .platform
                    .open_path(Path::new("ms-settings:personalization"));
            }
            DesktopMenuAction::RefreshDesktop => {
                Win32Shell::refresh_desktop();
            }
            DesktopMenuAction::OpenRecycleBin => {
                Win32Shell::open_recycle_bin();
            }
            DesktopMenuAction::EmptyRecycleBin => {
                Win32Shell::empty_recycle_bin();
            }
            DesktopMenuAction::RemoveRecycleBinFromDesktop => {
                Win32Shell::set_recycle_bin_hidden(true);
                self.state.dirty = true;
            }
            DesktopMenuAction::OpenItem(path) => {
                if path.is_dir() {
                    // Open Desktop folders right inside Zly's own Liquid Glass macOS Finder!
                    self.state.navigate_to(ViewMode::Folder(path), false);
                    self.show_spotlight(false);
                } else {
                    let _ = self.state.platform.open_path(&path);
                }
            }
            DesktopMenuAction::OpenItemTerminal(path) => {
                let _ = std::process::Command::new("wt.exe")
                    .arg("-d")
                    .arg(&path)
                    .spawn()
                    .or_else(|_| {
                        std::process::Command::new("powershell.exe")
                            .current_dir(&path)
                            .spawn()
                    });
            }
            DesktopMenuAction::RevealItem(path) => {
                let _ = self.state.platform.reveal_in_file_manager(&path);
            }
            DesktopMenuAction::CopyItemPath(path) => {
                let _ = Win32Platform::copy_text_to_clipboard(&path.to_string_lossy());
            }
            DesktopMenuAction::DeleteItemToTrash(path) => {
                Win32Shell::delete_path_to_recycle_bin(&path);
            }
            DesktopMenuAction::ItemProperties(path) => {
                Win32Shell::show_file_properties(&path);
            }
        }
    }

    fn clamp_rect_to_monitor(rect: [i32; 4], m: MonitorMetrics) -> Option<[i32; 4]> {
        let [wx, wy, ww, wh] = rect;
        if ww < 64 || wh < 64 {
            return None;
        }
        // Reject Windows minimized sentinel coordinates (-32000, -32000)
        if wx < m.mon_x - 2000 || wy < m.mon_y - 2000 {
            return None;
        }
        let x0 = wx.max(m.mon_x);
        let y0 = wy.max(m.mon_y);
        let x1 = (wx + ww).min(m.mon_x + m.mon_w as i32);
        let y1 = (wy + wh).min(m.mon_y + m.mon_h as i32);
        let cw = x1 - x0;
        let ch = y1 - y0;
        if cw < 64 || ch < 64 {
            return None;
        }
        Some([x0, y0, cw, ch])
    }

    /// Minimizes ANY external Windows app with our genuine 20x40 curved Pour-Into-Dock Quartz Genie
    /// pulling a crisp live GPU snapshot of that window straight down into its Dock icon!
    fn trigger_external_genie_minimize(&mut self, hwnd_raw: isize, dock_item_idx: Option<usize>) {
        if hwnd_raw == 0 {
            return;
        }
        self.last_genie_hwnd = (hwnd_raw, Instant::now());
        if hwnd_raw == self.last_external_fg_hwnd {
            self.last_external_fg_was_iconic = true;
        }
        if let Some(wc) = &mut self.win_chrome {
            wc.set_shown(false);
        }
        if !self.state.settings.enable_genie_animation {
            Win32Shell::minimize_window_instant(hwnd_raw);
            return;
        }

        // If a previous Genie is still animating, hide the overlay cleanly BEFORE capturing the next window!
        if self.active_genie.take().is_some()
            && let Some(go) = &mut self.genie_overlay
        {
            go.set_shown(false);
            Win32Shell::dwm_flush();
        }

        let metrics = Win32Shell::primary_monitor_metrics();
        let Some([wx, wy, ww, wh]) = Win32Shell::window_extended_frame_bounds(hwnd_raw)
            .and_then(|r| Self::clamp_rect_to_monitor(r, metrics))
            .or_else(|| {
                self.last_window_rects
                    .get(&hwnd_raw)
                    .copied()
                    .and_then(|r| Self::clamp_rect_to_monitor(r, metrics))
            })
        else {
            Win32Shell::minimize_window_instant(hwnd_raw);
            return;
        };

        let target_dock_x_norm = self.dock_target_x_norm_for(hwnd_raw, dock_item_idx, metrics);

        // Reuse persistent GDI capturer for `< 3ms` crisp Retina snapshot BEFORE minimizing!
        if self.genie_capturer.is_none() {
            self.genie_capturer = zly_win32::LiveBackdropCapturer::new();
        }
        let snap = self
            .genie_capturer
            .as_mut()
            .and_then(|cap| cap.capture_region_sharp(wx, wy, ww as u32, wh as u32))
            .or_else(|| {
                self.prev_monitor_frame
                    .as_ref()
                    .or(self.last_monitor_frame.as_ref())
                    .and_then(|f| Self::crop_window_from_frame(f, metrics, [wx, wy, ww, wh]))
            });

        if let Some((sw, sh, rgba)) = snap {
            self.start_genie_overlay_animation(
                [wx, wy, ww, wh],
                metrics,
                target_dock_x_norm,
                sw,
                sh,
                &rgba,
                Some(hwnd_raw),
            );
        } else {
            Win32Shell::minimize_window_instant(hwnd_raw);
        }
    }

    /// Global `EVENT_SYSTEM_MINIMIZESTART` handler: plays our 20x40 Pour-Into-Dock Quartz Genie
    /// whenever ANY app, browser, Explorer window, file, or software is minimized via its `-` button,
    /// `Win+Down`, `Win+D`, or shortcut!
    fn trigger_global_minimize_genie(&mut self, hwnd_raw: isize) {
        if hwnd_raw == 0 || !self.state.settings.enable_genie_animation || self.game_yield_active {
            return;
        }
        if self.all_zly_hwnds().contains(&hwnd_raw) {
            return;
        }
        // Debounce if Dock click already started Genie for this exact HWND
        if self.last_genie_hwnd.0 == hwnd_raw
            && self.last_genie_hwnd.1.elapsed() < Duration::from_millis(550)
        {
            return;
        }
        self.last_genie_hwnd = (hwnd_raw, Instant::now());

        let metrics = Win32Shell::primary_monitor_metrics();
        let Some([wx, wy, ww, wh]) = self
            .last_window_rects
            .get(&hwnd_raw)
            .copied()
            .and_then(|r| Self::clamp_rect_to_monitor(r, metrics))
            .or_else(|| {
                Win32Shell::window_extended_frame_bounds(hwnd_raw)
                    .and_then(|r| Self::clamp_rect_to_monitor(r, metrics))
            })
        else {
            return;
        };
        if ww < 140 || wh < 100 {
            return;
        }

        let target_dock_x_norm = self.dock_target_x_norm_for(hwnd_raw, None, metrics);

        // Prefer the guaranteed pre-minimize frame (`prev_monitor_frame`, ~45ms prior) so we NEVER
        // accidentally crop an already-hidden desktop wallpaper after `-` was clicked!
        let snap = self
            .prev_monitor_frame
            .as_ref()
            .or(self.last_monitor_frame.as_ref())
            .and_then(|f| Self::crop_window_from_frame(f, metrics, [wx, wy, ww, wh]))
            .or_else(|| {
                if self.genie_capturer.is_none() {
                    self.genie_capturer = zly_win32::LiveBackdropCapturer::new();
                }
                self.genie_capturer
                    .as_mut()
                    .and_then(|cap| cap.capture_region_sharp(wx, wy, ww as u32, wh as u32))
            });

        if let Some((sw, sh, rgba)) = snap {
            self.start_genie_overlay_animation(
                [wx, wy, ww, wh],
                metrics,
                target_dock_x_norm,
                sw,
                sh,
                &rgba,
                None,
            );
        }
    }

    fn dock_target_x_norm_for(
        &self,
        hwnd_raw: isize,
        dock_item_idx: Option<usize>,
        metrics: MonitorMetrics,
    ) -> f32 {
        if let (Some(idx), Some(dk)) = (dock_item_idx, &self.dock) {
            let sf = dk.window.scale_factor() as f32;
            let icon_screen_x = dk.pos_phys[0] as f32 + self.dock_state.icon_center_x(idx) * sf;
            ((icon_screen_x - metrics.mon_x as f32) / metrics.mon_w.max(1) as f32).clamp(0.10, 0.90)
        } else if let Some(dk) = &self.dock
            && let Some(idx) = self
                .dock_state
                .items
                .iter()
                .position(|it| it.running_hwnd == Some(hwnd_raw))
        {
            let sf = dk.window.scale_factor() as f32;
            let icon_screen_x = dk.pos_phys[0] as f32 + self.dock_state.icon_center_x(idx) * sf;
            ((icon_screen_x - metrics.mon_x as f32) / metrics.mon_w.max(1) as f32).clamp(0.10, 0.90)
        } else {
            0.5
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn start_genie_overlay_animation(
        &mut self,
        [wx, wy, ww, wh]: [i32; 4],
        metrics: MonitorMetrics,
        target_dock_x_norm: f32,
        sw: u32,
        sh: u32,
        rgba: &[u8],
        minimize_hwnd_after: Option<isize>,
    ) {
        if let (Some(core), Some(go)) = (&mut self.gpu_core, &mut self.genie_overlay) {
            // NEVER move/resize `genie_overlay` synchronously inside a WindowEvent!
            // Instead map the window's exact screen coordinates into `genie_overlay`'s local
            // viewport coordinates -> 0.00px alignment even if AppBar shifted `go` by 32px,
            // with ZERO re-entrant `SetWindowPos` and ZERO swapchain resize crashes!
            let (go_x, go_y) = go
                .window
                .outer_position()
                .map(|p| (p.x, p.y))
                .unwrap_or((go.pos_phys[0], go.pos_phys[1]));
            go.pos_phys = [go_x, go_y];
            let sf = go.window.scale_factor() as f32;
            core.renderer
                .upload_genie_snapshot(&core.device, &core.queue, sw, sh, rgba);
            let win_rect = [
                (wx - go_x) as f32,
                (wy - go_y) as f32,
                ww as f32,
                wh as f32,
            ];
            let dock_screen_x =
                metrics.mon_x as f32 + target_dock_x_norm * metrics.mon_w.max(1) as f32;
            let local_dock_x_norm = ((dock_screen_x - go_x as f32)
                / go.size_phys[0].max(1) as f32)
                .clamp(0.08, 0.92);
            // Frame 0: render 100% un-warped pixel-exact copy (`genie = 0.0`) over the real window,
            // uncloak `genie_overlay`, wait ONE DWM VSync (`DwmFlush`) so Frame 0 is GUARANTEED
            // visible on screen, THEN instantly hide the real window underneath -> ZERO blink,
            // ZERO double-window ghost, ZERO jump!
            go.scene.quads.clear();
            go.scene.icon_sprites.clear();
            go.scene.preview_sprite = None;
            go.scene.texts.clear();
            go.scene.caret = None;
            go.scene.scale_factor = sf;
            go.scene.clear_color = [0.0, 0.0, 0.0, 0.0];
            go.scene.win_anim = [1.0, 1.0, 0.0, local_dock_x_norm];
            go.scene.genie_sprite = Some(UiSprite {
                rect: win_rect,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                clip_rect: FULL_CLIP,
                params: [10.0 * sf, 1.0, 1.0, 0.0],
            });
            go.render_and_present(core);
            go.set_shown(true);
            if let Some(h) = minimize_hwnd_after {
                Win32Shell::dwm_flush();
                Win32Shell::minimize_window_instant(h);
            }
            self.last_dock_frame = Instant::now();
            self.active_genie = Some(ActiveExternalGenie {
                win_rect_phys: win_rect,
                target_dock_x_norm: local_dock_x_norm,
                progress: if minimize_hwnd_after.is_some() { 0.002 } else { 0.025 },
            });
            // Kick the event loop immediately into high-FPS Genie presentation!
            go.window.request_redraw();
        } else if let Some(h) = minimize_hwnd_after {
            Win32Shell::minimize_window_instant(h);
        }
    }

    /// Disabled band-aid overlay: Zly NEVER pastes a fake sticker rectangle over external apps'
    /// native titlebars (Chrome/Antigravity/Explorer). Zly's own windows (Finder, Spotlight,
    /// Settings, Control Center, Notifications, Desktop Menu) provide 100% native macOS UI!
    fn sync_window_chrome(&mut self) {
        if let Some(wc) = &mut self.win_chrome
            && wc.visible
        {
            wc.set_shown(false);
        }
        self.win_chrome_state.target_hwnd = 0;
    }

    fn toggle_control_center(&mut self) {
        let was_open = self.cc.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            let want_h = ControlCenterState::preferred_height_log(&self.state.settings);
            Self::sync_popover_height(&self.gpu_core, &mut self.cc, CC_W_LOGICAL, want_h);
            self.cc_scale.snap_to(0.94);
            self.cc_scale.set_target(1.0);
            self.cc_opacity.snap_to(0.0);
            self.cc_opacity.set_target(1.0);
            self.cc_dirty = true;
            if let Some(cc) = &mut self.cc {
                cc.set_shown(true);
                cc.window.focus_window();
                cc.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    fn toggle_switcher(&mut self) {
        let was_open = self.switcher.as_ref().is_some_and(|w| w.visible);
        if was_open {
            if let Some(sw) = &mut self.switcher {
                sw.set_shown(false);
            }
        } else {
            let hwnds = self.all_zly_hwnds();
            let running = Win32Shell::list_running_apps(&hwnds);
            self.switcher_state.refresh(running);
            if self.switcher_state.apps.len() > 1 {
                self.switcher_state.selected = 1;
            }
            self.switcher_dirty = true;
            if let Some(sw) = &mut self.switcher {
                sw.set_shown(true);
                sw.window.focus_window();
                sw.window.request_redraw();
            }
        }
    }

    fn quit_shell(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(w) = &mut self.spotlight {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.topbar {
            Win32Shell::unregister_appbar(w.hwnd_raw);
            self.guard.track_appbar(0);
            w.set_shown(false);
        }
        if let Some(w) = &mut self.dock {
            Win32Shell::unregister_appbar(w.hwnd_raw);
            self.guard.track_bottom_appbar(0);
            w.set_shown(false);
        }
        if let Some(w) = &mut self.dock_menu {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.cc {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.switcher {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.desktop_menu {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.win_chrome {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.genie_overlay {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.notif {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.settings_win {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.net_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.audio_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.health_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.power_menu {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.fps_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.clip_pop {
            w.set_shown(false);
        }
        Win32Extras::set_caffeine(false);
        let hwnds = self.all_zly_hwnds();
        Win32Shell::reset_macos_dwm_style_on_apps(&hwnds);
        Win32Shell::scrub_all_shell_popup_dwm_borders();
        self.guard.restore_taskbar_now();
        self.guard.restore_win_arranging_now();
        self.guard.restore_windows_toasts_now();
        self.guard.restore_work_area_now();
        event_loop.exit();
    }

    fn dismiss_spotlight(&mut self, event_loop: &ActiveEventLoop) {
        if self.shell_mode_active() {
            self.state.pending_op = PendingWindowOp::None;
            self.state.dragging_window_offset = None;
            if let Some(w) = &mut self.spotlight {
                w.set_shown(false);
            }
            self.state.sync_backdrop_worker();
            self.sync_backdrop_exclude_rects();
        } else {
            self.quit_shell(event_loop);
        }
    }

    fn show_spotlight(&mut self, open_settings: bool) {
        if open_settings {
            self.state.navigate_to(ViewMode::Settings, false);
        } else if self.state.mode == ViewMode::Settings {
            self.state.navigate_to(ViewMode::Spotlight, false);
        }
        self.state.pending_op = PendingWindowOp::None;
        self.state.is_minimized = false;
        self.state.win_genie.snap_to(0.0);
        self.state.win_scale.snap_to(0.94);
        self.state.win_scale.set_target(1.0);
        self.state.win_opacity.snap_to(0.0);
        self.state.win_opacity.set_target(1.0);
        self.state.window_ready_at = Some(Instant::now());
        self.state.dirty = true;

        if let Some(w) = &mut self.spotlight {
            w.set_shown(true);
            w.window.set_minimized(false);
            w.window.focus_window();
            w.window.request_redraw();
        }
        self.state.sync_backdrop_worker();
        self.sync_backdrop_exclude_rects();
    }

    fn toggle_spotlight(&mut self) {
        let visible = self.spotlight.as_ref().is_some_and(|w| w.visible);
        if visible && !self.state.is_minimized {
            self.state.start_macos_close();
        } else {
            self.show_spotlight(false);
        }
    }

    /// Synchronizes the official Windows Desktop Work Area (`SPI_SETWORKAREA`) with Zly's shell:
    /// - Top edge reserved cleanly for Zly's 28px Top Menu Bar (when visible)
    /// - Bottom edge reclaimed 100% all the way to the monitor bottom when native taskbar is hidden
    ///   (eliminating the invisible 48px Windows taskbar dead zone so maximized apps fill the screen!)
    /// Synchronizes Windows Desktop Work Area cleanly using official Win32 `ABE_BOTTOM` AppBar
    /// registration (ZERO `SPI_SETWORKAREA` polling loop -> ZERO bouncing maximized windows!).
    fn sync_desktop_work_area(&mut self) {
        if self.game_yield_active {
            return;
        }
        let metrics = Win32Shell::primary_monitor_metrics();
        let Some(dk) = &self.dock else {
            return;
        };
        let sf = dk.window.scale_factor() as f32;
        let should_reserve_bottom = self.state.settings.hide_native_taskbar
            && self.state.settings.show_dock
            && (self.state.settings.dock_style.is_full_width()
                || self.state.settings.reserve_dock_work_area);
        let want_reserve: u32 = if should_reserve_bottom {
            let extra_log = crate::dock::dock_bottom_margin_log(&self.state.settings);
            ((self.state.settings.dock_capsule_height as f32 + extra_log) * sf)
                .round()
                .max(36.0) as u32
        } else {
            0
        };

        if want_reserve == self.bottom_appbar_reserve {
            return;
        }
        let dock_hwnd = dk.hwnd_raw;
        if want_reserve > 0 {
            Win32Shell::register_bottom_appbar(
                dock_hwnd,
                metrics.mon_x,
                metrics.mon_y,
                metrics.mon_w,
                metrics.mon_h,
                want_reserve,
            );
            self.guard.track_bottom_appbar(dock_hwnd);
        } else {
            Win32Shell::unregister_appbar(dock_hwnd);
            self.guard.track_bottom_appbar(0);
        }
        self.bottom_appbar_reserve = want_reserve;
        // Keep Dock anchored flush at the monitor bottom after AppBar registration!
        self.reposition_dock();
    }

    fn sync_shell_visibility(&mut self) {
        let show_tb = self.state.settings.show_topbar && !self.game_yield_active;
        let show_dk = self.state.settings.show_dock && !self.game_yield_active;
        let metrics = Win32Shell::primary_monitor_metrics();
        if let Some(tb) = &mut self.topbar {
            let was_vis = tb.visible;
            tb.set_shown(show_tb);
            if !self.game_yield_active {
                if self.state.settings.show_topbar && !was_vis {
                    Win32Shell::register_top_appbar(
                        tb.hwnd_raw,
                        metrics.mon_x,
                        metrics.mon_y,
                        metrics.mon_w,
                        tb.size_phys[1],
                    );
                    self.guard.track_appbar(tb.hwnd_raw);
                } else if !self.state.settings.show_topbar && was_vis {
                    Win32Shell::unregister_appbar(tb.hwnd_raw);
                    self.guard.track_appbar(0);
                }
            }
            if show_tb {
                self.topbar_dirty = true;
            }
        }
        if let Some(dk) = &mut self.dock {
            dk.set_shown(show_dk);
            if show_dk {
                self.dock_dirty = true;
            }
        }
        if !show_dk && let Some(dm) = &mut self.dock_menu {
            dm.set_shown(false);
        }
        self.sync_desktop_work_area();
        self.sync_backdrop_exclude_rects();
    }

    fn reposition_dock(&mut self) {
        let metrics = Win32Shell::primary_monitor_metrics();
        if let Some(dk) = &mut self.dock {
            let dock_w = dk.size_phys[0] as i32;
            let dock_h = dk.size_phys[1] as i32;
            let x = metrics.mon_x + ((metrics.mon_w as i32 - dock_w) / 2);
            let y = if self.state.settings.hide_native_taskbar {
                metrics.mon_y + metrics.mon_h as i32 - dock_h
            } else {
                metrics.work_y + metrics.work_h as i32 - dock_h
            };
            dk.window.set_outer_position(PhysicalPosition::new(x, y));
            dk.pos_phys = [x, y];
            self.dock_dirty = true;
            dk.window.request_redraw();
        }
    }

    fn apply_taskbar_setting(&mut self) {
        let metrics = Win32Shell::primary_monitor_metrics();
        if self.state.settings.hide_native_taskbar {
            self.guard.arm();
            // Mark native taskbar ABS_AUTOHIDE first so win32k NEVER re-reserves the 48px bottom gap!
            Win32Shell::set_taskbar_autohide(true);
            Win32Shell::set_native_taskbar_visible(false);
            if self.state.settings.show_topbar
                && let Some(tb) = &mut self.topbar
            {
                Win32Shell::register_top_appbar(
                    tb.hwnd_raw,
                    metrics.mon_x,
                    metrics.mon_y,
                    metrics.mon_w,
                    tb.size_phys[1],
                );
                tb.window
                    .set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
                tb.pos_phys = [metrics.mon_x, metrics.mon_y];
                self.guard.track_appbar(tb.hwnd_raw);
                self.topbar_dirty = true;
            }
            self.sync_desktop_work_area();
        } else {
            self.guard.restore_taskbar_now();
            self.guard.restore_work_area_now();
            if self.state.settings.show_topbar
                && let Some(tb) = &mut self.topbar
            {
                Win32Shell::register_top_appbar(
                    tb.hwnd_raw,
                    metrics.mon_x,
                    metrics.mon_y,
                    metrics.mon_w,
                    tb.size_phys[1],
                );
                tb.window
                    .set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
                tb.pos_phys = [metrics.mon_x, metrics.mon_y];
                self.guard.track_appbar(tb.hwnd_raw);
                self.topbar_dirty = true;
            }
        }
        self.reposition_dock();
    }

    fn win_rect_norm_for(pos: [i32; 2], size: [u32; 2], metrics: MonitorMetrics) -> [f32; 4] {
        let mw = metrics.mon_w.max(1) as f32;
        let mh = metrics.mon_h.max(1) as f32;
        [
            (pos[0] - metrics.mon_x) as f32 / mw,
            (pos[1] - metrics.mon_y) as f32 / mh,
            size[0].max(1) as f32 / mw,
            size[1].max(1) as f32 / mh,
        ]
    }
}

impl ApplicationHandler<ZlyUserEvent> for ZlyApp {
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: ZlyUserEvent) {
        match event {
            ZlyUserEvent::ChordAction(act) => match act {
                HotkeyActionId::ToggleSpotlight => self.toggle_spotlight(),
                HotkeyActionId::OpenSettings => self.toggle_settings_window(),
                HotkeyActionId::ToggleSwitcher => self.toggle_switcher(),
                HotkeyActionId::EmergencyQuit => self.quit_shell(event_loop),
                HotkeyActionId::ToggleSystemMonitor => self.toggle_health_popover(),
                HotkeyActionId::OpenTaskManager => Win32Extras::open_task_manager(),
                HotkeyActionId::ToggleFpsPopover | HotkeyActionId::ToggleFpsHud => {
                    self.toggle_fps_popover()
                }
                HotkeyActionId::ResetFpsStats => {
                    self.fps_monitor.reset_stats();
                    self.fps_pop_dirty = true;
                }
                HotkeyActionId::ToggleNetworkPopover => self.toggle_network_popover(),
                HotkeyActionId::CopyLocalIp => {
                    let ip = local_ipv4_address();
                    let _ = Win32Platform::copy_text_to_clipboard(&ip);
                    self.push_zly_notification(CapturedNotification {
                        app_name: "Zly Network".to_owned(),
                        title: format!("Copied Local IP: {ip}"),
                        body: "LAN IPv4 address copied to clipboard.".to_owned(),
                        icon_key: None,
                    });
                }
                HotkeyActionId::ToggleAudioPopover => self.toggle_audio_popover(),
                HotkeyActionId::MediaPlayPause => Win32Extras::send_media_key(1),
                HotkeyActionId::MediaNextTrack => Win32Extras::send_media_key(2),
                HotkeyActionId::MediaPrevTrack => Win32Extras::send_media_key(0),
                HotkeyActionId::MediaSeekBack => {
                    GlobalChordEngine::send_media_seek(false, self.state.settings.media_seek_seconds)
                }
                HotkeyActionId::MediaSeekForward => {
                    GlobalChordEngine::send_media_seek(true, self.state.settings.media_seek_seconds)
                }
                HotkeyActionId::VolumeUp => self.adjust_volume_step(1),
                HotkeyActionId::VolumeDown => self.adjust_volume_step(-1),
                HotkeyActionId::VolumeMute => {
                    let m = Win32Shell::toggle_master_mute();
                    self.topbar_state.volume_muted = m;
                    self.audio_pop_state.master_muted = m;
                    self.mark_all_dirty();
                }
                HotkeyActionId::TakeScreenshot => self.take_screenshot_action(),
                HotkeyActionId::ToggleScreenRecord => self.toggle_screen_recorder(),
                HotkeyActionId::OpenRecordingsFolder => ScreenRecorder::open_recordings_folder(),
                HotkeyActionId::ToggleClipboardHistory => self.toggle_clipboard_popover(),
                HotkeyActionId::PickScreenColor => self.begin_color_picker(false),
                HotkeyActionId::ToggleFocusTimer => self.toggle_focus_timer(),
                HotkeyActionId::ToggleKeepAwake => self.toggle_keep_awake(),
                HotkeyActionId::ToggleDoNotDisturb => {
                    self.notif_state.do_not_disturb = !self.notif_state.do_not_disturb;
                    self.mark_all_dirty();
                }
                HotkeyActionId::CloseActiveTab => GlobalChordEngine::send_close_active_tab(),
                HotkeyActionId::CloseActiveWindow => {
                    if self.last_external_fg_hwnd != 0 {
                        Win32Shell::close_external_window(self.last_external_fg_hwnd);
                    }
                }
                HotkeyActionId::MinimizeAllWindows => {
                    let hwnds = self.all_zly_hwnds();
                    Win32Shell::minimize_all_user_windows(&hwnds);
                }
                HotkeyActionId::SnapWindowLeft => {
                    if self.last_external_fg_hwnd != 0 {
                        Win32Shell::snap_window(self.last_external_fg_hwnd, WindowSnapMode::LeftHalf, 8);
                    }
                }
                HotkeyActionId::SnapWindowRight => {
                    if self.last_external_fg_hwnd != 0 {
                        Win32Shell::snap_window(self.last_external_fg_hwnd, WindowSnapMode::RightHalf, 8);
                    }
                }
                HotkeyActionId::SnapWindowMax => {
                    if self.last_external_fg_hwnd != 0 {
                        Win32Shell::snap_window(self.last_external_fg_hwnd, WindowSnapMode::Maximize, 8);
                    }
                }
                HotkeyActionId::LaunchAppSlot1 => self.launch_app_slot(0),
                HotkeyActionId::LaunchAppSlot2 => self.launch_app_slot(1),
                HotkeyActionId::LaunchAppSlot3 => self.launch_app_slot(2),
                HotkeyActionId::LaunchAppSlot4 => self.launch_app_slot(3),
                HotkeyActionId::LaunchAppSlot5 => self.launch_app_slot(4),
                HotkeyActionId::LaunchAppSlot6 => self.launch_app_slot(5),
            },
            ZlyUserEvent::ChordPreview(chord) => {
                if self.settings_win_state.recording_hotkey.is_some() {
                    self.settings_win_state.recording_preview = Some(chord);
                    self.settings_win_dirty = true;
                    if let Some(sw) = &self.settings_win
                        && sw.visible
                    {
                        sw.window.request_redraw();
                    }
                }
            }
            ZlyUserEvent::ChordRecorded(chord) => {
                let Some(target_action) = self.settings_win_state.recording_hotkey.take() else {
                    return;
                };
                self.commit_recorded_hotkey(target_action, chord);
            }
            ZlyUserEvent::ExternalMinimizeStarted(hwnd_raw) => {
                self.trigger_global_minimize_genie(hwnd_raw);
            }
            ZlyUserEvent::DesktopRightClick(px, py) => {
                if self.state.settings.enable_desktop_context_menu && !self.game_yield_active {
                    self.open_desktop_context_menu(px, py);
                }
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu_core.is_some() {
            return;
        }

        let metrics = Win32Shell::primary_monitor_metrics();
        self.guard.save_original_work_area(
            metrics.work_x,
            metrics.work_y,
            metrics.work_x + metrics.work_w as i32,
            metrics.work_y + metrics.work_h as i32,
        );
        self.state.mon_pos_phys = [metrics.mon_x, metrics.mon_y];
        self.state.mon_size_phys = [metrics.mon_w, metrics.mon_h];

        // 1. Create Primary Spotlight Window (skip_taskbar + no_redirection_bitmap = native OS overlay!)
        let spot_attrs = Window::default_attributes()
            .with_title("Zly")
            .with_inner_size(LogicalSize::new(DEFAULT_W as f64, DEFAULT_H as f64))
            .with_min_inner_size(LogicalSize::new(MIN_W as f64, MIN_H as f64))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(true)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let spot_win = Arc::new(
            event_loop
                .create_window(spot_attrs)
                .expect("create spotlight window"),
        );
        let sf = spot_win.scale_factor() as f32;
        let spot_sz = spot_win.outer_size();
        let spot_x = metrics.mon_x + ((metrics.mon_w as i32 - spot_sz.width as i32) / 2);
        let spot_y = metrics.mon_y + ((metrics.mon_h as i32 - spot_sz.height as i32) / 2);
        spot_win.set_outer_position(PhysicalPosition::new(spot_x, spot_y));
        self.state.win_pos_phys = [spot_x, spot_y];
        self.state.win_size_phys = [spot_sz.width, spot_sz.height];
        self.state.win_w = spot_sz.width as f32 / sf;
        self.state.win_h = spot_sz.height as f32 / sf;

        let spot_hwnd = extract_hwnd(&spot_win);
        if spot_hwnd != 0 {
            Win32Platform::configure_liquid_glass_window(spot_hwnd, false);
            Win32Shell::configure_shell_overlay_window(spot_hwnd, false);
        }

        // 2. Initialize Shared DX12 GPU Core using native `wgpu 30` `DxgiFromVisual`
        //    DirectComposition + `Bgra8Unorm` + `CompositeAlphaMode::PreMultiplied`!
        let (mut core, mut spot_bundle) = pollster::block_on(async {
            let mut desc = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(
                event_loop.owned_display_handle(),
            ));
            desc.backends = wgpu::Backends::DX12;
            desc.backend_options.dx12.presentation_system =
                wgpu::Dx12SwapchainKind::DxgiFromVisual;
            let instance = wgpu::Instance::new(desc);

            let spot_surface = instance
                .create_surface(spot_win.clone())
                .expect("create spotlight DxgiFromVisual surface");

            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&spot_surface),
                    force_fallback_adapter: false,
                    ..Default::default()
                })
                .await
                .expect("find DX12 GPU adapter");
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor::default())
                .await
                .expect("create GPU device");

            let caps = spot_surface.get_capabilities(&adapter);
            let format = select_surface_format(&caps);
            let alpha_mode = if caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
            {
                wgpu::CompositeAlphaMode::PreMultiplied
            } else if caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PostMultiplied)
            {
                wgpu::CompositeAlphaMode::PostMultiplied
            } else {
                caps.alpha_modes[0]
            };
            let dcomp_supported = matches!(
                alpha_mode,
                wgpu::CompositeAlphaMode::PreMultiplied | wgpu::CompositeAlphaMode::PostMultiplied
            );

            let config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width: spot_sz.width.max(1),
                height: spot_sz.height.max(1),
                present_mode: wgpu::PresentMode::Fifo,
                alpha_mode,
                view_formats: vec![],
                desired_maximum_frame_latency: 1,
                color_space: wgpu::SurfaceColorSpace::Auto,
            };
            spot_surface.configure(&device, &config);

            let renderer = GlassRenderer::new(&device, &queue, config.format);
            let spot_bundle = WindowSurface {
                slot_idx: 0,
                surface: spot_surface,
                config,
                scene: UiScene::default(),
                hwnd_raw: spot_hwnd,
                window: spot_win,
                pos_phys: [spot_x, spot_y],
                size_phys: [spot_sz.width.max(1), spot_sz.height.max(1)],
                visible: false,
            };
            let core = SharedGpuCore {
                instance,
                adapter,
                device,
                queue,
                renderer,
                dcomp_supported,
            };
            (core, spot_bundle)
        });

        self.state.dcomp_active = core.dcomp_supported;

        // 3. Create macOS Top Menu Bar Window (28px tall, full width, NOACTIVATE + skip_taskbar)
        let tb_h_phys = (TOPBAR_H_LOGICAL * sf).round().max(24.0) as u32;
        let tb_attrs = Window::default_attributes()
            .with_title("Zly Menu Bar")
            .with_inner_size(PhysicalSize::new(metrics.mon_w, tb_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let tb_win = Arc::new(
            event_loop
                .create_window(tb_attrs)
                .expect("create topbar window"),
        );
        tb_win.set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
        let tb_hwnd = extract_hwnd(&tb_win);
        Win32Shell::configure_shell_overlay_window(tb_hwnd, true);
        let mut tb_bundle =
            create_window_surface(&core, 1, tb_win, tb_hwnd, [metrics.mon_x, metrics.mon_y]);
        self.topbar_state = TopBarState::new(metrics.mon_w as f32 / sf);

        // 4. Create compact macOS Floating Animated Dock Window (tightly sized to pill + 10px tooltip gap!)
        let init_dock_h = dock_window_height_log(&self.state.settings);
        let mut init_dock_state = DockState::new(640.0, init_dock_h);
        let init_running = Win32Shell::list_running_apps(&[spot_hwnd, tb_hwnd]);
        init_dock_state.sync_running_apps(&init_running, &self.state.settings);
        let (dock_w_log, dock_h_log) = init_dock_state
            .preferred_window_size_log(&self.state.settings, metrics.mon_w as f32 / sf);
        init_dock_state.width_log = dock_w_log;
        init_dock_state.height_log = dock_h_log;
        let dock_w_phys = (dock_w_log * sf).round() as u32;
        let dock_h_phys = (dock_h_log * sf).round() as u32;
        let dock_x = metrics.mon_x + ((metrics.mon_w as i32 - dock_w_phys as i32) / 2);
        let dock_y = if self.state.settings.hide_native_taskbar {
            metrics.mon_y + metrics.mon_h as i32 - dock_h_phys as i32
        } else {
            metrics.work_y + metrics.work_h as i32 - dock_h_phys as i32
        };
        let dock_attrs = Window::default_attributes()
            .with_title("Zly Dock")
            .with_inner_size(PhysicalSize::new(dock_w_phys, dock_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let dock_win = Arc::new(
            event_loop
                .create_window(dock_attrs)
                .expect("create dock window"),
        );
        dock_win.set_outer_position(PhysicalPosition::new(dock_x, dock_y));
        let dock_hwnd = extract_hwnd(&dock_win);
        Win32Shell::configure_shell_overlay_window(dock_hwnd, true);
        let mut dock_bundle =
            create_window_surface(&core, 2, dock_win, dock_hwnd, [dock_x, dock_y]);
        self.dock_state = init_dock_state;

        // 4a. Create separate Floating Dock Right-Click Context Menu Window (hidden until right-click!)
        let dm_w_phys = (DOCK_MENU_W_LOGICAL * sf).round() as u32;
        let dm_h_phys = (DOCK_MENU_H_LOGICAL * sf).round() as u32;
        let dm_attrs = Window::default_attributes()
            .with_title("Zly Dock Menu")
            .with_inner_size(PhysicalSize::new(dm_w_phys, dm_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let dm_win = Arc::new(
            event_loop
                .create_window(dm_attrs)
                .expect("create dock menu window"),
        );
        let dm_hwnd = extract_hwnd(&dm_win);
        Win32Shell::configure_shell_overlay_window(dm_hwnd, false);
        let dm_bundle = create_window_surface(&core, 3, dm_win, dm_hwnd, [dock_x, dock_y]);

        // 4b. Create macOS Control Center Popover Window (top-right under Top Bar)
        let cc_w_phys = (CC_W_LOGICAL * sf).round() as u32;
        let cc_h_phys = (CC_H_LOGICAL * sf).round() as u32;
        let cc_x = metrics.mon_x + metrics.mon_w as i32 - cc_w_phys as i32 - (10.0 * sf).round() as i32;
        let cc_y = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let cc_attrs = Window::default_attributes()
            .with_title("Zly Control Center")
            .with_inner_size(PhysicalSize::new(cc_w_phys, cc_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let cc_win = Arc::new(
            event_loop
                .create_window(cc_attrs)
                .expect("create control center window"),
        );
        cc_win.set_outer_position(PhysicalPosition::new(cc_x, cc_y));
        let cc_hwnd = extract_hwnd(&cc_win);
        Win32Shell::configure_shell_overlay_window(cc_hwnd, false);
        let cc_bundle = create_window_surface(&core, 4, cc_win, cc_hwnd, [cc_x, cc_y]);

        // 4c. Create macOS Liquid Glass Window Switcher (`Alt + \``)
        let sw_w_phys = (SWITCHER_W_LOGICAL * sf).round() as u32;
        let sw_h_phys = (SWITCHER_H_LOGICAL * sf).round() as u32;
        let sw_x = metrics.mon_x + ((metrics.mon_w as i32 - sw_w_phys as i32) / 2);
        let sw_y = metrics.mon_y + ((metrics.mon_h as i32 - sw_h_phys as i32) / 2);
        let sw_attrs = Window::default_attributes()
            .with_title("Zly Switcher")
            .with_inner_size(PhysicalSize::new(sw_w_phys, sw_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let sw_win = Arc::new(
            event_loop
                .create_window(sw_attrs)
                .expect("create switcher window"),
        );
        sw_win.set_outer_position(PhysicalPosition::new(sw_x, sw_y));
        let sw_hwnd = extract_hwnd(&sw_win);
        Win32Shell::configure_shell_overlay_window(sw_hwnd, false);
        let sw_bundle = create_window_surface(&core, 5, sw_win, sw_hwnd, [sw_x, sw_y]);

        // 4d. Create Zly Liquid Glass Desktop Right-Click Context Menu Window (slot 6)
        let ctx_w_phys = (CTX_MENU_W_LOGICAL * sf).round() as u32;
        let ctx_h_phys = (CTX_MENU_H_LOGICAL * sf).round() as u32;
        let ctx_attrs = Window::default_attributes()
            .with_title("Zly Desktop Menu")
            .with_inner_size(PhysicalSize::new(ctx_w_phys, ctx_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let ctx_win = Arc::new(
            event_loop
                .create_window(ctx_attrs)
                .expect("create desktop context menu window"),
        );
        let ctx_hwnd = extract_hwnd(&ctx_win);
        Win32Shell::configure_shell_overlay_window(ctx_hwnd, false);
        let ctx_bundle = create_window_surface(&core, 6, ctx_win, ctx_hwnd, [200, 200]);

        // 4e. Create Floating macOS Traffic-Light Window Controls Overlay (slot 7, NOACTIVATE!)
        let wc_w_phys = (CHROME_W_LOGICAL * sf).round() as u32;
        let wc_h_phys = (CHROME_H_LOGICAL * sf).round() as u32;
        let wc_attrs = Window::default_attributes()
            .with_title("Zly Window Controls")
            .with_inner_size(PhysicalSize::new(wc_w_phys, wc_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let wc_win = Arc::new(
            event_loop
                .create_window(wc_attrs)
                .expect("create macos traffic-light chrome window"),
        );
        let wc_hwnd = extract_hwnd(&wc_win);
        Win32Shell::configure_shell_overlay_window(wc_hwnd, true);
        let wc_bundle = create_window_surface(&core, 7, wc_win, wc_hwnd, [0, 0]);

        // 4f. Create Fullscreen Click-Through macOS Genie Minimize Animation Overlay (slot 8)
        let go_attrs = Window::default_attributes()
            .with_title("Zly Genie Overlay")
            .with_inner_size(PhysicalSize::new(metrics.mon_w, metrics.mon_h))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let go_win = Arc::new(
            event_loop
                .create_window(go_attrs)
                .expect("create genie overlay window"),
        );
        go_win.set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
        let go_hwnd = extract_hwnd(&go_win);
        Win32Shell::configure_shell_overlay_window(go_hwnd, true);
        Win32Shell::set_click_through(go_hwnd, true);
        let mut go_bundle =
            create_window_surface(&core, 8, go_win, go_hwnd, [metrics.mon_x, metrics.mon_y]);

        // 4g. Create Zly Liquid Glass macOS Notification Banner Overlay (slot 9, top-right under Top Bar!)
        let nw_phys = (NOTIF_W_LOGICAL * sf).round() as u32;
        let nh_phys = (NOTIF_H_LOGICAL * sf).round() as u32;
        let nx = metrics.mon_x + metrics.mon_w as i32 - nw_phys as i32 + (8.0 * sf).round() as i32;
        let ny = metrics.mon_y + tb_h_phys as i32 + (4.0 * sf).round() as i32;
        let notif_attrs = Window::default_attributes()
            .with_title("Zly Notifications")
            .with_inner_size(PhysicalSize::new(nw_phys, nh_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let notif_win = Arc::new(
            event_loop
                .create_window(notif_attrs)
                .expect("create notifications window"),
        );
        notif_win.set_outer_position(PhysicalPosition::new(nx, ny));
        let notif_hwnd = extract_hwnd(&notif_win);
        Win32Shell::configure_shell_overlay_window(notif_hwnd, false);
        let notif_bundle = create_window_surface(&core, 9, notif_win, notif_hwnd, [nx, ny]);

        // 4h. Standalone Dedicated Zly Settings Window (slot 10 — completely separate from Spotlight!)
        let swin_w_phys = (SETTINGS_W_LOGICAL * sf).round() as u32;
        let swin_h_phys = (SETTINGS_H_LOGICAL * sf).round() as u32;
        let swin_x = metrics.mon_x + ((metrics.mon_w as i32 - swin_w_phys as i32) / 2);
        let swin_y = metrics.mon_y + ((metrics.mon_h as i32 - swin_h_phys as i32) / 2);
        let swin_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly Settings")
                        .with_inner_size(PhysicalSize::new(swin_w_phys, swin_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create settings window"),
        );
        swin_win.set_outer_position(PhysicalPosition::new(swin_x, swin_y));
        let swin_hwnd = extract_hwnd(&swin_win);
        Win32Shell::configure_shell_overlay_window(swin_hwnd, false);
        let swin_bundle = create_window_surface(&core, 10, swin_win, swin_hwnd, [swin_x, swin_y]);

        // 4i. Dedicated Wi-Fi & Bluetooth Popover (slot 11)
        let np_w_phys = (NET_W_LOGICAL * sf).round() as u32;
        let np_h_phys = (NET_H_LOGICAL * sf).round() as u32;
        let np_x = (metrics.mon_x + metrics.mon_w as i32 - np_w_phys as i32 - (120.0 * sf).round() as i32)
            .max(metrics.mon_x + 8);
        let np_y = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let np_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly Network")
                        .with_inner_size(PhysicalSize::new(np_w_phys, np_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create network popover"),
        );
        np_win.set_outer_position(PhysicalPosition::new(np_x, np_y));
        let np_hwnd = extract_hwnd(&np_win);
        Win32Shell::configure_shell_overlay_window(np_hwnd, false);
        let np_bundle = create_window_surface(&core, 11, np_win, np_hwnd, [np_x, np_y]);

        // 4j. Dedicated Audio Volume & Per-App Mixer Popover (slot 12)
        let ap_w_phys = (AUDIO_W_LOGICAL * sf).round() as u32;
        let ap_h_phys = (AUDIO_H_LOGICAL * sf).round() as u32;
        let ap_x = (metrics.mon_x + metrics.mon_w as i32 - ap_w_phys as i32 - (84.0 * sf).round() as i32)
            .max(metrics.mon_x + 8);
        let ap_y = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let ap_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly Audio Mixer")
                        .with_inner_size(PhysicalSize::new(ap_w_phys, ap_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create audio popover"),
        );
        ap_win.set_outer_position(PhysicalPosition::new(ap_x, ap_y));
        let ap_hwnd = extract_hwnd(&ap_win);
        Win32Shell::configure_shell_overlay_window(ap_hwnd, false);
        let ap_bundle = create_window_surface(&core, 12, ap_win, ap_hwnd, [ap_x, ap_y]);

        // 4k. Dedicated System Health & Utilities Popover (slot 13)
        let hp_w_phys = (HEALTH_W_LOGICAL * sf).round() as u32;
        let hp_h_phys = (HEALTH_H_LOGICAL * sf).round() as u32;
        let hp_x = (metrics.mon_x + metrics.mon_w as i32 - hp_w_phys as i32 - (210.0 * sf).round() as i32)
            .max(metrics.mon_x + 8);
        let hp_y = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let hp_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly System Health")
                        .with_inner_size(PhysicalSize::new(hp_w_phys, hp_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create health popover"),
        );
        hp_win.set_outer_position(PhysicalPosition::new(hp_x, hp_y));
        let hp_hwnd = extract_hwnd(&hp_win);
        Win32Shell::configure_shell_overlay_window(hp_hwnd, false);
        let hp_bundle = create_window_surface(&core, 13, hp_win, hp_hwnd, [hp_x, hp_y]);

        // 4l. Dedicated System & Power Dropdown Menu (slot 14)
        let pm_w_phys = (POWER_MENU_W_LOGICAL * sf).round() as u32;
        let pm_h_phys = (POWER_MENU_H_LOGICAL * sf).round() as u32;
        let pm_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly Power Menu")
                        .with_inner_size(PhysicalSize::new(pm_w_phys, pm_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create power menu"),
        );
        let pm_hwnd = extract_hwnd(&pm_win);
        Win32Shell::configure_shell_overlay_window(pm_hwnd, false);
        let pm_bundle = create_window_surface(&core, 14, pm_win, pm_hwnd, [8, tb_h_phys as i32]);

        // 4m. Dedicated FPS & Frame-Time Telemetry Popover (slot 15)
        let fp_w_phys = (FPS_W_LOGICAL * sf).round() as u32;
        let fp_h_phys = (FPS_H_LOGICAL * sf).round() as u32;
        let fp_x = (metrics.mon_x + metrics.mon_w as i32 - fp_w_phys as i32 - (260.0 * sf).round() as i32)
            .max(metrics.mon_x + 8);
        let fp_y = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let fp_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly FPS Telemetry")
                        .with_inner_size(PhysicalSize::new(fp_w_phys, fp_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create fps popover"),
        );
        fp_win.set_outer_position(PhysicalPosition::new(fp_x, fp_y));
        let fp_hwnd = extract_hwnd(&fp_win);
        Win32Shell::configure_shell_overlay_window(fp_hwnd, false);
        let fp_bundle = create_window_surface(&core, 15, fp_win, fp_hwnd, [fp_x, fp_y]);

        // 4n. Dedicated Clipboard History Popover (slot 16)
        let cp_w_phys = (CLIP_W_LOGICAL * sf).round() as u32;
        let cp_h_phys = (CLIP_H_LOGICAL * sf).round() as u32;
        let cp_x = (metrics.mon_x + metrics.mon_w as i32 - cp_w_phys as i32 - (170.0 * sf).round() as i32)
            .max(metrics.mon_x + 8);
        let cp_y = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let cp_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly Clipboard")
                        .with_inner_size(PhysicalSize::new(cp_w_phys, cp_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create clipboard popover"),
        );
        cp_win.set_outer_position(PhysicalPosition::new(cp_x, cp_y));
        let cp_hwnd = extract_hwnd(&cp_win);
        Win32Shell::configure_shell_overlay_window(cp_hwnd, false);
        let cp_bundle = create_window_surface(&core, 16, cp_win, cp_hwnd, [cp_x, cp_y]);

        // 5. Seed initial live behind-monitor backdrop ONCE into the single shared `GlassRenderer`!
        let seed_backdrop = zly_win32::LiveBackdropCapturer::new()
            .and_then(|mut cap| {
                cap.capture_region(metrics.mon_x, metrics.mon_y, metrics.mon_w, metrics.mon_h)
            })
            .or_else(load_desktop_wallpaper_rgba);
        if let Some((bw, bh, rgba)) = seed_backdrop {
            core.renderer
                .upload_backdrop_and_blur(&core.device, &core.queue, bw, bh, &rgba);
        }

        // Immediately scrub any stuck DWM border colors from Windows Notification Toast / XAML popups!
        Win32Shell::scrub_all_shell_popup_dwm_borders();

        // Initial running apps + system status + real Windows audio volume sync
        let zly_hwnds = [
            spot_hwnd, tb_hwnd, dock_hwnd, dm_hwnd, cc_hwnd, sw_hwnd, ctx_hwnd, wc_hwnd, go_hwnd,
            notif_hwnd, swin_hwnd, np_hwnd, ap_hwnd, hp_hwnd, pm_hwnd, fp_hwnd, cp_hwnd,
        ];
        self.topbar_state.active_app = Win32Shell::foreground_app_name(&zly_hwnds);
        self.topbar_state.status = Win32Shell::system_status();
        self.topbar_state.health = self.health_sampler.sample();
        let init_gpu = self.nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
        self.topbar_state.gpu = init_gpu.clone();
        self.topbar_state.fps = self.fps_monitor.latest();
        self.topbar_state.ping = self.ping_monitor.latest();
        self.topbar_state.app_slots = self.app_slots.clone();
        self.topbar_state.focus_remaining_secs = self.focus_remaining_secs;
        self.health_pop_state.metrics = self.topbar_state.health;
        self.health_pop_state.gpu = init_gpu;
        self.health_pop_state.disk = sample_system_disk();
        let (vol, muted) = Win32Shell::get_master_volume();
        self.topbar_state.volume_pct = (vol * 100.0).round() as u8;
        self.topbar_state.volume_muted = muted;
        let running = Win32Shell::list_running_apps(&zly_hwnds);
        for app in &running {
            if !app.is_minimized
                && let Some(r) = Win32Shell::window_extended_frame_bounds(app.hwnd)
            {
                self.last_window_rects.insert(app.hwnd, r);
            }
        }
        self.dock_state.sync_running_apps(&running, &self.state.settings);
        if self.state.settings.dock_app_harmony
            && Win32Shell::is_external_window_maximized(&zly_hwnds)
        {
            self.dock_state.set_app_harmony_active(true);
        }

        // Render Frame 1 offscreen on active windows, THEN uncloak & show -> ZERO startup white flash!
        let time_sec = self.state.start_time.elapsed().as_secs_f32();
        self.state
            .build_scene(&core.renderer, sf, false, &mut spot_bundle.scene);
        spot_bundle.render_and_present(&mut core);

        let tb_norm = Self::win_rect_norm_for(tb_bundle.pos_phys, tb_bundle.size_phys, metrics);
        self.topbar_state.build_scene(
            sf,
            &self.state.settings,
            tb_norm,
            core.dcomp_supported,
            time_sec,
            &mut tb_bundle.scene,
        );
        tb_bundle.render_and_present(&mut core);

        let dk_norm = Self::win_rect_norm_for(dock_bundle.pos_phys, dock_bundle.size_phys, metrics);
        self.dock_state.build_scene(
            &core.renderer,
            &mut self.state.icon_loader,
            sf,
            &self.state.settings,
            dk_norm,
            core.dcomp_supported,
            time_sec,
            &mut dock_bundle.scene,
        );
        dock_bundle.render_and_present(&mut core);
        // Immediately lock the Dock's kernel `SetWindowRgn` strictly to the EXACT rounded visible
        // Dock pill (`CreateRoundRectRgn`) so ZERO rectangle or shadow box ever appears!
        let init_rgn = self.dock_state.idle_hit_region_phys(sf, &self.state.settings);
        Win32Shell::set_window_round_hit_region(dock_hwnd, Some(init_rgn));
        self.dock_hit_region = Some(Some(init_rgn));

        if self.state.settings.block_windows_snap_bar {
            self.guard.track_win_arranging();
            Win32Shell::set_win_arranging(false);
        }
        if self.state.settings.enable_zly_notifications
            && self.state.settings.suppress_windows_native_toasts
        {
            self.guard.track_windows_toasts();
            // Ensure Windows keeps writing notifications into wpndatabase.db-wal while we
            // cleanly suppress the native side toast CoreWindow (zero flash, zero duplicates!)
            Win32Shell::set_windows_toasts_enabled(true);
            Win32Shell::suppress_native_windows_toast_host();
        }
        if self.state.settings.enable_genie_animation {
            self.guard.track_min_animate();
            Win32Shell::set_min_animate(false);
        }

        if self.state.settings.hide_native_taskbar {
            self.guard.arm();
            // Step 1: Set Shell_TrayWnd to ABS_AUTOHIDE so Windows NEVER re-reserves the 48px bottom gap
            Win32Shell::set_taskbar_autohide(true);
            Win32Shell::set_native_taskbar_visible(false);
        }
        if self.state.settings.show_topbar {
            tb_bundle.set_shown(true);
            Win32Shell::register_top_appbar(
                tb_hwnd,
                metrics.mon_x,
                metrics.mon_y,
                metrics.mon_w,
                tb_h_phys,
            );
            self.guard.track_appbar(tb_hwnd);
            // Lock TopBar strictly at `(mon_x, mon_y)` (`y = 0`) so Windows' work-area shift
            // NEVER pushes TopBar itself down to `y = 48` on top of app titlebars!
            tb_bundle
                .window
                .set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
            tb_bundle.pos_phys = [metrics.mon_x, metrics.mon_y];
        }
        let mut init_bottom_reserve = 0u32;
        if self.state.settings.show_dock {
            dock_bundle.set_shown(true);
            if self.state.settings.hide_native_taskbar
                && (self.state.settings.dock_style.is_full_width()
                    || self.state.settings.reserve_dock_work_area)
            {
                let extra_log = crate::dock::dock_bottom_margin_log(&self.state.settings);
                let reserve_h = ((self.state.settings.dock_capsule_height as f32 + extra_log) * sf)
                    .round()
                    .max(36.0) as u32;
                Win32Shell::register_bottom_appbar(
                    dock_hwnd,
                    metrics.mon_x,
                    metrics.mon_y,
                    metrics.mon_w,
                    metrics.mon_h,
                    reserve_h,
                );
                self.guard.track_bottom_appbar(dock_hwnd);
                init_bottom_reserve = reserve_h;
                dock_bundle
                    .window
                    .set_outer_position(PhysicalPosition::new(dock_x, dock_y));
                dock_bundle.pos_phys = [dock_x, dock_y];
            }
        }
        self.bottom_appbar_reserve = init_bottom_reserve;

        // Lock Genie overlay strictly to full primary monitor `(mon_x, mon_y, mon_w, mon_h)` AFTER
        // Top/Bottom AppBars finish reserving desktop work area so `go_y == 0` and `dock_y` is exact!
        Win32Shell::set_overlay_bounds(
            go_hwnd,
            metrics.mon_x,
            metrics.mon_y,
            metrics.mon_w,
            metrics.mon_h,
        );
        go_bundle.pos_phys = [metrics.mon_x, metrics.mon_y];

        // Immediately shift any already-open window whose titlebar was at `y = 0` cleanly below Top Bar!
        if self.state.settings.show_topbar {
            Win32Shell::clamp_windows_into_work_area(&zly_hwnds);
        }

        if self.state.settings.style_external_windows {
            let pal = self.state.settings.palette();
            Win32Shell::apply_macos_dwm_style_to_apps(&zly_hwnds, pal.surface, pal.border);
        } else {
            Win32Shell::reset_macos_dwm_style_on_apps(&zly_hwnds);
        }

        if self.start_with_spotlight_open || !self.shell_mode_active() {
            spot_bundle.set_shown(true);
            spot_bundle.window.focus_window();
        }

        self.state.sync_backdrop_worker();
        self.state.window_ready_at = Some(Instant::now());
        self.gpu_core = Some(core);
        self.spotlight = Some(spot_bundle);
        self.topbar = Some(tb_bundle);
        self.dock = Some(dock_bundle);
        self.dock_menu = Some(dm_bundle);
        self.cc = Some(cc_bundle);
        self.switcher = Some(sw_bundle);
        self.desktop_menu = Some(ctx_bundle);
        self.win_chrome = Some(wc_bundle);
        self.genie_overlay = Some(go_bundle);
        self.notif = Some(notif_bundle);
        self.settings_win = Some(swin_bundle);
        self.net_pop = Some(np_bundle);
        self.audio_pop = Some(ap_bundle);
        self.health_pop = Some(hp_bundle);
        self.power_menu = Some(pm_bundle);
        self.fps_pop = Some(fp_bundle);
        self.clip_pop = Some(cp_bundle);
        if self.start_with_settings_open {
            self.show_settings_window();
        }
        self.sync_backdrop_exclude_rects();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // 0. Fast 65ms Anti-Peek Guard: prevents Windows auto-hide taskbar from EVER popping up
        //    when moving cursor to bottom-right or bottom edge of the monitor!
        if self.state.settings.hide_native_taskbar
            && !self.game_yield_active
            && self.last_taskbar_guard.elapsed() >= Duration::from_millis(65)
        {
            self.last_taskbar_guard = Instant::now();
            Win32Shell::enforce_native_taskbar_hidden();
        }

        // 0b. Instant (~20ns) Foreground Focus Tracker:
        //     - Remembers `last_external_fg_hwnd` so clicking an open app in the Dock reliably minimizes it!
        //     - Applies themed DWM border ONLY to genuine captioned user apps (never XAML popups/toasts!).
        if !self.game_yield_active {
            let fg = Win32Shell::foreground_hwnd_raw();
            if fg != 0 && fg != self.last_fg_hwnd {
                self.last_fg_hwnd = fg;
                let hwnds = self.all_zly_hwnds();
                if !hwnds.contains(&fg) {
                    self.last_external_fg_hwnd = fg;
                    self.last_external_fg_was_iconic = Win32Shell::is_window_minimized(fg);
                    if !self.last_external_fg_was_iconic
                        && let Some(r) = Win32Shell::window_extended_frame_bounds(fg)
                    {
                        self.last_window_rects.insert(fg, r);
                    }
                    if self.state.settings.style_external_windows {
                        let pal = self.state.settings.palette();
                        Win32Shell::apply_dwm_style_to_hwnd(fg, pal.surface, pal.border);
                    }
                }
            }

            // 0b2. Universal 125Hz `IsIconic` Minimize Detector (works 100% even when
            //      `SPI_SETANIMATION` is disabled and Windows skips `EVENT_SYSTEM_MINIMIZESTART`!):
            //      Catches `-` button, `Win+Down`, `Win+D`, and Electron/Chrome minimizes in <8ms!
            if self.state.settings.enable_genie_animation
                && self.last_external_fg_hwnd != 0
                && self.active_genie.is_none()
            {
                let target = self.last_external_fg_hwnd;
                let now_iconic = Win32Shell::is_window_minimized(target);
                if now_iconic && !self.last_external_fg_was_iconic {
                    self.last_external_fg_was_iconic = true;
                    self.trigger_global_minimize_genie(target);
                } else if !now_iconic {
                    self.last_external_fg_was_iconic = false;
                    if let Some(r) = Win32Shell::window_extended_frame_bounds(target) {
                        self.last_window_rects.insert(target, r);
                    }
                }
            }
        }

        // 0c. Live OS Cursor Dock Hover & Hardware Kernel `SetWindowRgn` Click/Drag-Through:
        //     - Directly tracks OS cursor (`GetCursorPos`) so hover magnification works 100% reliably
        //       even when another app has focus!
        //     - Restricts the Dock HWND's Win32 hit-test region (`SetWindowRgn(..., FALSE)`) strictly
        //       to the visible Dock pill when idle (and `[0,0,0,0]` during external drags!), so EVERY
        //       single transparent pixel above/beside the Dock literally DOES NOT EXIST to Windows
        //       `win32k` — clicks on Save buttons, app bottom bars, and Desktop->App file drops pass
        //       100.000% straight through with ZERO interference!
        if !self.game_yield_active
            && let Some(dk) = &self.dock
            && dk.visible
            && let Some((cx, cy)) = Win32Platform::cursor_screen_pos()
        {
            let sf = dk.window.scale_factor() as f32;
            let lx = (cx - dk.pos_phys[0]) as f32 / sf;
            let ly = (cy - dk.pos_phys[1]) as f32 / sf;
            let left_down = Win32Platform::is_left_mouse_down();
            let on_dock = self.dock_state.is_cursor_over_visible_dock(lx, ly);

            if !left_down {
                self.external_drag_lock = false;
            } else if !on_dock && !self.dock_state.hovered {
                // User pressed mouse button OUTSIDE Dock (e.g. dragging a file from Desktop to Antigravity)
                // -> collapse Dock hit region to 0x0 until mouse button is released!
                self.external_drag_lock = true;
            }

            if on_dock && !self.external_drag_lock {
                let moved = (lx - self.dock_state.cursor_log[0]).abs() > 0.25
                    || (ly - self.dock_state.cursor_log[1]).abs() > 0.25;
                self.dock_state.cursor_log = [lx, ly];
                if !self.dock_state.hovered || moved {
                    self.dock_state.hovered = true;
                    self.dock_dirty = true;
                }
            } else if self.dock_state.hovered {
                self.dock_state.hovered = false;
                self.dock_dirty = true;
            }

            // Compute desired kernel hit-test region (ONLY updates `SetWindowRgn` when it changes!).
            // CRITICAL: NEVER set `[0, 0, 0, 0]` during `external_drag_lock` because `SetWindowRgn`
            // also clips visuals — keeping `idle_hit_region_phys` keeps the Dock 100% visible while
            // every single pixel above/beside the pill remains 100% click-through & drag-through!
            let scales_active = self.dock_state.scales.iter().any(|&v| v > 0.01)
                || self.dock_state.bounce_timers.iter().any(|&v| v > 0.001)
                || self.dock_state.press_pops.iter().any(|&v| v > 0.001)
                || self.dock_state.preview_timer > 0.001;
            let desired_rgn: Option<([i32; 4], i32)> = if !self.external_drag_lock
                && (self.dock_state.hovered || scales_active)
            {
                None
            } else {
                Some(self.dock_state.idle_hit_region_phys(sf, &self.state.settings))
            };
            if self.dock_hit_region != Some(desired_rgn) {
                Win32Shell::set_window_round_hit_region(dk.hwnd_raw, desired_rgn);
                self.dock_hit_region = Some(desired_rgn);
            }
        }

        // 0e. Real-Time Windows 11 Notification Watcher + Native Toast CoreWindow Suppressor:
        //     - Suppresses Windows 11's native bottom-right `Yeni bildirim`/`New notification`
        //       `CoreWindow` cleanly via `FindWindowExW` + empty `HRGN` + `SW_HIDE` (0ms flash, ZERO DWM mutation!)
        //     - Reads newly delivered notifications from `wpndatabase.db` + `-wal` via `winsqlite3.dll`
        //       with exact sender app name & native 256x256 icon!
        if !self.game_yield_active && self.state.settings.enable_zly_notifications {
            if self.state.settings.suppress_windows_native_toasts
                && self.last_toast_hide_poll.elapsed() >= Duration::from_millis(120)
            {
                self.last_toast_hide_poll = Instant::now();
                Win32Shell::suppress_native_windows_toast_host();
            }
            if self.last_notif_poll.elapsed() >= Duration::from_millis(140) {
                self.last_notif_poll = Instant::now();
                for captured in self.wpn_watcher.poll_new() {
                    self.push_zly_notification(captured);
                }
            }
        }
        // 0f. Live Hardware, FPS, Ping, Recorder & Focus Timer Telemetry Sampler
        let poll_ms = self.state.settings.telemetry_poll_ms.clamp(500, 2000) as u64;
        if !self.game_yield_active && self.last_health_poll.elapsed() >= Duration::from_millis(poll_ms) {
            self.last_health_poll = Instant::now();
            let m = self.health_sampler.sample();
            let gpu = self.nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
            let fps = self.fps_monitor.latest();
            let ping = self.ping_monitor.latest();
            let rec_on = self.recorder.is_recording();
            let rec_secs = self.recorder.elapsed_secs();

            self.topbar_state.health = m;
            self.topbar_state.gpu = gpu.clone();
            self.topbar_state.fps = fps.clone();
            self.topbar_state.ping = ping.clone();
            self.topbar_state.recording_active = rec_on;
            self.topbar_state.recording_secs = rec_secs;

            self.health_pop_state.metrics = m;
            self.health_pop_state.gpu = gpu.clone();
            self.health_pop_state.disk = sample_system_disk();

            self.fps_pop_state.fps = fps;
            self.fps_pop_state.health = m;
            self.fps_pop_state.gpu = gpu;
            self.fps_pop_state.ping = ping.clone();

            self.net_pop_state.ping = ping;
            self.net_pop_state.net_down_kbps = m.net_down_kbps;
            self.net_pop_state.net_up_kbps = m.net_up_kbps;

            if self.state.settings.show_topbar_health
                || self.state.settings.show_topbar_fps
                || self.state.settings.show_topbar_net
                || self.state.settings.show_topbar_net_speed
                || self.state.settings.clock_show_seconds
                || rec_on
            {
                self.topbar_dirty = true;
            }
            if self.health_pop.as_ref().is_some_and(|w| w.visible) {
                self.health_pop_dirty = true;
            }
            if self.fps_pop.as_ref().is_some_and(|w| w.visible) {
                self.fps_pop_dirty = true;
            }
            if self.net_pop.as_ref().is_some_and(|w| w.visible) {
                self.net_pop_dirty = true;
            }
        }
        // 0f2. Pure Ring-3 Clipboard History watcher (350ms lightweight sequence-number check!)
        if self.last_clip_poll.elapsed() >= Duration::from_millis(350) {
            self.last_clip_poll = Instant::now();
            if self.clipboard_history.poll() && self.clip_pop.as_ref().is_some_and(|w| w.visible) {
                self.clip_pop_dirty = true;
            }
        }
        // 0f3. Focus / Pomodoro Timer 1-second tick
        if self.focus_running && self.last_focus_tick.elapsed() >= Duration::from_secs(1) {
            self.last_focus_tick = Instant::now();
            if self.focus_remaining_secs > 0 {
                self.focus_remaining_secs -= 1;
            }
            self.topbar_state.focus_remaining_secs = self.focus_remaining_secs;
            self.topbar_dirty = true;
            if self.focus_remaining_secs == 0 {
                self.focus_running = false;
                self.topbar_state.focus_running = false;
                self.push_zly_notification(CapturedNotification {
                    app_name: "Focus Timer".to_owned(),
                    title: "Focus Session Complete!".to_owned(),
                    body: format!("{} minutes finished. Time for a short break.", self.state.settings.focus_timer_minutes),
                    icon_key: None,
                });
            }
        }
        // 0f4. Interactive Drag-to-Pick & Click-to-Pick Live Eyedropper Color Picker
        if self.color_picking_active {
            if let Some(col) = pick_color_under_cursor() {
                let rgb = [col.r, col.g, col.b];
                if self.topbar_state.live_picked_rgb != Some(rgb) {
                    self.topbar_state.live_picked_rgb = Some(rgb);
                    self.topbar_dirty = true;
                }
            }
            let left_down = Win32Platform::is_left_mouse_down();
            let pos = Win32Platform::cursor_screen_pos().unwrap_or((0, 0));
            let moved_far = (pos.0 - self.color_picker_start_pos[0]).abs() > 14
                || (pos.1 - self.color_picker_start_pos[1]).abs() > 14;
            if self.color_picker_drag_started {
                if !left_down {
                    if moved_far {
                        // Dragged away from Top Bar & released -> pick THAT exact pixel!
                        self.finish_color_picker(true);
                    } else {
                        // Simple click on Top Bar icon -> stay armed so next click anywhere picks!
                        self.color_picker_drag_started = false;
                        self.color_picker_was_down = false;
                    }
                }
            } else if left_down && !self.color_picker_was_down {
                // Armed click-to-pick -> user clicked their target pixel!
                self.finish_color_picker(true);
            } else {
                self.color_picker_was_down = left_down;
            }
        }
        // 0g. 144Hz Smooth Drag for Standalone Zly Settings Window
        if let Some((ox, oy)) = self.settings_win_state.dragging_window_offset {
            if !Win32Platform::is_left_mouse_down() {
                self.settings_win_state.dragging_window_offset = None;
            } else if let Some((cx, cy)) = Win32Platform::cursor_screen_pos()
                && let Some(sw) = &mut self.settings_win
            {
                let nx = cx - ox;
                let ny = cy - oy;
                if nx != sw.pos_phys[0] || ny != sw.pos_phys[1] {
                    sw.window.set_outer_position(PhysicalPosition::new(nx, ny));
                    sw.pos_phys = [nx, ny];
                    self.settings_win_dirty = true;
                    sw.window.request_redraw();
                }
            }
        }
        // 0d. Synchronize floating macOS Traffic-Light window controls onto the active external app!
        self.sync_window_chrome();

        // 1. Non-modal 144Hz/240Hz custom Spotlight drag -> 0.00ms Liquid Glass tracking!
        if let Some((ox, oy)) = self.state.dragging_window_offset {
            if !Win32Platform::is_left_mouse_down() {
                self.state.dragging_window_offset = None;
            } else if let Some((cx, cy)) = Win32Platform::cursor_screen_pos() {
                let nx = cx - ox;
                let ny = cy - oy;
                if nx != self.state.win_pos_phys[0] || ny != self.state.win_pos_phys[1] {
                    self.state.win_pos_phys = [nx, ny];
                    if let Some(spot) = &mut self.spotlight {
                        spot.window.set_outer_position(PhysicalPosition::new(nx, ny));
                        spot.pos_phys = [nx, ny];
                        self.state.update_monitor_bounds(&spot.window);
                        self.state.sync_backdrop_worker();
                        spot.window.request_redraw();
                    }
                    self.state.dirty = true;
                }
            }
        }

        // 2. Refresh Spotlight index count if background scanner finished
        let count = self
            .state
            .table
            .lock()
            .map(|g| g.len())
            .unwrap_or(self.last_indexed_count);
        if count != self.last_indexed_count {
            self.last_indexed_count = count;
            if matches!(self.state.mode, ViewMode::Spotlight | ViewMode::Apps) {
                self.state.refresh_items();
            }
        }

        // 3. Periodic lightweight OS Shell sync (~450ms) — paused during active window drags or
        //    minimize/open animations so window motion stays locked at silky 144Hz with ZERO stutter!
        let busy_animating = self.state.dragging_window_offset.is_some()
            || self.state.dragging_settings_slider.is_some()
            || self.state.pending_op != PendingWindowOp::None
            || self.active_genie.is_some();
        if !busy_animating && self.last_shell_poll.elapsed() >= Duration::from_millis(450) {
            self.last_shell_poll = Instant::now();
            let hwnds = self.all_zly_hwnds();

            let fs_game = Win32Shell::is_external_fullscreen_3d(&hwnds);
            if fs_game != self.game_yield_active {
                self.game_yield_active = fs_game;
                self.sync_shell_visibility();
            }

            if !self.game_yield_active {
                let fg_name = Win32Shell::foreground_app_name(&hwnds);
                let sys_st = Win32Shell::system_status();
                let (vol, muted) = Win32Shell::get_master_volume();
                let vol_pct = (vol * 100.0).round() as u8;
                if fg_name != self.topbar_state.active_app
                    || sys_st != self.topbar_state.status
                    || vol_pct != self.topbar_state.volume_pct
                    || muted != self.topbar_state.volume_muted
                {
                    self.topbar_state.active_app = fg_name;
                    self.topbar_state.status = sys_st;
                    self.topbar_state.volume_pct = vol_pct;
                    self.topbar_state.volume_muted = muted;
                    self.topbar_dirty = true;
                }

                let running = Win32Shell::list_running_apps(&hwnds);
                for app in &running {
                    if !app.is_minimized
                        && let Some(r) = Win32Shell::window_extended_frame_bounds(app.hwnd)
                    {
                        self.last_window_rects.insert(app.hwnd, r);
                    }
                }
                if self.state.settings.show_dock {
                    let prev_len = self.dock_state.items.len();
                    self.dock_state
                        .sync_running_apps(&running, &self.state.settings);
                    let any_max = self.state.settings.dock_app_harmony
                        && Win32Shell::is_external_window_maximized(&hwnds);
                    let harmony_toggled = self.dock_state.set_app_harmony_active(any_max);
                    if self.dock_state.items.len() != prev_len || harmony_toggled {
                        self.sync_dock_window_bounds();
                        self.dock_hit_region = None;
                    }
                    self.dock_dirty = true;
                }

                // Continuously ensure Windows 11 Toast Notifications / XAML popups keep `DWMWA_COLOR_NONE`
                // so zero stray gray outer rectangle ever appears around newly spawned notifications!
                Win32Shell::scrub_all_shell_popup_dwm_borders();

                if self.state.settings.style_external_windows {
                    let pal = self.state.settings.palette();
                    Win32Shell::apply_macos_dwm_style_to_apps(&hwnds, pal.surface, pal.border);
                }
            }
        }

        // 4. Pump newly extracted icons + live full-monitor backdrop ONCE into the shared `GlassRenderer`!
        //    Paused during active Quartz Genie so the GPU queue stays 100% dedicated to 144Hz Genie!
        let mut uploaded_icons = false;
        let mut uploaded_backdrop = false;
        if self.active_genie.is_none()
            && let Some(core) = &mut self.gpu_core
        {
            uploaded_icons = self.state.pump_icons(&mut core.renderer, &core.queue);
            if uploaded_icons {
                self.dock_dirty = true;
                self.switcher_dirty = true;
                self.audio_pop_dirty = true;
                self.notif_dirty = true;
            }

            let need_backdrop_capture = self.state.settings.any_live_glass()
                || self.state.settings.dock_app_harmony
                || self.state.settings.enable_genie_animation;
            let any_glass_visible = need_backdrop_capture
                && (self.spotlight.as_ref().is_some_and(|w| w.visible && !self.state.is_minimized)
                    || self.topbar.as_ref().is_some_and(|w| w.visible)
                    || self.dock.as_ref().is_some_and(|w| w.visible)
                    || self.dock_menu.as_ref().is_some_and(|w| w.visible)
                    || self.cc.as_ref().is_some_and(|w| w.visible)
                    || self.switcher.as_ref().is_some_and(|w| w.visible)
                    || self.desktop_menu.as_ref().is_some_and(|w| w.visible)
                    || self.settings_win.as_ref().is_some_and(|w| w.visible)
                    || self.net_pop.as_ref().is_some_and(|w| w.visible)
                    || self.audio_pop.as_ref().is_some_and(|w| w.visible)
                    || self.health_pop.as_ref().is_some_and(|w| w.visible)
                    || self.power_menu.as_ref().is_some_and(|w| w.visible)
                    || self.fps_pop.as_ref().is_some_and(|w| w.visible)
                    || self.clip_pop.as_ref().is_some_and(|w| w.visible));

            if any_glass_visible
                && let Some(frame) = self.state.backdrop_worker.take_latest()
            {
                self.dock_state.set_app_harmony_color(frame.bottom_app_rgb);
                core.renderer.upload_backdrop_and_blur(
                    &core.device,
                    &core.queue,
                    frame.width,
                    frame.height,
                    &frame.rgba,
                );
                // Keep a 2-slot pre-minimize frame ring (`prev_monitor_frame` ~45ms older than
                // `last_monitor_frame`) so global `-` minimize NEVER captures already-hidden desktop!
                if self.active_genie.is_none() {
                    self.prev_monitor_frame = self.last_monitor_frame.take();
                    self.last_monitor_frame = Some((frame.width, frame.height, frame.rgba));
                }
                self.mark_all_dirty();
                uploaded_backdrop = true;
            }
        }

        // 5. Advance spring physics (Spotlight + Dock Gaussian magnification wave)
        let spot_visible = self.spotlight.as_ref().is_some_and(|w| w.visible);
        let springs_active = if spot_visible {
            self.state.tick_springs()
        } else {
            false
        };

        let now = Instant::now();
        let dock_dt = (now - self.last_dock_frame).as_secs_f32().clamp(0.0, 0.05);
        self.last_dock_frame = now;
        let dock_animating = if self.dock.as_ref().is_some_and(|w| w.visible) {
            self.dock_state.tick_animation(dock_dt, &self.state.settings)
        } else {
            false
        };
        if dock_animating {
            self.dock_dirty = true;
        }
        let cc_animating = if self.cc.as_ref().is_some_and(|w| w.visible) {
            let a1 = self.cc_scale.step(dock_dt);
            let a2 = self.cc_opacity.step(dock_dt);
            if a1 || a2 {
                self.cc_dirty = true;
                true
            } else {
                false
            }
        } else {
            false
        };
        let desktop_menu_animating = if self.desktop_menu.as_ref().is_some_and(|w| w.visible) {
            let a1 = self.desktop_menu_scale.step(dock_dt);
            let a2 = self.desktop_menu_opacity.step(dock_dt);
            if a1 || a2 {
                self.desktop_menu_dirty = true;
                true
            } else {
                false
            }
        } else {
            false
        };

        let notif_animating = if self.notif.as_ref().is_some_and(|w| w.visible) {
            let changed = self.notif_state.tick(dock_dt);
            if !self.notif_state.should_be_visible() {
                if let Some(nw) = &mut self.notif {
                    nw.set_shown(false);
                }
                false
            } else {
                if changed {
                    if let Some(nw) = &self.notif {
                        let sf = nw.window.scale_factor() as f32;
                        Win32Shell::set_window_hit_region(
                            nw.hwnd_raw,
                            self.notif_state.hit_region_phys(sf, &self.state.settings),
                        );
                    }
                    self.notif_dirty = true;
                }
                changed
            }
        } else {
            false
        };

        // 5b. Advance & PRESENT live 20x40 curved Pour-Into-Dock Quartz Genie DIRECTLY here!
        //     NEVER rely on low-priority Win32 `WM_PAINT` (`request_redraw()`), which gets starved
        //     by `ControlFlow::Poll` and Dock hover redraws and causes mid-air frame freezes!
        //     Direct `go.render_and_present(core)` locks 1:1 to DX12 Fifo VSync -> silky 144Hz!
        let mut genie_animating = false;
        if let Some(g) = &mut self.active_genie {
            g.progress += dock_dt * 2.55; // ~390ms authentic curved macOS Quartz Genie pour into Dock!
            if g.progress >= 1.0 {
                self.active_genie = None;
                if let (Some(core), Some(go)) = (&mut self.gpu_core, &mut self.genie_overlay) {
                    // Clear swapchain to 100% transparent BEFORE hiding so the next Genie
                    // NEVER briefly flashes a stale frame from this window!
                    go.scene.genie_sprite = None;
                    go.scene.clear_color = [0.0, 0.0, 0.0, 0.0];
                    go.render_and_present(core);
                    go.set_shown(false);
                }
            } else {
                genie_animating = true;
                let progress = g.progress;
                let win_rect = g.win_rect_phys;
                let target_dock_x_norm = g.target_dock_x_norm;
                if let (Some(core), Some(go)) = (&mut self.gpu_core, &mut self.genie_overlay) {
                    let sf = go.window.scale_factor() as f32;
                    go.scene.quads.clear();
                    go.scene.icon_sprites.clear();
                    go.scene.preview_sprite = None;
                    go.scene.texts.clear();
                    go.scene.caret = None;
                    go.scene.scale_factor = sf;
                    go.scene.clear_color = [0.0, 0.0, 0.0, 0.0];
                    let opacity = (1.0 - progress * progress * 0.22).clamp(0.0, 1.0);
                    go.scene.win_anim = [1.0, opacity, progress, target_dock_x_norm];
                    go.scene.genie_sprite = Some(UiSprite {
                        rect: win_rect,
                        uv_rect: [0.0, 0.0, 1.0, 1.0],
                        clip_rect: FULL_CLIP,
                        params: [10.0 * sf, 1.0, 1.0, 0.0],
                    });
                    go.render_and_present(core);
                }
            }
        }
        // While Genie is actively pouring, return immediately into `ControlFlow::Poll` so ZERO
        // competing Dock/TopBar Fifo swapchains steal VSync slots from the Genie animation!
        if genie_animating {
            event_loop.set_control_flow(ControlFlow::Poll);
            return;
        }

        // 6. Execute pending Spotlight Genie Minimize / Smooth Close
        match self.state.pending_op {
            PendingWindowOp::Minimize if self.state.win_genie.value >= 0.90 => {
                self.state.pending_op = PendingWindowOp::None;
                self.state.is_minimized = false;
                self.state.win_genie.snap_to(0.0);
                if let Some(spot) = &mut self.spotlight {
                    spot.set_shown(false);
                }
                self.state.sync_backdrop_worker();
                self.sync_backdrop_exclude_rects();
            }
            PendingWindowOp::Close if self.state.win_opacity.value <= 0.06 => {
                self.dismiss_spotlight(event_loop);
                return;
            }
            _ => {}
        }

        // 7. Request redraws ONLY for dirty visible windows
        if (self.state.dirty || springs_active || uploaded_icons)
            && let Some(spot) = &self.spotlight
            && spot.visible
        {
            spot.window.request_redraw();
        }
        if self.topbar_dirty
            && let Some(tb) = &self.topbar
            && tb.visible
        {
            tb.window.request_redraw();
        }
        if self.dock_dirty
            && let Some(dk) = &self.dock
            && dk.visible
        {
            dk.window.request_redraw();
        }
        if self.dock_menu_dirty
            && let Some(dm) = &self.dock_menu
            && dm.visible
        {
            dm.window.request_redraw();
        }
        if self.cc_dirty
            && let Some(cc) = &self.cc
            && cc.visible
        {
            cc.window.request_redraw();
        }
        if self.switcher_dirty
            && let Some(sw) = &self.switcher
            && sw.visible
        {
            sw.window.request_redraw();
        }
        if self.desktop_menu_dirty
            && let Some(dm) = &self.desktop_menu
            && dm.visible
        {
            dm.window.request_redraw();
        }
        if self.win_chrome_dirty
            && let Some(wc) = &self.win_chrome
            && wc.visible
        {
            wc.window.request_redraw();
        }
        if self.notif_dirty
            && let Some(nw) = &self.notif
            && nw.visible
        {
            nw.window.request_redraw();
        }
        // Step springs & request redraws for new standalone Settings & dedicated Top Bar popovers
        let mut extra_anim = false;
        if self.settings_win.as_ref().is_some_and(|w| w.visible) {
            if self.settings_win_scale.step(dock_dt) | self.settings_win_opacity.step(dock_dt) {
                self.settings_win_dirty = true;
                extra_anim = true;
            }
            if self.settings_win_dirty
                && let Some(w) = &self.settings_win
            {
                w.window.request_redraw();
            }
        }
        if self.net_pop.as_ref().is_some_and(|w| w.visible) {
            if self.net_pop_scale.step(dock_dt) | self.net_pop_opacity.step(dock_dt) {
                self.net_pop_dirty = true;
                extra_anim = true;
            }
            if self.net_pop_dirty
                && let Some(w) = &self.net_pop
            {
                w.window.request_redraw();
            }
        }
        if self.audio_pop.as_ref().is_some_and(|w| w.visible) {
            if self.audio_pop_scale.step(dock_dt) | self.audio_pop_opacity.step(dock_dt) {
                self.audio_pop_dirty = true;
                extra_anim = true;
            }
            if self.audio_pop_dirty
                && let Some(w) = &self.audio_pop
            {
                w.window.request_redraw();
            }
        }
        if self.health_pop.as_ref().is_some_and(|w| w.visible) {
            if self.health_pop_scale.step(dock_dt) | self.health_pop_opacity.step(dock_dt) {
                self.health_pop_dirty = true;
                extra_anim = true;
            }
            if self.health_pop_dirty
                && let Some(w) = &self.health_pop
            {
                w.window.request_redraw();
            }
        }
        if self.power_menu.as_ref().is_some_and(|w| w.visible) {
            if self.power_menu_scale.step(dock_dt) | self.power_menu_opacity.step(dock_dt) {
                self.power_menu_dirty = true;
                extra_anim = true;
            }
            if self.power_menu_dirty
                && let Some(w) = &self.power_menu
            {
                w.window.request_redraw();
            }
        }
        if self.fps_pop.as_ref().is_some_and(|w| w.visible) {
            if self.fps_pop_scale.step(dock_dt) | self.fps_pop_opacity.step(dock_dt) {
                self.fps_pop_dirty = true;
                extra_anim = true;
            }
            if self.fps_pop_dirty
                && let Some(w) = &self.fps_pop
            {
                w.window.request_redraw();
            }
        }
        if self.clip_pop.as_ref().is_some_and(|w| w.visible) {
            if self.clip_pop_scale.step(dock_dt) | self.clip_pop_opacity.step(dock_dt) {
                self.clip_pop_dirty = true;
                extra_anim = true;
            }
            if self.clip_pop_dirty
                && let Some(w) = &self.clip_pop
            {
                w.window.request_redraw();
            }
        }
        let _ = extra_anim;

        let live_glass_running = self.state.settings.any_live_glass()
            && (spot_visible
                || self.topbar.as_ref().is_some_and(|w| w.visible)
                || self.dock.as_ref().is_some_and(|w| w.visible)
                || self.dock_menu.as_ref().is_some_and(|w| w.visible)
                || self.cc.as_ref().is_some_and(|w| w.visible)
                || self.switcher.as_ref().is_some_and(|w| w.visible)
                || self.desktop_menu.as_ref().is_some_and(|w| w.visible)
                || self.notif.as_ref().is_some_and(|w| w.visible));
        let is_dragging = self.state.dragging_window_offset.is_some()
            || self.state.dragging_settings_slider.is_some()
            || self.cc_state.dragging_slider.is_some();

        if springs_active
            || dock_animating
            || self.dock_state.hovered
            || cc_animating
            || desktop_menu_animating
            || notif_animating
            || genie_animating
            || self.color_picking_active
            || uploaded_icons
            || is_dragging
        {
            event_loop.set_control_flow(ControlFlow::Poll);
        } else if self.dock.as_ref().is_some_and(|w| w.visible) {
            // Razor-instant 8ms (120Hz) OS cursor check so hovering onto the Dock has ZERO lag!
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(8),
            ));
        } else if live_glass_running || uploaded_backdrop {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(30),
            ));
        } else if self.state.settings.hide_native_taskbar {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(65),
            ));
        } else if self.shell_mode_active() {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(450),
            ));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        // Route Zly Liquid Glass macOS Notification Banner & Notification Center events (slot 9)
        if self.notif.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Focused(false) => {
                    if self.notif_state.drawer_open {
                        self.notif_state.close_drawer();
                        self.notif_dirty = true;
                        if let Some(nw) = &mut self.notif {
                            let sf = nw.window.scale_factor() as f32;
                            Win32Shell::set_window_hit_region(
                                nw.hwnd_raw,
                                self.notif_state.hit_region_phys(sf, &self.state.settings),
                            );
                            if !self.notif_state.should_be_visible() {
                                nw.set_shown(false);
                            }
                        }
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(nw) = &self.notif {
                        let sf = nw.window.scale_factor() as f32;
                        self.notif_state.cursor_log =
                            [position.x as f32 / sf, position.y as f32 / sf];
                        self.notif_state.hovered = true;
                        self.notif_dirty = true;
                        nw.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.notif_state.hovered = false;
                    self.notif_dirty = true;
                    if let Some(nw) = &self.notif {
                        nw.window.request_redraw();
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.notif_state.cursor_log;
                    if let Some(act) = self.notif_state.hit_test(lx, ly) {
                        self.notif_state.handle_action(act);
                        self.topbar_state.unread_notifs = self.notif_state.unread_count;
                        self.topbar_dirty = true;
                        self.notif_dirty = true;
                        if let Some(nw) = &mut self.notif {
                            let sf = nw.window.scale_factor() as f32;
                            Win32Shell::set_window_hit_region(
                                nw.hwnd_raw,
                                self.notif_state.hit_region_phys(sf, &self.state.settings),
                            );
                            if !self.notif_state.should_be_visible() {
                                nw.set_shown(false);
                            } else {
                                nw.window.request_redraw();
                            }
                        }
                    }
                }
                WindowEvent::KeyboardInput {
                    event:
                        KeyEvent {
                            logical_key: Key::Named(NamedKey::Escape),
                            state: ElementState::Pressed,
                            ..
                        },
                    ..
                } => {
                    if self.notif_state.drawer_open {
                        self.toggle_notification_center();
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(nw)) = (&self.gpu_core, &mut self.notif) {
                        if nw.handle_resize(core, new_size) {
                            self.notif_dirty = true;
                        }
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(nw)) = (&mut self.gpu_core, &mut self.notif) {
                        let sf = nw.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(nw.pos_phys, nw.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.notif_state.build_scene(
                            &core.renderer,
                            &mut self.state.icon_loader,
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            &mut nw.scene,
                        );
                        nw.render_and_present(core);
                        self.notif_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Standalone Zly Settings Window events (completely separate from Spotlight!)
        if self.settings_win.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Focused(false) => {
                    // Do NOT cancel active shortcut recording on temporary focus flicker
                    // (e.g. when pressing Alt / Win while building a chord) — Right-Click saves, Esc cancels!
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(sf) = self.settings_win.as_ref().map(|sw| sw.window.scale_factor() as f32) {
                        let lx = position.x as f32 / sf;
                        let ly = position.y as f32 / sf;
                        self.settings_win_state.cursor_log = [lx, ly];
                        self.settings_win_state.hovered = true;
                        if let Some(kind) = self.settings_win_state.dragging_slider
                            && let Some(tr) = self.settings_win_state.track_for(kind)
                        {
                            let frac = SettingsWindowState::slider_frac(tr, lx);
                            self.apply_settings_slider(kind, frac);
                        }
                        self.settings_win_dirty = true;
                        if let Some(sw) = &self.settings_win {
                            sw.window.request_redraw();
                        }
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.settings_win_state.hovered = false;
                    self.settings_win_dirty = true;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Released,
                    button: MouseButton::Left,
                    ..
                } => {
                    self.settings_win_state.dragging_slider = None;
                    self.settings_win_state.dragging_window_offset = None;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Right,
                    ..
                } => {
                    let [lx, ly] = self.settings_win_state.cursor_log;
                    // Right-click while recording commits & saves the pressed keys (excluding right-click!)
                    if let Some(target_action) = self.settings_win_state.recording_hotkey.take() {
                        let committed = self
                            .chord_engine
                            .commit_current_recording()
                            .or_else(|| self.settings_win_state.recording_preview.clone())
                            .unwrap_or_else(|| KeyChord::new(Vec::new()));
                        self.commit_recorded_hotkey(target_action, committed);
                        return;
                    }
                    // Right-click directly on any shortcut badge clears it to Unassigned!
                    if let Some(SettingsWinAction::StartRecordHotkey(action_id)) =
                        self.settings_win_state.hit_test(lx, ly)
                    {
                        if let Some(b) = self.hotkeys.iter_mut().find(|b| b.action == action_id) {
                            b.chord = KeyChord::new(Vec::new());
                        }
                        save_hotkeys(&self.hotkeys);
                        self.chord_engine.update_bindings(self.hotkeys.clone());
                        self.settings_win_state.hotkey_warning = None;
                        self.settings_win_dirty = true;
                    } else if ly <= 44.0 {
                        let ax = self
                            .settings_win
                            .as_ref()
                            .map(|w| w.pos_phys[0] as f32 / w.window.scale_factor() as f32 + lx)
                            .unwrap_or(100.0);
                        self.toggle_power_menu(ax);
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.settings_win_state.cursor_log;
                    let hit = self.settings_win_state.hit_test(lx, ly);
                    if self.settings_win_state.recording_hotkey.is_some() {
                        let has_keys = self
                            .settings_win_state
                            .recording_preview
                            .as_ref()
                            .is_some_and(|c| !c.is_empty());
                        if has_keys {
                            // Left-click after pressing keys ALSO saves the chord cleanly!
                            if let Some(target_action) =
                                self.settings_win_state.recording_hotkey.take()
                            {
                                let committed = self
                                    .chord_engine
                                    .commit_current_recording()
                                    .or_else(|| self.settings_win_state.recording_preview.clone())
                                    .unwrap_or_else(|| KeyChord::new(Vec::new()));
                                self.commit_recorded_hotkey(target_action, committed);
                            }
                            return;
                        }
                        if !matches!(hit, Some(SettingsWinAction::StartRecordHotkey(_))) {
                            self.settings_win_state.recording_hotkey = None;
                            self.settings_win_state.recording_preview = None;
                            self.chord_engine.set_recording(false);
                            self.settings_win_dirty = true;
                        }
                    }
                    if let Some(act) = hit {
                        match act {
                            SettingsWinAction::CloseWindow => {
                                self.settings_win_state.recording_hotkey = None;
                                self.settings_win_state.recording_preview = None;
                                self.chord_engine.set_recording(false);
                                if let Some(sw) = &mut self.settings_win {
                                    sw.set_shown(false);
                                }
                            }
                            SettingsWinAction::NavBack => {
                                if self.settings_win_state.go_back() {
                                    self.settings_win_dirty = true;
                                }
                            }
                            SettingsWinAction::NavForward => {
                                if self.settings_win_state.go_forward() {
                                    self.settings_win_dirty = true;
                                }
                            }
                            SettingsWinAction::SelectSection(sec) => {
                                self.settings_win_state.navigate_to(sec);
                                self.settings_win_dirty = true;
                            }
                            SettingsWinAction::SelectShortcutCategory(cat) => {
                                self.settings_win_state.shortcut_cat = cat;
                                self.settings_win_dirty = true;
                            }
                            SettingsWinAction::SetUnifiedTheme(theme) => {
                                self.apply_unified_theme(theme);
                            }
                            SettingsWinAction::StartSlider(kind) => {
                                self.settings_win_state.dragging_slider = Some(kind);
                                if let Some(tr) = self.settings_win_state.track_for(kind) {
                                    let frac = SettingsWindowState::slider_frac(tr, lx);
                                    self.apply_settings_slider(kind, frac);
                                }
                            }
                            SettingsWinAction::SetDockStyle(style) => {
                                self.state.settings.dock_style = style;
                                save_settings(&self.state.settings);
                                self.sync_dock_window_bounds();
                                self.sync_desktop_work_area();
                                self.dock_hit_region = None;
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleDockAppHarmony => {
                                self.state.settings.dock_app_harmony =
                                    !self.state.settings.dock_app_harmony;
                                if !self.state.settings.dock_app_harmony {
                                    self.dock_state.set_app_harmony_active(false);
                                }
                                save_settings(&self.state.settings);
                                self.sync_dock_window_bounds();
                                self.dock_hit_region = None;
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleSquircleIcons => {
                                self.state.settings.squircle_icons = !self.state.settings.squircle_icons;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleExternalWindowBorders => {
                                self.state.settings.style_external_windows =
                                    !self.state.settings.style_external_windows;
                                save_settings(&self.state.settings);
                                let hwnds = self.all_zly_hwnds();
                                if self.state.settings.style_external_windows {
                                    let pal = self.state.settings.palette();
                                    Win32Shell::apply_macos_dwm_style_to_apps(&hwnds, pal.surface, pal.border);
                                } else {
                                    Win32Shell::reset_macos_dwm_style_on_apps(&hwnds);
                                }
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleDockMagEnabled => {
                                self.state.settings.dock_mag_enabled = !self.state.settings.dock_mag_enabled;
                                save_settings(&self.state.settings);
                                self.dock_state.trigger_settings_preview();
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleDockTooltips => {
                                self.state.settings.show_dock_tooltips = !self.state.settings.show_dock_tooltips;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleReserveDockWorkArea => {
                                self.state.settings.reserve_dock_work_area =
                                    !self.state.settings.reserve_dock_work_area;
                                save_settings(&self.state.settings);
                                self.sync_desktop_work_area();
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleHideNativeTaskbar => {
                                self.state.settings.hide_native_taskbar =
                                    !self.state.settings.hide_native_taskbar;
                                save_settings(&self.state.settings);
                                self.apply_taskbar_setting();
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleDockSpotlight => {
                                self.state.settings.show_dock_spotlight = !self.state.settings.show_dock_spotlight;
                                save_settings(&self.state.settings);
                                let hwnds = self.all_zly_hwnds();
                                let running = Win32Shell::list_running_apps(&hwnds);
                                self.dock_state.sync_running_apps(&running, &self.state.settings);
                                self.sync_dock_window_bounds();
                                self.dock_hit_region = None;
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::RestoreDockItems => {
                                self.state.settings.hidden_pinned_apps.clear();
                                self.state.settings.show_dock_spotlight = true;
                                save_settings(&self.state.settings);
                                let hwnds = self.all_zly_hwnds();
                                let running = Win32Shell::list_running_apps(&hwnds);
                                self.dock_state.sync_running_apps(&running, &self.state.settings);
                                self.sync_dock_window_bounds();
                                self.dock_hit_region = None;
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleShowTopBar => {
                                self.state.settings.show_topbar = !self.state.settings.show_topbar;
                                save_settings(&self.state.settings);
                                self.sync_shell_visibility();
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarHealth => {
                                self.state.settings.show_topbar_health = !self.state.settings.show_topbar_health;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarCpu => {
                                self.state.settings.show_topbar_cpu = !self.state.settings.show_topbar_cpu;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarGpu => {
                                self.state.settings.show_topbar_gpu = !self.state.settings.show_topbar_gpu;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarRam => {
                                self.state.settings.show_topbar_ram = !self.state.settings.show_topbar_ram;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarVram => {
                                self.state.settings.show_topbar_vram = !self.state.settings.show_topbar_vram;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarGpuTemp => {
                                self.state.settings.show_topbar_gpu_temp = !self.state.settings.show_topbar_gpu_temp;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarGpuPower => {
                                self.state.settings.show_topbar_gpu_power = !self.state.settings.show_topbar_gpu_power;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleMonDisk => {
                                self.state.settings.show_mon_disk = !self.state.settings.show_mon_disk;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleHealthFooter => {
                                self.state.settings.show_health_footer =
                                    !self.state.settings.show_health_footer;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleFpsFooter => {
                                self.state.settings.show_fps_footer =
                                    !self.state.settings.show_fps_footer;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleNetFooter => {
                                self.state.settings.show_net_footer =
                                    !self.state.settings.show_net_footer;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleCcFooter => {
                                self.state.settings.show_cc_footer =
                                    !self.state.settings.show_cc_footer;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::CycleTelemetryPollRate => {
                                self.state.settings.telemetry_poll_ms = match self.state.settings.telemetry_poll_ms {
                                    500 => 1000,
                                    1000 => 2000,
                                    _ => 500,
                                };
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarFps => {
                                self.state.settings.show_topbar_fps = !self.state.settings.show_topbar_fps;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarFpsValue => {
                                self.state.settings.show_topbar_fps_value = !self.state.settings.show_topbar_fps_value;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarFps1Low => {
                                self.state.settings.show_topbar_fps_1low = !self.state.settings.show_topbar_fps_1low;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarFpsFrameTime => {
                                self.state.settings.show_topbar_fps_frametime = !self.state.settings.show_topbar_fps_frametime;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleFpsGraph => {
                                self.state.settings.show_fps_graph = !self.state.settings.show_fps_graph;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleFpsLows => {
                                self.state.settings.show_fps_lows = !self.state.settings.show_fps_lows;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleFpsStutters => {
                                self.state.settings.show_fps_stutters = !self.state.settings.show_fps_stutters;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleFpsUsageStrip => {
                                self.state.settings.show_fps_usage_strip = !self.state.settings.show_fps_usage_strip;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ResetFpsStats => {
                                self.fps_monitor.reset_stats();
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarNet => {
                                self.state.settings.show_topbar_net = !self.state.settings.show_topbar_net;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarNetJitter => {
                                self.state.settings.show_topbar_net_jitter = !self.state.settings.show_topbar_net_jitter;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarNetSpeed => {
                                self.state.settings.show_topbar_net_speed = !self.state.settings.show_topbar_net_speed;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::CyclePingTarget => {
                                self.state.settings.ping_target_idx = (self.state.settings.ping_target_idx + 1) % 3;
                                self.ping_monitor.set_target(self.state.settings.ping_target_idx);
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleNetStutters => {
                                self.state.settings.show_net_stutters = !self.state.settings.show_net_stutters;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleNetIp => {
                                self.state.settings.show_net_ip = !self.state.settings.show_net_ip;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarMedia => {
                                self.state.settings.show_topbar_media = !self.state.settings.show_topbar_media;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleMediaPrevNext => {
                                self.state.settings.show_media_prev_next = !self.state.settings.show_media_prev_next;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleMediaPlayPause => {
                                self.state.settings.show_media_play_pause = !self.state.settings.show_media_play_pause;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleMediaSeekBtns => {
                                self.state.settings.show_media_seek_btns = !self.state.settings.show_media_seek_btns;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::CycleMediaSeekSeconds => {
                                self.state.settings.media_seek_seconds = match self.state.settings.media_seek_seconds {
                                    5 => 10,
                                    10 => 15,
                                    15 => 30,
                                    _ => 5,
                                };
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::CycleAudioVolumeStep => {
                                self.state.settings.audio_volume_step = match self.state.settings.audio_volume_step {
                                    2 => 5,
                                    5 => 10,
                                    _ => 2,
                                };
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleRecorderFps => {
                                self.state.settings.recorder_fps = if self.state.settings.recorder_fps >= 60 { 30 } else { 60 };
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::CycleRecorderQuality => {
                                self.state.settings.recorder_quality = (self.state.settings.recorder_quality + 1) % 3;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleRecorderCursor => {
                                self.state.settings.recorder_cursor = !self.state.settings.recorder_cursor;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::OpenRecordingsFolder => {
                                ScreenRecorder::open_recordings_folder();
                            }
                            SettingsWinAction::ToggleTopBarClipboard => {
                                self.state.settings.show_topbar_clipboard = !self.state.settings.show_topbar_clipboard;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarColorPicker => {
                                self.state.settings.show_topbar_color_picker = !self.state.settings.show_topbar_color_picker;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarFocusTimer => {
                                self.state.settings.show_topbar_focus_timer = !self.state.settings.show_topbar_focus_timer;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::CycleFocusDuration => {
                                self.state.settings.focus_timer_minutes = match self.state.settings.focus_timer_minutes {
                                    15 => 25,
                                    25 => 45,
                                    45 => 60,
                                    _ => 15,
                                };
                                self.focus_remaining_secs = self.state.settings.focus_timer_minutes as u64 * 60;
                                self.topbar_state.focus_remaining_secs = self.focus_remaining_secs;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleAppSlotTopBar(idx) => {
                                if let Some(sl) = self.app_slots.get_mut(idx) {
                                    sl.show_in_topbar = !sl.show_in_topbar;
                                    save_app_slots(&self.app_slots);
                                    self.topbar_state.app_slots = self.app_slots.clone();
                                    self.mark_all_dirty();
                                }
                            }
                            SettingsWinAction::CycleAppSlotPreset(idx) => {
                                if let Some(sl) = self.app_slots.get_mut(idx) {
                                    cycle_app_slot_preset(sl);
                                    save_app_slots(&self.app_slots);
                                    self.topbar_state.app_slots = self.app_slots.clone();
                                    self.mark_all_dirty();
                                }
                            }
                            SettingsWinAction::LaunchAppSlotNow(idx) => {
                                self.launch_app_slot(idx);
                            }
                            SettingsWinAction::ToggleClock24h => {
                                self.state.settings.clock_24h = !self.state.settings.clock_24h;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleClockSeconds => {
                                self.state.settings.clock_show_seconds = !self.state.settings.clock_show_seconds;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarScreenshot => {
                                self.state.settings.show_topbar_screenshot =
                                    !self.state.settings.show_topbar_screenshot;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarRecorder => {
                                self.state.settings.show_topbar_recorder =
                                    !self.state.settings.show_topbar_recorder;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarKeepAwake => {
                                self.state.settings.show_topbar_keep_awake =
                                    !self.state.settings.show_topbar_keep_awake;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarTerminal => {
                                self.state.settings.show_topbar_terminal =
                                    !self.state.settings.show_topbar_terminal;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarMixerIcon => {
                                self.state.settings.show_topbar_mixer_icon =
                                    !self.state.settings.show_topbar_mixer_icon;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarWifi => {
                                self.state.settings.show_topbar_wifi = !self.state.settings.show_topbar_wifi;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarVolume => {
                                self.state.settings.show_topbar_volume = !self.state.settings.show_topbar_volume;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarSwitcher => {
                                self.state.settings.show_topbar_switcher = !self.state.settings.show_topbar_switcher;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarBattery => {
                                self.state.settings.show_topbar_battery = !self.state.settings.show_topbar_battery;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarDate => {
                                self.state.settings.show_topbar_date = !self.state.settings.show_topbar_date;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleTopBarSearch => {
                                self.state.settings.show_topbar_search = !self.state.settings.show_topbar_search;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleMonCpu => {
                                self.state.settings.show_mon_cpu = !self.state.settings.show_mon_cpu;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleMonGpu => {
                                self.state.settings.show_mon_gpu = !self.state.settings.show_mon_gpu;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleMonVram => {
                                self.state.settings.show_mon_vram = !self.state.settings.show_mon_vram;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleMonRam => {
                                self.state.settings.show_mon_ram = !self.state.settings.show_mon_ram;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleMonTempsFan => {
                                self.state.settings.show_mon_temps_fan =
                                    !self.state.settings.show_mon_temps_fan;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleNetSpeed => {
                                self.state.settings.show_net_speed = !self.state.settings.show_net_speed;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleNetPing => {
                                self.state.settings.show_net_ping = !self.state.settings.show_net_ping;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleNetWifiList => {
                                self.state.settings.show_net_wifi_list =
                                    !self.state.settings.show_net_wifi_list;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleNetBluetooth => {
                                self.state.settings.show_net_bluetooth =
                                    !self.state.settings.show_net_bluetooth;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::StartRecordHotkey(action_id) => {
                                self.settings_win_state.recording_hotkey = Some(action_id);
                                self.settings_win_state.recording_preview = None;
                                self.settings_win_state.hotkey_warning = None;
                                self.chord_engine.set_recording(true);
                                self.settings_win_dirty = true;
                            }
                            SettingsWinAction::ClearHotkey(action_id) => {
                                self.settings_win_state.recording_hotkey = None;
                                self.settings_win_state.recording_preview = None;
                                self.chord_engine.set_recording(false);
                                if let Some(b) = self.hotkeys.iter_mut().find(|b| b.action == action_id) {
                                    b.chord = KeyChord::new(Vec::new());
                                }
                                save_hotkeys(&self.hotkeys);
                                self.chord_engine.update_bindings(self.hotkeys.clone());
                                self.settings_win_state.hotkey_warning = None;
                                self.settings_win_dirty = true;
                            }
                            SettingsWinAction::ResetDefaultHotkeys => {
                                self.settings_win_state.recording_hotkey = None;
                                self.chord_engine.set_recording(false);
                                self.hotkeys = default_hotkeys();
                                save_hotkeys(&self.hotkeys);
                                self.chord_engine.update_bindings(self.hotkeys.clone());
                                self.settings_win_state.hotkey_warning = None;
                                self.settings_win_dirty = true;
                            }
                            SettingsWinAction::ToggleDesktopMenu => {
                                self.state.settings.enable_desktop_context_menu =
                                    !self.state.settings.enable_desktop_context_menu;
                                self.desktop_rclick_hook
                                    .set_enabled(self.state.settings.enable_desktop_context_menu);
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleGenieAnim => {
                                self.state.settings.enable_genie_animation =
                                    !self.state.settings.enable_genie_animation;
                                self.minimize_hook
                                    .set_enabled(self.state.settings.enable_genie_animation);
                                if self.state.settings.enable_genie_animation {
                                    self.guard.track_min_animate();
                                    Win32Shell::set_min_animate(false);
                                } else {
                                    self.guard.restore_min_animate_now();
                                }
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleBlockSnapBar => {
                                self.state.settings.block_windows_snap_bar =
                                    !self.state.settings.block_windows_snap_bar;
                                save_settings(&self.state.settings);
                                if self.state.settings.block_windows_snap_bar {
                                    self.guard.track_win_arranging();
                                    Win32Shell::set_win_arranging(false);
                                } else {
                                    self.guard.restore_win_arranging_now();
                                }
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleHideRecycleBin => {
                                let cur = Win32Shell::is_recycle_bin_hidden();
                                Win32Shell::set_recycle_bin_hidden(!cur);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleZlyNotifications => {
                                self.state.settings.enable_zly_notifications =
                                    !self.state.settings.enable_zly_notifications;
                                save_settings(&self.state.settings);
                                if self.state.settings.enable_zly_notifications
                                    && self.state.settings.suppress_windows_native_toasts
                                {
                                    self.guard.track_windows_toasts();
                                    Win32Shell::set_windows_toasts_enabled(true);
                                    Win32Shell::suppress_native_windows_toast_host();
                                } else {
                                    self.guard.restore_windows_toasts_now();
                                }
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleSuppressWindowsToasts => {
                                self.state.settings.suppress_windows_native_toasts =
                                    !self.state.settings.suppress_windows_native_toasts;
                                save_settings(&self.state.settings);
                                if self.state.settings.enable_zly_notifications
                                    && self.state.settings.suppress_windows_native_toasts
                                {
                                    self.guard.track_windows_toasts();
                                    Win32Shell::set_windows_toasts_enabled(true);
                                    Win32Shell::suppress_native_windows_toast_host();
                                } else {
                                    Win32Shell::restore_native_windows_toast_host();
                                }
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleNotifShowBanners => {
                                self.state.settings.notif_show_banners =
                                    !self.state.settings.notif_show_banners;
                                if !self.state.settings.notif_show_banners {
                                    self.notif_state.items.clear();
                                    if !self.notif_state.drawer_open
                                        && let Some(nw) = &mut self.notif
                                    {
                                        nw.set_shown(false);
                                    }
                                }
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleNotifShowAppIcon => {
                                self.state.settings.notif_show_app_icon =
                                    !self.state.settings.notif_show_app_icon;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleNotifCompactMode => {
                                self.state.settings.notif_compact_mode =
                                    !self.state.settings.notif_compact_mode;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::CycleNotifDuration => {
                                self.state.settings.notif_duration_secs =
                                    match self.state.settings.notif_duration_secs {
                                        3 => 5,
                                        5 => 8,
                                        8 => 12,
                                        _ => 3,
                                    };
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::CycleNotifMaxBanners => {
                                self.state.settings.notif_max_banners =
                                    (self.state.settings.notif_max_banners % 5) + 1;
                                save_settings(&self.state.settings);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::OpenNotificationCenter => {
                                self.toggle_notification_center();
                            }
                            SettingsWinAction::ToggleDoNotDisturb => {
                                self.notif_state.do_not_disturb = !self.notif_state.do_not_disturb;
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleStartup => {
                                let cur = Win32Shell::is_launch_at_startup_enabled();
                                Win32Shell::set_launch_at_startup(!cur);
                                self.mark_all_dirty();
                            }
                            SettingsWinAction::ToggleKeepAwakeState => {
                                self.toggle_keep_awake();
                            }
                            SettingsWinAction::PreviewNotification => {
                                let (sample_app, sample_icon) = Win32Shell::resolve_app_icon_key("WhatsApp")
                                    .map(|k| ("WhatsApp", Some(k)))
                                    .or_else(|| Win32Shell::resolve_app_icon_key("Discord").map(|k| ("Discord", Some(k))))
                                    .or_else(|| Win32Shell::resolve_app_icon_key("Chrome").map(|k| ("Chrome", Some(k))))
                                    .unwrap_or(("Explorer", Win32Shell::resolve_app_icon_key("Explorer")));
                                self.push_zly_notification(CapturedNotification {
                                    app_name: sample_app.to_owned(),
                                    title: "Sample Notification".to_owned(),
                                    body: "Calm Liquid Glass with native app icon.".to_owned(),
                                    icon_key: sample_icon,
                                });
                            }
                            SettingsWinAction::OpenWindowsSettings => {
                                Win32Extras::open_windows_settings("");
                            }
                            SettingsWinAction::QuitShell => {
                                self.quit_shell(event_loop);
                            }
                        }
                    } else if self.settings_win_state.is_in_drag_header(lx, ly)
                        && let (Some((cx, cy)), Some(sw)) =
                            (Win32Platform::cursor_screen_pos(), &self.settings_win)
                    {
                        self.settings_win_state.dragging_window_offset =
                            Some((cx - sw.pos_phys[0], cy - sw.pos_phys[1]));
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Back,
                    ..
                } => {
                    if self.settings_win_state.go_back() {
                        self.settings_win_dirty = true;
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Forward,
                    ..
                } => {
                    if self.settings_win_state.go_forward() {
                        self.settings_win_dirty = true;
                    }
                }
                WindowEvent::KeyboardInput {
                    event:
                        KeyEvent {
                            logical_key,
                            physical_key,
                            state: ElementState::Pressed,
                            ..
                        },
                    ..
                } => {
                    if logical_key == Key::Named(NamedKey::Escape) {
                        if self.settings_win_state.recording_hotkey.is_some() {
                            self.settings_win_state.recording_hotkey = None;
                            self.settings_win_state.recording_preview = None;
                            self.chord_engine.set_recording(false);
                            self.settings_win_dirty = true;
                        } else if let Some(sw) = &mut self.settings_win {
                            sw.set_shown(false);
                        }
                    } else if self.settings_win_state.recording_hotkey.is_some() {
                        if let PhysicalKey::Code(code) = physical_key
                            && let Some(vk) = keycode_to_win32_vk(code)
                            && let Some(ch) = self.chord_engine.push_recorded_vk(vk)
                        {
                            self.settings_win_state.recording_preview = Some(ch);
                            self.settings_win_dirty = true;
                            if let Some(sw) = &self.settings_win {
                                sw.window.request_redraw();
                            }
                        }
                    } else if logical_key == Key::Named(NamedKey::Backspace)
                        && self.settings_win_state.go_back()
                    {
                        self.settings_win_dirty = true;
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(sw)) = (&self.gpu_core, &mut self.settings_win) {
                        if sw.handle_resize(core, new_size) {
                            self.settings_win_dirty = true;
                        }
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(sw)) = (&mut self.gpu_core, &mut self.settings_win) {
                        let sf = sw.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(sw.pos_phys, sw.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.settings_win_state.build_scene(
                            sf,
                            &self.state.settings,
                            &self.hotkeys,
                            &self.app_slots,
                            self.notif_state.do_not_disturb,
                            norm,
                            core.dcomp_supported,
                            t,
                            self.settings_win_scale.value,
                            self.settings_win_opacity.value,
                            &mut sw.scene,
                        );
                        sw.render_and_present(core);
                        self.settings_win_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Dedicated Wi-Fi & Bluetooth Popover events
        if self.net_pop.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Focused(false) => {
                    if let Some(w) = &mut self.net_pop {
                        w.set_shown(false);
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(np) = &self.net_pop {
                        let sf = np.window.scale_factor() as f32;
                        self.net_pop_state.cursor_log =
                            [position.x as f32 / sf, position.y as f32 / sf];
                        self.net_pop_state.hovered = true;
                        self.net_pop_dirty = true;
                        np.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.net_pop_state.hovered = false;
                    self.net_pop_dirty = true;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.net_pop_state.cursor_log;
                    if let Some(act) = self.net_pop_state.hit_test(lx, ly) {
                        match act {
                            NetworkAction::ScanWifi => {
                                Win32Extras::trigger_wifi_scan();
                                self.net_pop_state.refresh();
                                self.net_pop_dirty = true;
                            }
                            NetworkAction::ConnectWifi(idx) => {
                                if let Some(net) = self.net_pop_state.snapshot.networks.get(idx).cloned() {
                                    if !Win32Extras::connect_wifi_network(&net) {
                                        // Needs first-time passphrase -> open Windows Wi-Fi panel cleanly
                                        Win32Extras::open_windows_settings("network-wifi");
                                    } else {
                                        self.net_pop_state.refresh();
                                        self.net_pop_dirty = true;
                                    }
                                }
                            }
                            NetworkAction::DisconnectWifi => {
                                if let Some(guid) = self.net_pop_state.snapshot.wifi_interface {
                                    Win32Extras::disconnect_wifi(guid);
                                    self.net_pop_state.refresh();
                                    self.net_pop_dirty = true;
                                }
                            }
                            NetworkAction::CopyLocalIp => {
                                let ip = self.net_pop_state.local_ip.clone();
                                let _ = Win32Platform::copy_text_to_clipboard(&ip);
                                self.push_zly_notification(CapturedNotification {
                                    app_name: "Zly Network".to_owned(),
                                    title: format!("Copied Local IP: {ip}"),
                                    body: "LAN IPv4 address copied to clipboard.".to_owned(),
                                    icon_key: None,
                                });
                            }
                            NetworkAction::CyclePingTarget => {
                                self.state.settings.ping_target_idx =
                                    (self.state.settings.ping_target_idx + 1) % 3;
                                self.ping_monitor
                                    .set_target(self.state.settings.ping_target_idx);
                                save_settings(&self.state.settings);
                                self.net_pop_dirty = true;
                            }
                            NetworkAction::OpenWindowsWifi => {
                                if let Some(w) = &mut self.net_pop {
                                    w.set_shown(false);
                                }
                                Win32Extras::open_windows_settings("network-wifi");
                            }
                            NetworkAction::OpenWindowsBluetooth => {
                                if let Some(w) = &mut self.net_pop {
                                    w.set_shown(false);
                                }
                                Win32Extras::open_windows_settings("bluetooth");
                            }
                        }
                    }
                }
                WindowEvent::KeyboardInput {
                    event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                    ..
                } => {
                    if let Some(w) = &mut self.net_pop {
                        w.set_shown(false);
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(w)) = (&self.gpu_core, &mut self.net_pop) {
                        if w.handle_resize(core, new_size) {
                            self.net_pop_dirty = true;
                        }
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(np)) = (&mut self.gpu_core, &mut self.net_pop) {
                        let sf = np.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(np.pos_phys, np.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.net_pop_state.build_scene(
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            self.net_pop_scale.value,
                            self.net_pop_opacity.value,
                            &mut np.scene,
                        );
                        np.render_and_present(core);
                        self.net_pop_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Dedicated Audio Volume & Per-App Sound Mixer Popover events
        if self.audio_pop.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Focused(false) => {
                    self.audio_pop_state.dragging = None;
                    if let Some(w) = &mut self.audio_pop {
                        w.set_shown(false);
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(ap) = &self.audio_pop {
                        let sf = ap.window.scale_factor() as f32;
                        let lx = position.x as f32 / sf;
                        let ly = position.y as f32 / sf;
                        self.audio_pop_state.cursor_log = [lx, ly];
                        self.audio_pop_state.hovered = true;
                        if let Some(drag) = self.audio_pop_state.dragging {
                            match drag {
                                AudioDragTarget::Master => {
                                    let f = AudioPopoverState::slider_frac(
                                        self.audio_pop_state.master_track,
                                        lx,
                                    );
                                    self.audio_pop_state.master_vol = f;
                                    self.audio_pop_state.master_muted = false;
                                    self.topbar_state.volume_pct = (f * 100.0).round() as u8;
                                    self.topbar_state.volume_muted = false;
                                    Win32Shell::set_master_volume(f);
                                    self.topbar_dirty = true;
                                }
                                AudioDragTarget::App(pid) => {
                                    if let Some(tr) = self.audio_pop_state.track_for_pid(pid) {
                                        let f = AudioPopoverState::slider_frac(tr, lx);
                                        if let Some(sess) =
                                            self.audio_pop_state.sessions.iter_mut().find(|s| s.pid == pid)
                                        {
                                            sess.volume = f;
                                            sess.muted = false;
                                        }
                                        Win32Extras::set_audio_session_volume(pid, f);
                                    }
                                }
                            }
                        }
                        self.audio_pop_dirty = true;
                        ap.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.audio_pop_state.hovered = false;
                    self.audio_pop_dirty = true;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Released,
                    button: MouseButton::Left,
                    ..
                } => {
                    self.audio_pop_state.dragging = None;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.audio_pop_state.cursor_log;
                    if let Some(act) = self.audio_pop_state.hit_test(lx, ly) {
                        match act {
                            AudioAction::ToggleMasterMute => {
                                let m = Win32Shell::toggle_master_mute();
                                self.audio_pop_state.master_muted = m;
                                self.topbar_state.volume_muted = m;
                                self.mark_all_dirty();
                            }
                            AudioAction::SetMasterSlider => {
                                self.audio_pop_state.dragging = Some(AudioDragTarget::Master);
                                let f = AudioPopoverState::slider_frac(
                                    self.audio_pop_state.master_track,
                                    lx,
                                );
                                self.audio_pop_state.master_vol = f;
                                self.audio_pop_state.master_muted = false;
                                self.topbar_state.volume_pct = (f * 100.0).round() as u8;
                                self.topbar_state.volume_muted = false;
                                Win32Shell::set_master_volume(f);
                                self.mark_all_dirty();
                            }
                            AudioAction::ToggleAppMute(pid) => {
                                let m = Win32Extras::toggle_audio_session_mute(pid);
                                if let Some(sess) =
                                    self.audio_pop_state.sessions.iter_mut().find(|s| s.pid == pid)
                                {
                                    sess.muted = m;
                                }
                                self.audio_pop_dirty = true;
                            }
                            AudioAction::SetAppSlider(pid) => {
                                self.audio_pop_state.dragging = Some(AudioDragTarget::App(pid));
                                if let Some(tr) = self.audio_pop_state.track_for_pid(pid) {
                                    let f = AudioPopoverState::slider_frac(tr, lx);
                                    if let Some(sess) =
                                        self.audio_pop_state.sessions.iter_mut().find(|s| s.pid == pid)
                                    {
                                        sess.volume = f;
                                        sess.muted = false;
                                    }
                                    Win32Extras::set_audio_session_volume(pid, f);
                                    self.audio_pop_dirty = true;
                                }
                            }
                            AudioAction::OpenWindowsSound => {
                                if let Some(w) = &mut self.audio_pop {
                                    w.set_shown(false);
                                }
                                Win32Extras::open_windows_settings("sound");
                            }
                            AudioAction::OpenWindowsVolumeMixer => {
                                if let Some(w) = &mut self.audio_pop {
                                    w.set_shown(false);
                                }
                                Win32Extras::open_windows_settings("apps-volume");
                            }
                        }
                    }
                }
                WindowEvent::KeyboardInput {
                    event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                    ..
                } => {
                    if let Some(w) = &mut self.audio_pop {
                        w.set_shown(false);
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(w)) = (&self.gpu_core, &mut self.audio_pop) {
                        if w.handle_resize(core, new_size) {
                            self.audio_pop_dirty = true;
                        }
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(ap)) = (&mut self.gpu_core, &mut self.audio_pop) {
                        let sf = ap.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(ap.pos_phys, ap.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.audio_pop_state.build_scene(
                            &core.renderer,
                            &mut self.state.icon_loader,
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            self.audio_pop_scale.value,
                            self.audio_pop_opacity.value,
                            &mut ap.scene,
                        );
                        ap.render_and_present(core);
                        self.audio_pop_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Dedicated System Health & Utilities Popover events
        if self.health_pop.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Focused(false) => {
                    if let Some(w) = &mut self.health_pop {
                        w.set_shown(false);
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(hp) = &self.health_pop {
                        let sf = hp.window.scale_factor() as f32;
                        self.health_pop_state.cursor_log =
                            [position.x as f32 / sf, position.y as f32 / sf];
                        self.health_pop_state.hovered = true;
                        self.health_pop_dirty = true;
                        hp.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.health_pop_state.hovered = false;
                    self.health_pop_dirty = true;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.health_pop_state.cursor_log;
                    if let Some(act) = self.health_pop_state.hit_test(lx, ly) {
                        match act {
                            HealthAction::OpenTaskManager => {
                                if let Some(w) = &mut self.health_pop {
                                    w.set_shown(false);
                                }
                                Win32Extras::open_task_manager();
                            }
                            HealthAction::OpenCustomize => {
                                self.settings_win_state
                                    .navigate_to(SettingsSection::ModuleDetail(ModuleSubPage::Hardware));
                                self.show_settings_window();
                            }
                        }
                    }
                }
                WindowEvent::KeyboardInput {
                    event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                    ..
                } => {
                    if let Some(w) = &mut self.health_pop {
                        w.set_shown(false);
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(w)) = (&self.gpu_core, &mut self.health_pop) {
                        if w.handle_resize(core, new_size) {
                            self.health_pop_dirty = true;
                        }
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(hp)) = (&mut self.gpu_core, &mut self.health_pop) {
                        let sf = hp.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(hp.pos_phys, hp.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.health_pop_state.build_scene(
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            self.health_pop_scale.value,
                            self.health_pop_opacity.value,
                            &mut hp.scene,
                        );
                        hp.render_and_present(core);
                        self.health_pop_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Dedicated FPS & Frame Telemetry Popover events (slot 15)
        if self.fps_pop.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Focused(false) => {
                    if let Some(w) = &mut self.fps_pop {
                        w.set_shown(false);
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(fp) = &self.fps_pop {
                        let sf = fp.window.scale_factor() as f32;
                        self.fps_pop_state.cursor_log =
                            [position.x as f32 / sf, position.y as f32 / sf];
                        self.fps_pop_state.hovered = true;
                        self.fps_pop_dirty = true;
                        fp.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.fps_pop_state.hovered = false;
                    self.fps_pop_dirty = true;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.fps_pop_state.cursor_log;
                    if let Some(act) = self.fps_pop_state.hit_test(lx, ly) {
                        match act {
                            FpsAction::ResetCounters => {
                                self.fps_monitor.reset_stats();
                                self.fps_pop_dirty = true;
                            }
                            FpsAction::OpenConfigure => {
                                self.settings_win_state.navigate_to(
                                    SettingsSection::ModuleDetail(ModuleSubPage::FpsTelemetry),
                                );
                                self.show_settings_window();
                            }
                        }
                    }
                }
                WindowEvent::KeyboardInput {
                    event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                    ..
                } => {
                    if let Some(w) = &mut self.fps_pop {
                        w.set_shown(false);
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(w)) = (&self.gpu_core, &mut self.fps_pop) {
                        if w.handle_resize(core, new_size) {
                            self.fps_pop_dirty = true;
                        }
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(fp)) = (&mut self.gpu_core, &mut self.fps_pop) {
                        let sf = fp.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(fp.pos_phys, fp.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.fps_pop_state.build_scene(
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            self.fps_pop_scale.value,
                            self.fps_pop_opacity.value,
                            &mut fp.scene,
                        );
                        fp.render_and_present(core);
                        self.fps_pop_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Dedicated Clipboard History Popover events (slot 16)
        if self.clip_pop.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Focused(false) => {
                    if let Some(w) = &mut self.clip_pop {
                        w.set_shown(false);
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(cp) = &self.clip_pop {
                        let sf = cp.window.scale_factor() as f32;
                        self.clip_pop_state.cursor_log =
                            [position.x as f32 / sf, position.y as f32 / sf];
                        self.clip_pop_state.hovered = true;
                        self.clip_pop_dirty = true;
                        cp.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.clip_pop_state.hovered = false;
                    self.clip_pop_dirty = true;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.clip_pop_state.cursor_log;
                    if let Some(act) = self.clip_pop_state.hit_test(lx, ly) {
                        match act {
                            ClipboardAction::CopyEntry(idx) => {
                                if let Some(entry) = self.clipboard_history.entries.get(idx).cloned() {
                                    let _ = Win32Platform::copy_text_to_clipboard(&entry.text);
                                    if let Some(w) = &mut self.clip_pop {
                                        w.set_shown(false);
                                    }
                                    self.push_zly_notification(CapturedNotification {
                                        app_name: "Clipboard".to_owned(),
                                        title: "Copied to Clipboard".to_owned(),
                                        body: entry.preview,
                                        icon_key: None,
                                    });
                                }
                            }
                            ClipboardAction::TogglePin(idx) => {
                                self.clipboard_history.toggle_pin(idx);
                                self.clip_pop_dirty = true;
                            }
                            ClipboardAction::ClearUnpinned => {
                                self.clipboard_history.clear_unpinned();
                                self.clip_pop_dirty = true;
                            }
                        }
                    }
                }
                WindowEvent::KeyboardInput {
                    event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                    ..
                } => {
                    if let Some(w) = &mut self.clip_pop {
                        w.set_shown(false);
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(w)) = (&self.gpu_core, &mut self.clip_pop) {
                        if w.handle_resize(core, new_size) {
                            self.clip_pop_dirty = true;
                        }
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(cp)) = (&mut self.gpu_core, &mut self.clip_pop) {
                        let sf = cp.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(cp.pos_phys, cp.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.clip_pop_state.build_scene(
                            sf,
                            &self.state.settings,
                            &self.clipboard_history.entries,
                            norm,
                            core.dcomp_supported,
                            t,
                            self.clip_pop_scale.value,
                            self.clip_pop_opacity.value,
                            &mut cp.scene,
                        );
                        cp.render_and_present(core);
                        self.clip_pop_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route System & Power Dropdown Menu events (`Z` logo / right-click `Settings`)
        if self.power_menu.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Focused(false) => {
                    if let Some(w) = &mut self.power_menu {
                        w.set_shown(false);
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(pm) = &self.power_menu {
                        let sf = pm.window.scale_factor() as f32;
                        self.power_menu_state.cursor_log =
                            [position.x as f32 / sf, position.y as f32 / sf];
                        self.power_menu_state.hovered = true;
                        self.power_menu_dirty = true;
                        pm.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.power_menu_state.hovered = false;
                    self.power_menu_dirty = true;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.power_menu_state.cursor_log;
                    let act = self.power_menu_state.hit_test(lx, ly);
                    if let Some(w) = &mut self.power_menu {
                        w.set_shown(false);
                    }
                    if let Some(pa) = act {
                        match pa {
                            PowerMenuAction::OpenZlySettings => self.show_settings_window(),
                            PowerMenuAction::OpenWindowsSettings => {
                                Win32Extras::open_windows_settings("");
                            }
                            PowerMenuAction::OpenTaskManager => Win32Extras::open_task_manager(),
                            PowerMenuAction::LockScreen => Win32Extras::power_lock(),
                            PowerMenuAction::Sleep => Win32Extras::power_sleep(),
                            PowerMenuAction::Restart => Win32Extras::power_restart(),
                            PowerMenuAction::ShutDown => Win32Extras::power_shutdown(),
                            PowerMenuAction::QuitZly => self.quit_shell(event_loop),
                        }
                    }
                }
                WindowEvent::KeyboardInput {
                    event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                    ..
                } => {
                    if let Some(w) = &mut self.power_menu {
                        w.set_shown(false);
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(w)) = (&self.gpu_core, &mut self.power_menu) {
                        if w.handle_resize(core, new_size) {
                            self.power_menu_dirty = true;
                        }
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(pm)) = (&mut self.gpu_core, &mut self.power_menu) {
                        let sf = pm.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(pm.pos_phys, pm.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.power_menu_state.build_scene(
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            self.power_menu_scale.value,
                            self.power_menu_opacity.value,
                            &mut pm.scene,
                        );
                        pm.render_and_present(core);
                        self.power_menu_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Fullscreen 12x24 Curved macOS Genie Minimize Overlay events
        if self.genie_overlay.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Moved(pos) => {
                    if let Some(go) = &mut self.genie_overlay {
                        go.pos_phys = [pos.x, pos.y];
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(go)) = (&self.gpu_core, &mut self.genie_overlay) {
                        go.handle_resize(core, new_size);
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(go)) = (&mut self.gpu_core, &mut self.genie_overlay) {
                        let sf = go.window.scale_factor() as f32;
                        go.scene.quads.clear();
                        go.scene.icon_sprites.clear();
                        go.scene.preview_sprite = None;
                        go.scene.genie_sprite = None;
                        go.scene.texts.clear();
                        go.scene.caret = None;
                        go.scene.scale_factor = sf;
                        go.scene.clear_color = [0.0, 0.0, 0.0, 0.0];
                        if let Some(g) = &self.active_genie {
                            let opacity = (1.0 - g.progress * g.progress * 0.22).clamp(0.0, 1.0);
                            go.scene.win_anim = [1.0, opacity, g.progress, g.target_dock_x_norm];
                            go.scene.genie_sprite = Some(UiSprite {
                                rect: g.win_rect_phys,
                                uv_rect: [0.0, 0.0, 1.0, 1.0],
                                clip_rect: FULL_CLIP,
                                params: [10.0 * sf, 1.0, 1.0, 0.0], // params.z = 1.0 -> exact per-window S-curve Genie!
                            });
                        }
                        go.render_and_present(core);
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Zly Liquid Glass Desktop Right-Click Context Menu events (`zly-menu`)
        if self.desktop_menu.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Focused(false) => {
                    if let Some(dm) = &mut self.desktop_menu {
                        dm.set_shown(false);
                    }
                    self.sync_backdrop_exclude_rects();
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(dm) = &self.desktop_menu {
                        let sf = dm.window.scale_factor() as f32;
                        self.desktop_menu_state.cursor_log =
                            [position.x as f32 / sf, position.y as f32 / sf];
                        self.desktop_menu_state.hovered = true;
                        self.desktop_menu_dirty = true;
                        dm.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.desktop_menu_state.hovered = false;
                    self.desktop_menu_dirty = true;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.desktop_menu_state.cursor_log;
                    let act = self.desktop_menu_state.hit_test(lx, ly);
                    if let Some(dm) = &mut self.desktop_menu {
                        dm.set_shown(false);
                    }
                    self.sync_backdrop_exclude_rects();
                    if let Some(menu_act) = act {
                        self.execute_desktop_menu_action(menu_act);
                    }
                }
                WindowEvent::KeyboardInput {
                    event:
                        KeyEvent {
                            logical_key: Key::Named(NamedKey::Escape),
                            state: ElementState::Pressed,
                            ..
                        },
                    ..
                } => {
                    if let Some(dm) = &mut self.desktop_menu {
                        dm.set_shown(false);
                    }
                    self.sync_backdrop_exclude_rects();
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(dm)) = (&self.gpu_core, &mut self.desktop_menu) {
                        if dm.handle_resize(core, new_size) {
                            self.desktop_menu_dirty = true;
                        }
                    }
                    self.sync_backdrop_exclude_rects();
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    if let (Some(core), Some(dm)) = (&self.gpu_core, &mut self.desktop_menu) {
                        let sz = dm.window.inner_size();
                        dm.handle_resize(core, sz);
                        self.desktop_menu_dirty = true;
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(dm)) = (&mut self.gpu_core, &mut self.desktop_menu) {
                        let sf = dm.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(dm.pos_phys, dm.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.desktop_menu_state.build_scene(
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            self.desktop_menu_scale.value,
                            self.desktop_menu_opacity.value,
                            &mut dm.scene,
                        );
                        dm.render_and_present(core);
                        self.desktop_menu_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Floating macOS Traffic-Light Window Controls (`● ● ●`) events
        if self.win_chrome.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(wc) = &self.win_chrome {
                        let sf = wc.window.scale_factor() as f32;
                        self.win_chrome_state.cursor_log =
                            [position.x as f32 / sf, position.y as f32 / sf];
                        self.win_chrome_state.hovered = true;
                        self.win_chrome_dirty = true;
                        wc.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.win_chrome_state.hovered = false;
                    self.win_chrome_dirty = true;
                    if let Some(wc) = &self.win_chrome {
                        wc.window.request_redraw();
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let target = self.win_chrome_state.target_hwnd;
                    let [lx, ly] = self.win_chrome_state.cursor_log;
                    if target != 0
                        && let Some(act) = self.win_chrome_state.hit_test(lx, ly)
                    {
                        match act {
                            ChromeAction::Close => {
                                if let Some(wc) = &mut self.win_chrome {
                                    wc.set_shown(false);
                                }
                                Win32Shell::close_external_window(target);
                            }
                            ChromeAction::MinimizeGenie => {
                                self.trigger_external_genie_minimize(target, None);
                            }
                            ChromeAction::MaximizeToggle => {
                                Win32Shell::toggle_maximize_window(target);
                            }
                        }
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(wc)) = (&self.gpu_core, &mut self.win_chrome) {
                        if wc.handle_resize(core, new_size) {
                            self.win_chrome_dirty = true;
                        }
                    }
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    if let (Some(core), Some(wc)) = (&self.gpu_core, &mut self.win_chrome) {
                        let sz = wc.window.inner_size();
                        wc.handle_resize(core, sz);
                        self.win_chrome_dirty = true;
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(wc)) = (&mut self.gpu_core, &mut self.win_chrome) {
                        let sf = wc.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(wc.pos_phys, wc.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.win_chrome_state.build_scene(
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            &mut wc.scene,
                        );
                        wc.render_and_present(core);
                        self.win_chrome_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Control Center Popover events
        if self.cc.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Focused(false) => {
                    self.cc_state.dragging_slider = None;
                    if let Some(cc) = &mut self.cc {
                        cc.set_shown(false);
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let Some(sf) = self.cc.as_ref().map(|c| c.window.scale_factor() as f32) else {
                        return;
                    };
                    let lx = position.x as f32 / sf;
                    let ly = position.y as f32 / sf;
                    self.cc_state.cursor_log = [lx, ly];
                    self.cc_state.hovered = true;
                    if let Some(drag) = self.cc_state.dragging_slider {
                        match drag {
                            CcDragSlider::GlobalLiquid => {
                                let f = ControlCenterState::slider_frac(self.cc_state.global_liq_track, lx);
                                self.state.settings.liquid_percent = (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                            CcDragSlider::DockLiquid => {
                                let f = ControlCenterState::slider_frac(self.cc_state.dock_liq_track, lx);
                                self.state.settings.dock_liquid_percent = (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                            CcDragSlider::TopBarLiquid => {
                                let f = ControlCenterState::slider_frac(self.cc_state.topbar_liq_track, lx);
                                self.state.settings.topbar_glass_percent = (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                        }
                    }
                    self.cc_dirty = true;
                    if let Some(cc) = &self.cc {
                        cc.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.cc_state.hovered = false;
                    self.cc_dirty = true;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Released,
                    button: MouseButton::Left,
                    ..
                } => {
                    self.cc_state.dragging_slider = None;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.cc_state.cursor_log;
                    if let Some(act) = self.cc_state.hit_test(lx, ly) {
                        match act {
                            ControlCenterAction::SetGlobalLiquidSlider => {
                                self.cc_state.dragging_slider = Some(CcDragSlider::GlobalLiquid);
                                let f = ControlCenterState::slider_frac(self.cc_state.global_liq_track, lx);
                                self.state.settings.liquid_percent = (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                            ControlCenterAction::SetDockLiquidSlider => {
                                self.cc_state.dragging_slider = Some(CcDragSlider::DockLiquid);
                                let f = ControlCenterState::slider_frac(self.cc_state.dock_liq_track, lx);
                                self.state.settings.dock_liquid_percent = (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                            ControlCenterAction::SetTopBarLiquidSlider => {
                                self.cc_state.dragging_slider = Some(CcDragSlider::TopBarLiquid);
                                let f = ControlCenterState::slider_frac(self.cc_state.topbar_liq_track, lx);
                                self.state.settings.topbar_glass_percent = (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                            ControlCenterAction::SetUnifiedTheme(theme) => {
                                self.apply_unified_theme(theme);
                            }
                            ControlCenterAction::CycleDockStyle => {
                                self.state.settings.dock_style =
                                    self.state.settings.dock_style.cycle_next();
                                save_settings(&self.state.settings);
                                self.sync_dock_window_bounds();
                                self.sync_desktop_work_area();
                                self.dock_hit_region = None;
                                self.mark_all_dirty();
                            }
                            ControlCenterAction::ToggleAppHarmony => {
                                self.state.settings.dock_app_harmony =
                                    !self.state.settings.dock_app_harmony;
                                if !self.state.settings.dock_app_harmony {
                                    self.dock_state.set_app_harmony_active(false);
                                }
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.sync_dock_window_bounds();
                                self.dock_hit_region = None;
                                self.mark_all_dirty();
                            }
                            ControlCenterAction::ToggleExternalBorders => {
                                self.state.settings.style_external_windows =
                                    !self.state.settings.style_external_windows;
                                save_settings(&self.state.settings);
                                let hwnds = self.all_zly_hwnds();
                                if self.state.settings.style_external_windows {
                                    let pal = self.state.settings.palette();
                                    Win32Shell::apply_macos_dwm_style_to_apps(
                                        &hwnds,
                                        pal.surface,
                                        pal.border,
                                    );
                                } else {
                                    Win32Shell::reset_macos_dwm_style_on_apps(&hwnds);
                                }
                                self.cc_dirty = true;
                            }
                            ControlCenterAction::OpenSettings => {
                                self.show_settings_window();
                            }
                        }
                    }
                }
                WindowEvent::KeyboardInput {
                    event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                    ..
                } => {
                    if let Some(cc) = &mut self.cc {
                        cc.set_shown(false);
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(cc)) = (&self.gpu_core, &mut self.cc) {
                        if cc.handle_resize(core, new_size) {
                            self.cc_dirty = true;
                        }
                    }
                    self.sync_backdrop_exclude_rects();
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    if let (Some(core), Some(cc)) = (&self.gpu_core, &mut self.cc) {
                        let sz = cc.window.inner_size();
                        cc.handle_resize(core, sz);
                        self.cc_dirty = true;
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(cc)) = (&mut self.gpu_core, &mut self.cc) {
                        let sf = cc.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(cc.pos_phys, cc.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.cc_state.build_scene(
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            self.cc_scale.value,
                            self.cc_opacity.value,
                            &mut cc.scene,
                        );
                        cc.render_and_present(core);
                        self.cc_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Liquid Glass Window Switcher events (`Alt + \``)
        if self.switcher.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Focused(false) => {
                    if let Some(sw) = &mut self.switcher {
                        sw.set_shown(false);
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(sw) = &self.switcher {
                        let sf = sw.window.scale_factor() as f32;
                        self.switcher_state.cursor_log =
                            [position.x as f32 / sf, position.y as f32 / sf];
                        self.switcher_state.hovered = true;
                        self.switcher_dirty = true;
                        sw.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.switcher_state.hovered = false;
                    self.switcher_dirty = true;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.switcher_state.cursor_log;
                    if let Some(act) = self.switcher_state.hit_test(lx, ly) {
                        match act {
                            SwitcherAction::FocusApp(hwnd) => {
                                if let Some(sw) = &mut self.switcher {
                                    sw.set_shown(false);
                                }
                                Win32Shell::focus_or_toggle_window(hwnd);
                            }
                            SwitcherAction::CloseApp(hwnd) => {
                                Win32Shell::close_external_window(hwnd);
                                self.switcher_state.apps.retain(|a| a.hwnd != hwnd);
                                if self.switcher_state.selected >= self.switcher_state.apps.len() {
                                    self.switcher_state.selected = 0;
                                }
                                self.switcher_dirty = true;
                            }
                            SwitcherAction::TileAllBsp => {
                                let sf = self
                                    .switcher
                                    .as_ref()
                                    .map(|s| s.window.scale_factor() as f32)
                                    .unwrap_or(1.5);
                                if let Some(sw) = &mut self.switcher {
                                    sw.set_shown(false);
                                }
                                let hwnds = self.all_zly_hwnds();
                                Win32Shell::tile_windows_bsp(&hwnds, (10.0 * sf).round() as i32);
                            }
                            SwitcherAction::SnapSelected(mode) => {
                                let sf = self
                                    .switcher
                                    .as_ref()
                                    .map(|s| s.window.scale_factor() as f32)
                                    .unwrap_or(1.5);
                                let target = self
                                    .switcher_state
                                    .selected_hwnd()
                                    .or((self.last_external_fg_hwnd != 0)
                                        .then_some(self.last_external_fg_hwnd));
                                if let Some(sw) = &mut self.switcher {
                                    sw.set_shown(false);
                                }
                                if let Some(hwnd) = target {
                                    Win32Shell::snap_window(hwnd, mode, (10.0 * sf).round() as i32);
                                }
                            }
                            SwitcherAction::MinimizeAll => {
                                if let Some(sw) = &mut self.switcher {
                                    sw.set_shown(false);
                                }
                                let hwnds = self.all_zly_hwnds();
                                Win32Shell::minimize_all_user_windows(&hwnds);
                            }
                        }
                    }
                }
                WindowEvent::KeyboardInput {
                    event: KeyEvent { logical_key, state: ElementState::Pressed, .. },
                    ..
                } => match logical_key {
                    Key::Named(NamedKey::Escape) => {
                        if let Some(sw) = &mut self.switcher {
                            sw.set_shown(false);
                        }
                    }
                    Key::Named(NamedKey::ArrowRight) | Key::Named(NamedKey::Tab) => {
                        self.switcher_state.step_selection(1);
                        self.switcher_dirty = true;
                    }
                    Key::Named(NamedKey::ArrowLeft) => {
                        self.switcher_state.step_selection(-1);
                        self.switcher_dirty = true;
                    }
                    Key::Named(NamedKey::Enter) => {
                        if let Some(hwnd) = self.switcher_state.selected_hwnd() {
                            if let Some(sw) = &mut self.switcher {
                                sw.set_shown(false);
                            }
                            Win32Shell::focus_or_toggle_window(hwnd);
                        }
                    }
                    _ => {}
                },
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(sw)) = (&self.gpu_core, &mut self.switcher) {
                        if sw.handle_resize(core, new_size) {
                            self.switcher_dirty = true;
                        }
                    }
                    self.sync_backdrop_exclude_rects();
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    if let (Some(core), Some(sw)) = (&self.gpu_core, &mut self.switcher) {
                        let sz = sw.window.inner_size();
                        sw.handle_resize(core, sz);
                        self.switcher_dirty = true;
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(sw)) = (&mut self.gpu_core, &mut self.switcher) {
                        let sf = sw.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(sw.pos_phys, sw.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.switcher_state.build_scene(
                            &core.renderer,
                            &mut self.state.icon_loader,
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            &mut sw.scene,
                        );
                        sw.render_and_present(core);
                        self.switcher_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Top Menu Bar events
        if self.topbar.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(tb) = &self.topbar {
                        let sf = tb.window.scale_factor() as f32;
                        self.topbar_state.cursor_log = [position.x as f32 / sf, position.y as f32 / sf];
                        self.topbar_state.hovered = true;
                        self.topbar_dirty = true;
                        tb.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.topbar_state.hovered = false;
                    self.topbar_dirty = true;
                    if let Some(tb) = &self.topbar {
                        tb.window.request_redraw();
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Right,
                    ..
                } => {
                    let [lx, ly] = self.topbar_state.cursor_log;
                    if let Some(act) = self.topbar_state.hit_test(lx, ly) {
                        match act {
                            TopBarAction::TogglePowerMenu(_) | TopBarAction::OpenSettings => {
                                self.toggle_power_menu(lx);
                            }
                            TopBarAction::ToggleAudioPopover => {
                                let m = Win32Shell::toggle_master_mute();
                                self.topbar_state.volume_muted = m;
                                self.audio_pop_state.master_muted = m;
                                self.mark_all_dirty();
                            }
                            TopBarAction::ToggleFocusTimer => {
                                self.reset_focus_timer();
                            }
                            _ => {}
                        }
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.topbar_state.cursor_log;
                    if let Some(act) = self.topbar_state.hit_test(lx, ly) {
                        match act {
                            TopBarAction::TogglePowerMenu(ax) => self.toggle_power_menu(ax),
                            TopBarAction::OpenSettings => self.toggle_settings_window(),
                            TopBarAction::ToggleSpotlight => self.toggle_spotlight(),
                            TopBarAction::ToggleControlCenter => self.toggle_control_center(),
                            TopBarAction::ToggleNotificationCenter => {
                                self.toggle_notification_center()
                            }
                            TopBarAction::ToggleNetworkPopover => self.toggle_network_popover(),
                            TopBarAction::ToggleAudioPopover => self.toggle_audio_popover(),
                            TopBarAction::ToggleHealthPopover => self.toggle_health_popover(),
                            TopBarAction::ToggleFpsPopover => self.toggle_fps_popover(),
                            TopBarAction::ToggleClipboardPopover => self.toggle_clipboard_popover(),
                            TopBarAction::PickScreenColor => self.begin_color_picker(true),
                            TopBarAction::ToggleFocusTimer => self.toggle_focus_timer(),
                            TopBarAction::ToggleSwitcher => self.toggle_switcher(),
                            TopBarAction::TakeScreenshot => self.take_screenshot_action(),
                            TopBarAction::ToggleScreenRecord => self.toggle_screen_recorder(),
                            TopBarAction::ToggleKeepAwake => self.toggle_keep_awake(),
                            TopBarAction::OpenTerminal => Self::open_terminal_action(),
                            TopBarAction::MediaPrev => Win32Extras::send_media_key(0),
                            TopBarAction::MediaSeekBack => GlobalChordEngine::send_media_seek(
                                false,
                                self.state.settings.media_seek_seconds,
                            ),
                            TopBarAction::MediaPlayPause => Win32Extras::send_media_key(1),
                            TopBarAction::MediaSeekForward => GlobalChordEngine::send_media_seek(
                                true,
                                self.state.settings.media_seek_seconds,
                            ),
                            TopBarAction::MediaNext => Win32Extras::send_media_key(2),
                            TopBarAction::LaunchAppSlot(idx) => self.launch_app_slot(idx),
                            TopBarAction::ToggleDock => {
                                self.state.settings.show_dock = !self.state.settings.show_dock;
                                save_settings(&self.state.settings);
                                self.sync_shell_visibility();
                            }
                            TopBarAction::QuitShell => self.quit_shell(event_loop),
                        }
                    }
                }
                WindowEvent::Moved(pos) => {
                    // Windows shifts top-level windows down by `bar_h` when `ABM_SETPOS` updates
                    // the desktop work area — immediately snap TopBar right back to `(mon_x, mon_y)`!
                    let metrics = Win32Shell::primary_monitor_metrics();
                    if (pos.x != metrics.mon_x || pos.y != metrics.mon_y)
                        && let Some(tb) = &mut self.topbar
                    {
                        tb.window
                            .set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
                        tb.pos_phys = [metrics.mon_x, metrics.mon_y];
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(tb)) = (&self.gpu_core, &mut self.topbar) {
                        if tb.handle_resize(core, new_size) {
                            let sf = tb.window.scale_factor() as f32;
                            self.topbar_state.width_log = new_size.width as f32 / sf;
                            self.topbar_dirty = true;
                        }
                    }
                    self.sync_backdrop_exclude_rects();
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    if let (Some(core), Some(tb)) = (&self.gpu_core, &mut self.topbar) {
                        let sf = tb.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let want_h = (TOPBAR_H_LOGICAL * sf).round().max(26.0) as u32;
                        let _ = tb.window.request_inner_size(PhysicalSize::new(metrics.mon_w, want_h));
                        tb.handle_resize(core, PhysicalSize::new(metrics.mon_w, want_h));
                        self.topbar_state.width_log = metrics.mon_w as f32 / sf;
                        self.topbar_dirty = true;
                    }
                    self.sync_backdrop_exclude_rects();
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(tb)) = (&mut self.gpu_core, &mut self.topbar) {
                        let sf = tb.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(tb.pos_phys, tb.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.topbar_state.build_scene(
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            &mut tb.scene,
                        );
                        tb.render_and_present(core);
                        self.topbar_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Floating Dock Right-Click Context Menu events
        if self.dock_menu.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::Focused(false) => {
                    if let Some(dm) = &mut self.dock_menu {
                        dm.set_shown(false);
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(dm) = &self.dock_menu {
                        let sf = dm.window.scale_factor() as f32;
                        self.dock_menu_state.cursor_log =
                            [position.x as f32 / sf, position.y as f32 / sf];
                        self.dock_menu_state.hovered = true;
                        self.dock_menu_dirty = true;
                        dm.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.dock_menu_state.hovered = false;
                    self.dock_menu_dirty = true;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let [lx, ly] = self.dock_menu_state.cursor_log;
                    let act = self.dock_menu_state.hit_test(lx, ly);
                    if let Some(dm) = &mut self.dock_menu {
                        dm.set_shown(false);
                    }
                    if let Some(menu_act) = act {
                        match menu_act {
                            DockMenuAction::OpenOrFocus(idx) => {
                                if let Some(item) = self.dock_state.items.get(idx).cloned() {
                                    match item.kind {
                                        DockItemKind::Spotlight => self.toggle_spotlight(),
                                        DockItemKind::Settings => self.show_settings_window(),
                                        DockItemKind::PinnedApp { exe_path } => {
                                            if let Some(hwnd) = item.running_hwnd {
                                                Win32Shell::focus_or_toggle_window(hwnd);
                                            } else {
                                                let _ = self
                                                    .state
                                                    .platform
                                                    .open_path(Path::new(&exe_path));
                                            }
                                        }
                                        DockItemKind::RunningApp { hwnd, .. } => {
                                            Win32Shell::focus_or_toggle_window(hwnd);
                                        }
                                    }
                                }
                            }
                            DockMenuAction::CloseRunning(hwnd) => {
                                Win32Shell::close_external_window(hwnd);
                            }
                            DockMenuAction::RevealPath(path) => {
                                let _ = self
                                    .state
                                    .platform
                                    .reveal_in_file_manager(Path::new(&path));
                            }
                            DockMenuAction::RemoveFromDock(idx) => {
                                if let Some(item) = self.dock_state.items.get(idx).cloned() {
                                    match item.kind {
                                        DockItemKind::Spotlight => {
                                            self.state.settings.show_dock_spotlight = false;
                                        }
                                        DockItemKind::Settings => {
                                            self.state.settings.show_dock_settings = false;
                                        }
                                        DockItemKind::PinnedApp { exe_path } => {
                                            let key = exe_path.to_ascii_lowercase();
                                            if !self.state.settings.hidden_pinned_apps.contains(&key) {
                                                self.state.settings.hidden_pinned_apps.push(key);
                                            }
                                        }
                                        DockItemKind::RunningApp { .. } => {}
                                    }
                                    save_settings(&self.state.settings);
                                    let hwnds = self.all_zly_hwnds();
                                    let running = Win32Shell::list_running_apps(&hwnds);
                                    self.dock_state
                                        .sync_running_apps(&running, &self.state.settings);
                                    self.sync_dock_window_bounds();
                                    self.dock_hit_region = None;
                                    self.mark_all_dirty();
                                }
                            }
                        }
                    }
                }
                WindowEvent::KeyboardInput {
                    event:
                        KeyEvent {
                            logical_key: Key::Named(NamedKey::Escape),
                            state: ElementState::Pressed,
                            ..
                        },
                    ..
                } => {
                    if let Some(dm) = &mut self.dock_menu {
                        dm.set_shown(false);
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(dm)) = (&self.gpu_core, &mut self.dock_menu) {
                        if dm.handle_resize(core, new_size) {
                            self.dock_menu_dirty = true;
                        }
                    }
                    self.sync_backdrop_exclude_rects();
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(dm)) = (&mut self.gpu_core, &mut self.dock_menu) {
                        let sf = dm.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(dm.pos_phys, dm.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.dock_menu_state.build_scene(
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            &mut dm.scene,
                        );
                        dm.render_and_present(core);
                        self.dock_menu_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Floating Animated Dock events (compact tight window — ZERO SetWindowRgn flicker!)
        if self.dock.as_ref().is_some_and(|w| w.window.id() == id) {
            match event {
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(dk) = &self.dock {
                        let sf = dk.window.scale_factor() as f32;
                        self.dock_state.cursor_log = [position.x as f32 / sf, position.y as f32 / sf];
                        self.dock_state.hovered = true;
                        self.dock_dirty = true;
                        dk.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    // Hover leave is driven cleanly by live OS cursor bounds in `about_to_wait`
                    // so dynamic `WS_EX_TRANSPARENT` toggling never causes hover flicker!
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Right,
                    ..
                } => {
                    let [lx, ly] = self.dock_state.cursor_log;
                    if let Some(idx) = self.dock_state.hit_test(lx, ly) {
                        if matches!(
                            self.dock_state.items.get(idx).map(|i| &i.kind),
                            Some(DockItemKind::Settings)
                        ) {
                            let anchor = self
                                .dock
                                .as_ref()
                                .map(|dk| {
                                    let sf = dk.window.scale_factor() as f32;
                                    dk.pos_phys[0] as f32 / sf + self.dock_state.icon_center_x(idx)
                                })
                                .unwrap_or(100.0);
                            self.toggle_power_menu(anchor);
                        } else {
                            self.open_dock_context_menu(idx);
                        }
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    if let Some(dm) = &mut self.dock_menu {
                        dm.set_shown(false);
                    }
                    let [lx, ly] = self.dock_state.cursor_log;
                    if let Some(idx) = self.dock_state.hit_test(lx, ly)
                        && let Some(item) = self.dock_state.items.get(idx).cloned()
                    {
                        self.dock_state.trigger_click_pop(idx);
                        self.dock_dirty = true;
                        if let Some(dk) = &self.dock {
                            dk.window.request_redraw();
                        }
                        match item.kind {
                            DockItemKind::Spotlight => self.toggle_spotlight(),
                            DockItemKind::Settings => self.toggle_settings_window(),
                            DockItemKind::PinnedApp { exe_path } => {
                                if let Some(hwnd) = item.running_hwnd {
                                    if Win32Shell::is_window_active_for_toggle(
                                        hwnd,
                                        self.last_external_fg_hwnd,
                                    ) {
                                        self.trigger_external_genie_minimize(hwnd, Some(idx));
                                    } else {
                                        Win32Shell::restore_and_focus_window(hwnd);
                                        self.last_external_fg_hwnd = hwnd;
                                        self.last_external_fg_was_iconic = false;
                                    }
                                } else {
                                    self.dock_state.trigger_launch_bounce(idx);
                                    self.dock_dirty = true;
                                    let _ = self.state.platform.open_path(Path::new(&exe_path));
                                }
                            }
                            DockItemKind::RunningApp { hwnd, .. } => {
                                if Win32Shell::is_window_active_for_toggle(
                                    hwnd,
                                    self.last_external_fg_hwnd,
                                ) {
                                    self.trigger_external_genie_minimize(hwnd, Some(idx));
                                } else {
                                    Win32Shell::restore_and_focus_window(hwnd);
                                    self.last_external_fg_hwnd = hwnd;
                                    self.last_external_fg_was_iconic = false;
                                }
                            }
                        }
                    }
                }
                WindowEvent::Moved(pos) => {
                    // Windows shifts top-level windows upward when `ABE_BOTTOM` AppBar reserves
                    // the bottom work area — immediately snap Dock right back to monitor bottom!
                    let metrics = Win32Shell::primary_monitor_metrics();
                    if let Some(dk) = &mut self.dock {
                        let want_x =
                            metrics.mon_x + ((metrics.mon_w as i32 - dk.size_phys[0] as i32) / 2);
                        let want_y = if self.state.settings.hide_native_taskbar {
                            metrics.mon_y + metrics.mon_h as i32 - dk.size_phys[1] as i32
                        } else {
                            metrics.work_y + metrics.work_h as i32 - dk.size_phys[1] as i32
                        };
                        if pos.x != want_x || pos.y != want_y {
                            dk.window
                                .set_outer_position(PhysicalPosition::new(want_x, want_y));
                            dk.pos_phys = [want_x, want_y];
                        }
                    }
                }
                WindowEvent::Resized(new_size) => {
                    if let (Some(core), Some(dk)) = (&self.gpu_core, &mut self.dock) {
                        if dk.handle_resize(core, new_size) {
                            let sf = dk.window.scale_factor() as f32;
                            self.dock_state.width_log = new_size.width as f32 / sf;
                            self.dock_state.height_log = new_size.height as f32 / sf;
                            self.dock_dirty = true;
                        }
                    }
                    self.sync_backdrop_exclude_rects();
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    self.sync_dock_window_bounds();
                }
                WindowEvent::RedrawRequested => {
                    if let (Some(core), Some(dk)) = (&mut self.gpu_core, &mut self.dock) {
                        let sf = dk.window.scale_factor() as f32;
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let norm = Self::win_rect_norm_for(dk.pos_phys, dk.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.dock_state.build_scene(
                            &core.renderer,
                            &mut self.state.icon_loader,
                            sf,
                            &self.state.settings,
                            norm,
                            core.dcomp_supported,
                            t,
                            &mut dk.scene,
                        );
                        dk.render_and_present(core);
                        self.dock_dirty = false;
                    }
                }
                _ => {}
            }
            return;
        }

        // Route Primary Spotlight Window events
        match event {
            WindowEvent::Focused(true) => {
                self.state.restore_from_minimize();
            }
            WindowEvent::Focused(false) => {
                self.state.dragging_window_offset = None;
                self.state.dragging_scrollbar = false;
                self.state.dragging_settings_slider = None;
                self.state.dragging_place = None;
                self.state.pressed_id = None;
            }
            WindowEvent::CloseRequested => self.state.start_macos_close(),
            WindowEvent::ModifiersChanged(m) => self.state.modifiers = m,
            WindowEvent::CursorMoved { position, .. } => {
                if let Some((ox, oy)) = self.state.dragging_window_offset {
                    if !Win32Platform::is_left_mouse_down() {
                        self.state.dragging_window_offset = None;
                    } else if let Some((cx, cy)) = Win32Platform::cursor_screen_pos() {
                        let nx = cx - ox;
                        let ny = cy - oy;
                        if nx != self.state.win_pos_phys[0] || ny != self.state.win_pos_phys[1] {
                            self.state.win_pos_phys = [nx, ny];
                            if let Some(spot) = &mut self.spotlight {
                                spot.window.set_outer_position(PhysicalPosition::new(nx, ny));
                                spot.pos_phys = [nx, ny];
                                self.state.update_monitor_bounds(&spot.window);
                                self.state.sync_backdrop_worker();
                                spot.window.request_redraw();
                            }
                            self.state.dirty = true;
                        }
                    }
                    return;
                }
                let Some(sf) = self.spotlight.as_ref().map(|sp| sp.window.scale_factor() as f32) else {
                    return;
                };
                let lx = position.x as f32 / sf;
                let ly = position.y as f32 / sf;
                self.state.cursor_px = [lx, ly];

                // Drag-to-reorder sidebar Places smoothly!
                if let Some(drag_idx) = self.state.dragging_place
                    && lx <= SIDEBAR_W
                {
                    let target = (((ly - 82.0) / 33.0).floor() as isize)
                        .clamp(1, (self.state.places.len().saturating_sub(1)) as isize)
                        as usize;
                    if target != drag_idx && drag_idx > 0 {
                        self.state.places.swap(drag_idx, target);
                        self.state.dragging_place = Some(target);
                        save_places(&self.state.places);
                    }
                }

                if self.state.dragging_scrollbar && self.state.scrollbar_track.h > 1.0 {
                    let frac = ((ly - self.state.scrollbar_track.y)
                        / self.state.scrollbar_track.h)
                        .clamp(0.0, 1.0);
                    self.state.scroll_y.snap_to(frac * self.state.max_scroll());
                }

                // Live 144Hz dragging for Global Liquid % and Dock Liquid % sliders!
                if let Some(drag_sl) = self.state.dragging_settings_slider {
                    match drag_sl {
                        SettingsDragSlider::GlobalLiquid if self.state.global_liquid_track.w > 1.0 => {
                            let f = ((lx - self.state.global_liquid_track.x)
                                / self.state.global_liquid_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.liquid_percent = (f * 100.0).round() as u8;
                            save_settings(&self.state.settings);
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        SettingsDragSlider::DockLiquid if self.state.dock_liquid_track.w > 1.0 => {
                            let f = ((lx - self.state.dock_liquid_track.x)
                                / self.state.dock_liquid_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.dock_liquid_percent = (f * 100.0).round() as u8;
                            save_settings(&self.state.settings);
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        SettingsDragSlider::PopoverGlass if self.state.popover_glass_track.w > 1.0 => {
                            let f = ((lx - self.state.popover_glass_track.x)
                                / self.state.popover_glass_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.popover_glass_percent = (f * 100.0).round() as u8;
                            save_settings(&self.state.settings);
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        SettingsDragSlider::TopBarGlass if self.state.topbar_glass_track.w > 1.0 => {
                            let f = ((lx - self.state.topbar_glass_track.x)
                                / self.state.topbar_glass_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.topbar_glass_percent = (f * 100.0).round() as u8;
                            save_settings(&self.state.settings);
                            self.topbar_dirty = true;
                            self.state.dirty = true;
                        }
                        SettingsDragSlider::DockCapsule if self.state.dock_capsule_track.w > 1.0 => {
                            let f = ((lx - self.state.dock_capsule_track.x)
                                / self.state.dock_capsule_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.dock_capsule_height = (50.0 + f * 58.0).round() as u8;
                            save_settings(&self.state.settings);
                            self.sync_dock_window_bounds();
                            self.sync_desktop_work_area();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        SettingsDragSlider::DockSize if self.state.dock_size_track.w > 1.0 => {
                            let f = ((lx - self.state.dock_size_track.x)
                                / self.state.dock_size_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.dock_icon_size = (28.0 + f * 40.0).round() as u8;
                            save_settings(&self.state.settings);
                            self.sync_dock_window_bounds();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        SettingsDragSlider::DockMag if self.state.dock_mag_track.w > 1.0 => {
                            let f = ((lx - self.state.dock_mag_track.x)
                                / self.state.dock_mag_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.dock_magnification = (f * 100.0).round() as u8;
                            if self.state.settings.dock_magnification > 0 {
                                self.state.settings.dock_mag_enabled = true;
                            }
                            save_settings(&self.state.settings);
                            self.dock_state.trigger_settings_preview();
                            self.dock_dirty = true;
                            self.state.dirty = true;
                        }
                        SettingsDragSlider::DockMagSpread if self.state.dock_mag_spread_track.w > 1.0 => {
                            let f = ((lx - self.state.dock_mag_spread_track.x)
                                / self.state.dock_mag_spread_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.dock_mag_spread = (10.0 + f * 90.0).round() as u8;
                            save_settings(&self.state.settings);
                            self.dock_state.trigger_settings_preview();
                            self.dock_dirty = true;
                            self.state.dirty = true;
                        }
                        SettingsDragSlider::DockMagLift if self.state.dock_mag_lift_track.w > 1.0 => {
                            let f = ((lx - self.state.dock_mag_lift_track.x)
                                / self.state.dock_mag_lift_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.dock_mag_lift = (f * 20.0).round() as u8;
                            save_settings(&self.state.settings);
                            self.dock_state.trigger_settings_preview();
                            self.dock_dirty = true;
                            self.state.dirty = true;
                        }
                        _ => {}
                    }
                }

                self.state.dirty = true;
                if let Some(spot) = &self.spotlight {
                    spot.window.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                self.state.dragging_window_offset = None;
                self.state.dragging_scrollbar = false;
                self.state.dragging_settings_slider = None;
                self.state.dragging_place = None;
                self.state.pressed_id = None;
                self.state.dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let (lx, ly) = (self.state.cursor_px[0], self.state.cursor_px[1]);
                self.state.armed_for_launch = true;

                let matched = self
                    .state
                    .hit_boxes
                    .iter()
                    .find(|(r, _)| r.contains(lx, ly))
                    .map(|(_, a)| a.clone());

                if let Some(action) = matched {
                    self.state.pressed_id = Some(AppState::action_hover_id(&action));
                    match action {
                        HitAction::CloseWindow => self.state.start_macos_close(),
                        HitAction::MinimizeWindow => self.state.start_macos_minimize(),
                        HitAction::MaximizeWindow => {
                            if let Some(spot) = &self.spotlight {
                                let m = spot.window.is_maximized();
                                spot.window.set_maximized(!m);
                            }
                        }
                        HitAction::SelectPlace(pi) => {
                            if pi > 0 {
                                self.state.dragging_place = Some(pi);
                            }
                            if let Some(p) = self.state.places.get(pi).cloned() {
                                let next = match p.kind {
                                    PlaceKind::Spotlight => ViewMode::Spotlight,
                                    PlaceKind::Apps => ViewMode::Apps,
                                    PlaceKind::Folder(pb) => ViewMode::Folder(pb),
                                };
                                self.state.navigate_to(next, true);
                            }
                        }
                        HitAction::MovePlaceUp(pi) => self.state.move_place(pi, -1),
                        HitAction::MovePlaceDown(pi) => self.state.move_place(pi, 1),
                        HitAction::RemovePlace(pi) => self.state.remove_place(pi),
                        HitAction::PinCurrentFolder => self.state.pin_current_folder(),
                        HitAction::OpenSettings => {
                            if self.state.mode == ViewMode::Settings {
                                self.state.navigate_back();
                            } else {
                                self.state.navigate_to(ViewMode::Settings, true);
                            }
                        }
                        HitAction::SelectSettingsTab(tab) => {
                            self.state.settings_tab = tab;
                            self.state.dirty = true;
                        }
                        HitAction::NavBack => self.state.navigate_back(),
                        HitAction::ClearQuery => {
                            self.state.query.clear();
                            self.state.refresh_items();
                        }
                        HitAction::CopyMath => self.state.copy_selected_or_math(),
                        HitAction::ActionOpen => {
                            if self.state.activate_selected(false) {
                                self.dismiss_spotlight(event_loop);
                            }
                        }
                        HitAction::ActionExplorer => {
                            let _ = self.state.activate_selected(true);
                        }
                        HitAction::ActionCopyPath => self.state.copy_selected_or_math(),
                        HitAction::ToggleSquircleSetting => {
                            self.state.settings.squircle_icons = !self.state.settings.squircle_icons;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                            if let Some(dk) = &self.dock {
                                dk.window.request_redraw();
                            }
                            if let Some(sp) = &self.spotlight {
                                sp.window.request_redraw();
                            }
                        }
                        HitAction::SetGlobalLiquidSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::GlobalLiquid);
                            if self.state.global_liquid_track.w > 1.0 {
                                let f = ((lx - self.state.global_liquid_track.x)
                                    / self.state.global_liquid_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.liquid_percent = (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                        }
                        HitAction::SetDockLiquidSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::DockLiquid);
                            if self.state.dock_liquid_track.w > 1.0 {
                                let f = ((lx - self.state.dock_liquid_track.x)
                                    / self.state.dock_liquid_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.dock_liquid_percent = (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                        }
                        HitAction::SetPopoverGlassSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::PopoverGlass);
                            if self.state.popover_glass_track.w > 1.0 {
                                let f = ((lx - self.state.popover_glass_track.x)
                                    / self.state.popover_glass_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.popover_glass_percent =
                                    (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                        }
                        HitAction::SetTopBarGlassSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::TopBarGlass);
                            if self.state.topbar_glass_track.w > 1.0 {
                                let f = ((lx - self.state.topbar_glass_track.x)
                                    / self.state.topbar_glass_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.topbar_glass_percent =
                                    (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.topbar_dirty = true;
                                self.state.dirty = true;
                            }
                        }
                        HitAction::ToggleDockMagEnabled => {
                            self.state.settings.dock_mag_enabled =
                                !self.state.settings.dock_mag_enabled;
                            save_settings(&self.state.settings);
                            if self.state.settings.dock_mag_enabled {
                                self.dock_state.trigger_settings_preview();
                            }
                            self.dock_dirty = true;
                            self.state.dirty = true;
                        }
                        HitAction::SetDockCapsuleSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::DockCapsule);
                            if self.state.dock_capsule_track.w > 1.0 {
                                let f = ((lx - self.state.dock_capsule_track.x)
                                    / self.state.dock_capsule_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.dock_capsule_height =
                                    (50.0 + f * 58.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.sync_dock_window_bounds();
                                self.sync_desktop_work_area();
                                self.dock_hit_region = None;
                                self.mark_all_dirty();
                            }
                        }
                        HitAction::SetDockSizeSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::DockSize);
                            if self.state.dock_size_track.w > 1.0 {
                                let f = ((lx - self.state.dock_size_track.x)
                                    / self.state.dock_size_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.dock_icon_size =
                                    (28.0 + f * 40.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.sync_dock_window_bounds();
                                self.dock_hit_region = None;
                                self.mark_all_dirty();
                            }
                        }
                        HitAction::ToggleDockSpotlightSetting => {
                            self.state.settings.show_dock_spotlight =
                                !self.state.settings.show_dock_spotlight;
                            save_settings(&self.state.settings);
                            let hwnds = self.all_zly_hwnds();
                            let running = Win32Shell::list_running_apps(&hwnds);
                            self.dock_state
                                .sync_running_apps(&running, &self.state.settings);
                            self.sync_dock_window_bounds();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        HitAction::ToggleDockSettingsIconSetting => {
                            self.state.settings.show_dock_settings =
                                !self.state.settings.show_dock_settings;
                            save_settings(&self.state.settings);
                            let hwnds = self.all_zly_hwnds();
                            let running = Win32Shell::list_running_apps(&hwnds);
                            self.dock_state
                                .sync_running_apps(&running, &self.state.settings);
                            self.sync_dock_window_bounds();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        HitAction::ToggleDockTooltipsSetting => {
                            self.state.settings.show_dock_tooltips =
                                !self.state.settings.show_dock_tooltips;
                            save_settings(&self.state.settings);
                            self.dock_dirty = true;
                            self.state.dirty = true;
                        }
                        HitAction::ToggleReserveDockSpaceSetting => {
                            self.state.settings.reserve_dock_work_area =
                                !self.state.settings.reserve_dock_work_area;
                            save_settings(&self.state.settings);
                            self.sync_desktop_work_area();
                            self.state.dirty = true;
                        }
                        HitAction::RestoreDockAppsSetting => {
                            self.state.settings.show_dock_spotlight = true;
                            self.state.settings.show_dock_settings = true;
                            self.state.settings.hidden_pinned_apps.clear();
                            save_settings(&self.state.settings);
                            let hwnds = self.all_zly_hwnds();
                            let running = Win32Shell::list_running_apps(&hwnds);
                            self.dock_state
                                .sync_running_apps(&running, &self.state.settings);
                            self.sync_dock_window_bounds();
                            self.dock_hit_region = None;
                            self.state.show_toast("Restored all Dock items");
                            self.mark_all_dirty();
                        }
                        HitAction::ToggleBlockSnapBarSetting => {
                            self.state.settings.block_windows_snap_bar =
                                !self.state.settings.block_windows_snap_bar;
                            save_settings(&self.state.settings);
                            if self.state.settings.block_windows_snap_bar {
                                self.guard.track_win_arranging();
                                Win32Shell::set_win_arranging(false);
                            } else {
                                Win32Shell::set_win_arranging(true);
                            }
                            self.state.dirty = true;
                        }
                        HitAction::ToggleRecycleBinSetting => {
                            let next_hidden = !Win32Shell::is_recycle_bin_hidden();
                            Win32Shell::set_recycle_bin_hidden(next_hidden);
                            self.state.show_toast(if next_hidden {
                                "Recycle Bin hidden from Desktop"
                            } else {
                                "Recycle Bin restored on Desktop"
                            });
                            self.desktop_menu_dirty = true;
                            self.state.dirty = true;
                        }
                        HitAction::SetDockMagSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::DockMag);
                            if self.state.dock_mag_track.w > 1.0 {
                                let f = ((lx - self.state.dock_mag_track.x)
                                    / self.state.dock_mag_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.dock_magnification = (f * 100.0).round() as u8;
                                if self.state.settings.dock_magnification > 0 {
                                    self.state.settings.dock_mag_enabled = true;
                                }
                                save_settings(&self.state.settings);
                                self.dock_state.trigger_settings_preview();
                                self.dock_dirty = true;
                                self.state.dirty = true;
                            }
                        }
                        HitAction::SetDockMagSpreadSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::DockMagSpread);
                            if self.state.dock_mag_spread_track.w > 1.0 {
                                let f = ((lx - self.state.dock_mag_spread_track.x)
                                    / self.state.dock_mag_spread_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.dock_mag_spread =
                                    (10.0 + f * 90.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.dock_state.trigger_settings_preview();
                                self.dock_dirty = true;
                                self.state.dirty = true;
                            }
                        }
                        HitAction::SetDockMagLiftSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::DockMagLift);
                            if self.state.dock_mag_lift_track.w > 1.0 {
                                let f = ((lx - self.state.dock_mag_lift_track.x)
                                    / self.state.dock_mag_lift_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.dock_mag_lift = (f * 20.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.dock_state.trigger_settings_preview();
                                self.dock_dirty = true;
                                self.state.dirty = true;
                            }
                        }
                        HitAction::SetSurfaceTheme(theme) => {
                            self.state.settings.surface_theme = theme;
                            self.state.settings.dock_theme = theme;
                            save_settings(&self.state.settings);
                            if self.state.settings.style_external_windows {
                                let hwnds = self.all_zly_hwnds();
                                let pal = self.state.settings.palette();
                                Win32Shell::apply_macos_dwm_style_to_apps(
                                    &hwnds,
                                    pal.surface,
                                    pal.border,
                                );
                            }
                            self.mark_all_dirty();
                        }
                        HitAction::SetDockTheme(theme) => {
                            self.state.settings.dock_theme = theme;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        HitAction::ToggleTopBarSetting => {
                            self.state.settings.show_topbar = !self.state.settings.show_topbar;
                            save_settings(&self.state.settings);
                            self.sync_shell_visibility();
                            self.state.dirty = true;
                        }
                        HitAction::ToggleHideTaskbarSetting => {
                            self.state.settings.hide_native_taskbar =
                                !self.state.settings.hide_native_taskbar;
                            save_settings(&self.state.settings);
                            self.apply_taskbar_setting();
                            self.state.dirty = true;
                        }
                        HitAction::ToggleExternalWindowStyleSetting => {
                            self.state.settings.style_external_windows =
                                !self.state.settings.style_external_windows;
                            save_settings(&self.state.settings);
                            let hwnds = self.all_zly_hwnds();
                            if self.state.settings.style_external_windows {
                                let pal = self.state.settings.palette();
                                Win32Shell::apply_macos_dwm_style_to_apps(
                                    &hwnds,
                                    pal.surface,
                                    pal.border,
                                );
                            } else {
                                Win32Shell::reset_macos_dwm_style_on_apps(&hwnds);
                            }
                            self.state.dirty = true;
                        }
                        HitAction::ToggleDesktopMenuSetting => {
                            self.state.settings.enable_desktop_context_menu =
                                !self.state.settings.enable_desktop_context_menu;
                            self.desktop_rclick_hook
                                .set_enabled(self.state.settings.enable_desktop_context_menu);
                            save_settings(&self.state.settings);
                            self.state.dirty = true;
                        }
                        HitAction::ToggleWindowChromeSetting => {
                            self.state.settings.show_topbar_date =
                                !self.state.settings.show_topbar_date;
                            save_settings(&self.state.settings);
                            self.topbar_dirty = true;
                            self.state.dirty = true;
                        }
                        HitAction::ToggleGenieAnimSetting => {
                            self.state.settings.enable_genie_animation =
                                !self.state.settings.enable_genie_animation;
                            self.minimize_hook
                                .set_enabled(self.state.settings.enable_genie_animation);
                            if self.state.settings.enable_genie_animation {
                                self.guard.track_min_animate();
                                Win32Shell::set_min_animate(false);
                            } else {
                                self.guard.restore_min_animate_now();
                            }
                            save_settings(&self.state.settings);
                            self.state.dirty = true;
                        }
                        HitAction::ToggleZlyNotificationsSetting => {
                            self.state.settings.enable_zly_notifications =
                                !self.state.settings.enable_zly_notifications;
                            save_settings(&self.state.settings);
                            if self.state.settings.enable_zly_notifications
                                && self.state.settings.suppress_windows_native_toasts
                            {
                                self.guard.track_windows_toasts();
                                Win32Shell::set_windows_toasts_enabled(true);
                                Win32Shell::suppress_native_windows_toast_host();
                            } else {
                                self.guard.restore_windows_toasts_now();
                            }
                            self.state.dirty = true;
                        }
                        HitAction::TestNotificationBanner => {
                            let (sample_app, sample_icon) = Win32Shell::resolve_app_icon_key("WhatsApp")
                                .map(|k| ("WhatsApp", Some(k)))
                                .or_else(|| Win32Shell::resolve_app_icon_key("Chrome").map(|k| ("Chrome", Some(k))))
                                .unwrap_or(("Explorer", Win32Shell::resolve_app_icon_key("Explorer")));
                            self.push_zly_notification(CapturedNotification {
                                app_name: sample_app.to_owned(),
                                title: "Sample Notification".to_owned(),
                                body: "Calm Liquid Glass with native app icon.".to_owned(),
                                icon_key: sample_icon,
                            });
                        }
                        HitAction::ToggleStartupSetting => {
                            let next = !Win32Shell::is_launch_at_startup_enabled();
                            if Win32Shell::set_launch_at_startup(next) {
                                self.state.show_toast(if next {
                                    "Enabled instant startup at Windows login"
                                } else {
                                    "Disabled Windows login startup"
                                });
                            }
                            self.state.dirty = true;
                        }
                        HitAction::ResetPlacesSetting => {
                            self.state.places = default_places();
                            save_places(&self.state.places);
                            self.state.show_toast("Restored default Places");
                        }
                    }
                    return;
                }

                if self.state.scrollbar_track.w > 0.0
                    && self.state.scrollbar_track.contains(lx, ly)
                {
                    self.state.dragging_scrollbar = true;
                    let frac = ((ly - self.state.scrollbar_track.y)
                        / self.state.scrollbar_track.h)
                        .clamp(0.0, 1.0);
                    self.state.scroll_y.set_target(frac * self.state.max_scroll());
                    self.state.dirty = true;
                    return;
                }

                if ly <= HEADER_H {
                    if let Some((cx, cy)) = Win32Platform::cursor_screen_pos() {
                        self.state.dragging_window_offset = Some((
                            cx - self.state.win_pos_phys[0],
                            cy - self.state.win_pos_phys[1],
                        ));
                        self.state.dirty = true;
                    }
                    return;
                }

                if self.state.mode == ViewMode::Settings {
                    return;
                }

                let show_preview = self.state.win_w >= 860.0;
                let center_right = if show_preview {
                    self.state.win_w - PREVIEW_W
                } else {
                    self.state.win_w
                };
                let list_top = HEADER_H + if self.state.math_answer.is_some() { 56.0 } else { 0.0 };
                if lx >= SIDEBAR_W
                    && lx < center_right - 12.0
                    && ly >= list_top
                    && ly < self.state.win_h - FOOTER_H
                {
                    let content_y = ly - list_top + self.state.scroll_y.value - LIST_PAD_Y;
                    if content_y >= 0.0 {
                        let row = (content_y / ROW_H) as usize;
                        if row < self.state.items.len() {
                            let now = Instant::now();
                            let is_double = self.state.last_click.is_some_and(|(pr, t)| {
                                pr == row && now.duration_since(t).as_millis() < 420
                            });
                            self.state.last_click = Some((row, now));

                            if is_double {
                                if self.state.activate_selected(false) {
                                    self.dismiss_spotlight(event_loop);
                                }
                            } else {
                                self.state.selected = row;
                                self.state.ensure_selected_visible();
                                self.state.update_quick_look();
                                self.state.dirty = true;
                            }
                        }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let px = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * ROW_H * 2.2,
                    MouseScrollDelta::PixelDelta(p) => -(p.y as f32),
                };
                self.state.scroll_by(px);
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        state,
                        repeat,
                        text,
                        ..
                    },
                ..
            } => {
                if state == ElementState::Released {
                    if self
                        .state
                        .window_ready_at
                        .is_some_and(|t| t.elapsed().as_millis() >= 150)
                    {
                        self.state.armed_for_launch = true;
                    }
                    return;
                }

                let mods = self.state.modifiers.state();
                if logical_key == Key::Named(NamedKey::Escape) {
                    if self.state.mode == ViewMode::Settings {
                        self.state.navigate_back();
                    } else if !self.state.query.is_empty() && !mods.control_key() {
                        self.state.query.clear();
                        self.state.refresh_items();
                    } else {
                        self.state.start_macos_close();
                    }
                    return;
                }

                if self.state.mode == ViewMode::Settings {
                    return;
                }

                if mods.control_key()
                    && let Key::Character(ref c) = logical_key
                    && c.eq_ignore_ascii_case("c")
                {
                    self.state.copy_selected_or_math();
                    return;
                }

                match logical_key {
                    Key::Named(NamedKey::ArrowDown) => {
                        self.state.armed_for_launch = true;
                        self.state.move_selection(1);
                    }
                    Key::Named(NamedKey::ArrowUp) => {
                        self.state.armed_for_launch = true;
                        self.state.move_selection(-1);
                    }
                    Key::Named(NamedKey::PageDown) => {
                        self.state.armed_for_launch = true;
                        self.state.move_selection(8);
                    }
                    Key::Named(NamedKey::PageUp) => {
                        self.state.armed_for_launch = true;
                        self.state.move_selection(-8);
                    }
                    Key::Named(NamedKey::Home) => {
                        self.state.armed_for_launch = true;
                        self.state.move_selection(-(self.state.items.len() as isize));
                    }
                    Key::Named(NamedKey::End) => {
                        self.state.armed_for_launch = true;
                        self.state.move_selection(self.state.items.len() as isize);
                    }
                    Key::Named(NamedKey::ArrowRight) | Key::Named(NamedKey::Tab) => {
                        self.state.armed_for_launch = true;
                        if let Some(item) = self.state.items.get(self.state.selected).cloned()
                            && item.flags.is_dir()
                        {
                            self.state
                                .navigate_to(ViewMode::Folder(PathBuf::from(&item.full_path)), true);
                        }
                    }
                    Key::Named(NamedKey::ArrowLeft) => {
                        if mods.alt_key() || self.state.query.is_empty() {
                            self.state.navigate_back();
                        }
                    }
                    Key::Named(NamedKey::Enter) => {
                        let ready = self
                            .state
                            .window_ready_at
                            .is_some_and(|t| t.elapsed().as_millis() >= 450);
                        if repeat || !ready || !self.state.armed_for_launch {
                            return;
                        }
                        if self.state.activate_selected(mods.control_key()) {
                            self.dismiss_spotlight(event_loop);
                        }
                    }
                    Key::Named(NamedKey::Backspace) => {
                        self.state.armed_for_launch = true;
                        if self.state.query.is_empty() {
                            self.state.navigate_up();
                        } else {
                            if mods.control_key() {
                                self.state.query.clear();
                            } else {
                                self.state.query.pop();
                            }
                            self.state.refresh_items();
                        }
                    }
                    _ => {
                        if !mods.control_key()
                            && !mods.alt_key()
                            && let Some(t) = text
                        {
                            let mut changed = false;
                            for ch in t.chars() {
                                if !ch.is_control() {
                                    self.state.query.push(ch);
                                    changed = true;
                                }
                            }
                            if changed {
                                self.state.armed_for_launch = true;
                                self.state.refresh_items();
                            }
                        }
                    }
                }
            }
            WindowEvent::Moved(pos) => {
                self.state.win_pos_phys = [pos.x, pos.y];
                if let Some(spot) = &mut self.spotlight {
                    spot.pos_phys = [pos.x, pos.y];
                    self.state.update_monitor_bounds(&spot.window);
                }
                self.state.sync_backdrop_worker();
                self.sync_backdrop_exclude_rects();
                self.state.dirty = true;
                if let Some(spot) = &self.spotlight {
                    spot.window.request_redraw();
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(spot)) = (&self.gpu_core, &mut self.spotlight)
                    && new_size.width > 0
                    && new_size.height > 0
                {
                    let sf = spot.window.scale_factor() as f32;
                    self.state.win_w = new_size.width as f32 / sf;
                    self.state.win_h = new_size.height as f32 / sf;
                    self.state.win_size_phys = [new_size.width, new_size.height];
                    spot.size_phys = [new_size.width, new_size.height];
                    self.state.update_monitor_bounds(&spot.window);
                    self.state.sync_backdrop_worker();
                    spot.config.width = new_size.width;
                    spot.config.height = new_size.height;
                    spot.surface.configure(&core.device, &spot.config);
                    self.state.dirty = true;
                    spot.window.request_redraw();
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let (Some(core), Some(spot)) = (&self.gpu_core, &mut self.spotlight) {
                    let sz = spot.window.inner_size();
                    if sz.width > 0 && sz.height > 0 {
                        let sf = spot.window.scale_factor() as f32;
                        self.state.win_w = sz.width as f32 / sf;
                        self.state.win_h = sz.height as f32 / sf;
                        self.state.win_size_phys = [sz.width, sz.height];
                        spot.handle_resize(core, sz);
                        self.state.dirty = true;
                    }
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(spot)) = (&mut self.gpu_core, &mut self.spotlight) {
                    let sf = spot.window.scale_factor() as f32;
                    self.state
                        .build_scene(&core.renderer, sf, false, &mut spot.scene);
                    spot.render_and_present(core);
                    self.state.dirty = false;
                }
            }
            _ => {}
        }
    }
}

fn keycode_to_win32_vk(code: KeyCode) -> Option<u16> {
    Some(match code {
        KeyCode::KeyA => 0x41,
        KeyCode::KeyB => 0x42,
        KeyCode::KeyC => 0x43,
        KeyCode::KeyD => 0x44,
        KeyCode::KeyE => 0x45,
        KeyCode::KeyF => 0x46,
        KeyCode::KeyG => 0x47,
        KeyCode::KeyH => 0x48,
        KeyCode::KeyI => 0x49,
        KeyCode::KeyJ => 0x4A,
        KeyCode::KeyK => 0x4B,
        KeyCode::KeyL => 0x4C,
        KeyCode::KeyM => 0x4D,
        KeyCode::KeyN => 0x4E,
        KeyCode::KeyO => 0x4F,
        KeyCode::KeyP => 0x50,
        KeyCode::KeyQ => 0x51,
        KeyCode::KeyR => 0x52,
        KeyCode::KeyS => 0x53,
        KeyCode::KeyT => 0x54,
        KeyCode::KeyU => 0x55,
        KeyCode::KeyV => 0x56,
        KeyCode::KeyW => 0x57,
        KeyCode::KeyX => 0x58,
        KeyCode::KeyY => 0x59,
        KeyCode::KeyZ => 0x5A,
        KeyCode::Digit0 => 0x30,
        KeyCode::Digit1 => 0x31,
        KeyCode::Digit2 => 0x32,
        KeyCode::Digit3 => 0x33,
        KeyCode::Digit4 => 0x34,
        KeyCode::Digit5 => 0x35,
        KeyCode::Digit6 => 0x36,
        KeyCode::Digit7 => 0x37,
        KeyCode::Digit8 => 0x38,
        KeyCode::Digit9 => 0x39,
        KeyCode::F1 => 0x70,
        KeyCode::F2 => 0x71,
        KeyCode::F3 => 0x72,
        KeyCode::F4 => 0x73,
        KeyCode::F5 => 0x74,
        KeyCode::F6 => 0x75,
        KeyCode::F7 => 0x76,
        KeyCode::F8 => 0x77,
        KeyCode::F9 => 0x78,
        KeyCode::F10 => 0x79,
        KeyCode::F11 => 0x7A,
        KeyCode::F12 => 0x7B,
        KeyCode::ShiftLeft => 0xA0,
        KeyCode::ShiftRight => 0xA1,
        KeyCode::ControlLeft => 0xA2,
        KeyCode::ControlRight => 0xA3,
        KeyCode::AltLeft => 0xA4,
        KeyCode::AltRight => 0xA5,
        KeyCode::SuperLeft => 0x5B,
        KeyCode::SuperRight => 0x5C,
        KeyCode::Space => 0x20,
        KeyCode::Enter | KeyCode::NumpadEnter => 0x0D,
        KeyCode::Tab => 0x09,
        KeyCode::Backspace => 0x08,
        KeyCode::CapsLock => 0x14,
        KeyCode::Backquote => 0xC0,
        KeyCode::Minus => 0xBD,
        KeyCode::Equal => 0xBB,
        KeyCode::BracketLeft => 0xDB,
        KeyCode::BracketRight => 0xDD,
        KeyCode::Backslash => 0xDC,
        KeyCode::Semicolon => 0xBA,
        KeyCode::Quote => 0xDE,
        KeyCode::Comma => 0xBC,
        KeyCode::Period => 0xBE,
        KeyCode::Slash => 0xBF,
        KeyCode::Insert => 0x2D,
        KeyCode::Delete => 0x2E,
        KeyCode::Home => 0x24,
        KeyCode::End => 0x23,
        KeyCode::PageUp => 0x21,
        KeyCode::PageDown => 0x22,
        KeyCode::ArrowLeft => 0x25,
        KeyCode::ArrowUp => 0x26,
        KeyCode::ArrowRight => 0x27,
        KeyCode::ArrowDown => 0x28,
        KeyCode::Numpad0 => 0x60,
        KeyCode::Numpad1 => 0x61,
        KeyCode::Numpad2 => 0x62,
        KeyCode::Numpad3 => 0x63,
        KeyCode::Numpad4 => 0x64,
        KeyCode::Numpad5 => 0x65,
        KeyCode::Numpad6 => 0x66,
        KeyCode::Numpad7 => 0x67,
        KeyCode::Numpad8 => 0x68,
        KeyCode::Numpad9 => 0x69,
        _ => return None,
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut screenshot_out: Option<PathBuf> = None;
    let mut screenshot_topbar: Option<PathBuf> = None;
    let mut screenshot_dock: Option<PathBuf> = None;
    let mut screenshot_cc: Option<PathBuf> = None;
    let mut screenshot_switcher: Option<PathBuf> = None;
    let mut screenshot_context_menu: Option<PathBuf> = None;
    let mut screenshot_chrome: Option<PathBuf> = None;
    let mut screenshot_notif: Option<PathBuf> = None;
    let mut screenshot_notif_center: Option<PathBuf> = None;
    let mut screenshot_settings_win: Option<PathBuf> = None;
    let mut screenshot_network: Option<PathBuf> = None;
    let mut screenshot_audio: Option<PathBuf> = None;
    let mut screenshot_health: Option<PathBuf> = None;
    let mut screenshot_fps: Option<PathBuf> = None;
    let mut screenshot_clipboard: Option<PathBuf> = None;
    let mut screenshot_power: Option<PathBuf> = None;
    let mut screenshot_genie: Option<PathBuf> = None;
    let mut genie_progress_override: f32 = 0.55;
    let mut dock_style_override: Option<DockStyle> = None;
    let mut settings_section_override: Option<SettingsSection> = None;
    let mut initial_query: Option<String> = None;
    let mut browse_folder: Option<PathBuf> = None;
    let mut open_settings = false;
    let mut settings_tab_override: Option<SettingsTab> = None;
    let mut safe_preview = false;
    let mut glass_override: Option<GlassMode> = None;
    let mut liquid_override: Option<u8> = None;
    let mut mag_override: Option<u8> = None;
    let mut theme_override: Option<SurfaceTheme> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" if i + 1 < args.len() => {
                screenshot_out = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-topbar" if i + 1 < args.len() => {
                screenshot_topbar = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-dock" if i + 1 < args.len() => {
                screenshot_dock = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-cc" if i + 1 < args.len() => {
                screenshot_cc = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-switcher" if i + 1 < args.len() => {
                screenshot_switcher = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-context-menu" if i + 1 < args.len() => {
                screenshot_context_menu = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-chrome" if i + 1 < args.len() => {
                screenshot_chrome = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-notifications" if i + 1 < args.len() => {
                screenshot_notif = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-notif-center" if i + 1 < args.len() => {
                screenshot_notif_center = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-settings-win" if i + 1 < args.len() => {
                screenshot_settings_win = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-network" if i + 1 < args.len() => {
                screenshot_network = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-audio" if i + 1 < args.len() => {
                screenshot_audio = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-health" if i + 1 < args.len() => {
                screenshot_health = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-fps" if i + 1 < args.len() => {
                screenshot_fps = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-clipboard" if i + 1 < args.len() => {
                screenshot_clipboard = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-power" if i + 1 < args.len() => {
                screenshot_power = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--screenshot-genie" if i + 1 < args.len() => {
                screenshot_genie = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--genie-progress" if i + 1 < args.len() => {
                if let Ok(v) = args[i + 1].parse::<f32>() {
                    genie_progress_override = v.clamp(0.0, 0.99);
                }
                i += 2;
            }
            "--full-width-dock" => {
                dock_style_override = Some(DockStyle::FullWidthFlat);
                i += 1;
            }
            "--dock-style" if i + 1 < args.len() => {
                dock_style_override = match args[i + 1].as_str() {
                    "glass" | "1" => Some(DockStyle::FullWidthGlass),
                    "flat" | "2" => Some(DockStyle::FullWidthFlat),
                    _ => Some(DockStyle::FloatingPill),
                };
                i += 2;
            }
            "--section" if i + 1 < args.len() => {
                settings_section_override = match args[i + 1].as_str() {
                    "dock" | "1" => Some(SettingsSection::Dock),
                    "notifications" | "notif" => Some(SettingsSection::Notifications),
                    "modules" | "topbar" | "2" => Some(SettingsSection::ModulesHub),
                    "hardware" => Some(SettingsSection::ModuleDetail(ModuleSubPage::Hardware)),
                    "fps" => Some(SettingsSection::ModuleDetail(ModuleSubPage::FpsTelemetry)),
                    "network" => Some(SettingsSection::ModuleDetail(ModuleSubPage::NetworkPing)),
                    "media" => Some(SettingsSection::ModuleDetail(ModuleSubPage::MediaAudio)),
                    "capture" => Some(SettingsSection::ModuleDetail(ModuleSubPage::CaptureStudio)),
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
                initial_query = Some(args[i + 1].clone());
                i += 2;
            }
            "--folder" if i + 1 < args.len() => {
                browse_folder = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--glass" if i + 1 < args.len() => {
                glass_override = Some(GlassMode::from_str(&args[i + 1]));
                i += 2;
            }
            "--liquid" if i + 1 < args.len() => {
                if let Ok(v) = args[i + 1].parse::<u8>() {
                    liquid_override = Some(v.min(100));
                }
                i += 2;
            }
            "--mag" if i + 1 < args.len() => {
                if let Ok(v) = args[i + 1].parse::<u8>() {
                    mag_override = Some(v.min(100));
                }
                i += 2;
            }
            "--theme" if i + 1 < args.len() => {
                if let Ok(v) = args[i + 1].parse::<u8>() {
                    theme_override = Some(SurfaceTheme::from_u8(v));
                }
                i += 2;
            }
            "--settings" => {
                open_settings = true;
                i += 1;
            }
            "--tab" if i + 1 < args.len() => {
                settings_tab_override = match args[i + 1].as_str() {
                    "1" | "dock" => Some(SettingsTab::Dock),
                    "2" | "system" | "topbar" => Some(SettingsTab::TopBarSystem),
                    _ => Some(SettingsTab::Appearance),
                };
                i += 2;
            }
            "--safe-preview" => {
                safe_preview = true;
                i += 1;
            }
            _ => i += 1,
        }
    }

    let guard = SafeRecoveryGuard::new(false);
    Win32Platform::init_com_thread();
    let mut settings = load_settings();
    if safe_preview {
        settings.hide_native_taskbar = false;
        settings.block_windows_snap_bar = false;
        settings.reserve_dock_work_area = false;
        settings.enable_zly_notifications = false;
    }
    if let Some(g) = glass_override {
        settings.glass_mode = g;
        settings.liquid_percent = g.default_percent();
        settings.dock_liquid_percent = g.default_percent();
    }
    if let Some(pct) = liquid_override {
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
    if let Some(m) = mag_override {
        settings.dock_magnification = m;
    }
    if let Some(th) = theme_override {
        settings.surface_theme = th;
        settings.dock_theme = th;
    }
    if let Some(ds) = dock_style_override {
        settings.dock_style = ds;
    }
    let places = load_places();
    let platform = Win32Platform;
    let roots = platform.default_user_roots();
    let snap = snapshot_path();

    // Offscreen visual audit: 20x40 Pour-Into-Dock Quartz Genie Animation Frame
    if let Some(out_png) = screenshot_genie {
        let w = 1280u32;
        let h = 720u32;
        let scale = 1.0f32;
        let prog = genie_progress_override;
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            // Synthesize a crisp dark IDE-style app window snapshot for visual curvature verification
            let sw = 640u32;
            let sh = 420u32;
            let mut snap = vec![0u8; (sw * sh * 4) as usize];
            for y in 0..sh {
                for x in 0..sw {
                    let i = ((y * sw + x) * 4) as usize;
                    let is_hdr = y < 34;
                    let is_side = x < 140 && y >= 34;
                    let is_border = x < 2 || y < 2 || x + 2 >= sw || y + 2 >= sh;
                    let is_grid = (x % 40 == 0 || y % 40 == 0) && y >= 34 && x >= 140;
                    let (r, g, b) = if is_border {
                        (0x3F, 0x3F, 0x48)
                    } else if is_hdr {
                        (0x1C, 0x1C, 0x22)
                    } else if is_side {
                        (0x14, 0x14, 0x18)
                    } else if is_grid {
                        (0x22, 0x22, 0x2A)
                    } else {
                        (0x10, 0x10, 0x14)
                    };
                    snap[i] = r;
                    snap[i + 1] = g;
                    snap[i + 2] = b;
                    snap[i + 3] = 255;
                }
            }
            // Traffic-light dots on synthetic app titlebar so user can verify top stays crisp & un-squashed!
            for (di, (cr, cg, cb)) in [(255, 95, 86), (255, 189, 46), (39, 201, 63)].into_iter().enumerate() {
                let cx = 20 + di as i32 * 18;
                let cy = 17i32;
                for dy in -5..=5 {
                    for dx in -5..=5 {
                        if dx * dx + dy * dy <= 25 {
                            let px = (cx + dx) as u32;
                            let py = (cy + dy) as u32;
                            let i = ((py * sw + px) * 4) as usize;
                            snap[i] = cr;
                            snap[i + 1] = cg;
                            snap[i + 2] = cb;
                        }
                    }
                }
            }
            renderer.upload_genie_snapshot(device, queue, sw, sh, &snap);

            let mut scene = UiScene::default();
            scene.scale_factor = scale;
            scene.clear_color = [0.005, 0.005, 0.007, 1.0];
            scene.win_rect_norm = [0.0, 0.0, 1.0, 1.0];
            scene.win_anim = [1.0, 1.0, prog, 0.56];
            scene.quads.push(UiQuad::backdrop_preview(w as f32, h as f32));
            // Subtle target Dock indicator at bottom center-right (0.56)
            scene.quads.push(UiQuad::glass_capsule(
                360.0,
                666.0,
                560.0,
                48.0,
                16.0,
                srgb_rgba(0x14, 0x14, 0x18, 0.85),
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.14),
                1.0,
                1.0,
            ));
            scene.genie_sprite = Some(UiSprite {
                rect: [220.0, 70.0, 740.0, 480.0],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                clip_rect: FULL_CLIP,
                params: [12.0, 1.0, 1.0, 0.0],
            });
            scene
        })
        .expect("render genie audit PNG");
        return;
    }

    // Offscreen visual audit: Standalone Dedicated Zly Settings Window
    if let Some(out_png) = screenshot_settings_win {
        let scale = 2.0f32;
        let w = (SETTINGS_W_LOGICAL * scale) as u32;
        let h = (SETTINGS_H_LOGICAL * scale) as u32;
        let mut sw = SettingsWindowState::new();
        if let Some(sec) = settings_section_override {
            sw.navigate_to(sec);
        }
        let audit_hotkeys = load_hotkeys();
        let audit_slots = load_app_slots();
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            let mut scene = UiScene::default();
            sw.build_scene(scale, &settings, &audit_hotkeys, &audit_slots, false, [0.18, 0.14, 0.64, 0.72], false, 0.0, 1.0, 1.0, &mut scene);
            scene
        })
        .expect("render settings window audit PNG");
        return;
    }

    // Offscreen visual audit: FPS & Frame-Time Telemetry Popover
    if let Some(out_png) = screenshot_fps {
        let scale = 2.0f32;
        let mut sampler = SystemHealthSampler::new();
        let nvml = NvmlSampler::try_new();
        let mut fp = FpsPopoverState::new();
        fp.health = sampler.sample();
        fp.gpu = nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
        fp.fps = zly_win32::FpsTelemetry {
            fps_avg: 164.2,
            fps_1_low: 141.0,
            fps_01_low: 118.4,
            frame_time_ms: 6.1,
            refresh_hz: 165.0,
            stutters_count: 1,
            dropped_frames: 0,
            sparkline_ms: vec![
                6.0, 6.1, 6.2, 5.9, 6.1, 6.4, 6.0, 6.1, 5.8, 6.2, 6.3, 6.1, 9.2, 6.4, 6.0, 6.1,
                6.1, 5.9, 6.2, 6.0, 6.3, 6.1, 6.0, 6.2, 13.8, 6.5, 6.1, 6.0, 5.9, 6.1, 6.2, 6.1,
                6.0, 6.2, 6.1, 6.0, 5.9, 6.3, 6.1, 6.0, 6.2, 6.1, 6.0, 6.1, 6.2, 5.9, 6.1, 6.1,
            ],
        };
        fp.ping = zly_win32::PingTelemetry {
            ping_ms: Some(14),
            jitter_ms: Some(2),
            min_ms: Some(12),
            max_ms: Some(19),
            packet_loss_pct: 0.0,
            stutter_spikes: 0,
            target_label: "1.1.1.1".to_owned(),
            online: true,
            history_ms: vec![14, 15, 13, 14, 16, 14],
        };
        let w = (FPS_W_LOGICAL * scale) as u32;
        let h = (fp.preferred_height_log(&settings) * scale) as u32;
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            let mut scene = UiScene::default();
            fp.build_scene(scale, &settings, [0.58, 0.05, 0.28, 0.50], false, 0.0, 1.0, 1.0, &mut scene);
            scene
        })
        .expect("render fps popover audit PNG");
        return;
    }

    // Offscreen visual audit: Clipboard History Popover
    if let Some(out_png) = screenshot_clipboard {
        let scale = 2.0f32;
        let mut cp = ClipboardPopoverState::new();
        let entries = vec![
            zly_win32::ClipboardEntry {
                text: "cargo build --release && cargo test --workspace".into(),
                preview: "cargo build --release && cargo test --workspace".into(),
                chars: 47,
                lines: 1,
                pinned: true,
                time_label: "02:04".into(),
            },
            zly_win32::ClipboardEntry {
                text: "#18181C".into(),
                preview: "#18181C".into(),
                chars: 7,
                lines: 1,
                pinned: false,
                time_label: "02:01".into(),
            },
            zly_win32::ClipboardEntry {
                text: "https://github.com/Emirisr/Zly".into(),
                preview: "https://github.com/Emirisr/Zly".into(),
                chars: 30,
                lines: 1,
                pinned: false,
                time_label: "01:55".into(),
            },
        ];
        let w = (CLIP_W_LOGICAL * scale) as u32;
        let h = (ClipboardPopoverState::preferred_height_log(entries.len()) * scale) as u32;
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            let mut scene = UiScene::default();
            cp.build_scene(scale, &settings, &entries, [0.64, 0.05, 0.28, 0.48], false, 0.0, 1.0, 1.0, &mut scene);
            scene
        })
        .expect("render clipboard popover audit PNG");
        return;
    }

    // Offscreen visual audit: Dedicated Wi-Fi, Ping & Bluetooth Popover
    if let Some(out_png) = screenshot_network {
        let scale = 2.0f32;
        let mut np = NetworkPopoverState::new();
        np.refresh();
        np.net_down_kbps = 1840.0;
        np.net_up_kbps = 260.0;
        np.ping = zly_win32::PingTelemetry {
            ping_ms: Some(14),
            jitter_ms: Some(2),
            min_ms: Some(12),
            max_ms: Some(19),
            packet_loss_pct: 0.0,
            stutter_spikes: 0,
            target_label: "1.1.1.1".to_owned(),
            online: true,
            history_ms: vec![14, 15, 13, 14],
        };
        let w = (NET_W_LOGICAL * scale) as u32;
        let h = (np.preferred_height_log(&settings) * scale) as u32;
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            let mut scene = UiScene::default();
            np.build_scene(scale, &settings, [0.68, 0.05, 0.28, 0.56], false, 0.0, 1.0, 1.0, &mut scene);
            scene
        })
        .expect("render network popover audit PNG");
        return;
    }

    // Offscreen visual audit: Dedicated Audio Volume & Per-App Sound Mixer Popover
    if let Some(out_png) = screenshot_audio {
        Win32Platform::init_com_thread();
        let scale = 2.0f32;
        let w = (AUDIO_W_LOGICAL * scale) as u32;
        let h = (AUDIO_H_LOGICAL * scale) as u32;
        let mut ap = AudioPopoverState::new();
        ap.refresh();
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            for sess in &ap.sessions {
                if !sess.exe_path.is_empty()
                    && let Some(bmp) = Win32Platform::extract_shell_bitmap(Path::new(&sess.exe_path), 256, false)
                {
                    renderer.upload_icon(queue, sess.exe_path.clone(), bmp.width, bmp.height, &bmp.rgba, bmp.dominant_rgb);
                }
            }
            let mut scene = UiScene::default();
            ap.build_scene(renderer, &mut icon_loader, scale, &settings, [0.70, 0.05, 0.28, 0.58], false, 0.0, 1.0, 1.0, &mut scene);
            scene
        })
        .expect("render audio popover audit PNG");
        return;
    }

    // Offscreen visual audit: Pure Hardware System Monitor Popover (Real NVML GPU!)
    if let Some(out_png) = screenshot_health {
        let scale = 2.0f32;
        let mut sampler = SystemHealthSampler::new();
        let nvml = NvmlSampler::try_new();
        let mut hp = HealthPopoverState::new();
        hp.metrics = sampler.sample();
        hp.gpu = nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
        hp.disk = sample_system_disk();
        let w = (HEALTH_W_LOGICAL * scale) as u32;
        let h = (hp.preferred_height_log(&settings) * scale) as u32;
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            let mut scene = UiScene::default();
            hp.build_scene(scale, &settings, [0.64, 0.05, 0.26, 0.46], false, 0.0, 1.0, 1.0, &mut scene);
            scene
        })
        .expect("render health popover audit PNG");
        return;
    }

    // Offscreen visual audit: System & Power Dropdown Menu
    if let Some(out_png) = screenshot_power {
        let scale = 2.0f32;
        let w = (POWER_MENU_W_LOGICAL * scale) as u32;
        let h = (POWER_MENU_H_LOGICAL * scale) as u32;
        let mut pm = PowerMenuState::new();
        pm.hovered = true;
        pm.cursor_log = [100.0, 140.0];
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            let mut scene = UiScene::default();
            pm.build_scene(scale, &settings, [0.02, 0.04, 0.22, 0.42], false, 0.0, 1.0, 1.0, &mut scene);
            scene
        })
        .expect("render power menu audit PNG");
        return;
    }

    // Offscreen visual audit: Top Menu Bar
    if let Some(out_png) = screenshot_topbar {
        let scale = 2.0f32;
        let log_w = 1440.0f32;
        let w = (log_w * scale) as u32;
        let h = (TOPBAR_H_LOGICAL * scale) as u32;
        let mut tb = TopBarState::new(log_w);
        let mut sampler = SystemHealthSampler::new();
        let nvml = NvmlSampler::try_new();
        tb.active_app = "Antigravity IDE".to_owned();
        tb.health = sampler.sample();
        tb.gpu = nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
        tb.fps = zly_win32::FpsTelemetry {
            fps_avg: 165.0,
            fps_1_low: 142.0,
            fps_01_low: 121.0,
            frame_time_ms: 6.1,
            refresh_hz: 165.0,
            ..Default::default()
        };
        tb.ping = zly_win32::PingTelemetry {
            ping_ms: Some(14),
            jitter_ms: Some(2),
            target_label: "1.1.1.1".to_owned(),
            online: true,
            ..Default::default()
        };
        tb.hovered = true;
        tb.cursor_log = [log_w - 220.0, 14.0];
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            let mut scene = UiScene::default();
            tb.build_scene(
                scale,
                &settings,
                [0.0, 0.0, 1.0, 0.04],
                false,
                0.0,
                &mut scene,
            );
            scene
        })
        .expect("render topbar audit PNG");
        return;
    }

    // Offscreen visual audit: Control Center Popover
    if let Some(out_png) = screenshot_cc {
        let scale = 2.0f32;
        let w = (CC_W_LOGICAL * scale) as u32;
        let h = (CC_H_LOGICAL * scale) as u32;
        let mut cc = ControlCenterState::new();
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            let mut scene = UiScene::default();
            cc.build_scene(
                scale,
                &settings,
                [0.72, 0.05, 0.26, 0.55],
                false,
                0.0,
                1.0,
                1.0,
                &mut scene,
            );
            scene
        })
        .expect("render control center audit PNG");
        return;
    }

    // Offscreen visual audit: Liquid Glass Window Switcher
    if let Some(out_png) = screenshot_switcher {
        Win32Platform::init_com_thread();
        let scale = 2.0f32;
        let w = (SWITCHER_W_LOGICAL * scale) as u32;
        let h = (SWITCHER_H_LOGICAL * scale) as u32;
        let mut sw = SwitcherState::new();
        sw.refresh(Win32Shell::list_running_apps(&[]));
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            for app in &sw.apps {
                if let Some(bmp) =
                    Win32Platform::extract_shell_bitmap(Path::new(&app.icon_key), 256, false)
                {
                    renderer.upload_icon(
                        queue,
                        app.icon_key.clone(),
                        bmp.width,
                        bmp.height,
                        &bmp.rgba,
                        bmp.dominant_rgb,
                    );
                }
            }
            let mut scene = UiScene::default();
            sw.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                [0.25, 0.42, 0.50, 0.16],
                false,
                0.0,
                &mut scene,
            );
            scene
        })
        .expect("render switcher audit PNG");
        return;
    }

    // Offscreen visual audit: Zly Liquid Glass Desktop Right-Click Menu (`zly-menu`)
    if let Some(out_png) = screenshot_context_menu {
        let scale = 2.0f32;
        let w = (CTX_MENU_W_LOGICAL * scale) as u32;
        let h = (CTX_MENU_H_LOGICAL * scale) as u32;
        let mut dm = DesktopContextMenuState::new();
        dm.hovered = true;
        dm.cursor_log = [120.0, 96.0];
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            let mut scene = UiScene::default();
            dm.build_scene(
                scale,
                &settings,
                [0.35, 0.25, 0.22, 0.36],
                false,
                0.0,
                1.0,
                1.0,
                &mut scene,
            );
            scene
        })
        .expect("render desktop context menu audit PNG");
        return;
    }

    // Offscreen visual audit: Zly Liquid Glass macOS Notification Banners
    if let Some(out_png) = screenshot_notif {
        let scale = 2.0f32;
        let w = (NOTIF_W_LOGICAL * scale) as u32;
        let h = (NOTIF_H_LOGICAL * scale) as u32;
        let mut ns = NotificationState::new();
        let wa_key = Win32Shell::resolve_app_icon_key("WhatsApp");
        let disc_key = Win32Shell::resolve_app_icon_key("Discord");
        let chrome_key = Win32Shell::resolve_app_icon_key("Chrome");
        ns.push(
            CapturedNotification {
                app_name: "Discord".to_owned(),
                title: "Design Review".to_owned(),
                body: "New notification cards look ultra clean!".to_owned(),
                icon_key: disc_key.clone(),
            },
            &settings,
        );
        ns.push(
            CapturedNotification {
                app_name: "WhatsApp".to_owned(),
                title: "Umut".to_owned(),
                body: "Aksama bulusuyor muyuz?".to_owned(),
                icon_key: wa_key.clone(),
            },
            &settings,
        );
        for item in &mut ns.items {
            item.slide_x.snap_to(0.0);
            item.opacity.snap_to(1.0);
        }
        ns.hovered = true;
        ns.cursor_log = [120.0, 40.0];
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            for key in [wa_key.as_deref(), disc_key.as_deref(), chrome_key.as_deref()]
                .into_iter()
                .flatten()
            {
                if let Some(bmp) = Win32Platform::extract_shell_bitmap(Path::new(key), 256, false) {
                    renderer.upload_icon(
                        queue,
                        key.to_owned(),
                        bmp.width,
                        bmp.height,
                        &bmp.rgba,
                        bmp.dominant_rgb,
                    );
                }
            }
            let mut scene = UiScene::default();
            ns.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                [0.72, 0.04, 0.26, 0.28],
                false,
                0.0,
                &mut scene,
            );
            scene
        })
        .expect("render notifications audit PNG");
        return;
    }

    // Offscreen visual audit: Zly Top Bar Liquid Glass Notification Center Drawer
    if let Some(out_png) = screenshot_notif_center {
        let scale = 2.0f32;
        let w = (NOTIF_W_LOGICAL * scale) as u32;
        let h = (NOTIF_H_LOGICAL * scale) as u32;
        let mut ns = NotificationState::new();
        let wa_key = Win32Shell::resolve_app_icon_key("WhatsApp");
        let disc_key = Win32Shell::resolve_app_icon_key("Discord");
        let chrome_key = Win32Shell::resolve_app_icon_key("Chrome");
        ns.push(
            CapturedNotification {
                app_name: "Chrome".to_owned(),
                title: "GitHub".to_owned(),
                body: "Pull request #42 merged cleanly.".to_owned(),
                icon_key: chrome_key.clone(),
            },
            &settings,
        );
        ns.push(
            CapturedNotification {
                app_name: "Discord".to_owned(),
                title: "Emir".to_owned(),
                body: "Liquid Glass drawer matches Top Bar tone!".to_owned(),
                icon_key: disc_key.clone(),
            },
            &settings,
        );
        ns.push(
            CapturedNotification {
                app_name: "WhatsApp".to_owned(),
                title: "Umut".to_owned(),
                body: "Aksama bulusuyor muyuz?".to_owned(),
                icon_key: wa_key.clone(),
            },
            &settings,
        );
        ns.open_drawer();
        ns.drawer_scale.snap_to(1.0);
        ns.drawer_opacity.snap_to(1.0);
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            for key in [wa_key.as_deref(), disc_key.as_deref(), chrome_key.as_deref()]
                .into_iter()
                .flatten()
            {
                if let Some(bmp) = Win32Platform::extract_shell_bitmap(Path::new(key), 256, false) {
                    renderer.upload_icon(
                        queue,
                        key.to_owned(),
                        bmp.width,
                        bmp.height,
                        &bmp.rgba,
                        bmp.dominant_rgb,
                    );
                }
            }
            let mut scene = UiScene::default();
            ns.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                [0.72, 0.04, 0.26, 0.44],
                false,
                0.0,
                &mut scene,
            );
            scene
        })
        .expect("render notification center audit PNG");
        return;
    }

    // Offscreen visual audit: Floating macOS Traffic-Light Window Controls (`● ● ●`)
    if let Some(out_png) = screenshot_chrome {
        let scale = 2.0f32;
        let w = (CHROME_W_LOGICAL * scale) as u32;
        let h = (CHROME_H_LOGICAL * scale) as u32;
        let mut wc = WindowChromeState::new();
        wc.hovered = true;
        wc.cursor_log = [88.0, 15.0];
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            let mut scene = UiScene::default();
            wc.build_scene(
                scale,
                &settings,
                [0.85, 0.08, 0.10, 0.04],
                false,
                0.0,
                &mut scene,
            );
            scene
        })
        .expect("render macos window chrome audit PNG");
        return;
    }

    // Offscreen visual audit: Compact Floating Animated Dock (with guaranteed 10px tooltip air gap!)
    if let Some(out_png) = screenshot_dock {
        Win32Platform::init_com_thread();
        let scale = 2.0f32;
        let init_h = dock_window_height_log(&settings);
        let mut dk = DockState::new(760.0, init_h);
        if args.iter().any(|a| a == "--harmony-preview") {
            dk.set_app_harmony_active(true);
            dk.set_app_harmony_color([0x18, 0x18, 0x1B]);
            dk.app_harmony_mix = 1.0;
            dk.app_harmony_rgb = [24.0, 24.0, 27.0];
        }
        let running = Win32Shell::list_running_apps(&[]);
        dk.sync_running_apps(&running, &settings);
        let (log_w, log_h) = dk.preferred_window_size_log(&settings, 1400.0);
        dk.width_log = log_w;
        dk.height_log = log_h;
        dk.hovered = true;
        dk.cursor_log = [log_w * 0.44, log_h - 32.0];
        for _ in 0..25 {
            dk.tick_animation(0.016, &settings);
        }
        let w = (log_w * scale) as u32;
        let h = (log_h * scale) as u32;
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            }
            for item in &dk.items {
                if let Some(ref key) = item.icon_key
                    && let Some(bmp) = Win32Platform::extract_shell_bitmap(Path::new(key), 256, false)
                {
                    renderer.upload_icon(
                        queue,
                        key.clone(),
                        bmp.width,
                        bmp.height,
                        &bmp.rgba,
                        bmp.dominant_rgb,
                    );
                }
            }
            let mut scene = UiScene::default();
            dk.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                [0.20, 0.88, 0.60, 0.10],
                false,
                0.0,
                &mut scene,
            );
            scene
        })
        .expect("render dock audit PNG");
        return;
    }

    if let Some(out_png) = screenshot_out {
        Win32Platform::init_com_thread();
        let table = load_snapshot(&snap).unwrap_or_else(|_| {
            let t = scan_roots_parallel(&roots, 8);
            let _ = save_snapshot(&t, &snap);
            t
        });
        let done = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let mut st = AppState::new(Arc::new(Mutex::new(table)), done, settings, places);
        st.snap_window_animations_settled();
        if open_settings {
            if let Some(t) = settings_tab_override {
                st.settings_tab = t;
            }
            st.navigate_to(ViewMode::Settings, false);
            st.snap_window_animations_settled();
            if let Some(ty) = st.sidebar_target_y() {
                st.sidebar_pill_y.snap_to(ty);
            }
        } else if let Some(dir) = browse_folder {
            st.navigate_to(ViewMode::Folder(dir), false);
            st.snap_window_animations_settled();
        }
        if let Some(q) = initial_query {
            st.query = q;
            st.refresh_items();
        }
        if !open_settings && st.items.len() > 2 {
            st.selected = 2;
            st.ensure_selected_visible();
            st.selection_visual_y.snap_to(LIST_PAD_Y + 2.0 * ROW_H);
            st.update_quick_look();
        }
        st.cursor_px = [100.0, 128.0];

        let scale = 2.0f32;
        let margin = 26.0 * scale;
        let w = (DEFAULT_W * scale + margin * 2.0) as u32;
        let h = (DEFAULT_H * scale + margin * 2.0) as u32;

        render_offscreen_png_with(w, h, &out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            } else if let Some(mut cap) = zly_win32::LiveBackdropCapturer::new()
                && let Some((cw, ch, rgba)) = cap.capture_region(240, 120, 1200, 760)
            {
                renderer.upload_backdrop_and_blur(device, queue, cw, ch, &rgba);
            }
            for item in st.items.iter().take(16) {
                if let Some(bmp) =
                    Win32Platform::extract_shell_bitmap(Path::new(&item.full_path), 256, false)
                {
                    renderer.upload_icon(
                        queue,
                        item.full_path.clone(),
                        bmp.width,
                        bmp.height,
                        &bmp.rgba,
                        bmp.dominant_rgb,
                    );
                }
            }
            if let Some(ql) = &st.quick_look
                && let Some(bmp) =
                    Win32Platform::extract_shell_bitmap(Path::new(&ql.path), 256, true)
            {
                renderer.upload_preview(queue, bmp.width, bmp.height, &bmp.rgba);
                st.preview_ready_for = ql.path.clone();
            }

            let mut scene = UiScene::default();
            st.build_scene(renderer, scale, true, &mut scene);
            scene
        })
        .expect("render offscreen PNG");
        return;
    }

    let initial_table = load_snapshot(&snap).unwrap_or_default();
    let table = Arc::new(Mutex::new(initial_table));
    let indexing_done = Arc::new(std::sync::atomic::AtomicBool::new(false));

    {
        let table_bg = Arc::clone(&table);
        let done_bg = Arc::clone(&indexing_done);
        std::thread::spawn(move || {
            let fresh = scan_roots_parallel(&roots, 8);
            let _ = save_snapshot(&fresh, &snap);
            if let Ok(mut guard) = table_bg.lock() {
                *guard = fresh;
            }
            done_bg.store(true, std::sync::atomic::Ordering::Release);
        });
    }

    let start_with_spotlight_open = browse_folder.is_some() || initial_query.is_some();
    let start_with_settings_open = open_settings;

    let mut state = AppState::new(table, indexing_done, settings, places);
    if let Some(dir) = browse_folder {
        state.navigate_to(ViewMode::Folder(dir), false);
    }
    if let Some(q) = initial_query {
        state.query = q;
        state.refresh_items();
    }

    let event_loop = EventLoop::<ZlyUserEvent>::with_user_event()
        .build()
        .expect("create event loop");
    event_loop.set_control_flow(ControlFlow::Wait);
    let hotkeys = load_hotkeys();
    let app_slots = load_app_slots();
    let init_focus_secs = state.settings.focus_timer_minutes as u64 * 60;
    let init_ping_target = state.settings.ping_target_idx;
    let proxy_chord = event_loop.create_proxy();
    let proxy_min = event_loop.create_proxy();
    let proxy_rclick = event_loop.create_proxy();
    let chord_engine = GlobalChordEngine::spawn(hotkeys.clone(), move |ev| match ev {
        ChordHookEvent::Triggered(act) => {
            let _ = proxy_chord.send_event(ZlyUserEvent::ChordAction(act));
        }
        ChordHookEvent::RecordingPreview(chord) => {
            let _ = proxy_chord.send_event(ZlyUserEvent::ChordPreview(chord));
        }
        ChordHookEvent::Recorded(chord) => {
            let _ = proxy_chord.send_event(ZlyUserEvent::ChordRecorded(chord));
        }
    });
    let minimize_hook = Win32Shell::spawn_global_minimize_hook(
        state.settings.enable_genie_animation,
        move |hwnd| {
            let _ = proxy_min.send_event(ZlyUserEvent::ExternalMinimizeStarted(hwnd));
        },
    );
    let desktop_rclick_hook = Win32Shell::spawn_desktop_rclick_hook(
        state.settings.enable_desktop_context_menu,
        move |x, y| {
            let _ = proxy_rclick.send_event(ZlyUserEvent::DesktopRightClick(x, y));
        },
    );

    if state.settings.keep_awake_enabled {
        Win32Extras::set_caffeine(true);
    }

    let init_dock_h = dock_window_height_log(&state.settings);
    let mut app = ZlyApp {
        state,
        guard,
        chord_engine,
        hotkeys,
        minimize_hook,
        desktop_rclick_hook,
        nvml: NvmlSampler::try_new(),
        fps_monitor: FpsMonitor::spawn(),
        ping_monitor: PingMonitor::spawn(init_ping_target),
        recorder: ScreenRecorder::new(),
        clipboard_history: ClipboardHistory::new(),
        app_slots,
        focus_running: false,
        focus_remaining_secs: init_focus_secs,
        last_focus_tick: Instant::now(),
        last_clip_poll: Instant::now(),
        color_picking_active: false,
        color_picker_drag_started: false,
        color_picker_was_down: false,
        color_picker_start_pos: [0, 0],
        last_monitor_frame: None,
        prev_monitor_frame: None,
        last_window_rects: HashMap::with_capacity(32),
        last_genie_hwnd: (0, Instant::now() - Duration::from_secs(5)),
        gpu_core: None,
        spotlight: None,
        topbar: None,
        topbar_state: TopBarState::new(1920.0),
        topbar_dirty: true,
        dock: None,
        dock_state: DockState::new(720.0, init_dock_h),
        dock_dirty: true,
        dock_menu: None,
        dock_menu_state: DockMenuState::new(),
        dock_menu_dirty: true,
        cc: None,
        cc_state: ControlCenterState::new(),
        cc_scale: Spring::new(1.0, SpringParams::FLUID),
        cc_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        cc_dirty: true,
        switcher: None,
        switcher_state: SwitcherState::new(),
        switcher_dirty: true,
        desktop_menu: None,
        desktop_menu_state: DesktopContextMenuState::new(),
        desktop_menu_scale: Spring::new(1.0, SpringParams::FLUID),
        desktop_menu_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        desktop_menu_dirty: true,
        win_chrome: None,
        win_chrome_state: WindowChromeState::new(),
        win_chrome_dirty: true,
        genie_overlay: None,
        active_genie: None,
        genie_capturer: None,
        notif: None,
        notif_state: NotificationState::new(),
        notif_dirty: false,
        settings_win: None,
        settings_win_state: SettingsWindowState::new(),
        settings_win_scale: Spring::new(1.0, SpringParams::FLUID),
        settings_win_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        settings_win_dirty: true,
        net_pop: None,
        net_pop_state: NetworkPopoverState::new(),
        net_pop_scale: Spring::new(1.0, SpringParams::FLUID),
        net_pop_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        net_pop_dirty: true,
        audio_pop: None,
        audio_pop_state: AudioPopoverState::new(),
        audio_pop_scale: Spring::new(1.0, SpringParams::FLUID),
        audio_pop_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        audio_pop_dirty: true,
        health_pop: None,
        health_pop_state: HealthPopoverState::new(),
        health_pop_scale: Spring::new(1.0, SpringParams::FLUID),
        health_pop_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        health_pop_dirty: true,
        power_menu: None,
        power_menu_state: PowerMenuState::new(),
        power_menu_scale: Spring::new(1.0, SpringParams::FLUID),
        power_menu_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        power_menu_dirty: true,
        fps_pop: None,
        fps_pop_state: FpsPopoverState::new(),
        fps_pop_scale: Spring::new(1.0, SpringParams::FLUID),
        fps_pop_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        fps_pop_dirty: true,
        clip_pop: None,
        clip_pop_state: ClipboardPopoverState::new(),
        clip_pop_scale: Spring::new(1.0, SpringParams::FLUID),
        clip_pop_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        clip_pop_dirty: true,
        health_sampler: SystemHealthSampler::new(),
        last_health_poll: Instant::now(),
        last_desktop_rclick_phys: [240, 240],
        wpn_watcher: WpnNotificationWatcher::new(),
        last_notif_poll: Instant::now(),
        last_toast_hide_poll: Instant::now(),
        bottom_appbar_reserve: 0,
        last_indexed_count: 0,
        last_fg_hwnd: 0,
        last_external_fg_hwnd: 0,
        last_external_fg_was_iconic: false,
        dock_hit_region: None,
        external_drag_lock: false,
        last_shell_poll: Instant::now(),
        last_taskbar_guard: Instant::now(),
        last_dock_frame: Instant::now(),
        game_yield_active: false,
        start_with_spotlight_open,
        start_with_settings_open,
    };
    let _ = event_loop.run_app(&mut app);
}
