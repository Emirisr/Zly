//! TopBar-Harmonized System & Power Dropdown Menu (`252px` wide, dynamic height).
//!
//! Opens when clicking/right-clicking the Top Bar `Z` logo or right-clicking Top Bar `Settings`.
//! Shares the exact TopBar gradient glass language and flows dynamically from top to bottom.

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};

use crate::storage::UserSettings;
use crate::ui_kit::{
    HitBox, POP_TEXT_DANGER, POP_TEXT_PRIMARY, begin_topbar_popover, draw_popover_card,
    draw_popover_divider,
};

pub const POWER_MENU_W_LOGICAL: f32 = 252.0;
pub const POWER_MENU_H_LOGICAL: f32 = 290.0;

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

pub type PowerMenuRow = HitBox<PowerMenuAction>;

enum PowerEntry {
    Item(&'static str, u32, bool, PowerMenuAction),
    Divider,
}

const POWER_ENTRIES: [PowerEntry; 10] = [
    PowerEntry::Item("Zly Settings...", 11, false, PowerMenuAction::OpenZlySettings),
    PowerEntry::Item("Windows Settings", 3, false, PowerMenuAction::OpenWindowsSettings),
    PowerEntry::Item("Task Manager", 25, false, PowerMenuAction::OpenTaskManager),
    PowerEntry::Divider,
    PowerEntry::Item("Lock Screen", 31, false, PowerMenuAction::LockScreen),
    PowerEntry::Item("Sleep", 9, false, PowerMenuAction::Sleep),
    PowerEntry::Item("Restart", 21, false, PowerMenuAction::Restart),
    PowerEntry::Item("Shut Down", 26, true, PowerMenuAction::ShutDown),
    PowerEntry::Divider,
    PowerEntry::Item("Quit Zly (Restore Windows)", 8, true, PowerMenuAction::QuitZly),
];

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

    pub fn preferred_height_log() -> f32 {
        let row_h = 30.0f32;
        POWER_ENTRIES
            .iter()
            .fold(16.0f32, |acc, e| {
                acc + match e {
                    PowerEntry::Divider => 9.0,
                    PowerEntry::Item(..) => row_h + 1.0,
                }
            })
            .ceil()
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
        self.rows.clear();

        let s = scale;
        let total_h = Self::preferred_height_log();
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
            POWER_MENU_W_LOGICAL,
            total_h,
        );

        let row_h = 30.0f32;
        let rx = 7.0f32;
        let rw = POWER_MENU_W_LOGICAL - 14.0;
        let mut y = 8.0f32;

        for e in &POWER_ENTRIES {
            match *e {
                PowerEntry::Divider => {
                    draw_popover_divider(scene, s, &style, 12.0, y + 4.0, POWER_MENU_W_LOGICAL - 24.0);
                    y += 9.0;
                }
                PowerEntry::Item(label, glyph, danger, action) => {
                    let row = PowerMenuRow {
                        x: rx,
                        y,
                        w: rw,
                        h: row_h,
                        action,
                    };
                    let hov = self.hovered && row.contains(self.cursor_log[0], self.cursor_log[1]);
                    if hov {
                        draw_popover_card(scene, s, &style, row.x, row.y, row.w, row.h, 7.0, true, false);
                    }
                    scene.quads.push(UiQuad::glyph(
                        (row.x + 10.0) * s,
                        (row.y + 8.0) * s,
                        14.0 * s,
                        glyph,
                        if danger {
                            srgb_rgba(POP_TEXT_DANGER[0], POP_TEXT_DANGER[1], POP_TEXT_DANGER[2], 0.96)
                        } else if hov {
                            srgb_rgba(0xF4, 0xF4, 0xF5, 1.0)
                        } else {
                            srgb_rgba(0x84, 0x84, 0x8E, 0.95)
                        },
                    ));
                    scene.texts.push(UiTextRun::single_line(
                        label.to_owned(),
                        (row.x + 32.0) * s,
                        (row.y + 7.0) * s,
                        (row.w - 40.0) * s,
                        12.4 * s,
                        16.0 * s,
                        if danger { POP_TEXT_DANGER } else { POP_TEXT_PRIMARY },
                    ));
                    self.rows.push(row);
                    y += row_h + 1.0;
                }
            }
        }
    }
}
