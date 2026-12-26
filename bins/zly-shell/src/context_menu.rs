//! Context-Aware Zly Liquid Glass Desktop Right-Click Menu (`zly-menu`).
//!
//! Dynamically adapts based on what sits under the cursor (`DesktopHitTarget` via pure Ring-3 UIA):
//! - **Empty Desktop:** Clean macOS Desktop actions (New Folder, New Note, Spotlight, Terminal, Settings, Refresh)
//! - **Recycle Bin (`Geri Dönüşüm Kutusu`):** Open, Empty Recycle Bin, and **Remove from Desktop** (HKCU override!)
//! - **Any Desktop File / Folder / Shortcut:** Open, Open Terminal / Show in Explorer, Copy Path, Move to Trash, Properties
//!
//! Hold `Shift + Right-Click` anytime to open the native Windows menu!

use std::path::PathBuf;

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};
use zly_win32::DesktopHitTarget;

use crate::storage::UserSettings;
use crate::ui_kit::HitBox;

pub const CTX_MENU_W_LOGICAL: f32 = 286.0; // 242px glass menu + 22px soft shadow each side
pub const CTX_MENU_H_LOGICAL: f32 = 384.0; // Fits Empty Desktop, Recycle Bin, and File/Folder menus cleanly
const PAD_X: f32 = 22.0;
const PAD_Y: f32 = 20.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];
const TEXT_DANGER: [u8; 4] = [0xF0, 0x71, 0x78, 0xFF];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopMenuAction {
    // Empty Desktop actions
    NewFolder,
    NewTextFile,
    OpenSpotlight,
    OpenTerminal,
    OpenDesktopExplorer,
    CycleLiquidGlass,
    OpenZlySettings,
    OpenPersonalize,
    RefreshDesktop,
    // Recycle Bin item actions (shown ONLY when right-clicking Recycle Bin!)
    OpenRecycleBin,
    EmptyRecycleBin,
    RemoveRecycleBinFromDesktop,
    // File / Folder item actions (shown ONLY when right-clicking a Desktop file or folder!)
    OpenItem(PathBuf),
    OpenItemTerminal(PathBuf),
    RevealItem(PathBuf),
    CopyItemPath(PathBuf),
    DeleteItemToTrash(PathBuf),
    ItemProperties(PathBuf),
    // Multi-Selection Desktop actions (shown when 2+ Desktop items are selected!)
    OpenItems(Vec<PathBuf>),
    CopyItemPaths(Vec<PathBuf>),
    DeleteItemsToTrash(Vec<PathBuf>),
    // User-configured custom right-click command (app/file/folder with optional `{path}`)
    RunCustom {
        command: String,
        args: String,
        target_path: Option<PathBuf>,
    },
}

pub type DesktopMenuRow = HitBox<DesktopMenuAction>;

enum MenuEntry {
    Header(String),
    Item {
        label: String,
        hint: &'static str,
        glyph: u32,
        danger: bool,
        action: DesktopMenuAction,
    },
    Divider,
}

pub struct DesktopContextMenuState {
    pub target: DesktopHitTarget,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub rows: Vec<DesktopMenuRow>,
}

impl DesktopContextMenuState {
    pub fn new() -> Self {
        Self {
            target: DesktopHitTarget::EmptyDesktop,
            cursor_log: [-100.0, -100.0],
            hovered: false,
            rows: Vec::with_capacity(12),
        }
    }

    pub fn set_target(&mut self, target: DesktopHitTarget) {
        self.target = target;
        self.rows.clear();
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<DesktopMenuAction> {
        self.rows
            .iter()
            .find(|r| r.contains(lx, ly))
            .map(|r| r.action.clone())
    }

    /// Computes exact dynamic window height (logical px) for the currently visible built-in & custom items.
    pub fn preferred_height_log(&self, settings: &UserSettings) -> f32 {
        let items = self.build_entries(settings);
        let row_h = 29.0f32;
        let mut content_h = 16.0f32 + 22.0;
        for e in &items {
            content_h += match e {
                MenuEntry::Header(_) => 26.0,
                MenuEntry::Divider => 9.0,
                MenuEntry::Item { .. } => row_h + 1.0,
            };
        }
        (content_h + PAD_Y * 2.0).clamp(112.0, 560.0)
    }

    fn build_entries(&self, settings: &UserSettings) -> Vec<MenuEntry> {
        let cfg = &settings.desktop_menu;
        let mut raw: Vec<MenuEntry> = match &self.target {
            DesktopHitTarget::EmptyDesktop => {
                let mut v = Vec::with_capacity(16);
                if cfg.show_new_folder {
                    v.push(MenuEntry::Item {
                        label: "New Folder".into(),
                        hint: "",
                        glyph: 2,
                        danger: false,
                        action: DesktopMenuAction::NewFolder,
                    });
                }
                if cfg.show_new_text_file {
                    v.push(MenuEntry::Item {
                        label: "New Text Note".into(),
                        hint: "",
                        glyph: 4,
                        danger: false,
                        action: DesktopMenuAction::NewTextFile,
                    });
                }
                v.push(MenuEntry::Divider);
                if cfg.show_spotlight {
                    v.push(MenuEntry::Item {
                        label: "Spotlight Search".into(),
                        hint: "Alt+Space",
                        glyph: 1,
                        danger: false,
                        action: DesktopMenuAction::OpenSpotlight,
                    });
                }
                if cfg.show_terminal {
                    v.push(MenuEntry::Item {
                        label: "Open Terminal Here".into(),
                        hint: "",
                        glyph: 7,
                        danger: false,
                        action: DesktopMenuAction::OpenTerminal,
                    });
                }
                if cfg.show_desktop_folder {
                    v.push(MenuEntry::Item {
                        label: "Open Desktop Folder".into(),
                        hint: "",
                        glyph: 6,
                        danger: false,
                        action: DesktopMenuAction::OpenDesktopExplorer,
                    });
                }
                v.push(MenuEntry::Divider);
                if cfg.show_cycle_glass {
                    v.push(MenuEntry::Item {
                        label: "Cycle Liquid Glass".into(),
                        hint: "Glass",
                        glyph: 20,
                        danger: false,
                        action: DesktopMenuAction::CycleLiquidGlass,
                    });
                }
                if cfg.show_zly_settings {
                    v.push(MenuEntry::Item {
                        label: "Zly Settings...".into(),
                        hint: "",
                        glyph: 11,
                        danger: false,
                        action: DesktopMenuAction::OpenZlySettings,
                    });
                }
                if cfg.show_personalize {
                    v.push(MenuEntry::Item {
                        label: "Personalize Display".into(),
                        hint: "",
                        glyph: 3,
                        danger: false,
                        action: DesktopMenuAction::OpenPersonalize,
                    });
                }
                v.push(MenuEntry::Divider);
                if cfg.show_refresh {
                    v.push(MenuEntry::Item {
                        label: "Refresh Desktop".into(),
                        hint: "F5",
                        glyph: 21,
                        danger: false,
                        action: DesktopMenuAction::RefreshDesktop,
                    });
                }
                let custom: Vec<_> = cfg
                    .custom_items
                    .iter()
                    .filter(|c| c.scope.matches_empty())
                    .collect();
                if !custom.is_empty() {
                    v.push(MenuEntry::Divider);
                    for c in custom {
                        v.push(MenuEntry::Item {
                            label: c.label.clone(),
                            hint: "",
                            glyph: 42,
                            danger: false,
                            action: DesktopMenuAction::RunCustom {
                                command: c.command.clone(),
                                args: c.args.clone(),
                                target_path: None,
                            },
                        });
                    }
                }
                // Safety fallback: never display an empty menu if user toggled every item off!
                if !v.iter().any(|e| matches!(e, MenuEntry::Item { .. })) {
                    v.push(MenuEntry::Item {
                        label: "Zly Settings...".into(),
                        hint: "",
                        glyph: 11,
                        danger: false,
                        action: DesktopMenuAction::OpenZlySettings,
                    });
                }
                v
            }
            DesktopHitTarget::RecycleBin { name } => vec![
                MenuEntry::Header(name.clone()),
                MenuEntry::Item {
                    label: "Open Recycle Bin".into(),
                    hint: "Enter",
                    glyph: 2,
                    danger: false,
                    action: DesktopMenuAction::OpenRecycleBin,
                },
                MenuEntry::Item {
                    label: "Empty Recycle Bin".into(),
                    hint: "",
                    glyph: 8,
                    danger: true,
                    action: DesktopMenuAction::EmptyRecycleBin,
                },
                MenuEntry::Divider,
                MenuEntry::Item {
                    label: "Remove from Desktop".into(),
                    hint: "Override",
                    glyph: 8,
                    danger: true,
                    action: DesktopMenuAction::RemoveRecycleBinFromDesktop,
                },
                MenuEntry::Divider,
                MenuEntry::Item {
                    label: "Refresh Desktop".into(),
                    hint: "F5",
                    glyph: 21,
                    danger: false,
                    action: DesktopMenuAction::RefreshDesktop,
                },
            ],
            DesktopHitTarget::FileOrFolder { name, path, is_dir } => {
                let mut v = vec![
                    MenuEntry::Header(name.clone()),
                    MenuEntry::Item {
                        label: "Open".into(),
                        hint: "Enter",
                        glyph: if *is_dir { 2 } else { 4 },
                        danger: false,
                        action: DesktopMenuAction::OpenItem(path.clone()),
                    },
                ];
                if *is_dir && cfg.show_item_terminal {
                    v.push(MenuEntry::Item {
                        label: "Open in Terminal".into(),
                        hint: "",
                        glyph: 7,
                        danger: false,
                        action: DesktopMenuAction::OpenItemTerminal(path.clone()),
                    });
                } else if !*is_dir && cfg.show_item_reveal {
                    v.push(MenuEntry::Item {
                        label: "Show in Explorer".into(),
                        hint: "",
                        glyph: 6,
                        danger: false,
                        action: DesktopMenuAction::RevealItem(path.clone()),
                    });
                }
                if cfg.show_item_copy_path {
                    v.push(MenuEntry::Item {
                        label: "Copy Path".into(),
                        hint: "Ctrl+C",
                        glyph: 4,
                        danger: false,
                        action: DesktopMenuAction::CopyItemPath(path.clone()),
                    });
                }
                let custom: Vec<_> = cfg
                    .custom_items
                    .iter()
                    .filter(|c| c.scope.matches_item())
                    .collect();
                if !custom.is_empty() {
                    v.push(MenuEntry::Divider);
                    for c in custom {
                        v.push(MenuEntry::Item {
                            label: c.label.clone(),
                            hint: "",
                            glyph: 42,
                            danger: false,
                            action: DesktopMenuAction::RunCustom {
                                command: c.command.clone(),
                                args: c.args.clone(),
                                target_path: Some(path.clone()),
                            },
                        });
                    }
                }
                v.push(MenuEntry::Divider);
                v.push(MenuEntry::Item {
                    label: "Move to Trash".into(),
                    hint: "Del",
                    glyph: 8,
                    danger: true,
                    action: DesktopMenuAction::DeleteItemToTrash(path.clone()),
                });
                if cfg.show_item_properties {
                    v.push(MenuEntry::Item {
                        label: "Properties".into(),
                        hint: "",
                        glyph: 11,
                        danger: false,
                        action: DesktopMenuAction::ItemProperties(path.clone()),
                    });
                }
                v
            }
            DesktopHitTarget::MultipleItems { paths } => {
                let count = paths.len();
                vec![
                    MenuEntry::Header(format!("{count} items selected")),
                    MenuEntry::Item {
                        label: format!("Open All ({count})"),
                        hint: "Enter",
                        glyph: 4,
                        danger: false,
                        action: DesktopMenuAction::OpenItems(paths.clone()),
                    },
                    MenuEntry::Item {
                        label: "Copy All Paths".into(),
                        hint: "Ctrl+C",
                        glyph: 4,
                        danger: false,
                        action: DesktopMenuAction::CopyItemPaths(paths.clone()),
                    },
                    MenuEntry::Divider,
                    MenuEntry::Item {
                        label: format!("Move {count} Items to Trash"),
                        hint: "Del",
                        glyph: 8,
                        danger: true,
                        action: DesktopMenuAction::DeleteItemsToTrash(paths.clone()),
                    },
                ]
            }
        };

        // Collapse leading, trailing, or consecutive dividers cleanly
        let mut cleaned: Vec<MenuEntry> = Vec::with_capacity(raw.len());
        for entry in raw.drain(..) {
            if matches!(entry, MenuEntry::Divider) {
                let prev_is_item = cleaned
                    .last()
                    .is_some_and(|e| matches!(e, MenuEntry::Item { .. }));
                if !prev_is_item {
                    continue;
                }
            }
            cleaned.push(entry);
        }
        while matches!(cleaned.last(), Some(MenuEntry::Divider)) {
            cleaned.pop();
        }
        cleaned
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
        let pal = settings.popover_palette();
        let win_h_log = self.preferred_height_log(settings);

        scene.scale_factor = scale;
        scene.time_sec = time_sec;
        scene.cursor_px = [self.cursor_log[0] * s, self.cursor_log[1] * s];
        scene.win_anim = [anim_scale, anim_opacity, 0.0, 0.5];
        scene.win_rect_norm = win_rect_norm;
        scene.rim_optics = settings.popover_rim_optics();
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
                win_h_log * s,
            ));
        }

        let items = self.build_entries(settings);
        let row_h = 29.0f32;
        let mut content_h = 16.0f32 + 22.0; // top/bottom padding + bottom hint
        for e in &items {
            content_h += match e {
                MenuEntry::Header(_) => 26.0,
                MenuEntry::Divider => 9.0,
                MenuEntry::Item { .. } => row_h + 1.0,
            };
        }

        let mw = CTX_MENU_W_LOGICAL - PAD_X * 2.0;
        let mh = content_h.min(win_h_log - PAD_Y * 2.0);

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

        let mut y = PAD_Y + 8.0;
        let row_x = PAD_X + 7.0;
        let row_w = mw - 14.0;

        for entry in items {
            match entry {
                MenuEntry::Header(title) => {
                    scene.texts.push(
                        UiTextRun::single_line(
                            title,
                            (row_x + 10.0) * s,
                            (y + 4.0) * s,
                            (row_w - 20.0) * s,
                            11.5 * s,
                            15.0 * s,
                            TEXT_SECONDARY,
                        )
                        .bold(),
                    );
                    y += 26.0;
                }
                MenuEntry::Divider => {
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
                MenuEntry::Item {
                    label,
                    hint,
                    glyph,
                    danger,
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

                    let icon_col = if danger {
                        srgb_rgba(0xF0, 0x71, 0x78, if hov { 1.0 } else { 0.90 })
                    } else if hov {
                        srgb_rgba(0xFF, 0xFF, 0xFF, 1.0)
                    } else {
                        srgb_rgba(0xD4, 0xD4, 0xDC, 0.92)
                    };

                    scene.quads.push(UiQuad::glyph(
                        (row.x + 10.0) * s,
                        (row.y + 7.5) * s,
                        14.0 * s,
                        glyph,
                        icon_col,
                    ));

                    scene.texts.push(UiTextRun::single_line(
                        label,
                        (row.x + 32.0) * s,
                        (row.y + 6.5) * s,
                        (row.w - 80.0) * s,
                        12.6 * s,
                        16.0 * s,
                        if danger { TEXT_DANGER } else { TEXT_PRIMARY },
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
