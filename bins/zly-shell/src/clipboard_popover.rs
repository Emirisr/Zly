//! Pure Ring-3 TopBar-Harmonized Clipboard History Popover (`364px` wide, dynamic height).
//!
//! Captures the last 25 copied snippets cleanly via `GetClipboardSequenceNumber()`,
//! lets developers & analysts click any entry to re-copy immediately, pin critical
//! commands/tokens at the top, or clear unpinned items in 1 click!

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::ClipboardEntry;

use crate::storage::UserSettings;
use crate::ui_kit::{
    HitBox, POP_TEXT_PRIMARY, POP_TEXT_SECONDARY, begin_topbar_popover, draw_monolith_sep,
    draw_popover_button, draw_popover_card, draw_popover_divider,
};

pub const CLIP_W_LOGICAL: f32 = 364.0;
pub const CLIP_H_LOGICAL: f32 = 456.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardAction {
    CopyEntry(usize),
    TogglePin(usize),
    ClearUnpinned,
}

pub type ClipHit = HitBox<ClipboardAction>;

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

    /// Exact dynamic top-to-bottom height strictly matching rendered rows (zero dead gaps!).
    pub fn preferred_height_log(entry_count: usize) -> f32 {
        let n = entry_count.min(7);
        let header_h = 46.0;
        if n == 0 {
            header_h + 54.0
        } else {
            (header_h + n as f32 * 50.0 + (n.saturating_sub(1)) as f32 * 7.0 + 14.0)
                .min(CLIP_H_LOGICAL)
                .ceil()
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
        self.hits.clear();

        let s = scale;
        let total_h = Self::preferred_height_log(entries.len());
        let mix = settings.popover_glass_mix();
        let style = begin_topbar_popover(
            scene,
            scale,
            time_sec,
            self.cursor_log,
            [anim_scale, anim_opacity, 0.0, 0.0],
            win_rect_norm,
            settings,
            mix,
            dcomp_active,
            CLIP_W_LOGICAL,
            total_h,
        );
        let pal = style.pal;

        let px = 14.0;
        let inner_w = CLIP_W_LOGICAL - px * 2.0;

        // Header
        scene.quads.push(UiQuad::glyph(
            px * s,
            15.5 * s,
            14.0 * s,
            37,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.95),
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "Clipboard History".to_owned(),
                (px + 21.0) * s,
                13.5 * s,
                190.0 * s,
                13.5 * s,
                18.0 * s,
                POP_TEXT_PRIMARY,
            )
            .bold(),
        );

        let clr_r = ClipHit {
            x: CLIP_W_LOGICAL - px - 60.0,
            y: 10.5,
            w: 60.0,
            h: 24.0,
            action: ClipboardAction::ClearUnpinned,
        };
        let clr_hov = self.hovered && clr_r.contains(self.cursor_log[0], self.cursor_log[1]);
        draw_popover_button(
            scene, s, &style, clr_r.x, clr_r.y, clr_r.w, clr_r.h, "Clear", 11.0, clr_hov, false,
        );
        self.hits.push(clr_r);

        draw_popover_divider(scene, s, &style, px, 40.0, inner_w);

        if entries.is_empty() {
            scene.texts.push(
                UiTextRun::single_line(
                    "Copy any text to capture it here".to_owned(),
                    px * s,
                    60.0 * s,
                    inner_w * s,
                    12.0 * s,
                    16.0 * s,
                    POP_TEXT_SECONDARY,
                )
                .centered(),
            );
            return;
        }

        let mut y = 46.0;
        let row_h = 50.0;
        let max_rows = 7usize;
        for (idx, entry) in entries.iter().take(max_rows).enumerate() {
            if idx > 0 {
                draw_monolith_sep(scene, s, &style, px, y - 3.5, inner_w);
            }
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

            draw_popover_card(scene, s, &style, px, y, inner_w, row_h, 9.0, row_hov, entry.pinned);

            scene.texts.push(UiTextRun::single_line(
                entry.preview.clone(),
                (px + 11.0) * s,
                (y + 8.0) * s,
                (inner_w - pin_w - 34.0) * s,
                12.0 * s,
                16.0 * s,
                POP_TEXT_PRIMARY,
            ));

            let meta = format!(
                "{} chars · {} ln · {}",
                entry.chars, entry.lines, entry.time_label
            );
            scene.texts.push(UiTextRun::single_line(
                meta,
                (px + 11.0) * s,
                (y + 28.0) * s,
                (inner_w - pin_w - 34.0) * s,
                10.5 * s,
                14.0 * s,
                POP_TEXT_SECONDARY,
            ));

            draw_popover_button(
                scene,
                s,
                &style,
                pin_r.x,
                pin_r.y,
                pin_r.w,
                pin_r.h,
                if entry.pinned { "Pinned" } else { "Pin" },
                10.5,
                pin_hov,
                entry.pinned,
            );

            self.hits.push(pin_r);
            self.hits.push(copy_r);
            y += row_h + 7.0;
        }
    }
}
