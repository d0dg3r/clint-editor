// Two pictures of the film, `from` changing into `to`; see `transition.rs`.

struct Blend {
    // From 0, all `from`, to 1, all `to`.
    progress: f32,
    // See `kind_number`.
    kind: u32,
    // The width of the film per height.
    aspect: f32,
}

@group(0) @binding(0) var<uniform> blend: Blend;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var from_picture: texture_2d<f32>;
@group(0) @binding(3) var to_picture: texture_2d<f32>;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn corner(@builtin(vertex_index) index: u32) -> Corner {
    let shown = vec2f(f32(index & 1u), f32(index >> 1u));
    return Corner(vec4f(shown.x * 2.0 - 1.0, 1.0 - shown.y * 2.0, 0.0, 1.0), shown);
}

fn old(uv: vec2f) -> vec3f {
    return textureSampleLevel(from_picture, samp, uv, 0.0).rgb;
}

fn new_(uv: vec2f) -> vec3f {
    return textureSampleLevel(to_picture, samp, uv, 0.0).rgb;
}

// Both mixed, each softened over a disc whose radius is a share of the film's height, so
// that it looks the same at every resolution.
fn blurred(uv: vec2f, p: f32) -> vec3f {
    let radius = 0.04 * (1.0 - abs(2.0 * p - 1.0));
    var sum = vec3f(0.0);
    for (var i = 0; i < 48; i++) {
        // A sunflower's seeds cover a disc evenly.
        let turn = f32(i) * 2.399963;
        let far = radius * sqrt((f32(i) + 0.5) / 48.0);
        let there = uv + far * vec2f(cos(turn) / blend.aspect, sin(turn));
        sum += mix(old(there), new_(there), p);
    }
    return sum / 48.0;
}

fn mixed(uv: vec2f) -> vec3f {
    let p = blend.progress;
    switch blend.kind {
        // Through black.
        case 1u: {
            if p < 0.5 {
                return old(uv) * (1.0 - 2.0 * p);
            }
            return new_(uv) * (2.0 * p - 1.0);
        }
        // Wipe: the new one is uncovered from the left.
        case 2u: {
            if uv.x < p {
                return new_(uv);
            }
            return old(uv);
        }
        // Slide in: the new one comes from the right over the old one.
        case 3u: {
            if uv.x >= 1.0 - p {
                return new_(vec2f(uv.x - (1.0 - p), uv.y));
            }
            return old(uv);
        }
        // Push: the new one pushes the old one out to the left.
        case 4u: {
            if uv.x + p < 1.0 {
                return old(vec2f(uv.x + p, uv.y));
            }
            return new_(vec2f(uv.x + p - 1.0, uv.y));
        }
        // Circle: the new one in a circle that grows from the middle to the corners.
        case 5u: {
            let shape = vec2f(blend.aspect, 1.0);
            if length((uv - 0.5) * shape) < p * 0.5 * length(shape) {
                return new_(uv);
            }
            return old(uv);
        }
        // Zoom: the old one grows while it goes.
        case 6u: {
            return mix(old((uv - 0.5) / (1.0 + p) + 0.5), new_(uv), p);
        }
        case 7u: {
            return blurred(uv, p);
        }
        // Fade.
        default: {
            return mix(old(uv), new_(uv), p);
        }
    }
}

@fragment
fn colour(in: Corner) -> @location(0) vec4f {
    return vec4f(mixed(in.uv), 1.0);
}
