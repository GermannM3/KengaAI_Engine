// NEPTUNE: BELOW ZERO — fullscreen post shaders: sky blit and HDR tonemap + AA-ish bloom.

struct PostFrame {
    view_proj: mat4x4<f32>,
    light_vp: mat4x4<f32>,
    cam_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    ambient_top: vec4<f32>,
    ambient_bot: vec4<f32>,
    fog_color: vec4<f32>,
    fog_params: vec4<f32>,  // x = fog far, y = exposure, z = bloom strength, w = vignette
    viewport: vec4<f32>,    // xy = internal size, zw = 1/size
    inv_view_proj: mat4x4<f32>,
    post_params: vec4<f32>, // x = SSAO strength, y = SSAO radius (m), z = SSR strength, w = SSR radius (m)
    light_meta: vec4<f32>,  // x = active point light count
    light_pos: array<vec4<f32>, 16>,
    light_col: array<vec4<f32>, 16>,
};

@group(0) @binding(0) var<uniform> frame: PostFrame;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;
@group(1) @binding(2) var depth_tex: texture_depth_2d;

fn post_hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn world_from_uv(uv: vec2<f32>, d: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, d, 1.0);
    let w = frame.inv_view_proj * ndc;
    return w.xyz / w.w;
}

// Depth-only SSAO: reconstruct world positions of neighbouring depth texels and
// darken pixels whose surroundings are closer to the camera.
fn ssao_at(uv: vec2<f32>, center_d: f32) -> f32 {
    let px = frame.viewport.zw;
    let px_size = frame.viewport.xy;
    let radius = max(frame.post_params.y, 0.05);
    let p0 = world_from_uv(uv, center_d);
    let dist = max(length(p0 - frame.cam_pos.xyz), 0.25);
    // Pixels per metre at this depth for the 60-degree vertical FOV.
    let ppm = px_size.y / (2.0 * 0.57735027 * dist);
    let rot = post_hash(floor(uv / px)) * 6.2831853;
    var occ: f32 = 0.0;
    let n: i32 = 10;
    let max_px = vec2<i32>(px_size) - vec2<i32>(1, 1);
    for (var i: i32 = 0; i < n; i = i + 1) {
        let fi = f32(i);
        let a = rot + fi * 2.3999632;
        let rr = radius * (0.30 + 0.70 * (fi + 1.0) / f32(n));
        let offs = vec2<f32>(cos(a), sin(a)) * rr * ppm * px;
        let spx = clamp(vec2<i32>((uv + offs) / px), vec2<i32>(0, 0), max_px);
        let sd = textureLoad(depth_tex, spx, 0);
        if (sd < 0.9999 && sd < center_d - 0.00002) {
            let suv = (vec2<f32>(spx) + vec2<f32>(0.5, 0.5)) * px;
            let sp = world_from_uv(suv, sd);
            let d = length(sp - p0);
            let w = 1.0 - d / radius;
            if (d > 0.02 && w > 0.0) {
                occ += w * w;
            }
        }
    }
    return clamp(occ / f32(n) * frame.post_params.x * 2.6, 0.0, 0.8);
}

fn depth_at(spx: vec2<i32>, max_px: vec2<i32>) -> f32 {
    return textureLoad(depth_tex, clamp(spx, vec2<i32>(0, 0), max_px), 0);
}

// World-space surface normal reconstructed from neighbouring depth texels.
fn surface_normal(uv: vec2<f32>, cpx: vec2<i32>, cp: vec3<f32>, max_px: vec2<i32>) -> vec3<f32> {
    let px = frame.viewport.zw;
    let dl = depth_at(cpx - vec2<i32>(1, 0), max_px);
    let dr = depth_at(cpx + vec2<i32>(1, 0), max_px);
    let du = depth_at(cpx + vec2<i32>(0, -1), max_px);
    let dd = depth_at(cpx + vec2<i32>(0, 1), max_px);
    let pl = select(world_from_uv(uv - vec2<f32>(px.x, 0.0), dl), cp, dl >= 0.9999);
    let pr = select(world_from_uv(uv + vec2<f32>(px.x, 0.0), dr), cp, dr >= 0.9999);
    let pu = select(world_from_uv(uv - vec2<f32>(0.0, px.y), du), cp, du >= 0.9999);
    let pd = select(world_from_uv(uv + vec2<f32>(0.0, px.y), dd), cp, dd >= 0.9999);
    var n = cross(pr - pl, pd - pu);
    let l = length(n);
    if (l < 1e-9) {
        return vec3<f32>(0.0, 1.0, 0.0);
    }
    n = n / l;
    if (dot(n, frame.cam_pos.xyz - cp) < 0.0) {
        n = -n;
    }
    return n;
}

fn world_to_screen(p: vec3<f32>) -> vec3<f32> {
    let c = frame.view_proj * vec4<f32>(p, 1.0);
    if (c.w <= 0.0001) {
        return vec3<f32>(-1.0, -1.0, 2.0);
    }
    let ndc = c.xyz / c.w;
    return vec3<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5, ndc.z);
}

// Screen-space reflections: march the reflected view ray through the depth buffer
// and sample the HDR colour at the hit pixel. Only upward-facing surfaces (water,
// polished decks) reflect; the caller adds the result to the lit HDR colour.
fn ssr_at(uv: vec2<f32>, cpx: vec2<i32>, cp: vec3<f32>, max_px: vec2<i32>) -> vec3<f32> {
    let strength = frame.post_params.z;
    if (strength <= 0.001) {
        return vec3<f32>(0.0);
    }
    let n = surface_normal(uv, cpx, cp, max_px);
    if (n.y < 0.55) {
        return vec3<f32>(0.0);
    }
    let vdir = normalize(frame.cam_pos.xyz - cp);
    let r = reflect(-vdir, n);
    if (r.y < 0.005) {
        return vec3<f32>(0.0);
    }
    let px = frame.viewport.zw;
    let radius = max(frame.post_params.w, 1.0);
    let steps: i32 = 24;
    let dt = radius / f32(steps);
    let origin = cp + n * 0.05;
    var hit_px = vec2<i32>(-1, -1);
    var hit_t = 0.0;
    for (var i: i32 = 1; i <= steps; i = i + 1) {
        let t = f32(i) * dt;
        let sp = origin + r * t;
        let scr = world_to_screen(sp);
        if (scr.x < 0.0 || scr.x > 1.0 || scr.y < 0.0 || scr.y > 1.0 || scr.z <= 0.0 || scr.z >= 0.9999) {
            break;
        }
        let spx = clamp(vec2<i32>(scr.xy * frame.viewport.xy), vec2<i32>(0, 0), max_px);
        let sd = textureLoad(depth_tex, spx, 0);
        if (sd < 0.9999) {
            let suv = (vec2<f32>(spx) + vec2<f32>(0.5, 0.5)) * px;
            let scene_p = world_from_uv(suv, sd);
            let ahead = dot(scene_p - sp, r);
            // Hit once the ray reaches the stored surface (thickness grows with distance).
            let thick = 0.6 + t * 0.12;
            if (ahead > -0.05 && ahead < thick) {
                hit_px = spx;
                hit_t = t;
                break;
            }
        }
    }
    if (hit_px.x < 0) {
        return vec3<f32>(0.0);
    }
    let huv = (vec2<f32>(hit_px) + vec2<f32>(0.5, 0.5)) * px;
    // Soft gather hides the aliasing of the single-depth reflection.
    let o = px * 1.5;
    var refl = textureSampleLevel(tex, samp, huv, 0.0).rgb * 0.4;
    refl += textureSampleLevel(tex, samp, huv + vec2<f32>(o.x, 0.0), 0.0).rgb * 0.15;
    refl += textureSampleLevel(tex, samp, huv - vec2<f32>(o.x, 0.0), 0.0).rgb * 0.15;
    refl += textureSampleLevel(tex, samp, huv + vec2<f32>(0.0, o.y), 0.0).rgb * 0.15;
    refl += textureSampleLevel(tex, samp, huv - vec2<f32>(0.0, o.y), 0.0).rgb * 0.15;
    // Fade at the screen border, with ray distance and with the Fresnel term.
    let edge = smoothstep(0.0, 0.06, huv.x) * smoothstep(0.0, 0.06, 1.0 - huv.x)
        * smoothstep(0.0, 0.05, huv.y) * smoothstep(0.0, 0.05, 1.0 - huv.y);
    let dist_fade = 1.0 - smoothstep(radius * 0.55, radius, hit_t);
    let ndv = clamp(dot(n, vdir), 0.0, 1.0);
    let fres = 0.05 + 0.95 * pow(1.0 - ndv, 5.0);
    let weight = strength * edge * dist_fade * (0.35 + 0.65 * fres) * 0.9;
    return refl * weight;
}

struct FullOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> FullOut {
    let x = f32((vi << 1u) & 2u);
    let y = f32(vi & 2u);
    var o: FullOut;
    o.clip = vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, 1.0 - y);
    return o;
}

@fragment
fn fs_sky(f: FullOut) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(tex, samp, f.uv, 0.0);
    // Sky atlas is sRGB; hardware converts to linear. Slight exposure lift.
    return vec4<f32>(c.rgb * 1.12, 1.0);
}

@fragment
fn fs_final(f: FullOut) -> @location(0) vec4<f32> {
    let px = frame.viewport.zw; // 1 / internal size
    // 4x rotated-grid supersample for cheap edge smoothing when upscaling.
    var c = vec3<f32>(0.0);
    let o = 0.5 * px;
    c += textureSampleLevel(tex, samp, f.uv + vec2<f32>(-o.x, -o.y), 0.0).rgb;
    c += textureSampleLevel(tex, samp, f.uv + vec2<f32>(o.x, -o.y), 0.0).rgb;
    c += textureSampleLevel(tex, samp, f.uv + vec2<f32>(-o.x, o.y), 0.0).rgb;
    c += textureSampleLevel(tex, samp, f.uv + vec2<f32>(o.x, o.y), 0.0).rgb;
    c *= 0.25;
    // Screen-space ambient occlusion from the scene depth buffer (sky excluded).
    let cpx = clamp(vec2<i32>(f.uv / px), vec2<i32>(0, 0), vec2<i32>(frame.viewport.xy) - vec2<i32>(1, 1));
    let cd = textureLoad(depth_tex, cpx, 0);
    if (cd < 0.9999 && frame.post_params.x > 0.001) {
        c *= 1.0 - ssao_at(f.uv, cd);
    }
    // Screen-space reflections (water, polished decks) from the scene depth buffer.
    if (cd < 0.9999 && frame.post_params.z > 0.001) {
        let wp = world_from_uv(f.uv, cd);
        c += ssr_at(f.uv, cpx, wp, vec2<i32>(frame.viewport.xy) - vec2<i32>(1, 1));
    }
    // Wide soft bloom gather from the HDR buffer.
    let bp = px * 5.0;
    var bloom = vec3<f32>(0.0);
    let k = vec2<f32>(1.0, 0.7);
    bloom += max(textureSampleLevel(tex, samp, f.uv + vec2<f32>(bp.x, 0.0), 0.0).rgb - vec3<f32>(0.85), vec3<f32>(0.0));
    bloom += max(textureSampleLevel(tex, samp, f.uv + vec2<f32>(-bp.x, 0.0), 0.0).rgb - vec3<f32>(0.85), vec3<f32>(0.0));
    bloom += max(textureSampleLevel(tex, samp, f.uv + vec2<f32>(0.0, bp.y), 0.0).rgb - vec3<f32>(0.85), vec3<f32>(0.0));
    bloom += max(textureSampleLevel(tex, samp, f.uv + vec2<f32>(0.0, -bp.y), 0.0).rgb - vec3<f32>(0.85), vec3<f32>(0.0));
    bloom += max(textureSampleLevel(tex, samp, f.uv + bp * k, 0.0).rgb - vec3<f32>(0.85), vec3<f32>(0.0));
    bloom += max(textureSampleLevel(tex, samp, f.uv - bp * k, 0.0).rgb - vec3<f32>(0.85), vec3<f32>(0.0));
    bloom += max(textureSampleLevel(tex, samp, f.uv + vec2<f32>(bp.x, -bp.y) * k, 0.0).rgb - vec3<f32>(0.85), vec3<f32>(0.0));
    bloom += max(textureSampleLevel(tex, samp, f.uv + vec2<f32>(-bp.x, bp.y) * k, 0.0).rgb - vec3<f32>(0.85), vec3<f32>(0.0));
    bloom *= 0.125;
    let hdr = (c + bloom * frame.fog_params.z) * frame.fog_params.y;
    // ACES filmic tonemap (Narkowicz)
    let mapped = clamp((hdr * (2.51 * hdr + 0.03)) / (hdr * (2.43 * hdr + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    let d = length((f.uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(1.25, 1.0));
    let vig = 1.0 - frame.fog_params.w * smoothstep(0.42, 0.95, d);
    return vec4<f32>(mapped * vig, 1.0);
}
