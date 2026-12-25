// KengaAI renderer_2d — virtual-resolution -> output blit (aspect-preserving letterbox).

struct BlitUbo {
    // NDC scale (content half-size) and offset (centre) for the virtual frame.
    scale: vec2<f32>,
    offset: vec2<f32>,
};

@group(0) @binding(0) var<uniform> b: BlitUbo;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var src_samp: sampler;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_blit(@builtin(vertex_index) vi: u32) -> VsOut {
    // Two triangles forming the virtual frame rectangle (a scaled fullscreen
    // triangle would cut the top-right corner when the aspect is non-square).
    var p = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let q = p[vi];
    var o: VsOut;
    o.clip = vec4<f32>(q * b.scale + b.offset, 0.0, 1.0);
    o.uv = vec2<f32>(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5);
    return o;
}

@fragment
fn fs_blit(i: VsOut) -> @location(0) vec4<f32> {
    var c = textureSample(src_tex, src_samp, i.uv);
    return vec4<f32>(c.rgb, 1.0);
}
