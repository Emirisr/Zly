//! Core DX12/`wgpu` Liquid Glass compositor pipelines, multi-window slot cache, and `glyphon` text pass.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use glyphon::{
    Attrs, Buffer, Cache, Color, ColorMode, Family, FontSystem, Metrics, Resolution, Shaping,
    SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Wrap,
};
use wgpu::util::DeviceExt;

use crate::kawase::KawasePyramid;
use crate::scene::{IconSlot, TextAlign, UiQuad, UiScene, UiSprite};

pub(crate) const ICON_CELL: u32 = 256; // Retina native 256x256 icon resolution!
pub(crate) const ICON_MIPS: u32 = 5;   // 256 -> 128 -> 64 -> 32 -> 16 (zero cross-cell mip bleed!)
pub(crate) const ATLAS_GRID: u32 = 16; // 16x16 = 256 live 256x256 Retina icons in 4096x4096 atlas
pub(crate) const ATLAS_SIZE: u32 = ICON_CELL * ATLAS_GRID;
pub(crate) const PREVIEW_TEX_SIZE: u32 = 256;
const MAX_INSTANCES: usize = 1024;
const MAX_SPRITES: usize = 256;
const NUM_WINDOW_SLOTS: usize = 20;
const GENIE_VERTS: u32 = 20 * 40 * 6;

const INTER_REGULAR_TTF: &[u8] = include_bytes!("../assets/Inter-Regular.ttf");
const INTER_MEDIUM_TTF: &[u8] = include_bytes!("../assets/Inter-Medium.ttf");
const INTER_SEMIBOLD_TTF: &[u8] = include_bytes!("../assets/Inter-SemiBold.ttf");

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GlobalsUniform {
    viewport: [f32; 2],
    cursor: [f32; 2],
    win_anim: [f32; 4],
    win_rect_norm: [f32; 4],
    rim_optics: [f32; 4],
    time: f32,
    scale: f32,
    glass_mode: f32,
    glass_mix: f32,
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
    pub(crate) sdf_pipeline: wgpu::RenderPipeline,
    pub(crate) sprite_pipeline: wgpu::RenderPipeline,
    pub(crate) kawase_pipeline: wgpu::RenderPipeline,
    pub(crate) kawase_bgl: wgpu::BindGroupLayout,
    pub(crate) tex_bgl: wgpu::BindGroupLayout,
    pub(crate) sampler: wgpu::Sampler,

    slots: Vec<WindowRenderSlot>,

    pub(crate) _fallback_backdrop: wgpu::Texture,
    pub(crate) fallback_backdrop_bg: wgpu::BindGroup,
    pub(crate) kawase_pyramid: Option<KawasePyramid>,

    pub(crate) icon_atlas_tex: wgpu::Texture,
    pub(crate) icon_atlas_bg: wgpu::BindGroup,
    pub(crate) icon_slots: HashMap<String, IconSlot>,
    pub(crate) next_icon_slot: u32,

    pub(crate) preview_tex: wgpu::Texture,
    pub(crate) preview_bg: wgpu::BindGroup,
    pub(crate) preview_aspect: f32,

    pub(crate) genie_tex: Option<(u32, u32, wgpu::Texture, wgpu::BindGroup)>,

    pub(crate) font_system: FontSystem,
    pub(crate) swash_cache: SwashCache,
    pub(crate) atlas: TextAtlas,
    pub(crate) text_pool: Vec<Buffer>,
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
            rim_optics: crate::scene::DEFAULT_RIM_OPTICS,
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
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 80, shader_location: 5 },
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
            rim_optics: [
                scene.rim_optics[0].clamp(0.0, 1.0),
                scene.rim_optics[1].clamp(0.0, 1.0),
                scene.rim_optics[2].clamp(0.0, 1.0),
                scene.rim_optics[3].clamp(0.0, 1.0),
            ],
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
