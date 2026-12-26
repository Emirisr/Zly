//! Zly Dual-Mode Mission Control & Window Manager (`Alt + \``, Top Bar `Windows`, or 3/4-Finger Touchpad Swipe Up).
//!
//! Customizable via Settings OR live 1-click segmented switch right in the header:
//! - `LivePreview` (Default — Approach 3): Real-time 60–240Hz GPU-to-GPU DWM live window previews
//!   with zero CPU copy, responsive 2–4 column grid, clean app footer, hover close (`×`), and
//!   graceful Retina icon fallback for minimized windows.
//! - `IconCards` (Approach 1): Ultra-fast `<1ms`, minimal-RAM compact glass hub with 256×256 native icons.
//! - Built-in 1-click BSP Auto-Tile + Quick Snap (`Left`, `Right`, `Center`, `Max`, `Desktop`).

use zly_gpu::{FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, UiTextRun, srgb_rgba};
use zly_win32::{LiveThumbPlacement, RunningAppInfo, WindowSnapMode};

use crate::icons::AsyncIconLoader;
use crate::storage::{MissionControlStyle, UserSettings};
use crate::ui_kit::HitBox;

pub const SWITCHER_W_LOGICAL: f32 = 780.0;
pub const SWITCHER_H_LOGICAL: f32 = 236.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitcherAction {
    FocusApp(isize),
    CloseApp(isize),
    TileAllBsp,
    SnapSelected(WindowSnapMode),
    MinimizeAll,
    SetStyle(MissionControlStyle),
}

pub type SwitcherHit = HitBox<SwitcherAction>;

pub struct SwitcherState {
    pub apps: Vec<RunningAppInfo>,
    pub selected: usize,
    pub width_log: f32,
    pub height_log: f32,
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub hits: Vec<SwitcherHit>,
    /// Physical client coordinates for real-time GPU-to-GPU DWM live window thumbnails.
    pub live_thumb_placements: Vec<LiveThumbPlacement>,
    /// HWNDs confirmed to have an active live DWM thumbnail (others show clean Retina icon fallback).
    pub live_thumb_ok: Vec<isize>,
}

impl SwitcherState {
    pub fn new() -> Self {
        Self {
            apps: Vec::new(),
            selected: 0,
            width_log: SWITCHER_W_LOGICAL,
            height_log: SWITCHER_H_LOGICAL,
            cursor_log: [-100.0, -100.0],
            hovered: false,
            hits: Vec::with_capacity(40),
            live_thumb_placements: Vec::with_capacity(12),
            live_thumb_ok: Vec::with_capacity(12),
        }
    }

    /// Computes optimal logical `(width, height)` for the active `MissionControlStyle` and monitor.
    pub fn preferred_size_log(
        &self,
        style: MissionControlStyle,
        mon_w_log: f32,
        mon_h_log: f32,
    ) -> (f32, f32) {
        match style {
            MissionControlStyle::IconCards => (
                SWITCHER_W_LOGICAL.min((mon_w_log - 48.0).max(560.0)),
                SWITCHER_H_LOGICAL,
            ),
            MissionControlStyle::LivePreview => {
                let n = self.apps.len().clamp(1, 12);
                let cols = if n <= 2 {
                    2
                } else if n <= 6 {
                    3
                } else {
                    4
                };
                let rows = (n + cols - 1) / cols;
                let max_w = (mon_w_log - 84.0).clamp(780.0, 1120.0);
                let max_h = (mon_h_log - 128.0).clamp(320.0, 620.0);
                let want_w = (cols as f32 * 268.0 + 76.0).clamp(780.0, max_w);
                let want_h = (rows as f32 * 192.0 + 116.0).clamp(320.0, max_h);
                (want_w, want_h)
            }
        }
    }

    pub fn refresh(&mut self, apps: Vec<RunningAppInfo>) {
        self.apps = apps;
        self.live_thumb_ok.clear();
        if self.apps.is_empty() {
            self.selected = 0;
        } else if self.selected >= self.apps.len() {
            self.selected = 0;
        }
    }

    pub fn step_selection(&mut self, delta: isize) {
        if self.apps.is_empty() {
            return;
        }
        let len = self.apps.len() as isize;
        self.selected = ((self.selected as isize + delta).rem_euclid(len)) as usize;
    }

    pub fn selected_hwnd(&self) -> Option<isize> {
        self.apps.get(self.selected).map(|a| a.hwnd)
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<SwitcherAction> {
        // Check close buttons first (higher priority over parent card!)
        if let Some(h) = self
            .hits
            .iter()
            .find(|h| matches!(h.action, SwitcherAction::CloseApp(_)) && h.contains(lx, ly))
        {
            return Some(h.action);
        }
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action)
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
        scene: &mut UiScene,
    ) {
        scene.quads.clear();
        scene.icon_sprites.clear();
        scene.preview_sprite = None;
        scene.genie_sprite = None;
        scene.texts.clear();
        scene.caret = None;
        self.hits.clear();
        self.live_thumb_placements.clear();

        let s = scale;
        let glass_mix = settings.popover_glass_mix();
        let pal = settings.popover_palette();
        let w_log = self.width_log.max(520.0);
        let h_log = self.height_log.max(200.0);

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

        if !dcomp_active {
            scene.quads.push(UiQuad::backdrop_preview(w_log * s, h_log * s));
        }

        let pad_x = 14.0f32;
        let pad_y = 12.0f32;
        let pill_x = pad_x;
        let pill_y = pad_y;
        let pill_w = w_log - pad_x * 2.0;
        let pill_h = h_log - pad_y * 2.0;

        // 1. Calm Flat Neutral Carbon / Liquid Glass Mission Control Shell (zero gradients!)
        scene.quads.push(UiQuad::flat_glass_panel(
            pill_x * s,
            pill_y * s,
            pill_w * s,
            pill_h * s,
            18.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 0.96),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            1.0 * s,
            if glass_mix > 0.005 { 1.0 } else { 0.0 },
        ));

        // 2. Unified Header: Title + Count + Live/Icons Segmented Switch + WM Actions
        let count_label = match self.apps.len() {
            0 => "Mission Control".to_owned(),
            1 => "Mission Control · 1 window".to_owned(),
            n => format!("Mission Control · {n} windows"),
        };
        scene.texts.push(
            UiTextRun::single_line(
                count_label,
                (pill_x + 20.0) * s,
                (pill_y + 15.0) * s,
                220.0 * s,
                13.0 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );

        // Right-aligned calm unified WM buttons (all identical height `26px` & matte style!)
        let wm_btns = [
            ("Auto-Tile", 74.0f32, SwitcherAction::TileAllBsp),
            ("Left", 50.0, SwitcherAction::SnapSelected(WindowSnapMode::LeftHalf)),
            ("Right", 54.0, SwitcherAction::SnapSelected(WindowSnapMode::RightHalf)),
            ("Center", 58.0, SwitcherAction::SnapSelected(WindowSnapMode::Center75)),
            ("Max", 46.0, SwitcherAction::SnapSelected(WindowSnapMode::Maximize)),
            ("Desktop", 64.0, SwitcherAction::MinimizeAll),
        ];
        let mut bx = pill_x + pill_w - 18.0;
        let btn_a = if glass_mix > 0.15 { 0.72 } else { 1.0 };
        for (label, bw, act) in wm_btns.into_iter().rev() {
            bx -= bw;
            let hit = SwitcherHit {
                x: bx,
                y: pill_y + 11.0,
                w: bw,
                h: 26.0,
                action: act,
            };
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            scene.quads.push(UiQuad::squircle(
                hit.x * s,
                hit.y * s,
                hit.w * s,
                hit.h * s,
                7.0 * s,
                if hov {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], btn_a)
                } else {
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], btn_a)
                },
                if hov {
                    srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
                } else {
                    srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
                },
                1.0 * s,
                0.0,
            ));
            scene.texts.push(
                UiTextRun::single_line(
                    label.to_owned(),
                    hit.x * s,
                    (hit.y + 5.5) * s,
                    hit.w * s,
                    11.5 * s,
                    15.0 * s,
                    if hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
                )
                .centered(),
            );
            self.hits.push(hit);
            bx -= 6.0;
        }

        // Quick 1-click Live / Icons segmented toggle — anchored cleanly to the left of Auto-Tile
        // with guaranteed 10px breathing room so it NEVER overlaps header buttons at any width!
        let seg_h = 26.0f32;
        let seg_w = 112.0f32;
        let seg_x = (bx - seg_w - 4.0).max(pill_x + 204.0);
        let seg_y = pill_y + 11.0;
        if seg_x + seg_w <= bx + 1.0 {
            scene.quads.push(UiQuad::squircle(
                seg_x * s,
                seg_y * s,
                seg_w * s,
                seg_h * s,
                7.0 * s,
                srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.92),
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.90),
                1.0 * s,
                0.0,
            ));
            for (idx, (lbl, mode)) in [
                ("Live", MissionControlStyle::LivePreview),
                ("Icons", MissionControlStyle::IconCards),
            ]
            .into_iter()
            .enumerate()
            {
                let sw = (seg_w - 4.0) * 0.5;
                let sx = seg_x + 2.0 + idx as f32 * sw;
                let hit = SwitcherHit {
                    x: sx,
                    y: seg_y + 2.0,
                    w: sw,
                    h: seg_h - 4.0,
                    action: SwitcherAction::SetStyle(mode),
                };
                let active = settings.mission_control_style == mode;
                let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
                if active || hov {
                    scene.quads.push(UiQuad::squircle(
                        hit.x * s,
                        hit.y * s,
                        hit.w * s,
                        hit.h * s,
                        5.5 * s,
                        if active {
                            srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 1.0)
                        } else {
                            srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.65)
                        },
                        if active {
                            srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
                        } else {
                            [0.0; 4]
                        },
                        if active { 1.0 * s } else { 0.0 },
                        0.0,
                    ));
                }
                scene.texts.push(
                    UiTextRun::single_line(
                        lbl.to_owned(),
                        hit.x * s,
                        (hit.y + 4.0) * s,
                        hit.w * s,
                        11.5 * s,
                        15.0 * s,
                        if active || hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
                    )
                    .centered(),
                );
                self.hits.push(hit);
            }
        }

        // Hairline divider
        scene.quads.push(UiQuad::squircle(
            (pill_x + 18.0) * s,
            (pill_y + 46.0) * s,
            (pill_w - 36.0) * s,
            1.0 * s,
            0.0,
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.90),
            [0.0; 4],
            0.0,
            0.0,
        ));

        if self.apps.is_empty() {
            scene.texts.push(
                UiTextRun::single_line(
                    "No Open Windows".to_owned(),
                    pill_x * s,
                    (pill_y + pill_h * 0.54) * s,
                    pill_w * s,
                    13.0 * s,
                    18.0 * s,
                    TEXT_SECONDARY,
                )
                .centered(),
            );
            return;
        }

        match settings.mission_control_style {
            MissionControlStyle::LivePreview => {
                self.build_live_preview_grid(
                    renderer,
                    icon_loader,
                    s,
                    pal,
                    pill_x,
                    pill_y,
                    pill_w,
                    pill_h,
                    scene,
                );
            }
            MissionControlStyle::IconCards => {
                self.build_icon_cards_row(
                    renderer,
                    icon_loader,
                    s,
                    pal,
                    glass_mix,
                    pill_x,
                    pill_y,
                    pill_w,
                    pill_h,
                    scene,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_live_preview_grid(
        &mut self,
        renderer: &GlassRenderer,
        icon_loader: &mut AsyncIconLoader,
        s: f32,
        pal: crate::storage::ThemePalette,
        pill_x: f32,
        pill_y: f32,
        pill_w: f32,
        pill_h: f32,
        scene: &mut UiScene,
    ) {
        let shown = self.apps.len().min(12);
        let cols: usize = if shown <= 2 {
            shown.max(1)
        } else if shown <= 6 {
            3
        } else {
            4
        };
        let rows: usize = (shown + cols - 1) / cols;
        let area_x = pill_x + 18.0;
        let area_y = pill_y + 58.0;
        let area_w = pill_w - 36.0;
        let area_h = (pill_h - 92.0).max(120.0);
        let gap = 12.0f32;
        let raw_card_w = (area_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32;
        let card_w = if shown == 1 { raw_card_w.min(420.0) } else { raw_card_w };
        let grid_total_w = cols as f32 * card_w + (cols.saturating_sub(1) as f32) * gap;
        let grid_start_x = area_x + (area_w - grid_total_w) * 0.5;
        let card_h = ((area_h - gap * (rows.saturating_sub(1) as f32)) / rows as f32).clamp(132.0, 214.0);

        for (i, app) in self.apps.iter().take(shown).enumerate() {
            let col = i % cols;
            let row = i / cols;
            let cx = grid_start_x + col as f32 * (card_w + gap);
            let cy = area_y + row as f32 * (card_h + gap);
            let card_hit = SwitcherHit {
                x: cx,
                y: cy,
                w: card_w,
                h: card_h,
                action: SwitcherAction::FocusApp(app.hwnd),
            };
            let hov = self.hovered && card_hit.contains(self.cursor_log[0], self.cursor_log[1]);
            let is_sel = i == self.selected;

            scene.quads.push(UiQuad::squircle(
                cx * s,
                cy * s,
                card_w * s,
                card_h * s,
                12.0 * s,
                if hov {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], 0.96)
                } else {
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], 0.92)
                },
                if is_sel || hov {
                    srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
                } else {
                    srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.92)
                },
                if is_sel { 1.4 * s } else { 1.0 * s },
                0.0,
            ));

            let foot_h = 34.0f32;
            let pv_x = cx + 6.0;
            let pv_y = cy + 6.0;
            let pv_w = (card_w - 12.0).max(40.0);
            let pv_h = (card_h - foot_h - 10.0).max(40.0);

            // Recessed dark preview well (DwmRegisterThumbnail composites live 60-240Hz right inside!)
            scene.quads.push(UiQuad::squircle(
                pv_x * s,
                pv_y * s,
                pv_w * s,
                pv_h * s,
                8.0 * s,
                srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.98),
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.65),
                1.0 * s,
                0.0,
            ));

            if !app.is_minimized {
                self.live_thumb_placements.push(LiveThumbPlacement {
                    src_hwnd: app.hwnd,
                    dest_rect: [
                        ((pv_x + 2.0) * s).round() as i32,
                        ((pv_y + 2.0) * s).round() as i32,
                        ((pv_x + pv_w - 2.0) * s).round() as i32,
                        ((pv_y + pv_h - 2.0) * s).round() as i32,
                    ],
                    opacity: 255,
                });
            }

            // Crisp icon fallback for minimized windows (or headless offscreen audits!)
            if app.is_minimized || !self.live_thumb_ok.contains(&app.hwnd) {
                let isz = 46.0f32.min(pv_h - 26.0);
                let ix = pv_x + (pv_w - isz) * 0.5;
                let iy = pv_y + (pv_h - isz) * 0.5 - if app.is_minimized { 6.0 } else { 0.0 };
                if let Some(slot) = renderer.get_icon(&app.icon_key) {
                    scene.icon_sprites.push(UiSprite {
                        rect: [ix * s, iy * s, isz * s, isz * s],
                        uv_rect: slot.uv_rect,
                        clip_rect: FULL_CLIP,
                        params: [10.0 * s, 1.0, 0.0, 0.0],
                    });
                } else {
                    icon_loader.request_icon(&app.icon_key);
                }
                if app.is_minimized {
                    scene.texts.push(
                        UiTextRun::single_line(
                            "Minimized".to_owned(),
                            pv_x * s,
                            (iy + isz + 6.0) * s,
                            pv_w * s,
                            11.0 * s,
                            14.0 * s,
                            TEXT_SECONDARY,
                        )
                        .centered(),
                    );
                }
            }

            // Footer bar (strictly outside `rcDestination` so live DWM thumbnail NEVER overlaps text/close!)
            let fy = cy + card_h - foot_h + 6.0;
            if let Some(slot) = renderer.get_icon(&app.icon_key) {
                scene.icon_sprites.push(UiSprite {
                    rect: [(cx + 9.0) * s, (fy + 1.0) * s, 18.0 * s, 18.0 * s],
                    uv_rect: slot.uv_rect,
                    clip_rect: FULL_CLIP,
                    params: [4.0 * s, 1.0, 0.0, 0.0],
                });
            } else {
                icon_loader.request_icon(&app.icon_key);
            }

            let close_reserve = if hov { 26.0 } else { 10.0 };
            scene.texts.push(
                UiTextRun::single_line(
                    app.app_name.clone(),
                    (cx + 33.0) * s,
                    (fy + 2.0) * s,
                    (card_w - 38.0 - close_reserve).max(40.0) * s,
                    12.0 * s,
                    15.0 * s,
                    TEXT_PRIMARY,
                )
                .bold(),
            );

            if hov {
                let close_hit = SwitcherHit {
                    x: cx + card_w - 26.0,
                    y: fy - 1.0,
                    w: 20.0,
                    h: 20.0,
                    action: SwitcherAction::CloseApp(app.hwnd),
                };
                let c_hov = close_hit.contains(self.cursor_log[0], self.cursor_log[1]);
                scene.quads.push(UiQuad::squircle(
                    close_hit.x * s,
                    close_hit.y * s,
                    close_hit.w * s,
                    close_hit.h * s,
                    6.0 * s,
                    if c_hov {
                        srgb_rgba(0x45, 0x1E, 0x22, 0.96)
                    } else {
                        srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], 0.96)
                    },
                    if c_hov {
                        srgb_rgba(0x88, 0x36, 0x3C, 1.0)
                    } else {
                        srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
                    },
                    1.0 * s,
                    0.0,
                ));
                scene.quads.push(UiQuad::glyph(
                    (close_hit.x + 5.5) * s,
                    (close_hit.y + 5.5) * s,
                    9.0 * s,
                    8,
                    if c_hov {
                        srgb_rgba(0xF0, 0x71, 0x78, 1.0)
                    } else {
                        srgb_rgba(0xA1, 0xA1, 0xAA, 1.0)
                    },
                ));
                self.hits.push(close_hit);
            }

            self.hits.push(card_hit);
        }

        // Bottom active window full title readout
        if let Some(sel_app) = self.apps.get(self.selected) {
            scene.texts.push(
                UiTextRun::single_line(
                    sel_app.title.clone(),
                    (pill_x + 20.0) * s,
                    (pill_y + pill_h - 24.0) * s,
                    (pill_w - 40.0) * s,
                    11.5 * s,
                    15.0 * s,
                    TEXT_SECONDARY,
                )
                .centered(),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_icon_cards_row(
        &mut self,
        renderer: &GlassRenderer,
        icon_loader: &mut AsyncIconLoader,
        s: f32,
        pal: crate::storage::ThemePalette,
        glass_mix: f32,
        pill_x: f32,
        pill_y: f32,
        pill_w: f32,
        pill_h: f32,
        scene: &mut UiScene,
    ) {
        let shown = self.apps.len().min(8);
        let tile_sz = 76.0f32;
        let gap = 12.0f32;
        let content_w = shown as f32 * tile_sz + (shown.saturating_sub(1)) as f32 * gap;
        let start_x = pill_x + (pill_w - content_w) * 0.5;
        let tile_y = pill_y + 66.0;

        for (i, app) in self.apps.iter().take(shown).enumerate() {
            let tx = start_x + i as f32 * (tile_sz + gap);
            let tile_hit = SwitcherHit {
                x: tx,
                y: tile_y,
                w: tile_sz,
                h: tile_sz + 24.0,
                action: SwitcherAction::FocusApp(app.hwnd),
            };
            let hov = self.hovered && tile_hit.contains(self.cursor_log[0], self.cursor_log[1]);
            let is_sel = i == self.selected;

            if is_sel || hov {
                let tile_a = if glass_mix > 0.15 { 0.62 } else { 0.96 };
                scene.quads.push(UiQuad::squircle(
                    tx * s,
                    tile_y * s,
                    tile_sz * s,
                    tile_sz * s,
                    14.0 * s,
                    if hov {
                        srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], tile_a)
                    } else {
                        srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], tile_a)
                    },
                    if is_sel {
                        srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
                    } else {
                        srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
                    },
                    1.2 * s,
                    0.0,
                ));
            }

            let icon_sz = 54.0f32;
            let ix = tx + (tile_sz - icon_sz) * 0.5;
            let iy = tile_y + (tile_sz - icon_sz) * 0.5;
            if let Some(slot) = renderer.get_icon(&app.icon_key) {
                scene.icon_sprites.push(UiSprite {
                    rect: [ix * s, iy * s, icon_sz * s, icon_sz * s],
                    uv_rect: slot.uv_rect,
                    clip_rect: FULL_CLIP,
                    params: [12.0 * s, 1.0, 0.0, 0.0],
                });
            } else {
                icon_loader.request_icon(&app.icon_key);
                scene.quads.push(UiQuad::squircle(
                    ix * s,
                    iy * s,
                    icon_sz * s,
                    icon_sz * s,
                    12.0 * s,
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], 1.0),
                    srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
                    1.0 * s,
                    0.0,
                ));
            }

            if hov {
                let cx = tx + tile_sz - 16.0;
                let cy = tile_y - 2.0;
                let close_hit = SwitcherHit {
                    x: cx,
                    y: cy,
                    w: 18.0,
                    h: 18.0,
                    action: SwitcherAction::CloseApp(app.hwnd),
                };
                scene.quads.push(UiQuad::squircle(
                    cx * s,
                    cy * s,
                    18.0 * s,
                    18.0 * s,
                    9.0 * s,
                    srgb_rgba(0x45, 0x1E, 0x22, 0.96),
                    srgb_rgba(0x88, 0x36, 0x3C, 1.0),
                    1.0 * s,
                    0.0,
                ));
                scene.quads.push(UiQuad::glyph(
                    (cx + 5.0) * s,
                    (cy + 5.0) * s,
                    8.0 * s,
                    8,
                    srgb_rgba(0xF0, 0x71, 0x78, 1.0),
                ));
                self.hits.push(close_hit);
            }

            scene.texts.push(
                UiTextRun::single_line(
                    app.app_name.clone(),
                    (tx - 4.0) * s,
                    (tile_y + tile_sz + 6.0) * s,
                    (tile_sz + 8.0) * s,
                    11.5 * s,
                    15.0 * s,
                    if is_sel || hov {
                        TEXT_PRIMARY
                    } else {
                        TEXT_SECONDARY
                    },
                )
                .centered(),
            );
            self.hits.push(tile_hit);
        }

        if let Some(sel_app) = self.apps.get(self.selected) {
            scene.texts.push(
                UiTextRun::single_line(
                    sel_app.title.clone(),
                    (pill_x + 20.0) * s,
                    (pill_y + pill_h - 24.0) * s,
                    (pill_w - 40.0) * s,
                    11.5 * s,
                    15.0 * s,
                    TEXT_SECONDARY,
                )
                .centered(),
            );
        }
    }
}
