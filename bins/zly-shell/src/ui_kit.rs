//! Shared UI geometry, hit-testing, scene initialization, formatting helpers,
//! and Zly's calm TopBar-matched flat Popover Design System (Monolith & Flat Cards — zero gradients).

use zly_gpu::{UiQuad, UiScene, UiTextRun, srgb_rgba};

use crate::storage::{PopoverStyleMode, ThemePalette, UserSettings};

// Strict 2-Tone Typography Hierarchy (Visual Craft Standard)
pub const POP_TEXT_PRIMARY: [u8; 4] = [0xF4, 0xF4, 0xF5, 0xFF];
pub const POP_TEXT_SECONDARY: [u8; 4] = [0x84, 0x84, 0x8E, 0xFF];
pub const POP_TEXT_DANGER: [u8; 4] = [0xF0, 0x71, 0x78, 0xFF];

/// Generic logical-pixel hit-test box carrying a typed UI action.
#[derive(Debug, Clone, Copy)]
pub struct HitBox<A> {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: A,
}

impl<A> HitBox<A> {
    #[inline]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

/// Computes normalized `[0.0, 1.0]` slider fraction for a logical X cursor position
/// against a `[x, y, width, height]` track rect.
#[inline]
pub fn slider_frac(track: [f32; 4], lx: f32) -> f32 {
    if track[2] <= 1.0 {
        return 0.0;
    }
    ((lx - track[0]) / track[2]).clamp(0.0, 1.0)
}

/// Smoothly interpolates two 8-bit RGB colors (`t` in `0.0..=1.0`) into linear RGBA.
#[inline]
pub fn lerp_srgb_rgba(a: [u8; 3], b: [u8; 3], t: f32, alpha: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    srgb_rgba(
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round() as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round() as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round() as u8,
        alpha,
    )
}

/// Formats an integer with ASCII thousands separators (`1234567` -> `"1,234,567"`).
pub fn format_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Clears a `UiScene` and populates standard Liquid Glass / DirectComposition frame metadata,
/// optionally pushing the offscreen wallpaper backdrop quad when `!dcomp_active`.
#[allow(clippy::too_many_arguments)]
pub fn reset_glass_scene(
    scene: &mut UiScene,
    scale: f32,
    time_sec: f32,
    cursor_log: [f32; 2],
    win_anim: [f32; 4],
    win_rect_norm: [f32; 4],
    glass_mix: f32,
    dcomp_active: bool,
    backdrop_size_phys: Option<(f32, f32)>,
) {
    scene.quads.clear();
    scene.icon_sprites.clear();
    scene.preview_sprite = None;
    scene.genie_sprite = None;
    scene.texts.clear();
    scene.caret = None;

    scene.scale_factor = scale;
    scene.time_sec = time_sec;
    scene.cursor_px = [cursor_log[0] * scale, cursor_log[1] * scale];
    scene.win_anim = win_anim;
    scene.win_rect_norm = win_rect_norm;
    scene.glass_mode = if glass_mix > 0.005 { 1 } else { 0 };
    scene.glass_mix = glass_mix;
    scene.clear_color = if dcomp_active {
        [0.0, 0.0, 0.0, 0.0]
    } else {
        [0.0056, 0.0056, 0.0070, 1.0]
    };

    if !dcomp_active
        && let Some((w, h)) = backdrop_size_phys
    {
        scene.quads.push(UiQuad::backdrop_preview(w, h));
    }
}

/// Calm TopBar-matched Popover Style Tokens (strictly 1-2 flat tones, ZERO gradients, ZERO box-in-box clutter).
#[derive(Debug, Clone, Copy)]
pub struct PopoverStyle {
    pub pal: ThemePalette,
    pub mode: PopoverStyleMode,
    pub glass_mix: f32,
    /// Primary shell fill — identical to TopBar's calm matte/smoked `pal.surface`.
    pub surface: [f32; 4],
    /// Quiet 2nd-tone flat fill for borderless `FlatCards` or calm buttons.
    pub card_fill: [f32; 4],
    /// Quiet flat hover fill.
    pub hover_fill: [f32; 4],
    /// Quiet flat active/selected fill.
    pub active_fill: [f32; 4],
    /// Calm 1px outer perimeter border matching TopBar's bottom hairline.
    pub outer_border: [f32; 4],
    /// Subtle 1px hairline border for interactive buttons only.
    pub btn_border: [f32; 4],
    pub hover_border: [f32; 4],
    /// Whisper-thin 1px section divider hairline.
    pub divider: [f32; 4],
}

impl PopoverStyle {
    pub fn from_settings(settings: &UserSettings, glass_mix: f32) -> Self {
        let pal = settings.popover_palette();
        let g = glass_mix.clamp(0.0, 1.0);
        let is_glass = g > 0.10;

        // Strictly 2 calm flat tones matching TopBar: `pal.surface` (base) + `pal.card`/`pal.hover` (2nd tone).
        let card_a = if is_glass { (0.64 - g * 0.24).clamp(0.36, 0.64) } else { 1.0 };
        let hov_a = if is_glass { (0.74 - g * 0.18).clamp(0.48, 0.76) } else { 1.0 };
        let act_a = if is_glass { (0.78 - g * 0.16).clamp(0.52, 0.80) } else { 1.0 };

        Self {
            pal,
            mode: settings.popover_style,
            glass_mix: g,
            surface: srgb_rgba(pal.surface[0], pal.surface[1], pal.surface[2], 1.0),
            card_fill: srgb_rgba(pal.card[0], pal.card[1], pal.card[2], card_a),
            hover_fill: srgb_rgba(pal.hover[0], pal.hover[1], pal.hover[2], hov_a),
            active_fill: srgb_rgba(pal.elevated[0], pal.elevated[1], pal.elevated[2], act_a),
            outer_border: if is_glass {
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.10)
            } else {
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.90)
            },
            btn_border: if is_glass {
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.08)
            } else {
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.85)
            },
            hover_border: if is_glass {
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.16)
            } else {
                srgb_rgba(pal.border_hover[0], pal.border_hover[1], pal.border_hover[2], 1.0)
            },
            divider: if is_glass {
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.07)
            } else {
                srgb_rgba(pal.border[0], pal.border[1], pal.border[2], 0.65)
            },
        }
    }
}

/// Initializes a TopBar popover scene with the exact same calm flat matte/smoked surface as TopBar
/// (zero gradients, zero bright header wash, customizable rim optics).
#[allow(clippy::too_many_arguments)]
pub fn begin_topbar_popover(
    scene: &mut UiScene,
    scale: f32,
    time_sec: f32,
    cursor_log: [f32; 2],
    win_anim: [f32; 4],
    win_rect_norm: [f32; 4],
    settings: &UserSettings,
    glass_mix: f32,
    dcomp_active: bool,
    w_log: f32,
    h_log: f32,
) -> PopoverStyle {
    let s = scale;
    let w = w_log * s;
    let h = h_log * s;
    reset_glass_scene(
        scene,
        scale,
        time_sec,
        cursor_log,
        win_anim,
        win_rect_norm,
        glass_mix,
        dcomp_active,
        Some((w, h)),
    );
    scene.rim_optics = settings.popover_rim_optics();

    let style = PopoverStyle::from_settings(settings, glass_mix);
    draw_popover_shell_rect(scene, s, &style, 0.0, 0.0, w_log, h_log, 12.0);
    style
}

/// Draws a pure calm flat matte/smoked TopBar-matched panel at `[x, y, w, h]` (logical px).
/// Uses `UiQuad::flat_glass_panel` (`kind = 45`) so the outer shell has the EXACT same uniform
/// single-tone matte/smoked appearance as the Top Bar — ZERO vertical sheen, ZERO gradient border,
/// ZERO wallpaper color wash!
#[allow(clippy::too_many_arguments)]
pub fn draw_popover_shell_rect(
    scene: &mut UiScene,
    s: f32,
    style: &PopoverStyle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
) {
    scene.quads.push(UiQuad::flat_glass_panel(
        x * s,
        y * s,
        w * s,
        h * s,
        radius * s,
        style.surface,
        style.outer_border,
        1.0 * s,
        if style.glass_mix > 0.005 { 1.0 } else { 0.0 },
    ));
}

/// Draws an inner popover section/row according to the user's chosen `PopoverStyleMode`:
/// - `Monolith`: Completely seamless on the flat TopBar surface at rest (zero boxes/borders);
///   softly reveals the calm 2nd flat tone ONLY on hover or active state.
/// - `FlatCards`: Borderless soft 2nd-tone flat card (`0px` outline, zero gradients!).
#[allow(clippy::too_many_arguments)]
pub fn draw_popover_card(
    scene: &mut UiScene,
    s: f32,
    style: &PopoverStyle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    hovered: bool,
    active: bool,
) {
    match style.mode {
        PopoverStyleMode::Monolith => {
            if !hovered && !active {
                return;
            }
            let fill = if hovered {
                style.hover_fill
            } else {
                style.active_fill
            };
            scene.quads.push(UiQuad::squircle(
                x * s,
                y * s,
                w * s,
                h * s,
                radius * s,
                fill,
                [0.0; 4],
                0.0,
                0.0,
            ));
        }
        PopoverStyleMode::FlatCards => {
            let fill = if hovered {
                style.hover_fill
            } else if active {
                style.active_fill
            } else {
                style.card_fill
            };
            scene.quads.push(UiQuad::squircle(
                x * s,
                y * s,
                w * s,
                h * s,
                radius * s,
                fill,
                [0.0; 4],
                0.0,
                0.0,
            ));
        }
    }
}

/// Draws a quiet 1px section separator ONLY in `Monolith` mode (in `FlatCards`, card spacing
/// already separates groups cleanly without extra lines).
pub fn draw_monolith_sep(scene: &mut UiScene, s: f32, style: &PopoverStyle, x: f32, y: f32, w: f32) {
    if style.mode == PopoverStyleMode::Monolith {
        draw_popover_divider(scene, s, style, x, y, w);
    }
}

/// Draws a unified calm flat button inside any TopBar popover (zero gradients).
#[allow(clippy::too_many_arguments)]
pub fn draw_popover_button(
    scene: &mut UiScene,
    s: f32,
    style: &PopoverStyle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    font_size: f32,
    hovered: bool,
    active: bool,
) {
    let fill = if hovered {
        style.hover_fill
    } else if active {
        style.active_fill
    } else {
        style.card_fill
    };
    let bdr = if hovered {
        style.hover_border
    } else if style.mode == PopoverStyleMode::FlatCards {
        [0.0; 4]
    } else {
        style.btn_border
    };
    let bw = if bdr[3] > 0.0 { 1.0 * s } else { 0.0 };
    scene.quads.push(UiQuad::squircle(
        x * s,
        y * s,
        w * s,
        h * s,
        6.0 * s,
        fill,
        bdr,
        bw,
        0.0,
    ));
    let lh = (font_size + 4.0).round();
    let ty = y + (h - lh) * 0.5 + 0.5;
    scene.texts.push(
        UiTextRun::single_line(
            label.to_owned(),
            (x + 4.0) * s,
            ty * s,
            (w - 8.0) * s,
            font_size * s,
            lh * s,
            if hovered || active {
                POP_TEXT_PRIMARY
            } else {
                POP_TEXT_SECONDARY
            },
        )
        .centered(),
    );
}

/// Draws a subtle horizontal 1px hairline divider inside a TopBar popover.
pub fn draw_popover_divider(scene: &mut UiScene, s: f32, style: &PopoverStyle, x: f32, y: f32, w: f32) {
    scene.quads.push(UiQuad::squircle(
        x * s,
        y * s,
        w * s,
        1.0 * s,
        0.0,
        style.divider,
        [0.0; 4],
        0.0,
        0.0,
    ));
}

/// Draws a pure flat progress / slider bar (Visual Craft Standard: 6px recessed `#09090B` track +
/// single calm flat fill + 12px flat `#A1A1AA` thumb — ZERO gradients!).
#[allow(clippy::too_many_arguments)]
pub fn draw_popover_bar(
    scene: &mut UiScene,
    s: f32,
    style: &PopoverStyle,
    tx: f32,
    ty: f32,
    tw: f32,
    th: f32,
    frac: f32,
    danger_high: bool,
    with_thumb: bool,
) {
    let pal = style.pal;
    scene.quads.push(UiQuad::squircle(
        tx * s,
        ty * s,
        tw * s,
        th * s,
        (th * 0.5) * s,
        srgb_rgba(pal.canvas[0], pal.canvas[1], pal.canvas[2], 0.92),
        [0.0; 4],
        0.0,
        0.0,
    ));

    let f = frac.clamp(0.0, 1.0);
    let fw = (tw * f).clamp(0.0, tw);
    if fw > 1.0 {
        let fill_col = if danger_high && f >= 0.85 {
            srgb_rgba(0xE0, 0x5A, 0x62, 0.95)
        } else {
            srgb_rgba(pal.accent[0], pal.accent[1], pal.accent[2], 0.82)
        };
        scene.quads.push(UiQuad::squircle(
            tx * s,
            ty * s,
            fw * s,
            th * s,
            (th * 0.5) * s,
            fill_col,
            [0.0; 4],
            0.0,
            0.0,
        ));
    }

    if with_thumb {
        let knob = 12.0f32;
        let kx = tx + (tw - knob) * f;
        let ky = ty + (th - knob) * 0.5;
        scene.quads.push(UiQuad::squircle(
            kx * s,
            ky * s,
            knob * s,
            knob * s,
            6.0 * s,
            srgb_rgba(0xA1, 0xA1, 0xAA, 1.0),
            [0.0; 4],
            0.0,
            0.0,
        ));
    }
}
