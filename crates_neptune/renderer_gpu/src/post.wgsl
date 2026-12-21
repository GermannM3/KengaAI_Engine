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
};

@group(0) @binding(0) var<uniform> frame: PostFrame;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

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
