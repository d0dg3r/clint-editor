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
    // Brightness, contrast, saturation from -1 to 1; picture width per height.
    adjust: vec4f,
    interleaved: u32,
    // 0 for none, else the effects in the order of `effect_number`.
    effect: u32,
    // Which picture of the source this is, for grain and scratches.
    number: u32,
    // Width per height of the part of the picture that is seen.
    seen: f32,
    opacity: f32,
    // Whether the fourth plane says how opaque the picture is.
    alpha: u32,
}

@group(0) @binding(0) var<uniform> layer: Layer;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var plane_y: texture_2d<f32>;
@group(0) @binding(3) var plane_u: texture_2d<f32>;
@group(0) @binding(4) var plane_v: texture_2d<f32>;
@group(0) @binding(5) var plane_a: texture_2d<f32>;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    // The place within the part of the picture that is seen, from 0 to 1. Cropping cuts
    // nothing off vignettes and scratches this way.
    @location(1) shown: vec2f,
}

@vertex
fn corner(@builtin(vertex_index) index: u32) -> Corner {
    let shown = vec2f(f32(index & 1u), f32(index >> 1u));
    // A picture that is cropped reaches beyond the film; only what is within is drawn.
    let low = max(layer.rect.xy, vec2f(0.0));
    let high = min(layer.rect.xy + layer.rect.zw, vec2f(1.0));
    let p = mix(low, high, shown);
    let centred = (p - layer.rect.xy) / layer.rect.zw - 0.5;
    let uv = vec2f(dot(layer.turn_u, centred), dot(layer.turn_v, centred)) + 0.5;
    return Corner(vec4f(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0), uv, shown);
}

// The colour of the source at a place.
fn source(uv: vec2f) -> vec3f {
    let y = (textureSampleLevel(plane_y, samp, uv, 0.0).r - layer.range.x) * layer.range.y;
    let first = textureSampleLevel(plane_u, samp, uv, 0.0);
    let second = textureSampleLevel(plane_v, samp, uv, 0.0).r;
    let u = (first.r - layer.range.z) * layer.range.w;
    let v = (select(second, first.g, layer.interleaved == 1u) - layer.range.z) * layer.range.w;
    let rgb = vec3f(
        y + layer.matrix.x * v,
        y - layer.matrix.y * u - layer.matrix.z * v,
        y + layer.matrix.w * u,
    );
    return clamp(rgb, vec3f(0.0), vec3f(1.0));
}

// The source averaged over a disc. The radius is a share of the picture's height, so that
// the blur is equally wide at every resolution.
fn blurred(uv: vec2f, radius: f32) -> vec3f {
    let taps = 32;
    var sum = vec3f(0.0);
    var weights = 0.0;
    for (var i = 0; i < taps; i++) {
        // A spiral with the golden angle covers the disc evenly.
        let far = sqrt((f32(i) + 0.5) / f32(taps));
        let angle = f32(i) * 2.399963;
        let step = vec2f(cos(angle) / layer.adjust.w, sin(angle)) * far * radius;
        let weight = exp(-2.0 * far * far);
        sum += source(uv + vec2f(dot(layer.turn_u, step), dot(layer.turn_v, step))) * weight;
        weights += weight;
    }
    return sum / weights;
}

fn luma(rgb: vec3f) -> f32 {
    return dot(rgb, vec3f(0.2126, 0.7152, 0.0722));
}

fn saturate_by(rgb: vec3f, factor: f32) -> vec3f {
    return mix(vec3f(luma(rgb)), rgb, factor);
}

fn contrast_by(rgb: vec3f, factor: f32) -> vec3f {
    return (rgb - 0.5) * factor + 0.5;
}

// Brightness bends the tones, so that dark recordings are lifted without clipping.
fn adjusted(rgb: vec3f) -> vec3f {
    var out = pow(max(rgb, vec3f(0.0)), vec3f(exp2(-layer.adjust.x)));
    out = contrast_by(out, exp2(layer.adjust.y));
    out = saturate_by(out, 1.0 + layer.adjust.z);
    return clamp(out, vec3f(0.0), vec3f(1.0));
}

fn sepia(rgb: vec3f) -> vec3f {
    return vec3f(
        dot(rgb, vec3f(0.393, 0.769, 0.189)),
        dot(rgb, vec3f(0.349, 0.686, 0.168)),
        dot(rgb, vec3f(0.272, 0.534, 0.131)),
    );
}

// The colours of an effect. The matrices follow Gerbera Studio's Compositor.cs
// (MIT License, Copyright (c) 2026 Gerbera Studio).
fn toned(rgb: vec3f) -> vec3f {
    switch layer.effect {
        case 1u: { return vec3f(luma(rgb)); }
        case 2u: { return sepia(rgb); }
        case 3u: { return rgb * vec3f(1.08, 1.0, 0.86) + vec3f(12.0, 4.0, 0.0) / 255.0; }
        case 4u: { return rgb * vec3f(0.9, 1.0, 1.1) + vec3f(0.0, 2.0, 12.0) / 255.0; }
        case 5u: { return contrast_by(saturate_by(rgb, 1.5), 1.08); }
        case 6u: { return contrast_by(saturate_by(rgb, 0.7), 0.75) + 0.12; }
        case 7u: { return contrast_by(vec3f(luma(rgb)), 1.4) - 0.03; }
        case 8u: { return contrast_by(sepia(rgb), 0.9); }
        default: { return rgb; }
    }
}

// An evenly spread number from 0 to 1 for three whole numbers, the same on every machine.
fn noise(x: u32, y: u32, z: u32) -> f32 {
    var h = x * 374761393u + y * 668265263u + z * 2246822519u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    return f32((h ^ (h >> 16u)) >> 8u) / 16777216.0;
}

// Film grain on a grid of 360 cells down the picture, whatever its resolution.
fn grain(shown: vec2f, strength: f32) -> f32 {
    let cell = vec2u(shown * vec2f(layer.seen, 1.0) * 360.0);
    return (noise(cell.x, cell.y, layer.number) - 0.5) * strength;
}

// Darker towards the corners.
fn vignette(shown: vec2f, strength: f32) -> f32 {
    let far = length(shown - 0.5) * sqrt(2.0);
    return 1.0 - strength * smoothstep(0.35, 1.05, far);
}

// Upright scratches that jump from picture to picture. `pixel` is the width of one pixel.
fn scratches(x: f32, pixel: f32) -> f32 {
    let half_width = 0.0012;
    var sum = 0.0;
    for (var i = 0u; i < 2u; i++) {
        let at = noise(i, 1u, layer.number / 3u);
        // As much of the pixel as the line covers, so that thin lines do not flicker away.
        let covered = clamp(
            min(x + pixel * 0.5, at + half_width) - max(x - pixel * 0.5, at - half_width),
            0.0,
            pixel,
        );
        sum += covered / pixel;
    }
    return sum;
}

@fragment
fn colour(in: Corner) -> @location(0) vec4f {
    let pixel = fwidth(in.shown.x);
    var rgb = source(in.uv);
    // Soft and dream mix in a blurred copy.
    if layer.effect == 9u {
        rgb = mix(rgb, blurred(in.uv, 0.012), 0.75);
    } else if layer.effect == 10u {
        let glow = blurred(in.uv, 0.03);
        rgb = 1.0 - (1.0 - mix(rgb, glow, 0.35)) * (1.0 - glow * 0.45);
    }
    rgb = toned(adjusted(rgb));
    if layer.effect == 7u {
        rgb = (rgb + grain(in.shown, 0.09)) * vignette(in.shown, 0.75);
    } else if layer.effect == 8u {
        let flicker = 1.0 + (noise(7u, 7u, layer.number) - 0.5) * 0.12;
        rgb = (rgb * flicker + grain(in.shown, 0.17)) * vignette(in.shown, 0.6);
        rgb = mix(rgb, vec3f(0.85), scratches(in.shown.x, pixel) * 0.5);
    }
    var opacity = layer.opacity;
    if layer.alpha == 1u {
        opacity *= textureSampleLevel(plane_a, samp, in.uv, 0.0).r;
    }
    // Colours multiplied by alpha, as the blending expects them.
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)) * opacity, opacity);
}
