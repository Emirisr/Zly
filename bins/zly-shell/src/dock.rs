//! Authentic macOS Tahoe 3D Curved Liquid Glass Floating Dock:
//! - True 3D sculpted curved glass capsule (`UiQuad::glass_capsule`) with floating drop shadow,
//!   optical Fresnel reflections, curved bevel refraction, and ZERO black corners!
//! - Smooth finite-support raised-cosine macOS Magnification wave (`1.0x -> 1.9x`),
//!   frame-rate-independent exponential smoothing, full vertical hover zone (zero drop-out
//!   oscillation), and stable running-app slot ordering (ZERO jitter/trembling!).
//! - Native 256x256 mipmapped Retina app icons + sleek translucent Spotlight/Settings icons
//! - Guaranteed 12px clean air gap between the tallest magnified icon and the floating label pill

use std::collections::HashMap;
use std::path::Path;

use zly_gpu::{FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};
use zly_win32::RunningAppInfo;

use crate::icons::AsyncIconLoader;
use crate::storage::{DockStyle, UserSettings};
use crate::ui_kit::{HitBox, PopoverStyle, draw_popover_shell_rect};

const TOOLTIP_H: f32 = 24.0;
const TOOLTIP_GAP: f32 = 10.0;

#[inline]
pub fn dock_icon_spacing_log(settings: &UserSettings) -> f32 {
    (settings.dock_icon_spacing as f32).clamp(0.0, 28.0)
}

#[inline]
pub fn dock_bottom_margin_log(settings: &UserSettings) -> f32 {
    (settings.dock_bottom_gap as f32).clamp(0.0, 40.0)
}

pub const DOCK_MENU_W_LOGICAL: f32 = 224.0;
pub const DOCK_MENU_H_LOGICAL: f32 = 178.0;
const DOCK_MENU_PAD_X: f32 = 22.0; // Room for soft 3D floating drop shadow!
const DOCK_MENU_PAD_BOT: f32 = 20.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_DANGER: [u8; 4] = [0xF0, 0x71, 0x78, 0xFF];

/// Maximum extra icon size (logical px) at the peak of the macOS magnification wave.
#[inline]
pub fn dock_max_boost(settings: &UserSettings) -> f32 {
    if !settings.dock_mag_enabled || settings.dock_magnification == 0 {
        return 0.0;
    }
    let base = (settings.dock_icon_size as f32).clamp(28.0, 68.0);
    let mag_factor = (settings.dock_magnification as f32 / 100.0).clamp(0.0, 1.0);
    (base * 0.96).clamp(28.0, 60.0) * mag_factor
}

/// Computes a STABLE Dock logical window height using the full `40px` bottom-gap ceiling so
/// dragging `Dock Bottom Gap` NEVER resizes the Dock window or recreates the swapchain (0 resizes!).
/// All transparent pixels above/beside the visible Dock pill are 100% excluded via kernel `SetWindowRgn`!
pub fn dock_window_height_log(settings: &UserSettings) -> f32 {
    let base = (settings.dock_icon_size as f32).clamp(28.0, 64.0);
    let cap_h = (settings.dock_capsule_height as f32).clamp(42.0, 84.0);
    let max_bottom_margin = 40.0f32;
    let max_possible_boost = (base * 0.96).clamp(24.0, 56.0);
    let max_possible_lift = 20.0f32;
    let base_bottom_from_bot = max_bottom_margin + ((cap_h - base) * 0.5).max(5.0);
    let max_icon_top_from_bottom =
        (base_bottom_from_bot + base + max_possible_boost + max_possible_lift)
            .max(max_bottom_margin + cap_h + 10.0);
    (max_icon_top_from_bottom + TOOLTIP_GAP + TOOLTIP_H + 10.0).ceil()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockItemKind {
    Spotlight,
    Settings,
    PinnedApp { exe_path: String },
    RunningApp { exe_path: String, hwnd: isize },
}

#[derive(Debug, Clone)]
pub struct DockItem {
    pub label: String,
    pub kind: DockItemKind,
    pub running_hwnd: Option<isize>,
    pub is_focused: bool,
    pub icon_key: Option<String>,
    pub glyph_kind: u32,
    pub is_separator_before: bool,
}

impl DockItem {
    pub(crate) fn stable_id(&self) -> String {
        match &self.kind {
            DockItemKind::Spotlight => "__spotlight__".to_owned(),
            DockItemKind::Settings => "__settings__".to_owned(),
            DockItemKind::PinnedApp { exe_path } => format!("pin:{}", exe_path.to_ascii_lowercase()),
            DockItemKind::RunningApp { exe_path, .. } => {
                format!("run:{}", exe_path.to_ascii_lowercase())
            }
        }
    }
}

/// Logical Dock reorder group:
/// - Group 0: Pinned items (`Spotlight` + `PinnedApp`) — freely reorderable & persisted in `settings.txt`
/// - Group 1: Active unpinned `RunningApp` items — freely reorderable live in `running_order`
/// - Group 2: `Settings` (if enabled after separator)
#[inline]
fn dock_reorder_group(kind: &DockItemKind) -> u8 {
    match kind {
        DockItemKind::Spotlight | DockItemKind::PinnedApp { .. } => 0,
        DockItemKind::RunningApp { .. } => 1,
        DockItemKind::Settings => 2,
    }
}

#[derive(Debug, Clone)]
pub struct DockHitRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub item_idx: usize,
}

impl DockHitRect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Debug, Clone)]
pub enum DockMenuAction {
    OpenOrFocus(usize),
    CloseRunning(isize),
    RevealPath(String),
    RemoveFromDock(usize),
}

pub type DockMenuRow = HitBox<DockMenuAction>;

/// Separate floating Right-Click Context Menu window for Dock icons.
pub struct DockMenuState {
    pub item: Option<(usize, DockItem)>,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub rows: Vec<DockMenuRow>,
}

impl DockMenuState {
    pub fn new() -> Self {
        Self {
            item: None,
            cursor_log: [-100.0, -100.0],
            hovered: false,
            rows: Vec::with_capacity(4),
        }
    }

    pub fn open_for(&mut self, idx: usize, item: DockItem) {
        self.item = Some((idx, item));
        self.rows.clear();
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<DockMenuAction> {
        self.rows
            .iter()
            .find(|r| r.contains(lx, ly))
            .map(|r| r.action.clone())
    }

    pub fn build_scene(
        &mut self,
        scale: f32,
        settings: &UserSettings,
        win_rect_norm: [f32; 4],
        dcomp_active: bool,
        time_sec: f32,
        scene: &mut UiScene,
    ) {
        scene.quads.clear();
        scene.icon_sprites.clear();
        scene.preview_sprite = None;
        scene.texts.clear();
        scene.caret = None;
        self.rows.clear();

        let s = scale;
        let mix = settings.popover_glass_mix();
        let style = PopoverStyle::from_settings(settings, mix);

        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.cursor_px = [self.cursor_log[0] * s, self.cursor_log[1] * s];
        scene.win_anim = [1.0, 1.0, 0.0, 0.0];
        scene.win_rect_norm = win_rect_norm;
        scene.rim_optics = settings.popover_rim_optics();
        scene.glass_mode = if mix > 0.005 { 1 } else { 0 };
        scene.glass_mix = mix;
        scene.clear_color = if dcomp_active {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.0056, 0.0056, 0.0070, 1.0]
        };

        let Some((idx, ref item)) = self.item else {
            return;
        };

        let mut entries: Vec<(&str, [u8; 4], DockMenuAction)> = vec![(
            if item.running_hwnd.is_some() {
                "Focus Window"
            } else {
                "Open"
            },
            TEXT_PRIMARY,
            DockMenuAction::OpenOrFocus(idx),
        )];
        if let Some(hwnd) = item.running_hwnd {
            entries.push(("Close App", TEXT_DANGER, DockMenuAction::CloseRunning(hwnd)));
        }
        if let Some(ref p) = item.icon_key {
            entries.push((
                "Show in Explorer",
                TEXT_PRIMARY,
                DockMenuAction::RevealPath(p.clone()),
            ));
        }
        if matches!(
            item.kind,
            DockItemKind::Spotlight | DockItemKind::Settings | DockItemKind::PinnedApp { .. }
        ) {
            entries.push((
                "Remove from Dock",
                TEXT_DANGER,
                DockMenuAction::RemoveFromDock(idx),
            ));
        }

        let mh = entries.len() as f32 * 30.0 + 12.0;
        let mw = DOCK_MENU_W_LOGICAL - DOCK_MENU_PAD_X * 2.0;
        let mx = DOCK_MENU_PAD_X;
        let my = (DOCK_MENU_H_LOGICAL - DOCK_MENU_PAD_BOT - mh).max(8.0);

        // Pure calm flat TopBar/Popover shell (`UiQuad::flat_glass_panel` — ZERO vertical white gradient!)
        draw_popover_shell_rect(scene, s, &style, mx, my, mw, mh, 12.0);

        let mut ry = my + 6.0;
        for (label, color, action) in entries {
            let row = DockMenuRow {
                x: mx + 6.0,
                y: ry,
                w: mw - 12.0,
                h: 28.0,
                action,
            };
            let hov = self.hovered && row.contains(self.cursor_log[0], self.cursor_log[1]);
            if hov {
                scene.quads.push(UiQuad::squircle(
                    row.x * s,
                    row.y * s,
                    row.w * s,
                    row.h * s,
                    7.0 * s,
                    style.hover_fill,
                    [0.0; 4],
                    0.0,
                    0.0,
                ));
            }
            scene.texts.push(UiTextRun::single_line(
                label.to_owned(),
                (row.x + 11.0) * s,
                (row.y + 6.0) * s,
                (row.w - 18.0) * s,
                12.5 * s,
                16.0 * s,
                color,
            ));
            self.rows.push(row);
            ry += 30.0;
        }
    }
}

pub struct DockState {
    pub width_log: f32,
    pub height_log: f32,
    pub cursor_log: [f32; 2],
    pub smooth_cursor_x: f32,
    pub was_hovered: bool,
    pub hovered: bool,
    /// Brief live magnification preview timer when user drags Dock magnification sliders in Settings!
    pub preview_timer: f32,
    /// Exact visible Dock capsule rect `[x, y, w, h]` in logical window coordinates (for tight hit-testing).
    pub pill_rect_log: [f32; 4],
    /// Exact visible Dock capsule corner radius in logical px.
    pub pill_radius_log: f32,
    /// Adaptive App Harmony: smoothly harmonizes Dock color & optional full-width shelf with the
    /// active maximized app directly above the Dock (e.g. Antigravity IDE / Obsidian / Chrome).
    pub app_harmony_active: bool,
    pub app_harmony_mix: f32,
    pub app_harmony_rgb: [f32; 3],
    pub app_harmony_target_rgb: [u8; 3],
    /// Multi-Zone Split-Color App Harmony segments (`[x0_norm, x1_norm]`, smoothed `[r, g, b]`)
    /// so side-by-side snapped apps tint their exact half/third of the Dock shelf independently!
    pub app_harmony_segments: Vec<([f32; 2], [f32; 3])>,
    pub app_harmony_target_segments: Vec<([f32; 2], [u8; 3])>,
    pub items: Vec<DockItem>,
    pub scales: Vec<f32>,
    /// Smooth macOS launch/focus bounce phase (`0.0` = idle, `> 0.0` = active hop timer).
    pub bounce_timers: Vec<f32>,
    /// Per-icon bounce total duration (`0.56` = double-hop launch, `0.26` = single-hop focus).
    pub bounce_durations: Vec<f32>,
    /// Currently pressed Dock icon index (`MouseInput::Pressed` -> `Released` tactile squish).
    pub pressed_idx: Option<usize>,
    /// Logical cursor `(lx, ly)` when left mouse button was pressed (for 6px drag-to-reorder threshold).
    pub press_start_log: [f32; 2],
    /// Active dragged Dock icon index during live drag-to-reorder (`None` when not dragging).
    pub dragging_idx: Option<usize>,
    /// Horizontal offset between cursor `lx` and dragged icon center `cx` when drag activated.
    pub drag_grab_offset_x: f32,
    /// True if the current drag swapped at least one icon slot (triggers single disk save on drop).
    pub drag_order_changed: bool,
    /// Per-icon smooth horizontal slide offset (logical px) decaying exponentially to `0.0` on slot swaps.
    pub visual_offset_x: Vec<f32>,
    /// Smooth tactile press depth (`0.0` = rest, `1.0` = fully pressed down).
    pub press_depths: Vec<f32>,
    /// Legacy click pop decay vector (kept synced for compatibility).
    pub press_pops: Vec<f32>,
    /// Per-icon smooth enter/exit presence (`0.0` = collapsed, `1.0` = fully present) for D1 animation.
    pub presence: Vec<f32>,
    /// Marks items currently animating out (`presence -> 0.0`) before being pruned cleanly.
    pub exiting: Vec<bool>,
    /// Becomes `true` after Frame 1 renders so startup icons appear instantly while subsequent
    /// app spawns/exits glide smoothly in and out!
    has_rendered_once: bool,
    /// Tracks Zly Settings window `(hwnd, is_focused)` while open so Settings appears cleanly in the
    /// Dock (Z2) with smooth D1 spawn/exit and can be refocused from behind other apps!
    pub settings_running: Option<(isize, bool)>,
    pub hit_rects: Vec<DockHitRect>,
    pinned_templates: Vec<(String, String)>,
    /// Preserves stable slot order for unpinned running apps across Z-order changes!
    running_order: Vec<String>,
}

impl DockState {
    pub fn new(width_log: f32, height_log: f32) -> Self {
        let pinned_templates = discover_default_pinned_apps();
        let mut st = Self {
            width_log,
            height_log,
            cursor_log: [-100.0, -100.0],
            smooth_cursor_x: -100.0,
            was_hovered: false,
            hovered: false,
            preview_timer: 0.0,
            pill_rect_log: [0.0, 0.0, width_log, 54.0],
            pill_radius_log: 18.0,
            app_harmony_active: false,
            app_harmony_mix: 0.0,
            app_harmony_rgb: [24.0, 24.0, 28.0],
            app_harmony_target_rgb: [0x18, 0x18, 0x1C],
            app_harmony_segments: Vec::new(),
            app_harmony_target_segments: Vec::new(),
            items: Vec::with_capacity(24),
            scales: Vec::with_capacity(24),
            bounce_timers: Vec::with_capacity(24),
            bounce_durations: Vec::with_capacity(24),
            pressed_idx: None,
            press_start_log: [0.0, 0.0],
            dragging_idx: None,
            drag_grab_offset_x: 0.0,
            drag_order_changed: false,
            visual_offset_x: Vec::with_capacity(24),
            press_depths: Vec::with_capacity(24),
            press_pops: Vec::with_capacity(24),
            presence: Vec::with_capacity(24),
            exiting: Vec::with_capacity(24),
            has_rendered_once: false,
            settings_running: None,
            hit_rects: Vec::with_capacity(24),
            pinned_templates,
            running_order: Vec::with_capacity(16),
        };
        st.sync_running_apps(&[], &UserSettings::default());
        st
    }

    pub fn set_app_harmony_color(&mut self, rgb: [u8; 3]) {
        self.app_harmony_target_rgb = rgb;
    }

    pub fn set_app_harmony_segments(&mut self, segs: Vec<([f32; 2], [u8; 3])>) {
        if segs.len() < 2 {
            self.app_harmony_target_segments.clear();
            self.app_harmony_segments.clear();
            return;
        }
        let shape_changed = self.app_harmony_segments.len() != segs.len()
            || self
                .app_harmony_segments
                .iter()
                .zip(segs.iter())
                .any(|((a, _), (b, _))| (a[0] - b[0]).abs() > 0.03 || (a[1] - b[1]).abs() > 0.03);
        if shape_changed {
            self.app_harmony_segments = segs
                .iter()
                .map(|&(sp, rgb)| (sp, [rgb[0] as f32, rgb[1] as f32, rgb[2] as f32]))
                .collect();
        } else {
            for (cur, &(sp, _)) in self.app_harmony_segments.iter_mut().zip(segs.iter()) {
                cur.0 = sp;
            }
        }
        self.app_harmony_target_segments = segs;
    }

    pub fn set_app_harmony_active(&mut self, active: bool) -> bool {
        if self.app_harmony_active != active {
            self.app_harmony_active = active;
            true
        } else {
            false
        }
    }

    pub fn is_presence_animating(&self) -> bool {
        self.exiting.iter().any(|&ex| ex)
            || self.presence.iter().any(|&p| (1.0 - p).abs() > 0.004)
    }

    /// Returns a `+4px` padded rectangular physical-pixel hit/clip region (`radius = 0` -> `CreateRectRgn`)
    /// so NOT A SINGLE PIXEL of the `n = 3.0` curved Liquid Glass bevel or corner reflection is EVER
    /// shaved off when idle (and ZERO dark shadow exists outside the pill -> 100% invisible margin!).
    pub fn idle_hit_region_phys(&self, scale: f32, settings: &UserSettings) -> ([i32; 4], i32) {
        let [px, py, pw, ph] = self.pill_rect_log;
        // Option 1: Draw & cover full-width Adaptive Harmony strip whenever a bottom strip is
        // actually reserved (`FullWidth*` or `reserve_dock_work_area`) for ANY `dock_bottom_gap`
        // (0..=40px). When `FloatingPill` has `reserve_dock_work_area = false`, apps extend all
        // the way to `mon_h` (0px gap) so no full-width backing strip is needed or hit-tested!
        let has_reserved_strip =
            settings.dock_style.is_full_width() || settings.reserve_dock_work_area;
        let draw_harmony_strip = settings.dock_app_harmony
            && settings.dock_harmony_opacity > 0
            && has_reserved_strip
            && (self.app_harmony_active || self.app_harmony_mix > 0.02);
        if settings.dock_style.is_full_width() || draw_harmony_strip {
            let t = ((py - 4.0) * scale).floor().max(0.0) as i32;
            let r = (self.width_log * scale).ceil() as i32;
            let b = (self.height_log * scale).ceil() as i32;
            return ([0, t, r.max(1), b.max(t + 1)], 0);
        }
        let mut top = py;
        for r in &self.hit_rects {
            if r.y < top {
                top = r.y;
            }
        }
        // 6px margin protects 3D bevel, AA edge, and micro-settle tails from ever being shaved.
        let pad = 6.0;
        let l = ((px - pad) * scale).floor().max(0.0) as i32;
        let t = ((top - pad) * scale).floor().max(0.0) as i32;
        let r = ((px + pw + pad) * scale).ceil() as i32;
        let b = ((py + ph + pad) * scale).ceil() as i32;
        ([l, t, r.max(l + 1), b.max(t + 1)], 0)
    }

    #[inline]
    pub fn is_dragging(&self) -> bool {
        self.dragging_idx.is_some()
    }

    #[inline]
    pub fn is_pressing_or_dragging(&self) -> bool {
        self.pressed_idx.is_some() || self.dragging_idx.is_some()
    }

    /// Immediate tactile press-down feedback (`2B` Phase 1 on `MouseInput::Pressed`).
    /// Also records press origin `(lx, ly)` so horizontal motion > 6px activates smooth drag-to-reorder.
    pub fn begin_press(&mut self, idx: usize, lx: f32, ly: f32) {
        if self.press_depths.len() != self.items.len() {
            self.press_depths.resize(self.items.len(), 0.0);
        }
        if idx < self.items.len() {
            self.pressed_idx = Some(idx);
            self.press_start_log = [lx, ly];
            self.dragging_idx = None;
            self.drag_order_changed = false;
            self.press_depths[idx] = self.press_depths[idx].max(0.58);
        }
    }

    /// Computes each Dock item's rest (unmagnified) horizontal center X in logical coordinates.
    fn rest_slot_centers_x(&self, settings: &UserSettings) -> (Vec<f32>, f32) {
        let count = self.items.len();
        let base = (settings.dock_icon_size as f32).clamp(28.0, 64.0);
        let icon_gap = dock_icon_spacing_log(settings);
        let sep_count = self.items.iter().filter(|i| i.is_separator_before).count();
        let rest_total_w = if count == 0 {
            0.0
        } else {
            count as f32 * (base + icon_gap) - icon_gap + sep_count as f32 * 18.0
        };
        let mut x = (self.width_log - rest_total_w) * 0.5;
        let mut centers = Vec::with_capacity(count);
        for item in &self.items {
            if item.is_separator_before {
                x += 18.0;
            }
            centers.push(x + base * 0.5);
            x += base + icon_gap;
        }
        (centers, base + icon_gap)
    }

    /// Advances live drag-to-reorder on cursor movement. Returns `true` when drag is active.
    pub fn update_drag(&mut self, lx: f32, settings: &UserSettings) -> bool {
        if self.visual_offset_x.len() != self.items.len() {
            self.visual_offset_x.resize(self.items.len(), 0.0);
        }
        if self.dragging_idx.is_none() {
            let Some(pidx) = self.pressed_idx else {
                return false;
            };
            if pidx >= self.items.len() || dock_reorder_group(&self.items[pidx].kind) > 1 {
                return false;
            }
            if (lx - self.press_start_log[0]).abs() <= 6.0 {
                return false;
            }
            let cx = self.icon_center_x(pidx);
            self.dragging_idx = Some(pidx);
            self.drag_grab_offset_x = self.press_start_log[0] - cx;
            if pidx < self.press_depths.len() {
                self.press_depths[pidx] = 0.0;
            }
        }

        let Some(mut idx) = self.dragging_idx else {
            return false;
        };
        if idx >= self.items.len() {
            self.dragging_idx = None;
            return false;
        }
        self.cursor_log[0] = lx;
        let group = dock_reorder_group(&self.items[idx].kind);
        let (centers, slot_step) = self.rest_slot_centers_x(settings);
        let drag_cx = lx - self.drag_grab_offset_x;

        // Swap smoothly across one or more slots while staying strictly inside the item's logical group.
        loop {
            if idx > 0
                && dock_reorder_group(&self.items[idx - 1].kind) == group
                && drag_cx < centers[idx - 1]
            {
                self.swap_dock_slots(idx, idx - 1, -slot_step);
                idx -= 1;
                self.dragging_idx = Some(idx);
                self.pressed_idx = Some(idx);
                self.drag_order_changed = true;
                continue;
            }
            if idx + 1 < self.items.len()
                && dock_reorder_group(&self.items[idx + 1].kind) == group
                && drag_cx > centers[idx + 1]
            {
                self.swap_dock_slots(idx, idx + 1, slot_step);
                idx += 1;
                self.dragging_idx = Some(idx);
                self.pressed_idx = Some(idx);
                self.drag_order_changed = true;
                continue;
            }
            break;
        }
        true
    }

    fn swap_dock_slots(&mut self, from_idx: usize, to_idx: usize, displaced_offset_delta: f32) {
        let sep_from = self.items[from_idx].is_separator_before;
        let sep_to = self.items[to_idx].is_separator_before;
        self.items.swap(from_idx, to_idx);
        // Keep separator anchors locked to slot positions so separators never drift mid-group!
        self.items[from_idx].is_separator_before = sep_from;
        self.items[to_idx].is_separator_before = sep_to;

        if from_idx < self.scales.len() && to_idx < self.scales.len() {
            self.scales.swap(from_idx, to_idx);
        }
        if from_idx < self.bounce_timers.len() && to_idx < self.bounce_timers.len() {
            self.bounce_timers.swap(from_idx, to_idx);
        }
        if from_idx < self.bounce_durations.len() && to_idx < self.bounce_durations.len() {
            self.bounce_durations.swap(from_idx, to_idx);
        }
        if from_idx < self.press_depths.len() && to_idx < self.press_depths.len() {
            self.press_depths.swap(from_idx, to_idx);
        }
        if from_idx < self.press_pops.len() && to_idx < self.press_pops.len() {
            self.press_pops.swap(from_idx, to_idx);
        }
        if from_idx < self.visual_offset_x.len() && to_idx < self.visual_offset_x.len() {
            self.visual_offset_x.swap(from_idx, to_idx);
            // Compensate the displaced neighbor (now living at `from_idx`) so it glides smoothly!
            self.visual_offset_x[from_idx] += displaced_offset_delta;
        }
        if from_idx < self.presence.len() && to_idx < self.presence.len() {
            self.presence.swap(from_idx, to_idx);
        }
        if from_idx < self.exiting.len() && to_idx < self.exiting.len() {
            self.exiting.swap(from_idx, to_idx);
        }
    }

    /// Finalizes an active drag-to-reorder on mouse release.
    /// Returns `(was_drag, order_changed)`. If `was_drag` is `true`, caller MUST NOT launch the app!
    pub fn finish_drag(&mut self, settings: &mut UserSettings) -> (bool, bool) {
        let Some(didx) = self.dragging_idx.take() else {
            return (false, false);
        };
        self.pressed_idx = None;
        if didx < self.items.len() {
            let (centers, _) = self.rest_slot_centers_x(settings);
            if didx < centers.len() && didx < self.visual_offset_x.len() {
                let drag_cx = self.cursor_log[0] - self.drag_grab_offset_x;
                self.visual_offset_x[didx] = (drag_cx - centers[didx]).clamp(-160.0, 160.0);
            }
        }
        let changed = std::mem::take(&mut self.drag_order_changed);
        if changed {
            // Persist Group 0 (Pinned + Spotlight) custom order into `settings.dock_pinned_order`
            let mut next_pinned: Vec<String> = self
                .items
                .iter()
                .filter(|it| dock_reorder_group(&it.kind) == 0)
                .map(|it| it.stable_id())
                .collect();
            for old_id in &settings.dock_pinned_order {
                if !next_pinned.contains(old_id) {
                    next_pinned.push(old_id.clone());
                }
            }
            settings.dock_pinned_order = next_pinned;

            // Update live Group 1 (`running_order`) order in-place
            self.running_order = self
                .items
                .iter()
                .filter_map(|it| match &it.kind {
                    DockItemKind::RunningApp { exe_path, .. } => {
                        Some(exe_path.to_ascii_lowercase())
                    }
                    _ => None,
                })
                .collect();
        }
        (true, changed)
    }

    /// Releases the currently pressed Dock icon (`2B` Phase 2 on `MouseInput::Released`).
    pub fn release_press(&mut self) -> Option<usize> {
        self.pressed_idx.take()
    }

    /// Double-hop macOS launch bounce (seeded at 10% progress so frame 0 immediately lifts off!).
    pub fn trigger_launch_bounce(&mut self, idx: usize) {
        if self.bounce_durations.len() != self.items.len() {
            self.bounce_durations.resize(self.items.len(), 0.56);
        }
        if idx < self.bounce_timers.len() {
            let dur = 0.56f32;
            self.bounce_durations[idx] = dur;
            self.bounce_timers[idx] = dur * 0.90;
        }
    }

    /// Crisp single-hop macOS bounce when focusing/restoring an app or opening Spotlight/Settings.
    pub fn trigger_focus_bounce(&mut self, idx: usize) {
        if self.bounce_durations.len() != self.items.len() {
            self.bounce_durations.resize(self.items.len(), 0.56);
        }
        if idx < self.bounce_timers.len() {
            let dur = 0.26f32;
            self.bounce_durations[idx] = dur;
            self.bounce_timers[idx] = dur * 0.86;
        }
    }

    /// Evaluates current vertical bounce lift in logical pixels (zero dead initial frame!).
    pub fn compute_bounce_y(&self, idx: usize) -> f32 {
        let bt = self.bounce_timers.get(idx).copied().unwrap_or(0.0);
        if bt <= 0.0 {
            return 0.0;
        }
        let dur = self
            .bounce_durations
            .get(idx)
            .copied()
            .unwrap_or(0.56)
            .max(0.1);
        let phase = (1.0 - (bt / dur)).clamp(0.0, 1.0);
        if dur <= 0.32 {
            // Single snappy upward hop (focus / restore / shell toggle)
            (phase * std::f32::consts::PI).sin() * 10.5
        } else if phase < 0.56 {
            // Launch Hop 1: crisp 16px upward jump
            ((phase / 0.56) * std::f32::consts::PI).sin() * 16.0
        } else {
            // Launch Hop 2: smooth dampened follow-through
            (((phase - 0.56) / 0.44) * std::f32::consts::PI).sin() * 8.5
        }
    }

    /// Evaluates current press squish scale multiplier (`1.0` = normal, `0.88` = pressed down).
    pub fn compute_press_mul(&self, idx: usize) -> f32 {
        let depth = self.press_depths.get(idx).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        let pop = self.press_pops.get(idx).copied().unwrap_or(0.0);
        let pop_squish = (pop * std::f32::consts::PI).sin().abs() * 0.11;
        1.0 - (depth * 0.12).max(pop_squish)
    }

    /// Instant tactile macOS click feedback (zero-lag squish & pop on every Dock icon click!).
    #[allow(dead_code)]
    pub fn trigger_click_pop(&mut self, idx: usize) {
        if self.press_pops.len() != self.items.len() {
            self.press_pops.resize(self.items.len(), 0.0);
        }
        if idx < self.press_pops.len() {
            self.press_pops[idx] = 1.0;
        }
    }

    /// Triggers a smooth 1.4s live magnification wave preview on the center icon whenever
    /// the user adjusts Magnification / Spread / Lift in Settings!
    pub fn trigger_settings_preview(&mut self) {
        self.preview_timer = 1.4;
    }

    /// Returns true ONLY when logical cursor `(lx, ly)` is physically over the visible Dock capsule
    /// or a currently visible magnified icon — NEVER over the empty transparent area above or beside!
    pub fn is_cursor_over_visible_dock(&self, lx: f32, ly: f32) -> bool {
        let [px, py, pw, ph] = self.pill_rect_log;
        if pw > 1.0
            && ph > 1.0
            && lx >= px - 2.0
            && lx <= px + pw + 2.0
            && ly >= py - 2.0
            && ly <= py + ph + 4.0
        {
            return true;
        }
        self.hit_rects.iter().any(|r| r.contains(lx, ly))
    }

    pub fn preferred_window_size_log(
        &self,
        settings: &UserSettings,
        max_mon_w_log: f32,
    ) -> (f32, f32) {
        // 1A Architectural Lock: Keep the transparent DirectComposition Dock window permanently
        // full monitor width from startup so Floating Pill, Full-Width Glass, Full-Width Flat,
        // and Adaptive App Harmony NEVER resize/reconfigure the swapchain or shift Win32 HRGN
        // coordinates on minimize/restore! All empty space outside the visible Floating Pill is
        // 100% transparent and kernel click-through via `idle_hit_region_phys()`.
        let h = dock_window_height_log(settings);
        (max_mon_w_log.ceil().max(360.0), h)
    }

    /// Synchronizes running Windows apps while preserving STABLE icon slot order and respecting
    /// custom drag-reordered positions (`settings.dock_pinned_order`) & hidden items!
    pub fn sync_running_apps(&mut self, running: &[RunningAppInfo], settings: &UserSettings) {
        let mut prev_state: HashMap<String, (f32, f32, f32, f32, f32, f32)> =
            HashMap::with_capacity(self.items.len());
        let prev_items_snapshot: Vec<(usize, DockItem, f32)> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let sc = self.scales.get(i).copied().unwrap_or(0.0);
                let bt = self.bounce_timers.get(i).copied().unwrap_or(0.0);
                let bd = self.bounce_durations.get(i).copied().unwrap_or(0.56);
                let pd = self.press_depths.get(i).copied().unwrap_or(0.0);
                let vx = self.visual_offset_x.get(i).copied().unwrap_or(0.0);
                let pr = self.presence.get(i).copied().unwrap_or(1.0);
                prev_state.insert(it.stable_id(), (sc, bt, bd, pd, vx, pr));
                (i, it.clone(), pr)
            })
            .collect();

        let mut pinned_group: Vec<DockItem> = Vec::with_capacity(self.pinned_templates.len() + 1);

        if settings.show_dock_spotlight {
            pinned_group.push(DockItem {
                label: "Spotlight".to_owned(),
                kind: DockItemKind::Spotlight,
                running_hwnd: None,
                is_focused: false,
                icon_key: None,
                glyph_kind: 1,
                is_separator_before: false,
            });
        }

        let mut matched_running = vec![false; running.len()];

        for (label, launch_path) in &self.pinned_templates {
            let lbl_l = label.to_ascii_lowercase();
            let path_l = launch_path.to_ascii_lowercase();
            if settings
                .hidden_pinned_apps
                .iter()
                .any(|h| h == &lbl_l || h == &path_l)
            {
                continue;
            }
            let mut found_hwnd = None;
            let mut found_focused = false;
            for (ri, r) in running.iter().enumerate() {
                if !matched_running[ri] && pinned_matches_running(label, launch_path, r) {
                    matched_running[ri] = true;
                    found_hwnd = Some(r.hwnd);
                    found_focused = r.is_focused;
                    break;
                }
            }
            pinned_group.push(DockItem {
                label: label.clone(),
                kind: DockItemKind::PinnedApp {
                    exe_path: launch_path.clone(),
                },
                running_hwnd: found_hwnd,
                is_focused: found_focused,
                icon_key: Some(launch_path.clone()),
                glyph_kind: 3,
                is_separator_before: false,
            });
        }

        // Apply custom user drag-reorder sequence (`settings.dock_pinned_order`) stably!
        if !settings.dock_pinned_order.is_empty() {
            let order_map: HashMap<&str, usize> = settings
                .dock_pinned_order
                .iter()
                .enumerate()
                .map(|(idx, id)| (id.as_str(), idx))
                .collect();
            let mut indexed: Vec<(usize, usize, DockItem)> = pinned_group
                .into_iter()
                .enumerate()
                .map(|(orig_idx, item)| {
                    let key = item.stable_id();
                    let rank = order_map.get(key.as_str()).copied().unwrap_or(usize::MAX);
                    (rank, orig_idx, item)
                })
                .collect();
            indexed.sort_by_key(|(rank, orig_idx, _)| (*rank, *orig_idx));
            pinned_group = indexed.into_iter().map(|(_, _, it)| it).collect();
        }

        let mut next: Vec<DockItem> =
            Vec::with_capacity(pinned_group.len() + running.len() + 2);
        next.extend(pinned_group);

        // Collect unmatched running apps and preserve their existing slot order (never shuffle on focus!)
        let mut live_unpinned: HashMap<String, &RunningAppInfo> = HashMap::new();
        for (ri, r) in running.iter().enumerate() {
            if !matched_running[ri] {
                live_unpinned.insert(r.exe_path.to_ascii_lowercase(), r);
            }
        }
        self.running_order.retain(|k| live_unpinned.contains_key(k));
        for (ri, r) in running.iter().enumerate() {
            if !matched_running[ri] {
                let k = r.exe_path.to_ascii_lowercase();
                if !self.running_order.contains(&k) {
                    self.running_order.push(k);
                }
            }
        }

        let mut added_sep = false;
        for key in &self.running_order {
            if next.len() >= 20 {
                break;
            }
            if let Some(r) = live_unpinned.get(key) {
                next.push(DockItem {
                    label: r.app_name.clone(),
                    kind: DockItemKind::RunningApp {
                        exe_path: r.exe_path.clone(),
                        hwnd: r.hwnd,
                    },
                    running_hwnd: Some(r.hwnd),
                    is_focused: r.is_focused,
                    icon_key: Some(r.icon_key.clone()),
                    glyph_kind: 3,
                    is_separator_before: !added_sep && !next.is_empty(),
                });
                added_sep = true;
            }
        }

        if settings.show_dock_settings {
            let (sw_hwnd, sw_focused) = match self.settings_running {
                Some((h, f)) => (Some(h), f),
                None => (None, false),
            };
            next.push(DockItem {
                label: "Zly Settings".to_owned(),
                kind: DockItemKind::Settings,
                running_hwnd: sw_hwnd,
                is_focused: sw_focused,
                icon_key: None,
                glyph_kind: 11,
                is_separator_before: !next.is_empty(),
            });
        } else if let Some((sw_hwnd, sw_focused)) = self.settings_running {
            // Z2: When Settings is open as a normal app window, show it cleanly in the Dock
            // (with running dot + smooth D1 enter/exit!) so users can bring it back from behind Chrome!
            next.push(DockItem {
                label: "Zly Settings".to_owned(),
                kind: DockItemKind::Settings,
                running_hwnd: Some(sw_hwnd),
                is_focused: sw_focused,
                icon_key: None,
                glyph_kind: 11,
                is_separator_before: !added_sep && !next.is_empty(),
            });
        }

        let live_ids: std::collections::HashSet<String> =
            next.iter().map(|it| it.stable_id()).collect();

        let mut new_scales = Vec::with_capacity(next.len() + 2);
        let mut new_bounces = Vec::with_capacity(next.len() + 2);
        let mut new_durs = Vec::with_capacity(next.len() + 2);
        let mut new_press = Vec::with_capacity(next.len() + 2);
        let mut new_offsets = Vec::with_capacity(next.len() + 2);
        let mut new_presence = Vec::with_capacity(next.len() + 2);
        let mut new_exiting = Vec::with_capacity(next.len() + 2);
        for it in &next {
            let id = it.stable_id();
            if let Some(&(sc, bt, bd, pd, vx, pr)) = prev_state.get(&id) {
                new_scales.push(sc);
                new_bounces.push(bt);
                new_durs.push(bd);
                new_press.push(pd);
                new_offsets.push(vx);
                new_presence.push(pr.max(0.02));
                new_exiting.push(false);
            } else {
                // Brand-new item after initial render glides in smoothly (`0.02 -> 1.0`)!
                let init_pr = if self.has_rendered_once { 0.02 } else { 1.0 };
                new_scales.push(0.0);
                new_bounces.push(0.0);
                new_durs.push(0.56);
                new_press.push(0.0);
                new_offsets.push(0.0);
                new_presence.push(init_pr);
                new_exiting.push(false);
            }
        }

        // D1 Smooth Exit: retain removed items briefly as non-interactive exiting ghosts (`presence -> 0.0`)
        // so the Dock capsule & neighboring icons contract smoothly without a sudden 1-frame jump!
        if self.has_rendered_once && self.dragging_idx.is_none() {
            for (old_idx, mut old_item, old_pr) in prev_items_snapshot {
                let id = old_item.stable_id();
                if !live_ids.contains(&id) && old_pr > 0.02 {
                    old_item.running_hwnd = None;
                    old_item.is_focused = false;
                    // Avoid duplicate separator if another RunningApp already holds one
                    if matches!(old_item.kind, DockItemKind::RunningApp { .. })
                        && next.iter().any(|it| {
                            matches!(it.kind, DockItemKind::RunningApp { .. }) && it.is_separator_before
                        })
                    {
                        old_item.is_separator_before = false;
                    }
                    let ins = old_idx.min(next.len());
                    next.insert(ins, old_item);
                    new_scales.insert(ins, 0.0);
                    new_bounces.insert(ins, 0.0);
                    new_durs.insert(ins, 0.56);
                    new_press.insert(ins, 0.0);
                    new_offsets.insert(ins, 0.0);
                    new_presence.insert(ins, old_pr);
                    new_exiting.insert(ins, true);
                }
            }
        }

        self.scales = new_scales;
        self.bounce_timers = new_bounces;
        self.bounce_durations = new_durs;
        self.press_depths = new_press;
        self.visual_offset_x = new_offsets;
        self.presence = new_presence;
        self.exiting = new_exiting;
        self.press_pops.resize(next.len(), 0.0);
        if self.pressed_idx.is_some_and(|idx| idx >= next.len()) {
            self.pressed_idx = None;
        }
        if self.dragging_idx.is_some_and(|idx| idx >= next.len()) {
            self.dragging_idx = None;
        }
        self.items = next;
    }

    /// Advances smooth raised-cosine macOS magnification, tactile press squish, launch bounce,
    /// AND bidirectional D1 enter/exit slot presence animations.
    /// Crisp 144Hz exponential smoothing (`k = 28` / `48`) for instant zero-lag Apple feel!
    pub fn tick_animation(&mut self, dt: f32, settings: &UserSettings) -> bool {
        if self.scales.len() != self.items.len() {
            self.scales.resize(self.items.len(), 0.0);
            self.bounce_timers.resize(self.items.len(), 0.0);
            self.bounce_durations.resize(self.items.len(), 0.56);
            self.press_depths.resize(self.items.len(), 0.0);
            self.press_pops.resize(self.items.len(), 0.0);
            self.visual_offset_x.resize(self.items.len(), 0.0);
            self.presence.resize(self.items.len(), 1.0);
            self.exiting.resize(self.items.len(), false);
        }
        if self.visual_offset_x.len() != self.items.len() {
            self.visual_offset_x.resize(self.items.len(), 0.0);
        }
        if self.presence.len() != self.items.len() {
            self.presence.resize(self.items.len(), 1.0);
        }
        if self.exiting.len() != self.items.len() {
            self.exiting.resize(self.items.len(), false);
        }
        let count = self.items.len();
        if count == 0 {
            return false;
        }

        let dt = dt.clamp(0.0005, 0.05);
        let smooth_alpha = 1.0 - (-28.0 * dt).exp();
        let cursor_alpha = 1.0 - (-48.0 * dt).exp();
        let press_alpha = 1.0 - (-45.0 * dt).exp();
        let slide_alpha = 1.0 - (-24.0 * dt).exp();
        let enter_alpha = 1.0 - (-18.0 * dt).exp();
        let exit_alpha = 1.0 - (-22.0 * dt).exp();
        // 1A: Asymmetric Adaptive Harmony — smooth fade-in (~200ms), snappy animated fade-out (~150ms)!
        let target_hmix = if settings.dock_app_harmony && self.app_harmony_active {
            1.0
        } else {
            0.0
        };
        let harmony_k = if target_hmix < self.app_harmony_mix {
            30.0
        } else {
            14.0
        };
        let harmony_alpha = 1.0 - (-harmony_k * dt).exp();

        let mut harmony_animating = false;
        if (self.app_harmony_mix - target_hmix).abs() > 0.008 {
            self.app_harmony_mix += (target_hmix - self.app_harmony_mix) * harmony_alpha;
            harmony_animating = true;
        } else {
            self.app_harmony_mix = target_hmix;
        }
        // Only chase live app RGB while harmony is active; lock RGB during fade-out so the strip
        // cleanly dissolves without muddy wallpaper color shifting or extra trailing frames.
        if target_hmix > 0.5 {
            for ch in 0..3 {
                let tgt = self.app_harmony_target_rgb[ch] as f32;
                if (self.app_harmony_rgb[ch] - tgt).abs() > 0.35 {
                    self.app_harmony_rgb[ch] += (tgt - self.app_harmony_rgb[ch]) * harmony_alpha;
                    harmony_animating = true;
                } else {
                    self.app_harmony_rgb[ch] = tgt;
                }
            }
            for (cur, &(_, tgt_rgb)) in self
                .app_harmony_segments
                .iter_mut()
                .zip(self.app_harmony_target_segments.iter())
            {
                for ch in 0..3 {
                    let tgt = tgt_rgb[ch] as f32;
                    if (cur.1[ch] - tgt).abs() > 0.35 {
                        cur.1[ch] += (tgt - cur.1[ch]) * harmony_alpha;
                        harmony_animating = true;
                    } else {
                        cur.1[ch] = tgt;
                    }
                }
            }
        }

        let preview_active = if self.preview_timer > 0.0 {
            self.preview_timer = (self.preview_timer - dt).max(0.0);
            true
        } else {
            false
        };

        if self.hovered {
            if !self.was_hovered {
                self.smooth_cursor_x = self.cursor_log[0];
            } else {
                self.smooth_cursor_x += (self.cursor_log[0] - self.smooth_cursor_x) * cursor_alpha;
            }
        } else if preview_active {
            self.smooth_cursor_x = self.width_log * 0.5;
        }
        self.was_hovered = self.hovered;

        let base = (settings.dock_icon_size as f32).clamp(28.0, 64.0);
        let icon_gap = dock_icon_spacing_log(settings);
        let max_boost = dock_max_boost(settings);
        let pill_h = (settings.dock_capsule_height as f32).clamp(42.0, 84.0);
        let bottom_margin = dock_bottom_margin_log(settings);
        let pill_y = self.height_log - pill_h - bottom_margin;
        let sep_count = self.items.iter().filter(|i| i.is_separator_before).count();
        let rest_total_w =
            count as f32 * (base + icon_gap) - icon_gap + sep_count as f32 * 18.0;
        let start_x = (self.width_log - rest_total_w) * 0.5;

        // Pause hover magnification wave during drag-to-reorder so slots stay uniform and slide smoothly!
        let is_dragging = self.dragging_idx.is_some();
        let mag_active = !is_dragging
            && (self.hovered || preview_active)
            && settings.dock_mag_enabled
            && settings.dock_magnification > 0
            && (preview_active
                || (self.cursor_log[1] >= (pill_y - max_boost - settings.dock_mag_lift as f32 - 12.0).max(0.0)
                    && self.cursor_log[1] <= self.height_log));

        // Customizable raised-cosine wave spread: 10% (focused 1.35x) -> 100% (wide 3.1x macOS wave)
        let spread_norm = (settings.dock_mag_spread as f32 / 100.0).clamp(0.10, 1.0);
        let radius = base * (1.15 + spread_norm * 1.95);
        let mut x = start_x;
        let mut animating = preview_active || harmony_animating || is_dragging;

        for i in 0..count {
            let is_ex = self.exiting.get(i).copied().unwrap_or(false);
            let pr = self.presence.get(i).copied().unwrap_or(1.0);
            if is_ex {
                let next_pr = pr * (1.0 - exit_alpha);
                self.presence[i] = next_pr;
                animating = true;
            } else if (1.0 - pr).abs() > 0.004 {
                self.presence[i] = pr + (1.0 - pr) * enter_alpha;
                animating = true;
            } else if i < self.presence.len() {
                self.presence[i] = 1.0;
            }

            if self.items[i].is_separator_before {
                x += 18.0 * self.presence[i];
            }
            let cx = x + base * 0.5 * self.presence[i];
            let target = if mag_active && !is_ex {
                let dist = (self.smooth_cursor_x - cx).abs();
                if dist < radius {
                    let norm = dist / radius;
                    let w = 0.5 * (1.0 + (std::f32::consts::PI * norm).cos());
                    w.powf(1.18)
                } else {
                    0.0
                }
            } else {
                0.0
            };

            let cur = self.scales[i];
            let next = cur + (target - cur) * smooth_alpha;
            if (next - target).abs() > 0.0012 {
                self.scales[i] = next;
                animating = true;
            } else {
                self.scales[i] = target;
            }

            if self.bounce_timers[i] > 0.0 {
                self.bounce_timers[i] = (self.bounce_timers[i] - dt).max(0.0);
                animating = true;
            }
            if i < self.press_depths.len() {
                let target_pd = if self.pressed_idx == Some(i) { 1.0 } else { 0.0 };
                let cur_pd = self.press_depths[i];
                if (cur_pd - target_pd).abs() > 0.005 {
                    self.press_depths[i] = cur_pd + (target_pd - cur_pd) * press_alpha;
                    animating = true;
                } else {
                    self.press_depths[i] = target_pd;
                }
            }
            if i < self.press_pops.len() && self.press_pops[i] > 0.0 {
                self.press_pops[i] = (self.press_pops[i] - dt * 7.5).max(0.0);
                animating = true;
            }
            if i < self.visual_offset_x.len() {
                let vx = self.visual_offset_x[i];
                if vx.abs() > 0.12 {
                    self.visual_offset_x[i] = vx * (1.0 - slide_alpha);
                    animating = true;
                } else {
                    self.visual_offset_x[i] = 0.0;
                }
            }
            x += (base + icon_gap) * self.presence[i];
        }

        // Prune fully collapsed exiting ghosts in reverse order so indices stay consistent!
        let mut pruned_any = false;
        for i in (0..self.items.len()).rev() {
            if self.exiting.get(i).copied().unwrap_or(false)
                && self.presence.get(i).copied().unwrap_or(0.0) <= 0.015
            {
                let had_sep = self.items[i].is_separator_before;
                self.items.remove(i);
                if i < self.scales.len() {
                    self.scales.remove(i);
                }
                if i < self.bounce_timers.len() {
                    self.bounce_timers.remove(i);
                }
                if i < self.bounce_durations.len() {
                    self.bounce_durations.remove(i);
                }
                if i < self.press_depths.len() {
                    self.press_depths.remove(i);
                }
                if i < self.press_pops.len() {
                    self.press_pops.remove(i);
                }
                if i < self.visual_offset_x.len() {
                    self.visual_offset_x.remove(i);
                }
                if i < self.presence.len() {
                    self.presence.remove(i);
                }
                if i < self.exiting.len() {
                    self.exiting.remove(i);
                }
                if had_sep && i < self.items.len() && matches!(self.items[i].kind, DockItemKind::RunningApp { .. }) {
                    self.items[i].is_separator_before = true;
                }
                pruned_any = true;
            }
        }
        if pruned_any {
            if self.pressed_idx.is_some_and(|idx| idx >= self.items.len()) {
                self.pressed_idx = None;
            }
            if self.dragging_idx.is_some_and(|idx| idx >= self.items.len()) {
                self.dragging_idx = None;
            }
            animating = true;
        }

        animating
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<usize> {
        self.hit_rects
            .iter()
            .find(|r| r.contains(lx, ly))
            .map(|r| r.item_idx)
    }

    pub fn icon_center_x(&self, idx: usize) -> f32 {
        self.hit_rects
            .iter()
            .find(|r| r.item_idx == idx)
            .map(|r| r.x + r.w * 0.5)
            .unwrap_or(self.width_log * 0.5)
    }

    pub fn build_scene(
        &mut self,
        renderer: &GlassRenderer,
        icon_loader: &mut AsyncIconLoader,
        scale: f32,
        settings: &UserSettings,
        win_rect_norm: [f32; 4],
        dcomp_active: bool,
        time_sec: f32,
        scene: &mut UiScene,
    ) {
        scene.quads.clear();
        scene.icon_sprites.clear();
        scene.preview_sprite = None;
        scene.texts.clear();
        scene.caret = None;
        self.hit_rects.clear();

        let s = scale;
        let dock_mix = settings.dock_glass_mix();
        // SINGLE unified Theme Palette across the entire OS shell!
        let pal = settings.palette();

        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.cursor_px = [self.cursor_log[0] * s, self.cursor_log[1] * s];
        scene.win_anim = [1.0, 1.0, 0.0, 0.0];
        scene.win_rect_norm = win_rect_norm;
        scene.rim_optics = settings.dock_rim_optics();
        scene.glass_mode = if dock_mix > 0.005 { 1 } else { 0 };
        scene.glass_mix = dock_mix;
        scene.clear_color = if dcomp_active {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.0056, 0.0056, 0.0070, 1.0]
        };

        // In offscreen visual audit mode (`!dcomp_active`), draw the real wallpaper backdrop
        // behind our transparent 3D glass capsule so the audit PNG shows real glass optics!
        if !dcomp_active {
            scene.quads.push(UiQuad::backdrop_preview(
                self.width_log * s,
                self.height_log * s,
            ));
        }

        self.has_rendered_once = true;
        if self.items.is_empty() {
            return;
        }
        if self.scales.len() != self.items.len() {
            self.scales.resize(self.items.len(), 0.0);
            self.bounce_timers.resize(self.items.len(), 0.0);
        }
        if self.presence.len() != self.items.len() {
            self.presence.resize(self.items.len(), 1.0);
        }
        if self.exiting.len() != self.items.len() {
            self.exiting.resize(self.items.len(), false);
        }

        let base = (settings.dock_icon_size as f32).clamp(28.0, 64.0);
        let icon_gap = dock_icon_spacing_log(settings);
        let mag_factor = (settings.dock_magnification as f32 / 100.0).clamp(0.0, 1.0);
        let max_boost = dock_max_boost(settings);
        let pill_h = (settings.dock_capsule_height as f32).clamp(42.0, 84.0);
        let bottom_margin = dock_bottom_margin_log(settings);
        let pill_y = self.height_log - pill_h - bottom_margin;

        let ease_presence = |idx: usize| -> f32 {
            let p = self.presence.get(idx).copied().unwrap_or(1.0).clamp(0.0, 1.0);
            1.0 - (1.0 - p).powi(3)
        };

        let mut total_icons_w = 0.0f32;
        for (i, item) in self.items.iter().enumerate() {
            let pe = ease_presence(i);
            if item.is_separator_before {
                total_icons_w += 18.0 * pe;
            }
            let sz = (base + max_boost * self.scales[i]) * pe;
            total_icons_w += sz;
            if i + 1 < self.items.len() {
                total_icons_w += icon_gap * pe;
            }
        }
        let (pill_x, pill_w) = match settings.dock_style {
            DockStyle::FullWidthFlat => (0.0, self.width_log),
            DockStyle::FullWidthGlass => {
                // Full-Width Liquid Glass Retina: exact same curved 3D glass refraction stretched
                // edge-to-edge across the entire monitor width!
                let side_inset = 3.0f32;
                (side_inset, (self.width_log - side_inset * 2.0).max(220.0))
            }
            DockStyle::FloatingPill => {
                let pill_pad_x = (pill_h * 0.24).clamp(12.0, 24.0);
                let max_pill_w = (self.width_log - 12.0).max(220.0);
                let pw = (total_icons_w + pill_pad_x * 2.0).min(max_pill_w);
                ((self.width_log - pw) * 0.5, pw)
            }
        };
        self.pill_rect_log = [pill_x, pill_y, pill_w, pill_h];

        // Compute Adaptive App Harmony color blend when active (matches Antigravity / Obsidian / Chrome!)
        let hmix = if settings.dock_app_harmony {
            self.app_harmony_mix.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let blend_ch = |base: u8, app: f32, t: f32| -> u8 {
            ((base as f32) * (1.0 - t) + app * t).round().clamp(0.0, 255.0) as u8
        };
        let dock_rgb = [
            blend_ch(pal.surface[0], self.app_harmony_rgb[0], hmix * 0.92),
            blend_ch(pal.surface[1], self.app_harmony_rgb[1], hmix * 0.92),
            blend_ch(pal.surface[2], self.app_harmony_rgb[2], hmix * 0.92),
        ];

        // 0. Adaptive App Harmony Backing Strip (Option 1):
        //    Whenever a bottom work-area strip is reserved (`FullWidth*` or `reserve_dock_work_area`),
        //    seamlessly paint the entire reserved bottom strip at EVERY `dock_bottom_gap` (0..=40px)
        //    so bright desktop wallpaper NEVER leaks beneath maximized apps!
        //    When `FloatingPill` has `reserve_dock_work_area = false`, maximized apps fill all the
        //    way to `mon_h` (0px bottom gap) and the pill floats cleanly above the app with zero strip!
        let has_reserved_strip =
            settings.dock_style.is_full_width() || settings.reserve_dock_work_area;
        let harmony_opacity = (settings.dock_harmony_opacity as f32 / 100.0).clamp(0.0, 1.0);
        if hmix > 0.01 && has_reserved_strip && harmony_opacity > 0.005 {
            let shelf_y = (pill_y - 2.0).max(0.0);
            let shelf_h = (self.height_log - shelf_y).max(pill_h + 2.0);
            let use_split_segments = self.app_harmony_segments.len() >= 2;
            if use_split_segments {
                for &(span, seg_f) in &self.app_harmony_segments {
                    let seg_rgb = [
                        blend_ch(pal.surface[0], seg_f[0], hmix * 0.92),
                        blend_ch(pal.surface[1], seg_f[1], hmix * 0.92),
                        blend_ch(pal.surface[2], seg_f[2], hmix * 0.92),
                    ];
                    let sx = (span[0] * self.width_log).floor();
                    let sx1 = (span[1] * self.width_log).ceil();
                    let sw = (sx1 - sx).max(1.0);
                    if settings.dock_harmony_blur && harmony_opacity < 0.995 {
                        scene.quads.push(UiQuad::frosted_harmony_shelf(
                            sx * s,
                            shelf_y * s,
                            sw * s,
                            shelf_h * s,
                            srgb_rgba(seg_rgb[0], seg_rgb[1], seg_rgb[2], hmix),
                            harmony_opacity,
                        ));
                    } else {
                        let shelf_alpha = harmony_opacity * hmix;
                        scene.quads.push(UiQuad::squircle(
                            sx * s,
                            shelf_y * s,
                            sw * s,
                            shelf_h * s,
                            0.0,
                            srgb_rgba(seg_rgb[0], seg_rgb[1], seg_rgb[2], shelf_alpha),
                            [0.0; 4],
                            0.0,
                            0.0,
                        ));
                    }
                }
            } else if settings.dock_harmony_blur && harmony_opacity < 0.995 {
                // H2 Customizable Live-Blur Mode: smooth Dual-Kawase frosted glass shelf!
                scene.quads.push(UiQuad::frosted_harmony_shelf(
                    0.0,
                    shelf_y * s,
                    self.width_log * s,
                    shelf_h * s,
                    srgb_rgba(dock_rgb[0], dock_rgb[1], dock_rgb[2], hmix),
                    harmony_opacity,
                ));
            } else {
                // H1 Default Clean Opacity Mode: exact user-controlled opacity (`100%` = pure solid matte)
                let shelf_alpha = harmony_opacity * hmix;
                scene.quads.push(UiQuad::squircle(
                    0.0,
                    shelf_y * s,
                    self.width_log * s,
                    shelf_h * s,
                    0.0,
                    srgb_rgba(dock_rgb[0], dock_rgb[1], dock_rgb[2], shelf_alpha),
                    [0.0; 4],
                    0.0,
                    0.0,
                ));
            }
            scene.quads.push(UiQuad::squircle(
                0.0,
                shelf_y * s,
                self.width_log * s,
                1.0 * s,
                0.0,
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.09 * hmix * harmony_opacity.max(0.25)),
                [0.0; 4],
                0.0,
                0.0,
            ));
        }

        // 1. Render Dock surface according to 3-mode DockStyle
        match settings.dock_style {
            DockStyle::FullWidthFlat => {
                self.pill_radius_log = 0.0;
                if hmix > 0.01 && self.app_harmony_segments.len() >= 2 {
                    for &(span, seg_f) in &self.app_harmony_segments {
                        let seg_rgb = [
                            blend_ch(pal.surface[0], seg_f[0], hmix * 0.92),
                            blend_ch(pal.surface[1], seg_f[1], hmix * 0.92),
                            blend_ch(pal.surface[2], seg_f[2], hmix * 0.92),
                        ];
                        let sx = (span[0] * self.width_log).floor();
                        let sw = ((span[1] * self.width_log).ceil() - sx).max(1.0);
                        scene.quads.push(UiQuad::squircle(
                            sx * s,
                            pill_y * s,
                            sw * s,
                            pill_h * s,
                            0.0,
                            srgb_rgba(seg_rgb[0], seg_rgb[1], seg_rgb[2], 1.0),
                            [0.0; 4],
                            0.0,
                            if dock_mix > 0.005 { 1.0 } else { 0.0 },
                        ));
                    }
                } else {
                    scene.quads.push(UiQuad::squircle(
                        0.0,
                        pill_y * s,
                        self.width_log * s,
                        pill_h * s,
                        0.0,
                        srgb_rgba(dock_rgb[0], dock_rgb[1], dock_rgb[2], 1.0),
                        [0.0; 4],
                        0.0,
                        if dock_mix > 0.005 { 1.0 } else { 0.0 },
                    ));
                }
                scene.quads.push(UiQuad::squircle(
                    0.0,
                    pill_y * s,
                    self.width_log * s,
                    1.0 * s,
                    0.0,
                    if dock_mix > 0.12 {
                        srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 0.55)
                    } else {
                        srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
                    },
                    [0.0; 4],
                    0.0,
                    0.0,
                ));
            }
            DockStyle::FullWidthGlass => {
                let pill_radius = (pill_h * 0.28).clamp(12.0, 20.0);
                self.pill_radius_log = pill_radius;
                scene.quads.push(UiQuad::glass_capsule(
                    pill_x * s,
                    pill_y * s,
                    pill_w * s,
                    pill_h * s,
                    pill_radius * s,
                    srgb_rgba(dock_rgb[0], dock_rgb[1], dock_rgb[2], 1.0),
                    srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
                    1.0 * s,
                    if dock_mix > 0.005 { 1.0 } else { 0.0 },
                ));
            }
            DockStyle::FloatingPill => {
                let pill_radius = (pill_h * 0.34).clamp(14.0, 28.0);
                self.pill_radius_log = pill_radius;
                scene.quads.push(UiQuad::glass_capsule(
                    pill_x * s,
                    pill_y * s,
                    pill_w * s,
                    pill_h * s,
                    pill_radius * s,
                    srgb_rgba(dock_rgb[0], dock_rgb[1], dock_rgb[2], 1.0),
                    srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
                    1.0 * s,
                    if dock_mix > 0.005 { 1.0 } else { 0.0 },
                ));
            }
        }

        // 2. Render icons, separators & macOS running dots (defer active dragged icon to draw on top!)
        let mut cur_x = pill_x + (pill_w - total_icons_w) * 0.5;
        let base_bottom_y = pill_y + pill_h - ((pill_h - base) * 0.5).max(6.0);
        let mut hovered_tip: Option<(usize, f32, f32)> = None;
        let mut deferred_drag: Option<(usize, f32, f32, f32)> = None;

        for (i, item) in self.items.iter().enumerate() {
            let pe = ease_presence(i);
            let is_exiting = self.exiting.get(i).copied().unwrap_or(false);
            if item.is_separator_before {
                let sep_x = cur_x + 5.0 * pe;
                if pe > 0.05 {
                    scene.quads.push(UiQuad::squircle(
                        sep_x * s,
                        (pill_y + 13.0) * s,
                        1.0 * s,
                        (pill_h - 26.0) * s,
                        0.5 * s,
                        srgb_rgba(0xFF, 0xFF, 0xFF, (if dock_mix > 0.25 { 0.22 } else { 0.14 }) * pe),
                        [0.0; 4],
                        0.0,
                        0.0,
                    ));
                }
                cur_x += 18.0 * pe;
            }

            let mag = self.scales[i];
            let press_mul = self.compute_press_mul(i);
            let full_slot = base + max_boost * mag;
            let sz_slot = full_slot * pe;
            let vis_scale = 0.35 + 0.65 * pe;
            let sz = full_slot * press_mul * vis_scale;
            let bounce_y = self.compute_bounce_y(i);
            let spawn_drop = (1.0 - pe) * 10.0;
            let lift = (settings.dock_mag_lift as f32) * mag * mag_factor + bounce_y - spawn_drop;
            let slide_x = self.visual_offset_x.get(i).copied().unwrap_or(0.0);
            let ix = cur_x + (sz_slot - sz) * 0.5 + slide_x;
            let iy = base_bottom_y - sz - lift;

            // Tight per-icon hit rect strictly wrapping live visible icons (never exiting ghosts!)
            if !is_exiting && pe > 0.35 {
                let hit = DockHitRect {
                    x: ix - 3.0,
                    y: iy - 2.0,
                    w: sz + 6.0,
                    h: (pill_y + pill_h - iy) + 2.0,
                    item_idx: i,
                };
                if self.hovered
                    && self.dragging_idx.is_none()
                    && hit.contains(self.cursor_log[0], self.cursor_log[1])
                {
                    hovered_tip = Some((i, ix + sz * 0.5, iy));
                }
                self.hit_rects.push(hit);
            }

            if self.dragging_idx == Some(i) {
                let drag_sz = (base * 1.08).min(base + 6.0);
                let drag_x = (self.cursor_log[0] - self.drag_grab_offset_x - drag_sz * 0.5)
                    .clamp(pill_x + 4.0, (pill_x + pill_w - drag_sz - 4.0).max(pill_x + 4.0));
                let drag_y = (base_bottom_y - drag_sz - 6.0).max(4.0);
                deferred_drag = Some((i, drag_x, drag_y, drag_sz));
                cur_x += sz_slot + icon_gap * pe;
                continue;
            }

            if pe <= 0.02 {
                cur_x += sz_slot + icon_gap * pe;
                continue;
            }

            // Subtle grounded ambient shadow under each icon on the glass tray
            let sh_w = sz * 0.72;
            let sh_x = ix + (sz - sh_w) * 0.5;
            let sh_y = pill_y + pill_h - 12.5;
            scene.quads.push(UiQuad::squircle(
                sh_x * s,
                sh_y * s,
                sh_w * s,
                4.0 * s,
                2.0 * s,
                srgb_rgba(0x00, 0x00, 0x00, (0.20 * (1.0 - mag * 0.45)).max(0.06) * pe),
                [0.0; 4],
                0.0,
                0.0,
            ));

            let tile_rad = sz * 0.23;
            if let Some(ref key) = item.icon_key {
                if let Some(slot) = renderer.get_icon(key) {
                    let uv = slot.uv_rect;
                    if settings.squircle_icons {
                        let tile_a = (if dock_mix > 0.2 { 0.62 } else { 0.94 }) * pe;
                        scene.quads.push(UiQuad::squircle(
                            ix * s,
                            iy * s,
                            sz * s,
                            sz * s,
                            tile_rad * s,
                            srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], tile_a),
                            srgb_rgba(0xFF, 0xFF, 0xFF, 0.14 * pe),
                            1.0 * s,
                            0.0,
                        ));
                        let pad = sz * 0.14;
                        scene.icon_sprites.push(UiSprite {
                            rect: [
                                (ix + pad) * s,
                                (iy + pad) * s,
                                (sz - pad * 2.0) * s,
                                (sz - pad * 2.0) * s,
                            ],
                            uv_rect: uv,
                            clip_rect: FULL_CLIP,
                            params: [tile_rad * 0.65 * s, pe, 0.0, 0.0],
                        });
                    } else {
                        // Crisp full-size Retina 256x256 icon floating directly over 3D glass
                        // (`params.x = 0.0` avoids squircle-shaving circular icons like Chrome!).
                        scene.icon_sprites.push(UiSprite {
                            rect: [ix * s, iy * s, sz * s, sz * s],
                            uv_rect: uv,
                            clip_rect: FULL_CLIP,
                            params: [0.0, pe, 0.0, 0.0],
                        });
                    }
                } else {
                    icon_loader.request_icon(key);
                    scene.quads.push(UiQuad::squircle(
                        ix * s,
                        iy * s,
                        sz * s,
                        sz * s,
                        tile_rad * s,
                        srgb_rgba(0x28, 0x28, 0x30, 0.68 * pe),
                        srgb_rgba(0xFF, 0xFF, 0xFF, 0.16 * pe),
                        1.0 * s,
                        0.0,
                    ));
                    scene.quads.push(UiQuad::glyph(
                        (ix + sz * 0.28) * s,
                        (iy + sz * 0.28) * s,
                        sz * 0.44 * s,
                        item.glyph_kind,
                        srgb_rgba(0xD4, 0xD4, 0xDC, 0.95 * pe),
                    ));
                }
            } else {
                // Sleek macOS-style brushed glass squircle icons for Spotlight & Settings
                // (clean translucent tile + subtle crisp glass rim, ZERO pillowy bevel crease!)
                let tile_alpha = (if dock_mix > 0.15 { 0.72 } else { 0.96 }) * pe;
                scene.quads.push(UiQuad::squircle(
                    ix * s,
                    iy * s,
                    sz * s,
                    sz * s,
                    tile_rad * s,
                    srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], tile_alpha),
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.34 * pe),
                    1.0 * s,
                    0.0,
                ));
                scene.quads.push(UiQuad::glyph(
                    (ix + sz * 0.24) * s,
                    (iy + sz * 0.24) * s,
                    sz * 0.52 * s,
                    item.glyph_kind,
                    srgb_rgba(0xF4, 0xF4, 0xF5, 0.98 * pe),
                ));
            }

            // Authentic macOS Running Indicator Dot right beneath open apps
            if item.running_hwnd.is_some() {
                let dot_w = if item.is_focused { 8.0 } else { 4.2 };
                let dot_x = ix + (sz - dot_w) * 0.5;
                let dot_y = pill_y + pill_h - 6.0;
                scene.quads.push(UiQuad::squircle(
                    dot_x * s,
                    dot_y * s,
                    dot_w * s,
                    3.2 * s,
                    1.6 * s,
                    if item.is_focused {
                        srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], pe)
                    } else {
                        srgb_rgba(0xC4, 0xC4, 0xCC, 0.85 * pe)
                    },
                    [0.0; 4],
                    0.0,
                    0.0,
                ));
            }

            cur_x += sz_slot + icon_gap * pe;
        }

        // 2b. Render actively dragged Dock icon ON TOP of all neighbors for clean z-order!
        if let Some((didx, ix, iy, sz)) = deferred_drag
            && let Some(item) = self.items.get(didx)
        {
            let sh_w = sz * 0.76;
            let sh_x = ix + (sz - sh_w) * 0.5;
            let sh_y = pill_y + pill_h - 11.5;
            scene.quads.push(UiQuad::squircle(
                sh_x * s,
                sh_y * s,
                sh_w * s,
                4.5 * s,
                2.2 * s,
                srgb_rgba(0x00, 0x00, 0x00, 0.28),
                [0.0; 4],
                0.0,
                0.0,
            ));
            let tile_rad = sz * 0.23;
            if let Some(ref key) = item.icon_key {
                if let Some(slot) = renderer.get_icon(key) {
                    let uv = slot.uv_rect;
                    if settings.squircle_icons {
                        let tile_a = if dock_mix > 0.2 { 0.68 } else { 0.96 };
                        scene.quads.push(UiQuad::squircle(
                            ix * s,
                            iy * s,
                            sz * s,
                            sz * s,
                            tile_rad * s,
                            srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], tile_a),
                            srgb_rgba(0xFF, 0xFF, 0xFF, 0.22),
                            1.0 * s,
                            0.0,
                        ));
                        let pad = sz * 0.14;
                        scene.icon_sprites.push(UiSprite {
                            rect: [
                                (ix + pad) * s,
                                (iy + pad) * s,
                                (sz - pad * 2.0) * s,
                                (sz - pad * 2.0) * s,
                            ],
                            uv_rect: uv,
                            clip_rect: FULL_CLIP,
                            params: [tile_rad * 0.65 * s, 1.0, 0.0, 0.0],
                        });
                    } else {
                        scene.icon_sprites.push(UiSprite {
                            rect: [ix * s, iy * s, sz * s, sz * s],
                            uv_rect: uv,
                            clip_rect: FULL_CLIP,
                            params: [0.0, 1.0, 0.0, 0.0],
                        });
                    }
                } else {
                    scene.quads.push(UiQuad::squircle(
                        ix * s,
                        iy * s,
                        sz * s,
                        sz * s,
                        tile_rad * s,
                        srgb_rgba(0x28, 0x28, 0x30, 0.78),
                        srgb_rgba(0xFF, 0xFF, 0xFF, 0.22),
                        1.0 * s,
                        0.0,
                    ));
                    scene.quads.push(UiQuad::glyph(
                        (ix + sz * 0.28) * s,
                        (iy + sz * 0.28) * s,
                        sz * 0.44 * s,
                        item.glyph_kind,
                        srgb_rgba(0xD4, 0xD4, 0xDC, 0.98),
                    ));
                }
            } else {
                let tile_alpha = if dock_mix > 0.15 { 0.78 } else { 0.98 };
                scene.quads.push(UiQuad::squircle(
                    ix * s,
                    iy * s,
                    sz * s,
                    sz * s,
                    tile_rad * s,
                    srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], tile_alpha),
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.45),
                    1.0 * s,
                    0.0,
                ));
                scene.quads.push(UiQuad::glyph(
                    (ix + sz * 0.24) * s,
                    (iy + sz * 0.24) * s,
                    sz * 0.52 * s,
                    item.glyph_kind,
                    srgb_rgba(0xF4, 0xF4, 0xF5, 1.0),
                ));
            }
        }

        // 3. Floating macOS Dock Label Pill (respects `settings.show_dock_tooltips` toggle!)
        if settings.show_dock_tooltips
            && let Some((idx, cx, icon_top_y)) = hovered_tip
        {
            let label = &self.items[idx].label;
            let tip_w = (label.len() as f32 * 7.6 + 24.0).clamp(62.0, 200.0);
            let tip_x = (cx - tip_w * 0.5).clamp(8.0, self.width_log - tip_w - 8.0);
            let tip_y = (icon_top_y - TOOLTIP_H - TOOLTIP_GAP).max(2.0);

            scene.quads.push(UiQuad::squircle(
                tip_x * s,
                tip_y * s,
                tip_w * s,
                TOOLTIP_H * s,
                8.0 * s,
                srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], if dock_mix > 0.15 { 0.74 } else { 0.95 }),
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.18),
                1.0 * s,
                0.0,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    label.clone(),
                    tip_x * s,
                    (tip_y + 4.0) * s,
                    tip_w * s,
                    12.5 * s,
                    16.0 * s,
                    TEXT_PRIMARY,
                )
                .centered(),
            );
        }
    }
}

fn pinned_matches_running(pin_label: &str, pin_path: &str, run: &RunningAppInfo) -> bool {
    let p_path = pin_path.to_ascii_lowercase();
    let r_exe = run.exe_path.to_ascii_lowercase();
    let r_icon = run.icon_key.to_ascii_lowercase();
    if p_path == r_exe || p_path == r_icon {
        return true;
    }
    let p_lbl = pin_label.to_ascii_lowercase();
    let r_name = run.app_name.to_ascii_lowercase();
    let r_stem = Path::new(&r_exe)
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    if p_lbl == r_name || p_lbl == r_stem {
        return true;
    }
    if p_lbl.contains("file explorer") && r_stem == "explorer" {
        return true;
    }
    if p_lbl.contains("chrome") && r_stem == "chrome" {
        return true;
    }
    if p_lbl.contains("edge") && r_stem == "msedge" {
        return true;
    }
    if p_lbl.contains("antigravity") && r_stem.contains("antigravity") {
        return true;
    }
    if p_lbl.contains("league") && r_stem.contains("league") {
        return true;
    }
    if p_lbl.contains("epic") && r_stem.contains("epic") {
        return true;
    }
    if p_lbl.contains("youtube") {
        return false;
    }
    r_name.len() >= 4 && (p_lbl.contains(&r_name) || r_name.contains(&p_lbl))
}

fn discover_default_pinned_apps() -> Vec<(String, String)> {
    let mut out = Vec::new();

    if let Ok(appdata) = std::env::var("APPDATA") {
        let pin_dir = Path::new(&appdata)
            .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
        if let Ok(rd) = std::fs::read_dir(&pin_dir) {
            let mut entries: Vec<(String, String)> = Vec::new();
            for entry in rd.flatten() {
                let path = entry.path();
                let is_lnk = path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
                if !is_lnk {
                    continue;
                }
                let raw_name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if raw_name.is_empty() {
                    continue;
                }
                let label = match raw_name.as_str() {
                    "Google Chrome" => "Chrome".to_owned(),
                    "Microsoft Edge" => "Edge".to_owned(),
                    other => other.to_owned(),
                };
                entries.push((label, path.to_string_lossy().into_owned()));
            }
            entries.sort_by(|a, b| {
                let rank = |s: &str| match s {
                    "File Explorer" => 0u8,
                    "Chrome" | "Edge" | "Brave" | "Firefox" => 1u8,
                    _ => 2u8,
                };
                rank(&a.0)
                    .cmp(&rank(&b.0))
                    .then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()))
            });
            // Automatically import EVERY pinned item from Windows 11 Taskbar directly:
            // 1. All pinned `.lnk` shortcuts (`User Pinned\TaskBar`)
            // 2. All pinned Microsoft Store / UWP apps (`Taskband\Favorites` -> WhatsApp, Minecraft, etc.)
            // 3. File Explorer if pinned / present
            for (uwp_label, uwp_uri) in zly_win32::Win32Shell::discover_pinned_taskband_uwp_apps() {
                if !entries
                    .iter()
                    .any(|(l, _)| l.eq_ignore_ascii_case(&uwp_label))
                {
                    entries.push((uwp_label, uwp_uri));
                }
            }
            let explorer = r"C:\Windows\explorer.exe";
            if Path::new(explorer).exists()
                && !entries
                    .iter()
                    .any(|(l, _)| l.to_ascii_lowercase().contains("explorer"))
            {
                entries.insert(0, ("File Explorer".to_owned(), explorer.to_owned()));
            }
            if !entries.is_empty() {
                return entries;
            }
        }
    }

    let explorer = r"C:\Windows\explorer.exe";
    if Path::new(explorer).exists() {
        out.push(("File Explorer".to_owned(), explorer.to_owned()));
    }
    let browsers = [
        ("Chrome", r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        ("Chrome", r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe"),
        ("Brave", r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe"),
        ("Firefox", r"C:\Program Files\Mozilla Firefox\firefox.exe"),
        ("Edge", r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
    ];
    for (name, path) in browsers {
        if Path::new(path).exists() {
            out.push((name.to_owned(), path.to_owned()));
            break;
        }
    }
    let ps = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
    if Path::new(ps).exists() {
        out.push(("Terminal".to_owned(), ps.to_owned()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dock() -> (DockState, UserSettings) {
        let mut settings = UserSettings::default();
        settings.show_dock_spotlight = true;
        settings.show_dock_settings = false;
        let mut dk = DockState::new(1280.0, 140.0);
        dk.pinned_templates = vec![
            ("Alpha".into(), r"C:\Apps\alpha.exe".into()),
            ("Beta".into(), r"C:\Apps\beta.exe".into()),
        ];
        dk.sync_running_apps(
            &[
                RunningAppInfo {
                    hwnd: 101,
                    title: "RunOne".into(),
                    exe_path: r"C:\Run\one.exe".into(),
                    icon_key: r"C:\Run\one.exe".into(),
                    app_name: "RunOne".into(),
                    is_minimized: false,
                    is_focused: false,
                },
                RunningAppInfo {
                    hwnd: 102,
                    title: "RunTwo".into(),
                    exe_path: r"C:\Run\two.exe".into(),
                    icon_key: r"C:\Run\two.exe".into(),
                    app_name: "RunTwo".into(),
                    is_minimized: false,
                    is_focused: true,
                },
            ],
            &settings,
        );
        (dk, settings)
    }

    #[test]
    fn small_press_jitter_does_not_trigger_drag() {
        let (mut dk, mut settings) = test_dock();
        let (centers, _) = dk.rest_slot_centers_x(&settings);
        dk.begin_press(0, centers[0], 100.0);
        assert!(!dk.update_drag(centers[0] + 4.0, &settings));
        assert_eq!(dk.finish_drag(&mut settings), (false, false));
        assert_eq!(dk.items[0].label, "Spotlight");
    }

    #[test]
    fn drag_reorders_pinned_icons_persists_and_survives_sync() {
        let (mut dk, mut settings) = test_dock();
        let (centers, _) = dk.rest_slot_centers_x(&settings);
        // Drag Alpha (index 1) right past Beta (index 2)
        dk.begin_press(1, centers[1], 100.0);
        assert!(dk.update_drag(centers[2] + 10.0, &settings));
        assert_eq!(dk.items[1].label, "Beta");
        assert_eq!(dk.items[2].label, "Alpha");
        // Displaced neighbor received smooth slide compensation
        assert!(dk.visual_offset_x[1].abs() > 10.0);

        let (was_drag, changed) = dk.finish_drag(&mut settings);
        assert!(was_drag && changed);
        assert_eq!(
            settings.dock_pinned_order,
            vec![
                "__spotlight__".to_owned(),
                r"pin:c:\apps\beta.exe".to_owned(),
                r"pin:c:\apps\alpha.exe".to_owned(),
            ]
        );

        // Subsequent 450ms OS sync MUST preserve custom order!
        dk.sync_running_apps(&[], &settings);
        assert_eq!(dk.items[0].label, "Spotlight");
        assert_eq!(dk.items[1].label, "Beta");
        assert_eq!(dk.items[2].label, "Alpha");
    }

    #[test]
    fn running_apps_reorder_without_moving_separator_or_crossing_groups() {
        let (mut dk, mut settings) = test_dock();
        let (centers, _) = dk.rest_slot_centers_x(&settings);
        // Index 3 = RunOne (separator before), Index 4 = RunTwo
        assert!(dk.items[3].is_separator_before);
        assert!(!dk.items[4].is_separator_before);

        // Drag RunTwo left across RunOne AND try to drag into pinned group
        dk.begin_press(4, centers[4], 100.0);
        assert!(dk.update_drag(centers[0], &settings));
        // Must stop at index 3 (cannot cross into pinned group) and keep separator on slot 3!
        assert_eq!(dk.items[3].label, "RunTwo");
        assert_eq!(dk.items[4].label, "RunOne");
        assert!(dk.items[3].is_separator_before);
        assert!(!dk.items[4].is_separator_before);

        let (was_drag, changed) = dk.finish_drag(&mut settings);
        assert!(was_drag && changed);
    }

    #[test]
    fn dock_items_animate_smoothly_on_spawn_and_exit() {
        let (mut dk, settings) = test_dock();
        // Mark initial frame rendered so subsequent spawns/exits animate smoothly (D1)
        dk.has_rendered_once = true;
        assert!(!dk.is_presence_animating());

        // Spawn a 3rd running app -> enters at presence ~0.02 and glides smoothly to 1.0
        dk.sync_running_apps(
            &[
                RunningAppInfo {
                    hwnd: 101,
                    title: "RunOne".into(),
                    exe_path: r"C:\Run\one.exe".into(),
                    icon_key: r"C:\Run\one.exe".into(),
                    app_name: "RunOne".into(),
                    is_minimized: false,
                    is_focused: false,
                },
                RunningAppInfo {
                    hwnd: 102,
                    title: "RunTwo".into(),
                    exe_path: r"C:\Run\two.exe".into(),
                    icon_key: r"C:\Run\two.exe".into(),
                    app_name: "RunTwo".into(),
                    is_minimized: false,
                    is_focused: false,
                },
                RunningAppInfo {
                    hwnd: 103,
                    title: "RunThree".into(),
                    exe_path: r"C:\Run\three.exe".into(),
                    icon_key: r"C:\Run\three.exe".into(),
                    app_name: "RunThree".into(),
                    is_minimized: false,
                    is_focused: true,
                },
            ],
            &settings,
        );
        assert_eq!(dk.items.len(), 6);
        assert!(dk.presence[5] < 0.1);
        assert!(dk.is_presence_animating());

        // Advance ~400ms -> settles cleanly to 1.0
        for _ in 0..25 {
            dk.tick_animation(0.016, &settings);
        }
        assert!((dk.presence[5] - 1.0).abs() < 0.01);
        assert!(!dk.is_presence_animating());

        // Close RunThree -> stays as exiting ghost briefly, then prunes cleanly!
        dk.sync_running_apps(
            &[
                RunningAppInfo {
                    hwnd: 101,
                    title: "RunOne".into(),
                    exe_path: r"C:\Run\one.exe".into(),
                    icon_key: r"C:\Run\one.exe".into(),
                    app_name: "RunOne".into(),
                    is_minimized: false,
                    is_focused: false,
                },
                RunningAppInfo {
                    hwnd: 102,
                    title: "RunTwo".into(),
                    exe_path: r"C:\Run\two.exe".into(),
                    icon_key: r"C:\Run\two.exe".into(),
                    app_name: "RunTwo".into(),
                    is_minimized: false,
                    is_focused: true,
                },
            ],
            &settings,
        );
        assert_eq!(dk.items.len(), 6);
        assert!(dk.exiting[5]);
        assert!(dk.is_presence_animating());

        for _ in 0..30 {
            dk.tick_animation(0.016, &settings);
        }
        assert_eq!(dk.items.len(), 5);
        assert!(!dk.is_presence_animating());
    }
}
