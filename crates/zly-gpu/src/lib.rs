//! Native DX12/`wgpu` Liquid Glass GPU compositor:
//! - Single-draw-call analytical SDF squircle ($n = 4.6$) + per-instance scissor clipping
//! - Live 4096x4096 5-level mipmapped Retina GPU Icon Texture Atlas
//! - Dedicated Quick Look Preview & 20x40 Quartz Genie Snapshot Textures
//! - Batched GPU glyph atlas text engine (`glyphon`)
//! - Offscreen PNG render path for pixel-by-pixel visual self-audit

mod atlas;
mod kawase;
mod offscreen;
mod renderer;
mod scene;

pub use offscreen::render_offscreen_png_with;
pub use renderer::GlassRenderer;
pub use scene::{
    DEFAULT_RIM_OPTICS, FULL_CLIP, IconSlot, TextAlign, UiCaret, UiQuad, UiScene, UiSprite,
    UiTextRun, srgb_rgba,
};
