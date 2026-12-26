//! Liquid TopBar Morph Snap Drop-Zone, Live Ghost Preview, and Zly Snap Assist Picker.
//!
//! Replaces Windows 11's grey top Snap Bar with a fluid macOS-inspired Neutral Carbon / Liquid
//! Glass morph panel that flows seamlessly downward from the Top Bar toward the dragged cursor,
//! previews the exact destination frame on screen, and immediately offers Zly's Quick Second-Window
//! Picker (`SnapAssistState`) inside the remaining empty work-area zone!

use zly_core::spring::{Spring, SpringParams};
use zly_gpu::{FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};
use zly_win32::{LiveThumbPlacement, MonitorMetrics, RunningAppInfo, Win32Shell, WindowSnapMode};

use crate::icons::AsyncIconLoader;
use crate::storage::{MissionControlStyle, UserSettings};
use crate::topbar::TOPBAR_H_LOGICAL;
use crate::ui_kit::HitBox;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];

const BAR_W_LOG: f32 = 496.0;
const BAR_H_LOG: f32 = 88.0;
const TRIGGER_ENTER_Y_LOG: f32 = 132.0;
const TRIGGER_EXIT_Y_LOG: f32 = 216.0;

#[derive(Debug, Clone, Copy)]
struct SnapZoneHit {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    mode: WindowSnapMode,
}

impl SnapZoneHit {
    #[inline]
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

/// Full-monitor transparent click-through overlay state driving:
/// 1. The TopBar-attached Liquid Morph Snap Bar (flowing toward cursor X via analytical spring)
/// 2. The smooth spring-interpolated translucent Ghost Preview frame on the desktop!
pub struct SnapOverlayState {
    pub active_drag_hwnd: isize,
    pub expanded: bool,
    pub hovered_zone: Option<WindowSnapMode>,
    pub reveal: Spring,
    pub morph_x: Spring,
    pub ghost_alpha: Spring,
    pub ghost_x: Spring,
    pub ghost_y: Spring,
    pub ghost_w: Spring,
    pub ghost_h: Spring,
    ghost_seeded: bool,
    zone_hits: Vec<SnapZoneHit>,
}

impl SnapOverlayState {
    pub fn new() -> Self {
        Self {
            active_drag_hwnd: 0,
            expanded: false,
            hovered_zone: None,
            reveal: Spring::new(0.0, SpringParams::SNAPPY),
            morph_x: Spring::new(640.0, SpringParams::FLUID),
            ghost_alpha: Spring::new(0.0, SpringParams::SNAPPY),
            ghost_x: Spring::new(0.0, SpringParams::SNAPPY),
            ghost_y: Spring::new(0.0, SpringParams::SNAPPY),
            ghost_w: Spring::new(400.0, SpringParams::SNAPPY),
            ghost_h: Spring::new(300.0, SpringParams::SNAPPY),
            ghost_seeded: false,
            zone_hits: Vec::with_capacity(16),
        }
    }

    pub fn begin_drag(&mut self, hwnd: isize, cursor_x_log: f32, mon_w_log: f32) {
        self.active_drag_hwnd = hwnd;
        self.expanded = false;
        self.hovered_zone = None;
        self.ghost_seeded = false;
        self.reveal.snap_to(0.0);
        self.reveal.set_target(0.0);
        self.ghost_alpha.snap_to(0.0);
        self.ghost_alpha.set_target(0.0);
        let cx = clamp_morph_center(cursor_x_log, mon_w_log);
        self.morph_x.snap_to(cx);
        self.morph_x.set_target(cx);
    }

    /// Updates cursor proximity and hit-tests the morphing Snap Bar zones at 60–240Hz.
    /// Returns `true` when the overlay needs a redraw.
    pub fn update_cursor(
        &mut self,
        cursor_x_log: f32,
        cursor_y_log: f32,
        mon_w_log: f32,
        metrics: MonitorMetrics,
        scale: f32,
    ) -> bool {
        if self.active_drag_hwnd == 0 {
            return false;
        }
        let prev_exp = self.expanded;
        let prev_zone = self.hovered_zone;

        // Hysteresis so moving slightly down to hover the lower row of a 4-quadrant card never flickers!
        let want_open = if self.expanded {
            cursor_y_log <= TRIGGER_EXIT_Y_LOG
        } else {
            cursor_y_log <= TRIGGER_ENTER_Y_LOG
        };
        self.expanded = want_open;
        self.reveal.set_target(if want_open { 1.0 } else { 0.0 });

        // Keep horizontal center steady ONLY while the pointer is directly picking a layout card
        // inside the open capsule; the instant the user drags horizontally along the TopBar or
        // past the capsule edges, the liquid drop smoothly follows cursor X without dropping Y!
        let cur_cx = clamp_morph_center(self.morph_x.value, mon_w_log);
        let cur_bx = cur_cx - BAR_W_LOG * 0.5;
        let picking_inside_cards = self.expanded
            && cursor_y_log >= TOPBAR_H_LOGICAL + 20.0
            && cursor_y_log <= TOPBAR_H_LOGICAL + BAR_H_LOG + 10.0
            && cursor_x_log >= cur_bx + 6.0
            && cursor_x_log <= cur_bx + BAR_W_LOG - 6.0;
        if !picking_inside_cards {
            let target_cx = clamp_morph_center(cursor_x_log, mon_w_log);
            self.morph_x.set_target(target_cx);
        }

        // Compute zone hit rects at current morph_x and test cursor
        let cx = clamp_morph_center(self.morph_x.value, mon_w_log);
        let bx = cx - BAR_W_LOG * 0.5;
        let by = TOPBAR_H_LOGICAL;
        self.rebuild_zone_hits(bx, by);

        self.hovered_zone = if self.expanded && self.reveal.value > 0.25 {
            self.zone_hits
                .iter()
                .find(|z| z.contains(cursor_x_log, cursor_y_log))
                .map(|z| z.mode)
        } else {
            None
        };

        if let Some(zone) = self.hovered_zone {
            let [rx, ry, rw, rh] = Win32Shell::snap_zone_rect(zone, metrics, 0);
            let lx = (rx - metrics.mon_x) as f32 / scale;
            let ly = (ry - metrics.mon_y) as f32 / scale;
            let lw = rw as f32 / scale;
            let lh = rh as f32 / scale;
            if !self.ghost_seeded {
                self.ghost_x.snap_to(lx);
                self.ghost_y.snap_to(ly);
                self.ghost_w.snap_to(lw);
                self.ghost_h.snap_to(lh);
                self.ghost_seeded = true;
            }
            self.ghost_x.set_target(lx);
            self.ghost_y.set_target(ly);
            self.ghost_w.set_target(lw);
            self.ghost_h.set_target(lh);
            self.ghost_alpha.set_target(1.0);
        } else {
            self.ghost_alpha.set_target(0.0);
        }

        prev_exp != self.expanded || prev_zone != self.hovered_zone || self.is_animating()
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let mut moved = false;
        moved |= self.reveal.step(dt);
        moved |= self.morph_x.step(dt);
        moved |= self.ghost_alpha.step(dt);
        moved |= self.ghost_x.step(dt);
        moved |= self.ghost_y.step(dt);
        moved |= self.ghost_w.step(dt);
        moved |= self.ghost_h.step(dt);
        moved
    }

    pub fn is_animating(&self) -> bool {
        !self.reveal.is_settled()
            || !self.morph_x.is_settled()
            || !self.ghost_alpha.is_settled()
            || !self.ghost_x.is_settled()
            || !self.ghost_y.is_settled()
            || !self.ghost_w.is_settled()
            || !self.ghost_h.is_settled()
    }

    pub fn should_be_visible(&self) -> bool {
        self.active_drag_hwnd != 0 && (self.expanded || self.reveal.value > 0.01 || self.ghost_alpha.value > 0.01)
    }

    /// Returns the horizontal `[x0_log, x1_log]` opening along `y = TOPBAR_H_LOGICAL` where the
    /// seamless concave liquid droplet merges with the Top Bar (so TopBar skips its 1px bottom
    /// hairline across this exact span with ZERO horizontal seam!).
    pub fn active_top_notch_span(&self, mon_w_log: f32) -> Option<[f32; 2]> {
        if !self.should_be_visible() {
            return None;
        }
        let rev = self.reveal.value.clamp(0.0, 1.0);
        if rev <= 0.01 {
            return None;
        }
        let cx = clamp_morph_center(self.morph_x.value, mon_w_log);
        let cur_w = BAR_W_LOG * (0.56 + 0.44 * rev);
        let r_neck = (22.0 * rev).min(cur_w * 0.25);
        let bx = cx - cur_w * 0.5;
        Some([bx - r_neck, bx + cur_w + r_neck])
    }

    pub fn finish_drag(&mut self) -> (isize, Option<WindowSnapMode>) {
        let hwnd = self.active_drag_hwnd;
        let zone = self.hovered_zone;
        self.active_drag_hwnd = 0;
        self.expanded = false;
        self.hovered_zone = None;
        self.reveal.snap_to(0.0);
        self.ghost_alpha.snap_to(0.0);
        (hwnd, zone)
    }

    fn rebuild_zone_hits(&mut self, bar_x: f32, bar_y: f32) {
        self.zone_hits.clear();
        let pad_x = 14.0f32;
        let top_y = bar_y + 26.0;
        let card_w = 86.0f32;
        let card_h = 48.0f32;
        let card_gap = 9.5f32;
        let inner = 4.0f32;
        let g = 3.0f32;

        // Group 0: 50 / 50 Split
        let gx0 = bar_x + pad_x;
        let iw = card_w - inner * 2.0;
        let ih = card_h - inner * 2.0;
        let half_w = (iw - g) * 0.5;
        self.zone_hits.push(SnapZoneHit { x: gx0 + inner, y: top_y + inner, w: half_w, h: ih, mode: WindowSnapMode::LeftHalf });
        self.zone_hits.push(SnapZoneHit { x: gx0 + inner + half_w + g, y: top_y + inner, w: half_w, h: ih, mode: WindowSnapMode::RightHalf });

        // Group 1: 65 / 35 Primary Split
        let gx1 = gx0 + card_w + card_gap;
        let w65 = (iw - g) * 0.64;
        let w35 = iw - g - w65;
        self.zone_hits.push(SnapZoneHit { x: gx1 + inner, y: top_y + inner, w: w65, h: ih, mode: WindowSnapMode::Left65 });
        self.zone_hits.push(SnapZoneHit { x: gx1 + inner + w65 + g, y: top_y + inner, w: w35, h: ih, mode: WindowSnapMode::Right35 });

        // Group 2: 3-Column Thirds
        let gx2 = gx1 + card_w + card_gap;
        let tw = (iw - g * 2.0) / 3.0;
        self.zone_hits.push(SnapZoneHit { x: gx2 + inner, y: top_y + inner, w: tw, h: ih, mode: WindowSnapMode::ThirdLeft });
        self.zone_hits.push(SnapZoneHit { x: gx2 + inner + tw + g, y: top_y + inner, w: tw, h: ih, mode: WindowSnapMode::ThirdCenter });
        self.zone_hits.push(SnapZoneHit { x: gx2 + inner + (tw + g) * 2.0, y: top_y + inner, w: tw, h: ih, mode: WindowSnapMode::ThirdRight });

        // Group 3: 4 Quadrants
        let gx3 = gx2 + card_w + card_gap;
        let hh = (ih - g) * 0.5;
        self.zone_hits.push(SnapZoneHit { x: gx3 + inner, y: top_y + inner, w: half_w, h: hh, mode: WindowSnapMode::TopLeft });
        self.zone_hits.push(SnapZoneHit { x: gx3 + inner + half_w + g, y: top_y + inner, w: half_w, h: hh, mode: WindowSnapMode::TopRight });
        self.zone_hits.push(SnapZoneHit { x: gx3 + inner, y: top_y + inner + hh + g, w: half_w, h: hh, mode: WindowSnapMode::BottomLeft });
        self.zone_hits.push(SnapZoneHit { x: gx3 + inner + half_w + g, y: top_y + inner + hh + g, w: half_w, h: hh, mode: WindowSnapMode::BottomRight });

        // Group 4: Full Maximize + Center 75%
        let gx4 = gx3 + card_w + card_gap;
        let top_h = (ih - g) * 0.58;
        let bot_h = ih - g - top_h;
        self.zone_hits.push(SnapZoneHit { x: gx4 + inner, y: top_y + inner, w: iw, h: top_h, mode: WindowSnapMode::Maximize });
        self.zone_hits.push(SnapZoneHit { x: gx4 + inner, y: top_y + inner + top_h + g, w: iw, h: bot_h, mode: WindowSnapMode::Center75 });
    }

    pub fn build_scene(
        &mut self,
        mon_w_log: f32,
        mon_h_log: f32,
        scale: f32,
        settings: &UserSettings,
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

        let s = scale;
        // Strictly match the Top Bar's exact active theme & glass material (1B seamless liquid drop!)
        let pal = settings.palette();
        let glass_mix = settings.topbar_glass_mix();
        let rev = self.reveal.value.clamp(0.0, 1.0);
        let ga = self.ghost_alpha.value.clamp(0.0, 1.0);

        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.win_anim = [1.0, 1.0, 0.0, 0.0];
        scene.win_rect_norm = [0.0, 0.0, 1.0, 1.0];
        scene.glass_mode = if glass_mix > 0.005 { 1 } else { 0 };
        scene.glass_mix = glass_mix;
        scene.clear_color = if dcomp_active {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.0056, 0.0056, 0.0070, 1.0]
        };

        if !dcomp_active {
            scene.quads.push(UiQuad::backdrop_preview(mon_w_log * s, mon_h_log * s));
        }

        // Pre-compute liquid droplet bounds so Ghost Preview clips cleanly OUTSIDE the droplet
        // (leaving pure transparent `(0,0,0,0)` behind the droplet so DirectComposition composites
        // our translucent TopBar-matched liquid notch identically to the TopBar!).
        let cx = clamp_morph_center(self.morph_x.value, mon_w_log);
        let cur_w = BAR_W_LOG * (0.56 + 0.44 * rev);
        let cur_h = BAR_H_LOG * rev;
        let bx = cx - cur_w * 0.5;
        let by = TOPBAR_H_LOGICAL;
        let r_neck = (22.0 * rev).min(cur_w * 0.25);
        let r_bot = 20.0 * rev;

        // 1. Live Ghost Preview Frame (smoothly springs between layout zones, clipped outside droplet!)
        if ga > 0.01 && self.ghost_w.value > 16.0 && self.ghost_h.value > 16.0 {
            let gx = self.ghost_x.value;
            let gy = self.ghost_y.value;
            let gw = self.ghost_w.value;
            let gh = self.ghost_h.value;
            let ghost_quad = UiQuad::squircle(
                gx * s,
                gy * s,
                gw * s,
                gh * s,
                14.0 * s,
                srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.26 * ga),
                srgb_rgba(0xF4, 0xF4, 0xF5, 0.44 * ga),
                1.25 * s,
                0.0,
            );
            if rev > 0.01 {
                let mon_w_px = mon_w_log * s;
                let mon_h_px = mon_h_log * s;
                let nx0 = (bx - r_neck * 0.65).max(0.0) * s;
                let nx1 = (bx + cur_w + r_neck * 0.65).min(mon_w_log) * s;
                let ny1 = (by + cur_h) * s;
                // Left of droplet
                if nx0 > 0.5 {
                    scene.quads.push(ghost_quad.with_clip([0.0, 0.0, nx0, mon_h_px]));
                }
                // Right of droplet
                if nx1 < mon_w_px - 0.5 {
                    scene.quads.push(ghost_quad.with_clip([nx1, 0.0, mon_w_px, mon_h_px]));
                }
                // Directly below droplet
                if ny1 < mon_h_px - 0.5 && nx1 > nx0 {
                    scene.quads.push(ghost_quad.with_clip([nx0, ny1, nx1, mon_h_px]));
                }
            } else {
                scene.quads.push(ghost_quad);
            }
            if let Some(zone) = self.hovered_zone {
                let lbl = zone.label();
                let pw = (lbl.len() as f32 * 7.2 + 24.0).clamp(84.0, 160.0);
                let ph = 28.0f32;
                let px = gx + (gw - pw) * 0.5;
                let py = gy + (gh - ph) * 0.5;
                scene.quads.push(UiQuad::flat_glass_panel(
                    px * s,
                    py * s,
                    pw * s,
                    ph * s,
                    9.0 * s,
                    srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 0.94 * ga),
                    srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 0.90 * ga),
                    1.0 * s,
                    if glass_mix > 0.005 { 1.0 } else { 0.0 },
                ));
                let ta = (ga * 255.0).round().clamp(0.0, 255.0) as u8;
                scene.texts.push(
                    UiTextRun::single_line(
                        lbl.to_owned(),
                        px * s,
                        (py + 6.5) * s,
                        pw * s,
                        12.0 * s,
                        15.0 * s,
                        [TEXT_PRIMARY[0], TEXT_PRIMARY[1], TEXT_PRIMARY[2], ta],
                    )
                    .bold()
                    .centered(),
                );
            }
        }

        // 2. TopBar-Attached Seamless Concave-Shoulder Liquid Droplet (`kind = 47`)
        //    Uses the EXACT TopBar surface color, glass formula, and 1px hairline border so
        //    the droplet melts smoothly out of the TopBar with ZERO color delta and ZERO seam!
        if rev <= 0.01 {
            return;
        }
        let drop_bdr = if glass_mix > 0.12 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.10 * rev)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.90 * rev)
        };
        let glass_flag = if glass_mix > 0.005 { 1.0 } else { 0.0 };

        scene.quads.push(UiQuad::topbar_liquid_notch(
            (bx - r_neck) * s,
            by * s,
            (cur_w + r_neck * 2.0) * s,
            cur_h * s,
            r_bot * s,
            r_neck * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0 * rev),
            drop_bdr,
            glass_flag,
        ));

        if rev < 0.55 {
            return;
        }
        let content_a = ((rev - 0.55) / 0.45).clamp(0.0, 1.0);
        let full_bx = cx - BAR_W_LOG * 0.5;
        self.rebuild_zone_hits(full_bx, by);

        // Header line inside Morph Bar
        let ta_pri = (content_a * 255.0).round().clamp(0.0, 255.0) as u8;
        let ta_sec = (content_a * 225.0).round().clamp(0.0, 255.0) as u8;
        let header_lbl = self
            .hovered_zone
            .map(|z| format!("Drop to Snap · {}", z.label()))
            .unwrap_or_else(|| "Snap Layouts".to_owned());
        scene.texts.push(
            UiTextRun::single_line(
                header_lbl,
                (full_bx + 16.0) * s,
                (by + 6.5) * s,
                260.0 * s,
                11.5 * s,
                15.0 * s,
                [TEXT_PRIMARY[0], TEXT_PRIMARY[1], TEXT_PRIMARY[2], ta_pri],
            )
            .bold(),
        );
        scene.texts.push(
            UiTextRun::single_line(
                "Release to place".to_owned(),
                (full_bx + BAR_W_LOG - 136.0) * s,
                (by + 6.5) * s,
                120.0 * s,
                11.0 * s,
                15.0 * s,
                [TEXT_SECONDARY[0], TEXT_SECONDARY[1], TEXT_SECONDARY[2], ta_sec],
            )
            .right(),
        );

        // 5 Miniature Screen Layout Group Containers
        let pad_x = 14.0f32;
        let top_y = by + 26.0;
        let card_w = 86.0f32;
        let card_h = 48.0f32;
        let card_gap = 9.5f32;
        for i in 0..5 {
            let gx = full_bx + pad_x + i as f32 * (card_w + card_gap);
            scene.quads.push(UiQuad::squircle(
                gx * s,
                top_y * s,
                card_w * s,
                card_h * s,
                8.0 * s,
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], 0.92 * content_a),
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.85 * content_a),
                1.0 * s,
                0.0,
            ));
        }

        // Individual hoverable sub-zones inside each layout group
        for z in &self.zone_hits {
            let is_hov = self.hovered_zone == Some(z.mode);
            let fill = if is_hov {
                srgb_rgba(0xF4, 0xF4, 0xF5, 0.24 * content_a)
            } else {
                srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.95 * content_a)
            };
            let bdr = if is_hov {
                srgb_rgba(0xF4, 0xF4, 0xF5, 0.85 * content_a)
            } else {
                srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 0.65 * content_a)
            };
            scene.quads.push(UiQuad::squircle(
                z.x * s,
                z.y * s,
                z.w * s,
                z.h * s,
                4.5 * s,
                fill,
                bdr,
                1.0 * s,
                0.0,
            ));
        }
    }
}

#[inline]
fn clamp_morph_center(cursor_x: f32, mon_w_log: f32) -> f32 {
    let half = BAR_W_LOG * 0.5 + 30.0;
    if mon_w_log <= half * 2.0 {
        mon_w_log * 0.5
    } else {
        cursor_x.clamp(half, mon_w_log - half)
    }
}

// ============================================================================
// ZLY SNAP ASSIST (Quick Second-Window Picker in the Remaining Empty Zone!)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapAssistAction {
    PickWindow(isize),
    Dismiss,
}

pub type SnapAssistHit = HitBox<SnapAssistAction>;

pub struct SnapAssistState {
    pub target_zone: WindowSnapMode,
    pub apps: Vec<RunningAppInfo>,
    pub width_log: f32,
    pub height_log: f32,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hits: Vec<SnapAssistHit>,
    /// Physical client rects for live DWM thumbnails when `MissionControlStyle::LivePreview` is active.
    pub live_thumb_placements: Vec<LiveThumbPlacement>,
    pub live_thumb_ok: Vec<isize>,
}

impl SnapAssistState {
    pub fn new() -> Self {
        Self {
            target_zone: WindowSnapMode::RightHalf,
            apps: Vec::new(),
            width_log: 520.0,
            height_log: 380.0,
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hits: Vec::with_capacity(16),
            live_thumb_placements: Vec::with_capacity(8),
            live_thumb_ok: Vec::with_capacity(8),
        }
    }

    pub fn open_for(
        &mut self,
        target_zone: WindowSnapMode,
        apps: Vec<RunningAppInfo>,
        w_log: f32,
        h_log: f32,
    ) {
        self.target_zone = target_zone;
        self.apps = apps;
        self.width_log = w_log;
        self.height_log = h_log;
        self.hovered = false;
        self.live_thumb_ok.clear();
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<SnapAssistAction> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action)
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
        self.live_thumb_placements.clear();

        let s = scale;
        let pal = settings.popover_palette();
        let glass_mix = settings.popover_glass_mix();
        let w = self.width_log;
        let h = self.height_log;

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
            scene.quads.push(UiQuad::backdrop_preview(w * s, h * s));
        }

        let pad = 12.0f32;
        let px = pad;
        let py = pad;
        let pw = (w - pad * 2.0).max(160.0);
        let ph = (h - pad * 2.0).max(120.0);

        // Main calm Neutral Carbon / Liquid Glass Snap Assist shell
        scene.quads.push(UiQuad::flat_glass_panel(
            px * s,
            py * s,
            pw * s,
            ph * s,
            16.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 0.96),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            1.0 * s,
            if glass_mix > 0.005 { 1.0 } else { 0.0 },
        ));

        // Header
        scene.texts.push(
            UiTextRun::single_line(
                format!("Fill {}", self.target_zone.label()),
                (px + 18.0) * s,
                (py + 14.0) * s,
                (pw - 90.0) * s,
                13.5 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );
        scene.texts.push(
            UiTextRun::single_line(
                "Click a window to pair".to_owned(),
                (px + 18.0) * s,
                (py + 33.0) * s,
                (pw - 90.0) * s,
                11.5 * s,
                15.0 * s,
                TEXT_SECONDARY,
            ),
        );

        // Close button (`×`)
        let close_r = SnapAssistHit {
            x: px + pw - 36.0,
            y: py + 12.0,
            w: 24.0,
            h: 24.0,
            action: SnapAssistAction::Dismiss,
        };
        let c_hov = self.hovered && close_r.contains(self.cursor_log[0], self.cursor_log[1]);
        if c_hov {
            scene.quads.push(UiQuad::squircle(
                close_r.x * s,
                close_r.y * s,
                close_r.w * s,
                close_r.h * s,
                6.0 * s,
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 1.0),
                srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0),
                1.0 * s,
                0.0,
            ));
        }
        scene.quads.push(UiQuad::glyph(
            (close_r.x + 7.0) * s,
            (close_r.y + 7.0) * s,
            10.0 * s,
            8,
            if c_hov {
                srgb_rgba(0xF4, 0xF4, 0xF5, 1.0)
            } else {
                srgb_rgba(0x84, 0x84, 0x8E, 1.0)
            },
        ));
        self.hits.push(close_r);

        // Divider
        scene.quads.push(UiQuad::squircle(
            (px + 16.0) * s,
            (py + 56.0) * s,
            (pw - 32.0) * s,
            1.0 * s,
            0.0,
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.90),
            [0.0; 4],
            0.0,
            0.0,
        ));

        let shown = self.apps.len().min(6);
        if shown == 0 {
            scene.texts.push(
                UiTextRun::single_line(
                    "No other open windows".to_owned(),
                    px * s,
                    (py + ph * 0.5) * s,
                    pw * s,
                    12.5 * s,
                    16.0 * s,
                    TEXT_SECONDARY,
                )
                .centered(),
            );
            return;
        }

        let live_mode = settings.mission_control_style == MissionControlStyle::LivePreview;
        let gx = px + 16.0;
        let gy = py + 68.0;
        let gw = pw - 32.0;
        let gh = (ph - 84.0).max(80.0);
        let cols: usize = if gw >= 420.0 && shown > 1 { 2 } else { 1 };
        let rows: usize = (shown + cols - 1) / cols;
        let gap = 10.0f32;
        let card_w = (gw - gap * (cols.saturating_sub(1) as f32)) / cols as f32;
        let card_h = if live_mode {
            ((gh - gap * (rows.saturating_sub(1) as f32)) / rows as f32).clamp(112.0, 188.0)
        } else {
            58.0f32.min((gh - gap * (rows.saturating_sub(1) as f32)) / rows as f32)
        };

        for (i, app) in self.apps.iter().take(shown).enumerate() {
            let col = i % cols;
            let row = i / cols;
            let cx = gx + col as f32 * (card_w + gap);
            let cy = gy + row as f32 * (card_h + gap);
            let hit = SnapAssistHit {
                x: cx,
                y: cy,
                w: card_w,
                h: card_h,
                action: SnapAssistAction::PickWindow(app.hwnd),
            };
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            scene.quads.push(UiQuad::squircle(
                cx * s,
                cy * s,
                card_w * s,
                card_h * s,
                11.0 * s,
                if hov {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.96)
                } else {
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], 0.92)
                },
                if hov {
                    srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
                } else {
                    srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.90)
                },
                1.0 * s,
                0.0,
            ));

            if live_mode {
                let foot_h = 30.0f32;
                let pv_x = cx + 6.0;
                let pv_y = cy + 6.0;
                let pv_w = (card_w - 12.0).max(20.0);
                let pv_h = (card_h - foot_h - 10.0).max(24.0);

                // Recessed preview viewport well (DWM live thumbnail renders cleanly inside!)
                scene.quads.push(UiQuad::squircle(
                    pv_x * s,
                    pv_y * s,
                    pv_w * s,
                    pv_h * s,
                    7.0 * s,
                    srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.96),
                    srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.65),
                    1.0 * s,
                    0.0,
                ));

                if !app.is_minimized {
                    self.live_thumb_placements.push(LiveThumbPlacement {
                        src_hwnd: app.hwnd,
                        dest_rect: [
                            ((pv_x + 2.0) * s).round() as i32,
                            ((pv_y + 2.0) * s).round() as i32,
                            ((pv_x + pv_w - 2.0) * s).round() as i32,
                            ((pv_y + pv_h - 2.0) * s).round() as i32,
                        ],
                        opacity: (anim_opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
                    });
                }

                // Fallback centered icon for minimized windows (or when DWM thumbnail isn't ready yet)
                if app.is_minimized || !self.live_thumb_ok.contains(&app.hwnd) {
                    let isz = 38.0f32.min(pv_h - 16.0);
                    let ix = pv_x + (pv_w - isz) * 0.5;
                    let iy = pv_y + (pv_h - isz) * 0.5;
                    if let Some(slot) = renderer.get_icon(&app.icon_key) {
                        scene.icon_sprites.push(UiSprite {
                            rect: [ix * s, iy * s, isz * s, isz * s],
                            uv_rect: slot.uv_rect,
                            clip_rect: FULL_CLIP,
                            params: [8.0 * s, 1.0, 0.0, 0.0],
                        });
                    } else {
                        icon_loader.request_icon(&app.icon_key);
                    }
                }

                // Compact footer strip below preview
                let fy = cy + card_h - foot_h + 4.0;
                if let Some(slot) = renderer.get_icon(&app.icon_key) {
                    scene.icon_sprites.push(UiSprite {
                        rect: [(cx + 8.0) * s, fy * s, 18.0 * s, 18.0 * s],
                        uv_rect: slot.uv_rect,
                        clip_rect: FULL_CLIP,
                        params: [4.0 * s, 1.0, 0.0, 0.0],
                    });
                } else {
                    icon_loader.request_icon(&app.icon_key);
                }
                scene.texts.push(
                    UiTextRun::single_line(
                        app.app_name.clone(),
                        (cx + 32.0) * s,
                        (fy + 1.5) * s,
                        (card_w - 42.0) * s,
                        12.0 * s,
                        15.0 * s,
                        TEXT_PRIMARY,
                    )
                    .bold(),
                );
            } else {
                // Clean Icon Cards layout
                let isz = 34.0f32;
                let ix = cx + 12.0;
                let iy = cy + (card_h - isz) * 0.5;
                if let Some(slot) = renderer.get_icon(&app.icon_key) {
                    scene.icon_sprites.push(UiSprite {
                        rect: [ix * s, iy * s, isz * s, isz * s],
                        uv_rect: slot.uv_rect,
                        clip_rect: FULL_CLIP,
                        params: [8.0 * s, 1.0, 0.0, 0.0],
                    });
                } else {
                    icon_loader.request_icon(&app.icon_key);
                }
                scene.texts.push(
                    UiTextRun::single_line(
                        app.app_name.clone(),
                        (cx + 56.0) * s,
                        (cy + 11.0) * s,
                        (card_w - 68.0) * s,
                        12.5 * s,
                        16.0 * s,
                        TEXT_PRIMARY,
                    )
                    .bold(),
                );
                scene.texts.push(
                    UiTextRun::single_line(
                        app.title.clone(),
                        (cx + 56.0) * s,
                        (cy + 30.0) * s,
                        (card_w - 68.0) * s,
                        11.5 * s,
                        15.0 * s,
                        TEXT_SECONDARY,
                    ),
                );
            }

            self.hits.push(hit);
        }
    }
}
