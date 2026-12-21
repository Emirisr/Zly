//! Authentic Retina macOS-inspired Liquid Glass Top Menu Bar (`32px` height, full monitor width).
//!
//! Features:
//! - Isolated GPU `RenderSlot` + 1:1 physical HiDPI swapchain -> zero tearing, zero blur
//! - Pixel-snapped `Inter SemiBold` / `Inter Medium` typography + crisp 1px-AA SF-style vector icons:
//!   Zly Prism Brand Mark, Search, Window Switcher, Wi-Fi 3-Arcs, Volume Speaker / Mute,
//!   macOS Battery Gauge with live charge bar, Control Center Twin Toggle-Sliders, and Safe Quit
//! - True hardware transparent Liquid Glass surface with cohesive translucent hover pills

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::SystemStatus;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopBarAction {
    ToggleSpotlight,
    ToggleControlCenter,
    ToggleNotificationCenter,
    ToggleSwitcher,
    ToggleMute,
    OpenSettings,
    ToggleDock,
    QuitShell,
}

pub struct TopBarState {
    pub width_log: f32,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub active_app: String,
    pub status: SystemStatus,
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
            volume_pct: 50,
            volume_muted: false,
            unread_notifs: 0,
            hit_rects: Vec::with_capacity(14),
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
        scene.texts.clear();
        scene.caret = None;
        self.hit_rects.clear();

        let s = scale;
        let w = self.width_log * s;
        let h = TOPBAR_H_LOGICAL * s;
        let glass_mix = settings.topbar_glass_mix();
        let pal = settings.palette();
        let hov_fill_a = if glass_mix > 0.15 { 0.42 } else { 1.0 };
        let hov_bdr_a = if glass_mix > 0.15 { 0.24 } else { 1.0 };
        let hov_bdr = if glass_mix > 0.15 {
            srgb_rgba(0xFF, 0xFF, 0xFF, hov_bdr_a)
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

        // Full-width Top Bar surface (100% solid at 0% Matte; calm zero-glare glass above 0%)
        scene.quads.push(UiQuad::squircle(
            0.0,
            0.0,
            w,
            h,
            0.0,
            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 1.0),
            [0.0; 4],
            0.0,
            if glass_mix > 0.005 { 1.0 } else { 0.0 },
        ));
        // Crisp 1px bottom hairline divider (delicate translucent glass edge when liquid > 0)
        scene.quads.push(UiQuad::squircle(
            0.0,
            h - 1.0 * s,
            w,
            1.0 * s,
            0.0,
            if glass_mix > 0.10 {
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.11)
            } else {
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
            },
            [0.0; 4],
            0.0,
            0.0,
        ));

        // === LEFT CLUSTER: [Zly Vector Brand Mark]  Active App  |  Spotlight  Windows  Dock  Settings ===
        let mut x_log = 10.0f32;

        // 1. Zly Flat 2D Vector Brand Mark (Retina 16px)
        let brand_r = TopBarHitRect {
            x: x_log,
            y: 3.0,
            w: 30.0,
            h: 26.0,
            action: TopBarAction::OpenSettings,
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
            srgb_rgba(0xF4, 0xF4, 0xF5, 0.98),
        ));
        self.hit_rects.push(brand_r);
        x_log += 36.0;

        // 2. Active Foreground App Name (crisp Retina Inter SemiBold!)
        let app_label = if self.active_app.len() > 24 {
            format!("{}...", &self.active_app[..21])
        } else {
            self.active_app.clone()
        };
        let app_w = (app_label.len() as f32 * 8.4 + 14.0).clamp(58.0, 224.0);
        scene.texts.push(
            UiTextRun::single_line(
                app_label,
                x_log * s,
                7.0 * s,
                app_w * s,
                13.5 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );
        x_log += app_w + 4.0;

        // 3. Clean macOS Menu Items
        for (label, w_btn, act) in [
            ("Spotlight", 70.0f32, TopBarAction::ToggleSpotlight),
            ("Windows", 68.0f32, TopBarAction::ToggleSwitcher),
            ("Dock", 48.0f32, TopBarAction::ToggleDock),
            ("Settings", 64.0f32, TopBarAction::OpenSettings),
        ] {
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
                    13.0 * s,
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

        // === RIGHT CLUSTER (right-to-left): [Quit] [Date & Clock] [Control Center] [Battery] [Vol] [Wi-Fi] [Switcher] [Search] ===
        let mut rx = self.width_log - 10.0;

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
                srgb_rgba(0x2D, 0x18, 0x1A, 0.90),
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
        rx -= 8.0;

        // 2. Live Date & Clock Pill -> Opens Zly Liquid Glass Notification Center (`Bildirim Yöneticisi`)!
        //    100% centered inside its exact hover pill box (ZERO left/right alignment drift!).
        let clock_text = if settings.show_topbar_date {
            format!("{}  {}", self.status.date_str, self.status.time_str)
        } else {
            self.status.time_str.clone()
        };
        let extra_dot_w = if self.unread_notifs > 0 { 12.0 } else { 0.0 };
        let clock_w = if settings.show_topbar_date { 142.0 } else { 58.0 } + extra_dot_w;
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
                13.0 * s,
                17.0 * s,
                TEXT_PRIMARY,
            )
            .bold()
            .centered(),
        );
        if self.unread_notifs > 0 {
            scene.quads.push(UiQuad::squircle(
                (clock_r.x + clock_r.w - 12.0) * s,
                13.0 * s,
                6.0 * s,
                6.0 * s,
                3.0 * s,
                srgb_rgba(0xFF, 0x5F, 0x56, 1.0),
                [0.0; 4],
                0.0,
                0.0,
            ));
        }
        self.hit_rects.push(clock_r);
        rx -= 8.0;

        // 3. Authentic Apple macOS Control Center Twin Toggle-Sliders Vector Icon (16px)
        let cc_w = 30.0;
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
            (cc_r.x + 7.0) * s,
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
        rx -= 6.0;

        // 4. macOS Battery Vector Shell + Live Fill Level Bar + Optional %
        if let Some(pct) = self.status.battery_percent {
            let bat_w = if settings.show_topbar_battery { 68.0 } else { 30.0 };
            rx -= bat_w;
            let bat_r = TopBarHitRect {
                x: rx,
                y: 3.0,
                w: bat_w,
                h: 26.0,
                action: TopBarAction::ToggleControlCenter,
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
                        36.0 * s,
                        12.5 * s,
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
                srgb_rgba(0x5E, 0xC2, 0x8B, 0.98)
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
            rx -= 6.0;
        }

        // 5. Real Vector Speaker / Volume Waves Icon (16px, click toggles Mute!)
        let vol_w = 28.0;
        rx -= vol_w;
        let vol_r = TopBarHitRect {
            x: rx,
            y: 3.0,
            w: vol_w,
            h: 26.0,
            action: TopBarAction::ToggleMute,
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
                srgb_rgba(0xA1, 0xA1, 0xAA, 0.85)
            } else if v_hov {
                srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
            } else {
                srgb_rgba(0xE4, 0xE4, 0xEC, 0.95)
            },
        ));
        self.hit_rects.push(vol_r);
        rx -= 4.0;

        // 6. Real Vector Wi-Fi 3-Arc Icon (16px)
        let wifi_w = 28.0;
        rx -= wifi_w;
        let wifi_r = TopBarHitRect {
            x: rx,
            y: 3.0,
            w: wifi_w,
            h: 26.0,
            action: TopBarAction::ToggleControlCenter,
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

        // 7. Window Switcher Vector Icon (`Alt + \``)
        let sw_w = 28.0;
        rx -= sw_w;
        let sw_r = TopBarHitRect {
            x: rx,
            y: 3.0,
            w: sw_w,
            h: 26.0,
            action: TopBarAction::ToggleSwitcher,
        };
        let sw_hov = self.hovered && sw_r.contains(self.cursor_log[0], self.cursor_log[1]);
        if sw_hov {
            scene.quads.push(UiQuad::squircle(
                sw_r.x * s,
                sw_r.y * s,
                sw_r.w * s,
                sw_r.h * s,
                6.0 * s,
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_fill_a),
                hov_bdr,
                1.0 * s,
                0.0,
            ));
        }
        scene.quads.push(UiQuad::glyph(
            (sw_r.x + 6.5) * s,
            (sw_r.y + 5.5) * s,
            15.0 * s,
            21,
            if sw_hov {
                srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
            } else {
                srgb_rgba(0xD4, 0xD4, 0xDC, 0.92)
            },
        ));
        self.hit_rects.push(sw_r);
        rx -= 4.0;

        // 8. Spotlight Search Magnifying Glass Vector Icon (`Alt + Space`)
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
                srgb_rgba(0xE4, 0xE4, 0xEC, 0.95)
            },
        ));
        self.hit_rects.push(search_r);
    }
}
