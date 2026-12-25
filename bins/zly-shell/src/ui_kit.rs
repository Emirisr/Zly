//! Shared UI geometry, hit-testing, scene initialization, and formatting helpers
//! reused across Zly's shell overlays, popovers, and panels.

use zly_gpu::{UiQuad, UiScene, srgb_rgba};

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

/// Smoothly interpolates two 8-bit RGB colors (`t` in `0.0..=1.0`) for calm matte hover transitions.
#[inline]
pub fn lerp_srgb_rgba(a: [u8; 3], b: [u8; 3], t: f32, alpha: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    let r = (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round() as u8;
    let g = (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round() as u8;
    let bl = (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round() as u8;
    srgb_rgba(r, g, bl, alpha)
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
