// KengaAI renderer_2d — sprite batch shader (orthographic, parallax layers, tint).

struct QuadUbo {
    view_proj: mat4x4<f32>,
    // xy = camera centre (world units), zw = virtual resolution (pixels).
    cam_pos: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: QuadUbo;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    // 1 = world space, 0 = fixed to the screen, intermediate = classical parallax.
    @location(3) parallax: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    let world = v.pos + u.cam_pos.xy * (vec2<f32>(1.0, 1.0) - v.parallax);
    var o: VsOut;
    o.clip = u.view_proj * vec4<f32>(world, 0.0, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, i.uv);
    return vec4<f32>(c.rgb * i.color.rgb, c.a * i.color.a);
}
