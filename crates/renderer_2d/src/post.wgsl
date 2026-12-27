// KengaAI renderer_2d - HDR bloom post chain (bright pass, separable blur, composite + ACES tonemap).
// One uniform layout is shared by all post passes: (uniform, tex_a, tex_b, sampler).
//   fs_bright / fs_blur sample tex_a; fs_composite samples tex_a = scene, tex_b = bloom.

struct PostUbo {
    // 1 / size of the sampled texture (tex_a).
    texel: vec2<f32>,
    // Blur direction: (1, 0) horizontal, (0, 1) vertical.
    dir: vec2<f32>,
    // x = threshold (bright) | intensity (composite), y = unused | exposure, z/w = spread (blur).
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> p: PostUbo;
@group(0) @binding(1) var tex_a: texture_2d<f32>;
@group(0) @binding(2) var tex_b: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> VsOut {
    var tri = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let pos = tri[vi];
    var o: VsOut;
    o.clip = vec4<f32>(pos, 0.0, 1.0);
    o.uv = vec2<f32>(pos.x * 0.5 + 0.5, 0.5 - pos.y * 0.5);
    return o;
}

// Bright pass: keeps only values above the threshold (soft normalised so that very hot
// additive pixels do not dominate the whole bloom).
@fragment
fn fs_bright(i: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex_a, samp, i.uv).rgb;
    let thr = p.params.x;
    let l = max(c.r, max(c.g, c.b));
    let k = max(l - thr, 0.0) / max(l, 1e-4);
    let br = c * k;
    return vec4<f32>(br / (1.0 + max(br.r, max(br.g, br.b))), 1.0);
}

// Separable 5-tap Gaussian (linear-sampling trick gives 9 effective taps).
@fragment
fn fs_blur(i: VsOut) -> @location(0) vec4<f32> {
    let step = p.texel * p.dir * p.params.z;
    var acc = textureSample(tex_a, samp, i.uv).rgb * 0.227027;
    acc += (textureSample(tex_a, samp, i.uv + step * 1.3846).rgb + textureSample(tex_a, samp, i.uv - step * 1.3846).rgb) * 0.316216;
    acc += (textureSample(tex_a, samp, i.uv + step * 3.2308).rgb + textureSample(tex_a, samp, i.uv - step * 3.2308).rgb) * 0.070270;
    return vec4<f32>(acc, 1.0);
}

// Composite: scene + bloom * intensity, exposure, ACES filmic tonemap, clamp to 0..1.
@fragment
fn fs_composite(i: VsOut) -> @location(0) vec4<f32> {
    let scene = textureSample(tex_a, samp, i.uv).rgb;
    let bloom = textureSample(tex_b, samp, i.uv).rgb;
    let intensity = p.params.x;
    let exposure = p.params.y;
    let c = (scene + bloom * intensity) * exposure;
    let mapped = (c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + vec3<f32>(0.14));
    return vec4<f32>(clamp(mapped, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
