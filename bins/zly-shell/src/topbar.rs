//! Authentic Retina macOS-inspired Modular Liquid Glass Top Menu Bar (`32px` height, full monitor width).
//!
//! ZERO DUPLICATION & FULL MODULARITY:
//! - Steady fixed-width active app title slot with smooth crossfade/glide transitions & hover marquee
//!   so `Settings`, `Windows`, `Dock`, and `Spotlight` never jump when switching apps.
//! - User-customizable overflow handling (`Tray Grid` | `List Menu` | `Inline Pager` with smooth
//!   horizontal slide animation) + global & per-shortcut Icon-Only mode.
//! - 100% Unified Global Theme Color (`pal.surface` + `pal.border` + `pal.accent`).

use zly_gpu::{FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};
use zly_win32::{FpsTelemetry, GpuTelemetry, PingTelemetry, SystemHealthMetrics, SystemStatus};

use crate::icons::AsyncIconLoader;
use crate::storage::{CustomAppSlot, ThemePalette, TopBarOverflowStyle, UserSettings};
use crate::ui_kit::HitBox;

pub const TOPBAR_H_LOGICAL: f32 = 32.0;
const APP_TITLE_SLOT_W: f32 = 136.0;
const APP_TITLE_ANIM_SECS: f32 = 0.22;
const PAGER_ANIM_SECS: f32 = 0.24;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0xA1, 0xA1, 0xAA, 0xFF];

pub type TopBarHitRect = HitBox<TopBarAction>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TopBarAction {
    TogglePowerMenu(f32),
    OpenSettings,
    ToggleSpotlight,
    ToggleControlCenter,
    ToggleNotificationCenter,
    ToggleNetworkPopover,
    ToggleAudioPopover,
    ToggleHealthPopover,
    ToggleFpsPopover,
    ToggleClipboardPopover,
    PickScreenColor,
    ToggleFocusTimer,
    ToggleSwitcher,
    TakeScreenshot,
    ToggleScreenRecord,
    ToggleKeepAwake,
    OpenTerminal,
    MediaPrev,
    MediaSeekBack,
    MediaPlayPause,
    MediaSeekForward,
    MediaNext,
    LaunchAppSlot(usize),
    ToggleDock,
    ToggleOverflow(f32),
    CycleOverflowPage,
    QuitShell,
}

/// Shared overflow descriptor passed to `TopBarOverflowState` (`O1` List Menu & `O2` Tray Grid).
#[derive(Debug, Clone)]
pub struct TopBarOverflowItem {
    pub label: String,
    pub value_hint: String,
    pub glyph: u32,
    pub icon_key: Option<String>,
    pub active: bool,
    pub action: TopBarAction,
}

#[derive(Debug, Clone)]
enum ModularKind {
    Recorder,
    Screenshot,
    Clipboard,
    ColorPicker,
    FocusTimer,
    KeepAwake,
    Terminal,
    AppSlot {
        idx: usize,
        icon_only: bool,
    },
    Media,
    Fps {
        text: Option<String>,
    },
    Health {
        text: Option<String>,
    },
    Search,
}

#[derive(Debug, Clone)]
struct ModularEntry {
    kind: ModularKind,
    width: f32,
    gap: f32,
    overflow: TopBarOverflowItem,
}

pub struct TopBarState {
    pub width_log: f32,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub active_app: String,
    prev_active_app: String,
    app_title_change_t: f32,
    app_title_hover_since: Option<f32>,
    app_title_was_hovered: bool,
    pub status: SystemStatus,
    pub health: SystemHealthMetrics,
    pub gpu: GpuTelemetry,
    pub fps: FpsTelemetry,
    pub ping: PingTelemetry,
    pub recording_active: bool,
    pub recording_secs: u64,
    pub color_picker_active: bool,
    pub live_picked_rgb: Option<[u8; 3]>,
    pub focus_running: bool,
    pub focus_remaining_secs: u64,
    pub app_slots: Vec<CustomAppSlot>,
    pub volume_pct: u8,
    pub volume_muted: bool,
    pub unread_notifs: usize,
    pub hit_rects: Vec<TopBarHitRect>,
    /// Populated on every `build_scene` when modules overflow in `TrayGrid` / `DropdownList` modes.
    pub overflow_items: Vec<TopBarOverflowItem>,
    pub overflow_open: bool,
    pub overflow_anchor_x: f32,
    /// Inline Pager (`O3`) state + smooth horizontal slide transition timer.
    pub inline_page: usize,
    prev_inline_page: usize,
    pub inline_page_count: usize,
    pager_anim_start: f32,
    pager_slide_dir: f32,
    /// Horizontal `[x0_log, x1_log]` opening where the concave Liquid Snap Droplet flows out
    /// of the Top Bar — suppresses Top Bar's bottom 1px hairline strictly across this mouth!
    pub snap_notch_cutout: Option<[f32; 2]>,
}

impl TopBarState {
    pub fn new(width_log: f32) -> Self {
        Self {
            width_log,
            cursor_log: [-100.0, -100.0],
            hovered: false,
            active_app: "Zly".to_owned(),
            prev_active_app: String::new(),
            app_title_change_t: -10.0,
            app_title_hover_since: None,
            app_title_was_hovered: false,
            status: SystemStatus {
                time_str: String::new(),
                date_str: String::new(),
                battery_percent: None,
                is_charging: false,
            },
            health: SystemHealthMetrics::default(),
            gpu: GpuTelemetry::default(),
            fps: FpsTelemetry::default(),
            ping: PingTelemetry::default(),
            recording_active: false,
            recording_secs: 0,
            color_picker_active: false,
            live_picked_rgb: None,
            focus_running: false,
            focus_remaining_secs: 25 * 60,
            app_slots: Vec::new(),
            volume_pct: 50,
            volume_muted: false,
            unread_notifs: 0,
            hit_rects: Vec::with_capacity(40),
            overflow_items: Vec::with_capacity(16),
            overflow_open: false,
            overflow_anchor_x: 0.0,
            inline_page: 0,
            prev_inline_page: 0,
            inline_page_count: 1,
            pager_anim_start: -10.0,
            pager_slide_dir: 1.0,
            snap_notch_cutout: None,
        }
    }

    /// Updates the foreground app name and triggers a smooth crossfade + glide animation.
    pub fn set_active_app(&mut self, name: String, now_sec: f32) {
        if name == self.active_app {
            return;
        }
        self.prev_active_app = std::mem::replace(&mut self.active_app, name);
        self.app_title_change_t = now_sec;
        self.app_title_hover_since = None;
    }

    /// Advances the `InlinePager` (`O3`) page with a smooth horizontal slide + crossfade transition.
    pub fn cycle_inline_page(&mut self, now_sec: f32) {
        if self.inline_page_count <= 1 {
            self.inline_page = 0;
            return;
        }
        self.prev_inline_page = self.inline_page;
        self.inline_page = (self.inline_page + 1) % self.inline_page_count;
        self.pager_slide_dir = if self.inline_page > self.prev_inline_page {
            1.0
        } else {
            -1.0
        };
        self.pager_anim_start = now_sec;
    }

    /// Returns `true` only while an app-title transition, long-title hover marquee, or inline page
    /// slide is actively running — guarantees 0% GPU redraws when idle.
    pub fn is_animating(&self, now_sec: f32) -> bool {
        let title_anim =
            !self.prev_active_app.is_empty() && (now_sec - self.app_title_change_t) < APP_TITLE_ANIM_SECS + 0.03;
        let pager_anim = (now_sec - self.pager_anim_start) < PAGER_ANIM_SECS + 0.03;
        let long_title = approx_text_w(&self.active_app, 13.2) > APP_TITLE_SLOT_W - 10.0;
        let marquee_anim = self.hovered && self.app_title_was_hovered && long_title;
        title_anim || pager_anim || marquee_anim
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<TopBarAction> {
        self.hit_rects
            .iter()
            .find(|r| r.contains(lx, ly))
            .map(|r| r.action)
    }

    #[allow(clippy::too_many_arguments)]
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
        scene.genie_sprite = None;
        scene.texts.clear();
        scene.caret = None;
        self.hit_rects.clear();
        self.overflow_items.clear();

        let s = scale;
        let w = self.width_log * s;
        let h = TOPBAR_H_LOGICAL * s;
        let glass_mix = settings.topbar_glass_mix();
        let pal = settings.palette();
        let hov_fill_a = if glass_mix > 0.15 { 0.56 } else { 1.0 };
        let hov_bdr = if glass_mix > 0.15 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.24)
        } else {
            srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
        };

        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.cursor_px = [self.cursor_log[0] * s, self.cursor_log[1] * s];
        scene.win_anim = [1.0, 1.0, 0.0, 0.0];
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

        // Pure calm flat Top Bar surface (strictly single-tone matte/smoked — zero gradients!)
        scene.quads.push(UiQuad::squircle(
            0.0,
            0.0,
            w,
            h,
            0.0,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            [0.0; 4],
            0.0,
            if glass_mix > 0.005 { 1.0 } else { 0.0 },
        ));
        let hairline_col = if glass_mix > 0.12 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.10)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.90)
        };
        if let Some([cx0, cx1]) = self.snap_notch_cutout {
            let lx1 = (cx0 * s).clamp(0.0, w);
            let rx0 = (cx1 * s).clamp(lx1, w);
            if lx1 > 0.5 {
                scene.quads.push(UiQuad::squircle(
                    0.0,
                    h - 1.0 * s,
                    lx1,
                    1.0 * s,
                    0.0,
                    hairline_col,
                    [0.0; 4],
                    0.0,
                    0.0,
                ));
            }
            if w - rx0 > 0.5 {
                scene.quads.push(UiQuad::squircle(
                    rx0,
                    h - 1.0 * s,
                    w - rx0,
                    1.0 * s,
                    0.0,
                    hairline_col,
                    [0.0; 4],
                    0.0,
                    0.0,
                ));
            }
        } else {
            scene.quads.push(UiQuad::squircle(
                0.0,
                h - 1.0 * s,
                w,
                1.0 * s,
                0.0,
                hairline_col,
                [0.0; 4],
                0.0,
                0.0,
            ));
        }

        // === LEFT CLUSTER ===
        let mut x_log = 8.0f32;

        // 1. Zly Brand Mark -> System & Power Menu
        let brand_r = TopBarHitRect {
            x: x_log,
            y: 3.0,
            w: 30.0,
            h: 26.0,
            action: TopBarAction::TogglePowerMenu(x_log),
        };
        let b_hov = self.hovered && brand_r.contains(self.cursor_log[0], self.cursor_log[1]);
        if b_hov {
            scene.quads.push(UiQuad::squircle(
                brand_r.x * s,
                brand_r.y * s,
                brand_r.w * s,
                brand_r.h * s,
                6.0 * s,
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a),
                hov_bdr,
                1.0 * s,
                0.0,
            ));
        }
        scene.quads.push(UiQuad::glyph(
            (brand_r.x + 7.0) * s,
            (brand_r.y + 5.0) * s,
            16.0 * s,
            15,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0),
        ));
        self.hit_rects.push(brand_r);
        x_log += 36.0;

        // 2. Fixed-Width Active Foreground App Name (NEVER shifts Settings/Windows!)
        //    - Smooth vertical crossfade/glide when active app switches
        //    - Clean `...` elide when resting; gentle horizontal marquee on hover if truncated!
        let app_x = x_log;
        let app_w = APP_TITLE_SLOT_W;
        let app_hovered = self.hovered
            && self.cursor_log[0] >= app_x
            && self.cursor_log[0] <= app_x + app_w
            && self.cursor_log[1] >= 2.0
            && self.cursor_log[1] <= TOPBAR_H_LOGICAL - 2.0;
        let est_full_w = approx_text_w(&self.active_app, 13.2);
        let is_truncated = est_full_w > app_w - 10.0;
        if app_hovered {
            if !self.app_title_was_hovered {
                self.app_title_hover_since = Some(time_sec);
            }
        } else {
            self.app_title_hover_since = None;
        }
        self.app_title_was_hovered = app_hovered;

        if app_hovered && is_truncated {
            scene.quads.push(UiQuad::squircle(
                (app_x - 4.0) * s,
                3.0 * s,
                (app_w + 4.0) * s,
                26.0 * s,
                6.0 * s,
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a * 0.72),
                hov_bdr,
                1.0 * s,
                0.0,
            ));
        }

        let app_clip = [(app_x - 2.0) * s, 2.0 * s, (app_x + app_w - 2.0) * s, (TOPBAR_H_LOGICAL - 2.0) * s];
        let raw_t = ((time_sec - self.app_title_change_t) / APP_TITLE_ANIM_SECS).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - raw_t).powi(3);
        let transitioning = !self.prev_active_app.is_empty() && raw_t < 0.999;

        if transitioning {
            let prev_txt = elide_to_width(&self.prev_active_app, app_w - 8.0);
            let out_a = ((1.0 - ease) * 255.0).round().clamp(0.0, 255.0) as u8;
            if out_a > 4 {
                scene.texts.push(
                    UiTextRun::single_line(
                        prev_txt,
                        app_x * s,
                        (7.0 - 7.5 * ease) * s,
                        (app_w - 4.0) * s,
                        13.2 * s,
                        18.0 * s,
                        [TEXT_PRIMARY[0], TEXT_PRIMARY[1], TEXT_PRIMARY[2], out_a],
                    )
                    .bold()
                    .with_clip(app_clip),
                );
            }
            let cur_txt = elide_to_width(&self.active_app, app_w - 8.0);
            let in_a = (ease * 255.0).round().clamp(0.0, 255.0) as u8;
            scene.texts.push(
                UiTextRun::single_line(
                    cur_txt,
                    app_x * s,
                    (7.0 + 7.5 * (1.0 - ease)) * s,
                    (app_w - 4.0) * s,
                    13.2 * s,
                    18.0 * s,
                    [TEXT_PRIMARY[0], TEXT_PRIMARY[1], TEXT_PRIMARY[2], in_a],
                )
                .bold()
                .with_clip(app_clip),
            );
        } else if app_hovered && is_truncated {
            let overflow_px = (est_full_w - (app_w - 10.0)).max(0.0);
            let hover_elapsed = (time_sec - self.app_title_hover_since.unwrap_or(time_sec)).max(0.0);
            let pause = 0.45f32;
            let travel_secs = (overflow_px / 34.0).max(0.6);
            let cycle = pause + travel_secs + pause + travel_secs * 0.6;
            let phase = hover_elapsed % cycle;
            let shift_x = if phase < pause {
                0.0
            } else if phase < pause + travel_secs {
                let u = (phase - pause) / travel_secs;
                let smooth = u * u * (3.0 - 2.0 * u);
                overflow_px * smooth
            } else if phase < pause + travel_secs + pause {
                overflow_px
            } else {
                let u = (phase - (pause + travel_secs + pause)) / (travel_secs * 0.6);
                let smooth = u * u * (3.0 - 2.0 * u);
                overflow_px * (1.0 - smooth)
            };
            scene.texts.push(
                UiTextRun::single_line(
                    self.active_app.clone(),
                    (app_x - shift_x) * s,
                    7.0 * s,
                    (est_full_w + 32.0) * s,
                    13.2 * s,
                    18.0 * s,
                    TEXT_PRIMARY,
                )
                .bold()
                .with_clip(app_clip),
            );
        } else {
            let disp = elide_to_width(&self.active_app, app_w - 8.0);
            scene.texts.push(
                UiTextRun::single_line(
                    disp,
                    app_x * s,
                    7.0 * s,
                    (app_w - 4.0) * s,
                    13.2 * s,
                    18.0 * s,
                    TEXT_PRIMARY,
                )
                .bold()
                .with_clip(app_clip),
            );
        }
        x_log += app_w + 4.0;

        // 3. Dedicated Settings Button + optional left menu items (rock-steady X coordinates!)
        let mut left_items: Vec<(&str, f32, TopBarAction)> =
            vec![("Settings", 64.0, TopBarAction::OpenSettings)];
        if settings.show_topbar_switcher {
            left_items.push(("Windows", 68.0, TopBarAction::ToggleSwitcher));
        }
        if settings.show_topbar_dock_btn {
            left_items.push(("Dock", 48.0, TopBarAction::ToggleDock));
        }
        if settings.show_topbar_search {
            left_items.push(("Spotlight", 70.0, TopBarAction::ToggleSpotlight));
        }
        for (label, w_btn, act) in left_items {
            let r = TopBarHitRect {
                x: x_log,
                y: 3.0,
                w: w_btn,
                h: 26.0,
                action: act,
            };
            let hov = self.hovered && r.contains(self.cursor_log[0], self.cursor_log[1]);
            if hov {
                scene.quads.push(UiQuad::squircle(
                    r.x * s,
                    r.y * s,
                    r.w * s,
                    r.h * s,
                    6.0 * s,
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a),
                    hov_bdr,
                    1.0 * s,
                    0.0,
                ));
            }
            scene.texts.push(
                UiTextRun::single_line(
                    label.to_owned(),
                    r.x * s,
                    7.5 * s,
                    r.w * s,
                    12.8 * s,
                    17.0 * s,
                    if hov || glass_mix > 0.35 {
                        TEXT_PRIMARY
                    } else {
                        TEXT_SECONDARY
                    },
                )
                .centered(),
            );
            self.hit_rects.push(r);
            x_log += w_btn + 4.0;
        }
        let left_bound_x = x_log;

        // === RIGHT CORE SYSTEM TRAY (always pinned on right: Quit, Clock, CC, Battery, Audio, Wi-Fi) ===
        let mut rx = self.width_log - 8.0;

        // 1. Safe Quit ("×") — zero surrounding box/border on hover; ONLY the X glyph turns red!
        let quit_w = 26.0;
        rx -= quit_w;
        let quit_r = TopBarHitRect {
            x: rx,
            y: 3.0,
            w: quit_w,
            h: 26.0,
            action: TopBarAction::QuitShell,
        };
        let q_hov = self.hovered && quit_r.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::glyph(
            (quit_r.x + 7.0) * s,
            (quit_r.y + 7.0) * s,
            12.0 * s,
            8,
            if q_hov {
                srgb_rgba(0xEF, 0x44, 0x44, 1.0)
            } else {
                srgb_rgba(0xA1, 0xA1, 0xAA, 0.92)
            },
        ));
        self.hit_rects.push(quit_r);
        rx -= 5.0;

        // 2. Date & Clock -> Notification Center
        let time_str = format_clock_time(&self.status.time_str, settings.clock_24h, settings.clock_show_seconds);
        let clock_text = if settings.show_topbar_date {
            format!("{}  {}", self.status.date_str, time_str)
        } else {
            time_str
        };
        let extra_dot_w = if self.unread_notifs > 0 { 12.0 } else { 0.0 };
        let clock_w = (clock_text.len() as f32 * 7.2 + 16.0).clamp(52.0, 178.0) + extra_dot_w;
        rx -= clock_w;
        let clock_r = TopBarHitRect {
            x: rx,
            y: 3.0,
            w: clock_w,
            h: 26.0,
            action: TopBarAction::ToggleNotificationCenter,
        };
        let c_hov = self.hovered && clock_r.contains(self.cursor_log[0], self.cursor_log[1]);
        if c_hov {
            scene.quads.push(UiQuad::squircle(
                clock_r.x * s,
                clock_r.y * s,
                clock_r.w * s,
                clock_r.h * s,
                6.0 * s,
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a),
                hov_bdr,
                1.0 * s,
                0.0,
            ));
        }
        scene.texts.push(
            UiTextRun::single_line(
                clock_text,
                clock_r.x * s,
                7.5 * s,
                (clock_r.w - extra_dot_w) * s,
                12.6 * s,
                17.0 * s,
                TEXT_PRIMARY,
            )
            .bold()
            .centered(),
        );
        if self.unread_notifs > 0 {
            scene.quads.push(UiQuad::squircle(
                (clock_r.x + clock_r.w - 11.0) * s,
                13.0 * s,
                6.0 * s,
                6.0 * s,
                3.0 * s,
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0),
                [0.0; 4],
                0.0,
                0.0,
            ));
        }
        self.hit_rects.push(clock_r);
        rx -= 5.0;

        // 3. Control Center
        rx = self.push_icon_btn(
            scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 28.0, 20, false,
            TopBarAction::ToggleControlCenter, FULL_CLIP, 1.0,
        ) - 3.0;

        // 4. Battery Gauge
        if let Some(pct) = self.status.battery_percent {
            let bat_w = if settings.show_topbar_battery { 64.0 } else { 28.0 };
            rx -= bat_w;
            let bat_r = TopBarHitRect {
                x: rx,
                y: 3.0,
                w: bat_w,
                h: 26.0,
                action: TopBarAction::ToggleHealthPopover,
            };
            let bat_hov = self.hovered && bat_r.contains(self.cursor_log[0], self.cursor_log[1]);
            if bat_hov {
                scene.quads.push(UiQuad::squircle(
                    bat_r.x * s,
                    bat_r.y * s,
                    bat_r.w * s,
                    bat_r.h * s,
                    6.0 * s,
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a),
                    hov_bdr,
                    1.0 * s,
                    0.0,
                ));
            }
            if settings.show_topbar_battery {
                scene.texts.push(
                    UiTextRun::single_line(
                        format!("{pct}%"),
                        (bat_r.x + 2.0) * s,
                        7.5 * s,
                        33.0 * s,
                        12.0 * s,
                        16.0 * s,
                        if glass_mix > 0.35 {
                            TEXT_PRIMARY
                        } else {
                            TEXT_SECONDARY
                        },
                    )
                    .right(),
                );
            }
            let icon_x = bat_r.x + bat_w - 24.0;
            let icon_y = bat_r.y + 3.5;
            scene.quads.push(UiQuad::glyph(
                icon_x * s,
                icon_y * s,
                19.0 * s,
                19,
                srgb_rgba(0xDC, 0xDC, 0xE4, 0.95),
            ));
            let fill_frac = (pct as f32 / 100.0).clamp(0.08, 1.0);
            let fill_col = if self.status.is_charging {
                srgb_rgba(0x34, 0xD3, 0x99, 0.98)
            } else if pct <= 20 {
                srgb_rgba(0xF0, 0x71, 0x78, 0.98)
            } else {
                srgb_rgba(0xF4, 0xF4, 0xF5, 0.95)
            };
            scene.quads.push(UiQuad::squircle(
                (icon_x + 3.2) * s,
                (icon_y + 7.2) * s,
                (10.6 * fill_frac) * s,
                4.6 * s,
                1.2 * s,
                fill_col,
                [0.0; 4],
                0.0,
                0.0,
            ));
            self.hit_rects.push(bat_r);
            rx -= 3.0;
        }

        // 5. Audio Volume Icon (clean muted speaker glyph — ZERO persistent framed box when muted!)
        if settings.show_topbar_volume {
            let is_muted = self.volume_muted || self.volume_pct == 0;
            let glyph = if is_muted { 18 } else { 17 };
            rx = self.push_icon_btn(
                scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 26.0, glyph,
                false, TopBarAction::ToggleAudioPopover, FULL_CLIP, if is_muted { 0.72 } else { 1.0 },
            ) - 2.0;
        }

        // 6. Standalone Volume Mixer Icon
        if settings.show_topbar_mixer_icon {
            rx = self.push_icon_btn(
                scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 26.0, 24, false,
                TopBarAction::ToggleAudioPopover, FULL_CLIP, 1.0,
            ) - 2.0;
        }

        // 7. Wi-Fi, Ping, Jitter & Live Bandwidth Module
        if settings.show_topbar_wifi {
            let mut net_parts: Vec<String> = Vec::new();
            if settings.show_topbar_net
                && let Some(ms) = self.ping.ping_ms
            {
                net_parts.push(format!("{ms}ms"));
            }
            if settings.show_topbar_net_jitter
                && let Some(j) = self.ping.jitter_ms
            {
                net_parts.push(format!("±{j}ms"));
            }
            if settings.show_topbar_net_speed {
                net_parts.push(format!(
                    "↓{} ↑{}",
                    fmt_short_rate(self.health.net_down_kbps),
                    fmt_short_rate(self.health.net_up_kbps)
                ));
            }
            if !net_parts.is_empty() && rx > left_bound_x + 120.0 {
                let txt = net_parts.join(" ");
                let nw = (txt.len() as f32 * 6.5 + 32.0).clamp(62.0, 210.0);
                rx -= nw;
                let r = TopBarHitRect {
                    x: rx,
                    y: 3.0,
                    w: nw,
                    h: 26.0,
                    action: TopBarAction::ToggleNetworkPopover,
                };
                let hov = self.hovered && r.contains(self.cursor_log[0], self.cursor_log[1]);
                if hov {
                    scene.quads.push(UiQuad::squircle(
                        r.x * s, r.y * s, r.w * s, r.h * s, 6.0 * s,
                        srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a),
                        hov_bdr, 1.0 * s, 0.0,
                    ));
                }
                scene.quads.push(UiQuad::glyph(
                    (r.x + 6.0) * s, (r.y + 5.5) * s, 15.0 * s, 16,
                    srgb_rgba(0xE4, 0xE4, 0xEC, 0.95),
                ));
                scene.texts.push(UiTextRun::single_line(
                    txt, (r.x + 24.0) * s, 7.8 * s, (nw - 28.0) * s, 11.4 * s, 15.0 * s, TEXT_SECONDARY,
                ));
                self.hit_rects.push(r);
                rx -= 3.0;
            } else {
                rx = self.push_icon_btn(
                    scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 26.0, 16, false,
                    TopBarAction::ToggleNetworkPopover, FULL_CLIP, 1.0,
                ) - 3.0;
            }
        }

        // === OVERFLOW-AWARE MODULAR ZONE (right-to-left priority) ===
        let entries = self.collect_modular_entries(settings);
        let right_edge_x = rx;
        let avail_w = (right_edge_x - left_bound_x - 8.0).max(0.0);
        let total_needed_w: f32 = entries.iter().map(|e| e.width + e.gap).sum();

        if total_needed_w <= avail_w + 0.5 {
            // Everything fits cleanly on TopBar — zero overflow button!
            self.inline_page = 0;
            self.inline_page_count = 1;
            let mut cur_rx = right_edge_x;
            for entry in &entries {
                cur_rx = self.draw_modular_entry(
                    renderer,
                    icon_loader,
                    scene,
                    s,
                    pal,
                    glass_mix,
                    hov_fill_a,
                    hov_bdr,
                    settings,
                    time_sec,
                    cur_rx,
                    entry,
                    FULL_CLIP,
                    1.0,
                    true,
                );
            }
            return;
        }

        // Overflow occurred! Handle according to user's chosen style (O1 / O2 / O3).
        match settings.topbar_overflow_style {
            TopBarOverflowStyle::TrayGrid | TopBarOverflowStyle::DropdownList => {
                self.inline_page = 0;
                self.inline_page_count = 1;
                let arrow_w = 26.0f32;
                let usable_w = (avail_w - arrow_w - 6.0).max(0.0);
                let (fit_count, _) = partition_fitting_prefix(&entries, usable_w);

                let mut cur_rx = right_edge_x;
                for entry in &entries[..fit_count] {
                    cur_rx = self.draw_modular_entry(
                        renderer,
                        icon_loader,
                        scene,
                        s,
                        pal,
                        glass_mix,
                        hov_fill_a,
                        hov_bdr,
                        settings,
                        time_sec,
                        cur_rx,
                        entry,
                        FULL_CLIP,
                        1.0,
                        true,
                    );
                }

                for entry in &entries[fit_count..] {
                    self.overflow_items.push(entry.overflow.clone());
                }

                // Draw crisp `⌄` (or `⌃` when open) overflow button right next to the fitted modules!
                let btn_x = (cur_rx - arrow_w).max(left_bound_x + 4.0);
                self.overflow_anchor_x = btn_x;
                let chevron_glyph = if self.overflow_open { 13 } else { 14 };
                let _ = self.push_icon_btn(
                    scene,
                    s,
                    pal,
                    glass_mix,
                    hov_fill_a,
                    hov_bdr,
                    btn_x + arrow_w,
                    arrow_w,
                    chevron_glyph,
                    self.overflow_open,
                    TopBarAction::ToggleOverflow(btn_x),
                    FULL_CLIP,
                    1.0,
                );
            }
            TopBarOverflowStyle::InlinePager => {
                let pager_btn_w = 42.0f32;
                let usable_w = (avail_w - pager_btn_w - 8.0).max(26.0);
                let pages = partition_into_pages(&entries, usable_w);
                self.inline_page_count = pages.len().max(1);
                if self.inline_page >= self.inline_page_count {
                    self.inline_page = 0;
                }
                if self.prev_inline_page >= self.inline_page_count {
                    self.prev_inline_page = self.inline_page;
                }

                // Clip the modular strip strictly between the pager button and the fixed right tray
                let pager_btn_x = left_bound_x + 4.0;
                let strip_clip = [
                    (pager_btn_x + pager_btn_w + 4.0) * s,
                    0.0,
                    (right_edge_x + 2.0) * s,
                    h,
                ];

                // Draw smooth horizontal slide + opacity crossfade between pages!
                let raw_t = ((time_sec - self.pager_anim_start) / PAGER_ANIM_SECS).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - raw_t).powi(3);
                let sliding = raw_t < 0.999 && self.prev_inline_page != self.inline_page;

                if sliding && let Some(out_range) = pages.get(self.prev_inline_page) {
                    let out_alpha = 1.0 - ease;
                    let out_shift = -26.0 * self.pager_slide_dir * ease;
                    let mut cur_rx = right_edge_x + out_shift;
                    for entry in &entries[out_range.clone()] {
                        cur_rx = self.draw_modular_entry(
                            renderer,
                            icon_loader,
                            scene,
                            s,
                            pal,
                            glass_mix,
                            hov_fill_a,
                            hov_bdr,
                            settings,
                            time_sec,
                            cur_rx,
                            entry,
                            strip_clip,
                            out_alpha,
                            false,
                        );
                    }
                }

                if let Some(in_range) = pages.get(self.inline_page) {
                    let in_alpha = if sliding { ease } else { 1.0 };
                    let in_shift = if sliding {
                        26.0 * self.pager_slide_dir * (1.0 - ease)
                    } else {
                        0.0
                    };
                    let mut cur_rx = right_edge_x + in_shift;
                    for entry in &entries[in_range.clone()] {
                        cur_rx = self.draw_modular_entry(
                            renderer,
                            icon_loader,
                            scene,
                            s,
                            pal,
                            glass_mix,
                            hov_fill_a,
                            hov_bdr,
                            settings,
                            time_sec,
                            cur_rx,
                            entry,
                            strip_clip,
                            in_alpha,
                            true,
                        );
                    }
                }

                // Draw crisp inline pager toggle button (`‹ 1/2` / `› 2/2`) on left edge of modular zone
                let pr = TopBarHitRect {
                    x: pager_btn_x,
                    y: 3.0,
                    w: pager_btn_w,
                    h: 26.0,
                    action: TopBarAction::CycleOverflowPage,
                };
                let phov = self.hovered && pr.contains(self.cursor_log[0], self.cursor_log[1]);
                let p_active = self.inline_page > 0;
                scene.quads.push(UiQuad::squircle(
                    pr.x * s,
                    pr.y * s,
                    pr.w * s,
                    pr.h * s,
                    6.0 * s,
                    if p_active {
                        srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.24)
                    } else if phov {
                        srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a)
                    } else {
                        srgb_rgba(
                            pal.card[0],
                            pal.card[1],
                            pal.card[2],
                            if glass_mix > 0.15 { 0.42 } else { 0.90 },
                        )
                    },
                    if p_active {
                        srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.72)
                    } else if phov {
                        hov_bdr
                    } else {
                        srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.55)
                    },
                    1.0 * s,
                    0.0,
                ));
                let pg_txt = format!("{}/{}", self.inline_page + 1, self.inline_page_count);
                scene.quads.push(UiQuad::glyph(
                    (pr.x + 4.0) * s,
                    (pr.y + 7.0) * s,
                    12.0 * s,
                    if p_active { 13 } else { 14 },
                    if p_active {
                        srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0)
                    } else {
                        srgb_rgba(0xDC, 0xDC, 0xE4, 0.95)
                    },
                ));
                scene.texts.push(
                    UiTextRun::single_line(
                        pg_txt,
                        (pr.x + 16.0) * s,
                        7.8 * s,
                        23.0 * s,
                        10.6 * s,
                        14.0 * s,
                        if p_active || phov { TEXT_PRIMARY } else { TEXT_SECONDARY },
                    )
                    .centered(),
                );
                self.hit_rects.push(pr);
            }
        }
    }

    fn collect_modular_entries(&self, settings: &UserSettings) -> Vec<ModularEntry> {
        let mut out = Vec::with_capacity(20);

        if settings.show_topbar_recorder {
            let w = if self.recording_active { 68.0 } else { 26.0 };
            let hint = if self.recording_active {
                format!("{:02}:{:02}", self.recording_secs / 60, self.recording_secs % 60)
            } else {
                String::new()
            };
            out.push(ModularEntry {
                kind: ModularKind::Recorder,
                width: w,
                gap: if self.recording_active { 3.0 } else { 2.0 },
                overflow: TopBarOverflowItem {
                    label: if self.recording_active {
                        "Stop Recording".to_owned()
                    } else {
                        "Screen Recorder".to_owned()
                    },
                    value_hint: hint,
                    glyph: 34,
                    icon_key: None,
                    active: self.recording_active,
                    action: TopBarAction::ToggleScreenRecord,
                },
            });
        }

        if settings.show_topbar_screenshot {
            out.push(ModularEntry {
                kind: ModularKind::Screenshot,
                width: 26.0,
                gap: 2.0,
                overflow: TopBarOverflowItem {
                    label: "Screenshot".to_owned(),
                    value_hint: String::new(),
                    glyph: 33,
                    icon_key: None,
                    active: false,
                    action: TopBarAction::TakeScreenshot,
                },
            });
        }

        if settings.show_topbar_clipboard {
            out.push(ModularEntry {
                kind: ModularKind::Clipboard,
                width: 26.0,
                gap: 2.0,
                overflow: TopBarOverflowItem {
                    label: "Clipboard History".to_owned(),
                    value_hint: String::new(),
                    glyph: 37,
                    icon_key: None,
                    active: false,
                    action: TopBarAction::ToggleClipboardPopover,
                },
            });
        }

        if settings.show_topbar_color_picker {
            let w = if self.color_picker_active { 88.0 } else { 26.0 };
            let hint = if self.color_picker_active {
                let rgb = self.live_picked_rgb.unwrap_or([0x18, 0x18, 0x1C]);
                format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
            } else {
                String::new()
            };
            out.push(ModularEntry {
                kind: ModularKind::ColorPicker,
                width: w,
                gap: if self.color_picker_active { 3.0 } else { 2.0 },
                overflow: TopBarOverflowItem {
                    label: "Color Picker".to_owned(),
                    value_hint: hint,
                    glyph: 38,
                    icon_key: None,
                    active: self.color_picker_active,
                    action: TopBarAction::PickScreenColor,
                },
            });
        }

        if settings.show_topbar_focus_timer {
            let ftxt = format!(
                "{:02}:{:02}",
                self.focus_remaining_secs / 60,
                self.focus_remaining_secs % 60
            );
            out.push(ModularEntry {
                kind: ModularKind::FocusTimer,
                width: 68.0,
                gap: 3.0,
                overflow: TopBarOverflowItem {
                    label: "Focus Timer".to_owned(),
                    value_hint: ftxt,
                    glyph: 39,
                    icon_key: None,
                    active: self.focus_running,
                    action: TopBarAction::ToggleFocusTimer,
                },
            });
        }

        if settings.show_topbar_keep_awake {
            out.push(ModularEntry {
                kind: ModularKind::KeepAwake,
                width: 26.0,
                gap: 2.0,
                overflow: TopBarOverflowItem {
                    label: "Keep Screen Awake".to_owned(),
                    value_hint: if settings.keep_awake_enabled {
                        "ON".to_owned()
                    } else {
                        "OFF".to_owned()
                    },
                    glyph: 32,
                    icon_key: None,
                    active: settings.keep_awake_enabled,
                    action: TopBarAction::ToggleKeepAwake,
                },
            });
        }

        if settings.show_topbar_terminal {
            out.push(ModularEntry {
                kind: ModularKind::Terminal,
                width: 26.0,
                gap: 2.0,
                overflow: TopBarOverflowItem {
                    label: "Open Terminal".to_owned(),
                    value_hint: String::new(),
                    glyph: 35,
                    icon_key: None,
                    active: false,
                    action: TopBarAction::OpenTerminal,
                },
            });
        }

        // Custom App Shortcut Modules (honors BOTH global and per-shortcut Icon-Only settings!)
        for (slot_idx, slot) in self.app_slots.iter().enumerate().rev() {
            if !slot.show_in_topbar || slot.label.is_empty() {
                continue;
            }
            let icon_only = slot.effective_icon_only(settings.topbar_shortcuts_icon_only);
            let sw = if icon_only {
                26.0
            } else {
                (slot.label.chars().count() as f32 * 6.8 + 28.0).clamp(54.0, 118.0)
            };
            out.push(ModularEntry {
                kind: ModularKind::AppSlot {
                    idx: slot_idx,
                    icon_only,
                },
                width: sw,
                gap: 3.0,
                overflow: TopBarOverflowItem {
                    label: slot.label.clone(),
                    value_hint: String::new(),
                    glyph: 42,
                    icon_key: slot.effective_icon_key(),
                    active: false,
                    action: TopBarAction::LaunchAppSlot(slot_idx),
                },
            });
        }

        if settings.show_topbar_media {
            let mut btns = 0usize;
            if settings.show_media_prev_next {
                btns += 2;
            }
            if settings.show_media_seek_btns {
                btns += 2;
            }
            if settings.show_media_play_pause {
                btns += 1;
            }
            if btns > 0 {
                let mw = btns as f32 * 22.0 + 2.0;
                out.push(ModularEntry {
                    kind: ModularKind::Media,
                    width: mw,
                    gap: 4.0,
                    overflow: TopBarOverflowItem {
                        label: "Media Play / Pause".to_owned(),
                        value_hint: String::new(),
                        glyph: 28,
                        icon_key: None,
                        active: false,
                        action: TopBarAction::MediaPlayPause,
                    },
                });
            }
        }

        if settings.show_topbar_fps {
            let mut fparts: Vec<String> = Vec::new();
            if settings.show_topbar_fps_value {
                if self.fps.fps_avg > 0.5 {
                    fparts.push(format!("{:.0} FPS", self.fps.fps_avg));
                } else {
                    fparts.push("-- FPS".to_owned());
                }
            }
            if settings.show_topbar_fps_1low && self.fps.fps_1_low > 0.5 {
                fparts.push(format!("1% {:.0}", self.fps.fps_1_low));
            }
            if settings.show_topbar_fps_frametime && self.fps.frame_time_ms > 0.1 {
                fparts.push(format!("{:.1}ms", self.fps.frame_time_ms));
            }
            let (text, w, hint) = if fparts.is_empty() {
                (
                    None,
                    26.0,
                    if self.fps.fps_avg > 0.5 {
                        format!("{:.0} FPS", self.fps.fps_avg)
                    } else {
                        String::new()
                    },
                )
            } else {
                let ftxt = fparts.join(" · ");
                let fw = (ftxt.len() as f32 * 6.5 + 30.0).clamp(72.0, 210.0);
                (Some(ftxt.clone()), fw, ftxt)
            };
            out.push(ModularEntry {
                kind: ModularKind::Fps { text },
                width: w,
                gap: 4.0,
                overflow: TopBarOverflowItem {
                    label: "FPS Telemetry".to_owned(),
                    value_hint: hint,
                    glyph: 36,
                    icon_key: None,
                    active: false,
                    action: TopBarAction::ToggleFpsPopover,
                },
            });
        }

        if settings.show_topbar_health {
            let mut hparts: Vec<String> = Vec::new();
            if settings.show_topbar_cpu {
                hparts.push(format!("CPU {}%", self.health.cpu_percent));
            }
            if settings.show_topbar_gpu && self.gpu.available {
                hparts.push(format!("GPU {}%", self.gpu.util_percent));
            }
            if settings.show_topbar_ram {
                hparts.push(format!("RAM {}%", self.health.ram_percent));
            }
            if settings.show_topbar_vram && self.gpu.available {
                hparts.push(format!("VRAM {}%", self.gpu.vram_percent));
            }
            if settings.show_topbar_gpu_temp
                && let Some(t) = self.gpu.temp_c
            {
                hparts.push(format!("{t}°C"));
            }
            if settings.show_topbar_gpu_power
                && let Some(pw) = self.gpu.power_watts
            {
                hparts.push(format!("{pw:.0}W"));
            }
            let (text, w, hint) = if hparts.is_empty() {
                (None, 26.0, format!("CPU {}%", self.health.cpu_percent))
            } else {
                let htxt = hparts.join(" · ");
                let pw = (htxt.len() as f32 * 6.4 + 30.0).clamp(80.0, 340.0);
                (Some(htxt.clone()), pw, htxt)
            };
            out.push(ModularEntry {
                kind: ModularKind::Health { text },
                width: w,
                gap: 5.0,
                overflow: TopBarOverflowItem {
                    label: "Hardware Monitor".to_owned(),
                    value_hint: hint,
                    glyph: 25,
                    icon_key: None,
                    active: false,
                    action: TopBarAction::ToggleHealthPopover,
                },
            });
        }

        if settings.show_topbar_search {
            out.push(ModularEntry {
                kind: ModularKind::Search,
                width: 26.0,
                gap: 3.0,
                overflow: TopBarOverflowItem {
                    label: "Spotlight Search".to_owned(),
                    value_hint: String::new(),
                    glyph: 1,
                    icon_key: None,
                    active: false,
                    action: TopBarAction::ToggleSpotlight,
                },
            });
        }

        out
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_modular_entry(
        &mut self,
        renderer: &GlassRenderer,
        icon_loader: &mut AsyncIconLoader,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        glass_mix: f32,
        hov_fill_a: f32,
        hov_bdr: [f32; 4],
        settings: &UserSettings,
        time_sec: f32,
        mut rx: f32,
        entry: &ModularEntry,
        clip: [f32; 4],
        alpha: f32,
        interactive: bool,
    ) -> f32 {
        let a = alpha.clamp(0.0, 1.0);
        if a <= 0.01 {
            return rx - entry.width - entry.gap;
        }
        let fade_text = |col: [u8; 4]| [col[0], col[1], col[2], ((col[3] as f32) * a) as u8];
        let fade_col = |mut c: [f32; 4]| {
            c[3] *= a;
            c
        };

        match &entry.kind {
            ModularKind::Recorder => {
                if self.recording_active {
                    let mins = self.recording_secs / 60;
                    let secs = self.recording_secs % 60;
                    let rec_txt = format!("{:02}:{:02}", mins, secs);
                    rx -= entry.width;
                    let r = TopBarHitRect {
                        x: rx,
                        y: 3.0,
                        w: entry.width,
                        h: 26.0,
                        action: TopBarAction::ToggleScreenRecord,
                    };
                    scene.quads.push(
                        UiQuad::squircle(
                            r.x * s,
                            r.y * s,
                            r.w * s,
                            r.h * s,
                            6.0 * s,
                            srgb_rgba(0x4A, 0x16, 0x1B, 0.92 * a),
                            srgb_rgba(0xF0, 0x52, 0x52, 0.85 * a),
                            1.0 * s,
                            0.0,
                        )
                        .with_clip(clip),
                    );
                    let pulse = 0.65 + 0.35 * (time_sec * 4.5).sin().abs();
                    scene.quads.push(
                        UiQuad::squircle(
                            (r.x + 9.0) * s,
                            (r.y + 9.0) * s,
                            8.0 * s,
                            8.0 * s,
                            4.0 * s,
                            srgb_rgba(0xFF, 0x4D, 0x4F, pulse * a),
                            [0.0; 4],
                            0.0,
                            0.0,
                        )
                        .with_clip(clip),
                    );
                    scene.texts.push(
                        UiTextRun::single_line(
                            rec_txt,
                            (r.x + 22.0) * s,
                            7.5 * s,
                            42.0 * s,
                            11.6 * s,
                            15.0 * s,
                            fade_text(TEXT_PRIMARY),
                        )
                        .bold()
                        .with_clip(clip),
                    );
                    if interactive {
                        self.hit_rects.push(r);
                    }
                    rx - entry.gap
                } else {
                    self.push_icon_btn_opt(
                        scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, entry.width, 34, false,
                        TopBarAction::ToggleScreenRecord, clip, a, interactive,
                    ) - entry.gap
                }
            }
            ModularKind::Screenshot => {
                self.push_icon_btn_opt(
                    scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, entry.width, 33, false,
                    TopBarAction::TakeScreenshot, clip, a, interactive,
                ) - entry.gap
            }
            ModularKind::Clipboard => {
                self.push_icon_btn_opt(
                    scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, entry.width, 37, false,
                    TopBarAction::ToggleClipboardPopover, clip, a, interactive,
                ) - entry.gap
            }
            ModularKind::ColorPicker => {
                if self.color_picker_active {
                    let rgb = self.live_picked_rgb.unwrap_or([0x18, 0x18, 0x1C]);
                    let hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                    rx -= entry.width;
                    let r = TopBarHitRect {
                        x: rx,
                        y: 3.0,
                        w: entry.width,
                        h: 26.0,
                        action: TopBarAction::PickScreenColor,
                    };
                    scene.quads.push(
                        UiQuad::squircle(
                            r.x * s,
                            r.y * s,
                            r.w * s,
                            r.h * s,
                            6.0 * s,
                            srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.96 * a),
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85 * a),
                            1.0 * s,
                            0.0,
                        )
                        .with_clip(clip),
                    );
                    scene.quads.push(
                        UiQuad::squircle(
                            (r.x + 7.0) * s,
                            (r.y + 6.5) * s,
                            13.0 * s,
                            13.0 * s,
                            4.0 * s,
                            srgb_rgba(rgb[0], rgb[1], rgb[2], a),
                            srgb_rgba(0xFF, 0xFF, 0xFF, 0.45 * a),
                            1.0 * s,
                            0.0,
                        )
                        .with_clip(clip),
                    );
                    scene.texts.push(
                        UiTextRun::single_line(
                            hex,
                            (r.x + 25.0) * s,
                            7.6 * s,
                            58.0 * s,
                            11.2 * s,
                            15.0 * s,
                            fade_text(TEXT_PRIMARY),
                        )
                        .bold()
                        .with_clip(clip),
                    );
                    if interactive {
                        self.hit_rects.push(r);
                    }
                    rx - entry.gap
                } else {
                    self.push_icon_btn_opt(
                        scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, entry.width, 38, false,
                        TopBarAction::PickScreenColor, clip, a, interactive,
                    ) - entry.gap
                }
            }
            ModularKind::FocusTimer => {
                let mins = self.focus_remaining_secs / 60;
                let secs = self.focus_remaining_secs % 60;
                let ftxt = format!("{:02}:{:02}", mins, secs);
                rx -= entry.width;
                let fr = TopBarHitRect {
                    x: rx,
                    y: 3.0,
                    w: entry.width,
                    h: 26.0,
                    action: TopBarAction::ToggleFocusTimer,
                };
                let fhov = interactive && self.hovered && fr.contains(self.cursor_log[0], self.cursor_log[1]);
                scene.quads.push(
                    UiQuad::squircle(
                        fr.x * s,
                        fr.y * s,
                        fr.w * s,
                        fr.h * s,
                        6.0 * s,
                        if self.focus_running {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.24 * a)
                        } else if fhov {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a * a)
                        } else {
                            srgb_rgba(
                                pal.card[0],
                                pal.card[1],
                                pal.card[2],
                                (if glass_mix > 0.15 { 0.44 } else { 0.92 }) * a,
                            )
                        },
                        if self.focus_running {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.72 * a)
                        } else {
                            fade_col(hov_bdr)
                        },
                        1.0 * s,
                        0.0,
                    )
                    .with_clip(clip),
                );
                scene.quads.push(
                    UiQuad::glyph(
                        (fr.x + 7.0) * s,
                        (fr.y + 6.0) * s,
                        14.0 * s,
                        39,
                        if self.focus_running {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], a)
                        } else {
                            srgb_rgba(0xDC, 0xDC, 0xE4, 0.92 * a)
                        },
                    )
                    .with_clip(clip),
                );
                scene.texts.push(
                    UiTextRun::single_line(
                        ftxt,
                        (fr.x + 25.0) * s,
                        7.6 * s,
                        39.0 * s,
                        11.4 * s,
                        15.0 * s,
                        fade_text(if self.focus_running || fhov {
                            TEXT_PRIMARY
                        } else {
                            TEXT_SECONDARY
                        }),
                    )
                    .with_clip(clip),
                );
                if interactive {
                    self.hit_rects.push(fr);
                }
                rx - entry.gap
            }
            ModularKind::KeepAwake => {
                self.push_icon_btn_opt(
                    scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, entry.width, 32,
                    settings.keep_awake_enabled, TopBarAction::ToggleKeepAwake, clip, a, interactive,
                ) - entry.gap
            }
            ModularKind::Terminal => {
                self.push_icon_btn_opt(
                    scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, entry.width, 35, false,
                    TopBarAction::OpenTerminal, clip, a, interactive,
                ) - entry.gap
            }
            ModularKind::AppSlot { idx, icon_only } => {
                let Some(slot) = self.app_slots.get(*idx).cloned() else {
                    return rx - entry.width - entry.gap;
                };
                rx -= entry.width;
                let sr = TopBarHitRect {
                    x: rx,
                    y: 3.0,
                    w: entry.width,
                    h: 26.0,
                    action: TopBarAction::LaunchAppSlot(*idx),
                };
                let shov = interactive && self.hovered && sr.contains(self.cursor_log[0], self.cursor_log[1]);
                if !*icon_only || shov {
                    scene.quads.push(
                        UiQuad::squircle(
                            sr.x * s,
                            sr.y * s,
                            sr.w * s,
                            sr.h * s,
                            6.0 * s,
                            if shov {
                                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a * a)
                            } else {
                                srgb_rgba(
                                    pal.card[0],
                                    pal.card[1],
                                    pal.card[2],
                                    (if glass_mix > 0.15 { 0.40 } else { 0.88 }) * a,
                                )
                            },
                            if shov {
                                fade_col(hov_bdr)
                            } else {
                                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.45 * a)
                            },
                            1.0 * s,
                            0.0,
                        )
                        .with_clip(clip),
                    );
                }
                let (ico_x, ico_y, ico_sz) = if *icon_only {
                    (sr.x + 5.0, sr.y + 5.0, 16.0)
                } else {
                    (sr.x + 5.5, sr.y + 5.5, 15.0)
                };
                if let Some(icon_key) = slot.effective_icon_key() {
                    if let Some(atlas_slot) = renderer.get_icon(&icon_key) {
                        scene.icon_sprites.push(UiSprite {
                            rect: [ico_x * s, ico_y * s, ico_sz * s, ico_sz * s],
                            uv_rect: atlas_slot.uv_rect,
                            clip_rect: clip,
                            params: [3.0 * s, a, 0.0, 0.0],
                        });
                    } else {
                        icon_loader.request_icon(&icon_key);
                        scene.quads.push(
                            UiQuad::glyph(
                                (ico_x + 0.5) * s,
                                (ico_y + 1.0) * s,
                                13.0 * s,
                                42,
                                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.95 * a),
                            )
                            .with_clip(clip),
                        );
                    }
                } else {
                    scene.quads.push(
                        UiQuad::glyph(
                            (ico_x + 0.5) * s,
                            (ico_y + 1.0) * s,
                            13.0 * s,
                            42,
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.95 * a),
                        )
                        .with_clip(clip),
                    );
                }
                if !*icon_only {
                    scene.texts.push(
                        UiTextRun::single_line(
                            slot.label,
                            (sr.x + 23.5) * s,
                            7.6 * s,
                            (entry.width - 27.5) * s,
                            11.4 * s,
                            15.0 * s,
                            fade_text(if shov { TEXT_PRIMARY } else { TEXT_SECONDARY }),
                        )
                        .with_clip(clip),
                    );
                }
                if interactive {
                    self.hit_rects.push(sr);
                }
                rx - entry.gap
            }
            ModularKind::Media => {
                rx -= 2.0;
                if settings.show_media_prev_next {
                    rx = self.push_icon_btn_opt(
                        scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 21.0, 30, false,
                        TopBarAction::MediaNext, clip, a, interactive,
                    ) - 1.0;
                }
                if settings.show_media_seek_btns {
                    rx = self.push_icon_btn_opt(
                        scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 21.0, 41, false,
                        TopBarAction::MediaSeekForward, clip, a, interactive,
                    ) - 1.0;
                }
                if settings.show_media_play_pause {
                    rx = self.push_icon_btn_opt(
                        scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 21.0, 28, false,
                        TopBarAction::MediaPlayPause, clip, a, interactive,
                    ) - 1.0;
                }
                if settings.show_media_seek_btns {
                    rx = self.push_icon_btn_opt(
                        scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 21.0, 40, false,
                        TopBarAction::MediaSeekBack, clip, a, interactive,
                    ) - 1.0;
                }
                if settings.show_media_prev_next {
                    rx = self.push_icon_btn_opt(
                        scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 21.0, 29, false,
                        TopBarAction::MediaPrev, clip, a, interactive,
                    ) - 1.0;
                }
                rx - entry.gap
            }
            ModularKind::Fps { text } => {
                if let Some(ftxt) = text {
                    rx -= entry.width;
                    let fr = TopBarHitRect {
                        x: rx,
                        y: 3.0,
                        w: entry.width,
                        h: 26.0,
                        action: TopBarAction::ToggleFpsPopover,
                    };
                    let fhov = interactive && self.hovered && fr.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(
                        UiQuad::squircle(
                            fr.x * s,
                            fr.y * s,
                            fr.w * s,
                            fr.h * s,
                            6.0 * s,
                            if fhov {
                                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a * a)
                            } else {
                                srgb_rgba(
                                    pal.card[0],
                                    pal.card[1],
                                    pal.card[2],
                                    (if glass_mix > 0.15 { 0.44 } else { 0.92 }) * a,
                                )
                            },
                            if fhov {
                                fade_col(hov_bdr)
                            } else {
                                srgb_rgba(
                                    pal.border[0],
                                    pal.border[1],
                                    pal.border[2],
                                    (if glass_mix > 0.15 { 0.45 } else { 1.0 }) * a,
                                )
                            },
                            1.0 * s,
                            0.0,
                        )
                        .with_clip(clip),
                    );
                    scene.quads.push(
                        UiQuad::glyph(
                            (fr.x + 8.0) * s,
                            (fr.y + 6.5) * s,
                            13.0 * s,
                            36,
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.98 * a),
                        )
                        .with_clip(clip),
                    );
                    scene.texts.push(
                        UiTextRun::single_line(
                            ftxt.clone(),
                            (fr.x + 25.0) * s,
                            7.8 * s,
                            (fr.w - 30.0) * s,
                            11.4 * s,
                            15.0 * s,
                            fade_text(if fhov { TEXT_PRIMARY } else { TEXT_SECONDARY }),
                        )
                        .with_clip(clip),
                    );
                    if interactive {
                        self.hit_rects.push(fr);
                    }
                    rx - entry.gap
                } else {
                    self.push_icon_btn_opt(
                        scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, entry.width, 36, false,
                        TopBarAction::ToggleFpsPopover, clip, a, interactive,
                    ) - entry.gap
                }
            }
            ModularKind::Health { text } => {
                if let Some(health_txt) = text {
                    rx -= entry.width;
                    let hr = TopBarHitRect {
                        x: rx,
                        y: 3.0,
                        w: entry.width,
                        h: 26.0,
                        action: TopBarAction::ToggleHealthPopover,
                    };
                    let h_hov = interactive && self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
                    scene.quads.push(
                        UiQuad::squircle(
                            hr.x * s,
                            hr.y * s,
                            hr.w * s,
                            hr.h * s,
                            6.0 * s,
                            if h_hov {
                                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a * a)
                            } else {
                                srgb_rgba(
                                    pal.card[0],
                                    pal.card[1],
                                    pal.card[2],
                                    (if glass_mix > 0.15 { 0.44 } else { 0.92 }) * a,
                                )
                            },
                            if h_hov {
                                fade_col(hov_bdr)
                            } else {
                                srgb_rgba(
                                    pal.border[0],
                                    pal.border[1],
                                    pal.border[2],
                                    (if glass_mix > 0.15 { 0.45 } else { 1.0 }) * a,
                                )
                            },
                            1.0 * s,
                            0.0,
                        )
                        .with_clip(clip),
                    );
                    scene.quads.push(
                        UiQuad::glyph(
                            (hr.x + 8.0) * s,
                            (hr.y + 6.5) * s,
                            13.0 * s,
                            25,
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.98 * a),
                        )
                        .with_clip(clip),
                    );
                    scene.texts.push(
                        UiTextRun::single_line(
                            health_txt.clone(),
                            (hr.x + 25.0) * s,
                            7.8 * s,
                            (hr.w - 30.0) * s,
                            11.4 * s,
                            15.0 * s,
                            fade_text(if h_hov { TEXT_PRIMARY } else { TEXT_SECONDARY }),
                        )
                        .with_clip(clip),
                    );
                    if interactive {
                        self.hit_rects.push(hr);
                    }
                    rx - entry.gap
                } else {
                    self.push_icon_btn_opt(
                        scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, entry.width, 25, false,
                        TopBarAction::ToggleHealthPopover, clip, a, interactive,
                    ) - entry.gap
                }
            }
            ModularKind::Search => {
                self.push_icon_btn_opt(
                    scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, entry.width, 1, false,
                    TopBarAction::ToggleSpotlight, clip, a, interactive,
                ) - entry.gap
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_icon_btn(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        glass_mix: f32,
        hov_fill_a: f32,
        hov_bdr: [f32; 4],
        rx: f32,
        w: f32,
        glyph: u32,
        active_highlight: bool,
        action: TopBarAction,
        clip: [f32; 4],
        alpha: f32,
    ) -> f32 {
        self.push_icon_btn_opt(
            scene,
            s,
            pal,
            glass_mix,
            hov_fill_a,
            hov_bdr,
            rx,
            w,
            glyph,
            active_highlight,
            action,
            clip,
            alpha,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn push_icon_btn_opt(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        glass_mix: f32,
        hov_fill_a: f32,
        hov_bdr: [f32; 4],
        rx: f32,
        w: f32,
        glyph: u32,
        active_highlight: bool,
        action: TopBarAction,
        clip: [f32; 4],
        alpha: f32,
        interactive: bool,
    ) -> f32 {
        let nx = rx - w;
        let r = TopBarHitRect {
            x: nx,
            y: 3.0,
            w,
            h: 26.0,
            action,
        };
        let hov = interactive && self.hovered && r.contains(self.cursor_log[0], self.cursor_log[1]);
        let mut hb = hov_bdr;
        hb[3] *= alpha;
        if hov || active_highlight {
            scene.quads.push(
                UiQuad::squircle(
                    r.x * s,
                    r.y * s,
                    r.w * s,
                    r.h * s,
                    6.0 * s,
                    if active_highlight {
                        srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.28 * alpha)
                    } else {
                        srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a * alpha)
                    },
                    if active_highlight {
                        srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.78 * alpha)
                    } else {
                        hb
                    },
                    1.0 * s,
                    0.0,
                )
                .with_clip(clip),
            );
        }
        let gsz = if w < 24.0 { 13.0 } else { 15.0 };
        scene.quads.push(
            UiQuad::glyph(
                (r.x + (w - gsz) * 0.5) * s,
                (r.y + (26.0 - gsz) * 0.5) * s,
                gsz * s,
                glyph,
                if active_highlight {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], alpha)
                } else if hov {
                    srgb_rgba(0xFF, 0xFF, 0xFF, alpha)
                } else if glass_mix > 0.35 {
                    srgb_rgba(0xEE, 0xEE, 0xF4, 0.96 * alpha)
                } else {
                    srgb_rgba(0xD8, 0xD8, 0xE2, 0.94 * alpha)
                },
            )
            .with_clip(clip),
        );
        if interactive {
            self.hit_rects.push(r);
        }
        nx
    }
}

fn partition_fitting_prefix(entries: &[ModularEntry], max_w: f32) -> (usize, f32) {
    let mut used = 0.0f32;
    let mut fit = 0usize;
    for e in entries {
        let step = e.width + e.gap;
        if used + step <= max_w + 0.5 {
            used += step;
            fit += 1;
        } else {
            break;
        }
    }
    (fit, used)
}

fn partition_into_pages(entries: &[ModularEntry], page_w: f32) -> Vec<std::ops::Range<usize>> {
    let mut pages = Vec::new();
    let mut start = 0usize;
    while start < entries.len() {
        let mut used = 0.0f32;
        let mut end = start;
        while end < entries.len() {
            let step = entries[end].width + entries[end].gap;
            if end > start && used + step > page_w + 0.5 {
                break;
            }
            used += step;
            end += 1;
        }
        pages.push(start..end);
        start = end;
    }
    pages
}

fn approx_text_w(s: &str, font_px: f32) -> f32 {
    let avg = font_px * 0.58;
    s.chars().count() as f32 * avg
}

fn elide_to_width(s: &str, max_w: f32) -> String {
    if approx_text_w(s, 13.2) <= max_w {
        return s.to_owned();
    }
    let max_chars = ((max_w / (13.2 * 0.58)).floor() as usize).saturating_sub(2).max(3);
    let trunc: String = s.chars().take(max_chars).collect();
    format!("{}...", trunc.trim_end())
}

fn fmt_short_rate(kbps: f32) -> String {
    if kbps >= 1024.0 {
        format!("{:.1}M", kbps / 1024.0)
    } else if kbps >= 1.0 {
        format!("{:.0}K", kbps)
    } else {
        "0K".to_owned()
    }
}

fn format_clock_time(hhmm: &str, use_24h: bool, show_secs: bool) -> String {
    let mut parts = hhmm.split(':');
    let h: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let m: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let sec = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        % 60) as u32;
    if use_24h {
        if show_secs {
            format!("{h:02}:{m:02}:{sec:02}")
        } else {
            format!("{h:02}:{m:02}")
        }
    } else {
        let suffix = if h >= 12 { "PM" } else { "AM" };
        let h12 = match h % 12 {
            0 => 12,
            v => v,
        };
        if show_secs {
            format!("{h12}:{m:02}:{sec:02} {suffix}")
        } else {
            format!("{h12}:{m:02} {suffix}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_entry(w: f32) -> ModularEntry {
        ModularEntry {
            kind: ModularKind::Screenshot,
            width: w,
            gap: 2.0,
            overflow: TopBarOverflowItem {
                label: "Test".into(),
                value_hint: String::new(),
                glyph: 33,
                icon_key: None,
                active: false,
                action: TopBarAction::TakeScreenshot,
            },
        }
    }

    #[test]
    fn overflow_prefix_and_inline_pages_partition_cleanly() {
        let entries = vec![
            dummy_entry(40.0),
            dummy_entry(40.0),
            dummy_entry(40.0),
            dummy_entry(40.0),
            dummy_entry(40.0),
        ];
        // Each item = 42.0px; 90.0px fits exactly 2 items per page -> 3 pages (2, 2, 1)
        let (fit, _) = partition_fitting_prefix(&entries, 90.0);
        assert_eq!(fit, 2);
        let pages = partition_into_pages(&entries, 90.0);
        assert_eq!(pages, vec![0..2, 2..4, 4..5]);
    }

    #[test]
    fn active_app_title_elides_cleanly_without_overflowing_fixed_slot() {
        assert_eq!(elide_to_width("Zly", 128.0), "Zly");
        let long = elide_to_width("Visual Studio Code - Insiders Edition", 128.0);
        assert!(long.ends_with("..."));
        assert!(approx_text_w(&long, 13.2) <= 136.0);
    }
}
