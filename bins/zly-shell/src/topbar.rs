//! Authentic Retina macOS-inspired Modular Liquid Glass Top Menu Bar (`32px` height, full monitor width).
//!
//! Features:
//! - De-duplicated defaults: Top Bar owns `Z` System/Power Menu + Active App + standalone `Settings`
//!   (Dock owns Spotlight Search — ZERO 5x redundant entry points!)
//! - Modular customizable widgets: Live CPU/RAM/Net System Health pill, Media Transport (`⏮ ⏯ ⏭`),
//!   dedicated Wi-Fi & Bluetooth popover, dedicated Sound & Per-App Mixer popover, optional
//!   standalone Volume Mixer icon, Battery Gauge, Control Center, Notification Center & Safe Quit!
//! - 100% Unified Global Theme Color (`pal.surface` + `pal.border` + `pal.accent`).

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::{SystemHealthMetrics, SystemStatus};

use crate::health_popover::fmt_rate;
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
            volume_pct: 50,
            volume_muted: false,
            unread_notifs: 0,
            hit_rects: Vec::with_capacity(20),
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

        // Full-width Top Bar surface using unified `pal.surface` (NEVER near-black canvas!)
        // so switching Theme Color immediately transforms Top Bar in perfect harmony with Dock & Windows!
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
        // Crisp 1px themed bottom hairline divider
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

        // === LEFT CLUSTER: [Z System/Power Menu]  Active App  |  Settings  (optional Windows/Dock/Search) ===
        let mut x_log = 8.0f32;

        // 1. Zly Flat 2D Brand Mark -> System & Power Menu (Apple-menu style!)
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

        // 2. Active Foreground App Name (100% UTF-8 safe for Turkish/Unicode app titles!)
        let app_label = if self.active_app.chars().count() > 22 {
            let trunc: String = self.active_app.chars().take(19).collect();
            format!("{trunc}...")
        } else {
            self.active_app.clone()
        };
        let app_w = (app_label.len() as f32 * 8.2 + 12.0).clamp(52.0, 210.0);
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

        // 3. Dedicated Settings Button (Left-click: Zly Settings · Right-click: Power Menu!)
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

        // === RIGHT CLUSTER (right-to-left) ===
        let mut rx = self.width_log - 8.0;

        // 1. Emergency Safe Quit ("×") — restores Windows Taskbar immediately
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
        rx -= 6.0;

        // 2. Date & Clock -> Notification Center
        let clock_text = if settings.show_topbar_date {
            format!("{}  {}", self.status.date_str, self.status.time_str)
        } else {
            self.status.time_str.clone()
        };
        let extra_dot_w = if self.unread_notifs > 0 { 12.0 } else { 0.0 };
        let clock_w = if settings.show_topbar_date { 138.0 } else { 56.0 } + extra_dot_w;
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
                12.8 * s,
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
        rx -= 6.0;

        // 3. Control Center Twin Toggle-Sliders
        let cc_w = 28.0;
        rx -= cc_w;
        let cc_r = TopBarHitRect {
            x: rx,
            y: 3.0,
            w: cc_w,
            h: 26.0,
            action: TopBarAction::ToggleControlCenter,
        };
        let cc_hov = self.hovered && cc_r.contains(self.cursor_log[0], self.cursor_log[1]);
        if cc_hov {
            scene.quads.push(UiQuad::squircle(
                cc_r.x * s,
                cc_r.y * s,
                cc_r.w * s,
                cc_r.h * s,
                6.0 * s,
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a),
                hov_bdr,
                1.0 * s,
                0.0,
            ));
        }
        scene.quads.push(UiQuad::glyph(
            (cc_r.x + 6.0) * s,
            (cc_r.y + 5.0) * s,
            16.0 * s,
            20,
            if cc_hov {
                srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
            } else {
                srgb_rgba(0xE4, 0xE4, 0xEC, 0.95)
            },
        ));
        self.hit_rects.push(cc_r);
        rx -= 4.0;

        // 4. Battery Gauge -> System Health Popover
        if let Some(pct) = self.status.battery_percent {
            let bat_w = if settings.show_topbar_battery { 66.0 } else { 30.0 };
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
                        35.0 * s,
                        12.2 * s,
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
            let icon_x = bat_r.x + bat_w - 25.0;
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
            rx -= 4.0;
        }

        // 5. Speaker Volume Icon -> Dedicated Sound & Per-App Mixer Popover (Right-click = Mute!)
        if settings.show_topbar_volume {
            let vol_w = 28.0;
            rx -= vol_w;
            let vol_r = TopBarHitRect {
                x: rx,
                y: 3.0,
                w: vol_w,
                h: 26.0,
                action: TopBarAction::ToggleAudioPopover,
            };
            let v_hov = self.hovered && vol_r.contains(self.cursor_log[0], self.cursor_log[1]);
            if v_hov {
                scene.quads.push(UiQuad::squircle(
                    vol_r.x * s,
                    vol_r.y * s,
                    vol_r.w * s,
                    vol_r.h * s,
                    6.0 * s,
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a),
                    hov_bdr,
                    1.0 * s,
                    0.0,
                ));
            }
            scene.quads.push(UiQuad::glyph(
                (vol_r.x + 6.0) * s,
                (vol_r.y + 5.0) * s,
                16.0 * s,
                if self.volume_muted || self.volume_pct == 0 {
                    18
                } else {
                    17
                },
                if self.volume_muted {
                    srgb_rgba(0xF0, 0x71, 0x78, 0.92)
                } else if v_hov {
                    srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
                } else {
                    srgb_rgba(0xE4, 0xE4, 0xEC, 0.95)
                },
            ));
            self.hit_rects.push(vol_r);
            rx -= 3.0;
        }

        // 6. Customizable Standalone Volume Mixer Icon (3 vertical precision faders!)
        if settings.show_topbar_mixer_icon {
            let mx_w = 28.0;
            rx -= mx_w;
            let mx_r = TopBarHitRect {
                x: rx,
                y: 3.0,
                w: mx_w,
                h: 26.0,
                action: TopBarAction::ToggleAudioPopover,
            };
            let mx_hov = self.hovered && mx_r.contains(self.cursor_log[0], self.cursor_log[1]);
            if mx_hov {
                scene.quads.push(UiQuad::squircle(
                    mx_r.x * s,
                    mx_r.y * s,
                    mx_r.w * s,
                    mx_r.h * s,
                    6.0 * s,
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a),
                    hov_bdr,
                    1.0 * s,
                    0.0,
                ));
            }
            scene.quads.push(UiQuad::glyph(
                (mx_r.x + 6.5) * s,
                (mx_r.y + 5.5) * s,
                15.0 * s,
                24,
                if mx_hov {
                    srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
                } else {
                    srgb_rgba(0xD4, 0xD4, 0xDC, 0.92)
                },
            ));
            self.hit_rects.push(mx_r);
            rx -= 3.0;
        }

        // 7. Wi-Fi 3-Arc Icon -> Dedicated Wi-Fi & Bluetooth Popover (NEVER Control Center!)
        if settings.show_topbar_wifi {
            let wifi_w = 28.0;
            rx -= wifi_w;
            let wifi_r = TopBarHitRect {
                x: rx,
                y: 3.0,
                w: wifi_w,
                h: 26.0,
                action: TopBarAction::ToggleNetworkPopover,
            };
            let w_hov = self.hovered && wifi_r.contains(self.cursor_log[0], self.cursor_log[1]);
            if w_hov {
                scene.quads.push(UiQuad::squircle(
                    wifi_r.x * s,
                    wifi_r.y * s,
                    wifi_r.w * s,
                    wifi_r.h * s,
                    6.0 * s,
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a),
                    hov_bdr,
                    1.0 * s,
                    0.0,
                ));
            }
            scene.quads.push(UiQuad::glyph(
                (wifi_r.x + 6.0) * s,
                (wifi_r.y + 5.0) * s,
                16.0 * s,
                16,
                if w_hov {
                    srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
                } else {
                    srgb_rgba(0xE4, 0xE4, 0xEC, 0.95)
                },
            ));
            self.hit_rects.push(wifi_r);
            rx -= 4.0;
        }

        // 8. Compact Media Transport Controls (`⏮ ⏯ ⏭`) — customizable!
        if settings.show_topbar_media && rx > x_log + 220.0 {
            let btn_w = 22.0f32;
            for (glyph, act) in [
                (30u32, TopBarAction::MediaNext),
                (28u32, TopBarAction::MediaPlayPause),
                (29u32, TopBarAction::MediaPrev),
            ] {
                rx -= btn_w;
                let r = TopBarHitRect {
                    x: rx,
                    y: 3.0,
                    w: btn_w,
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
                        5.0 * s,
                        srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a),
                        hov_bdr,
                        1.0 * s,
                        0.0,
                    ));
                }
                scene.quads.push(UiQuad::glyph(
                    (r.x + 4.5) * s,
                    (r.y + 6.5) * s,
                    13.0 * s,
                    glyph,
                    if hov {
                        srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
                    } else {
                        srgb_rgba(0xC8, 0xC8, 0xD4, 0.90)
                    },
                ));
                self.hit_rects.push(r);
                rx -= 1.0;
            }
            rx -= 6.0;
        }

        // 9. Live System Health Telemetry Pill (CPU% · RAM% + optional Net ↓/↑) -> Health Popover!
        if settings.show_topbar_health && rx > x_log + 160.0 {
            let health_txt = if settings.show_topbar_net {
                format!(
                    "CPU {}% · RAM {}% · ↓{}",
                    self.health.cpu_percent,
                    self.health.ram_percent,
                    fmt_rate(self.health.net_down_kbps)
                )
            } else {
                format!(
                    "CPU {}% · RAM {}%",
                    self.health.cpu_percent, self.health.ram_percent
                )
            };
            let pill_w = (health_txt.len() as f32 * 6.8 + 30.0).clamp(124.0, 240.0);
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
                11.6 * s,
                15.0 * s,
                if h_hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
            ));
            self.hit_rects.push(hr);
            rx -= 6.0;
        }

        // 10. Optional Search Magnifying Glass Icon (OFF by default — Dock owns Search!)
        if settings.show_topbar_search && rx > x_log + 32.0 {
            let search_w = 28.0;
            rx -= search_w;
            let search_r = TopBarHitRect {
                x: rx,
                y: 3.0,
                w: search_w,
                h: 26.0,
                action: TopBarAction::ToggleSpotlight,
            };
            let s_hov = self.hovered && search_r.contains(self.cursor_log[0], self.cursor_log[1]);
            if s_hov {
                scene.quads.push(UiQuad::squircle(
                    search_r.x * s,
                    search_r.y * s,
                    search_r.w * s,
                    search_r.h * s,
                    6.0 * s,
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a),
                    hov_bdr,
                    1.0 * s,
                    0.0,
                ));
            }
            scene.quads.push(UiQuad::glyph(
                (search_r.x + 6.5) * s,
                (search_r.y + 5.5) * s,
                15.0 * s,
                1,
                if s_hov {
                    srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
                } else {
                    srgb_rgba(0xD4, 0xD4, 0xDC, 0.92)
                },
            ));
            self.hit_rects.push(search_r);
        }
    }
}
