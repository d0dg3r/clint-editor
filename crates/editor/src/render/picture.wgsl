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
    // 0 for an ordinary picture, 1 for HLG, 2 for PQ.
    hdr: u32,
    // For HDR: turns the two bytes of a sample into its value in 10 bits.
    ten_bit: f32,
    // Left, top, width and height of the part of the picture that is drawn into `rect`.
    part: vec4f,
    // 1 while the part moves, see `area`.
    moving: u32,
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
    let centred = layer.part.xy + (p - layer.rect.xy) / layer.rect.zw * layer.part.zw - 0.5;
    let uv = vec2f(dot(layer.turn_u, centred), dot(layer.turn_v, centred)) + 0.5;
    return Corner(vec4f(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0), uv, shown);
}

// Red, green and blue of luma and chroma in the range 0 to 1 and -0.5 to 0.5.
fn from_yuv(y: f32, u: f32, v: f32) -> vec3f {
    let rgb = vec3f(
        y + layer.matrix.x * v,
        y - layer.matrix.y * u - layer.matrix.z * v,
        y + layer.matrix.w * u,
    );
    return clamp(rgb, vec3f(0.0), vec3f(1.0));
}

// The colour of the source at a place.
fn source(uv: vec2f) -> vec3f {
    if layer.hdr != 0u {
        return hdr_source(uv);
    }
    let y = (textureSampleLevel(plane_y, samp, uv, 0.0).r - layer.range.x) * layer.range.y;
    let first = textureSampleLevel(plane_u, samp, uv, 0.0);
    let second = textureSampleLevel(plane_v, samp, uv, 0.0).r;
    let u = (first.r - layer.range.z) * layer.range.w;
    let v = (select(second, first.g, layer.interleaved == 1u) - layer.range.z) * layer.range.w;
    return from_yuv(y, u, v);
}

// The bytes of an HDR plane at a place, filtered linearly as the sampler does it. Each
// byte is weighted alike, so putting them together afterwards gives the filtered sample.
fn bytes(plane: texture_2d<f32>, uv: vec2f) -> vec4f {
    let size = vec2i(textureDimensions(plane));
    let at = uv * vec2f(size) - 0.5;
    let low = vec2i(floor(at));
    let part = at - floor(at);
    let last = size - 1;
    let top_left = textureLoad(plane, clamp(low, vec2i(0), last), 0);
    let top_right = textureLoad(plane, clamp(low + vec2i(1, 0), vec2i(0), last), 0);
    let bottom_left = textureLoad(plane, clamp(low + vec2i(0, 1), vec2i(0), last), 0);
    let bottom_right = textureLoad(plane, clamp(low + vec2i(1, 1), vec2i(0), last), 0);
    let top = mix(top_left, top_right, part.x);
    let bottom = mix(bottom_left, bottom_right, part.x);
    return mix(top, bottom, part.y) * 255.0;
}

// The sample of two bytes, the lower one first, as a 10-bit value.
fn ten_bit(low: f32, high: f32) -> f32 {
    return (low + high * 256.0) * layer.ten_bit;
}

fn hdr_source(uv: vec2f) -> vec3f {
    let luma_bytes = bytes(plane_y, uv);
    let first = bytes(plane_u, uv);
    var second: vec2f;
    if layer.interleaved == 1u {
        second = first.ba;
    } else {
        second = bytes(plane_v, uv).rg;
    }
    let y = (ten_bit(luma_bytes.r, luma_bytes.g) - layer.range.x) * layer.range.y;
    let u = (ten_bit(first.r, first.g) - layer.range.z) * layer.range.w;
    let v = (ten_bit(second.x, second.y) - layer.range.z) * layer.range.w;
    return ordinary(from_yuv(y, u, v));
}

// The light in cd/m² that a screen is to give for a PQ signal (ITU-R BT.2100).
fn pq_light(signal: vec3f) -> vec3f {
    let m1 = 2610.0 / 16384.0;
    let m2 = 2523.0 / 4096.0 * 128.0;
    let c1 = 3424.0 / 4096.0;
    let c2 = 2413.0 / 128.0;
    let c3 = 2392.0 / 128.0;
    let power = pow(signal, vec3f(1.0 / m2));
    return 10000.0 * pow(max(power - c1, vec3f(0.0)) / (c2 - c3 * power), vec3f(1.0 / m1));
}

// The same for an HLG signal, on a screen of 1000 cd/m² (ITU-R BT.2100).
fn hlg_light(signal: vec3f) -> vec3f {
    let a = 0.17883277;
    let b = 0.28466892;
    let c = 0.55991073;
    let scene = select(
        signal * signal / 3.0,
        (exp((signal - c) / a) + b) / 12.0,
        signal > vec3f(0.5),
    );
    let luminance = dot(scene, vec3f(0.2627, 0.6780, 0.0593));
    return 1000.0 * pow(max(luminance, 1e-6), 0.2) * scene;
}

// An HDR signal as an ordinary screen shows it.
fn ordinary(signal: vec3f) -> vec3f {
    var light: vec3f;
    if layer.hdr == 2u {
        light = pq_light(signal);
    } else {
        light = hlg_light(signal);
    }
    // The reference white of 203 cd/m² (ITU-R BT.2408) is 1 from here on.
    light /= 203.0;
    // From the primaries of BT.2020 to those of BT.709 (ITU-R BT.2407).
    var rgb = max(
        vec3f(
            dot(light, vec3f(1.6605, -0.5876, -0.0728)),
            dot(light, vec3f(-0.1246, 1.1329, -0.0083)),
            dot(light, vec3f(-0.0182, -0.1006, 1.1187)),
        ),
        vec3f(0.0),
    );
    // Highlights are rolled off: up to the knee light stays as it is, above it the
    // brightest channel approaches 1 and reaches it at the brightest a signal can say.
    // All three are scaled alike, so that the colour keeps its hue.
    let knee = 0.7;
    let peak = max(rgb.r, max(rgb.g, rgb.b));
    if peak > knee {
        let over = (peak - knee) / (1.0 - knee);
        let end = (10000.0 / 203.0 - knee) / (1.0 - knee);
        let rolled = knee + (1.0 - knee) * over * (1.0 + over / (end * end)) / (1.0 + over);
        rgb *= rolled / peak;
    }
    // Encoded for a screen with a gamma of 2.4 (ITU-R BT.1886).
    return pow(min(rgb, vec3f(1.0)), vec3f(1.0 / 2.4));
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
        // `radius` is a share of the height of what is shown, which may be a part.
        let step = vec2f(cos(angle) / layer.adjust.w, sin(angle)) * far * radius * layer.part.zw;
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

// The source averaged over what one pixel of the film covers of it, `across` and `down`.
// A picture that is shown smaller than it is leaves out much of its detail when it is taken
// at single places, and which detail it is changes with every step of a movement.
fn area(uv: vec2f, across: vec2f, down: vec2f) -> vec3f {
    let size = vec2f(textureDimensions(plane_y));
    // A place every texel or so; beyond eight a side there is nothing more to see.
    let count = clamp(ceil(vec2f(length(across * size), length(down * size))), vec2f(1.0), vec2f(8.0));
    var sum = vec3f(0.0);
    for (var x = 0.0; x < count.x; x += 1.0) {
        for (var y = 0.0; y < count.y; y += 1.0) {
            let at = (vec2f(x, y) + 0.5) / count - 0.5;
            sum += source(uv + across * at.x + down * at.y);
        }
    }
    return sum / (count.x * count.y);
}

@fragment
fn colour(in: Corner) -> @location(0) vec4f {
    let pixel = fwidth(in.shown.x);
    let across = dpdx(in.uv);
    let down = dpdy(in.uv);
    var rgb: vec3f;
    if layer.moving == 1u {
        rgb = area(in.uv, across, down);
    } else {
        rgb = source(in.uv);
    }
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
        if layer.hdr != 0u {
            let alpha = bytes(plane_a, in.uv);
            opacity *= ten_bit(alpha.r, alpha.g) / 1023.0;
        } else {
            opacity *= textureSampleLevel(plane_a, samp, in.uv, 0.0).r;
        }
    }
    // Colours multiplied by alpha, as the blending expects them.
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)) * opacity, opacity);
}
