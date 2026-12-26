//! Public UI scene graph primitives (`UiQuad`, `UiSprite`, `UiTextRun`, `UiScene`, `IconSlot`).

use bytemuck::{Pod, Zeroable};

pub const FULL_CLIP: [f32; 4] = [-1e5, -1e5, 1e5, 1e5];

/// Default customizable optical rim parameters (`[refract, bevel, specular, dispersion_depth]`).
/// Matches refined macOS Tahoe Liquid Glass out of the box while remaining 100% customizable.
pub const DEFAULT_RIM_OPTICS: [f32; 4] = [0.42, 0.42, 0.72, 0.22];

/// Single SDF quad instance (background panel, row pill, divider, scrollbar, or geometric glyph).
/// Supports smooth GPU vertical (`kind = 0`/`22`) and horizontal (`kind = 44`) color gradients
/// via `fill_color` -> `fill_color_b` with zero extra draw calls.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct UiQuad {
    pub rect: [f32; 4],
    pub fill_color: [f32; 4],
    pub fill_color_b: [f32; 4],
    pub border_color: [f32; 4],
    /// `[corner_radius, border_width, kind_id, rim_strength]`
    pub params: [f32; 4],
    /// `[x0, y0, x1, y1]` physical-pixel clip box
    pub clip_rect: [f32; 4],
}

impl UiQuad {
    #[inline]
    pub fn squircle(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: [f32; 4],
        border: [f32; 4],
        border_w: f32,
        rim_strength: f32,
    ) -> Self {
        Self {
            rect: [x, y, w, h],
            fill_color: fill,
            fill_color_b: fill,
            border_color: border,
            params: [radius, border_w, 0.0, rim_strength],
            clip_rect: FULL_CLIP,
        }
    }

    /// Pure flat TopBar-matched matte/smoked glass panel (`kind = 45`):
    /// Identical uniform opacity and single-tone tint as the Top Menu Bar — ZERO vertical sheen,
    /// ZERO top-to-bottom brightening gradient, ZERO glowing border gradient, ZERO wallpaper wash.
    #[inline]
    pub fn flat_glass_panel(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: [f32; 4],
        border: [f32; 4],
        border_w: f32,
        glass_strength: f32,
    ) -> Self {
        Self {
            rect: [x, y, w, h],
            fill_color: fill,
            fill_color_b: fill,
            border_color: border,
            params: [radius, border_w, 45.0, glass_strength],
            clip_rect: FULL_CLIP,
        }
    }

    /// 3D Sculpted Floating Glass Capsule (macOS Dock / floating pills with smooth organic corners
    /// + customizable curved bevel reflections & refraction).
    #[inline]
    pub fn glass_capsule(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: [f32; 4],
        border: [f32; 4],
        border_w: f32,
        glass_strength: f32,
    ) -> Self {
        Self {
            rect: [x, y, w, h],
            fill_color: fill,
            fill_color_b: fill,
            border_color: border,
            params: [radius, border_w, 22.0, glass_strength],
            clip_rect: FULL_CLIP,
        }
    }

    /// Fullscreen backdrop wallpaper quad for realistic offscreen transparency visual audits.
    #[inline]
    pub fn backdrop_preview(w: f32, h: f32) -> Self {
        Self {
            rect: [0.0, 0.0, w, h],
            fill_color: [1.0; 4],
            fill_color_b: [1.0; 4],
            border_color: [0.0; 4],
            params: [0.0, 0.0, 23.0, 0.0],
            clip_rect: FULL_CLIP,
        }
    }

    /// Adaptive App Harmony frosted glass shelf (`kind = 46`):
    /// Blends the Dual-Kawase blurred `backdrop_tex` with the app-matched `fill` tone using
    /// `opacity` (`0.0..=1.0`, stored in `params.w`) and overall fade `fill[3]` (`hmix`).
    #[inline]
    pub fn frosted_harmony_shelf(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fill: [f32; 4],
        opacity: f32,
    ) -> Self {
        Self {
            rect: [x, y, w, h],
            fill_color: fill,
            fill_color_b: fill,
            border_color: [0.0; 4],
            params: [0.0, 0.0, 46.0, opacity.clamp(0.0, 1.0)],
            clip_rect: FULL_CLIP,
        }
    }

    /// TopBar-attached seamless concave-shoulder liquid droplet (`kind = 47`):
    /// - `(x, y, w, h)` spans the full droplet INCLUDING both concave shoulders (`w = body_w + 2 * neck_radius`).
    /// - Renders with the exact TopBar surface/translucency formula and continuous 1px outer hairline
    ///   flowing smoothly from the TopBar bottom edge through both concave shoulders and bottom corners.
    #[inline]
    pub fn topbar_liquid_notch(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        bottom_radius: f32,
        neck_radius: f32,
        fill: [f32; 4],
        border: [f32; 4],
        glass_strength: f32,
    ) -> Self {
        Self {
            rect: [x, y, w, h],
            fill_color: fill,
            fill_color_b: fill,
            border_color: border,
            params: [bottom_radius, neck_radius, 47.0, glass_strength],
            clip_rect: FULL_CLIP,
        }
    }

    /// Snap Ghost Preview (`kind = 48`) with exact complementary curved cutout matching
    /// `topbar_liquid_notch` (`kind = 47`): zero rectangular bite around concave shoulders and
    /// zero ghost bleed through the translucent TopBar-matched droplet!
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn snap_ghost_with_notch_cutout(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: [f32; 4],
        border: [f32; 4],
        border_w: f32,
        notch_geom: Option<[f32; 6]>, // [cx_px, top_y_px, body_hw_px, h_px, r_bot_px, r_neck_px]
    ) -> Self {
        let (n_box, n_rad) = match notch_geom {
            Some([cx, ty, hw, nh, rb, rn]) => ([cx, ty, hw, nh], [rb, rn, 1.0, 0.0]),
            None => ([0.0; 4], [0.0; 4]),
        };
        Self {
            rect: [x, y, w, h],
            fill_color: fill,
            fill_color_b: n_box,
            border_color: border,
            params: [radius, border_w, 48.0, 0.0],
            clip_rect: n_rad,
        }
    }

    /// Applies a smooth top-to-bottom vertical GPU color gradient (`fill_color` -> `bottom`).
    #[inline]
    pub fn with_v_gradient(mut self, bottom: [f32; 4]) -> Self {
        self.fill_color_b = bottom;
        self
    }

    /// Applies a smooth left-to-right horizontal GPU color gradient (`fill_color` -> `right`).
    #[inline]
    pub fn with_h_gradient(mut self, right: [f32; 4]) -> Self {
        self.fill_color_b = right;
        self.params[2] = 44.0;
        self
    }

    #[inline]
    pub fn with_clip(mut self, clip_rect: [f32; 4]) -> Self {
        self.clip_rect = clip_rect;
        self
    }

    #[inline]
    pub fn glyph(x: f32, y: f32, size: f32, kind_id: u32, color: [f32; 4]) -> Self {
        Self {
            rect: [x, y, size, size],
            fill_color: color,
            fill_color_b: color,
            border_color: [0.0; 4],
            params: [0.0, 0.0, kind_id as f32, 0.0],
            clip_rect: FULL_CLIP,
        }
    }
}

/// Textured sprite instance referencing either the Icon Atlas or the Quick Look Preview texture.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct UiSprite {
    pub rect: [f32; 4],
    pub uv_rect: [f32; 4],
    pub clip_rect: [f32; 4],
    /// `[corner_radius, alpha, 0, 0]`
    pub params: [f32; 4],
}

/// Converts 8-bit sRGB + alpha into linear RGBA for `Bgra8UnormSrgb` / `Rgba8UnormSrgb` targets.
#[inline]
pub fn srgb_rgba(r: u8, g: u8, b: u8, a: f32) -> [f32; 4] {
    fn to_lin(c: u8) -> f32 {
        let s = c as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    [to_lin(r), to_lin(g), to_lin(b), a]
}

/// Text alignment for GPU glyph runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Text run rendered by the GPU glyph atlas.
#[derive(Debug, Clone)]
pub struct UiTextRun {
    pub text: String,
    pub left: f32,
    pub top: f32,
    pub max_width: f32,
    pub max_height: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub color: [u8; 4],
    pub align: TextAlign,
    pub wrap: bool,
    pub monospace: bool,
    pub bold: bool,
    pub clip_rect: [f32; 4],
}

impl UiTextRun {
    #[inline]
    pub fn single_line(
        text: String,
        left: f32,
        top: f32,
        max_width: f32,
        font_size: f32,
        line_height: f32,
        color: [u8; 4],
    ) -> Self {
        Self {
            text,
            left,
            top,
            max_width,
            max_height: line_height * 1.4,
            font_size,
            line_height,
            color,
            align: TextAlign::Left,
            wrap: false,
            monospace: false,
            bold: false,
            clip_rect: FULL_CLIP,
        }
    }

    #[inline]
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    #[inline]
    pub fn right(mut self) -> Self {
        self.align = TextAlign::Right;
        self
    }

    #[inline]
    pub fn centered(mut self) -> Self {
        self.align = TextAlign::Center;
        self
    }

    #[inline]
    pub fn with_clip(mut self, clip: [f32; 4]) -> Self {
        self.clip_rect = clip;
        self
    }
}

/// Exact shaped caret attached to a text run.
#[derive(Debug, Clone, Copy)]
pub struct UiCaret {
    pub text_run_idx: usize,
    pub top: f32,
    pub height: f32,
    pub width: f32,
    pub color: [f32; 4],
}

/// Complete scene submitted for a frame.
#[derive(Debug)]
pub struct UiScene {
    pub clear_color: [f64; 4],
    pub cursor_px: [f32; 2],
    /// `[scale, opacity, genie_progress, 0.0]` for macOS open/close/minimize animations.
    pub win_anim: [f32; 4],
    /// `[win_x/mon_w, win_y/mon_h, win_w/mon_w, win_h/mon_h]` for 0ms drag refraction tracking.
    pub win_rect_norm: [f32; 4],
    /// Customizable optical rim parameters `[refract, bevel, specular, dispersion_depth]` (`0.0..=1.0`).
    pub rim_optics: [f32; 4],
    /// `0 = Matte`, `1 = Carbon Glass`, `2 = Clear Glass`.
    pub glass_mode: u8,
    /// Continuous `0.0..=1.0` Liquid Glass percentage (`0.25` = 25% liquid + 75% custom matte).
    pub glass_mix: f32,
    pub scale_factor: f32,
    pub time_sec: f32,
    pub quads: Vec<UiQuad>,
    pub icon_sprites: Vec<UiSprite>,
    pub preview_sprite: Option<UiSprite>,
    /// Dedicated live snapshot texture for real 12x24 curved macOS Genie minimize on ANY Windows app!
    pub genie_sprite: Option<UiSprite>,
    pub texts: Vec<UiTextRun>,
    pub caret: Option<UiCaret>,
}

impl Default for UiScene {
    fn default() -> Self {
        Self {
            clear_color: [0.0; 4],
            cursor_px: [0.0; 2],
            win_anim: [0.0; 4],
            win_rect_norm: [0.0; 4],
            rim_optics: DEFAULT_RIM_OPTICS,
            glass_mode: 0,
            glass_mix: 0.0,
            scale_factor: 1.0,
            time_sec: 0.0,
            quads: Vec::new(),
            icon_sprites: Vec::new(),
            preview_sprite: None,
            genie_sprite: None,
            texts: Vec::new(),
            caret: None,
        }
    }
}

/// Allocated slot inside the 1024x1024 GPU icon atlas.
#[derive(Debug, Clone, Copy)]
pub struct IconSlot {
    pub uv_rect: [f32; 4],
    pub dominant_rgb: [u8; 3],
}

