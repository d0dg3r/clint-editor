// Draws one YUV picture into a rectangle of the film picture.

struct Layer {
    // Position and size as fractions of the film picture.
    rect: vec4f,
    // Source position per displayed position, both around the middle: rows of a 2x2 matrix.
    turn_u: vec2f,
    turn_v: vec2f,
    // Offset and scale of luma, offset and scale of chroma.
    range: vec4f,
    // Weights of V in red, U in green, V in green, U in blue.
    matrix: vec4f,
    interleaved: u32,
}

@group(0) @binding(0) var<uniform> layer: Layer;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var plane_y: texture_2d<f32>;
@group(0) @binding(3) var plane_u: texture_2d<f32>;
@group(0) @binding(4) var plane_v: texture_2d<f32>;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn corner(@builtin(vertex_index) index: u32) -> Corner {
    let shown = vec2f(f32(index & 1u), f32(index >> 1u));
    let p = layer.rect.xy + shown * layer.rect.zw;
    let centred = shown - 0.5;
    let uv = vec2f(dot(layer.turn_u, centred), dot(layer.turn_v, centred)) + 0.5;
    return Corner(vec4f(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0), uv);
}

@fragment
fn colour(in: Corner) -> @location(0) vec4f {
    let y = (textureSample(plane_y, samp, in.uv).r - layer.range.x) * layer.range.y;
    let first = textureSample(plane_u, samp, in.uv);
    let second = textureSample(plane_v, samp, in.uv).r;
    let u = (first.r - layer.range.z) * layer.range.w;
    let v = (select(second, first.g, layer.interleaved == 1u) - layer.range.z) * layer.range.w;
    let rgb = vec3f(
        y + layer.matrix.x * v,
        y - layer.matrix.y * u - layer.matrix.z * v,
        y + layer.matrix.w * u,
    );
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)), 1.0);
}
