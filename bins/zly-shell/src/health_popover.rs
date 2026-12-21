//! Pure Modular Hardware System Monitor Popover (`356 x 418` logical px).
//!
//! ZERO DUPLICATION: Strictly hardware telemetry ONLY (no Network, no Keep Screen Awake,
//! no Screenshot, no Terminal, no Windows Settings — each of those is its own independent module!).
//! Every single hardware card below is individually toggleable inside Zly Settings!
//! - Live CPU Usage & Thread Count
//! - Live GPU Utilization (direct in-process NVIDIA NVML — 0 child processes!)
//! - Live VRAM Used / Total GB
//! - Live System Memory (RAM) GB & %
//! - Live GPU Temperature (°C), Fan Speed (% / RPM / Auto) & Power Draw (W) + System Uptime

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::{DiskSpaceInfo, GpuTelemetry, SystemHealthMetrics};

use crate::storage::UserSettings;

pub const HEALTH_W_LOGICAL: f32 = 356.0;
pub const HEALTH_H_LOGICAL: f32 = 474.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthAction {
    OpenTaskManager,
    OpenCustomize,
}

#[derive(Debug, Clone, Copy)]
pub struct HealthHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: HealthAction,
}

impl HealthHit {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct HealthPopoverState {
    pub metrics: SystemHealthMetrics,
    pub gpu: GpuTelemetry,
    pub disk: DiskSpaceInfo,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hits: Vec<HealthHit>,
}

impl HealthPopoverState {
    pub fn new() -> Self {
        Self {
            metrics: SystemHealthMetrics::default(),
            gpu: GpuTelemetry::default(),
            disk: DiskSpaceInfo::default(),
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hits: Vec::with_capacity(4),
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<HealthAction> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action)
    }

    /// Computes exact dynamic height strictly from enabled cards & footer -> ZERO dead empty gap!
    pub fn preferred_height_log(&self, settings: &UserSettings) -> f32 {
        let mut h: f32 = 14.0 + 28.0; // Top pad + header
        if settings.show_mon_cpu { h += 56.0; }
        if settings.show_mon_gpu { h += 56.0; }
        if settings.show_mon_vram && self.gpu.available { h += 56.0; }
        if settings.show_mon_ram { h += 56.0; }
        if settings.show_mon_temps_fan { h += 62.0; }
        if settings.show_mon_disk && self.disk.total_gb > 0.1 { h += 56.0; }
        if settings.show_health_footer {
            h += 4.0 + 28.0;
        }
        (h + 14.0).max(96.0)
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
        let w = HEALTH_W_LOGICAL * s;
        let h = total_h * s;
        let glass_mix = settings.popover_glass_mix();
        let pal = settings.palette();
        let card_a = 1.0 - glass_mix * 0.54;
        let bdr = if glass_mix > 0.15 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.14)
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

        let pad = 14.0f32;
        let inner_w = HEALTH_W_LOGICAL - pad * 2.0;
        let mut y = 14.0f32;

        // Header + System Uptime
        scene.quads.push(UiQuad::glyph(
            pad * s,
            (y + 2.0) * s,
            15.0 * s,
            25,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0),
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "Hardware Monitor".to_owned(),
                (pad + 22.0) * s,
                y * s,
                160.0 * s,
                13.5 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );
        let hrs = self.metrics.uptime_secs / 3600;
        let mins = (self.metrics.uptime_secs % 3600) / 60;
        scene.texts.push(
            UiTextRun::single_line(
                format!("Up {}h {:02}m", hrs, mins),
                (pad + inner_w - 92.0) * s,
                (y + 1.5) * s,
                92.0 * s,
                11.0 * s,
                15.0 * s,
                TEXT_SECONDARY,
            )
            .right(),
        );
        y += 28.0;

        // 1. CPU Meter (Modular)
        if settings.show_mon_cpu {
            draw_metric_bar(
                scene,
                s,
                pal,
                card_a,
                bdr,
                pad,
                y,
                inner_w,
                &format!("CPU · {} Threads", self.metrics.cpu_cores),
                &format!("{}%", self.metrics.cpu_percent),
                self.metrics.cpu_percent as f32 / 100.0,
            );
            y += 56.0;
        }

        // 2. GPU Utilization Meter (Modular — Direct NVML!)
        if settings.show_mon_gpu {
            let gpu_label = if self.gpu.available {
                format!("GPU · {}", self.gpu.name)
            } else {
                "GPU · Integrated / Standby".to_owned()
            };
            draw_metric_bar(
                scene,
                s,
                pal,
                card_a,
                bdr,
                pad,
                y,
                inner_w,
                &gpu_label,
                &format!("{}%", self.gpu.util_percent),
                self.gpu.util_percent as f32 / 100.0,
            );
            y += 56.0;
        }

        // 3. GPU VRAM Meter (Modular)
        if settings.show_mon_vram && self.gpu.available {
            draw_metric_bar(
                scene,
                s,
                pal,
                card_a,
                bdr,
                pad,
                y,
                inner_w,
                &format!(
                    "VRAM · {:.1} / {:.1} GB",
                    self.gpu.vram_used_gb, self.gpu.vram_total_gb
                ),
                &format!("{}%", self.gpu.vram_percent),
                self.gpu.vram_percent as f32 / 100.0,
            );
            y += 56.0;
        }

        // 4. System RAM Meter (Modular)
        if settings.show_mon_ram {
            draw_metric_bar(
                scene,
                s,
                pal,
                card_a,
                bdr,
                pad,
                y,
                inner_w,
                &format!(
                    "RAM · {:.1} / {:.1} GB",
                    self.metrics.ram_used_gb, self.metrics.ram_total_gb
                ),
                &format!("{}%", self.metrics.ram_percent),
                self.metrics.ram_percent as f32 / 100.0,
            );
            y += 56.0;
        }

        // 5. Thermals, Fan Speed & Power Telemetry Strip (Modular 3-column hardware readout)
        if settings.show_mon_temps_fan {
            let col_gap = 8.0f32;
            let col_w = (inner_w - col_gap * 2.0) / 3.0;
            let card_h = 52.0f32;
            let temp_str = self
                .gpu
                .temp_c
                .map(|t| format!("{t}°C"))
                .unwrap_or_else(|| "--".to_owned());
            let fan_str = if let Some(rpm) = self.gpu.fan_rpm {
                format!("{rpm} RPM")
            } else if let Some(pct) = self.gpu.fan_percent {
                format!("{pct}%")
            } else {
                "Auto".to_owned()
            };
            let pwr_str = self
                .gpu
                .power_watts
                .map(|w| format!("{w:.1} W"))
                .unwrap_or_else(|| "--".to_owned());

            for (i, (lbl, val)) in [
                ("GPU Temp", temp_str),
                ("Fan Speed", fan_str),
                ("GPU Power", pwr_str),
            ]
            .into_iter()
            .enumerate()
            {
                let bx = pad + i as f32 * (col_w + col_gap);
                scene.quads.push(UiQuad::squircle(
                    bx * s,
                    y * s,
                    col_w * s,
                    card_h * s,
                    8.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
                    bdr,
                    1.0 * s,
                    0.0,
                ));
                scene.texts.push(
                    UiTextRun::single_line(
                        lbl.to_owned(),
                        bx * s,
                        (y + 8.0) * s,
                        col_w * s,
                        10.4 * s,
                        14.0 * s,
                        TEXT_SECONDARY,
                    )
                    .centered(),
                );
                scene.texts.push(
                    UiTextRun::single_line(
                        val,
                        bx * s,
                        (y + 25.0) * s,
                        col_w * s,
                        13.0 * s,
                        17.0 * s,
                        TEXT_PRIMARY,
                    )
                    .bold()
                    .centered(),
                );
            }
            y += card_h + 10.0;
        }

        // 6. System Disk Storage Card (C:\ Used / Total GB)
        if settings.show_mon_disk && self.disk.total_gb > 0.1 {
            draw_metric_bar(
                scene,
                s,
                pal,
                card_a,
                bdr,
                pad,
                y,
                inner_w,
                &format!(
                    "Disk {} · {:.0} / {:.0} GB ({:.0} GB free)",
                    self.disk.drive, self.disk.used_gb, self.disk.total_gb, self.disk.free_gb
                ),
                &format!("{}%", self.disk.used_percent),
                self.disk.used_percent as f32 / 100.0,
            );
            y += 56.0;
        }

        // Optional Bottom 2-column action footer (customizable in Settings -> ZERO dead gap!)
        if settings.show_health_footer {
            let btn_y = y + 4.0;
            let gap = 8.0f32;
            let tw = (inner_w - gap) * 0.5;
            let th = 28.0f32;
            for (i, (label, act)) in [
                ("Task Manager", HealthAction::OpenTaskManager),
                ("Customize UI", HealthAction::OpenCustomize),
            ]
            .into_iter()
            .enumerate()
            {
                let bx = pad + i as f32 * (tw + gap);
                let hit = HealthHit {
                    x: bx,
                    y: btn_y,
                    w: tw,
                    h: th,
                    action: act,
                };
                let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
                scene.quads.push(UiQuad::squircle(
                    bx * s,
                    btn_y * s,
                    tw * s,
                    th * s,
                    6.0 * s,
                    if hov {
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
                        label.to_owned(),
                        bx * s,
                        (btn_y + 6.5) * s,
                        tw * s,
                        11.5 * s,
                        15.0 * s,
                        TEXT_PRIMARY,
                    )
                    .centered(),
                );
                self.hits.push(hit);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_metric_bar(
    scene: &mut UiScene,
    s: f32,
    pal: crate::storage::ThemePalette,
    card_a: f32,
    bdr: [f32; 4],
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    val: &str,
    frac: f32,
) {
    let h = 48.0f32;
    scene.quads.push(UiQuad::squircle(
        x * s,
        y * s,
        w * s,
        h * s,
        8.0 * s,
        srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
        bdr,
        1.0 * s,
        0.0,
    ));
    scene.texts.push(UiTextRun::single_line(
        label.to_owned(),
        (x + 12.0) * s,
        (y + 8.0) * s,
        (w - 64.0) * s,
        11.6 * s,
        15.0 * s,
        TEXT_PRIMARY,
    ));
    scene.texts.push(
        UiTextRun::single_line(
            val.to_owned(),
            (x + w - 54.0) * s,
            (y + 8.0) * s,
            42.0 * s,
            11.6 * s,
            15.0 * s,
            TEXT_PRIMARY,
        )
        .bold()
        .right(),
    );
    let tx = x + 12.0;
    let ty = y + 32.0;
    let tw = w - 24.0;
    let th = 6.0;
    scene.quads.push(UiQuad::squircle(
        tx * s,
        ty * s,
        tw * s,
        th * s,
        3.0 * s,
        srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 1.0),
        srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
        1.0 * s,
        0.0,
    ));
    let fw = (tw * frac.clamp(0.0, 1.0)).clamp(0.0, tw);
    if fw > 1.0 {
        let bar_col = if frac >= 0.85 {
            srgb_rgba(0xF0, 0x71, 0x78, 0.95)
        } else {
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.92)
        };
        scene.quads.push(UiQuad::squircle(
            tx * s,
            ty * s,
            fw * s,
            th * s,
            3.0 * s,
            bar_col,
            [0.0; 4],
            0.0,
            0.0,
        ));
    }
}

pub fn fmt_rate(kbps: f32) -> String {
    if kbps >= 1024.0 {
        format!("{:.1} MB/s", kbps / 1024.0)
    } else if kbps >= 1.0 {
        format!("{:.0} KB/s", kbps)
    } else {
        "0 KB/s".to_owned()
    }
}
