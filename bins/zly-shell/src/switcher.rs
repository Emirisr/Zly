//! Zly Hybrid Liquid Glass Window Manager & Mission Control Hub (`Alt + \`` or Top Bar `Windows`).
//!
//! Combines macOS Mission Control with GlazeWM / Komorebi / Loop window management:
//! - 1-Click BSP Auto-Tile (`Auto-Tile` — Master 52% left + stacked right with 10px macOS gaps!)
//! - Loop-Style Instant Active-Window Snapping (`Left`, `Right`, `Center`, `Max`, `Desktop`)
//! - Live Open Windows Grid with crisp 256x256 native icons (including WhatsApp/UWP), keyboard
//!   navigation, 1-click focus, and hover-to-close (`×`) — 100% themed to the active Zly Theme!

use zly_gpu::{FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};
use zly_win32::{RunningAppInfo, WindowSnapMode};

use crate::icons::AsyncIconLoader;
use crate::storage::UserSettings;

pub const SWITCHER_W_LOGICAL: f32 = 780.0;
pub const SWITCHER_H_LOGICAL: f32 = 224.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x9C, 0x9C, 0xAA, 0xFF];

#[derive(Debug, Clone, Copy)]
pub enum SwitcherAction {
    FocusApp(isize),
    CloseApp(isize),
    TileAllBsp,
    SnapSelected(WindowSnapMode),
    MinimizeAll,
}

#[derive(Debug, Clone, Copy)]
pub struct SwitcherHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: SwitcherAction,
}

impl SwitcherHit {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct SwitcherState {
    pub apps: Vec<RunningAppInfo>,
    pub selected: usize,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hits: Vec<SwitcherHit>,
}

impl SwitcherState {
    pub fn new() -> Self {
        Self {
            apps: Vec::new(),
            selected: 0,
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hits: Vec::with_capacity(32),
        }
    }

    pub fn refresh(&mut self, apps: Vec<RunningAppInfo>) {
        self.apps = apps;
        if self.apps.is_empty() {
            self.selected = 0;
        } else if self.selected >= self.apps.len() {
            self.selected = 0;
        }
    }

    pub fn step_selection(&mut self, delta: isize) {
        if self.apps.is_empty() {
            return;
        }
        let len = self.apps.len() as isize;
        self.selected = ((self.selected as isize + delta).rem_euclid(len)) as usize;
    }

    pub fn selected_hwnd(&self) -> Option<isize> {
        self.apps.get(self.selected).map(|a| a.hwnd)
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<SwitcherAction> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action)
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
        scene.genie_sprite = None;
        scene.texts.clear();
        scene.caret = None;
        self.hits.clear();

        let s = scale;
        let glass_mix = settings.popover_glass_mix();
        let pal = settings.palette();

        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.cursor_px = [self.cursor_log[0] * s, self.cursor_log[1] * s];
        scene.win_anim = [1.0, 1.0, 0.0, 0.5];
        scene.win_rect_norm = win_rect_norm;
        scene.glass_mode = if glass_mix > 0.005 { 1 } else { 0 };
        scene.glass_mix = glass_mix;
        scene.clear_color = if dcomp_active {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.0056, 0.0056, 0.0070, 1.0]
        };

        if !dcomp_active {
            scene.quads.push(UiQuad::backdrop_preview(
                SWITCHER_W_LOGICAL * s,
                SWITCHER_H_LOGICAL * s,
            ));
        }

        let pill_x = 22.0f32;
        let pill_y = 14.0f32;
        let pill_w = SWITCHER_W_LOGICAL - 44.0;
        let pill_h = SWITCHER_H_LOGICAL - 30.0;

        // 1. Main 3D Liquid Glass Window Manager Hub Capsule
        scene.quads.push(UiQuad::glass_capsule(
            pill_x * s,
            pill_y * s,
            pill_w * s,
            pill_h * s,
            22.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            1.0 * s,
            if glass_mix > 0.005 { 1.0 } else { 0.0 },
        ));

        // 2. Top Hybrid Window Manager Toolbar (GlazeWM BSP Auto-Tile + Loop Snap Actions!)
        scene.texts.push(
            UiTextRun::single_line(
                "Window Manager".to_owned(),
                (pill_x + 20.0) * s,
                (pill_y + 15.0) * s,
                160.0 * s,
                13.5 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );

        let wm_btns = [
            ("Auto-Tile BSP", 104.0f32, true, SwitcherAction::TileAllBsp),
            ("Left", 56.0, false, SwitcherAction::SnapSelected(WindowSnapMode::LeftHalf)),
            ("Right", 60.0, false, SwitcherAction::SnapSelected(WindowSnapMode::RightHalf)),
            ("Center", 66.0, false, SwitcherAction::SnapSelected(WindowSnapMode::Center75)),
            ("Max", 52.0, false, SwitcherAction::SnapSelected(WindowSnapMode::Maximize)),
            ("Desktop", 72.0, false, SwitcherAction::MinimizeAll),
        ];
        let mut bx = pill_x + pill_w - 20.0;
        let btn_a = if glass_mix > 0.15 { 0.60 } else { 1.0 };
        for (label, bw, is_primary, act) in wm_btns.into_iter().rev() {
            bx -= bw;
            let hit = SwitcherHit {
                x: bx,
                y: pill_y + 11.0,
                w: bw,
                h: 26.0,
                action: act,
            };
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            let fill = if is_primary {
                if hov {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.48)
                } else {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.30)
                }
            } else if hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], btn_a)
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], btn_a)
            };
            let bdr = if is_primary || hov {
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.65)
            } else if glass_mix > 0.15 {
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.14)
            } else {
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
            };
            scene.quads.push(UiQuad::squircle(
                hit.x * s,
                hit.y * s,
                hit.w * s,
                hit.h * s,
                8.0 * s,
                fill,
                bdr,
                1.0 * s,
                0.0,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    label.to_owned(),
                    hit.x * s,
                    (hit.y + 5.5) * s,
                    hit.w * s,
                    11.5 * s,
                    15.0 * s,
                    TEXT_PRIMARY,
                )
                .centered(),
            );
            self.hits.push(hit);
            bx -= 6.0;
        }

        // Subtle divider between WM toolbar and Mission Control window grid
        scene.quads.push(UiQuad::squircle(
            (pill_x + 18.0) * s,
            (pill_y + 46.0) * s,
            (pill_w - 36.0) * s,
            1.0 * s,
            0.0,
            if glass_mix > 0.15 {
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.12)
            } else {
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
            },
            [0.0; 4],
            0.0,
            0.0,
        ));

        // 3. Interactive Open Windows Grid (Mission Control)
        let shown = self.apps.len().min(8);
        if shown == 0 {
            scene.texts.push(
                UiTextRun::single_line(
                    "No Open Windows".to_owned(),
                    pill_x * s,
                    (pill_y + 112.0) * s,
                    pill_w * s,
                    13.5 * s,
                    18.0 * s,
                    TEXT_SECONDARY,
                )
                .centered(),
            );
            return;
        }

        let tile_sz = 76.0f32;
        let gap = 12.0f32;
        let content_w = shown as f32 * tile_sz + (shown - 1) as f32 * gap;
        let start_x = pill_x + (pill_w - content_w) * 0.5;
        let tile_y = pill_y + 62.0;

        for (i, app) in self.apps.iter().take(shown).enumerate() {
            let tx = start_x + i as f32 * (tile_sz + gap);
            let tile_hit = SwitcherHit {
                x: tx,
                y: tile_y,
                w: tile_sz,
                h: tile_sz + 24.0,
                action: SwitcherAction::FocusApp(app.hwnd),
            };
            let hov = self.hovered && tile_hit.contains(self.cursor_log[0], self.cursor_log[1]);
            let is_sel = i == self.selected;

            if is_sel || hov {
                let tile_a = if glass_mix > 0.15 { 0.54 } else { 0.96 };
                scene.quads.push(UiQuad::squircle(
                    tx * s,
                    tile_y * s,
                    tile_sz * s,
                    tile_sz * s,
                    16.0 * s,
                    if hov {
                        srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], tile_a)
                    } else {
                        srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], tile_a)
                    },
                    if is_sel {
                        srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.85)
                    } else {
                        srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
                    },
                    1.3 * s,
                    0.0,
                ));
            }

            let icon_sz = 54.0f32;
            let ix = tx + (tile_sz - icon_sz) * 0.5;
            let iy = tile_y + (tile_sz - icon_sz) * 0.5;
            if let Some(slot) = renderer.get_icon(&app.icon_key) {
                scene.icon_sprites.push(UiSprite {
                    rect: [ix * s, iy * s, icon_sz * s, icon_sz * s],
                    uv_rect: slot.uv_rect,
                    clip_rect: FULL_CLIP,
                    params: [12.0 * s, 1.0, 0.0, 0.0],
                });
            } else {
                icon_loader.request_icon(&app.icon_key);
                scene.quads.push(UiQuad::squircle(
                    ix * s,
                    iy * s,
                    icon_sz * s,
                    icon_sz * s,
                    12.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], 1.0),
                    srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
                    1.0 * s,
                    0.0,
                ));
            }

            // Close button ("×") on hover at top-right corner of tile
            if hov {
                let cx = tx + tile_sz - 16.0;
                let cy = tile_y - 2.0;
                let close_hit = SwitcherHit {
                    x: cx,
                    y: cy,
                    w: 18.0,
                    h: 18.0,
                    action: SwitcherAction::CloseApp(app.hwnd),
                };
                scene.quads.push(UiQuad::squircle(
                    cx * s,
                    cy * s,
                    18.0 * s,
                    18.0 * s,
                    9.0 * s,
                    srgb_rgba(0x45, 0x1E, 0x22, 0.96),
                    srgb_rgba(0x88, 0x36, 0x3C, 1.0),
                    1.0 * s,
                    0.0,
                ));
                scene.quads.push(UiQuad::glyph(
                    (cx + 5.0) * s,
                    (cy + 5.0) * s,
                    8.0 * s,
                    8,
                    srgb_rgba(0xF0, 0x71, 0x78, 1.0),
                ));
                self.hits.push(close_hit);
            }

            let label = if app.app_name.len() > 11 {
                format!("{}...", &app.app_name[..9])
            } else {
                app.app_name.clone()
            };
            scene.texts.push(
                UiTextRun::single_line(
                    label,
                    (tx - 4.0) * s,
                    (tile_y + tile_sz + 6.0) * s,
                    (tile_sz + 8.0) * s,
                    11.5 * s,
                    15.0 * s,
                    if is_sel || hov {
                        TEXT_PRIMARY
                    } else {
                        TEXT_SECONDARY
                    },
                )
                .centered(),
            );

            self.hits.push(tile_hit);
        }

        // Bottom active app full title readout
        if let Some(sel_app) = self.apps.get(self.selected) {
            scene.texts.push(
                UiTextRun::single_line(
                    sel_app.title.clone(),
                    (pill_x + 20.0) * s,
                    (pill_y + pill_h - 24.0) * s,
                    (pill_w - 40.0) * s,
                    11.0 * s,
                    14.0 * s,
                    TEXT_SECONDARY,
                )
                .centered(),
            );
        }
    }
}
