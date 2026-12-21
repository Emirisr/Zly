//! Authentic Retina macOS-inspired Modular Liquid Glass Top Menu Bar (`32px` height, full monitor width).
//!
//! ZERO DUPLICATION & FULL MODULARITY:
//! - Independent, individually toggleable modules: Hardware Monitor (`CPU · GPU · RAM`),
//!   Media Transport (`|<` `Play/Pause` `>|`), Screenshot, Screen Recorder (live red `MM:SS` timer!),
//!   Keep Screen Awake, Terminal (`>_`), Network & Ping, Standalone Volume Mixer, Sound, Battery,
//!   Control Center (Appearance & Shell), Notification Center & Safe Quit!
//! - 100% Unified Global Theme Color (`pal.surface` + `pal.border` + `pal.accent`).

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::{GpuTelemetry, PingTelemetry, SystemHealthMetrics, SystemStatus};

use crate::storage::UserSettings;

pub const TOPBAR_H_LOGICAL: f32 = 32.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0xA1, 0xA1, 0xAA, 0xFF];

#[derive(Debug, Clone, Copy)]
pub struct TopBarHitRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: TopBarAction,
}

impl TopBarHitRect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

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
    ToggleSwitcher,
    TakeScreenshot,
    ToggleScreenRecord,
    ToggleKeepAwake,
    OpenTerminal,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    ToggleDock,
    QuitShell,
}

pub struct TopBarState {
    pub width_log: f32,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub active_app: String,
    pub status: SystemStatus,
    pub health: SystemHealthMetrics,
    pub gpu: GpuTelemetry,
    pub ping: PingTelemetry,
    pub recording_active: bool,
    pub recording_secs: u64,
    pub volume_pct: u8,
    pub volume_muted: bool,
    pub unread_notifs: usize,
    pub hit_rects: Vec<TopBarHitRect>,
}

impl TopBarState {
    pub fn new(width_log: f32) -> Self {
        Self {
            width_log,
            cursor_log: [-100.0, -100.0],
            hovered: false,
            active_app: "Zly".to_owned(),
            status: zly_win32::Win32Shell::system_status(),
            health: SystemHealthMetrics::default(),
            gpu: GpuTelemetry::default(),
            ping: PingTelemetry::default(),
            recording_active: false,
            recording_secs: 0,
            volume_pct: 50,
            volume_muted: false,
            unread_notifs: 0,
            hit_rects: Vec::with_capacity(28),
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<TopBarAction> {
        self.hit_rects
            .iter()
            .find(|r| r.contains(lx, ly))
            .map(|r| r.action)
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
        scene.genie_sprite = None;
        scene.texts.clear();
        scene.caret = None;
        self.hit_rects.clear();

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

        // Unified theme Top Bar surface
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
        scene.quads.push(UiQuad::squircle(
            0.0,
            h - 1.0 * s,
            w,
            1.0 * s,
            0.0,
            if glass_mix > 0.12 {
                srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 0.55)
            } else {
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
            },
            [0.0; 4],
            0.0,
            0.0,
        ));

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

        // 2. Active Foreground App Name (100% UTF-8 safe!)
        let app_label = if self.active_app.chars().count() > 20 {
            let trunc: String = self.active_app.chars().take(17).collect();
            format!("{trunc}...")
        } else {
            self.active_app.clone()
        };
        let app_w = (app_label.chars().count() as f32 * 8.2 + 12.0).clamp(50.0, 192.0);
        scene.texts.push(
            UiTextRun::single_line(
                app_label,
                x_log * s,
                7.0 * s,
                app_w * s,
                13.2 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );
        x_log += app_w + 4.0;

        // 3. Dedicated Settings Button + optional left menu items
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

        // === RIGHT CLUSTER (right-to-left, strictly modular & zero duplication!) ===
        let mut rx = self.width_log - 8.0;

        // 1. Safe Quit ("×")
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
        if q_hov {
            scene.quads.push(UiQuad::squircle(
                quit_r.x * s,
                quit_r.y * s,
                quit_r.w * s,
                quit_r.h * s,
                6.0 * s,
                srgb_rgba(0x2D, 0x18, 0x1A, 0.92),
                srgb_rgba(0x55, 0x26, 0x2A, 0.95),
                1.0 * s,
                0.0,
            ));
        }
        scene.quads.push(UiQuad::glyph(
            (quit_r.x + 7.0) * s,
            (quit_r.y + 7.0) * s,
            12.0 * s,
            8,
            if q_hov {
                srgb_rgba(0xF0, 0x71, 0x78, 1.0)
            } else {
                srgb_rgba(0xA1, 0xA1, 0xAA, 0.92)
            },
        ));
        self.hit_rects.push(quit_r);
        rx -= 5.0;

        // 2. Date & Clock -> Notification Center
        let clock_text = if settings.show_topbar_date {
            format!("{}  {}", self.status.date_str, self.status.time_str)
        } else {
            self.status.time_str.clone()
        };
        let extra_dot_w = if self.unread_notifs > 0 { 12.0 } else { 0.0 };
        let clock_w = if settings.show_topbar_date { 136.0 } else { 54.0 } + extra_dot_w;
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

        // 3. Control Center (Appearance & Shell ONLY!)
        rx = self.push_icon_btn(
            scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 28.0, 20, false,
            TopBarAction::ToggleControlCenter,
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

        // 5. Audio Volume Icon -> Dedicated Sound & Mixer Popover
        if settings.show_topbar_volume {
            let glyph = if self.volume_muted || self.volume_pct == 0 { 18 } else { 17 };
            rx = self.push_icon_btn(
                scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 26.0, glyph,
                self.volume_muted, TopBarAction::ToggleAudioPopover,
            ) - 2.0;
        }

        // 6. Standalone Volume Mixer Icon
        if settings.show_topbar_mixer_icon {
            rx = self.push_icon_btn(
                scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 26.0, 24, false,
                TopBarAction::ToggleAudioPopover,
            ) - 2.0;
        }

        // 7. Wi-Fi & Ping Module (shows optional live ping ms right beside Wi-Fi when enabled!)
        if settings.show_topbar_wifi {
            if settings.show_topbar_net && self.ping.ping_ms.is_some() {
                let txt = format!("{}ms", self.ping.ping_ms.unwrap_or(0));
                let nw = 66.0f32;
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
                    txt, (r.x + 24.0) * s, 7.8 * s, 38.0 * s, 11.4 * s, 15.0 * s, TEXT_SECONDARY,
                ));
                self.hit_rects.push(r);
                rx -= 3.0;
            } else {
                rx = self.push_icon_btn(
                    scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 26.0, 16, false,
                    TopBarAction::ToggleNetworkPopover,
                ) - 3.0;
            }
        }

        // 8. Independent Screen Recorder Module (1st click: Start + pulsing red `MM:SS`, 2nd click: Stop & Save!)
        if settings.show_topbar_recorder && rx > x_log + 220.0 {
            if self.recording_active {
                let mins = self.recording_secs / 60;
                let secs = self.recording_secs % 60;
                let rec_txt = format!("{:02}:{:02}", mins, secs);
                let rw = 68.0f32;
                rx -= rw;
                let r = TopBarHitRect {
                    x: rx,
                    y: 3.0,
                    w: rw,
                    h: 26.0,
                    action: TopBarAction::ToggleScreenRecord,
                };
                scene.quads.push(UiQuad::squircle(
                    r.x * s, r.y * s, r.w * s, r.h * s, 6.0 * s,
                    srgb_rgba(0x4A, 0x16, 0x1B, 0.92),
                    srgb_rgba(0xF0, 0x52, 0x52, 0.85),
                    1.0 * s, 0.0,
                ));
                let pulse = 0.65 + 0.35 * (time_sec * 4.5).sin().abs();
                scene.quads.push(UiQuad::squircle(
                    (r.x + 9.0) * s, (r.y + 9.0) * s, 8.0 * s, 8.0 * s, 4.0 * s,
                    srgb_rgba(0xFF, 0x4D, 0x4F, pulse), [0.0; 4], 0.0, 0.0,
                ));
                scene.texts.push(
                    UiTextRun::single_line(
                        rec_txt, (r.x + 22.0) * s, 7.5 * s, 42.0 * s, 11.6 * s, 15.0 * s, TEXT_PRIMARY,
                    )
                    .bold(),
                );
                self.hit_rects.push(r);
                rx -= 3.0;
            } else {
                rx = self.push_icon_btn(
                    scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 26.0, 34, false,
                    TopBarAction::ToggleScreenRecord,
                ) - 2.0;
            }
        }

        // 9. Independent Screenshot Module
        if settings.show_topbar_screenshot && rx > x_log + 200.0 {
            rx = self.push_icon_btn(
                scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 26.0, 33, false,
                TopBarAction::TakeScreenshot,
            ) - 2.0;
        }

        // 10. Independent Keep Screen Awake Module (serious icon + active highlight!)
        if settings.show_topbar_keep_awake && rx > x_log + 180.0 {
            rx = self.push_icon_btn(
                scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 26.0, 32,
                settings.keep_awake_enabled, TopBarAction::ToggleKeepAwake,
            ) - 2.0;
        }

        // 11. Independent Terminal Module (`>_`)
        if settings.show_topbar_terminal && rx > x_log + 160.0 {
            rx = self.push_icon_btn(
                scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 26.0, 35, false,
                TopBarAction::OpenTerminal,
            ) - 2.0;
        }

        // 12. Independent Media Transport Module (`|<` `Play/Pause` `>|`)
        if settings.show_topbar_media && rx > x_log + 240.0 {
            rx -= 3.0;
            for (glyph, act) in [
                (30u32, TopBarAction::MediaNext),
                (28u32, TopBarAction::MediaPlayPause),
                (29u32, TopBarAction::MediaPrev),
            ] {
                rx = self.push_icon_btn(
                    scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 21.0, glyph, false, act,
                ) - 1.0;
            }
            rx -= 5.0;
        }

        // 13. Independent Hardware Monitor Pill (CPU · GPU · RAM — strictly hardware!)
        if settings.show_topbar_health && rx > x_log + 170.0 {
            let health_txt = if settings.show_topbar_gpu && self.gpu.available {
                format!(
                    "CPU {}% · GPU {}% · RAM {}%",
                    self.health.cpu_percent, self.gpu.util_percent, self.health.ram_percent
                )
            } else {
                format!(
                    "CPU {}% · RAM {}%",
                    self.health.cpu_percent, self.health.ram_percent
                )
            };
            let pill_w = (health_txt.len() as f32 * 6.5 + 30.0).clamp(122.0, 224.0);
            rx -= pill_w;
            let hr = TopBarHitRect {
                x: rx,
                y: 3.0,
                w: pill_w,
                h: 26.0,
                action: TopBarAction::ToggleHealthPopover,
            };
            let h_hov = self.hovered && hr.contains(self.cursor_log[0], self.cursor_log[1]);
            scene.quads.push(UiQuad::squircle(
                hr.x * s,
                hr.y * s,
                hr.w * s,
                hr.h * s,
                6.0 * s,
                if h_hov {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a)
                } else {
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], if glass_mix > 0.15 { 0.44 } else { 0.92 })
                },
                if h_hov {
                    hov_bdr
                } else {
                    srgb_rgba(pal.border[0], pal.border[1], pal.border[2], if glass_mix > 0.15 { 0.45 } else { 1.0 })
                },
                1.0 * s,
                0.0,
            ));
            scene.quads.push(UiQuad::glyph(
                (hr.x + 8.0) * s,
                (hr.y + 6.5) * s,
                13.0 * s,
                25,
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.98),
            ));
            scene.texts.push(UiTextRun::single_line(
                health_txt,
                (hr.x + 25.0) * s,
                7.8 * s,
                (hr.w - 30.0) * s,
                11.4 * s,
                15.0 * s,
                if h_hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
            ));
            self.hit_rects.push(hr);
            rx -= 5.0;
        }

        // 14. Optional Search Icon (OFF by default — Dock owns Search!)
        if settings.show_topbar_search && rx > x_log + 30.0 {
            let _ = self.push_icon_btn(
                scene, s, pal, glass_mix, hov_fill_a, hov_bdr, rx, 26.0, 1, false,
                TopBarAction::ToggleSpotlight,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_icon_btn(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        pal: crate::storage::ThemePalette,
        glass_mix: f32,
        hov_fill_a: f32,
        hov_bdr: [f32; 4],
        rx: f32,
        w: f32,
        glyph: u32,
        active_highlight: bool,
        action: TopBarAction,
    ) -> f32 {
        let nx = rx - w;
        let r = TopBarHitRect {
            x: nx,
            y: 3.0,
            w,
            h: 26.0,
            action,
        };
        let hov = self.hovered && r.contains(self.cursor_log[0], self.cursor_log[1]);
        if hov || active_highlight {
            scene.quads.push(UiQuad::squircle(
                r.x * s,
                r.y * s,
                r.w * s,
                r.h * s,
                6.0 * s,
                if active_highlight {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.28)
                } else {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a)
                },
                if active_highlight {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.78)
                } else {
                    hov_bdr
                },
                1.0 * s,
                0.0,
            ));
        }
        let gsz = if w < 24.0 { 13.0 } else { 15.0 };
        scene.quads.push(UiQuad::glyph(
            (r.x + (w - gsz) * 0.5) * s,
            (r.y + (26.0 - gsz) * 0.5) * s,
            gsz * s,
            glyph,
            if active_highlight {
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0)
            } else if hov {
                srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
            } else if glass_mix > 0.35 {
                srgb_rgba(0xEE, 0xEE, 0xF4, 0.96)
            } else {
                srgb_rgba(0xD8, 0xD8, 0xE2, 0.94)
            },
        ));
        self.hit_rects.push(r);
        nx
    }
}
