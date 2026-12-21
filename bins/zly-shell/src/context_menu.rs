//! Zly Liquid Glass Desktop Right-Click Context Menu (`zly-menu`).
//!
//! Replaces Windows 11's clunky Desktop right-click menu with an instant (< 2ms),
//! GPU-rendered macOS Tahoe 3D Liquid Glass menu (hold `Shift + Right-Click` anytime
//! to open the native Windows menu).

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};

use crate::storage::UserSettings;

pub const CTX_MENU_W_LOGICAL: f32 = 286.0; // 242px glass menu + 22px soft shadow each side
pub const CTX_MENU_H_LOGICAL: f32 = 412.0; // 372px glass menu + 20px soft shadow top/bottom
const PAD_X: f32 = 22.0;
const PAD_Y: f32 = 20.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x94, 0x94, 0xA0, 0xFF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopMenuAction {
    NewFolder,
    NewTextFile,
    OpenSpotlight,
    OpenTerminal,
    OpenDesktopExplorer,
    CycleLiquidGlass,
    ToggleRecycleBin,
    OpenZlySettings,
    OpenPersonalize,
    RefreshDesktop,
}

#[derive(Debug, Clone, Copy)]
pub struct DesktopMenuRow {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: DesktopMenuAction,
}

impl DesktopMenuRow {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct DesktopContextMenuState {
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub rows: Vec<DesktopMenuRow>,
}

impl DesktopContextMenuState {
    pub fn new() -> Self {
        Self {
            cursor_log: [-100.0, -100.0],
            hovered: false,
            rows: Vec::with_capacity(12),
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<DesktopMenuAction> {
        self.rows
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
        self.rows.clear();

        let s = scale;
        let glass_mix = settings.popover_glass_mix();
        let pal = settings.palette();

        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.cursor_px = [self.cursor_log[0] * s, self.cursor_log[1] * s];
        scene.win_anim = [anim_scale, anim_opacity, 0.0, 0.5];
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
                CTX_MENU_W_LOGICAL * s,
                CTX_MENU_H_LOGICAL * s,
            ));
        }

        let mw = CTX_MENU_W_LOGICAL - PAD_X * 2.0;
        let mh = CTX_MENU_H_LOGICAL - PAD_Y * 2.0;

        // 3D Sculpted Liquid Glass Menu Capsule (tight 4.5px optical rim + soft 3D shadow!)
        scene.quads.push(UiQuad::glass_capsule(
            PAD_X * s,
            PAD_Y * s,
            mw * s,
            mh * s,
            14.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            1.0 * s,
            if glass_mix > 0.005 { 1.0 } else { 0.0 },
        ));

        enum Entry {
            Item {
                label: &'static str,
                hint: &'static str,
                glyph: u32,
                action: DesktopMenuAction,
            },
            Divider,
        }

        let rb_hidden = zly_win32::Win32Shell::is_recycle_bin_hidden();
        let items = [
            Entry::Item {
                label: "New Folder",
                hint: "",
                glyph: 2,
                action: DesktopMenuAction::NewFolder,
            },
            Entry::Item {
                label: "New Text Note",
                hint: "",
                glyph: 4,
                action: DesktopMenuAction::NewTextFile,
            },
            Entry::Divider,
            Entry::Item {
                label: "Spotlight Search",
                hint: "Alt+Space",
                glyph: 1,
                action: DesktopMenuAction::OpenSpotlight,
            },
            Entry::Item {
                label: "Open Terminal Here",
                hint: "",
                glyph: 7,
                action: DesktopMenuAction::OpenTerminal,
            },
            Entry::Item {
                label: "Open Desktop Folder",
                hint: "",
                glyph: 6,
                action: DesktopMenuAction::OpenDesktopExplorer,
            },
            Entry::Divider,
            Entry::Item {
                label: "Cycle Liquid Glass",
                hint: "Glass",
                glyph: 20,
                action: DesktopMenuAction::CycleLiquidGlass,
            },
            Entry::Item {
                label: if rb_hidden {
                    "Show Recycle Bin"
                } else {
                    "Hide Recycle Bin"
                },
                hint: if rb_hidden { "Hidden" } else { "Desktop" },
                glyph: 8,
                action: DesktopMenuAction::ToggleRecycleBin,
            },
            Entry::Item {
                label: "Zly Settings...",
                hint: "",
                glyph: 11,
                action: DesktopMenuAction::OpenZlySettings,
            },
            Entry::Item {
                label: "Personalize Display",
                hint: "",
                glyph: 3,
                action: DesktopMenuAction::OpenPersonalize,
            },
            Entry::Divider,
            Entry::Item {
                label: "Refresh Desktop",
                hint: "F5",
                glyph: 21,
                action: DesktopMenuAction::RefreshDesktop,
            },
        ];

        let mut y = PAD_Y + 8.0;
        let row_x = PAD_X + 7.0;
        let row_w = mw - 14.0;
        let row_h = 29.0;

        for entry in items {
            match entry {
                Entry::Divider => {
                    scene.quads.push(UiQuad::squircle(
                        (PAD_X + 12.0) * s,
                        (y + 4.0) * s,
                        (mw - 24.0) * s,
                        1.0 * s,
                        0.0,
                        if glass_mix > 0.10 {
                            srgb_rgba(0xFF, 0xFF, 0xFF, 0.13)
                        } else {
                            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
                        },
                        [0.0; 4],
                        0.0,
                        0.0,
                    ));
                    y += 9.0;
                }
                Entry::Item {
                    label,
                    hint,
                    glyph,
                    action,
                } => {
                    let row = DesktopMenuRow {
                        x: row_x,
                        y,
                        w: row_w,
                        h: row_h,
                        action,
                    };
                    let hov = self.hovered && row.contains(self.cursor_log[0], self.cursor_log[1]);
                    if hov {
                        let ha = if glass_mix > 0.08 { 0.44 } else { 1.0 };
                        scene.quads.push(UiQuad::squircle(
                            row.x * s,
                            row.y * s,
                            row.w * s,
                            row.h * s,
                            7.0 * s,
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], ha),
                            if glass_mix > 0.08 {
                                srgb_rgba(0xFF, 0xFF, 0xFF, 0.18)
                            } else {
                                srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
                            },
                            1.0 * s,
                            0.0,
                        ));
                    }

                    scene.quads.push(UiQuad::glyph(
                        (row.x + 10.0) * s,
                        (row.y + 7.5) * s,
                        14.0 * s,
                        glyph,
                        if hov {
                            srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
                        } else {
                            srgb_rgba(0xD4, 0xD4, 0xDC, 0.92)
                        },
                    ));

                    scene.texts.push(UiTextRun::single_line(
                        label.to_owned(),
                        (row.x + 32.0) * s,
                        (row.y + 6.5) * s,
                        (row.w - 92.0) * s,
                        12.6 * s,
                        16.0 * s,
                        TEXT_PRIMARY,
                    ));

                    if !hint.is_empty() {
                        scene.texts.push(
                            UiTextRun::single_line(
                                hint.to_owned(),
                                (row.x + row.w - 66.0) * s,
                                (row.y + 7.0) * s,
                                56.0 * s,
                                11.0 * s,
                                15.0 * s,
                                TEXT_SECONDARY,
                            )
                            .right(),
                        );
                    }

                    self.rows.push(row);
                    y += row_h + 1.0;
                }
            }
        }

        // Subtle bottom escape-hatch hint
        scene.texts.push(
            UiTextRun::single_line(
                "Shift + Right-Click for Windows menu".to_owned(),
                PAD_X * s,
                (PAD_Y + mh - 20.0) * s,
                mw * s,
                10.2 * s,
                13.0 * s,
                TEXT_SECONDARY,
            )
            .centered(),
        );
    }
}
