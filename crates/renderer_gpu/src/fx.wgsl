// NEPTUNE: BELOW ZERO — FX shaders: additive particle billboards + surface decals.

struct Frame {
    view_proj: mat4x4<f32>,
    light_vp: mat4x4<f32>,
    cam_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    ambient_top: vec4<f32>,
    ambient_bot: vec4<f32>,
    fog_color: vec4<f32>,
    fog_params: vec4<f32>,
    viewport: vec4<f32>,
    inv_view_proj: mat4x4<f32>,
    post_params: vec4<f32>,
    light_meta: vec4<f32>,
    light_pos: array<vec4<f32>, 16>,
    light_col: array<vec4<f32>, 16>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
// Particle atlas (RGBA8, linear): a 1x1 white texture until an atlas is uploaded.
@group(0) @binding(1) var atlas_tex: texture_2d<f32>;
@group(0) @binding(2) var atlas_samp: sampler;

// ---------------------------------------------------------------------------
// Particles: camera-facing billboards, additive blending (premultiplied).
// When `rect.x >= 0` the billboard samples an atlas cell: rect.xy = cell origin
// in atlas UV, rect.zw = cell size in atlas UV; otherwise a procedural radial
// sprite is drawn.
// ---------------------------------------------------------------------------

struct ParticleIn {
    @location(0) center: vec3<f32>,
    @location(1) corner: vec2<f32>,
    @location(2) size: f32,
    @location(3) color: vec4<f32>,
    @location(4) rect: vec4<f32>,
};

struct ParticleOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) rect: vec4<f32>,
};

@vertex
fn vs_particle(v: ParticleIn) -> ParticleOut {
    // Camera right/up are the first two columns of the inverse view-projection.
    let right = normalize(frame.inv_view_proj[0].xyz);
    let up = normalize(frame.inv_view_proj[1].xyz);
    let wp = v.center + right * (v.corner.x * v.size) + up * (v.corner.y * v.size);
    var o: ParticleOut;
    o.clip = frame.view_proj * vec4<f32>(wp, 1.0);
    o.uv = v.corner;
    o.color = v.color;
    o.rect = v.rect;
    return o;
}

@fragment
fn fs_particle(i: ParticleOut) -> @location(0) vec4<f32> {
    if (i.rect.x >= 0.0) {
        // Atlas cell: corner x right, corner y up; atlas rows are top-down.
        let uv = vec2<f32>(
            i.rect.x + (i.uv.x * 0.5 + 0.5) * i.rect.z,
            i.rect.y + (0.5 - i.uv.y * 0.5) * i.rect.w);
        let s = textureSampleLevel(atlas_tex, atlas_samp, uv, 0.0);
        let rgb = i.color.rgb * s.rgb * 1.35;
        let alpha = i.color.a * s.a;
        return vec4<f32>(rgb * alpha, alpha);
    }
    let r = length(i.uv);
    let a = smoothstep(1.0, 0.0, r);
    let core = smoothstep(0.55, 0.0, r);
    let rgb = i.color.rgb * (0.65 + 0.9 * core);
    let alpha = i.color.a * a;
    return vec4<f32>(rgb * alpha, alpha);
}

// ---------------------------------------------------------------------------
// Decals: surface quads oriented by the surface normal, alpha blended.
// ---------------------------------------------------------------------------

struct DecalIn {
    @location(0) center: vec3<f32>,
    @location(1) corner: vec2<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) size: f32,
    @location(4) color: vec4<f32>,
};

struct DecalOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_decal(v: DecalIn) -> DecalOut {
    let n = normalize(v.normal);
    let up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.y) > 0.9);
    let t = normalize(cross(up, n));
    let b = cross(n, t);
    let wp = v.center + t * (v.corner.x * v.size) + b * (v.corner.y * v.size);
    var o: DecalOut;
    o.clip = frame.view_proj * vec4<f32>(wp, 1.0);
    o.uv = v.corner;
    o.color = v.color;
    return o;
}

@fragment
fn fs_decal(i: DecalOut) -> @location(0) vec4<f32> {
    let r = length(i.uv);
    let a = smoothstep(1.0, 0.25, r) * i.color.a;
    return vec4<f32>(i.color.rgb, a);
}
