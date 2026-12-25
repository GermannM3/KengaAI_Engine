// NEPTUNE: BELOW ZERO — main forward-pass + shadow shaders (wgpu / WGSL)

struct Frame {
    view_proj: mat4x4<f32>,
    light_vp: mat4x4<f32>,
    cam_pos: vec4<f32>,     // xyz, w = time
    sun_dir: vec4<f32>,     // xyz = to-sun, w = intensity
    sun_color: vec4<f32>,   // rgb linear, w = shadow strength
    ambient_top: vec4<f32>, // rgb linear
    ambient_bot: vec4<f32>, // rgb linear
    fog_color: vec4<f32>,   // rgb linear, w = fog near
    fog_params: vec4<f32>,  // x = fog far, y = exposure, z = bloom, w = vignette
    viewport: vec4<f32>,    // xy = internal size, zw = 1/size
    inv_view_proj: mat4x4<f32>,
    post_params: vec4<f32>, // x = SSAO strength, y = SSAO radius (m), zw unused
    light_meta: vec4<f32>,  // x = active point light count
    light_pos: array<vec4<f32>, 16>, // xyz = world position, w = radius
    light_col: array<vec4<f32>, 16>, // rgb = linear colour * intensity
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<storage, read> bone_mats: array<mat4x4<f32>>;

@group(1) @binding(0) var shadow_tex: texture_depth_2d;
@group(1) @binding(1) var shadow_sampler: sampler_comparison;
@group(1) @binding(2) var tex_albedo: texture_2d_array<f32>;
@group(1) @binding(3) var tex_normal: texture_2d_array<f32>;
@group(1) @binding(4) var tex_orm: texture_2d_array<f32>;
@group(1) @binding(5) var tex_sampler: sampler;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) m0: vec4<f32>,
    @location(4) m1: vec4<f32>,
    @location(5) m2: vec4<f32>,
    @location(6) m3: vec4<f32>,
    @location(7) nm0: vec4<f32>,
    @location(8) nm1: vec4<f32>,
    @location(9) nm2: vec4<f32>,
    @location(10) color: vec4<f32>,
    @location(11) params: vec4<f32>,
    @location(12) joints: vec4<f32>,
    @location(13) weights: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) wpos: vec3<f32>,
    @location(1) wnrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) params: vec4<f32>,
    @location(5) shadow_pos: vec4<f32>,
};

fn inst_pos(v: VsIn, p: vec3<f32>) -> vec3<f32> {
    return v.m0.xyz * p.x + v.m1.xyz * p.y + v.m2.xyz * p.z + v.m3.xyz;
}

fn inst_nrm(v: VsIn, n: vec3<f32>) -> vec3<f32> {
    return v.nm0.xyz * n.x + v.nm1.xyz * n.y + v.nm2.xyz * n.z;
}

fn skin_pos(v: VsIn) -> vec3<f32> {
    let base = u32(v.params.w + 0.5);
    let j0 = u32(v.joints.x + 0.5);
    let j1 = u32(v.joints.y + 0.5);
    let j2 = u32(v.joints.z + 0.5);
    let j3 = u32(v.joints.w + 0.5);
    let p = vec4<f32>(v.pos, 1.0);
    var out = (bone_mats[base + j0] * p).xyz * v.weights.x;
    out += (bone_mats[base + j1] * p).xyz * v.weights.y;
    out += (bone_mats[base + j2] * p).xyz * v.weights.z;
    out += (bone_mats[base + j3] * p).xyz * v.weights.w;
    return out;
}

fn skin_nrm(v: VsIn) -> vec3<f32> {
    let base = u32(v.params.w + 0.5);
    let j0 = u32(v.joints.x + 0.5);
    let j1 = u32(v.joints.y + 0.5);
    let j2 = u32(v.joints.z + 0.5);
    let j3 = u32(v.joints.w + 0.5);
    let n = vec4<f32>(v.nrm, 0.0);
    var out = (bone_mats[base + j0] * n).xyz * v.weights.x;
    out += (bone_mats[base + j1] * n).xyz * v.weights.y;
    out += (bone_mats[base + j2] * n).xyz * v.weights.z;
    out += (bone_mats[base + j3] * n).xyz * v.weights.w;
    return out;
}

@vertex
fn vs_main(v: VsIn) -> VsOut {
    var o: VsOut;
    var lp = v.pos;
    var ln = v.nrm;
    if (v.params.w >= 0.0) {
        lp = skin_pos(v);
        ln = skin_nrm(v);
    }
    let wp = inst_pos(v, lp);
    let wn = normalize(inst_nrm(v, ln));
    o.clip = frame.view_proj * vec4<f32>(wp, 1.0);
    o.wpos = wp;
    o.wnrm = wn;
    o.uv = v.uv;
    o.color = v.color;
    o.params = v.params;
    o.shadow_pos = frame.light_vp * vec4<f32>(wp + wn * 0.09, 1.0);
    return o;
}

@vertex
fn vs_shadow(v: VsIn) -> @builtin(position) vec4<f32> {
    var lp = v.pos;
    var ln = v.nrm;
    if (v.params.w >= 0.0) {
        lp = skin_pos(v);
        ln = skin_nrm(v);
    }
    let wp = inst_pos(v, lp);
    let wn = normalize(inst_nrm(v, ln));
    return frame.light_vp * vec4<f32>(wp + wn * 0.07, 1.0);
}

fn hash21(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn hash21i(x: i32, y: i32) -> f32 {
    return hash21(vec2<f32>(f32(x), f32(y)));
}

fn shadow_factor(shadow_pos: vec4<f32>, ndl: f32) -> f32 {
    let inv_w = 1.0 / max(shadow_pos.w, 0.0001);
    let ndc = shadow_pos.xyz * inv_w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    // textureSampleCompareLevel takes explicit LOD and is legal in non-uniform flow.
    let in_bounds = uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0 && ndc.z >= 0.0 && ndc.z <= 1.0;
    let bias = max(0.0022 * (1.0 - ndl), 0.0007);
    let ts = 1.0 / 2048.0;
    var sum: f32 = 0.0;
    for (var y: i32 = -1; y <= 1; y = y + 1) {
        for (var x: i32 = -1; x <= 1; x = x + 1) {
            let o = vec2<f32>(f32(x), f32(y)) * ts;
            let c = clamp(uv + o, vec2<f32>(0.0), vec2<f32>(1.0));
            sum += textureSampleCompareLevel(shadow_tex, shadow_sampler, c, ndc.z - bias);
        }
    }
    return select(1.0, sum / 9.0, in_bounds);
}

fn material_albedo(mat: u32, pos: vec3<f32>, n: vec3<f32>, uv: vec2<f32>, base: vec3<f32>) -> vec3<f32> {
    let _n = n;
    if (mat == 0u) {
        // Deck plates come from the texture array (layer 0).
        return base * 0.96;
    } else if (mat == 1u) {
        // Hull plating comes from the texture array (layer 1).
        return base * 0.96;
    } else if (mat == 2u) {
        // Window facade comes from the texture array (layer 2).
        return base;
    } else if (mat == 3u) {
        // Neon signage comes from the texture array (layer 3, mesh UV).
        return base;
    } else if (mat == 4u) {
        let k = 0.93 + 0.07 * sin(pos.x * 2.1 + pos.y * 1.7 + pos.z * 1.3);
        return base * k;
    } else if (mat == 5u) {
        let grain = 0.86 + 0.16 * hash21i(i32(pos.x * 3.0), i32(pos.z * 3.0));
        let lane_z = abs(pos.x) < 0.16 && fract(pos.z * 0.22) < 0.55;
        let lane_x = abs(pos.z) < 0.16 && fract(pos.x * 0.22) < 0.55;
        if (lane_z || lane_x) {
            return vec3<f32>(0.83, 0.67, 0.30);
        }
        return base * grain;
    } else if (mat == 6u) {
        let heat = 0.45 + 0.55 * (sin(pos.x * 4.0 + pos.z * 3.0) * 0.5 + 0.5);
        let hot = (sin(pos.y * 7.0 + pos.x * 2.0) * 0.5 + 0.5) * 0.45;
        return min(vec3<f32>(
            base.r * heat + hot * 0.65,
            base.g * heat * 0.75 + hot * 0.28,
            base.b * heat * 0.45 + hot * 0.08), vec3<f32>(1.6));
    } else if (mat == 7u) {
        let stripe = f32(i32(floor(uv.x * 8.0 + uv.y * 2.0)) & 1);
        return base * (0.68 + 0.36 * stripe);
    } else if (mat == 8u) {
        let s = clamp(sin(pos.x * 5.0 + pos.y * 4.0 + pos.z * 3.0) * 0.5 + 0.5, 0.0, 1.0);
        return min(base * (0.72 + 0.55 * s) + vec3<f32>(0.08), vec3<f32>(1.5));
    } else if (mat == 9u) {
        let k = 0.62 + 0.45 * hash21i(i32(pos.x * 0.8), i32(pos.z * 0.8 + pos.y * 0.4));
        return base * k;
    } else if (mat == 10u) {
        let s = i32(floor((pos.x + pos.z + pos.y * 0.6) * 1.8)) & 1;
        if (s == 0) {
            return vec3<f32>(base.r, base.g * 0.9, base.b * 0.9);
        }
        return vec3<f32>(0.07, 0.08, 0.10);
    } else if (mat == 11u) {
        let k = 0.82 + 0.24 * abs(sin(pos.x * 1.5) * cos(pos.z * 1.3));
        return base * k;
    } else if (mat == 12u) {
        let k = 0.9 + 0.1 * sin(pos.y * 3.0 + pos.x);
        return base * k;
    } else if (mat == 13u) {
        let w = (sin(pos.x * 1.2 + pos.z * 0.8) * 0.5 + 0.5) * 0.25 + 0.78;
        return base * vec3<f32>(w, w, w + 0.06);
    } else if (mat == 14u) {
        // LED rails come from the texture array (layer 14, mesh UV).
        return base;
    } else if (mat == 16u) {
        // Water surface: tinted base, animated detail comes from layer 11 + waves.
        return base;
    }
    return base * 0.92;
}

    // World meters -> texture repeats per material id (planar mapping).
fn mat_inv_tile(mat: u32) -> vec2<f32> {
    var u: array<f32, 17> = array<f32, 17>(
        0.170, 0.320, 0.192, 0.250, 0.625, 0.150, 0.455, 0.500,
        0.333, 0.143, 0.500, 0.167, 1.111, 0.400, 0.250, 0.400,
        0.250);
    var v: array<f32, 17> = array<f32, 17>(
        0.170, 0.320, 0.303, 0.250, 0.625, 0.150, 0.455, 0.500,
        0.333, 0.143, 0.500, 0.167, 1.111, 0.400, 0.250, 0.400,
        0.250);
    let m = min(mat, 16u);
    return vec2<f32>(u[m], v[m]);
}

fn mat_normal_strength(mat: u32) -> f32 {
    var s: array<f32, 17> = array<f32, 17>(
        0.22, 0.55, 0.40, 0.28, 0.45, 0.30, 0.35, 0.40,
        0.45, 0.75, 0.6, 0.55, 0.30, 0.60, 0.25, 0.50,
        0.35);
    return s[min(mat, 16u)];
}

fn planar_uv(p: vec3<f32>, n: vec3<f32>) -> vec2<f32> {
    let an = abs(n);
    if (an.y >= an.x && an.y >= an.z) {
        return p.xz;
    } else if (an.x >= an.z) {
        return vec2<f32>(p.z, p.y);
    }
    return vec2<f32>(p.x, p.y);
}

@fragment
fn fs_main(v: VsOut) -> @location(0) vec4<f32> {
    let mat = u32(v.params.x + 0.5);
    // Material 16 (water) reuses the water texture layer (11) for its detail maps.
    let layer = select(i32(min(mat, 15u)), 11, mat == 16u);
    var ng = normalize(v.wnrm);
    let to_cam = frame.cam_pos.xyz - v.wpos;
    let dist = length(to_cam);
    let vdir = to_cam / max(dist, 0.0001);
    if (dot(ng, vdir) < 0.0) {
        ng = -ng;
    }
    let base = v.color.rgb;

    // Texture coordinates: world-planar by default, mesh UV for G/M style nodes.
    let use_mesh_uv = v.params.y > 0.5;
    var tuv = select(planar_uv(v.wpos, ng) * mat_inv_tile(mat), v.uv, use_mesh_uv);
    if (mat == 16u) {
        // Scrolling ripple detail driven by the frame time in cam_pos.w.
        let tt = frame.cam_pos.w;
        tuv = v.uv * vec2<f32>(2.5, 1.6) + vec2<f32>(tt * 0.035, tt * 0.05);
    }

    // Material textures (uniform control flow: sampled at function top level).
    let tex_a = textureSample(tex_albedo, tex_sampler, tuv, layer);
    let tex_n = textureSample(tex_normal, tex_sampler, tuv, layer);
    let tex_o = textureSample(tex_orm, tex_sampler, tuv, layer);
    let detail = tex_a.rgb * 1.6;
    if (v.params.z > 0.5) {
        return vec4<f32>(detail * 0.55, 1.0);
    }
    let lum_d = dot(detail, vec3<f32>(0.299, 0.587, 0.114));

    // Cotangent frame from screen-space derivatives.
    let dp1 = dpdx(v.wpos);
    let dp2 = dpdy(v.wpos);
    let duv1 = dpdx(tuv);
    let duv2 = dpdy(tuv);
    let dp2perp = cross(dp2, ng);
    let dp1perp = cross(ng, dp1);
    let nstr = mat_normal_strength(mat);
    let T = dp2perp * duv1.x + dp1perp * duv2.x;
    let B = dp2perp * duv1.y + dp1perp * duv2.y;
    let tl = length(T);
    let bl = length(B);
    let Tn = select(vec3<f32>(1.0, 0.0, 0.0), T / max(tl, 1e-7), tl > 1e-7);
    let Bn = select(vec3<f32>(0.0, 0.0, 1.0), B / max(bl, 1e-7), bl > 1e-7);
    let nm = tex_n.xyz * 2.0 - 1.0;
    let n_map = normalize(Tn * (nm.x * nstr) + Bn * (nm.y * nstr) + ng * nm.z);
    let n = normalize(mix(ng, n_map, 0.85));

    let mac = material_albedo(mat, v.wpos, ng, v.uv, base);
    let albedo = mac * detail;
    let to_sun = normalize(frame.sun_dir.xyz);
    let sun_i = frame.sun_dir.w;
    let ndl = max(dot(n, to_sun), 0.0);

    let sh_raw = shadow_factor(v.shadow_pos, ndl);
    let sh = mix(1.0, sh_raw, frame.sun_color.w);

    // Base PBR-like response per material, refined by the ORM texture.
    var rough_b: f32 = 0.86;
    var metal_b: f32 = 0.0;
    var em_b: f32 = 0.0;
    var spec_scale: f32 = 1.0;
    if (mat == 1u) { rough_b = 0.58; metal_b = 0.62; }
    else if (mat == 2u) { rough_b = 0.14; metal_b = 0.25; spec_scale = 2.2; }
    else if (mat == 3u) { rough_b = 0.4; em_b = 0.95; spec_scale = 0.4; }
    else if (mat == 6u) { rough_b = 0.4; em_b = 0.92; spec_scale = 0.3; }
    else if (mat == 8u) { rough_b = 0.16; metal_b = 0.35; em_b = 0.55; spec_scale = 1.6; }
    else if (mat == 13u) { rough_b = 0.07; metal_b = 0.36; spec_scale = 2.4; }
    else if (mat == 14u) { rough_b = 0.32; metal_b = 0.25; em_b = 0.95; spec_scale = 0.6; }
    else if (mat == 10u) { rough_b = 0.66; metal_b = 0.15; }
    else if (mat == 0u) { rough_b = 0.80; metal_b = 0.38; }
    else if (mat == 5u) { rough_b = 0.90; metal_b = 0.02; }
    else if (mat == 7u) { rough_b = 0.42; metal_b = 0.30; }
    else if (mat == 9u) { rough_b = 0.92; metal_b = 0.03; }
    else if (mat == 11u) { rough_b = 0.08; metal_b = 0.12; spec_scale = 1.8; }
    else if (mat == 12u) { rough_b = 0.72; metal_b = 0.0; }
    else if (mat == 4u) { rough_b = 0.86; metal_b = 0.02; }
    else if (mat == 15u) { rough_b = 0.62; metal_b = 0.03; }
    else if (mat == 16u) { rough_b = 0.05; metal_b = 0.10; spec_scale = 2.6; }
    let rough = clamp(mix(rough_b, tex_o.g, 0.8), 0.04, 1.0);
    let metal = clamp(mix(metal_b, tex_o.b, 0.65), 0.0, 1.0);
    let ao = mix(1.0, tex_o.r, 0.65);

    // Emission: light follows the texture detail (bright panes / plasma cores / LED segments).
    var em = em_b * (0.22 + 0.95 * lum_d);
    if (mat == 2u) {
        em = smoothstep(0.74, 1.18, lum_d) * 0.62;
    }

    let hemi = mix(frame.ambient_bot.rgb, frame.ambient_top.rgb, n.y * 0.5 + 0.5);
    let sun_rgb = frame.sun_color.rgb * sun_i;
    var col = albedo * (hemi + sun_rgb * ndl * sh * (1.0 - 0.35 * metal)) * ao;

    let hv = normalize(to_sun + vdir);
    let ndh = max(dot(n, hv), 0.0);
    let lobe = mix(8.0, 190.0, (1.0 - rough) * (1.0 - rough));
    let f0 = mix(vec3<f32>(0.04), albedo, metal);
    let spec = f0 * pow(ndh, lobe) * spec_scale * (0.25 + 0.85 * ndl) * sh;
    col += spec * sun_rgb * 1.4;

    let fres = pow(1.0 - max(dot(n, vdir), 0.0), 4.0);
    let sky_rim = mix(frame.ambient_bot.rgb, frame.ambient_top.rgb, 0.8) * 1.6;
    col += sky_rim * fres * (0.06 + 0.42 * metal + 0.20 * (1.0 - rough)) * ao;

    col += albedo * em * 1.55;

    // Water: glossy sky reflection + animated glints on the wave surface (SSR adds
    // the real scene reflections in the post pass).
    if (mat == 16u) {
        let tt = frame.cam_pos.w;
        let rip = sin(v.uv.x * 27.0 + tt * 1.9 + v.wpos.z * 1.3) * sin(v.uv.y * 21.0 - tt * 1.4 + v.wpos.x * 1.1);
        let glint = pow(max(rip, 0.0), 8.0);
        let ndv_w = clamp(dot(n, vdir), 0.0, 1.0);
        let fres_w = 0.04 + 0.96 * pow(1.0 - ndv_w, 5.0);
        let sky_w = mix(frame.ambient_bot.rgb, frame.ambient_top.rgb, 0.85) * 1.7;
        col += sky_w * fres_w * 0.85 * ao;
        col += vec3<f32>(0.45, 0.78, 0.95) * (glint * 0.22 + 0.03) * ao;
    }

    // Dynamic point lights: muzzle flash, scooter underglow, fires, neon pools.
    let nl = u32(frame.light_meta.x + 0.5);
    for (var li: u32 = 0u; li < nl; li = li + 1u) {
        let lp = frame.light_pos[li];
        let lc = frame.light_col[li];
        let ld = lp.xyz - v.wpos;
        let ldist = length(ld);
        if (ldist < lp.w) {
            let l = ld / max(ldist, 0.0001);
            let att = 1.0 - ldist / lp.w;
            let att2 = att * att;
            let ndl_p = max(dot(n, l), 0.0);
            let hv2 = normalize(l + vdir);
            let ndh2 = max(dot(n, hv2), 0.0);
            let spec_p = f0 * pow(ndh2, lobe) * spec_scale * (0.35 + 0.65 * ndl_p);
            col += (albedo * (1.0 - 0.35 * metal) * ndl_p + spec_p) * lc.rgb * att2 * ao;
        }
    }

    let fog_f = smoothstep(frame.fog_color.w, frame.fog_params.x, dist);
    col = mix(col, frame.fog_color.rgb, fog_f);
    return vec4<f32>(col, 1.0);
}
