//! Liquid Glass System & Power Dropdown Menu (`256 x 318` logical px).
//!
//! Opens when clicking/right-clicking the Top Bar `Z` logo, right-clicking Top Bar `Settings`,
//! OR right-clicking Dock `Settings` (if shown):
//! - Zly Settings...
//! - Windows Settings (`ms-settings:`)
//! - Task Manager
//! - Lock Screen · Sleep · Restart · Shut Down
//! - Quit Zly (Restore Windows Taskbar)

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};

use crate::storage::UserSettings;

pub const POWER_MENU_W_LOGICAL: f32 = 282.0;
pub const POWER_MENU_H_LOGICAL: f32 = 344.0;
const PAD_X: f32 = 16.0;
const PAD_Y: f32 = 12.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_DANGER: [u8; 4] = [0xF0, 0x71, 0x78, 0xFF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerMenuAction {
    OpenZlySettings,
    OpenWindowsSettings,
    OpenTaskManager,
    LockScreen,
    Sleep,
    Restart,
    ShutDown,
    QuitZly,
}

#[derive(Debug, Clone, Copy)]
pub struct PowerMenuRow {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: PowerMenuAction,
}

impl PowerMenuRow {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct PowerMenuState {
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub rows: Vec<PowerMenuRow>,
}

impl PowerMenuState {
    pub fn new() -> Self {
        Self {
            cursor_log: [-100.0, -100.0],
            hovered: false,
            rows: Vec::with_capacity(10),
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<PowerMenuAction> {
        self.rows
            .iter()
            .find(|r| r.contains(lx, ly))
            .map(|r| r.action)
    }

    #[allow(clippy::too_many_arguments)]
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
        scene.win_anim = [anim_scale, anim_opacity, 0.0, 0.0];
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
                POWER_MENU_W_LOGICAL * s,
                POWER_MENU_H_LOGICAL * s,
            ));
        }

        enum Entry {
            Item(&'static str, u32, bool, PowerMenuAction),
            Divider,
        }
        let entries = [
            Entry::Item("Zly Settings...", 11, false, PowerMenuAction::OpenZlySettings),
            Entry::Item("Windows Settings", 3, false, PowerMenuAction::OpenWindowsSettings),
            Entry::Item("Task Manager", 25, false, PowerMenuAction::OpenTaskManager),
            Entry::Divider,
            Entry::Item("Lock Screen", 31, false, PowerMenuAction::LockScreen),
            Entry::Item("Sleep", 9, false, PowerMenuAction::Sleep),
            Entry::Item("Restart", 21, false, PowerMenuAction::Restart),
            Entry::Item("Shut Down", 26, true, PowerMenuAction::ShutDown),
            Entry::Divider,
            Entry::Item("Quit Zly (Restore Windows)", 8, true, PowerMenuAction::QuitZly),
        ];

        let row_h = 30.0f32;
        let mw = POWER_MENU_W_LOGICAL - PAD_X * 2.0;
        let mh = entries.iter().fold(16.0f32, |acc, e| {
            acc + match e {
                Entry::Divider => 9.0,
                Entry::Item(..) => row_h + 1.0,
            }
        });

        scene.quads.push(UiQuad::glass_capsule(
            PAD_X * s,
            PAD_Y * s,
            mw * s,
            mh * s,
            12.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            1.0 * s,
            if glass_mix > 0.005 { 1.0 } else { 0.0 },
        ));

        let mut y = PAD_Y + 8.0;
        let rx = PAD_X + 7.0;
        let rw = mw - 14.0;

        for e in entries {
            match e {
                Entry::Divider => {
                    scene.quads.push(UiQuad::squircle(
                        (PAD_X + 12.0) * s,
                        (y + 4.0) * s,
                        (mw - 24.0) * s,
                        1.0 * s,
                        0.0,
                        if glass_mix > 0.12 {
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
                Entry::Item(label, glyph, danger, action) => {
                    let row = PowerMenuRow {
                        x: rx,
                        y,
                        w: rw,
                        h: row_h,
                        action,
                    };
                    let hov = self.hovered && row.contains(self.cursor_log[0], self.cursor_log[1]);
                    if hov {
                        let ha = if glass_mix > 0.08 { 0.50 } else { 1.0 };
                        scene.quads.push(UiQuad::squircle(
                            row.x * s,
                            row.y * s,
                            row.w * s,
                            row.h * s,
                            6.0 * s,
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], ha),
                            if glass_mix > 0.08 {
                                srgb_rgba(0xFF, 0xFF, 0xFF, 0.18)
                            } else {
                                srgb_rgba(
                                    pal.border_hover[0],
                                    pal.border_hover[1],
                                    pal.border_hover[2],
                                    1.0,
                                )
                            },
                            1.0 * s,
                            0.0,
                        ));
                    }
                    scene.quads.push(UiQuad::glyph(
                        (row.x + 10.0) * s,
                        (row.y + 8.0) * s,
                        14.0 * s,
                        glyph,
                        if danger {
                            srgb_rgba(0xF0, 0x71, 0x78, 0.96)
                        } else if hov {
                            srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
                        } else {
                            srgb_rgba(0xD4, 0xD4, 0xDC, 0.90)
                        },
                    ));
                    scene.texts.push(UiTextRun::single_line(
                        label.to_owned(),
                        (row.x + 32.0) * s,
                        (row.y + 7.0) * s,
                        (row.w - 40.0) * s,
                        12.4 * s,
                        16.0 * s,
                        if danger { TEXT_DANGER } else { TEXT_PRIMARY },
                    ));
                    self.rows.push(row);
                    y += row_h + 1.0;
                }
            }
        }
    }
}
