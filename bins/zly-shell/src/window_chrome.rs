//! Pure Transparent Apple macOS Top-Left Traffic-Light Window Controls (`● ● ●`).
//!
//! Zero black bar, zero white outline capsule — just the 3 authentic Apple macOS circular
//! Traffic Lights (identical to Zly Settings' top-left) floating directly at the top-left
//! corner of ANY active Windows 11 application (Explorer, Chrome, YouTube, Antigravity, etc.)
//! via `DWMWA_EXTENDED_FRAME_BOUNDS` with ZERO DLL injection!
//! - Red (`×`): Close Window (`WM_CLOSE`)
//! - Yellow (`−`): True 12x24 Curved macOS Genie Minimize into Dock!
//! - Green (`+`): Toggle Maximize / Restore

use zly_gpu::{UiQuad, UiScene, srgb_rgba};

use crate::storage::UserSettings;

// Tightly wraps ONLY the 3 macOS dots (12px * 3 + 8px * 2 + small 6px margin) so nothing else is blocked!
pub const CHROME_W_LOGICAL: f32 = 64.0;
pub const CHROME_H_LOGICAL: f32 = 22.0;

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
        // 100% pure transparent DirectComposition canvas — ZERO black bar, ZERO white border!
        scene.clear_color = if dcomp_active {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.03, 0.03, 0.04, 1.0]
        };

        // Authentic Apple macOS Traffic Lights: Red (Close) · Yellow (Genie Minimize) · Green (Maximize)
        // Exact same 12px diameter & 8px gap as Zly's own Settings window top-left!
        let dots = [
            (0xFFu8, 0x5Fu8, 0x56u8, 8u32, ChromeAction::Close),
            (0xFF, 0xBD, 0x2E, 9u32, ChromeAction::MinimizeGenie),
            (0x27, 0xC9, 0x3F, 10u32, ChromeAction::MaximizeToggle),
        ];

        let dsz = 12.0f32;
        let gap = 8.0f32;
        let start_x = 6.0f32;
        let cy = CHROME_H_LOGICAL * 0.5;

        for (di, (r, g, b, glyph_kind, act)) in dots.into_iter().enumerate() {
            let dx = start_x + di as f32 * (dsz + gap);
            let dy = cy - dsz * 0.5;

            let hit = ChromeHit {
                x: dx - 3.0,
                y: 0.0,
                w: dsz + 6.0,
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
                srgb_rgba(r, g, b, if self.hovered { 1.0 } else { 0.94 }),
                srgb_rgba(0x00, 0x00, 0x00, 0.24),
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
