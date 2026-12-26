//! Focused TopBar-Harmonized Liquid Glass Control Center Popover (`336px` wide, dynamic height).
//!
//! ZERO DUPLICATION: Strictly Visual Appearance & Shell Layout ONLY!
//! Flows dynamically top-to-bottom with zero fixed bottom buttons or dead gaps.

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};

use crate::storage::{SurfaceTheme, UserSettings};
use crate::ui_kit::{
    HitBox, POP_TEXT_PRIMARY, POP_TEXT_SECONDARY, PopoverStyle, begin_topbar_popover,
    draw_monolith_sep, draw_popover_bar, draw_popover_button, draw_popover_card,
    draw_popover_divider, slider_frac as kit_slider_frac,
};

pub const CC_W_LOGICAL: f32 = 336.0;
pub const CC_H_LOGICAL: f32 = 424.0;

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

pub type CcHit = HitBox<ControlCenterAction>;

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
        kit_slider_frac(track, lx)
    }

    /// Exact dynamic top-to-bottom height matching rendered content (zero dead vertical gap).
    pub fn preferred_height_log(settings: &UserSettings) -> f32 {
        let mut h: f32 = 14.0 + 30.0; // Top pad + header + divider
        h += 54.0 + 8.0; // Global Liquid Glass
        h += 54.0 + 8.0; // Dock Liquid Glass
        h += 54.0 + 8.0; // Top Bar Glass
        h += 62.0; // Global Theme Swatches
        if settings.show_cc_footer {
            h += 10.0 + 32.0 + 8.0 + 32.0; // 2x2 dynamic tiles
        }
        (h + 14.0).ceil()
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
        self.hits.clear();

        let s = scale;
        let total_h = Self::preferred_height_log(settings);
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
            CC_W_LOGICAL,
            total_h,
        );
        let pal = style.pal;

        let pad = 14.0f32;
        let card_w = CC_W_LOGICAL - pad * 2.0;
        let mut y = 14.0f32;

        scene.quads.push(UiQuad::glyph(
            pad * s,
            (y + 2.0) * s,
            14.0 * s,
            20,
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.95),
        ));
        scene.texts.push(
            UiTextRun::single_line(
                "Appearance & Shell".to_owned(),
                (pad + 21.0) * s,
                y * s,
                190.0 * s,
                13.5 * s,
                18.0 * s,
                POP_TEXT_PRIMARY,
            )
            .bold(),
        );
        scene.texts.push(
            UiTextRun::single_line(
                settings.rim_optics_preset.label().to_owned(),
                (pad + card_w - 110.0) * s,
                (y + 1.5) * s,
                110.0 * s,
                11.0 * s,
                15.0 * s,
                POP_TEXT_SECONDARY,
            )
            .right(),
        );
        y += 24.0;
        draw_popover_divider(scene, s, &style, pad, y, card_w);
        y += 6.0;

        // 1. Global Liquid Glass %
        self.global_liq_track = self.draw_slider_card(
            scene,
            s,
            &style,
            pad,
            y,
            card_w,
            "Global Liquid Glass",
            if settings.liquid_percent == 0 {
                "Matte".into()
            } else {
                format!("{}%", settings.liquid_percent)
            },
            settings.global_glass_mix(),
            ControlCenterAction::SetGlobalLiquidSlider,
        );
        y += 54.0 + 8.0;

        // 2. Dock Liquid Glass %
        self.dock_liq_track = self.draw_slider_card(
            scene,
            s,
            &style,
            pad,
            y,
            card_w,
            "Dock Liquid Glass",
            if settings.dock_liquid_percent == 0 {
                "Matte".into()
            } else {
                format!("{}%", settings.dock_liquid_percent)
            },
            settings.dock_glass_mix(),
            ControlCenterAction::SetDockLiquidSlider,
        );
        y += 54.0 + 8.0;

        // 3. Top Bar Glass %
        self.topbar_liq_track = self.draw_slider_card(
            scene,
            s,
            &style,
            pad,
            y,
            card_w,
            "Top Bar Glass",
            if settings.topbar_glass_percent == 0 {
                "Solid".into()
            } else {
                format!("{}%", settings.topbar_glass_percent)
            },
            settings.topbar_glass_mix(),
            ControlCenterAction::SetTopBarLiquidSlider,
        );
        y += 54.0 + 8.0;
        draw_monolith_sep(scene, s, &style, pad, y - 4.0, card_w);

        // 4. Unified 8-Palette Global Theme Color Swatches
        draw_popover_card(scene, s, &style, pad, y, card_w, 62.0, 9.0, false, false);
        scene.texts.push(UiTextRun::single_line(
            "Global Theme Color".to_owned(),
            (pad + 12.0) * s,
            (y + 8.0) * s,
            150.0 * s,
            11.5 * s,
            15.0 * s,
            POP_TEXT_SECONDARY,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                settings.surface_theme.label().to_owned(),
                (pad + card_w - 100.0) * s,
                (y + 8.0) * s,
                88.0 * s,
                11.5 * s,
                15.0 * s,
                POP_TEXT_PRIMARY,
            )
            .right(),
        );

        let swatch_gap = 5.0f32;
        let swatch_n = SurfaceTheme::ALL.len() as f32;
        let swatch_w = (card_w - 24.0 - swatch_gap * (swatch_n - 1.0)) / swatch_n;
        let sy = y + 29.0;
        for (i, theme) in SurfaceTheme::ALL.into_iter().enumerate() {
            let sx = pad + 12.0 + i as f32 * (swatch_w + swatch_gap);
            let active = settings.surface_theme == theme;
            let tpal = theme.palette();
            let rgb = theme.surface_rgb();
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
                srgb_rgba(rgb[0], rgb[1], rgb[2], 1.0),
                if active {
                    srgb_rgba(tpal.accent[0], tpal.accent[1], tpal.accent[2], 1.0)
                } else if hov {
                    style.hover_border
                } else {
                    style.btn_border
                },
                if active { 1.6 * s } else { 1.0 * s },
                0.0,
            ));
            self.hits.push(hit);
        }
        y += 62.0;
        if settings.show_cc_footer {
            draw_monolith_sep(scene, s, &style, pad, y + 4.0, card_w);
        }

        // 5. Dynamic 2x2 Shell Layout Tiles (flows directly beneath swatches!)
        if settings.show_cc_footer {
            y += 10.0;
            let tile_gap = 8.0f32;
            let tile_w = (card_w - tile_gap) * 0.5;
            let tile_h = 32.0f32;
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
                draw_popover_button(scene, s, &style, tx, ty, tile_w, tile_h, label, 11.6, hov, on);
                self.hits.push(hit);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_card(
        &mut self,
        scene: &mut UiScene,
        s: f32,
        style: &PopoverStyle,
        x: f32,
        y: f32,
        w: f32,
        title: &str,
        value_label: String,
        frac: f32,
        slider_action: ControlCenterAction,
    ) -> [f32; 4] {
        let card_h = 54.0f32;
        draw_popover_card(scene, s, style, x, y, w, card_h, 9.0, false, false);
        scene.texts.push(UiTextRun::single_line(
            title.to_owned(),
            (x + 12.0) * s,
            (y + 8.0) * s,
            (w - 90.0) * s,
            11.8 * s,
            15.0 * s,
            POP_TEXT_PRIMARY,
        ));
        scene.texts.push(
            UiTextRun::single_line(
                value_label,
                (x + w - 82.0) * s,
                (y + 8.0) * s,
                70.0 * s,
                11.5 * s,
                15.0 * s,
                POP_TEXT_SECONDARY,
            )
            .right(),
        );

        let tx = x + 12.0;
        let ty = y + 34.0;
        let tw = w - 24.0;
        let th = 6.0;
        draw_popover_bar(scene, s, style, tx, ty, tw, th, frac, false, true);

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
