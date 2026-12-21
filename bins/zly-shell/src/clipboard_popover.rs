//! Pure Ring-3 Liquid Glass Clipboard History Popover (`364 x 448` logical px).
//!
//! Captures the last 25 copied snippets cleanly via `GetClipboardSequenceNumber()`,
//! lets developers & analysts click any entry to re-copy immediately, pin critical
//! commands/tokens at the top, or clear unpinned items in 1 click!

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::ClipboardEntry;

use crate::storage::UserSettings;

pub const CLIP_W_LOGICAL: f32 = 364.0;
pub const CLIP_H_LOGICAL: f32 = 448.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardAction {
    CopyEntry(usize),
    TogglePin(usize),
    ClearUnpinned,
}

#[derive(Debug, Clone, Copy)]
pub struct ClipHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: ClipboardAction,
}

impl ClipHit {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct ClipboardPopoverState {
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hits: Vec<ClipHit>,
}

impl ClipboardPopoverState {
    pub fn new() -> Self {
        Self {
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hits: Vec::with_capacity(20),
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<ClipboardAction> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action)
    }

    pub fn preferred_height_log(entry_count: usize) -> f32 {
        let n = entry_count.min(7);
        if n == 0 {
            136.0
        } else {
            (46.0 + n as f32 * 57.0 + 10.0).min(CLIP_H_LOGICAL)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_scene(
        &mut self,
        scale: f32,
        settings: &UserSettings,
        entries: &[ClipboardEntry],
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
        let total_h = Self::preferred_height_log(entries.len());
        let w = CLIP_W_LOGICAL * s;
        let h = total_h * s;
        let mix = settings.popover_glass_mix();
        let pal = settings.palette();
        let card_a = 1.0 - mix * 0.56;
        let bdr = if mix > 0.12 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.14)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
        };

        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.cursor_px = [self.cursor_log[0] * s, self.cursor_log[1] * s];
        scene.win_anim = [anim_scale, anim_opacity, 0.0, 0.0];
        scene.win_rect_norm = win_rect_norm;
        scene.glass_mode = if mix > 0.005 { 1 } else { 0 };
        scene.glass_mix = mix;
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
            if mix > 0.005 { 1.0 } else { 0.0 },
        ));

        let px = 14.0;
        let inner_w = CLIP_W_LOGICAL - px * 2.0;

        // Header
        scene.quads.push(UiQuad::glyph(
            px * s,
            16.0 * s,
            14.0 * s,
            37,
            srgb_rgba(0xF4, 0xF4, 0xF5, 0.92),
        ));
        scene.texts.push(UiTextRun::single_line(
            "Clipboard History".to_owned(),
            (px + 20.0) * s,
            13.5 * s,
            190.0 * s,
            14.0 * s,
            19.0 * s,
            TEXT_PRIMARY,
        ));

        // Clear button
        let clr_r = ClipHit {
            x: CLIP_W_LOGICAL - px - 64.0,
            y: 11.0,
            w: 64.0,
            h: 24.0,
            action: ClipboardAction::ClearUnpinned,
        };
        let clr_hov = self.hovered && clr_r.contains(self.cursor_log[0], self.cursor_log[1]);
        scene.quads.push(UiQuad::squircle(
            clr_r.x * s,
            clr_r.y * s,
            clr_r.w * s,
            clr_r.h * s,
            6.0 * s,
            if clr_hov {
                srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.92)
            } else {
                srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
            },
            bdr,
            1.0 * s,
            0.0,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "Clear".to_owned(),
                clr_r.x * s,
                (clr_r.y + 4.5) * s,
                clr_r.w * s,
                11.0 * s,
                15.0 * s,
                TEXT_PRIMARY,
            )
            .centered(),
        );
        self.hits.push(clr_r);

        if entries.is_empty() {
            scene.texts.push(
                UiTextRun::single_line(
                    "Copy any text to capture it here".to_owned(),
                    px * s,
                    74.0 * s,
                    inner_w * s,
                    12.5 * s,
                    17.0 * s,
                    TEXT_SECONDARY,
                )
                .centered(),
            );
            return;
        }

        let mut y = 46.0;
        let row_h = 50.0;
        let max_rows = 7usize;
        for (idx, entry) in entries.iter().take(max_rows).enumerate() {
            let pin_w = 50.0;
            let copy_r = ClipHit {
                x: px,
                y,
                w: inner_w - pin_w - 14.0,
                h: row_h,
                action: ClipboardAction::CopyEntry(idx),
            };
            let pin_r = ClipHit {
                x: px + inner_w - pin_w - 8.0,
                y: y + 12.0,
                w: pin_w,
                h: 26.0,
                action: ClipboardAction::TogglePin(idx),
            };
            let row_hov = self.hovered && copy_r.contains(self.cursor_log[0], self.cursor_log[1]);
            let pin_hov = self.hovered && pin_r.contains(self.cursor_log[0], self.cursor_log[1]);

            scene.quads.push(UiQuad::squircle(
                px * s,
                y * s,
                inner_w * s,
                row_h * s,
                8.0 * s,
                if row_hov {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.90)
                } else {
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
                },
                if entry.pinned {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.55)
                } else {
                    bdr
                },
                1.0 * s,
                0.0,
            ));

            scene.texts.push(UiTextRun::single_line(
                entry.preview.clone(),
                (px + 10.0) * s,
                (y + 8.0) * s,
                (inner_w - pin_w - 22.0) * s,
                12.0 * s,
                16.0 * s,
                TEXT_PRIMARY,
            ));

            let meta = format!(
                "{} chars · {} ln · {}",
                entry.chars, entry.lines, entry.time_label
            );
            scene.texts.push(UiTextRun::single_line(
                meta,
                (px + 10.0) * s,
                (y + 28.0) * s,
                (inner_w - pin_w - 22.0) * s,
                10.5 * s,
                14.0 * s,
                TEXT_SECONDARY,
            ));

            scene.quads.push(UiQuad::squircle(
                pin_r.x * s,
                pin_r.y * s,
                pin_r.w * s,
                pin_r.h * s,
                6.0 * s,
                if entry.pinned {
                    srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.96)
                } else if pin_hov {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.92)
                } else {
                    srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 0.65)
                },
                bdr,
                1.0 * s,
                0.0,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    if entry.pinned { "Pinned" } else { "Pin" }.to_owned(),
                    pin_r.x * s,
                    (pin_r.y + 5.5) * s,
                    pin_r.w * s,
                    10.5 * s,
                    14.0 * s,
                    if entry.pinned { TEXT_PRIMARY } else { TEXT_SECONDARY },
                )
                .centered(),
            );

            self.hits.push(pin_r);
            self.hits.push(copy_r);
            y += row_h + 7.0;
        }
    }
}
