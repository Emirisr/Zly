//! Dedicated Liquid Glass System Health & Power-User Utilities Popover (`344 x 368` logical px).
//!
//! Opens when clicking the Top Bar CPU/RAM/Net telemetry pill:
//! - Live CPU %, Logical Threads, RAM GB / %, Live Network ↓/↑ KB/s, System Uptime
//! - 1-click Caffeine (Keep Display & System Awake) toggle
//! - Crisp 2x2 Power-User Shortcuts: Screenshot, Task Manager, Terminal, Windows Settings

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::SystemHealthMetrics;

use crate::storage::UserSettings;

pub const HEALTH_W_LOGICAL: f32 = 344.0;
pub const HEALTH_H_LOGICAL: f32 = 372.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthAction {
    ToggleCaffeine,
    OpenTaskManager,
    OpenSnippingTool,
    OpenTerminal,
    OpenWindowsSettings,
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
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hits: Vec<HealthHit>,
}

impl HealthPopoverState {
    pub fn new() -> Self {
        Self {
            metrics: SystemHealthMetrics::default(),
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hits: Vec::with_capacity(8),
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<HealthAction> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action)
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
        let w = HEALTH_W_LOGICAL * s;
        let h = HEALTH_H_LOGICAL * s;
        let glass_mix = settings.popover_glass_mix();
        let pal = settings.palette();
        let card_a = 1.0 - glass_mix * 0.56;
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

        // Header + Uptime
        scene.quads.push(UiQuad::glyph(
            pad * s,
            (y + 2.0) * s,
            15.0 * s,
            25,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0),
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "System Health".to_owned(),
                (pad + 22.0) * s,
                y * s,
                140.0 * s,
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

        // 1. CPU Meter Card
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

        // 2. RAM Meter Card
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
                "Memory · {:.1} / {:.1} GB",
                self.metrics.ram_used_gb, self.metrics.ram_total_gb
            ),
            &format!("{}%", self.metrics.ram_percent),
            self.metrics.ram_percent as f32 / 100.0,
        );
        y += 56.0;

        // 3. Live Network Throughput Card
        scene.quads.push(UiQuad::squircle(
            pad * s,
            y * s,
            inner_w * s,
            46.0 * s,
            8.0 * s,
            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
            bdr,
            1.0 * s,
            0.0,
        ));
        scene.texts.push(UiTextRun::single_line(
            "Network Throughput".to_owned(),
            (pad + 12.0) * s,
            (y + 7.0) * s,
            160.0 * s,
            11.5 * s,
            15.0 * s,
            TEXT_SECONDARY,
        ));
        let net_txt = format!(
            "↓ {}    ↑ {}",
            fmt_rate(self.metrics.net_down_kbps),
            fmt_rate(self.metrics.net_up_kbps)
        );
        scene.texts.push(
            UiTextRun::single_line(
                net_txt,
                (pad + 12.0) * s,
                (y + 24.0) * s,
                (inner_w - 24.0) * s,
                12.2 * s,
                16.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );
        y += 56.0;

        // 4. Caffeine (Keep Screen Awake) Toggle Row
        let caf_hit = HealthHit {
            x: pad,
            y,
            w: inner_w,
            h: 40.0,
            action: HealthAction::ToggleCaffeine,
        };
        let caf_hov = self.hovered && caf_hit.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            caf_hit.x * s,
            caf_hit.y * s,
            caf_hit.w * s,
            caf_hit.h * s,
            8.0 * s,
            if settings.caffeine_enabled {
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.28)
            } else if caf_hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], (card_a + 0.16).min(1.0))
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
            },
            if settings.caffeine_enabled {
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.72)
            } else {
                bdr
            },
            1.0 * s,
            0.0,
        ));
        scene.quads.push(UiQuad::glyph(
            (caf_hit.x + 12.0) * s,
            (caf_hit.y + 12.0) * s,
            15.0 * s,
            32,
            if settings.caffeine_enabled {
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0)
            } else {
                srgb_rgba(0xD4, 0xD4, 0xDC, 0.90)
            },
        ));
        scene.texts.push(UiTextRun::single_line(
            "Keep Screen Awake (Caffeine)".to_owned(),
            (caf_hit.x + 34.0) * s,
            (caf_hit.y + 12.0) * s,
            (caf_hit.w - 92.0) * s,
            12.0 * s,
            16.0 * s,
            TEXT_PRIMARY,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                if settings.caffeine_enabled { "ON" } else { "OFF" }.to_owned(),
                (caf_hit.x + caf_hit.w - 52.0) * s,
                (caf_hit.y + 12.0) * s,
                40.0 * s,
                11.2 * s,
                16.0 * s,
                if settings.caffeine_enabled { TEXT_PRIMARY } else { TEXT_SECONDARY },
            )
            .right(),
        );
        self.hits.push(caf_hit);
        y += 50.0;

        // 5. 2x2 Quick Power-User Shortcuts (sculpted 6px rounded rects!)
        let gap = 8.0f32;
        let tw = (inner_w - gap) * 0.5;
        let th = 32.0f32;
        for (i, (label, act)) in [
            ("Screenshot", HealthAction::OpenSnippingTool),
            ("Task Manager", HealthAction::OpenTaskManager),
            ("Terminal", HealthAction::OpenTerminal),
            ("Windows Settings", HealthAction::OpenWindowsSettings),
        ]
        .into_iter()
        .enumerate()
        {
            let col = (i % 2) as f32;
            let row = (i / 2) as f32;
            let bx = pad + col * (tw + gap);
            let by = y + row * (th + gap);
            let hit = HealthHit {
                x: bx,
                y: by,
                w: tw,
                h: th,
                action: act,
            };
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            scene.quads.push(UiQuad::squircle(
                bx * s,
                by * s,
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
                    (by + 8.0) * s,
                    tw * s,
                    11.8 * s,
                    15.0 * s,
                    TEXT_PRIMARY,
                )
                .centered(),
            );
            self.hits.push(hit);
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
        (w - 70.0) * s,
        11.8 * s,
        15.0 * s,
        TEXT_PRIMARY,
    ));
    scene.texts.push(
        UiTextRun::single_line(
            val.to_owned(),
            (x + w - 58.0) * s,
            (y + 8.0) * s,
            46.0 * s,
            11.8 * s,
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
