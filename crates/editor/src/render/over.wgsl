// Lays a transparent picture, its colours multiplied by alpha, over what is drawn already.

struct Over {
    // Position and size as fractions of the film picture.
    rect: vec4f,
    opacity: f32,
    // Text being written, as fractions of the layer: it is there above `top`, and above
    // `bottom` on one side of `cut`. Elsewhere there is only the box behind it.
    top: f32,
    bottom: f32,
    cut: f32,
    behind: vec4f,
    behind_colour: vec4f,
    from_right: u32,
}

@group(0) @binding(0) var<uniform> over: Over;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var picture: texture_2d<f32>;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn corner(@builtin(vertex_index) index: u32) -> Corner {
    let shown = vec2f(f32(index & 1u), f32(index >> 1u));
    let p = over.rect.xy + shown * over.rect.zw;
    return Corner(vec4f(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0), shown);
}

@fragment
fn colour(in: Corner) -> @location(0) vec4f {
    var here = textureSample(picture, samp, in.uv);
    let on_side = (in.uv.x < over.cut) != (over.from_right != 0u);
    if in.uv.y >= over.top && !(in.uv.y < over.bottom && on_side) {
        let at = in.uv - over.behind.xy;
        let inside = all(at >= vec2f(0.0)) && all(at < over.behind.zw);
        here = select(vec4f(0.0), over.behind_colour, inside);
    }
    return here * over.opacity;
}
