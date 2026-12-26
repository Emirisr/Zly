//! Dynamic TopBar Overflow Popover supporting both:
//! - **Tray Grid (`O2`):** Windows-tray style compact 4-column icon grid + live hover label footer
//! - **List Menu (`O1`):** Vertical icon + title + live readout dropdown rows
//!
//! Uses `begin_topbar_popover` (`PopoverStyle` flat zero-gradient matte/smoked glass) so it
//! matches the user's Popover Theme and TopBar seamlessly.

use zly_gpu::{FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};

use crate::icons::AsyncIconLoader;
use crate::storage::{TopBarOverflowStyle, UserSettings};
use crate::topbar::{TopBarAction, TopBarOverflowItem};
use crate::ui_kit::{
    HitBox, POP_TEXT_PRIMARY, POP_TEXT_SECONDARY, begin_topbar_popover, draw_popover_card,
    draw_popover_divider,
};

pub const OVERFLOW_DEFAULT_W_LOGICAL: f32 = 216.0;
pub const OVERFLOW_DEFAULT_H_LOGICAL: f32 = 120.0;

pub type OverflowHitRect = HitBox<TopBarAction>;

pub struct TopBarOverflowState {
    pub items: Vec<TopBarOverflowItem>,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hit_rects: Vec<OverflowHitRect>,
}

impl TopBarOverflowState {
    pub fn new() -> Self {
        Self {
            items: Vec::with_capacity(16),
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hit_rects: Vec::with_capacity(16),
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<TopBarAction> {
        self.hit_rects
            .iter()
            .find(|r| r.contains(lx, ly))
            .map(|r| r.action)
    }

    pub fn preferred_size_log(&self, style: TopBarOverflowStyle) -> (f32, f32) {
        let count = self.items.len().max(1);
        match style {
            TopBarOverflowStyle::TrayGrid | TopBarOverflowStyle::InlinePager => {
                let cols = count.min(4);
                let rows = count.div_ceil(cols).min(6);
                let cell = 44.0f32;
                let gap = 6.0f32;
                let pad = 10.0f32;
                let grid_w = cols as f32 * cell + (cols.saturating_sub(1)) as f32 * gap;
                let w = (grid_w + pad * 2.0).max(168.0);
                let grid_h = rows as f32 * cell + (rows.saturating_sub(1)) as f32 * gap;
                // Grid + divider (9px) + hover footer (24px) + bottom pad (8px)
                let h = pad + grid_h + 9.0 + 24.0 + 8.0;
                (w.ceil(), h.ceil())
            }
            TopBarOverflowStyle::DropdownList => {
                let vis = count.min(12);
                let max_chars = self
                    .items
                    .iter()
                    .take(12)
                    .map(|it| {
                        let extra = if it.value_hint.is_empty() {
                            0
                        } else {
                            it.value_hint.chars().count() + 4
                        };
                        it.label.chars().count() + extra
                    })
                    .max()
                    .unwrap_or(18);
                let w = (max_chars as f32 * 6.8 + 56.0).clamp(236.0, 316.0);
                let h = 16.0 + vis as f32 * 32.0;
                (w.ceil(), h.ceil())
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_scene(
        &mut self,
        renderer: &GlassRenderer,
        icon_loader: &mut AsyncIconLoader,
        scale: f32,
        settings: &UserSettings,
        win_rect_norm: [f32; 4],
        dcomp_active: bool,
        time_sec: f32,
        anim_scale: f32,
        anim_opacity: f32,
        scene: &mut UiScene,
    ) {
        self.hit_rects.clear();

        let s = scale;
        let overflow_style = settings.topbar_overflow_style;
        let (total_w, total_h) = self.preferred_size_log(overflow_style);
        let glass_mix = settings.popover_glass_mix();
        let style = begin_topbar_popover(
            scene,
            scale,
            time_sec,
            self.cursor_log,
            [anim_scale, anim_opacity, 0.0, 0.0],
            win_rect_norm,
            settings,
            glass_mix,
            dcomp_active,
            total_w,
            total_h,
        );
        let pal = style.pal;

        if self.items.is_empty() {
            scene.texts.push(
                UiTextRun::single_line(
                    "All modules fit on Top Bar".to_owned(),
                    10.0 * s,
                    (total_h * 0.5 - 8.0) * s,
                    (total_w - 20.0) * s,
                    11.6 * s,
                    15.0 * s,
                    POP_TEXT_SECONDARY,
                )
                .centered(),
            );
            return;
        }

        match overflow_style {
            TopBarOverflowStyle::TrayGrid | TopBarOverflowStyle::InlinePager => {
                let count = self.items.len();
                let cols = count.min(4);
                let cell = 44.0f32;
                let gap = 6.0f32;
                let grid_w = cols as f32 * cell + (cols.saturating_sub(1)) as f32 * gap;
                let start_x = ((total_w - grid_w) * 0.5).floor();
                let start_y = 10.0f32;

                let mut hovered_footer: Option<String> = None;

                for (i, item) in self.items.iter().take(24).enumerate() {
                    let col = i % cols;
                    let row = i / cols;
                    let bx = start_x + col as f32 * (cell + gap);
                    let by = start_y + row as f32 * (cell + gap);
                    let hit = OverflowHitRect {
                        x: bx,
                        y: by,
                        w: cell,
                        h: cell,
                        action: item.action,
                    };
                    let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
                    if hov {
                        hovered_footer = Some(if item.value_hint.is_empty() {
                            item.label.clone()
                        } else {
                            format!("{} · {}", item.label, item.value_hint)
                        });
                    }
                    draw_popover_card(
                        scene,
                        s,
                        &style,
                        bx,
                        by,
                        cell,
                        cell,
                        9.0,
                        hov,
                        item.active,
                    );

                    // Real sprite icon for custom shortcuts, or crisp SDF glyph for built-in modules
                    if let Some(ref icon_key) = item.icon_key {
                        if let Some(atlas_slot) = renderer.get_icon(icon_key) {
                            scene.icon_sprites.push(UiSprite {
                                rect: [
                                    (bx + 10.0) * s,
                                    (by + 10.0) * s,
                                    24.0 * s,
                                    24.0 * s,
                                ],
                                uv_rect: atlas_slot.uv_rect,
                                clip_rect: FULL_CLIP,
                                params: [5.0 * s, 1.0, 0.0, 0.0],
                            });
                        } else {
                            icon_loader.request_icon(icon_key);
                            scene.quads.push(UiQuad::glyph(
                                (bx + 13.0) * s,
                                (by + 13.0) * s,
                                18.0 * s,
                                item.glyph,
                                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.96),
                            ));
                        }
                    } else {
                        let glyph_col = if item.active {
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0)
                        } else if hov {
                            srgb_rgba(0xF4, 0xF4, 0xF5, 1.0)
                        } else {
                            srgb_rgba(0xD8, 0xD8, 0xE2, 0.94)
                        };
                        scene.quads.push(UiQuad::glyph(
                            (bx + 13.0) * s,
                            (by + 13.0) * s,
                            18.0 * s,
                            item.glyph,
                            glyph_col,
                        ));
                    }

                    // Active dot indicator for live states (recording / focus timer / keep awake)
                    if item.active {
                        scene.quads.push(UiQuad::squircle(
                            (bx + cell - 9.0) * s,
                            (by + 5.0) * s,
                            4.5 * s,
                            4.5 * s,
                            2.25 * s,
                            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0),
                            [0.0; 4],
                            0.0,
                            0.0,
                        ));
                    }
                    self.hit_rects.push(hit);
                }

                let rows = count.min(24).div_ceil(cols);
                let div_y = start_y + rows as f32 * cell + (rows.saturating_sub(1)) as f32 * gap + 5.0;
                draw_popover_divider(scene, s, &style, 10.0, div_y, total_w - 20.0);

                let footer_txt = hovered_footer.unwrap_or_else(|| {
                    if count == 1 {
                        "1 overflow module".to_owned()
                    } else {
                        format!("{count} overflow modules")
                    }
                });
                let footer_col = if hovered_footer_is_active(&self.cursor_log, &self.hit_rects, self.hovered) {
                    POP_TEXT_PRIMARY
                } else {
                    POP_TEXT_SECONDARY
                };
                scene.texts.push(
                    UiTextRun::single_line(
                        footer_txt,
                        10.0 * s,
                        (div_y + 7.0) * s,
                        (total_w - 20.0) * s,
                        11.2 * s,
                        15.0 * s,
                        footer_col,
                    )
                    .centered(),
                );
            }
            TopBarOverflowStyle::DropdownList => {
                let rx = 7.0f32;
                let rw = total_w - 14.0;
                let row_h = 30.0f32;
                let mut y = 8.0f32;

                for item in self.items.iter().take(12) {
                    let hit = OverflowHitRect {
                        x: rx,
                        y,
                        w: rw,
                        h: row_h,
                        action: item.action,
                    };
                    let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
                    if hov || item.active {
                        draw_popover_card(
                            scene,
                            s,
                            &style,
                            hit.x,
                            hit.y,
                            hit.w,
                            hit.h,
                            7.0,
                            hov,
                            item.active,
                        );
                    }

                    if let Some(ref icon_key) = item.icon_key {
                        if let Some(atlas_slot) = renderer.get_icon(icon_key) {
                            scene.icon_sprites.push(UiSprite {
                                rect: [
                                    (hit.x + 8.0) * s,
                                    (hit.y + 7.0) * s,
                                    16.0 * s,
                                    16.0 * s,
                                ],
                                uv_rect: atlas_slot.uv_rect,
                                clip_rect: FULL_CLIP,
                                params: [3.5 * s, 1.0, 0.0, 0.0],
                            });
                        } else {
                            icon_loader.request_icon(icon_key);
                            scene.quads.push(UiQuad::glyph(
                                (hit.x + 9.0) * s,
                                (hit.y + 8.0) * s,
                                14.0 * s,
                                item.glyph,
                                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.96),
                            ));
                        }
                    } else {
                        scene.quads.push(UiQuad::glyph(
                            (hit.x + 9.0) * s,
                            (hit.y + 8.0) * s,
                            14.0 * s,
                            item.glyph,
                            if item.active {
                                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 1.0)
                            } else if hov {
                                srgb_rgba(0xF4, 0xF4, 0xF5, 1.0)
                            } else {
                                srgb_rgba(0x84, 0x84, 0x8E, 0.95)
                            },
                        ));
                    }

                    let has_hint = !item.value_hint.is_empty();
                    let hint_w = if has_hint {
                        (item.value_hint.chars().count() as f32 * 6.6 + 8.0).clamp(48.0, 140.0)
                    } else {
                        0.0
                    };
                    let label_w = if has_hint {
                        (rw - 42.0 - hint_w).max(80.0)
                    } else {
                        rw - 38.0
                    };
                    scene.texts.push(
                        UiTextRun::single_line(
                            item.label.clone(),
                            (hit.x + 32.0) * s,
                            (hit.y + 7.0) * s,
                            label_w * s,
                            12.2 * s,
                            16.0 * s,
                            POP_TEXT_PRIMARY,
                        )
                        .with_clip([
                            (hit.x + 30.0) * s,
                            hit.y * s,
                            (hit.x + 32.0 + label_w) * s,
                            (hit.y + hit.h) * s,
                        ]),
                    );
                    if has_hint {
                        scene.texts.push(
                            UiTextRun::single_line(
                                item.value_hint.clone(),
                                (hit.x + rw - hint_w - 8.0) * s,
                                (hit.y + 7.5) * s,
                                hint_w * s,
                                11.0 * s,
                                15.0 * s,
                                POP_TEXT_SECONDARY,
                            )
                            .right()
                            .with_clip([
                                (hit.x + rw - hint_w - 10.0) * s,
                                hit.y * s,
                                (hit.x + rw - 6.0) * s,
                                (hit.y + hit.h) * s,
                            ]),
                        );
                    }
                    self.hit_rects.push(hit);
                    y += row_h + 2.0;
                }
            }
        }
    }
}

fn hovered_footer_is_active(
    cursor: &[f32; 2],
    hits: &[OverflowHitRect],
    hovered: bool,
) -> bool {
    hovered && hits.iter().any(|r| r.contains(cursor[0], cursor[1]))
}
