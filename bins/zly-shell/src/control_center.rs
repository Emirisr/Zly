//! Focused Liquid Glass Control Center Popover (`336 x 426` logical px).
//!
//! ZERO DUPLICATION: Strictly Visual Appearance & Shell Layout ONLY!
//! (Sound & Volume live in Sound & Mixer; Network lives in Network & Bluetooth;
//! Hardware Telemetry lives in Hardware Monitor; Keep Screen Awake is its own standalone module!)

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};

use crate::storage::{SurfaceTheme, ThemePalette, UserSettings};

pub const CC_W_LOGICAL: f32 = 336.0;
pub const CC_H_LOGICAL: f32 = 426.0;

const TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
const TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlCenterAction {
    SetGlobalLiquidSlider,
    SetDockLiquidSlider,
    SetTopBarLiquidSlider,
    SetUnifiedTheme(SurfaceTheme),
    CycleDockStyle,
    ToggleAppHarmony,
    ToggleExternalBorders,
    OpenSettings,
}

#[derive(Debug, Clone, Copy)]
pub struct CcHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: ControlCenterAction,
}

impl CcHit {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CcDragSlider {
    GlobalLiquid,
    DockLiquid,
    TopBarLiquid,
}

pub struct ControlCenterState {
    pub cursor_log: [f32; 2],
    pub hovered: bool,
    pub dragging_slider: Option<CcDragSlider>,
    pub global_liq_track: [f32; 4],
    pub dock_liq_track: [f32; 4],
    pub topbar_liq_track: [f32; 4],
    pub hits: Vec<CcHit>,
}

impl ControlCenterState {
    pub fn new() -> Self {
        Self {
            cursor_log: [-100.0, -100.0],
            hovered: false,
            dragging_slider: None,
            global_liq_track: [0.0; 4],
            dock_liq_track: [0.0; 4],
            topbar_liq_track: [0.0; 4],
            hits: Vec::with_capacity(20),
        }
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<ControlCenterAction> {
        self.hits
            .iter()
            .find(|h| h.contains(lx, ly))
            .map(|h| h.action)
    }

    pub fn slider_frac(track: [f32; 4], lx: f32) -> f32 {
        if track[2] <= 1.0 {
            return 0.0;
        }
        ((lx - track[0]) / track[2]).clamp(0.0, 1.0)
    }

    pub fn preferred_height_log(settings: &UserSettings) -> f32 {
        if settings.show_cc_footer {
            CC_H_LOGICAL
        } else {
            320.0
        }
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
        self.hits.clear();

        let s = scale;
        let total_h = Self::preferred_height_log(settings);
        let w = CC_W_LOGICAL * s;
        let h = total_h * s;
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
            scene.quads.push(UiQuad::backdrop_preview(w, h));
        }

        let card_a = 1.0 - glass_mix * 0.56;
        let card_bdr = if glass_mix > 0.15 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.13)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
        };

        scene.quads.push(UiQuad::squircle(
            0.0,
            0.0,
            w,
            h,
            14.0 * s,
            srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            1.0 * s,
            if glass_mix > 0.005 { 1.0 } else { 0.0 },
        ));

        let pad = 14.0f32;
        let card_w = CC_W_LOGICAL - pad * 2.0;
        let mut y = 14.0f32;

        scene.texts.push(
            UiTextRun::single_line(
                "Appearance & Shell".to_owned(),
                pad * s,
                y * s,
                200.0 * s,
                13.5 * s,
                18.0 * s,
                TEXT_PRIMARY,
            )
            .bold(),
        );
        y += 28.0;

        // 1. Global Liquid Glass %
        self.global_liq_track = self.draw_slider_card(
            scene, s, pal, pad, y, card_w,
            "Global Liquid Glass",
            if settings.liquid_percent == 0 { "Matte".into() } else { format!("{}%", settings.liquid_percent) },
            settings.global_glass_mix(),
            ControlCenterAction::SetGlobalLiquidSlider,
        );
        y += 62.0;

        // 2. Dock Liquid Glass %
        self.dock_liq_track = self.draw_slider_card(
            scene, s, pal, pad, y, card_w,
            "Dock Liquid Glass",
            if settings.dock_liquid_percent == 0 { "Matte".into() } else { format!("{}%", settings.dock_liquid_percent) },
            settings.dock_glass_mix(),
            ControlCenterAction::SetDockLiquidSlider,
        );
        y += 62.0;

        // 3. Top Bar Glass %
        self.topbar_liq_track = self.draw_slider_card(
            scene, s, pal, pad, y, card_w,
            "Top Bar Glass",
            if settings.topbar_glass_percent == 0 { "Solid".into() } else { format!("{}%", settings.topbar_glass_percent) },
            settings.topbar_glass_mix(),
            ControlCenterAction::SetTopBarLiquidSlider,
        );
        y += 62.0;

        // 4. Unified 8-Palette Global Theme Color Swatches
        scene.quads.push(UiQuad::squircle(
            pad * s,
            y * s,
            card_w * s,
            62.0 * s,
            8.0 * s,
            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
            card_bdr,
            1.0 * s,
            0.0,
        ));
        scene.texts.push(UiTextRun::single_line(
            "Global Theme Color".to_owned(),
            (pad + 12.0) * s,
            (y + 8.0) * s,
            150.0 * s,
            11.5 * s,
            15.0 * s,
            TEXT_SECONDARY,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                settings.surface_theme.label().to_owned(),
                (pad + card_w - 100.0) * s,
                (y + 8.0) * s,
                88.0 * s,
                11.5 * s,
                15.0 * s,
                TEXT_PRIMARY,
            )
            .right(),
        );

        let swatch_gap = 6.0f32;
        let swatch_w = (card_w - 24.0 - swatch_gap * 7.0) / 8.0;
        let sy = y + 29.0;
        for (i, theme) in SurfaceTheme::ALL.into_iter().enumerate() {
            let sx = pad + 12.0 + i as f32 * (swatch_w + swatch_gap);
            let active = settings.surface_theme == theme;
            let tpal = theme.palette();
            let hit = CcHit {
                x: sx,
                y: sy,
                w: swatch_w,
                h: 23.0,
                action: ControlCenterAction::SetUnifiedTheme(theme),
            };
            let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
            scene.quads.push(UiQuad::squircle(
                sx * s,
                sy * s,
                swatch_w * s,
                23.0 * s,
                5.0 * s,
                srgb_rgba(tpal.elevated[0], tpal.elevated[1], tpal.elevated[2], 1.0),
                if active {
                    srgb_rgba(tpal.accent[0], tpal.accent[1], tpal.accent[2], 1.0)
                } else if hov {
                    srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
                } else {
                    srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
                },
                if active { 1.8 * s } else { 1.0 * s },
                0.0,
            ));
            self.hits.push(hit);
        }
        y += 72.0;

        // 5. Optional 2x2 Shell Layout Tiles (toggleable in Settings!)
        if settings.show_cc_footer {
            let tile_gap = 8.0f32;
            let tile_w = (card_w - tile_gap) * 0.5;
            let tile_h = 34.0f32;
            let tiles = [
                (
                    settings.dock_style.label(),
                    settings.dock_style.is_full_width(),
                    ControlCenterAction::CycleDockStyle,
                ),
                (
                    "App Harmony",
                    settings.dock_app_harmony,
                    ControlCenterAction::ToggleAppHarmony,
                ),
                (
                    "Theme App Frames",
                    settings.style_external_windows,
                    ControlCenterAction::ToggleExternalBorders,
                ),
                ("Zly Settings", false, ControlCenterAction::OpenSettings),
            ];

            for (i, (label, on, action)) in tiles.into_iter().enumerate() {
                let col = (i % 2) as f32;
                let row = (i / 2) as f32;
                let tx = pad + col * (tile_w + tile_gap);
                let ty = y + row * (tile_h + tile_gap);
                let hit = CcHit {
                    x: tx,
                    y: ty,
                    w: tile_w,
                    h: tile_h,
                    action,
                };
                let hov = self.hovered && hit.contains(self.cursor_log[0], self.cursor_log[1]);
                let fill = if hov {
                    srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], (card_a + 0.16).min(1.0))
                } else if on {
                    srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], (card_a + 0.10).min(1.0))
                } else {
                    srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a)
                };
                let bdr = if on {
                    srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.72)
                } else if hov {
                    srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
                } else {
                    card_bdr
                };
                scene.quads.push(UiQuad::squircle(
                    tx * s,
                    ty * s,
                    tile_w * s,
                    tile_h * s,
                    6.0 * s,
                    fill,
                    bdr,
                    1.0 * s,
                    0.0,
                ));
                scene.texts.push(
                    UiTextRun::single_line(
                        label.to_owned(),
                        tx * s,
                        (ty + 9.0) * s,
                        tile_w * s,
                        11.8 * s,
                        16.0 * s,
                        if on || hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
                    )
                    .centered(),
                );
                self.hits.push(hit);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_card(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        pal: ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        title: &str,
        value_label: String,
        frac: f32,
        slider_action: ControlCenterAction,
    ) -> [f32; 4] {
        let card_h = 54.0f32;
        let card_a = 1.0 - scene.glass_mix * 0.56;
        let card_bdr = if scene.glass_mix > 0.15 {
            srgb_rgba(0xFF, 0xFF, 0xFF, 0.13)
        } else {
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0)
        };
        scene.quads.push(UiQuad::squircle(
            x * s,
            y * s,
            w * s,
            card_h * s,
            8.0 * s,
            srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
            card_bdr,
            1.0 * s,
            0.0,
        ));
        scene.texts.push(UiTextRun::single_line(
            title.to_owned(),
            (x + 12.0) * s,
            (y + 8.0) * s,
            (w - 90.0) * s,
            11.8 * s,
            15.0 * s,
            TEXT_PRIMARY,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                value_label,
                (x + w - 82.0) * s,
                (y + 8.0) * s,
                70.0 * s,
                11.5 * s,
                15.0 * s,
                TEXT_SECONDARY,
            )
            .right(),
        );

        let tx = x + 12.0;
        let ty = y + 34.0;
        let tw = w - 24.0;
        let th = 6.0;

        scene.quads.push(UiQuad::squircle(
            tx * s,
            ty * s,
            tw * s,
            th * s,
            3.0 * s,
            srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 1.0),
            srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 1.0),
            1.0 * s,
            0.0,
        ));

        let f = frac.clamp(0.0, 1.0);
        let fill_w = (tw * f).clamp(0.0, tw);
        if fill_w > 1.0 {
            scene.quads.push(UiQuad::squircle(
                tx * s,
                ty * s,
                fill_w * s,
                th * s,
                3.0 * s,
                srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.88),
                [0.0; 4],
                0.0,
                0.0,
            ));
        }

        let thumb_sz = 12.0f32;
        let thumb_x = tx + (tw - thumb_sz) * f;
        let thumb_y = ty + (th - thumb_sz) * 0.5;
        scene.quads.push(UiQuad::squircle(
            thumb_x * s,
            thumb_y * s,
            thumb_sz * s,
            thumb_sz * s,
            6.0 * s,
            srgb_rgba(0xF4, 0xF4, 0xF8, 1.0),
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.90),
            1.2 * s,
            0.0,
        ));

        self.hits.push(CcHit {
            x: tx - 4.0,
            y: ty - 10.0,
            w: tw + 8.0,
            h: th + 20.0,
            action: slider_action,
        });
        [tx, ty, tw, th]
    }
}
