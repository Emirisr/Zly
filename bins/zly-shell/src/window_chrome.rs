//! Floating macOS Liquid Glass Traffic-Light Window Controls (`● ● ●`) Overlay.
//!
//! Tracks the currently active foreground Windows 11 application window via
//! `DWMWA_EXTENDED_FRAME_BOUNDS` with ZERO DLL injection, neatly overlaying Windows'
//! native `─ □ ×` buttons with authentic Apple macOS Traffic-Light controls:
//! - Red (`×`): Close Window (`WM_CLOSE`)
//! - Yellow (`−`): True 12x24 Curved macOS Genie Minimize into Dock!
//! - Green (`+`): Toggle Maximize / Restore

use zly_gpu::{UiQuad, UiScene, srgb_rgba};

use crate::storage::UserSettings;

pub const CHROME_W_LOGICAL: f32 = 136.0; // Covers Windows' native 138px caption button strip cleanly!
pub const CHROME_H_LOGICAL: f32 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeAction {
    Close,
    MinimizeGenie,
    MaximizeToggle,
}

#[derive(Debug, Clone, Copy)]
pub struct ChromeHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: ChromeAction,
}

impl ChromeHit {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct WindowChromeState {
    pub target_hwnd: isize,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hits: Vec<ChromeHit>,
}

impl WindowChromeState {
    pub fn new() -> Self {
        Self {
            target_hwnd: 0,
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hits: Vec::with_capacity(3),
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<ChromeAction> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action)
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
        self.hits.clear();

        let s = scale;
        let glass_mix = settings.global_glass_mix().min(0.65);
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

        // Sleek pill covering Windows' native caption controls on the active app's top-right corner
        let pill_w = 78.0f32;
        let pill_h = 24.0f32;
        let pill_x = CHROME_W_LOGICAL - pill_w - 6.0;
        let pill_y = (CHROME_H_LOGICAL - pill_h) * 0.5;

        // Opaque backdrop strip right behind the native `- [] X` glyphs so Windows glyphs don't peek through
        scene.quads.push(UiQuad::squircle(
            0.0,
            0.0,
            CHROME_W_LOGICAL * s,
            CHROME_H_LOGICAL * s,
            6.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            [0.0; 4],
            0.0,
            0.0,
        ));

        // Inner sculpted macOS Traffic-Light capsule
        scene.quads.push(UiQuad::squircle(
            pill_x * s,
            pill_y * s,
            pill_w * s,
            pill_h * s,
            12.0 * s,
            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], 1.0),
            if self.hovered {
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.22)
            } else {
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
            },
            1.0 * s,
            if glass_mix > 0.05 { 0.55 } else { 0.0 },
        ));

        // Iconic macOS Traffic Lights: Red (Close) · Yellow (Genie Minimize) · Green (Maximize)
        let dots = [
            (0xFFu8, 0x5Fu8, 0x56u8, 8u32, ChromeAction::Close),
            (0xFF, 0xBD, 0x2E, 9u32, ChromeAction::MinimizeGenie),
            (0x27, 0xC9, 0x3F, 10u32, ChromeAction::MaximizeToggle),
        ];

        for (di, (r, g, b, glyph_kind, act)) in dots.into_iter().enumerate() {
            let cx = pill_x + 17.0 + di as f32 * 22.0;
            let cy = pill_y + pill_h * 0.5;
            let dsz = 12.0f32;
            let dx = cx - dsz * 0.5;
            let dy = cy - dsz * 0.5;

            let hit = ChromeHit {
                x: dx - 4.0,
                y: 0.0,
                w: dsz + 8.0,
                h: CHROME_H_LOGICAL,
                action: act,
            };
            let dot_hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);

            scene.quads.push(UiQuad::squircle(
                dx * s,
                dy * s,
                dsz * s,
                dsz * s,
                (dsz * 0.5) * s,
                srgb_rgba(r, g, b, if self.hovered { 1.0 } else { 0.92 }),
                srgb_rgba(0x00, 0x00, 0x00, 0.22),
                0.65 * s,
                0.0,
            ));

            if self.hovered {
                scene.quads.push(UiQuad::glyph(
                    (dx + 2.5) * s,
                    (dy + 2.5) * s,
                    7.0 * s,
                    glyph_kind,
                    srgb_rgba(0x24, 0x0E, 0x08, if dot_hov { 1.0 } else { 0.78 }),
                ));
            }
            self.hits.push(hit);
        }
    }
}
