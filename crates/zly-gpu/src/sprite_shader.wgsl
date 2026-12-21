// Zly Instanced Retina Icon & Quick Look Image Sprite Shader (WGSL)
// Samples mipmapped 256x256 sRGB icons cleanly and outputs exact sRGB straight RGBA
// for `Bgra8Unorm` / `Rgba8Unorm` DirectComposition `PreMultiplied` blending!

struct Globals {
    viewport: vec2<f32>,
    cursor: vec2<f32>,
    win_anim: vec4<f32>,
    win_rect_norm: vec4<f32>,
    time: f32,
    scale: f32,
    glass_mode: f32,
    glass_mix: f32,
};

@group(0) @binding(0)
var<uniform> globals: Globals;

@group(1) @binding(0)
var sprite_tex: texture_2d<f32>;

@group(1) @binding(1)
var sprite_sampler: sampler;

struct SpriteInstance {
    @location(0) rect: vec4<f32>,
    @location(1) uv_rect: vec4<f32>,
    @location(2) clip_rect: vec4<f32>,
    @location(3) params: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local_pos: vec2<f32>,
    @location(2) half_size: vec2<f32>,
    @location(3) screen_pos: vec2<f32>,
    @location(4) clip_rect: vec4<f32>,
    @location(5) params: vec4<f32>,
};

fn lin_to_srgb_ch(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if (x <= 0.0031308) {
        return x * 12.92;
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

fn lin_to_srgb(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(lin_to_srgb_ch(c.r), lin_to_srgb_ch(c.g), lin_to_srgb_ch(c.b));
}

fn apply_macos_window_transform(pos: vec2<f32>) -> vec2<f32> {
    let vp = globals.viewport;
    let center = vp * 0.5;
    var p = center + (pos - center) * globals.win_anim.x;

    // 100% identical to `shader.wgsl` 12x24 curved Apple macOS Genie funnel!
    let g = clamp(globals.win_anim.z, 0.0, 1.0);
    if (g > 0.001) {
        let dock_x_norm = select(0.5, clamp(globals.win_anim.w, 0.06, 0.94), globals.win_anim.w > 0.001);
        let dock_x = vp.x * dock_x_norm;
        let dock_y = vp.y - 16.0 * globals.scale;

        let ny = clamp(p.y / max(vp.y, 1.0), 0.0, 1.0);
        let stage1 = smoothstep(0.0, 0.54, g);
        let stage2 = smoothstep(0.22, 1.0, g);

        let waist = ny * ny * (3.0 - 2.0 * ny);
        let funnel_w = mix(1.0, 0.07, stage1 * waist) * mix(1.0, 0.09, stage2 * stage2);
        let axis_x = mix(center.x, dock_x, clamp(stage1 * waist * 0.85 + stage2 * 0.25, 0.0, 1.0));
        p.x = axis_x + (p.x - center.x) * funnel_w;

        let top_y = mix(0.0, dock_y, stage2 * stage2);
        let bot_y = mix(vp.y, dock_y, smoothstep(0.0, 0.72, g));
        p.y = mix(top_y, bot_y, ny);
    }
    return p;
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, inst: SpriteInstance) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let genie_active = globals.win_anim.z > 0.001;
    var c: vec2<f32>;
    if (genie_active) {
        let cell = vid / 6u;
        let ci = vid % 6u;
        let gx = cell % 12u;
        let gy = cell / 12u;
        c = (vec2<f32>(f32(gx), f32(gy)) + corners[ci]) / vec2<f32>(12.0, 24.0);
    } else {
        c = corners[vid % 6u];
    }
    let raw_pos = inst.rect.xy + c * inst.rect.zw;
    let half_size = inst.rect.zw * 0.5;
    let local_pos = raw_pos - (inst.rect.xy + half_size);
    let uv = mix(inst.uv_rect.xy, inst.uv_rect.zw, c);

    let anim_pos = apply_macos_window_transform(raw_pos);
    let ndc_x = (anim_pos.x / globals.viewport.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (anim_pos.y / globals.viewport.y) * 2.0;

    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = uv;
    out.local_pos = local_pos;
    out.half_size = half_size;
    out.screen_pos = raw_pos;
    out.clip_rect = inst.clip_rect;
    out.params = inst.params;
    return out;
}

fn sd_squircle(p: vec2<f32>, b: vec2<f32>, r_in: f32) -> f32 {
    let r = clamp(r_in, 0.0, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(r, r);
    if (q.x > 0.0 && q.y > 0.0 && r > 0.001) {
        let u = q / r;
        let n = 4.2;
        let k = pow(pow(u.x, n) + pow(u.y, n), 1.0 / n);
        return (k - 1.0) * r;
    }
    return max(q.x, q.y) - r;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if (in.screen_pos.x < in.clip_rect.x || in.screen_pos.y < in.clip_rect.y
        || in.screen_pos.x > in.clip_rect.z || in.screen_pos.y > in.clip_rect.w) {
        discard;
    }

    let texel = textureSample(sprite_tex, sprite_sampler, in.uv);
    let r = in.params.x;
    var mask = in.params.y * clamp(globals.win_anim.y, 0.0, 1.0);
    if (r > 0.5) {
        let d = sd_squircle(in.local_pos, in.half_size, r);
        let aa = max(fwidth(d) * 0.55, 0.5);
        mask *= (1.0 - smoothstep(-aa, aa, d));
    }
    let final_a = texel.a * mask;
    if (final_a <= 0.002) {
        discard;
    }
    return vec4<f32>(lin_to_srgb(texel.rgb), final_a);
}
