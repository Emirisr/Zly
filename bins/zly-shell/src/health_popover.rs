//! Pure Modular TopBar-Harmonized Hardware System Monitor Popover (`356px` wide, dynamic height).
//!
//! ZERO DUPLICATION: Strictly hardware telemetry ONLY!
//! Every single hardware card is individually toggleable inside Zly Settings, and all cards + footer
//! flow dynamically top-to-bottom with ZERO fixed dead gaps!

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::{DiskSpaceInfo, GpuTelemetry, SystemHealthMetrics};

use crate::storage::UserSettings;
use crate::ui_kit::{
    HitBox, POP_TEXT_PRIMARY, POP_TEXT_SECONDARY, PopoverStyle, begin_topbar_popover,
    draw_monolith_sep, draw_popover_bar, draw_popover_button, draw_popover_card,
    draw_popover_divider,
};

pub const HEALTH_W_LOGICAL: f32 = 356.0;
pub const HEALTH_H_LOGICAL: f32 = 474.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthAction {
    OpenTaskManager,
    OpenCustomize,
}

pub type HealthHit = HitBox<HealthAction>;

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

    /// Exact dynamic top-to-bottom height matching rendered content -> ZERO dead empty gap!
    pub fn preferred_height_log(&self, settings: &UserSettings) -> f32 {
        let mut y: f32 = 44.0; // Top pad + header + divider
        if settings.show_mon_cpu { y += 56.0; }
        if settings.show_mon_gpu { y += 56.0; }
        if settings.show_mon_vram && self.gpu.available { y += 56.0; }
        if settings.show_mon_ram { y += 56.0; }
        if settings.show_mon_temps_fan { y += 60.0; }
        if settings.show_mon_disk && self.disk.total_gb > 0.1 { y += 56.0; }
        if settings.show_health_footer {
            y += 4.0 + 28.0 + 14.0;
        } else {
            y += 6.0;
        }
        y.max(96.0).ceil()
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
        self.hits.clear();

        let s = scale;
        let total_h = self.preferred_height_log(settings);
        let glass_mix = settings.popover_glass_mix();
        let style = begin_topbar_popover(
            scene,
            scale,
            time_sec,
            self.cursor_log,
            [anim_scale, anim_opacity, 0.0, 0.0],
            win_rect_norm,
            settings,
            glass_mix,
            dcomp_active,
            HEALTH_W_LOGICAL,
            total_h,
        );
        let pal = style.pal;

        let pad = 14.0f32;
        let inner_w = HEALTH_W_LOGICAL - pad * 2.0;
        let mut y = 14.0f32;

        // Header + System Uptime
        scene.quads.push(UiQuad::glyph(
            pad * s,
            (y + 2.0) * s,
            15.0 * s,
            25,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.95),
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "Hardware Monitor".to_owned(),
                (pad + 22.0) * s,
                y * s,
                160.0 * s,
                13.5 * s,
                18.0 * s,
                POP_TEXT_PRIMARY,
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
                POP_TEXT_SECONDARY,
            )
            .right(),
        );
        y += 24.0;
        draw_popover_divider(scene, s, &style, pad, y, inner_w);
        y += 6.0;

        // 1. CPU Meter
        if settings.show_mon_cpu {
            draw_metric_bar(
                scene,
                s,
                &style,
                pad,
                y,
                inner_w,
                &format!("CPU · {} Threads", self.metrics.cpu_cores),
                &format!("{}%", self.metrics.cpu_percent),
                self.metrics.cpu_percent as f32 / 100.0,
            );
            y += 56.0;
        }

        // 2. GPU Utilization Meter
        if settings.show_mon_gpu {
            let gpu_label = if self.gpu.available {
                format!("GPU · {}", self.gpu.name)
            } else {
                "GPU · Integrated / Standby".to_owned()
            };
            draw_metric_bar(
                scene,
                s,
                &style,
                pad,
                y,
                inner_w,
                &gpu_label,
                &format!("{}%", self.gpu.util_percent),
                self.gpu.util_percent as f32 / 100.0,
            );
            y += 56.0;
        }

        // 3. GPU VRAM Meter
        if settings.show_mon_vram && self.gpu.available {
            draw_metric_bar(
                scene,
                s,
                &style,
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

        // 4. System RAM Meter
        if settings.show_mon_ram {
            draw_metric_bar(
                scene,
                s,
                &style,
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

        // 5. Thermals, Fan Speed & Power Telemetry Strip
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
                draw_popover_card(scene, s, &style, bx, y, col_w, card_h, 9.0, false, false);
                scene.texts.push(
                    UiTextRun::single_line(
                        lbl.to_owned(),
                        bx * s,
                        (y + 8.0) * s,
                        col_w * s,
                        10.4 * s,
                        14.0 * s,
                        POP_TEXT_SECONDARY,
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
                        POP_TEXT_PRIMARY,
                    )
                    .bold()
                    .centered(),
                );
            }
            y += card_h + 8.0;
            draw_monolith_sep(scene, s, &style, pad, y - 4.0, inner_w);
        }

        // 6. System Disk Storage Card
        if settings.show_mon_disk && self.disk.total_gb > 0.1 {
            draw_metric_bar(
                scene,
                s,
                &style,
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

        // Dynamic Footer Actions (flows directly below last enabled metric!)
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
                draw_popover_button(scene, s, &style, bx, btn_y, tw, th, label, 11.5, hov, false);
                self.hits.push(hit);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_metric_bar(
    scene: &mut UiScene,
    s: f32,
    style: &PopoverStyle,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    val: &str,
    frac: f32,
) {
    let h = 48.0f32;
    draw_popover_card(scene, s, style, x, y, w, h, 9.0, false, false);
    scene.texts.push(UiTextRun::single_line(
        label.to_owned(),
        (x + 12.0) * s,
        (y + 8.0) * s,
        (w - 64.0) * s,
        11.6 * s,
        15.0 * s,
        POP_TEXT_PRIMARY,
    ));
    scene.texts.push(
        UiTextRun::single_line(
            val.to_owned(),
            (x + w - 54.0) * s,
            (y + 8.0) * s,
            42.0 * s,
            11.6 * s,
            15.0 * s,
            POP_TEXT_PRIMARY,
        )
        .bold()
        .right(),
    );
    draw_popover_bar(scene, s, style, x + 12.0, y + 32.0, w - 24.0, 6.0, frac, true, false);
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
