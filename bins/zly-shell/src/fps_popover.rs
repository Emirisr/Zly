//! Pure Ring-3 Real-Time FPS, 1% Low, 0.1% Low, Frame-Time & Stutter Telemetry Popover (`376 x 456` logical px).
//!
//! Powered by official Windows `DwmGetCompositionTimingInfo` (0% anti-cheat risk, ZERO DLL injection!)
//! combined with live NVML GPU/CPU & Network Ping/Stutter telemetry.
//! Every single section (`show_fps_lows`, `show_fps_graph`, `show_fps_stutters`, `show_fps_usage_strip`)
//! is individually toggleable in Zly Settings -> Modules -> FPS & Frame Telemetry!

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::{FpsTelemetry, GpuTelemetry, PingTelemetry, SystemHealthMetrics};

use crate::health_popover::fmt_rate;
use crate::storage::UserSettings;

pub const FPS_W_LOGICAL: f32 = 376.0;
pub const FPS_H_LOGICAL: f32 = 456.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FpsAction {
    ResetCounters,
    OpenConfigure,
}

#[derive(Debug, Clone, Copy)]
pub struct FpsHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: FpsAction,
}

impl FpsHit {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct FpsPopoverState {
    pub fps: FpsTelemetry,
    pub health: SystemHealthMetrics,
    pub gpu: GpuTelemetry,
    pub ping: PingTelemetry,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hits: Vec<FpsHit>,
}

impl FpsPopoverState {
    pub fn new() -> Self {
        Self {
            fps: FpsTelemetry::default(),
            health: SystemHealthMetrics::default(),
            gpu: GpuTelemetry::default(),
            ping: PingTelemetry::default(),
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hits: Vec::with_capacity(4),
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<FpsAction> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action)
    }

    pub fn preferred_height_log(&self, settings: &UserSettings) -> f32 {
        let mut h: f32 = 44.0 + 68.0; // Header + Hero FPS row
        if settings.show_fps_graph { h += 102.0; }
        if settings.show_fps_stutters { h += 64.0; }
        if settings.show_fps_usage_strip { h += 72.0; }
        if settings.show_fps_footer { h += 36.0; }
        (h + 10.0).max(120.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_scene(
        &mut self,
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

        let s = scale;
        let total_h = self.preferred_height_log(settings);
        let w = FPS_W_LOGICAL * s;
        let h = total_h * s;
        let mix = settings.popover_glass_mix();
        let pal = settings.palette();
        let card_a = 1.0 - mix * 0.56;
        let bdr = if mix > 0.12 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.14)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
        };

        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.cursor_px = [self.cursor_log[0] * s, self.cursor_log[1] * s];
        scene.win_anim = [anim_scale, anim_opacity, 0.0, 0.0];
        scene.win_rect_norm = win_rect_norm;
        scene.glass_mode = if mix > 0.005 { 1 } else { 0 };
        scene.glass_mix = mix;
        scene.clear_color = if dcomp_active {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.0056, 0.0056, 0.0070, 1.0]
        };

        if !dcomp_active {
            scene.quads.push(UiQuad::backdrop_preview(w, h));
        }

        scene.quads.push(UiQuad::squircle(
            0.0,
            0.0,
            w,
            h,
            14.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            1.0 * s,
            if mix > 0.005 { 1.0 } else { 0.0 },
        ));

        let px = 14.0;
        let inner_w = FPS_W_LOGICAL - px * 2.0;

        // Header
        scene.quads.push(UiQuad::glyph(
            px * s,
            16.5 * s,
            14.0 * s,
            36,
            srgb_rgba(0xF4, 0xF4, 0xF5, 0.92),
        ));
        scene.texts.push(UiTextRun::single_line(
            "FPS & Frame Telemetry".to_owned(),
            (px + 20.0) * s,
            14.0 * s,
            210.0 * s,
            14.0 * s,
            19.0 * s,
            TEXT_PRIMARY,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                format!("{:.0} Hz", self.fps.refresh_hz),
                (FPS_W_LOGICAL - px - 74.0) * s,
                16.0 * s,
                74.0 * s,
                11.5 * s,
                15.0 * s,
                TEXT_SECONDARY,
            )
            .right(),
        );

        let mut y = 44.0;

        // 1. Hero FPS + Frame Time + 1% Low + 0.1% Low Cards
        let cols = if settings.show_fps_lows { 4 } else { 2 };
        let gap = 7.0;
        let cw = (inner_w - gap * (cols - 1) as f32) / cols as f32;
        let ch = 58.0;

        let fps_val = if self.fps.fps_avg > 0.5 {
            format!("{:.0}", self.fps.fps_avg)
        } else {
            "--".to_owned()
        };
        let ft_val = if self.fps.frame_time_ms > 0.1 {
            format!("{:.1} ms", self.fps.frame_time_ms)
        } else {
            "--".to_owned()
        };
        let low1_val = if self.fps.fps_1_low > 0.5 {
            format!("{:.0}", self.fps.fps_1_low)
        } else {
            "--".to_owned()
        };
        let low01_val = if self.fps.fps_01_low > 0.5 {
            format!("{:.0}", self.fps.fps_01_low)
        } else {
            "--".to_owned()
        };

        let metrics_cards: Vec<(&str, String)> = if settings.show_fps_lows {
            vec![
                ("AVG FPS", fps_val),
                ("1% LOW", low1_val),
                ("0.1% LOW", low01_val),
                ("FRAME", ft_val),
            ]
        } else {
            vec![("AVG FPS", fps_val), ("FRAME TIME", ft_val)]
        };

        for (i, (lbl, val)) in metrics_cards.into_iter().enumerate() {
            let cx = px + i as f32 * (cw + gap);
            scene.quads.push(UiQuad::squircle(
                cx * s,
                y * s,
                cw * s,
                ch * s,
                8.0 * s,
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                bdr,
                1.0 * s,
                0.0,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    lbl.to_owned(),
                    (cx + 4.0) * s,
                    (y + 9.0) * s,
                    (cw - 8.0) * s,
                    9.5 * s,
                    13.0 * s,
                    TEXT_SECONDARY,
                )
                .centered(),
            );
            scene.texts.push(
                UiTextRun::single_line(
                    val,
                    (cx + 4.0) * s,
                    (y + 27.0) * s,
                    (cw - 8.0) * s,
                    15.5 * s,
                    20.0 * s,
                    TEXT_PRIMARY,
                )
                .centered(),
            );
        }
        y += ch + 10.0;

        // 2. Real-Time Frame-Time Sparkline Graph (48 samples!)
        if settings.show_fps_graph {
            let gh = 92.0;
            scene.quads.push(UiQuad::squircle(
                px * s,
                y * s,
                inner_w * s,
                gh * s,
                9.0 * s,
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                bdr,
                1.0 * s,
                0.0,
            ));
            scene.texts.push(UiTextRun::single_line(
                "FRAME TIME GRAPH (MS)".to_owned(),
                (px + 11.0) * s,
                (y + 8.0) * s,
                180.0 * s,
                10.0 * s,
                13.0 * s,
                TEXT_SECONDARY,
            ));
            let target_ft = (1000.0 / self.fps.refresh_hz.max(30.0)).clamp(2.0, 33.3);
            scene.texts.push(
                UiTextRun::single_line(
                    format!("Target {:.1} ms", target_ft),
                    (px + inner_w - 110.0) * s,
                    (y + 8.0) * s,
                    99.0 * s,
                    10.0 * s,
                    13.0 * s,
                    TEXT_SECONDARY,
                )
                .right(),
            );

            // Recessed chart well
            let bx = px + 10.0;
            let by = y + 26.0;
            let bw = inner_w - 20.0;
            let bh = gh - 34.0;
            scene.quads.push(UiQuad::squircle(
                bx * s,
                by * s,
                bw * s,
                bh * s,
                6.0 * s,
                srgb_rgba(0x09, 0x09, 0x0B, 0.88),
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.06),
                1.0 * s,
                0.0,
            ));

            let max_ft = (target_ft * 2.6).max(20.0);
            let samples = &self.fps.sparkline_ms;
            let n_bars = 48usize;
            let slot_w = (bw - 8.0) / n_bars as f32;
            let bar_w = (slot_w - 1.5).max(2.0);
            let start_off = n_bars.saturating_sub(samples.len());
            for (idx, &ft) in samples.iter().take(n_bars).enumerate() {
                let frac = (ft / max_ft).clamp(0.08, 1.0);
                let h_px = (bh - 6.0) * frac;
                let x_px = bx + 4.0 + (start_off + idx) as f32 * slot_w;
                let y_px = by + bh - 3.0 - h_px;
                let col = if ft > target_ft * 1.85 {
                    srgb_rgba(0xF8, 0x71, 0x71, 0.92) // Real frame stutter spike
                } else if ft > target_ft * 1.35 {
                    srgb_rgba(0xF5, 0xA9, 0x62, 0.88) // Minor frame hitch
                } else {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.82)
                };
                scene.quads.push(UiQuad::squircle(
                    x_px * s,
                    y_px * s,
                    bar_w * s,
                    h_px * s,
                    2.0 * s,
                    col,
                    [0.0; 4],
                    0.0,
                    0.0,
                ));
            }
            y += gh + 10.0;
        }

        // 3. Stutters, Dropped Frames & Network Spikes Row
        if settings.show_fps_stutters {
            let sw = (inner_w - 8.0) * 0.5;
            let sh = 54.0;
            // Left: Frame Stutters & Dropped
            scene.quads.push(UiQuad::squircle(
                px * s,
                y * s,
                sw * s,
                sh * s,
                8.0 * s,
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                bdr,
                1.0 * s,
                0.0,
            ));
            scene.texts.push(UiTextRun::single_line(
                "Frame Stutters / Drops".to_owned(),
                (px + 10.0) * s,
                (y + 8.0) * s,
                (sw - 18.0) * s,
                10.5 * s,
                14.0 * s,
                TEXT_SECONDARY,
            ));
            scene.texts.push(UiTextRun::single_line(
                format!("{} stutters · {} drop", self.fps.stutters_count, self.fps.dropped_frames),
                (px + 10.0) * s,
                (y + 27.0) * s,
                (sw - 18.0) * s,
                12.5 * s,
                17.0 * s,
                TEXT_PRIMARY,
            ));

            // Right: Ping Spikes & Packet Loss
            let rx = px + sw + 8.0;
            scene.quads.push(UiQuad::squircle(
                rx * s,
                y * s,
                sw * s,
                sh * s,
                8.0 * s,
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                bdr,
                1.0 * s,
                0.0,
            ));
            scene.texts.push(UiTextRun::single_line(
                "Ping Spikes / Loss".to_owned(),
                (rx + 10.0) * s,
                (y + 8.0) * s,
                (sw - 18.0) * s,
                10.5 * s,
                14.0 * s,
                TEXT_SECONDARY,
            ));
            scene.texts.push(UiTextRun::single_line(
                format!(
                    "{} spikes · {:.1}% loss",
                    self.ping.stutter_spikes, self.ping.packet_loss_pct
                ),
                (rx + 10.0) * s,
                (y + 27.0) * s,
                (sw - 18.0) * s,
                12.5 * s,
                17.0 * s,
                TEXT_PRIMARY,
            ));
            y += sh + 10.0;
        }

        // 4. Compact Hardware & Network Usage Strip (CPU / GPU / Ping / Speed)
        if settings.show_fps_usage_strip {
            let uh = 62.0;
            scene.quads.push(UiQuad::squircle(
                px * s,
                y * s,
                inner_w * s,
                uh * s,
                8.0 * s,
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                bdr,
                1.0 * s,
                0.0,
            ));
            let gpu_str = if self.gpu.available {
                format!("{}%", self.gpu.util_percent)
            } else {
                "--".to_owned()
            };
            let ping_str = self
                .ping
                .ping_ms
                .map(|p| format!("{p} ms"))
                .unwrap_or_else(|| "--".to_owned());
            let top_line = format!(
                "CPU {}%   ·   GPU {}   ·   RAM {}%   ·   Ping {}",
                self.health.cpu_percent, gpu_str, self.health.ram_percent, ping_str
            );
            scene.texts.push(UiTextRun::single_line(
                top_line,
                (px + 12.0) * s,
                (y + 11.0) * s,
                (inner_w - 24.0) * s,
                12.0 * s,
                16.0 * s,
                TEXT_PRIMARY,
            ));
            let net_line = format!(
                "Net  ↓ {}   ↑ {}   ·   VRAM {:.1}/{:.0} GB",
                fmt_rate(self.health.net_down_kbps),
                fmt_rate(self.health.net_up_kbps),
                self.gpu.vram_used_gb,
                self.gpu.vram_total_gb
            );
            scene.texts.push(UiTextRun::single_line(
                net_line,
                (px + 12.0) * s,
                (y + 34.0) * s,
                (inner_w - 24.0) * s,
                11.0 * s,
                15.0 * s,
                TEXT_SECONDARY,
            ));
            y += uh + 10.0;
        }

        // Optional Footer Actions (toggleable in Settings -> ZERO dead gap!)
        if settings.show_fps_footer {
            let btn_y = y + 2.0;
            let btn_w = (inner_w - 8.0) * 0.5;
            let btn_h = 30.0;
            for (i, (label, action)) in [
                ("Reset 1% / 0.1%", FpsAction::ResetCounters),
                ("Configure Module", FpsAction::OpenConfigure),
            ]
            .into_iter()
            .enumerate()
            {
                let bx = px + i as f32 * (btn_w + 8.0);
                let hr = FpsHit {
                    x: bx,
                    y: btn_y,
                    w: btn_w,
                    h: btn_h,
                    action,
                };
                let hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
                scene.quads.push(UiQuad::squircle(
                    bx * s,
                    btn_y * s,
                    btn_w * s,
                    btn_h * s,
                    6.0 * s,
                    if hov {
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
                        label.to_owned(),
                        bx * s,
                        (btn_y + 7.0) * s,
                        btn_w * s,
                        12.0 * s,
                        16.0 * s,
                        TEXT_PRIMARY,
                    )
                    .centered(),
                );
                self.hits.push(hr);
            }
        }
    }
}
