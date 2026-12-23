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
    post_params: vec4<f32>, // x = SSAO strength, y = SSAO radius (m), zw unused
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
