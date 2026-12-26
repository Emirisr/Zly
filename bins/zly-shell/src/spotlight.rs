//! Spotlight launcher, File Browser, Quick Look inspector, and legacy embedded Settings view.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use winit::event::Modifiers;
use winit::window::Window;
use zly_core::math::eval_math;
use zly_core::spring::{Spring, SpringParams};
use zly_core::{FileFlags, GenerationCounter, SearchTelemetry};
use zly_gpu::{FULL_CLIP, GlassRenderer, TextAlign, UiCaret, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};
use zly_index::{FileTable, SearchScratch, active_simd_backend, search_top_k};
use zly_pal::FsIndexBackend;
use zly_win32::{Win32Platform, Win32Shell};

use crate::backdrop::LiveBackdropWorker;
use crate::icons::AsyncIconLoader;
use crate::preview::{QuickLookInfo, format_bytes, inspect_path, prettify_location};
use crate::storage::{PlaceKind, SavedPlace, SurfaceTheme, UserSettings, save_places};
use crate::ui_kit::{format_thousands, lerp_srgb_rgba};

pub(crate) const DEFAULT_W: f32 = 1040.0;
pub(crate) const DEFAULT_H: f32 = 648.0;
pub(crate) const MIN_W: f32 = 760.0;
pub(crate) const MIN_H: f32 = 460.0;

pub(crate) const SIDEBAR_W: f32 = 204.0;
pub(crate) const PREVIEW_W: f32 = 312.0;
pub(crate) const HEADER_H: f32 = 56.0;
pub(crate) const FOOTER_H: f32 = 30.0;
pub(crate) const ROW_H: f32 = 46.0;
pub(crate) const LIST_PAD_Y: f32 = 8.0;
pub(crate) const MAX_SEARCH_RESULTS: usize = 500;
pub(crate) const PLACES_TOP_Y: f32 = 82.0;
pub(crate) const PLACE_ROW_H: f32 = 30.0;
pub(crate) const PLACE_ROW_STEP: f32 = 33.0;
pub(crate) const SIDEBAR_BOTTOM_RESERVE: f32 = 72.0;

// Exact AegisDL Matte Carbon 2-Tone Typography
pub(crate) const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
pub(crate) const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ViewMode {
    Spotlight,
    Apps,
    Folder(PathBuf),
    Settings,
}

impl ViewMode {
    pub(crate) fn matches_place(&self, kind: &PlaceKind) -> bool {
        match (self, kind) {
            (ViewMode::Spotlight, PlaceKind::Spotlight) => true,
            (ViewMode::Apps, PlaceKind::Apps) => true,
            (ViewMode::Folder(a), PlaceKind::Folder(b)) => a == b,
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct DisplayItem {
    pub(crate) name: String,
    pub(crate) subtitle: String,
    pub(crate) right_label: String,
    pub(crate) full_path: String,
    pub(crate) extension: String,
    pub(crate) flags: FileFlags,
}

#[derive(Debug, Clone)]
pub(crate) struct RectF {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

impl RectF {
    pub(crate) fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsTab {
    Appearance = 0,
    Dock = 1,
    TopBarSystem = 2,
}

#[derive(Debug, Clone)]
pub(crate) enum HitAction {
    CloseWindow,
    MinimizeWindow,
    MaximizeWindow,
    SelectPlace(usize),
    MovePlaceUp(usize),
    MovePlaceDown(usize),
    RemovePlace(usize),
    PinCurrentFolder,
    AddPlaceFolder(bool),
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
pub(crate) enum SettingsDragSlider {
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
pub(crate) enum PendingWindowOp {
    None,
    Minimize,
    Close,
}

pub(crate) struct AppState {
    pub(crate) settings: UserSettings,
    pub(crate) platform: Win32Platform,
    pub(crate) table: Arc<Mutex<FileTable>>,
    pub(crate) _indexing_done: Arc<std::sync::atomic::AtomicBool>,
    pub(crate) gen_counter: GenerationCounter,
    pub(crate) scratch: SearchScratch,
    pub(crate) icon_loader: AsyncIconLoader,
    pub(crate) backdrop_worker: LiveBackdropWorker,

    pub(crate) places: Vec<SavedPlace>,
    pub(crate) places_scroll: usize,
    pub(crate) mode: ViewMode,
    pub(crate) settings_tab: SettingsTab,
    pub(crate) nav_history: Vec<ViewMode>,
    pub(crate) dragging_place: Option<usize>,

    pub(crate) query: String,
    pub(crate) math_answer: Option<(f64, String)>,
    pub(crate) items: Vec<DisplayItem>,
    pub(crate) telemetry: SearchTelemetry,
    pub(crate) selected: usize,

    // Smooth virtualized scrolling, macOS spring animations & 120ms hover states
    pub(crate) scroll_y: Spring,
    pub(crate) selection_visual_y: Spring,
    pub(crate) sidebar_pill_y: Spring,
    pub(crate) view_slide_x: Spring,
    pub(crate) glass_seg_x: Spring,
    pub(crate) win_scale: Spring,
    pub(crate) win_opacity: Spring,
    pub(crate) win_genie: Spring,
    pub(crate) pending_op: PendingWindowOp,
    pub(crate) is_minimized: bool,

    pub(crate) hover_levels: std::collections::HashMap<u32, f32>,
    pub(crate) pressed_id: Option<u32>,
    pub(crate) dragging_scrollbar: bool,
    pub(crate) scrollbar_track: RectF,
    pub(crate) dragging_settings_slider: Option<SettingsDragSlider>,
    pub(crate) global_liquid_track: RectF,
    pub(crate) dock_liquid_track: RectF,
    pub(crate) popover_glass_track: RectF,
    pub(crate) topbar_glass_track: RectF,
    pub(crate) dock_capsule_track: RectF,
    pub(crate) dock_size_track: RectF,
    pub(crate) dock_mag_track: RectF,
    pub(crate) dock_mag_spread_track: RectF,
    pub(crate) dock_mag_lift_track: RectF,

    // Live Quick Look inspector state
    pub(crate) quick_look: Option<QuickLookInfo>,
    pub(crate) preview_ready_for: String,

    // Interactive layout state
    pub(crate) win_w: f32,
    pub(crate) win_h: f32,
    pub(crate) win_pos_phys: [i32; 2],
    pub(crate) win_size_phys: [u32; 2],
    pub(crate) mon_pos_phys: [i32; 2],
    pub(crate) mon_size_phys: [u32; 2],
    pub(crate) dragging_window_offset: Option<(i32, i32)>,
    pub(crate) cursor_px: [f32; 2],
    pub(crate) modifiers: Modifiers,
    pub(crate) hit_boxes: Vec<(RectF, HitAction)>,
    pub(crate) toast: Option<(String, Instant)>,

    // Startup stray-Enter protection
    pub(crate) start_time: Instant,
    pub(crate) window_ready_at: Option<Instant>,
    pub(crate) armed_for_launch: bool,
    pub(crate) last_click: Option<(usize, Instant)>,
    pub(crate) last_frame: Instant,
    pub(crate) dirty: bool,
    pub(crate) dcomp_active: bool,
}

impl AppState {
    pub(crate) fn new(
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
            places_scroll: 0,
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

    pub(crate) fn update_monitor_bounds(&mut self, window: &Window) {
        if let Some(mon) = window.current_monitor() {
            let mpos = mon.position();
            let msize = mon.size();
            self.mon_pos_phys = [mpos.x, mpos.y];
            self.mon_size_phys = [msize.width.max(1), msize.height.max(1)];
        }
    }

    pub(crate) fn sync_backdrop_worker(&self) {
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

    pub(crate) fn snap_window_animations_settled(&mut self) {
        self.win_scale.snap_to(1.0);
        self.win_opacity.snap_to(1.0);
        self.win_genie.snap_to(0.0);
        self.view_slide_x.snap_to(0.0);
    }

    pub(crate) fn start_macos_minimize(&mut self) {
        self.pending_op = PendingWindowOp::Minimize;
        self.win_genie.set_target(1.0);
        self.win_opacity.set_target(0.0);
        self.dirty = true;
    }

    pub(crate) fn start_macos_close(&mut self) {
        self.pending_op = PendingWindowOp::Close;
        self.win_scale.set_target(0.93);
        self.win_opacity.set_target(0.0);
        self.dirty = true;
    }

    pub(crate) fn restore_from_minimize(&mut self) {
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

    pub(crate) fn places_visible_slots(&self) -> usize {
        let avail = (self.win_h - SIDEBAR_BOTTOM_RESERVE - PLACES_TOP_Y).max(PLACE_ROW_STEP);
        (avail / PLACE_ROW_STEP).floor().max(1.0) as usize
    }

    pub(crate) fn clamp_places_scroll(&mut self) {
        let max_scroll = self.places.len().saturating_sub(self.places_visible_slots());
        if self.places_scroll > max_scroll {
            self.places_scroll = max_scroll;
        }
    }

    pub(crate) fn scroll_places_by(&mut self, delta_rows: isize) {
        let max_scroll = self.places.len().saturating_sub(self.places_visible_slots());
        let next = (self.places_scroll as isize + delta_rows).clamp(0, max_scroll as isize) as usize;
        if next != self.places_scroll {
            self.places_scroll = next;
            if let Some(ty) = self.sidebar_target_y() {
                self.sidebar_pill_y.snap_to(ty);
            }
            self.dirty = true;
        }
    }

    pub(crate) fn sidebar_target_y(&self) -> Option<f32> {
        if self.mode == ViewMode::Settings {
            return Some(self.win_h - 44.0);
        }
        let vis = self.places_visible_slots();
        let pi = self
            .places
            .iter()
            .position(|p| self.mode.matches_place(&p.kind))?;
        if pi < self.places_scroll || pi >= self.places_scroll + vis {
            return None;
        }
        Some(PLACES_TOP_Y + (pi - self.places_scroll) as f32 * PLACE_ROW_STEP)
    }

    pub(crate) fn navigate_to_animated(&mut self, next: ViewMode, push_history: bool, slide_from: f32) {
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

    pub(crate) fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
        self.dirty = true;
    }

    pub(crate) fn navigate_to(&mut self, next: ViewMode, push_history: bool) {
        self.navigate_to_animated(next, push_history, 24.0);
    }

    pub(crate) fn navigate_back(&mut self) {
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

    pub(crate) fn navigate_up(&mut self) {
        if let ViewMode::Folder(p) = &self.mode
            && let Some(parent) = p.parent()
        {
            self.navigate_to(ViewMode::Folder(parent.to_path_buf()), true);
        }
    }

    pub(crate) fn pin_current_folder(&mut self) {
        let ViewMode::Folder(dir) = self.mode.clone() else {
            return;
        };
        if !self.add_place_folder(dir) {
            self.show_toast("Already pinned in Places");
        }
    }

    pub(crate) fn add_place_folder(&mut self, dir: PathBuf) -> bool {
        let Some(label) = insert_place_folder_unique(&mut self.places, dir) else {
            self.show_toast("Folder is already in Places");
            return false;
        };
        save_places(&self.places);
        let vis = self.places_visible_slots();
        if self.places.len() > vis {
            self.places_scroll = self.places.len() - vis;
        }
        if let Some(ty) = self.sidebar_target_y() {
            self.sidebar_pill_y.set_target(ty);
        }
        self.show_toast(format!("Added \"{label}\" to Places"));
        true
    }

    pub(crate) fn is_current_folder_pinned(&self) -> bool {
        let ViewMode::Folder(dir) = &self.mode else {
            return true;
        };
        let key = normalize_place_path_key(dir);
        self.places
            .iter()
            .any(|p| matches!(&p.kind, PlaceKind::Folder(pb) if normalize_place_path_key(pb) == key))
    }

    pub(crate) fn move_place(&mut self, idx: usize, delta: isize) {
        if idx == 0 || idx >= self.places.len() {
            return;
        }
        let target = (idx as isize + delta).clamp(1, (self.places.len() - 1) as isize) as usize;
        if target != idx {
            self.places.swap(idx, target);
            save_places(&self.places);
            if let Some(ty) = self.sidebar_target_y() {
                self.sidebar_pill_y.set_target(ty);
            }
            self.dirty = true;
        }
    }

    pub(crate) fn remove_place(&mut self, idx: usize) {
        if idx == 0 || idx >= self.places.len() {
            return;
        }
        let removed = self.places.remove(idx);
        self.clamp_places_scroll();
        save_places(&self.places);
        if let Some(ty) = self.sidebar_target_y() {
            self.sidebar_pill_y.set_target(ty);
        }
        self.show_toast(format!("Removed \"{}\"", removed.label));
    }

    pub(crate) fn reset_places_to_default(&mut self) {
        self.places = crate::storage::default_places();
        self.places_scroll = 0;
        save_places(&self.places);
        if let Some(ty) = self.sidebar_target_y() {
            self.sidebar_pill_y.snap_to(ty);
        }
        self.show_toast("Restored default Places");
    }

    pub(crate) fn list_viewport_height(&self) -> f32 {
        let math_h = if self.math_answer.is_some() { 56.0 } else { 0.0 };
        (self.win_h - HEADER_H - FOOTER_H - math_h).max(100.0)
    }

    pub(crate) fn max_scroll(&self) -> f32 {
        let content_h = LIST_PAD_Y * 2.0 + self.items.len() as f32 * ROW_H;
        (content_h - self.list_viewport_height()).max(0.0)
    }

    pub(crate) fn ensure_selected_visible(&mut self) {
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

    pub(crate) fn move_selection(&mut self, delta: isize) {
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

    pub(crate) fn scroll_by(&mut self, delta_px: f32) {
        let max_s = self.max_scroll();
        if max_s <= 0.0 {
            return;
        }
        let next = (self.scroll_y.target + delta_px).clamp(0.0, max_s);
        self.scroll_y.set_target(next);
        self.dirty = true;
    }

    pub(crate) fn refresh_items(&mut self) {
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

    pub(crate) fn update_quick_look(&mut self) {
        if let Some(item) = self.items.get(self.selected) {
            let info = inspect_path(Path::new(&item.full_path), &item.name, &item.extension);
            self.icon_loader.request_preview(&item.full_path);
            self.quick_look = Some(info);
        } else {
            self.quick_look = None;
        }
    }

    pub(crate) fn activate_selected(&mut self, reveal_folder: bool) -> bool {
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

    pub(crate) fn copy_selected_or_math(&mut self) {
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
    pub(crate) fn hover_t(&mut self, id: u32, is_hovered: bool) -> f32 {
        let entry = self.hover_levels.entry(id).or_insert(0.0);
        let target = if is_hovered { 1.0 } else { 0.0 };
        if (*entry - target).abs() > 0.005 {
            self.dirty = true;
        }
        *entry
    }

    pub(crate) fn tick_springs(&mut self) -> bool {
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
    pub(crate) fn action_hover_id(act: &HitAction) -> u32 {
        match act {
            HitAction::CloseWindow => 1,
            HitAction::MinimizeWindow => 2,
            HitAction::MaximizeWindow => 3,
            HitAction::SelectPlace(i) => 100 + *i as u32,
            HitAction::MovePlaceUp(i) => 200 + *i as u32,
            HitAction::MovePlaceDown(i) => 300 + *i as u32,
            HitAction::RemovePlace(i) => 400 + *i as u32,
            HitAction::PinCurrentFolder => 10,
            HitAction::AddPlaceFolder(is_hdr) => if *is_hdr { 81 } else { 82 },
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

    pub(crate) fn pump_icons(&mut self, renderer: &mut GlassRenderer, queue: &wgpu::Queue) -> bool {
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

    pub(crate) fn build_scene(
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

        scene.rim_optics = self.settings.window_rim_optics();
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

        // Modern Flat Frameless Window Controls (W1 — matching TopBar's clean `×` family):
        // Calm `#A1A1AA` at rest; per-button hover lights `×` red, `—` yellow, `+` green (zero dots!).
        let controls = [
            (0xEFu8, 0x44u8, 0x44u8, 8u32, HitAction::CloseWindow),
            (0xF5u8, 0x9Eu8, 0x0Bu8, 9u32, HitAction::MinimizeWindow),
            (0x22u8, 0xC5u8, 0x5Eu8, 10u32, HitAction::MaximizeWindow),
        ];
        for (di, (hr, hg, hb, sym_kind, act)) in controls.into_iter().enumerate() {
            let hit_rect = RectF {
                x: 13.0 + di as f32 * 22.0,
                y: 15.0,
                w: 22.0,
                h: 22.0,
            };
            let btn_hov = hit_rect.contains(self.cursor_px[0], self.cursor_px[1]);
            let gsz = 11.5f32;
            let gx = ox + (hit_rect.x + (hit_rect.w - gsz) * 0.5) * s;
            let gy = oy + (hit_rect.y + (hit_rect.h - gsz) * 0.5) * s;
            scene.quads.push(UiQuad::glyph(
                gx,
                gy,
                gsz * s,
                sym_kind,
                if btn_hov {
                    srgb_rgba(hr, hg, hb, 1.0)
                } else {
                    srgb_rgba(0xA1, 0xA1, 0xAA, 0.92)
                },
            ));
            self.hit_boxes.push((hit_rect, act));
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

        // Sidebar "PLACES" header + always-visible "+" Add Folder button (+ contextual "Pin" when in an unpinned folder)
        scene.texts.push(UiTextRun::single_line(
            "PLACES".to_owned(),
            ox + 18.0 * s,
            oy + 60.0 * s,
            sidebar_w - 88.0 * s,
            10.5 * s,
            14.0 * s,
            TEXT_SECONDARY,
        ));

        if matches!(self.mode, ViewMode::Folder(_)) && !self.is_current_folder_pinned() {
            let pin_r = RectF {
                x: SIDEBAR_W - 68.0,
                y: 56.0,
                w: 32.0,
                h: 20.0,
            };
            let ph = pin_r.contains(self.cursor_px[0], self.cursor_px[1]);
            let t = self.hover_t(10, ph);
            scene.quads.push(UiQuad::squircle(
                ox + pin_r.x * s,
                oy + pin_r.y * s,
                pin_r.w * s,
                pin_r.h * s,
                5.0 * s,
                lerp_srgb_rgba([0x18, 0x18, 0x1C], [0x22, 0x22, 0x27], t, 1.0),
                lerp_srgb_rgba([0x1E, 0x1E, 0x23], [0x2D, 0x2D, 0x34], t, 1.0),
                1.0 * s,
                0.0,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    "Pin".to_owned(),
                    ox + pin_r.x * s,
                    oy + (pin_r.y + 3.0) * s,
                    pin_r.w * s,
                    10.5 * s,
                    14.0 * s,
                    TEXT_PRIMARY,
                )
                .centered(),
            );
            self.hit_boxes.push((pin_r, HitAction::PinCurrentFolder));
        }

        // Always-visible "+" button right next to PLACES -> opens Win32 folder picker
        {
            let add_r = RectF {
                x: SIDEBAR_W - 32.0,
                y: 56.0,
                w: 22.0,
                h: 20.0,
            };
            let ah = add_r.contains(self.cursor_px[0], self.cursor_px[1]);
            let t = self.hover_t(81, ah);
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
            self.hit_boxes.push((add_r, HitAction::AddPlaceFolder(true)));
        }

        // Clamp sidebar scroll before drawing active pill & rows
        self.clamp_places_scroll();
        let vis_slots = self.places_visible_slots();
        let place_count = self.places.len();
        let start_pi = self.places_scroll;
        let end_pi = (start_pi + vis_slots).min(place_count);

        // Smooth macOS sliding active pill in Sidebar (glides between visible Places)
        if self.sidebar_target_y().is_some() {
            let pill_h = if self.mode == ViewMode::Settings { 32.0 } else { PLACE_ROW_H };
            let min_pill_y = PLACES_TOP_Y;
            let max_pill_y = (self.win_h - SIDEBAR_BOTTOM_RESERVE - pill_h).max(min_pill_y);
            let clamped_pill_y = if self.mode == ViewMode::Settings {
                self.sidebar_pill_y.value
            } else {
                self.sidebar_pill_y.value.clamp(min_pill_y, max_pill_y)
            };
            scene.quads.push(UiQuad::squircle(
                ox + 10.0 * s,
                oy + clamped_pill_y * s,
                sidebar_w - 20.0 * s,
                pill_h * s,
                8.0 * s,
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                card_bdr,
                1.0 * s,
                0.0,
            ));
        }

        for pi in start_pi..end_pi {
            let vis_row = pi - start_pi;
            let py_log = PLACES_TOP_Y + vis_row as f32 * PLACE_ROW_STEP;
            let py = oy + py_log * s;
            let active = self.mode.matches_place(&self.places[pi].kind);
            let glyph_kind = self.places[pi].glyph_kind;
            let place_label = self.places[pi].label.clone();
            let row_rect = RectF {
                x: 10.0,
                y: py_log,
                w: SIDEBAR_W - 20.0,
                h: PLACE_ROW_H,
            };
            let hovered = row_rect.contains(self.cursor_px[0], self.cursor_px[1]);
            let t = self.hover_t(100 + pi as u32, hovered);
            let is_dragged = self.dragging_place == Some(pi);

            if is_dragged && !active {
                scene.quads.push(UiQuad::squircle(
                    ox + 10.0 * s,
                    py,
                    sidebar_w - 20.0 * s,
                    PLACE_ROW_H * s,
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
                    PLACE_ROW_H * s,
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
                    let uh = ur.contains(self.cursor_px[0], self.cursor_px[1]);
                    scene.quads.push(UiQuad::glyph(
                        ox + (bx_up + 3.0) * s,
                        py + 10.0 * s,
                        10.0 * s,
                        13,
                        if uh {
                            srgb_rgba(0xF4, 0xF4, 0xF5, 1.0)
                        } else {
                            srgb_rgba(0x84, 0x84, 0x8E, 0.90)
                        },
                    ));
                    self.hit_boxes.push((ur, HitAction::MovePlaceUp(pi)));
                }
                if pi + 1 < place_count {
                    let dr = RectF { x: bx_dn, y: py_log + 6.0, w: 16.0, h: 18.0 };
                    let dh = dr.contains(self.cursor_px[0], self.cursor_px[1]);
                    scene.quads.push(UiQuad::glyph(
                        ox + (bx_dn + 3.0) * s,
                        py + 10.0 * s,
                        10.0 * s,
                        14,
                        if dh {
                            srgb_rgba(0xF4, 0xF4, 0xF5, 1.0)
                        } else {
                            srgb_rgba(0x84, 0x84, 0x8E, 0.90)
                        },
                    ));
                    self.hit_boxes.push((dr, HitAction::MovePlaceDown(pi)));
                }
                let rr = RectF { x: bx_rm, y: py_log + 6.0, w: 16.0, h: 18.0 };
                let rh = rr.contains(self.cursor_px[0], self.cursor_px[1]);
                scene.quads.push(UiQuad::glyph(
                    ox + (bx_rm + 3.5) * s,
                    py + 10.5 * s,
                    9.0 * s,
                    8,
                    if rh {
                        srgb_rgba(0xEF, 0x44, 0x44, 1.0)
                    } else {
                        srgb_rgba(0x84, 0x84, 0x8E, 0.90)
                    },
                ));
                self.hit_boxes.push((rr, HitAction::RemovePlace(pi)));
            }

            let select_w = if show_edit_btns {
                SIDEBAR_W - 74.0
            } else {
                SIDEBAR_W - 20.0
            };
            self.hit_boxes.push((
                RectF { x: 10.0, y: py_log, w: select_w, h: PLACE_ROW_H },
                HitAction::SelectPlace(pi),
            ));
        }

        // Subtle sidebar scrollbar thumb when user pins more places than fit vertically
        if place_count > vis_slots {
            let track_y = PLACES_TOP_Y;
            let track_h = (vis_slots as f32 * PLACE_ROW_STEP - 3.0).max(30.0);
            let thumb_h = (track_h * (vis_slots as f32 / place_count as f32)).clamp(24.0, track_h);
            let max_s = (place_count - vis_slots).max(1) as f32;
            let frac = self.places_scroll as f32 / max_s;
            let thumb_y = track_y + frac * (track_h - thumb_h);
            scene.quads.push(UiQuad::squircle(
                ox + (SIDEBAR_W - 5.0) * s,
                oy + thumb_y * s,
                2.5 * s,
                thumb_h * s,
                1.25 * s,
                srgb_rgba(0x52, 0x52, 0x5B, 0.72),
                [0.0; 4],
                0.0,
                0.0,
            ));
        }

        // Sidebar Bottom Action Area: "+ Add Folder..." button + aligned Footer (count + "Reset")
        {
            let add_btn = RectF {
                x: 10.0,
                y: self.win_h - FOOTER_H - 34.0,
                w: SIDEBAR_W - 20.0,
                h: 26.0,
            };
            let ab_hov = add_btn.contains(self.cursor_px[0], self.cursor_px[1]);
            let t = self.hover_t(82, ab_hov);
            scene.quads.push(UiQuad::squircle(
                ox + add_btn.x * s,
                oy + add_btn.y * s,
                add_btn.w * s,
                add_btn.h * s,
                7.0 * s,
                lerp_srgb_rgba([0x18, 0x18, 0x1C], [0x22, 0x22, 0x27], t, card_a),
                lerp_srgb_rgba([0x1E, 0x1E, 0x23], [0x2D, 0x2D, 0x34], t, 1.0),
                1.0 * s,
                0.0,
            ));
            scene.quads.push(UiQuad::glyph(
                ox + (add_btn.x + 11.0) * s,
                oy + (add_btn.y + 7.5) * s,
                11.0 * s,
                10,
                srgb_rgba(0xF4, 0xF4, 0xF5, 0.90),
            ));
            scene.texts.push(UiTextRun::single_line(
                "Add Folder...".to_owned(),
                ox + (add_btn.x + 28.0) * s,
                oy + (add_btn.y + 5.5) * s,
                (add_btn.w - 36.0) * s,
                12.0 * s,
                15.0 * s,
                TEXT_PRIMARY,
            ));
            self.hit_boxes.push((add_btn, HitAction::AddPlaceFolder(false)));

            // Continuous bottom hairline matching main panel FOOTER_H
            let sf_y = oy + h - footer_h;
            scene.quads.push(UiQuad::squircle(
                ox + 1.0 * s,
                sf_y,
                sidebar_w - 1.0 * s,
                1.0 * s,
                0.0,
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
                [0.0; 4],
                0.0,
                0.0,
            ));

            scene.texts.push(UiTextRun::single_line(
                format!("{place_count} places"),
                ox + 16.0 * s,
                sf_y + 7.5 * s,
                96.0 * s,
                11.5 * s,
                15.0 * s,
                TEXT_SECONDARY,
            ));

            let rst_r = RectF {
                x: SIDEBAR_W - 56.0,
                y: self.win_h - FOOTER_H + 3.0,
                w: 44.0,
                h: FOOTER_H - 6.0,
            };
            let rh = rst_r.contains(self.cursor_px[0], self.cursor_px[1]);
            scene.texts.push(
                UiTextRun::single_line(
                    "Reset".to_owned(),
                    ox + rst_r.x * s,
                    sf_y + 7.5 * s,
                    rst_r.w * s,
                    11.5 * s,
                    15.0 * s,
                    if rh { TEXT_PRIMARY } else { TEXT_SECONDARY },
                )
                .right(),
            );
            self.hit_boxes.push((rst_r, HitAction::ResetPlacesSetting));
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

    pub(crate) fn build_settings_view(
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
                    let sw_gap = 4.0f32;
                    let sw_n = SurfaceTheme::ALL.len() as f32;
                    let sw_w = (half_w - 24.0 - sw_gap * (sw_n - 1.0)) / sw_n;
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

    pub(crate) fn build_clean_footer(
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

/// Normalizes a Windows folder path for case- and trailing-slash-insensitive deduplication.
pub(crate) fn normalize_place_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    let trimmed = raw.trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        format!("{}\\", trimmed.to_ascii_lowercase())
    } else {
        trimmed.to_ascii_lowercase()
    }
}

/// Inserts a folder into `places` if not already present (case-insensitive on Windows).
/// Returns `Some(label)` when added, or `None` if a matching folder already exists.
pub(crate) fn insert_place_folder_unique(
    places: &mut Vec<SavedPlace>,
    dir: PathBuf,
) -> Option<String> {
    let key = normalize_place_path_key(&dir);
    if places
        .iter()
        .any(|p| matches!(&p.kind, PlaceKind::Folder(pb) if normalize_place_path_key(pb) == key))
    {
        return None;
    }
    let is_drive_root = dir.file_name().is_none();
    let raw_label = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.to_string_lossy().trim_end_matches(['\\', '/']).to_owned());
    let label = raw_label.replace('|', "-");
    let label = if label.is_empty() {
        "Folder".to_owned()
    } else {
        label
    };
    places.push(SavedPlace {
        label: label.clone(),
        kind: PlaceKind::Folder(dir),
        glyph_kind: if is_drive_root { 6 } else { 2 },
    });
    Some(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_place_folder_deduplicates_case_and_slashes() {
        let mut places = vec![SavedPlace {
            label: "Spotlight".to_owned(),
            kind: PlaceKind::Spotlight,
            glyph_kind: 0,
        }];
        let added = insert_place_folder_unique(&mut places, PathBuf::from(r"C:\Projects\MyApp"));
        assert_eq!(added.as_deref(), Some("MyApp"));
        assert_eq!(places.len(), 2);
        assert_eq!(places[1].glyph_kind, 2);

        // Same folder with different casing and trailing slash must be deduplicated
        let dup = insert_place_folder_unique(&mut places, PathBuf::from(r"c:\projects\myapp\"));
        assert!(dup.is_none());
        assert_eq!(places.len(), 2);
    }

    #[test]
    fn insert_place_drive_root_uses_drive_glyph_and_clean_label() {
        let mut places = Vec::new();
        let added = insert_place_folder_unique(&mut places, PathBuf::from(r"D:\"));
        assert_eq!(added.as_deref(), Some("D:"));
        assert_eq!(places[0].glyph_kind, 6);

        let dup = insert_place_folder_unique(&mut places, PathBuf::from(r"d:"));
        assert!(dup.is_none());
    }

    #[test]
    fn insert_place_sanitizes_pipe_delimiter_for_persistence() {
        let mut places = Vec::new();
        let added = insert_place_folder_unique(&mut places, PathBuf::from(r"C:\Work|Alpha"));
        assert_eq!(added.as_deref(), Some("Work-Alpha"));
    }
}

