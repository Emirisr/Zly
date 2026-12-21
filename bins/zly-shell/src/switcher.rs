//! macOS-inspired Liquid Glass Application Switcher (`Alt + \`` or Top Bar `Windows`).
//!
//! Renders all live running Windows applications inside a centered Liquid Glass pill
//! with large crisp 64x64 native icons, selection highlight ring, keyboard navigation,
//! and 1-click hover close button.

use zly_gpu::{FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};
use zly_win32::RunningAppInfo;

use crate::icons::AsyncIconLoader;
use crate::storage::UserSettings;

pub const SWITCHER_W_LOGICAL: f32 = 760.0;
pub const SWITCHER_H_LOGICAL: f32 = 152.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];

#[derive(Debug, Clone, Copy)]
pub enum SwitcherAction {
    FocusApp(isize),
    CloseApp(isize),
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
            hits: Vec::with_capacity(24),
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
        scene.texts.clear();
        scene.caret = None;
        self.hits.clear();

        let s = scale;
        let glass_mix = settings.popover_glass_mix();
        let pal = settings.palette();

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
            scene.quads.push(UiQuad::backdrop_preview(
                SWITCHER_W_LOGICAL * s,
                SWITCHER_H_LOGICAL * s,
            ));
        }

        let shown = self.apps.len().min(8);
        let tile_sz = 76.0f32;
        let gap = 12.0f32;
        let content_w = if shown == 0 {
            240.0
        } else {
            shown as f32 * tile_sz + (shown.saturating_sub(1)) as f32 * gap
        };
        let pill_w = (content_w + 40.0).clamp(260.0, SWITCHER_W_LOGICAL - 44.0);
        let pill_x = (SWITCHER_W_LOGICAL - pill_w) * 0.5;
        let pill_h = SWITCHER_H_LOGICAL - 28.0;
        let pill_y = 10.0;

        scene.quads.push(UiQuad::glass_capsule(
            pill_x * s,
            pill_y * s,
            pill_w * s,
            pill_h * s,
            24.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            1.0 * s,
            if glass_mix > 0.005 { 1.0 } else { 0.0 },
        ));

        if shown == 0 {
            scene.texts.push(
                UiTextRun::single_line(
                    "No Open Windows".to_owned(),
                    pill_x * s,
                    (pill_y + pill_h * 0.5 - 8.0) * s,
                    pill_w * s,
                    13.0 * s,
                    18.0 * s,
                    TEXT_SECONDARY,
                )
                .centered(),
            );
            return;
        }

        let start_x = pill_x + (pill_w - content_w) * 0.5;
        let tile_y = pill_y + 22.0;

        for (i, app) in self.apps.iter().take(shown).enumerate() {
            let tx = start_x + i as f32 * (tile_sz + gap);
            let is_sel = i == self.selected;
            let tile_hit = SwitcherHit {
                x: tx,
                y: tile_y,
                w: tile_sz,
                h: tile_sz,
                action: SwitcherAction::FocusApp(app.hwnd),
            };
            let hov = self.hovered && tile_hit.contains(self.cursor_log[0], self.cursor_log[1]);

            if is_sel || hov {
                scene.quads.push(UiQuad::squircle(
                    (tx - 4.0) * s,
                    (tile_y - 4.0) * s,
                    (tile_sz + 8.0) * s,
                    (tile_sz + 8.0) * s,
                    18.0 * s,
                    if is_sel {
                        srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 1.0)
                    } else {
                        srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.92)
                    },
                    if is_sel {
                        srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
                    } else {
                        srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
                    },
                    1.2 * s,
                    0.0,
                ));
            }

            let icon_sz = 54.0f32;
            let ix = tx + (tile_sz - icon_sz) * 0.5;
            let iy = tile_y + (tile_sz - icon_sz) * 0.5;
            if let Some(slot) = renderer.get_icon(&app.exe_path) {
                scene.icon_sprites.push(UiSprite {
                    rect: [ix * s, iy * s, icon_sz * s, icon_sz * s],
                    uv_rect: slot.uv_rect,
                    clip_rect: FULL_CLIP,
                    params: [12.0 * s, 1.0, 0.0, 0.0],
                });
            } else {
                icon_loader.request_icon(&app.exe_path);
                scene.quads.push(UiQuad::squircle(
                    ix * s,
                    iy * s,
                    icon_sz * s,
                    icon_sz * s,
                    12.0 * s,
                    srgb_rgba(0x18, 0x18, 0x1C, 1.0),
                    srgb_rgba(0x2D, 0x2D, 0x34, 1.0),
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
                    srgb_rgba(0x2D, 0x18, 0x1A, 1.0),
                    srgb_rgba(0x55, 0x26, 0x2A, 1.0),
                    1.0 * s,
                    0.0,
                ));
                scene.quads.push(UiQuad::glyph(
                    (cx + 4.5) * s,
                    (cy + 4.5) * s,
                    9.0 * s,
                    8,
                    srgb_rgba(0xFF, 0x7A, 0x72, 1.0),
                ));
                self.hits.push(close_hit);
            }
            self.hits.push(tile_hit);
        }

        // Centered Active App Name beneath tiles
        let title = self
            .apps
            .get(self.selected)
            .map(|a| a.app_name.clone())
            .unwrap_or_default();
        scene.texts.push(
            UiTextRun::single_line(
                title,
                pill_x * s,
                (pill_y + pill_h - 32.0) * s,
                pill_w * s,
                13.0 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .centered(),
        );
    }
}
