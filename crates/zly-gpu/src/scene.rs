//! Public UI scene graph primitives (`UiQuad`, `UiSprite`, `UiTextRun`, `UiScene`, `IconSlot`).

use bytemuck::{Pod, Zeroable};

pub const FULL_CLIP: [f32; 4] = [-1e5, -1e5, 1e5, 1e5];

/// Single SDF quad instance (background panel, row pill, divider, scrollbar, or geometric glyph).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct UiQuad {
    pub rect: [f32; 4],
    pub fill_color: [f32; 4],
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
            border_color: border,
            params: [radius, border_w, 0.0, rim_strength],
            clip_rect: FULL_CLIP,
        }
    }

    /// 3D Sculpted Floating Glass Capsule (macOS Dock / floating pills with smooth organic corners
    /// + soft floating 3D drop shadow + curved convex bevel reflections).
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
            border_color: [0.0; 4],
            params: [0.0, 0.0, 23.0, 0.0],
            clip_rect: FULL_CLIP,
        }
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
#[derive(Debug, Default)]
pub struct UiScene {
    pub clear_color: [f64; 4],
    pub cursor_px: [f32; 2],
    /// `[scale, opacity, genie_progress, 0.0]` for macOS open/close/minimize animations.
    pub win_anim: [f32; 4],
    /// `[win_x/mon_w, win_y/mon_h, win_w/mon_w, win_h/mon_h]` for 0ms drag refraction tracking.
    pub win_rect_norm: [f32; 4],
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

/// Allocated slot inside the 1024x1024 GPU icon atlas.
#[derive(Debug, Clone, Copy)]
pub struct IconSlot {
    pub uv_rect: [f32; 4],
    pub dominant_rgb: [u8; 3],
}

