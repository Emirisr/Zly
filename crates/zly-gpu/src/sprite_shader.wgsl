// Zly Instanced Retina Icon, Quick Look & Authentic 2-Phase macOS Quartz Genie Shader (WGSL)
//
// Genie Funnel Math (20x40 subdivided mesh = 4,800 vertices):
// - Phase 1 (g: 0.00 -> 0.44): Bottom edge accelerates smoothly to `dock_y`, while left & right
//   window edges bend inward along a stationary C2-continuous cubic S-curve hourglass channel
//   anchored between the window's top corners and the exact Dock icon target X!
// - Phase 2 (g: 0.24 -> 1.00): The window slides continuously downward like liquid fabric through
//   that stationary curved funnel — pixels passing `dock_y` clip cleanly INTO the Dock icon
//   (NEVER squashing flat into an ugly horizontal pancake!), while the trailing top edge glides
//   all the way down through the pinched funnel waist into the Dock icon!

struct Globals {
    viewport: vec2<f32>,
    cursor: vec2<f32>,
    win_anim: vec4<f32>,      // scale, opacity, genie_progress (0..1), target_dock_x_norm (0..1)
    win_rect_norm: vec4<f32>,
    rim_optics: vec4<f32>,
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
    @location(6) anim_y_clip: vec2<f32>, // (animated_y_px, dock_clip_y_px)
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

// Smooth cubic Hermite S-curve with steep organic waist pinch (authentic macOS Quartz curve!)
fn quartz_curve(u_in: f32) -> f32 {
    let u = clamp(u_in, 0.0, 1.0);
    let c = 0.5 - 0.5 * cos(3.14159265 * u);
    // Subtle extra curvature bias so the lower funnel bends gracefully like a real genie lamp!
    return mix(c, c * c * (3.0 - 2.0 * c), 0.38);
}

fn apply_external_genie(c: vec2<f32>, rect: vec4<f32>) -> vec3<f32> {
    let vp = globals.viewport;
    let g = clamp(globals.win_anim.z, 0.0, 1.0);
    let left0 = rect.x;
    let right0 = rect.x + rect.z;
    let top0 = rect.y;
    let win_h = max(rect.w, 1.0);
    let bot0 = top0 + win_h;

    let dock_x_norm = select(0.5, clamp(globals.win_anim.w, 0.06, 0.94), globals.win_anim.w > 0.001);
    let dock_x = vp.x * dock_x_norm;
    let dock_y = vp.y - 26.0 * globals.scale;

    // Phase 1 (0.00 -> 0.42): Pinch rails smoothly into the stationary S-curve funnel AND pull
    // bottom edge into the Dock slot.
    let p_pinch = smoothstep(0.0, 0.42, g);
    // Phase 2 (0.18 -> 1.00): Continuous accelerated slide pouring straight through the funnel!
    // As `p_slide -> 1.0`, the top edge reaches `dock_y` while lower rows flow past `dock_y` and
    // clip seamlessly INTO the Dock icon (ZERO flat pancake distortion at the end!).
    let p_slide_raw = smoothstep(0.18, 1.0, g);
    let p_slide = p_slide_raw * p_slide_raw * (1.35 - 0.35 * p_slide_raw);

    let total_drop = max(dock_y - top0, win_h * 0.5);
    let top_cur = top0 + total_drop * p_slide;
    // Slight natural vertical stretch/flow during slide, then gentle narrowing as tail enters dock
    let flow_height = mix(win_h, max(win_h * 0.72, dock_y - top0), p_pinch * 0.35);
    let bot_target = max(bot0, dock_y);
    let bot_cur = mix(bot0, bot_target, p_pinch) + (flow_height * 0.65) * p_slide;
    let py = mix(top_cur, bot_cur, c.y);

    // Evaluate stationary hourglass S-curve channel along the vertical corridor [top0 .. dock_y]
    let corridor_t = clamp((py - top0) / max(dock_y - top0, 1.0), 0.0, 1.0);
    let s_curve = quartz_curve(corridor_t);

    // Tight, silky late-stage taper: final 35% narrows smoothly down to a 2px thread entering the
    // Dock icon so there is ZERO harsh wide-ribbon flash at the end!
    let tail_taper = smoothstep(0.58, 1.0, g);
    let dock_half = mix(17.0, 2.0, tail_taper) * globals.scale;

    // Combine wall pinch with strong graceful funnel convergence as the trailing edge pours in
    let pinch = clamp(s_curve * p_pinch + tail_taper * tail_taper * 0.62 * (1.0 - s_curve), 0.0, 1.0);

    let left_cur = mix(left0, dock_x - dock_half, pinch);
    let right_cur = mix(right0, dock_x + dock_half, pinch);
    let px = mix(left_cur, right_cur, c.x);
    return vec3<f32>(px, py, dock_y);
}

fn apply_macos_window_transform(pos: vec2<f32>) -> vec3<f32> {
    let vp = globals.viewport;
    let center = vp * 0.5;
    var p = center + (pos - center) * globals.win_anim.x;
    let dock_y = vp.y - 16.0 * globals.scale;

    let g = clamp(globals.win_anim.z, 0.0, 1.0);
    if (g > 0.001) {
        let nx = clamp(p.x / max(vp.x, 1.0), 0.0, 1.0);
        let ny = clamp(p.y / max(vp.y, 1.0), 0.0, 1.0);
        return apply_external_genie(vec2<f32>(nx, ny), vec4<f32>(0.0, 0.0, vp.x, vp.y));
    }
    return vec3<f32>(p.x, p.y, vp.y + 100.0);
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
        let gx = cell % 20u;
        let gy = cell / 20u;
        c = (vec2<f32>(f32(gx), f32(gy)) + corners[ci]) / vec2<f32>(20.0, 40.0);
    } else {
        c = corners[vid % 6u];
    }
    let raw_pos = inst.rect.xy + c * inst.rect.zw;
    let half_size = inst.rect.zw * 0.5;
    let local_pos = raw_pos - (inst.rect.xy + half_size);
    let uv = mix(inst.uv_rect.xy, inst.uv_rect.zw, c);

    var anim_res: vec3<f32>;
    if (genie_active && inst.params.z > 0.5) {
        anim_res = apply_external_genie(c, inst.rect);
    } else {
        anim_res = apply_macos_window_transform(raw_pos);
    }
    let anim_pos = anim_res.xy;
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
    out.anim_y_clip = vec2<f32>(anim_pos.y, anim_res.z);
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

    // Authentic Pour-Into-Dock clip: pixels sliding past `dock_y` vanish smoothly INTO the Dock icon!
    if (globals.win_anim.z > 0.001 && in.anim_y_clip.x > in.anim_y_clip.y) {
        discard;
    }

    let texel = textureSample(sprite_tex, sprite_sampler, in.uv);
    let r = in.params.x;
    var mask = in.params.y * clamp(globals.win_anim.y, 0.0, 1.0);
    if (globals.win_anim.z > 0.001) {
        // Soft 6px feather right as the pouring window enters the Dock top rim + gentle tail fade
        // so the final 2px thread slips cleanly into the Dock icon with zero harsh glare!
        let dist_to_dock = in.anim_y_clip.y - in.anim_y_clip.x;
        mask *= smoothstep(0.0, 6.0 * globals.scale, dist_to_dock);
        let tail_fade = 1.0 - smoothstep(0.72, 1.0, globals.win_anim.z) * 0.65;
        mask *= tail_fade;
    }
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
