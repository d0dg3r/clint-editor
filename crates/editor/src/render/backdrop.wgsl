// One direction of a Gaussian blur, filling the target; see `backdrop.rs`.

struct Pass {
    // From one texel to the next along the blurred direction, zero to copy as it is.
    step: vec2f,
    brightness: f32,
}

@group(0) @binding(0) var<uniform> blur: Pass;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var picture: texture_2d<f32>;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn corner(@builtin(vertex_index) index: u32) -> Corner {
    let shown = vec2f(f32(index & 1u), f32(index >> 1u));
    return Corner(vec4f(shown.x * 2.0 - 1.0, 1.0 - shown.y * 2.0, 0.0, 1.0), shown);
}

@fragment
fn colour(in: Corner) -> @location(0) vec4f {
    // The width of the blur in texels: 4 % of the 270 of the copy's shorter side.
    let sigma = 10.8;
    var sum = vec3f(0.0);
    var weights = 0.0;
    // Each sample lies between two texels and so takes both.
    for (var i = 0; i < 14; i++) {
        let far = f32(i) * 2.0 + 0.5;
        let weight = exp(-0.5 * far * far / (sigma * sigma));
        let there = textureSampleLevel(picture, samp, in.uv + blur.step * far, 0.0).rgb;
        let back = textureSampleLevel(picture, samp, in.uv - blur.step * far, 0.0).rgb;
        sum += (there + back) * weight;
        weights += 2.0 * weight;
    }
    return vec4f(sum / weights * blur.brightness, 1.0);
}
