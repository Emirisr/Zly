// Zly Physically-Based 3D Liquid Glass Optical Shader + Crisp Vector SDF (WGSL)
//
// Outputs exact sRGB-encoded straight RGBA so `BlendState::ALPHA_BLENDING` into a
// `Bgra8Unorm` / `Rgba8Unorm` DirectComposition `PreMultiplied` swapchain produces
// 100% mathematically exact sRGB-premultiplied pixels (ZERO gamma-alpha white fog,
// ZERO dark corner fringes, TRUE hardware transparency through glass!).
//
// Quad Kinds (`params.z`):
//   0  = Standard Squircle (Windows, Cards, Panels, Buttons)
//  22  = 3D Sculpted Floating Glass Capsule (macOS Dock / Floating Pills with soft 3D shadow)
//  23  = Fullscreen / Backdrop Wallpaper Quad (used for offscreen visual audits)
//  1..21 = Razor-Sharp Analytical 2D Vector Icons (fwidth-exact 1px AA)

struct Globals {
    viewport: vec2<f32>,
    cursor: vec2<f32>,
    win_anim: vec4<f32>,      // scale, opacity, genie_progress, 0.0
    win_rect_norm: vec4<f32>, // (win_x/mon_w, win_y/mon_h, win_w/mon_w, win_h/mon_h)
    rim_optics: vec4<f32>,    // (refract, bevel, specular, dispersion_depth) in 0..1
    time: f32,
    scale: f32,
    glass_mode: f32,          // 0 = Matte, 1+ = Liquid Glass
    glass_mix: f32,           // Continuous 0.0..1.0 Liquid Glass intensity
};

@group(0) @binding(0)
var<uniform> globals: Globals;

@group(1) @binding(0)
var backdrop_tex: texture_2d<f32>;

@group(1) @binding(1)
var backdrop_sampler: sampler;

struct InstanceInput {
    @location(0) rect: vec4<f32>,
    @location(1) fill_color: vec4<f32>,
    @location(2) fill_color_b: vec4<f32>,
    @location(3) border_color: vec4<f32>,
    // corner_radius, border_width, kind, glass_strength
    @location(4) params: vec4<f32>,
    @location(5) clip_rect: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
    @location(1) half_size: vec2<f32>,
    @location(2) screen_pos: vec2<f32>,
    @location(3) fill_color: vec4<f32>,
    @location(4) fill_color_b: vec4<f32>,
    @location(5) border_color: vec4<f32>,
    @location(6) params: vec4<f32>,
    @location(7) clip_rect: vec4<f32>,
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

    // Authentic 2-Stage Curved Apple macOS Quartz Genie Funnel (12x24 subdivided mesh!)
    let g = clamp(globals.win_anim.z, 0.0, 1.0);
    if (g > 0.001) {
        let dock_x_norm = select(0.5, clamp(globals.win_anim.w, 0.06, 0.94), globals.win_anim.w > 0.001);
        let dock_x = vp.x * dock_x_norm;
        let dock_y = vp.y - 14.0 * globals.scale;

        let s1 = smoothstep(0.0, 0.46, g);
        let s2 = smoothstep(0.26, 1.0, g);
        let ny = clamp(p.y / max(vp.y, 1.0), 0.0, 1.0);
        let py = mix(mix(0.0, dock_y, s2 * s2), mix(vp.y, dock_y, s1), ny);
        let corridor_t = clamp(py / max(dock_y, 1.0), 0.0, 1.0);
        let s_curve = 0.5 - 0.5 * cos(3.14159265 * corridor_t);
        let pinch = clamp(s_curve * s1, 0.0, 1.0);

        let dock_half = 26.0 * globals.scale;
        let nx = clamp(p.x / max(vp.x, 1.0), 0.0, 1.0);
        let px = mix(mix(0.0, dock_x - dock_half, pinch), mix(vp.x, dock_x + dock_half, pinch), nx);
        p = vec2<f32>(px, py);
    }
    return p;
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, inst: InstanceInput) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let genie_active = globals.win_anim.z > 0.001;
    var uv: vec2<f32>;
    if (genie_active) {
        let cell = vid / 6u;
        let ci = vid % 6u;
        let gx = cell % 20u;
        let gy = cell / 20u;
        uv = (vec2<f32>(f32(gx), f32(gy)) + corners[ci]) / vec2<f32>(20.0, 40.0);
    } else {
        uv = corners[vid % 6u];
    }
    let kind = i32(inst.params.z + 0.5);
    // Keep quad bounds razor-tight (2px AA padding only) so ZERO dark outer shadow rectangle
    // EVER appears around the Dock or floating menus!
    let pad = 2.0 * globals.scale;
    let expanded_origin = inst.rect.xy - vec2<f32>(pad, pad);
    let expanded_size = inst.rect.zw + vec2<f32>(pad * 2.0, pad * 2.0);
    let raw_pos = expanded_origin + uv * expanded_size;

    let half_size = inst.rect.zw * 0.5;
    let center = inst.rect.xy + half_size;
    let local_pos = raw_pos - center;

    let anim_pos = select(apply_macos_window_transform(raw_pos), raw_pos, kind == 4);
    let ndc_x = (anim_pos.x / globals.viewport.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (anim_pos.y / globals.viewport.y) * 2.0;

    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.local_pos = local_pos;
    out.half_size = half_size;
    out.screen_pos = raw_pos;
    out.fill_color = inst.fill_color;
    out.fill_color_b = inst.fill_color_b;
    out.border_color = inst.border_color;
    out.params = inst.params;
    out.clip_rect = inst.clip_rect;
    return out;
}

fn sd_squircle_n(p: vec2<f32>, b: vec2<f32>, r_in: f32, n: f32) -> f32 {
    let min_b = min(b.x, b.y);
    let r = clamp(r_in, 0.0, min_b);
    let q = abs(p) - b + vec2<f32>(r, r);
    // True Euclidean circle / full stadium pill when corner radius reaches half-thickness
    // (macOS Traffic-Light circles, slider knobs, pill capsules).
    if (r >= min_b - 0.75) {
        return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
    }
    if (q.x > 0.0 && q.y > 0.0 && r > 0.001) {
        let u = q / r;
        let k = pow(pow(u.x, n) + pow(u.y, n), 1.0 / n);
        return (k - 1.0) * r;
    }
    return max(q.x, q.y) - r;
}

fn sd_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * h);
}

fn sd_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r, r);
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn sd_topbar_liquid_notch(
    px: f32,
    py: f32,
    hw: f32,
    h_tot: f32,
    r_bot: f32,
    r_neck: f32,
) -> f32 {
    if (py <= r_neck) {
        var d_side = 0.0;
        if (px <= hw + r_neck) {
            d_side = r_neck - length(vec2<f32>(px - (hw + r_neck), py - r_neck));
        } else {
            d_side = length(vec2<f32>(px - (hw + r_neck), py));
        }
        return max(d_side, py - h_tot);
    }
    let bx = px - (hw - r_bot);
    let by = py - (h_tot - r_bot);
    if (bx > 0.0 && by > 0.0) {
        return length(vec2<f32>(bx, by)) - r_bot;
    }
    return max(px - hw, py - h_tot);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let kind = i32(in.params.z + 0.5);
    if (kind != 48
        && (in.screen_pos.x < in.clip_rect.x || in.screen_pos.y < in.clip_rect.y
            || in.screen_pos.x > in.clip_rect.z || in.screen_pos.y > in.clip_rect.w)) {
        discard;
    }

    let win_alpha = clamp(globals.win_anim.y, 0.0, 1.0);
    let r = in.params.x;
    let border_w = in.params.y;
    let glass_strength = in.params.w;

    // --- Kind 23: Backdrop Preview Quad (offscreen audit helper) ---
    if (kind == 23) {
        let vp = max(globals.viewport, vec2<f32>(1.0, 1.0));
        let local_uv = clamp(in.screen_pos / vp, vec2<f32>(0.0), vec2<f32>(1.0));
        let base_uv = clamp(
            globals.win_rect_norm.xy + local_uv * globals.win_rect_norm.zw,
            vec2<f32>(0.001),
            vec2<f32>(0.999),
        );
        let bg = textureSample(backdrop_tex, backdrop_sampler, base_uv).rgb;
        return vec4<f32>(lin_to_srgb(bg), 1.0);
    }

    // --- Kind 46: Adaptive App Harmony Frosted Live-Blur Shelf (H2 customizable mode) ---
    if (kind == 46) {
        let vp = max(globals.viewport, vec2<f32>(1.0, 1.0));
        let local_uv = clamp(in.screen_pos / vp, vec2<f32>(0.0), vec2<f32>(1.0));
        let base_uv = clamp(
            globals.win_rect_norm.xy + local_uv * globals.win_rect_norm.zw,
            vec2<f32>(0.002),
            vec2<f32>(0.998),
        );
        let raw_bg = textureSample(backdrop_tex, backdrop_sampler, base_uv).rgb;
        // Gently desaturate dark frosted glass so vivid wallpaper never clashes under dark apps.
        let lum = dot(raw_bg, vec3<f32>(0.299, 0.587, 0.114));
        let calm_bg = mix(vec3<f32>(lum), raw_bg, 0.55) * 0.72;
        let tint_opacity = clamp(glass_strength, 0.0, 1.0);
        let blended = mix(calm_bg, in.fill_color.rgb, tint_opacity);
        let final_a = clamp(in.fill_color.a, 0.0, 1.0) * win_alpha;
        return vec4<f32>(lin_to_srgb(blended), final_a);
    }

    // --- Kind 47: TopBar-Attached Seamless Concave-Shoulder Liquid Droplet ---
    // Discards `py < 0.0` (eliminates `vs_main`'s 2px AA padding from overlapping TopBar and
    // creating a 2px double-stacked dark seam line!) and matches TopBar's exact glass formula.
    if (kind == 47) {
        let h_tot = max(in.half_size.y * 2.0, 1.0);
        let py = in.local_pos.y + in.half_size.y;
        if (py < 0.0) {
            discard;
        }
        let px = abs(in.local_pos.x);
        let r_neck = clamp(in.params.y, 0.0, min(in.half_size.x * 0.42, h_tot * 0.48));
        let hw = max(in.half_size.x - r_neck, 1.0);
        let r_bot = clamp(in.params.x, 0.0, min(hw, max(h_tot - r_neck, 0.0)));

        let d = sd_topbar_liquid_notch(px, py, hw, h_tot, r_bot, r_neck);

        let aa = max(fwidth(d) * 0.55, 0.55);
        let shape_alpha = 1.0 - smoothstep(-aa, aa, d);
        if (shape_alpha <= 0.001) {
            discard;
        }

        var col = in.fill_color.rgb;
        var alpha = in.fill_color.a;
        let mix_t = clamp(globals.glass_mix, 0.0, 1.0);
        let eff_mix = mix_t * clamp(glass_strength, 0.0, 1.0);
        if (eff_mix > 0.005) {
            // Identical formula to the Top Menu Bar (`!has_rounded_edge` path below)
            // so TopBar and the hanging liquid droplet have 0.00% color or opacity mismatch!
            alpha = mix(alpha, alpha * 0.62, eff_mix);
            col = col * (1.0 + 0.14 * eff_mix);
        }

        let final_a = clamp(alpha * shape_alpha, 0.0, 1.0) * win_alpha;
        return vec4<f32>(lin_to_srgb(col), final_a);
    }

    // --- Kind 48: Snap Ghost Preview with Exact Complementary Curved Notch Cutout ---
    // Renders an unbroken full-zone Ghost Preview frame and cuts out ONLY the exact curved SDF
    // silhouette of `kind == 47` (`smoothstep(-aa, aa, d_notch)`), so there is ZERO rectangular
    // bite around the concave shoulders AND ZERO ghost bleed behind the translucent droplet!
    if (kind == 48) {
        let d = sd_squircle_n(in.local_pos, in.half_size, r, 4.2);
        let aa = max(fwidth(d) * 0.55, 0.55);
        var shape_alpha = 1.0 - smoothstep(-aa, aa, d);
        if (shape_alpha <= 0.001) {
            discard;
        }

        // Exact complementary cutout along the curved TopBar liquid droplet boundary
        if (in.clip_rect.z > 0.5) {
            let n_cx = in.fill_color_b.x;
            let n_top = in.fill_color_b.y;
            let n_hw = in.fill_color_b.z;
            let n_h = in.fill_color_b.w;
            let n_rbot = in.clip_rect.x;
            let n_rneck = in.clip_rect.y;
            let py_n = in.screen_pos.y - n_top;
            if (py_n >= 0.0) {
                let px_n = abs(in.screen_pos.x - n_cx);
                let d_n = sd_topbar_liquid_notch(px_n, py_n, n_hw, n_h, n_rbot, n_rneck);
                let n_aa = max(fwidth(d_n) * 0.55, 0.55);
                shape_alpha *= smoothstep(-n_aa, n_aa, d_n);
                if (shape_alpha <= 0.001) {
                    discard;
                }
            }
        }

        var col = in.fill_color.rgb;
        var alpha = in.fill_color.a;
        if (border_w > 0.01) {
            let inner = smoothstep(-border_w - aa, -border_w, d);
            let border_mask = inner * shape_alpha;
            col = mix(col, in.border_color.rgb, border_mask * in.border_color.a);
            alpha = max(alpha, in.border_color.a * border_mask);
        }
        let final_a = clamp(alpha * shape_alpha, 0.0, 1.0) * win_alpha;
        return vec4<f32>(lin_to_srgb(col), final_a);
    }

    // --- Kind 0 (Squircle), Kind 22 (3D Glass Capsule), Kind 44 (Horiz Grad), Kind 45 (Flat TopBar-Matched Panel) ---
    if (kind == 0 || kind == 22 || kind == 44 || kind == 45) {
        let is_capsule = (kind == 22);
        let is_horiz_grad = (kind == 44);
        let is_flat_panel = (kind == 45);
        // Smooth organic rounded macOS capsule curvature (n = 3.0) vs crisp window squircle (n = 4.2)
        let n_exp = select(4.2, 3.0, is_capsule);
        let d = sd_squircle_n(in.local_pos, in.half_size, r, n_exp);
        let aa = max(fwidth(d) * 0.55, 0.55);
        let shape_alpha = 1.0 - smoothstep(-aa, aa, d);

        // ZERO blurry outer drop-shadow halo outside the rounded capsule!
        if (shape_alpha <= 0.001) {
            discard;
        }
        let shadow_alpha = 0.0;

        let nx_norm = clamp((in.local_pos.x + in.half_size.x) / max(in.half_size.x * 2.0, 1.0), 0.0, 1.0);
        let ny_norm = clamp((in.local_pos.y + in.half_size.y) / max(in.half_size.y * 2.0, 1.0), 0.0, 1.0);
        let grad_t = select(ny_norm, nx_norm, is_horiz_grad);
        let fill_rgba = mix(in.fill_color, in.fill_color_b, grad_t);
        var col = fill_rgba.rgb;
        var alpha = fill_rgba.a;

        let mix_t = clamp(globals.glass_mix, 0.0, 1.0);
        let eff_mix = mix_t * clamp(glass_strength, 0.0, 1.0);

        // Kind 45: Pure Flat TopBar-Matched Matte/Smoked Panel!
        // Uses the EXACT same single-tone opacity & color formula as the Top Menu Bar:
        // ZERO vertical brightening gradient (`top_sheen`), ZERO bottom darkening (`bot_depth`),
        // ZERO wallpaper color bleed, ZERO gradient border — strictly 1 uniform calm tone!
        if (is_flat_panel) {
            if (eff_mix > 0.005) {
                alpha = mix(alpha, alpha * 0.62, eff_mix);
                col = col * (1.0 + 0.14 * eff_mix);
            }
            if (border_w > 0.01) {
                let inner = smoothstep(-border_w - aa, -border_w, d);
                let border_mask = inner * shape_alpha;
                col = mix(col, in.border_color.rgb, border_mask * in.border_color.a);
                alpha = max(alpha, in.border_color.a * border_mask);
            }
            let final_a = clamp(alpha * shape_alpha, 0.0, 1.0) * win_alpha;
            return vec4<f32>(lin_to_srgb(col), final_a);
        }

        // User-customizable optical rim parameters (all 0.0..=1.0):
        // x = refraction/reflection bend, y = bevel width, z = edge specular/hairline, w = chromatic+TIR depth
        let rim_refract = clamp(globals.rim_optics.x, 0.0, 1.0);
        let rim_bevel = clamp(globals.rim_optics.y, 0.0, 1.0);
        let rim_spec = clamp(globals.rim_optics.z, 0.0, 1.0);
        let rim_depth = clamp(globals.rim_optics.w, 0.0, 1.0);

        if (eff_mix > 0.005 || is_capsule) {
            let vp = max(globals.viewport, vec2<f32>(1.0, 1.0));
            let local_uv = clamp(in.screen_pos / vp, vec2<f32>(0.0), vec2<f32>(1.0));
            let base_uv = clamp(
                globals.win_rect_norm.xy + local_uv * globals.win_rect_norm.zw,
                vec2<f32>(0.002),
                vec2<f32>(0.998),
            );

            // Analytical 2D outward unit normal of the squircle/capsule boundary
            let grad = vec2<f32>(dpdx(d), dpdy(d));
            let n2 = grad / max(length(grad), 1e-4);

            // Customizable 3D Convex Glass Bevel Heightfield:
            // - Flat full-width bars (`r < 1.0`, Top Menu Bar) stay optically flat.
            // - Rounded surfaces scale bevel smoothly from 0px (macOS Classic flat frosted)
            //   up to 9.5px (deep 3D crystal capsule) based on user `rim_bevel`.
            let has_rounded_edge = r >= 1.0;
            let bevel_base_px = select(6.8, 9.6, is_capsule) * rim_bevel * globals.scale;
            let has_bevel = has_rounded_edge && (bevel_base_px >= 0.45);
            let max_bevel = min(in.half_size.x, in.half_size.y) * 0.28;
            let bevel_px = select(1.0, min(bevel_base_px, max(max_bevel, 1.0)), has_bevel);
            let inset_t = select(1.0, clamp(-d / bevel_px, 0.0, 1.0), has_bevel);
            let dome_slope = 1.0 - inset_t;
            let dome_curve = dome_slope * dome_slope;
            let nz = sqrt(max(1.0 - dome_curve * 0.92, 0.05));
            let n3 = normalize(vec3<f32>(n2 * (dome_slope * 0.96), nz));

            // Physical Glass Schlick Fresnel scaled cleanly by bevel & refraction controls
            let fresnel = select(
                0.0,
                (0.04 + 0.96 * pow(clamp(1.0 - n3.z, 0.0, 1.0), 4.8)) * smoothstep(0.02, 0.20, rim_bevel),
                has_bevel,
            );

            // Snell Lens Refraction + optional chromatic micro-dispersion strictly on curved rim
            let refract_px = mix(4.0, 20.0, eff_mix) * rim_refract * globals.scale;
            let disp_px = mix(0.4, 2.2, eff_mix) * rim_depth * rim_refract * globals.scale;
            let refract_uv = -n2 * (dome_curve * refract_px) / vp * globals.win_rect_norm.zw;
            let disp_uv = n2 * (dome_curve * dome_slope * disp_px) / vp * globals.win_rect_norm.zw;

            let uv_r = clamp(base_uv + refract_uv - disp_uv, vec2<f32>(0.001), vec2<f32>(0.999));
            let uv_g = clamp(base_uv + refract_uv, vec2<f32>(0.001), vec2<f32>(0.999));
            let uv_b = clamp(base_uv + refract_uv + disp_uv, vec2<f32>(0.001), vec2<f32>(0.999));
            let raw_refract = vec3<f32>(
                textureSample(backdrop_tex, backdrop_sampler, uv_r).r,
                textureSample(backdrop_tex, backdrop_sampler, uv_g).g,
                textureSample(backdrop_tex, backdrop_sampler, uv_b).b,
            );

            let refl_px = mix(8.0, 32.0, eff_mix) * rim_refract * globals.scale;
            let refl_uv = clamp(
                base_uv + n2 * (dome_slope * refl_px) / vp * globals.win_rect_norm.zw,
                vec2<f32>(0.001),
                vec2<f32>(0.999),
            );
            let raw_reflect = textureSample(backdrop_tex, backdrop_sampler, refl_uv).rgb;

            // Desaturate refracted environment softly at low dispersion so smoked dark glass
            // stays refined neutral carbon rather than picking up loud neon wallpaper bleed.
            let sat_keep = mix(0.42, 0.92, rim_depth);
            let lum_ref = dot(raw_refract, vec3<f32>(0.299, 0.587, 0.114));
            let env_refract = mix(vec3<f32>(lum_ref), raw_refract, sat_keep);
            let lum_rfl = dot(raw_reflect, vec3<f32>(0.299, 0.587, 0.114));
            let env_reflect = mix(vec3<f32>(lum_rfl), raw_reflect, sat_keep);

            // Optical glass specular strictly on the outer curved lip + razor-thin macOS hairline
            let view_dir = vec3<f32>(0.0, 0.0, 1.0);
            let l_top = normalize(vec3<f32>(-0.18, -0.92, 0.35));
            let l_bot = normalize(vec3<f32>(0.15, 0.92, 0.36));
            let h_top = normalize(l_top + view_dir);
            let h_bot = normalize(l_bot + view_dir);
            let spec_top = select(0.0, pow(max(dot(n3, h_top), 0.0), 92.0), has_bevel);
            let spec_bot = select(0.0, pow(max(dot(n3, h_bot), 0.0), 72.0) * 0.30, has_bevel);

            let cur_delta = (globals.cursor - in.screen_pos) / max(140.0 * globals.scale, 1.0);
            let cur_falloff = exp(-dot(cur_delta, cur_delta) * 1.8);
            let spec_cursor = select(0.0, cur_falloff * dome_curve * dome_slope * 0.22, has_bevel);

            // Crisp 1.15px outer specular rim lip (works in macOS Classic even when bevel == 0!)
            let rim_lip = select(0.0, smoothstep(1.35 * globals.scale, 0.0, -d), has_rounded_edge);
            let tir_band = select(
                0.0,
                smoothstep(0.5 * globals.scale, 1.6 * globals.scale, -d)
                    * (1.0 - smoothstep(1.6 * globals.scale, 3.8 * globals.scale, -d))
                    * rim_depth,
                has_bevel,
            );

            let top_sheen = select(0.0, (1.0 - smoothstep(0.0, 0.24, ny_norm)) * 0.008 * rim_spec, has_rounded_edge);
            let bot_depth = select(0.0, smoothstep(0.70, 1.0, ny_norm) * 0.010 * (0.4 + 0.6 * rim_depth), has_rounded_edge);

            if (eff_mix > 0.005) {
                if (!has_rounded_edge) {
                    // Full-width flat bars (Top Menu Bar & Full-Width Flat Dock): clean unified tint
                    // with hardware glass translucency and zero edge bevel.
                    alpha = mix(alpha, alpha * 0.62, eff_mix);
                    col = col * (1.0 + 0.14 * eff_mix);
                } else {
                    let rim_env = mix(env_refract, env_reflect * 1.16, 0.56);
                    let refl_contrib = rim_env * fresnel * dome_curve * rim_refract * (0.84 + 0.78 * eff_mix);

                    let spec_color = mix(
                        vec3<f32>(0.94, 0.96, 1.0),
                        env_reflect * 1.06 + vec3<f32>(0.38),
                        0.42 * rim_refract,
                    );
                    let spec_light = (spec_top * 0.52 + spec_bot * 0.34 + spec_cursor) * rim_spec * (0.30 + 0.70 * eff_mix);
                    // Classic macOS top-weighted crisp hairline catch around the capsule/panel perimeter
                    let top_bias = 0.28 + 0.72 * max(0.0, -n2.y);
                    let edge_catch = rim_lip * (0.09 + 0.19 * top_bias) * rim_spec * (0.35 + 0.65 * eff_mix);

                    col = col * (1.0 + 0.16 * eff_mix) + refl_contrib + spec_color * (spec_light + edge_catch) + vec3<f32>(top_sheen);
                    col *= (1.0 - tir_band * 0.22 * eff_mix);
                    col = max(col - vec3<f32>(bot_depth * 0.35), vec3<f32>(0.0));

                    let min_body_a = select(0.28, 0.16, is_capsule);
                    let body_alpha = mix(alpha, min_body_a * alpha, pow(eff_mix, 0.86));
                    let rim_boost = (fresnel * dome_curve * 0.68 * rim_refract + (spec_light + edge_catch) * 0.72) * eff_mix;
                    alpha = clamp(body_alpha + rim_boost, body_alpha, 0.94);
                }
            } else if (is_capsule) {
                // 0% Matte 3D Dock Capsule: 100% SOLID OPAQUE (ZERO transparency bleed!) + subtle machined edge
                let bevel_hi = (spec_top * 0.04 + rim_lip * max(0.0, -n2.y) * 0.05) * rim_spec + top_sheen * 0.5;
                let bevel_lo = rim_lip * max(0.0, n2.y) * 0.03 * rim_spec + bot_depth;
                col = max(col + vec3<f32>(bevel_hi) - vec3<f32>(bevel_lo), vec3<f32>(0.0));
                alpha = 1.0;
            }
        }

        // Border handling: crisp themed hairline on Matte; top-lit optical hairline on Liquid Glass
        if (border_w > 0.01) {
            let inner = smoothstep(-border_w - aa, -border_w, d);
            let border_mask = inner * shape_alpha;
            let dark_bdr_vis = select(1.0, 1.0 - smoothstep(0.05, 0.45, eff_mix), glass_strength > 0.01);
            if (dark_bdr_vis > 0.005) {
                col = mix(col, in.border_color.rgb, border_mask * in.border_color.a * dark_bdr_vis);
                alpha = max(alpha, in.border_color.a * border_mask * dark_bdr_vis);
            }
            if (glass_strength > 0.01 && eff_mix > 0.05) {
                let rim_vis = 0.25 + 0.75 * rim_spec;
                let glass_rim_lum = mix(0.32, 0.09, ny_norm) * eff_mix * rim_vis;
                col = mix(col, col + vec3<f32>(glass_rim_lum), border_mask * 0.62);
                alpha = max(alpha, border_mask * (0.20 + 0.24 * (1.0 - ny_norm)) * eff_mix * rim_vis);
            }
        }

        let final_a = clamp(alpha * shape_alpha + shadow_alpha, 0.0, 1.0) * win_alpha;
        let final_col = select(
            lin_to_srgb(col),
            lin_to_srgb(col) * (alpha * shape_alpha / max(alpha * shape_alpha + shadow_alpha, 1e-4)),
            shadow_alpha > 0.001,
        );
        return vec4<f32>(final_col, final_a);
    }

    // --- Analytical 2D Vector Icons (`kind 1..21`) with fwidth-exact 1px Retina AA ---
    let min_half = max(min(in.half_size.x, in.half_size.y), 1.0);
    let p = in.local_pos / min_half;
    let stroke = max(0.115, 1.48 / min_half);
    var d = 10.0;

    if (kind == 1) {
        // Magnifying Glass (Spotlight Search)
        let ring = abs(length(p - vec2<f32>(-0.14, -0.14)) - 0.45) - stroke * 0.56;
        let handle = sd_segment(p, vec2<f32>(0.19, 0.19), vec2<f32>(0.68, 0.68)) - stroke * 0.62;
        d = min(ring, handle);
    } else if (kind == 2) {
        // Folder
        let body = sd_box(p - vec2<f32>(0.0, 0.12), vec2<f32>(0.64, 0.42), 0.13);
        let tab = sd_box(p - vec2<f32>(-0.29, -0.26), vec2<f32>(0.27, 0.16), 0.08);
        d = abs(min(body, tab)) - stroke * 0.48;
    } else if (kind == 3) {
        // Applications 2x2 Grid
        let q = abs(p) - vec2<f32>(0.34, 0.34);
        d = sd_box(q, vec2<f32>(0.22, 0.22), 0.09);
    } else if (kind == 4) {
        // Document
        let frame = abs(sd_box(p, vec2<f32>(0.50, 0.64), 0.14)) - stroke * 0.50;
        let l1 = sd_segment(p, vec2<f32>(-0.24, -0.18), vec2<f32>(0.24, -0.18)) - stroke * 0.46;
        let l2 = sd_segment(p, vec2<f32>(-0.24, 0.10), vec2<f32>(0.16, 0.10)) - stroke * 0.46;
        d = min(frame, min(l1, l2));
    } else if (kind == 5) {
        // Chevron Left
        let a1 = sd_segment(p, vec2<f32>(0.22, -0.44), vec2<f32>(-0.26, 0.0)) - stroke * 0.54;
        let a2 = sd_segment(p, vec2<f32>(-0.26, 0.0), vec2<f32>(0.22, 0.44)) - stroke * 0.54;
        d = min(a1, a2);
    } else if (kind == 6) {
        // Drive
        let outer = abs(sd_box(p, vec2<f32>(0.62, 0.42), 0.14)) - stroke * 0.50;
        let dot_led = length(p - vec2<f32>(0.34, 0.14)) - 0.09;
        let line = sd_segment(p, vec2<f32>(-0.42, 0.14), vec2<f32>(0.12, 0.14)) - stroke * 0.46;
        d = min(outer, min(dot_led, line));
    } else if (kind == 7) {
        // Desktop Monitor
        let screen = abs(sd_box(p - vec2<f32>(0.0, -0.10), vec2<f32>(0.62, 0.44), 0.12)) - stroke * 0.50;
        let stand = sd_segment(p, vec2<f32>(-0.26, 0.56), vec2<f32>(0.26, 0.56)) - stroke * 0.52;
        let neck = sd_segment(p, vec2<f32>(0.0, 0.34), vec2<f32>(0.0, 0.56)) - stroke * 0.48;
        d = min(screen, min(stand, neck));
    } else if (kind == 8) {
        // Close X
        let s1 = sd_segment(p, vec2<f32>(-0.46, -0.46), vec2<f32>(0.46, 0.46)) - stroke * 0.65;
        let s2 = sd_segment(p, vec2<f32>(0.46, -0.46), vec2<f32>(-0.46, 0.46)) - stroke * 0.65;
        d = min(s1, s2);
    } else if (kind == 9) {
        // Minimize -
        d = sd_segment(p, vec2<f32>(-0.50, 0.0), vec2<f32>(0.50, 0.0)) - stroke * 0.65;
    } else if (kind == 10) {
        // Plus +
        let h_seg = sd_segment(p, vec2<f32>(-0.48, 0.0), vec2<f32>(0.48, 0.0)) - stroke * 0.62;
        let v_seg = sd_segment(p, vec2<f32>(0.0, -0.48), vec2<f32>(0.0, 0.48)) - stroke * 0.62;
        d = min(h_seg, v_seg);
    } else if (kind == 11) {
        // Clean Precision Gear (Settings)
        let ring = abs(length(p) - 0.38) - stroke * 0.62;
        let angle = atan2(p.y, p.x);
        let radial = length(p);
        let teeth = max(abs(radial - 0.62) - 0.12, (0.64 - abs(cos(angle * 4.0))) * 0.28);
        d = min(ring, teeth);
    } else if (kind == 12) {
        // Checkmark Tick
        let t1 = sd_segment(p, vec2<f32>(-0.48, 0.04), vec2<f32>(-0.12, 0.42)) - stroke * 0.65;
        let t2 = sd_segment(p, vec2<f32>(-0.12, 0.42), vec2<f32>(0.52, -0.36)) - stroke * 0.65;
        d = min(t1, t2);
    } else if (kind == 13) {
        // Chevron Up
        let a1 = sd_segment(p, vec2<f32>(-0.42, 0.20), vec2<f32>(0.0, -0.24)) - stroke * 0.56;
        let a2 = sd_segment(p, vec2<f32>(0.0, -0.24), vec2<f32>(0.42, 0.20)) - stroke * 0.56;
        d = min(a1, a2);
    } else if (kind == 14) {
        // Chevron Down
        let a1 = sd_segment(p, vec2<f32>(-0.42, -0.20), vec2<f32>(0.0, 0.24)) - stroke * 0.56;
        let a2 = sd_segment(p, vec2<f32>(0.0, 0.24), vec2<f32>(0.42, -0.20)) - stroke * 0.56;
        d = min(a1, a2);
    } else if (kind == 15) {
        // Kind 15: Crisp Zly Flat 2D Brand Mark
        let frame = abs(sd_box(p, vec2<f32>(0.70, 0.70), 0.24)) - stroke * 0.52;
        let z_top = sd_segment(p, vec2<f32>(-0.34, -0.32), vec2<f32>(0.34, -0.32)) - stroke * 0.64;
        let z_diag = sd_segment(p, vec2<f32>(0.34, -0.32), vec2<f32>(-0.34, 0.32)) - stroke * 0.64;
        let z_bot = sd_segment(p, vec2<f32>(-0.34, 0.32), vec2<f32>(0.34, 0.32)) - stroke * 0.64;
        d = min(frame, min(z_top, min(z_diag, z_bot)));
    } else if (kind == 16) {
        // Kind 16: Retina SF-Style Wi-Fi 3-Arc Icon
        let o = p - vec2<f32>(0.0, 0.46);
        let r_len = length(o);
        let cone = max(abs(o.x) + o.y * 0.94, o.y);
        let dot_b = length(p - vec2<f32>(0.0, 0.48)) - 0.13;
        let arc1 = max(abs(r_len - 0.40) - stroke * 0.54, cone);
        let arc2 = max(abs(r_len - 0.72) - stroke * 0.54, cone);
        let arc3 = max(abs(r_len - 1.04) - stroke * 0.54, cone);
        d = min(dot_b, min(arc1, min(arc2, arc3)));
    } else if (kind == 17) {
        // Kind 17: Crisp SF-Style Speaker + Sound Waves
        let body = sd_box(p - vec2<f32>(-0.46, 0.0), vec2<f32>(0.18, 0.22), 0.06);
        let cone_top = sd_segment(p, vec2<f32>(-0.28, -0.20), vec2<f32>(0.04, -0.46)) - stroke * 0.58;
        let cone_bot = sd_segment(p, vec2<f32>(-0.28, 0.20), vec2<f32>(0.04, 0.46)) - stroke * 0.58;
        let cone_back = sd_segment(p, vec2<f32>(0.04, -0.46), vec2<f32>(0.04, 0.46)) - stroke * 0.58;
        let w_o = p - vec2<f32>(0.04, 0.0);
        let w_mask = max(-w_o.x + 0.16, abs(w_o.y) - w_o.x * 1.12);
        let wave1 = max(abs(length(w_o) - 0.36) - stroke * 0.52, w_mask);
        let wave2 = max(abs(length(w_o) - 0.64) - stroke * 0.52, w_mask);
        d = min(body, min(min(cone_top, cone_bot), min(cone_back, min(wave1, wave2))));
    } else if (kind == 18) {
        // Kind 18: Crisp SF-Style Muted Speaker
        let body = sd_box(p - vec2<f32>(-0.46, 0.0), vec2<f32>(0.18, 0.22), 0.06);
        let cone_top = sd_segment(p, vec2<f32>(-0.28, -0.20), vec2<f32>(0.04, -0.46)) - stroke * 0.58;
        let cone_bot = sd_segment(p, vec2<f32>(-0.28, 0.20), vec2<f32>(0.04, 0.46)) - stroke * 0.58;
        let cone_back = sd_segment(p, vec2<f32>(0.04, -0.46), vec2<f32>(0.04, 0.46)) - stroke * 0.58;
        let x1 = sd_segment(p, vec2<f32>(0.26, -0.22), vec2<f32>(0.64, 0.22)) - stroke * 0.58;
        let x2 = sd_segment(p, vec2<f32>(0.64, -0.22), vec2<f32>(0.26, 0.22)) - stroke * 0.58;
        d = min(body, min(min(cone_top, cone_bot), min(cone_back, min(x1, x2))));
    } else if (kind == 19) {
        // Kind 19: Crisp macOS Battery Shell + Terminal Cap
        let shell = abs(sd_box(p - vec2<f32>(-0.08, 0.0), vec2<f32>(0.70, 0.38), 0.16)) - stroke * 0.48;
        let cap = sd_box(p - vec2<f32>(0.76, 0.0), vec2<f32>(0.08, 0.16), 0.05);
        d = min(shell, cap);
    } else if (kind == 20) {
        // Kind 20: Crisp macOS Control Center Twin Toggle-Sliders
        let pill1 = abs(sd_box(p - vec2<f32>(0.0, -0.35), vec2<f32>(0.66, 0.23), 0.23)) - stroke * 0.48;
        let knob1 = length(p - vec2<f32>(-0.34, -0.35)) - 0.16;
        let pill2 = abs(sd_box(p - vec2<f32>(0.0, 0.35), vec2<f32>(0.66, 0.23), 0.23)) - stroke * 0.48;
        let knob2 = length(p - vec2<f32>(0.34, 0.35)) - 0.16;
        d = min(min(pill1, knob1), min(pill2, knob2));
    } else if (kind == 21) {
        // Kind 21: Window Switcher Overlapping Rounded Squares
        let front = abs(sd_box(p - vec2<f32>(-0.16, 0.16), vec2<f32>(0.44, 0.36), 0.12)) - stroke * 0.50;
        let back_top = sd_segment(p, vec2<f32>(-0.14, -0.46), vec2<f32>(0.56, -0.46)) - stroke * 0.50;
        let back_right = sd_segment(p, vec2<f32>(0.56, -0.46), vec2<f32>(0.56, 0.14)) - stroke * 0.50;
        d = min(front, min(back_top, back_right));
    } else if (kind == 24) {
        // Kind 24: Precision Audio Volume Mixer (3 vertical fader bars with crisp knobs)
        let b1 = sd_segment(p, vec2<f32>(-0.46, -0.58), vec2<f32>(-0.46, 0.58)) - stroke * 0.44;
        let k1 = sd_box(p - vec2<f32>(-0.46, -0.18), vec2<f32>(0.13, 0.09), 0.04);
        let b2 = sd_segment(p, vec2<f32>(0.0, -0.58), vec2<f32>(0.0, 0.58)) - stroke * 0.44;
        let k2 = sd_box(p - vec2<f32>(0.0, 0.22), vec2<f32>(0.13, 0.09), 0.04);
        let b3 = sd_segment(p, vec2<f32>(0.46, -0.58), vec2<f32>(0.46, 0.58)) - stroke * 0.44;
        let k3 = sd_box(p - vec2<f32>(0.46, -0.06), vec2<f32>(0.13, 0.09), 0.04);
        d = min(min(b1, k1), min(min(b2, k2), min(b3, k3)));
    } else if (kind == 25) {
        // Kind 25: System Health Activity Pulse (crisp minimal EKG line)
        let s1 = sd_segment(p, vec2<f32>(-0.72, 0.04), vec2<f32>(-0.34, 0.04)) - stroke * 0.56;
        let s2 = sd_segment(p, vec2<f32>(-0.34, 0.04), vec2<f32>(-0.14, -0.52)) - stroke * 0.56;
        let s3 = sd_segment(p, vec2<f32>(-0.14, -0.52), vec2<f32>(0.16, 0.52)) - stroke * 0.56;
        let s4 = sd_segment(p, vec2<f32>(0.16, 0.52), vec2<f32>(0.36, 0.04)) - stroke * 0.56;
        let s5 = sd_segment(p, vec2<f32>(0.36, 0.04), vec2<f32>(0.72, 0.04)) - stroke * 0.56;
        d = min(min(s1, s2), min(min(s3, s4), s5));
    } else if (kind == 26) {
        // Kind 26: Power Symbol (open ring + top vertical stem)
        let stem = sd_segment(p, vec2<f32>(0.0, -0.66), vec2<f32>(0.0, -0.04)) - stroke * 0.58;
        let ring = abs(length(p - vec2<f32>(0.0, 0.06)) - 0.54) - stroke * 0.56;
        let gap = sd_box(p - vec2<f32>(0.0, -0.50), vec2<f32>(0.22, 0.24), 0.0);
        d = min(stem, max(ring, -gap));
    } else if (kind == 27) {
        // Kind 27: Bluetooth Vector Mark
        let v = sd_segment(p, vec2<f32>(0.0, -0.64), vec2<f32>(0.0, 0.64)) - stroke * 0.52;
        let u1 = sd_segment(p, vec2<f32>(0.0, -0.64), vec2<f32>(0.42, -0.26)) - stroke * 0.52;
        let u2 = sd_segment(p, vec2<f32>(0.42, -0.26), vec2<f32>(-0.38, 0.34)) - stroke * 0.52;
        let l1 = sd_segment(p, vec2<f32>(0.0, 0.64), vec2<f32>(0.42, 0.26)) - stroke * 0.52;
        let l2 = sd_segment(p, vec2<f32>(0.42, 0.26), vec2<f32>(-0.38, -0.34)) - stroke * 0.52;
        d = min(v, min(min(u1, u2), min(l1, l2)));
    } else if (kind == 28) {
        // Kind 28: Media Play/Pause (clean triangle + twin bars)
        let t1 = sd_segment(p, vec2<f32>(-0.56, -0.44), vec2<f32>(-0.56, 0.44)) - stroke * 0.54;
        let t2 = sd_segment(p, vec2<f32>(-0.56, -0.44), vec2<f32>(0.04, 0.0)) - stroke * 0.54;
        let t3 = sd_segment(p, vec2<f32>(-0.56, 0.44), vec2<f32>(0.04, 0.0)) - stroke * 0.54;
        let p1 = sd_segment(p, vec2<f32>(0.32, -0.42), vec2<f32>(0.32, 0.42)) - stroke * 0.54;
        let p2 = sd_segment(p, vec2<f32>(0.58, -0.42), vec2<f32>(0.58, 0.42)) - stroke * 0.54;
        d = min(min(t1, min(t2, t3)), min(p1, p2));
    } else if (kind == 29) {
        // Kind 29: Media Previous (`|<`)
        let bar = sd_segment(p, vec2<f32>(-0.46, -0.42), vec2<f32>(-0.46, 0.42)) - stroke * 0.56;
        let a1 = sd_segment(p, vec2<f32>(0.42, -0.40), vec2<f32>(-0.18, 0.0)) - stroke * 0.56;
        let a2 = sd_segment(p, vec2<f32>(-0.18, 0.0), vec2<f32>(0.42, 0.40)) - stroke * 0.56;
        d = min(bar, min(a1, a2));
    } else if (kind == 30) {
        // Kind 30: Media Next (`>|`)
        let bar = sd_segment(p, vec2<f32>(0.46, -0.42), vec2<f32>(0.46, 0.42)) - stroke * 0.56;
        let a1 = sd_segment(p, vec2<f32>(-0.42, -0.40), vec2<f32>(0.18, 0.0)) - stroke * 0.56;
        let a2 = sd_segment(p, vec2<f32>(0.18, 0.0), vec2<f32>(-0.42, 0.40)) - stroke * 0.56;
        d = min(bar, min(a1, a2));
    } else if (kind == 31) {
        // Kind 31: Lock Padlock
        let body = abs(sd_box(p - vec2<f32>(0.0, 0.24), vec2<f32>(0.46, 0.34), 0.12)) - stroke * 0.50;
        let shackle = max(abs(length(p - vec2<f32>(0.0, -0.14)) - 0.28) - stroke * 0.50, p.y + 0.10);
        d = min(body, shackle);
    } else if (kind == 32) {
        // Kind 32: Serious Keep Screen Awake (Monitor + Active Center Dot)
        let scr = abs(sd_box(p - vec2<f32>(0.0, -0.10), vec2<f32>(0.64, 0.44), 0.12)) - stroke * 0.48;
        let dot_c = length(p - vec2<f32>(0.0, -0.10)) - 0.14;
        let neck = sd_segment(p, vec2<f32>(0.0, 0.34), vec2<f32>(0.0, 0.56)) - stroke * 0.48;
        let base = sd_segment(p, vec2<f32>(-0.28, 0.56), vec2<f32>(0.28, 0.56)) - stroke * 0.50;
        d = min(min(scr, dot_c), min(neck, base));
    } else if (kind == 33) {
        // Kind 33: Screenshot Viewfinder Frame
        let tl1 = sd_segment(p, vec2<f32>(-0.60, -0.22), vec2<f32>(-0.60, -0.60)) - stroke * 0.54;
        let tl2 = sd_segment(p, vec2<f32>(-0.60, -0.60), vec2<f32>(-0.22, -0.60)) - stroke * 0.54;
        let tr1 = sd_segment(p, vec2<f32>(0.22, -0.60), vec2<f32>(0.60, -0.60)) - stroke * 0.54;
        let tr2 = sd_segment(p, vec2<f32>(0.60, -0.60), vec2<f32>(0.60, -0.22)) - stroke * 0.54;
        let bl1 = sd_segment(p, vec2<f32>(-0.60, 0.22), vec2<f32>(-0.60, 0.60)) - stroke * 0.54;
        let bl2 = sd_segment(p, vec2<f32>(-0.60, 0.60), vec2<f32>(-0.22, 0.60)) - stroke * 0.54;
        let br1 = sd_segment(p, vec2<f32>(0.22, 0.60), vec2<f32>(0.60, 0.60)) - stroke * 0.54;
        let br2 = sd_segment(p, vec2<f32>(0.60, 0.60), vec2<f32>(0.60, 0.22)) - stroke * 0.54;
        let lens = abs(length(p) - 0.22) - stroke * 0.48;
        d = min(min(min(tl1, tl2), min(tr1, tr2)), min(min(min(bl1, bl2), min(br1, br2)), lens));
    } else if (kind == 34) {
        // Kind 34: Screen Recorder Outer Ring + Inner Solid Record Dot
        let ring = abs(length(p) - 0.60) - stroke * 0.50;
        let dot_r = length(p) - 0.30;
        d = min(ring, dot_r);
    } else if (kind == 35) {
        // Kind 35: Terminal Prompt (`>_`)
        let a1 = sd_segment(p, vec2<f32>(-0.56, -0.34), vec2<f32>(-0.10, 0.0)) - stroke * 0.58;
        let a2 = sd_segment(p, vec2<f32>(-0.10, 0.0), vec2<f32>(-0.56, 0.34)) - stroke * 0.58;
        let ul = sd_segment(p, vec2<f32>(0.06, 0.34), vec2<f32>(0.58, 0.34)) - stroke * 0.58;
        d = min(min(a1, a2), ul);
    } else if (kind == 36) {
        // Kind 36: FPS Speedometer / Frame Gauge
        let arc = max(abs(length(p - vec2<f32>(0.0, 0.14)) - 0.58) - stroke * 0.54, p.y - 0.34);
        let needle = sd_segment(p, vec2<f32>(0.0, 0.16), vec2<f32>(0.34, -0.22)) - stroke * 0.54;
        let hub = length(p - vec2<f32>(0.0, 0.16)) - 0.11;
        d = min(arc, min(needle, hub));
    } else if (kind == 37) {
        // Kind 37: Clipboard History Manager
        let board = abs(sd_box(p - vec2<f32>(0.0, 0.08), vec2<f32>(0.48, 0.56), 0.12)) - stroke * 0.48;
        let clip = abs(sd_box(p - vec2<f32>(0.0, -0.52), vec2<f32>(0.24, 0.12), 0.06)) - stroke * 0.48;
        let l1 = sd_segment(p, vec2<f32>(-0.24, 0.02), vec2<f32>(0.24, 0.02)) - stroke * 0.46;
        let l2 = sd_segment(p, vec2<f32>(-0.24, 0.28), vec2<f32>(0.16, 0.28)) - stroke * 0.46;
        d = min(min(board, clip), min(l1, l2));
    } else if (kind == 38) {
        // Kind 38: Eyedropper / Pixel Color Picker
        let shaft = sd_segment(p, vec2<f32>(-0.46, 0.46), vec2<f32>(0.20, -0.20)) - stroke * 0.85;
        let collar = sd_segment(p, vec2<f32>(0.02, -0.34), vec2<f32>(0.34, -0.02)) - stroke * 0.58;
        let bulb = length(p - vec2<f32>(0.36, -0.36)) - 0.22;
        let tip = sd_segment(p, vec2<f32>(-0.62, 0.62), vec2<f32>(-0.44, 0.44)) - stroke * 0.45;
        d = min(min(shaft, collar), min(bulb, tip));
    } else if (kind == 39) {
        // Kind 39: Focus / Pomodoro Timer Stopwatch
        let ring = abs(length(p - vec2<f32>(0.0, 0.08)) - 0.52) - stroke * 0.50;
        let top_btn = sd_segment(p, vec2<f32>(-0.18, -0.58), vec2<f32>(0.18, -0.58)) - stroke * 0.52;
        let h1 = sd_segment(p, vec2<f32>(0.0, 0.08), vec2<f32>(0.0, -0.22)) - stroke * 0.50;
        let h2 = sd_segment(p, vec2<f32>(0.0, 0.08), vec2<f32>(0.24, 0.20)) - stroke * 0.50;
        d = min(min(ring, top_btn), min(h1, h2));
    } else if (kind == 40) {
        // Kind 40: Media Seek Back (`<<`)
        let a1 = sd_segment(p, vec2<f32>(-0.08, -0.36), vec2<f32>(-0.56, 0.0)) - stroke * 0.54;
        let a2 = sd_segment(p, vec2<f32>(-0.56, 0.0), vec2<f32>(-0.08, 0.36)) - stroke * 0.54;
        let b1 = sd_segment(p, vec2<f32>(0.54, -0.36), vec2<f32>(0.06, 0.0)) - stroke * 0.54;
        let b2 = sd_segment(p, vec2<f32>(0.06, 0.0), vec2<f32>(0.54, 0.36)) - stroke * 0.54;
        d = min(min(a1, a2), min(b1, b2));
    } else if (kind == 41) {
        // Kind 41: Media Seek Forward (`>>`)
        let a1 = sd_segment(p, vec2<f32>(-0.54, -0.36), vec2<f32>(-0.06, 0.0)) - stroke * 0.54;
        let a2 = sd_segment(p, vec2<f32>(-0.06, 0.0), vec2<f32>(-0.54, 0.36)) - stroke * 0.54;
        let b1 = sd_segment(p, vec2<f32>(0.08, -0.36), vec2<f32>(0.56, 0.0)) - stroke * 0.54;
        let b2 = sd_segment(p, vec2<f32>(0.56, 0.0), vec2<f32>(0.08, 0.36)) - stroke * 0.54;
        d = min(min(a1, a2), min(b1, b2));
    } else if (kind == 42) {
        // Kind 42: Quick App Launch Bolt / Shortcut Star
        let s1 = sd_segment(p, vec2<f32>(0.12, -0.62), vec2<f32>(-0.34, 0.04)) - stroke * 0.58;
        let s2 = sd_segment(p, vec2<f32>(-0.34, 0.04), vec2<f32>(0.26, 0.04)) - stroke * 0.58;
        let s3 = sd_segment(p, vec2<f32>(0.26, 0.04), vec2<f32>(-0.14, 0.62)) - stroke * 0.58;
        d = min(s1, min(s2, s3));
    } else {
        // Kind 43: Crisp Minimal Notification Bell
        let dome = max(abs(length(p - vec2<f32>(0.0, -0.10)) - 0.42) - stroke * 0.50, p.y + 0.10);
        let side_l = sd_segment(p, vec2<f32>(-0.42, -0.10), vec2<f32>(-0.54, 0.34)) - stroke * 0.50;
        let side_r = sd_segment(p, vec2<f32>(0.42, -0.10), vec2<f32>(0.54, 0.34)) - stroke * 0.50;
        let base = sd_segment(p, vec2<f32>(-0.58, 0.34), vec2<f32>(0.58, 0.34)) - stroke * 0.52;
        let clapper = length(p - vec2<f32>(0.0, 0.54)) - 0.11;
        d = min(min(dome, base), min(min(side_l, side_r), clapper));
    }

    // Exact 1px analytical antialiasing (eliminates the old 2.4px blurry fringe!)
    let aa = max(fwidth(d) * 0.52, 0.48 / min_half);
    let a = 1.0 - smoothstep(-aa, aa, d);
    if (a <= 0.001) { discard; }
    return vec4<f32>(lin_to_srgb(in.fill_color.rgb), in.fill_color.a * a * win_alpha);
}
