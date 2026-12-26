//! 4096x4096 5-level mipmapped Retina icon atlas, Quick Look preview texture, and Genie snapshot uploads.

use crate::renderer::{ATLAS_GRID, ATLAS_SIZE, GlassRenderer, ICON_CELL, ICON_MIPS, PREVIEW_TEX_SIZE};
use crate::scene::IconSlot;

impl GlassRenderer {
    /// Looks up a previously uploaded native icon in the GPU atlas.
    #[inline]
    pub fn get_icon(&self, key: &str) -> Option<IconSlot> {
        self.icon_slots.get(key).copied()
    }

    /// Uploads an RGBA8 native icon into the GPU icon atlas (resizing cleanly to 64x64 if needed).
    pub fn upload_icon(
        &mut self,
        queue: &wgpu::Queue,
        key: String,
        width: u32,
        height: u32,
        rgba: &[u8],
        dominant_rgb: [u8; 3],
    ) -> IconSlot {
        if let Some(&existing) = self.icon_slots.get(&key) {
            return existing;
        }

        let slot_idx = self.next_icon_slot % (ATLAS_GRID * ATLAS_GRID);
        self.next_icon_slot = self.next_icon_slot.wrapping_add(1);
        let gx = slot_idx % ATLAS_GRID;
        let gy = slot_idx / ATLAS_GRID;

        // Place icon inside a centered 240x240 inner frame with an 8px transparent gutter on all
        // 4 sides of each 256x256 cell. Even at mip level 3 (32x32 -> 1 texel = 8 base px), the
        // gutter provides a full 1-texel transparent wall so adjacent icons NEVER bleed 1px color
        // into neighbors AND circular icons (like Chrome) NEVER get their top edge shaved!
        const CELL_GUTTER: u32 = 8;
        let mut cur_dim = ICON_CELL;
        let mut cur_rgba = fit_rgba_to_square_with_gutter(rgba, width, height, ICON_CELL, CELL_GUTTER);
        for mip in 0..ICON_MIPS {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.icon_atlas_tex,
                    mip_level: mip,
                    origin: wgpu::Origin3d {
                        x: gx * cur_dim,
                        y: gy * cur_dim,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &cur_rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(cur_dim * 4),
                    rows_per_image: Some(cur_dim),
                },
                wgpu::Extent3d {
                    width: cur_dim,
                    height: cur_dim,
                    depth_or_array_layers: 1,
                },
            );
            if mip + 1 < ICON_MIPS {
                cur_rgba = downsample_2x_box_premul(&cur_rgba, cur_dim);
                cur_dim /= 2;
            }
        }

        // Map UV tightly to the inner 240x240 content box (leaving 8px transparent gutter outside
        // so full icon silhouettes render 100% unclipped with ZERO cross-cell mip bleeding!).
        let inv = 1.0 / (ATLAS_SIZE as f32);
        let pad_px = CELL_GUTTER as f32;
        let u0 = ((gx * ICON_CELL) as f32 + pad_px) * inv;
        let v0 = ((gy * ICON_CELL) as f32 + pad_px) * inv;
        let u1 = (((gx + 1) * ICON_CELL) as f32 - pad_px) * inv;
        let v1 = (((gy + 1) * ICON_CELL) as f32 - pad_px) * inv;

        let slot = IconSlot {
            uv_rect: [u0, v0, u1, v1],
            dominant_rgb,
        };
        // If atlas wrapped around, clear old entries referencing that cell.
        if self.icon_slots.len() >= (ATLAS_GRID * ATLAS_GRID) as usize {
            self.icon_slots.retain(|_, v| v.uv_rect != slot.uv_rect);
        }
        self.icon_slots.insert(key, slot);
        slot
    }

    /// Uploads a high-resolution Quick Look thumbnail/image into the dedicated preview texture.
    pub fn upload_preview(&mut self, queue: &wgpu::Queue, width: u32, height: u32, rgba: &[u8]) {
        if width == 0 || height == 0 {
            return;
        }
        self.preview_aspect = width as f32 / height as f32;
        let fitted = fit_rgba_to_square(rgba, width, height, PREVIEW_TEX_SIZE);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.preview_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &fitted,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(PREVIEW_TEX_SIZE * 4),
                rows_per_image: Some(PREVIEW_TEX_SIZE),
            },
            wgpu::Extent3d {
                width: PREVIEW_TEX_SIZE,
                height: PREVIEW_TEX_SIZE,
                depth_or_array_layers: 1,
            },
        );
    }

    pub fn preview_aspect(&self) -> f32 {
        self.preview_aspect
    }

    /// Uploads a live captured window snapshot for smooth 12x24 curved macOS Genie minimize!
    pub fn upload_genie_snapshot(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) {
        if width < 8 || height < 8 || rgba.len() < (width * height * 4) as usize {
            return;
        }
        let need_new = self
            .genie_tex
            .as_ref()
            .is_none_or(|(w, h, _, _)| *w != width || *h != height);
        if need_new {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("zly_genie_snapshot_tex"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("zly_genie_snapshot_bg"),
                layout: &self.tex_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            self.genie_tex = Some((width, height, tex, bg));
        }
        if let Some((_, _, ref tex, _)) = self.genie_tex {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba[..(width * height * 4) as usize],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

}

/// Premultiplied-alpha 2x2 box downsampler for artifact-free Retina icon mipmaps
/// (prevents transparent black pixels from bleeding dark halos into icon edges).
fn downsample_2x_box_premul(src: &[u8], dim: u32) -> Vec<u8> {
    let dst_dim = (dim / 2).max(1);
    let mut out = vec![0u8; (dst_dim * dst_dim * 4) as usize];
    for y in 0..dst_dim {
        for x in 0..dst_dim {
            let mut pr = 0.0f32;
            let mut pg = 0.0f32;
            let mut pb = 0.0f32;
            let mut a_sum = 0.0f32;
            for oy in 0..2 {
                for ox in 0..2 {
                    let i = (((y * 2 + oy) * dim + (x * 2 + ox)) * 4) as usize;
                    let a = src[i + 3] as f32 / 255.0;
                    pr += src[i] as f32 * a;
                    pg += src[i + 1] as f32 * a;
                    pb += src[i + 2] as f32 * a;
                    a_sum += a;
                }
            }
            let di = ((y * dst_dim + x) * 4) as usize;
            let avg_a = a_sum * 0.25;
            if a_sum > 1e-4 {
                out[di] = (pr / a_sum).round().clamp(0.0, 255.0) as u8;
                out[di + 1] = (pg / a_sum).round().clamp(0.0, 255.0) as u8;
                out[di + 2] = (pb / a_sum).round().clamp(0.0, 255.0) as u8;
                out[di + 3] = (avg_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Bilinearly resizes and letterboxes an RGBA image into the inner `(target - 2*gutter)` square
/// centered inside a `target x target` atlas cell, keeping an opaque-free transparent gutter border.
fn fit_rgba_to_square_with_gutter(
    src: &[u8],
    sw: u32,
    sh: u32,
    target: u32,
    gutter: u32,
) -> Vec<u8> {
    let mut out = vec![0u8; (target * target * 4) as usize];
    if sw == 0 || sh == 0 || src.len() < (sw * sh * 4) as usize {
        return out;
    }
    let inner = target.saturating_sub(gutter * 2).max(1);
    let scale = (inner as f32 / sw as f32).min(inner as f32 / sh as f32);
    let dw = ((sw as f32 * scale).round() as u32).clamp(1, inner);
    let dh = ((sh as f32 * scale).round() as u32).clamp(1, inner);
    let ox = gutter + (inner - dw) / 2;
    let oy = gutter + (inner - dh) / 2;

    for dy in 0..dh {
        let sy_f = (dy as f32 + 0.5) * (sh as f32 / dh as f32) - 0.5;
        let y0 = sy_f.floor().clamp(0.0, (sh - 1) as f32) as u32;
        let y1 = (y0 + 1).min(sh - 1);
        let fy = (sy_f - y0 as f32).clamp(0.0, 1.0);

        for dx in 0..dw {
            let sx_f = (dx as f32 + 0.5) * (sw as f32 / dw as f32) - 0.5;
            let x0 = sx_f.floor().clamp(0.0, (sw - 1) as f32) as u32;
            let x1 = (x0 + 1).min(sw - 1);
            let fx = (sx_f - x0 as f32).clamp(0.0, 1.0);

            let idx = |x: u32, y: u32| ((y * sw + x) * 4) as usize;
            let c00 = &src[idx(x0, y0)..idx(x0, y0) + 4];
            let c10 = &src[idx(x1, y0)..idx(x1, y0) + 4];
            let c01 = &src[idx(x0, y1)..idx(x0, y1) + 4];
            let c11 = &src[idx(x1, y1)..idx(x1, y1) + 4];

            let dst_i = (((oy + dy) * target + (ox + dx)) * 4) as usize;
            for ch in 0..4 {
                let top = c00[ch] as f32 * (1.0 - fx) + c10[ch] as f32 * fx;
                let bot = c01[ch] as f32 * (1.0 - fx) + c11[ch] as f32 * fx;
                out[dst_i + ch] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Bilinearly resizes and letterboxes an RGBA image into a clean `target x target` square.
fn fit_rgba_to_square(src: &[u8], sw: u32, sh: u32, target: u32) -> Vec<u8> {
    let mut out = vec![0u8; (target * target * 4) as usize];
    if sw == 0 || sh == 0 || src.len() < (sw * sh * 4) as usize {
        return out;
    }
    if sw == target && sh == target {
        out.copy_from_slice(&src[..(target * target * 4) as usize]);
        return out;
    }

    let scale = (target as f32 / sw as f32).min(target as f32 / sh as f32);
    let dw = ((sw as f32 * scale).round() as u32).clamp(1, target);
    let dh = ((sh as f32 * scale).round() as u32).clamp(1, target);
    let ox = (target - dw) / 2;
    let oy = (target - dh) / 2;

    for dy in 0..dh {
        let sy_f = (dy as f32 + 0.5) * (sh as f32 / dh as f32) - 0.5;
        let y0 = sy_f.floor().clamp(0.0, (sh - 1) as f32) as u32;
        let y1 = (y0 + 1).min(sh - 1);
        let fy = (sy_f - y0 as f32).clamp(0.0, 1.0);

        for dx in 0..dw {
            let sx_f = (dx as f32 + 0.5) * (sw as f32 / dw as f32) - 0.5;
            let x0 = sx_f.floor().clamp(0.0, (sw - 1) as f32) as u32;
            let x1 = (x0 + 1).min(sw - 1);
            let fx = (sx_f - x0 as f32).clamp(0.0, 1.0);

            let idx = |x: u32, y: u32| ((y * sw + x) * 4) as usize;
            let c00 = &src[idx(x0, y0)..idx(x0, y0) + 4];
            let c10 = &src[idx(x1, y0)..idx(x1, y0) + 4];
            let c01 = &src[idx(x0, y1)..idx(x0, y1) + 4];
            let c11 = &src[idx(x1, y1)..idx(x1, y1) + 4];

            let dst_i = (((oy + dy) * target + (ox + dx)) * 4) as usize;
            for ch in 0..4 {
                let top = c00[ch] as f32 * (1.0 - fx) + c10[ch] as f32 * fx;
                let bot = c01[ch] as f32 * (1.0 - fx) + c11[ch] as f32 * fx;
                out[dst_i + ch] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

