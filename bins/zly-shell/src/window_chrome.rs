//! Seamless Pixel-Matched macOS Window Controls Replacement (`● ● ●`).
//!
//! Completely erases Windows 11's native `─ □ ×` caption strip on ANY active app
//! (Chrome, Antigravity, File Explorer, Discord, WhatsApp, Notepad, Light or Dark) by
//! live-sampling the app's EXACT 5-point median titlebar RGB right beside the buttons
//! (ZERO black tape! ZERO white capsule border! ZERO seam! ZERO overlap with Chrome tabs
//! or Antigravity's `File` menu!) and rendering ONLY the 3 pure Apple macOS Traffic-Light
//! circles (`● ● ●`: Green Maximize · Yellow 12x24 Genie Minimize · Red Close) directly
//! on the app's own titlebar surface!

use zly_gpu::{UiQuad, UiScene, srgb_rgba};

use crate::storage::UserSettings;

// Exactly covers Windows 11's native 138px x 30px `─ □ ×` caption strip seamlessly!
pub const CHROME_W_LOGICAL: f32 = 138.0;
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
    /// Exact live-sampled RGB color of the active app's own titlebar!
    pub sampled_bg_rgb: [u8; 3],
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hits: Vec<ChromeHit>,
}

impl WindowChromeState {
    pub fn new() -> Self {
        Self {
            target_hwnd: 0,
            sampled_bg_rgb: [0x20, 0x20, 0x24],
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
        _settings: &UserSettings,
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
        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.cursor_px = [self.cursor_log[0] * s, self.cursor_log[1] * s];
        scene.win_anim = [1.0, 1.0, 0.0, 0.5];
        scene.win_rect_norm = win_rect_norm;
        scene.glass_mode = 0;
        scene.glass_mix = 0.0;
        scene.clear_color = if dcomp_active {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.03, 0.03, 0.04, 1.0]
        };

        // 1. 100% seamless live-sampled titlebar match erasing Windows' `─ □ ×` glyphs completely!
        //    (ZERO black strip, ZERO white outline, ZERO box — blends invisibly into Chrome,
        //    Antigravity, Explorer, Discord, Notepad, Light or Dark apps!)
        let bg = self.sampled_bg_rgb;
        scene.quads.push(UiQuad::squircle(
            0.0,
            0.0,
            CHROME_W_LOGICAL * s,
            CHROME_H_LOGICAL * s,
            4.0 * s,
            srgb_rgba(bg[0], bg[1], bg[2], 1.0),
            [0.0; 4],
            0.0,
            0.0,
        ));

        // 2. Pure Apple macOS Traffic Lights (`● ● ●`) resting directly on the matched titlebar!
        //    Order on right edge: Green (Maximize) · Yellow (12x24 Genie Minimize) · Red (Close at outer corner)
        let dots = [
            (0x27u8, 0xC9u8, 0x3Fu8, 10u32, ChromeAction::MaximizeToggle),
            (0xFF, 0xBD, 0x2E, 9u32, ChromeAction::MinimizeGenie),
            (0xFF, 0x5F, 0x56, 8u32, ChromeAction::Close),
        ];

        let dsz = 12.5f32;
        let gap = 9.0f32;
        let group_w = dsz * 3.0 + gap * 2.0;
        let start_x = CHROME_W_LOGICAL - group_w - 14.0;
        let cy = CHROME_H_LOGICAL * 0.5;

        for (di, (r, g, b, glyph_kind, act)) in dots.into_iter().enumerate() {
            let dx = start_x + di as f32 * (dsz + gap);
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
                0.6 * s,
                0.0,
            ));

            if self.hovered {
                scene.quads.push(UiQuad::glyph(
                    (dx + 2.75) * s,
                    (dy + 2.75) * s,
                    7.0 * s,
                    glyph_kind,
                    srgb_rgba(0x24, 0x0E, 0x08, if dot_hov { 1.0 } else { 0.78 }),
                ));
            }
            self.hits.push(hit);
        }
    }
}
