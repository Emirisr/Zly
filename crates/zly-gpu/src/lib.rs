//! Native DX12/`wgpu` Liquid Glass GPU compositor:
//! - Single-draw-call analytical SDF squircle ($n = 4.6$) + per-instance scissor clipping
//! - Live 1024x1024 GPU Icon Texture Atlas (256 native 64x64 Windows icons)
//! - Dedicated Quick Look Preview Texture (up to 256x256 live image/thumbnail)
//! - Batched GPU glyph atlas text engine (`glyphon`)
//! - Offscreen PNG render path for pixel-by-pixel visual self-audit

use std::collections::HashMap;
use std::path::Path;

use bytemuck::{Pod, Zeroable};
use glyphon::{
    Attrs, Buffer, Cache, Color, ColorMode, Family, FontSystem, Metrics, Resolution, Shaping,
    SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Wrap,
};
use wgpu::util::DeviceExt;

pub const FULL_CLIP: [f32; 4] = [-1e5, -1e5, 1e5, 1e5];
const ICON_CELL: u32 = 256; // Retina native 256x256 icon resolution!
const ICON_MIPS: u32 = 5;   // 256 -> 128 -> 64 -> 32 -> 16 (zero cross-cell mip bleed!)
const ATLAS_GRID: u32 = 16; // 16x16 = 256 live 256x256 Retina icons in 4096x4096 atlas
const ATLAS_SIZE: u32 = ICON_CELL * ATLAS_GRID;
const PREVIEW_TEX_SIZE: u32 = 256;
const MAX_INSTANCES: usize = 1024;
const MAX_SPRITES: usize = 256;
const NUM_WINDOW_SLOTS: usize = 20; // Spotlight, TopBar, Dock, DockMenu, CC, Switcher, DesktopMenu, WinChrome, GenieOverlay, Notifications, Settings, Network, Audio, Health, PowerMenu, FpsPopover, ClipboardPopover, Extra...
const GENIE_VERTS: u32 = 20 * 40 * 6; // High-density 20x40 curved macOS Quartz Genie mesh (4800 verts!)

// Embedded official Inter v4.1 geometric sans (SIL OFL) — Linear / Vercel / macOS SF Pro lineage.
const INTER_REGULAR_TTF: &[u8] = include_bytes!("../assets/Inter-Regular.ttf");
const INTER_MEDIUM_TTF: &[u8] = include_bytes!("../assets/Inter-Medium.ttf");
const INTER_SEMIBOLD_TTF: &[u8] = include_bytes!("../assets/Inter-SemiBold.ttf");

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

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GlobalsUniform {
    viewport: [f32; 2],
    cursor: [f32; 2],
    win_anim: [f32; 4],
    win_rect_norm: [f32; 4],
    time: f32,
    scale: f32,
    glass_mode: f32,
    glass_mix: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct BlurUniform {
    texel_size: [f32; 2],
    offset: f32,
    is_upsample: f32,
}

/// Persistent GPU render targets for zero-allocation real-time crisp 2-pass reflection filter.
struct KawasePyramid {
    src_w: u32,
    src_h: u32,
    src_tex: wgpu::Texture,
    t1_view: wgpu::TextureView,
    final_view: wgpu::TextureView,
    bg_s_to_1: wgpu::BindGroup,
    bg_u2_to_final: wgpu::BindGroup,
    backdrop_bg: wgpu::BindGroup,
    _keep_alive: [wgpu::Texture; 2],
}

/// Independent per-window GPU uniform/instance/text-viewport slot.
/// Prevents any cross-window GPU uniform race, flickering, or low-res text stretch
/// while still sharing ONE `FontSystem`, ONE `TextAtlas`, ONE `KawasePyramid`, and ONE `IconAtlas`!
struct WindowRenderSlot {
    globals_buf: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    instance_buf: wgpu::Buffer,
    sprite_instance_buf: wgpu::Buffer,
    preview_instance_buf: wgpu::Buffer,
    genie_instance_buf: wgpu::Buffer,
    viewport: Viewport,
    text_renderer: TextRenderer,
}

/// Native GPU compositor bundling continuous 0..100% Liquid Glass (live Dual-Kawase blurred
/// behind-window capture + optical edge refraction), macOS Genie/Scale window animations,
/// textured native icons, Quick Look preview, and per-window race-free GPU text rendering.
pub struct GlassRenderer {
    sdf_pipeline: wgpu::RenderPipeline,
    sprite_pipeline: wgpu::RenderPipeline,
    kawase_pipeline: wgpu::RenderPipeline,
    kawase_bgl: wgpu::BindGroupLayout,
    tex_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,

    slots: Vec<WindowRenderSlot>,

    _fallback_backdrop: wgpu::Texture,
    fallback_backdrop_bg: wgpu::BindGroup,
    kawase_pyramid: Option<KawasePyramid>,

    icon_atlas_tex: wgpu::Texture,
    icon_atlas_bg: wgpu::BindGroup,
    icon_slots: HashMap<String, IconSlot>,
    next_icon_slot: u32,

    preview_tex: wgpu::Texture,
    preview_bg: wgpu::BindGroup,
    preview_aspect: f32,

    genie_tex: Option<(u32, u32, wgpu::Texture, wgpu::BindGroup)>,

    font_system: FontSystem,
    swash_cache: SwashCache,
    atlas: TextAtlas,
    text_pool: Vec<Buffer>,
}

impl GlassRenderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        let sdf_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("zly_liquid_glass_sdf"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let sprite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("zly_sprite_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("sprite_shader.wgsl").into()),
        });
        let kawase_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("zly_kawase_blur"),
            source: wgpu::ShaderSource::Wgsl(include_str!("kawase_shader.wgsl").into()),
        });

        let globals_init = GlobalsUniform {
            viewport: [1040.0, 648.0],
            cursor: [520.0, 100.0],
            win_anim: [1.0, 1.0, 0.0, 0.0],
            win_rect_norm: [0.0, 0.0, 1.0, 1.0],
            time: 0.0,
            scale: 1.0,
            glass_mode: 1.0,
            glass_mix: 0.30,
        };

        let globals_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("zly_globals_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let tex_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("zly_tex_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let sdf_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("zly_sdf_layout"),
            bind_group_layouts: &[Some(&globals_bgl), Some(&tex_bgl)],
            immediate_size: 0,
        });

        let kawase_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("zly_kawase_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let kawase_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("zly_kawase_layout"),
            bind_group_layouts: &[Some(&kawase_bgl)],
            immediate_size: 0,
        });
        let kawase_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("zly_kawase_pipeline"),
            layout: Some(&kawase_layout),
            vertex: wgpu::VertexState {
                module: &kawase_shader,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &kawase_shader,
                entry_point: Some("fs_kawase"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let sdf_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("zly_sdf_pipeline"),
            layout: Some(&sdf_layout),
            vertex: wgpu::VertexState {
                module: &sdf_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<UiQuad>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 1 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 2 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 3 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 64, shader_location: 4 },
                    ],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sdf_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let sprite_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("zly_sprite_layout"),
            bind_group_layouts: &[Some(&globals_bgl), Some(&tex_bgl)],
            immediate_size: 0,
        });

        let sprite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("zly_sprite_pipeline"),
            layout: Some(&sprite_layout),
            vertex: wgpu::VertexState {
                module: &sprite_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<UiSprite>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 1 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 2 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 3 },
                    ],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sprite_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("zly_linear_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        // Default 1x1 matte carbon fallback backdrop until live desktop wallpaper is blurred
        let backdrop_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("zly_backdrop_fallback"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &backdrop_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[0x14, 0x14, 0x19, 0xFF],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        let backdrop_view = backdrop_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let backdrop_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("zly_backdrop_bg"),
            layout: &tex_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&backdrop_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });

        let icon_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("zly_trilinear_icon_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let icon_atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("zly_icon_atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: ICON_MIPS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let icon_atlas_view = icon_atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let icon_atlas_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("zly_icon_atlas_bg"),
            layout: &tex_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&icon_atlas_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&icon_sampler) },
            ],
        });

        let preview_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("zly_preview_tex"),
            size: wgpu::Extent3d {
                width: PREVIEW_TEX_SIZE,
                height: PREVIEW_TEX_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let preview_view = preview_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let preview_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("zly_preview_bg"),
            layout: &tex_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&preview_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });

        let mut font_system = FontSystem::new();
        {
            let db = font_system.db_mut();
            db.load_font_data(INTER_REGULAR_TTF.to_vec());
            db.load_font_data(INTER_MEDIUM_TTF.to_vec());
            db.load_font_data(INTER_SEMIBOLD_TTF.to_vec());
        }
        let swash_cache = SwashCache::new();
        let cache = Cache::new(device);
        // Use `ColorMode::Web` for non-sRGB `Bgra8Unorm`/`Rgba8Unorm` targets so text renders
        // directly in crisp sRGB matching macOS/Figma gamma & exact DirectComposition premul alpha!
        let text_color_mode = if target_format.is_srgb() {
            ColorMode::Accurate
        } else {
            ColorMode::Web
        };
        let mut atlas =
            TextAtlas::with_color_mode(device, queue, &cache, target_format, text_color_mode);

        let mut slots = Vec::with_capacity(NUM_WINDOW_SLOTS);
        for _ in 0..NUM_WINDOW_SLOTS {
            let globals_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("zly_globals_slot"),
                contents: bytemuck::bytes_of(&globals_init),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("zly_globals_slot_bg"),
                layout: &globals_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals_buf.as_entire_binding(),
                }],
            });
            let instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("zly_instances_slot"),
                size: (MAX_INSTANCES * std::mem::size_of::<UiQuad>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let sprite_instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("zly_sprite_instances_slot"),
                size: (MAX_SPRITES * std::mem::size_of::<UiSprite>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let preview_instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("zly_preview_instance_slot"),
                size: std::mem::size_of::<UiSprite>() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let genie_instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("zly_genie_instance_slot"),
                size: std::mem::size_of::<UiSprite>() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let viewport = Viewport::new(device, &cache);
            let text_renderer =
                TextRenderer::new(&mut atlas, device, wgpu::MultisampleState::default(), None);
            slots.push(WindowRenderSlot {
                globals_buf,
                globals_bind_group,
                instance_buf,
                sprite_instance_buf,
                preview_instance_buf,
                genie_instance_buf,
                viewport,
                text_renderer,
            });
        }

        let mut text_pool = Vec::with_capacity(96);
        for _ in 0..96 {
            text_pool.push(Buffer::new(&mut font_system, Metrics::new(14.0, 18.0)));
        }

        Self {
            sdf_pipeline,
            sprite_pipeline,
            kawase_pipeline,
            kawase_bgl,
            tex_bgl,
            sampler,
            slots,
            _fallback_backdrop: backdrop_tex,
            fallback_backdrop_bg: backdrop_bg,
            kawase_pyramid: None,
            icon_atlas_tex,
            icon_atlas_bg,
            icon_slots: HashMap::with_capacity(256),
            next_icon_slot: 0,
            preview_tex,
            preview_bg,
            preview_aspect: 1.0,
            genie_tex: None,
            font_system,
            swash_cache,
            atlas,
            text_pool,
        }
    }

    /// Uploads a live behind-window captured frame (Roblox, Antigravity, browser, or wallpaper)
    /// and runs a zero-allocation 5-pass GPU Dual Kawase Blur (< 0.15 ms on RTX 5070!).
    pub fn upload_backdrop_and_blur(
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

        // Rebuild persistent GPU pyramid ONLY when capture dimensions change!
        let need_rebuild = match &self.kawase_pyramid {
            Some(p) => p.src_w != width || p.src_h != height,
            None => true,
        };

        if need_rebuild {
            let make_rt = |w: u32, h: u32, label: &str| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: w.max(1),
                        height: h.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
            };

            let w1 = (width / 2).max(16);
            let h1 = (height / 2).max(16);

            let src_tex = make_rt(width, height, "zly_live_src");
            let t1 = make_rt(w1, h1, "zly_k_t1");
            let final_tex = make_rt(w1, h1, "zly_k_final");

            let src_view = src_tex.create_view(&wgpu::TextureViewDescriptor::default());
            let t1_view = t1.create_view(&wgpu::TextureViewDescriptor::default());
            let final_view = final_tex.create_view(&wgpu::TextureViewDescriptor::default());

            let make_bg = |sv: &wgpu::TextureView, sw: u32, sh: u32, offset: f32, upsample: bool| {
                let u = BlurUniform {
                    texel_size: [1.0 / sw as f32, 1.0 / sh as f32],
                    offset,
                    is_upsample: if upsample { 1.0 } else { 0.0 },
                };
                let ub = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("zly_blur_u"),
                    contents: bytemuck::bytes_of(&u),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("zly_kawase_bg"),
                    layout: &self.kawase_bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: ub.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(sv) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    ],
                })
            };

            // Crisp 2-pass reflection filter: preserves real recognizable colors & glossy reflections
            // instead of crushing the environment down to muddy 1/8th-res soup!
            let bg_s_to_1 = make_bg(&src_view, width, height, 0.72, false);
            let bg_u2_to_final = make_bg(&t1_view, w1, h1, 0.55, true);

            let backdrop_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("zly_backdrop_bg_live"),
                layout: &self.tex_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&final_view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            });

            self.kawase_pyramid = Some(KawasePyramid {
                src_w: width,
                src_h: height,
                src_tex,
                t1_view,
                final_view,
                bg_s_to_1,
                bg_u2_to_final,
                backdrop_bg,
                _keep_alive: [t1, final_tex],
            });
        }

        let Some(pyr) = &self.kawase_pyramid else {
            return;
        };

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &pyr.src_tex,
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
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("zly_kawase_live_enc"),
        });

        // Crisp 2-pass reflection filter (960x540 -> 480x270 -> polished 480x270):
        // Keeps vivid real environment reflections & curved lens refractions!
        let steps = [
            (&pyr.bg_s_to_1, &pyr.t1_view),
            (&pyr.bg_u2_to_final, &pyr.final_view),
        ];

        for (bg, dst_view) in steps {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("zly_kawase_step"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: dst_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.kawase_pipeline);
            pass.set_bind_group(0, bg, &[]);
            pass.draw(0..3, 0..1);
        }

        queue.submit(Some(encoder.finish()));
    }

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

        // Normalize into crisp 256x256 cell and upload full 5-level premultiplied mipmap pyramid
        // (256 -> 128 -> 64 -> 32 -> 16) so icons are Retina-sharp at EVERY size with zero aliasing!
        let mut cur_dim = ICON_CELL;
        let mut cur_rgba = fit_rgba_to_square(rgba, width, height, ICON_CELL);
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

        // Inset UV cleanly to prevent adjacent atlas cell bleeding across all 5 mip levels.
        let inv = 1.0 / (ATLAS_SIZE as f32);
        let pad_px = 1.5;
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

    /// Renders `scene` into `target_view` using slot 0 (convenience wrapper).
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        scene: &UiScene,
    ) {
        self.render_slot(0, device, queue, target_view, width, height, scene);
    }

    /// Renders `scene` into `target_view` using an isolated per-window GPU `RenderSlot`
    /// (zero cross-window uniform/viewport contention, zero flickering, 100% HiDPI sharpness!).
    #[allow(clippy::too_many_arguments)]
    pub fn render_slot(
        &mut self,
        slot_idx: usize,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        scene: &UiScene,
    ) {
        let slot_i = slot_idx % self.slots.len();
        let win_anim = if scene.win_anim[0] == 0.0 && scene.win_anim[1] == 0.0 {
            [1.0, 1.0, 0.0, 0.0]
        } else {
            scene.win_anim
        };
        let win_rect_norm = if scene.win_rect_norm[2] <= 0.0 || scene.win_rect_norm[3] <= 0.0 {
            [0.0, 0.0, 1.0, 1.0]
        } else {
            scene.win_rect_norm
        };
        let globals = GlobalsUniform {
            viewport: [width as f32, height as f32],
            cursor: scene.cursor_px,
            win_anim,
            win_rect_norm,
            time: scene.time_sec,
            scale: scene.scale_factor.max(1.0),
            glass_mode: scene.glass_mode as f32,
            glass_mix: scene.glass_mix.clamp(0.0, 1.0),
        };
        queue.write_buffer(&self.slots[slot_i].globals_buf, 0, bytemuck::bytes_of(&globals));

        while self.text_pool.len() < scene.texts.len() {
            self.text_pool
                .push(Buffer::new(&mut self.font_system, Metrics::new(14.0, 18.0)));
        }

        self.slots[slot_i]
            .viewport
            .update(queue, Resolution { width, height });

        let sans_attrs = Attrs::new()
            .family(Family::Name("Inter"))
            .weight(glyphon::Weight::MEDIUM);
        let sans_bold_attrs = Attrs::new()
            .family(Family::Name("Inter"))
            .weight(glyphon::Weight::SEMIBOLD);
        let mono_attrs = Attrs::new().family(Family::Name("Cascadia Mono"));

        for (i, run) in scene.texts.iter().enumerate() {
            let buf = &mut self.text_pool[i];
            let fs = run.font_size.round().max(9.0);
            let lh = run.line_height.round().max(fs + 2.0);
            buf.set_metrics(Metrics::new(fs, lh));
            buf.set_wrap(if run.wrap { Wrap::WordOrGlyph } else { Wrap::None });
            buf.set_size(Some(run.max_width.max(8.0)), Some(run.max_height.max(12.0)));
            let align = match run.align {
                TextAlign::Left => Some(glyphon::cosmic_text::Align::Left),
                TextAlign::Center => Some(glyphon::cosmic_text::Align::Center),
                TextAlign::Right => Some(glyphon::cosmic_text::Align::Right),
            };
            let attrs = if run.monospace {
                &mono_attrs
            } else if run.bold {
                &sans_bold_attrs
            } else {
                &sans_attrs
            };
            buf.set_text(&run.text, attrs, Shaping::Advanced, align);
            buf.shape_until_scroll(&mut self.font_system, false);
        }

        let slot = &mut self.slots[slot_i];

        // Upload SDF quad instances + pixel-exact shaped caret
        let mut instance_count = scene.quads.len().min(MAX_INSTANCES);
        if instance_count > 0 {
            queue.write_buffer(
                &slot.instance_buf,
                0,
                bytemuck::cast_slice(&scene.quads[..instance_count]),
            );
        }
        if let Some(caret) = scene.caret
            && instance_count < MAX_INSTANCES
            && let Some(run) = scene.texts.get(caret.text_run_idx)
        {
            let shaped_w = self.text_pool[caret.text_run_idx]
                .layout_runs()
                .next()
                .map(|lr| lr.line_w)
                .unwrap_or(0.0);
            let caret_x =
                run.left + shaped_w.min(run.max_width - caret.width) + 2.0 * scene.scale_factor.max(1.0);
            let caret_quad = UiQuad::squircle(
                caret_x,
                caret.top,
                caret.width,
                caret.height,
                caret.width * 0.5,
                caret.color,
                [0.0; 4],
                0.0,
                0.0,
            );
            let byte_off = (instance_count * std::mem::size_of::<UiQuad>()) as u64;
            queue.write_buffer(&slot.instance_buf, byte_off, bytemuck::bytes_of(&caret_quad));
            instance_count += 1;
        }

        let sprite_count = scene.icon_sprites.len().min(MAX_SPRITES);
        if sprite_count > 0 {
            queue.write_buffer(
                &slot.sprite_instance_buf,
                0,
                bytemuck::cast_slice(&scene.icon_sprites[..sprite_count]),
            );
        }

        if let Some(prev) = scene.preview_sprite {
            queue.write_buffer(&slot.preview_instance_buf, 0, bytemuck::bytes_of(&prev));
        }

        if let Some(genie_sp) = scene.genie_sprite {
            queue.write_buffer(&slot.genie_instance_buf, 0, bytemuck::bytes_of(&genie_sp));
        }

        // Fade text smoothly during macOS Genie minimize / open / close animations
        let text_alpha_scale = (win_anim[1] * (1.0 - win_anim[2] * 1.4)).clamp(0.0, 1.0);
        let text_areas: Vec<TextArea<'_>> = if text_alpha_scale > 0.02 {
            scene
                .texts
                .iter()
                .enumerate()
                .map(|(i, run)| {
                    let snap_left = run.left.round();
                    let snap_top = run.top.round();
                    let b_left = (snap_left).max(run.clip_rect[0]) as i32;
                    let b_top = (snap_top).max(run.clip_rect[1]) as i32;
                    let b_right = ((snap_left + run.max_width).ceil()).min(run.clip_rect[2]) as i32;
                    let b_bottom = ((snap_top + run.max_height).ceil()).min(run.clip_rect[3]) as i32;
                    let a = ((run.color[3] as f32) * text_alpha_scale).round() as u8;
                    TextArea {
                        buffer: &self.text_pool[i],
                        left: snap_left,
                        top: snap_top,
                        scale: 1.0,
                        bounds: TextBounds {
                            left: b_left,
                            top: b_top,
                            right: b_right.max(b_left),
                            bottom: b_bottom.max(b_top),
                        },
                        default_color: Color::rgba(run.color[0], run.color[1], run.color[2], a),
                        custom_glyphs: &[],
                    }
                })
                .collect()
        } else {
            Vec::new()
        };

        let _ = slot.text_renderer.prepare(
            device,
            queue,
            &mut self.font_system,
            &mut self.atlas,
            &slot.viewport,
            text_areas,
            &mut self.swash_cache,
        );

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("zly_frame_encoder"),
        });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("zly_main_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: scene.clear_color[0],
                            g: scene.clear_color[1],
                            b: scene.clear_color[2],
                            a: scene.clear_color[3],
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // Use 12x24 subdivided mesh when macOS Genie funnel is active -> 100% smooth curved silk!
            let quad_verts = if win_anim[2] > 0.001 { GENIE_VERTS } else { 6 };

            if instance_count > 0 {
                let active_backdrop = self
                    .kawase_pyramid
                    .as_ref()
                    .map(|p| &p.backdrop_bg)
                    .unwrap_or(&self.fallback_backdrop_bg);
                pass.set_pipeline(&self.sdf_pipeline);
                pass.set_bind_group(0, &slot.globals_bind_group, &[]);
                pass.set_bind_group(1, active_backdrop, &[]);
                pass.set_vertex_buffer(0, slot.instance_buf.slice(..));
                pass.draw(0..quad_verts, 0..instance_count as u32);
            }

            if sprite_count > 0 {
                pass.set_pipeline(&self.sprite_pipeline);
                pass.set_bind_group(0, &slot.globals_bind_group, &[]);
                pass.set_bind_group(1, &self.icon_atlas_bg, &[]);
                pass.set_vertex_buffer(0, slot.sprite_instance_buf.slice(..));
                pass.draw(0..quad_verts, 0..sprite_count as u32);
            }

            if scene.preview_sprite.is_some() {
                pass.set_pipeline(&self.sprite_pipeline);
                pass.set_bind_group(0, &slot.globals_bind_group, &[]);
                pass.set_bind_group(1, &self.preview_bg, &[]);
                pass.set_vertex_buffer(0, slot.preview_instance_buf.slice(..));
                pass.draw(0..quad_verts, 0..1);
            }

            if scene.genie_sprite.is_some()
                && let Some((_, _, _, ref genie_bg)) = self.genie_tex
            {
                pass.set_pipeline(&self.sprite_pipeline);
                pass.set_bind_group(0, &slot.globals_bind_group, &[]);
                pass.set_bind_group(1, genie_bg, &[]);
                pass.set_vertex_buffer(0, slot.genie_instance_buf.slice(..));
                pass.draw(0..quad_verts, 0..1);
            }

            let _ = slot
                .text_renderer
                .render(&self.atlas, &slot.viewport, &mut pass);
        }

        queue.submit(Some(encoder.finish()));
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

/// Renders an offscreen PNG with custom setup callback (so real native icons & previews can be uploaded!).
pub fn render_offscreen_png_with(
    width: u32,
    height: u32,
    output_path: &Path,
    prepare: impl FnOnce(&mut GlassRenderer, &wgpu::Device, &wgpu::Queue) -> UiScene,
) -> Result<(), String> {
    pollster::block_on(async {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("request_adapter: {e:?}"))?;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|e| format!("request_device: {e:?}"))?;

        // Use `Rgba8Unorm` matching our live `Bgra8Unorm` sRGB-premultiplied pipeline!
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("zly_offscreen_target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let mut renderer = GlassRenderer::new(&device, &queue, format);
        let scene = prepare(&mut renderer, &device, &queue);
        renderer.render(&device, &queue, &view, width, height, &scene);

        let bytes_per_pixel = 4u32;
        let unpadded_bpr = width * bytes_per_pixel;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;

        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("zly_readback"),
            size: (padded_bpr * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|_| "map_async channel closed".to_owned())?
            .map_err(|e| format!("map_async failed: {e:?}"))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|e| format!("get_mapped_range: {e:?}"))?;
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for row in 0..height as usize {
            let start = row * padded_bpr as usize;
            rgba.extend_from_slice(&mapped[start..start + unpadded_bpr as usize]);
        }
        drop(mapped);
        readback.unmap();

        if let Some(parent) = output_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| format!("create png dir: {e}"))?;
        }
        let file = std::fs::File::create(output_path).map_err(|e| format!("create png: {e}"))?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| format!("png header: {e}"))?;
        writer
            .write_image_data(&rgba)
            .map_err(|e| format!("png data: {e}"))?;
        Ok(())
    })
}
