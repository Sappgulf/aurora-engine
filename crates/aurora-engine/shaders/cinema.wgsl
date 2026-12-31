// Temporal anti-aliasing and wide bloom for the finished 3D image.

struct Resolve {
    inv_view_proj: mat4x4<f32>,
    current: mat4x4<f32>,
    previous: mat4x4<f32>,
    // xy = this frame's sub-pixel offset in pixels, z = history is usable
    params: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

@group(0) @binding(0) var color_map: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(1) @binding(0) var<uniform> resolve: Resolve;
@group(1) @binding(1) var history_map: texture_2d<f32>;
@group(1) @binding(2) var depth_map: texture_depth_2d;

// Averaging compressed values keeps one very bright sample from flickering.
fn compress(c: vec3<f32>) -> vec3<f32> {
    return c / (1.0 + max(c.r, max(c.g, c.b)));
}

fn expand(c: vec3<f32>) -> vec3<f32> {
    return c / max(1.0 - max(c.r, max(c.g, c.b)), 1e-3);
}

fn to_ycocg(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(c, vec3<f32>(0.25, 0.5, 0.25)), dot(c, vec3<f32>(0.5, 0.0, -0.5)), dot(c, vec3<f32>(-0.25, 0.5, -0.25)));
}

fn from_ycocg(c: vec3<f32>) -> vec3<f32> {
    let t = c.x - c.z;
    return max(vec3<f32>(t + c.y, c.x + c.z, t - c.y), vec3<f32>(0.0));
}

fn screen_uv(clip: vec4<f32>) -> vec2<f32> {
    return clip.xy / clip.w * vec2<f32>(0.5, -0.5) + 0.5;
}

// Sharper than bilinear, so history does not blur a little every frame.
fn history_at(uv: vec2<f32>, size: vec2<f32>) -> vec3<f32> {
    let at = uv * size;
    let center = floor(at - 0.5) + 0.5;
    let f = at - center;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let p0 = (center - 1.0) / size;
    let p12 = (center + w2 / w12) / size;
    let p3 = (center + 2.0) / size;
    var total = textureSampleLevel(history_map, linear_sampler, vec2<f32>(p12.x, p0.y), 0.0) * w12.x * w0.y;
    total += textureSampleLevel(history_map, linear_sampler, vec2<f32>(p0.x, p12.y), 0.0) * w0.x * w12.y;
    total += textureSampleLevel(history_map, linear_sampler, p12, 0.0) * w12.x * w12.y;
    total += textureSampleLevel(history_map, linear_sampler, vec2<f32>(p3.x, p12.y), 0.0) * w3.x * w12.y;
    total += textureSampleLevel(history_map, linear_sampler, vec2<f32>(p12.x, p3.y), 0.0) * w12.x * w3.y;
    let weight = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    return max(total.rgb / weight, vec3<f32>(0.0));
}

@fragment
fn fs_resolve(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(color_map));
    let limit = vec2<i32>(size) - 1;
    let pixel = vec2<i32>(at.xy);
    var total = vec3<f32>(0.0);
    var weights = 0.0;
    var mean = vec3<f32>(0.0);
    var square = vec3<f32>(0.0);
    var nearest = 1.0;
    var nearest_at = vec2<i32>(0);
    for (var y = -1; y <= 1; y += 1) {
        for (var x = -1; x <= 1; x += 1) {
            let spot = clamp(pixel + vec2<i32>(x, y), vec2<i32>(0), limit);
            let sample = to_ycocg(compress(max(textureLoad(color_map, spot, 0).rgb, vec3<f32>(0.0))));
            // Each sample really shows a point slightly off its pixel center.
            let offset = vec2<f32>(f32(x), f32(y)) - resolve.params.xy;
            let weight = exp(-2.29 * dot(offset, offset));
            total += sample * weight;
            weights += weight;
            mean += sample;
            square += sample * sample;
            let depth = textureLoad(depth_map, spot, 0);
            if depth < nearest { nearest = depth; nearest_at = vec2<i32>(x, y); }
        }
    }
    let current = total / weights;
    if resolve.params.z < 0.5 { return vec4<f32>(expand(from_ycocg(current)), 1.0); }
    let uv = at.xy / size;
    let seen = uv + vec2<f32>(nearest_at) / size;
    let world = resolve.inv_view_proj * vec4<f32>(seen.x * 2.0 - 1.0, 1.0 - seen.y * 2.0, nearest, 1.0);
    let point = vec4<f32>(world.xyz / world.w, 1.0);
    let motion = screen_uv(resolve.current * point) - screen_uv(resolve.previous * point);
    let before = uv - motion;
    if any(before < vec2<f32>(0.0)) || any(before > vec2<f32>(1.0)) {
        return vec4<f32>(expand(from_ycocg(current)), 1.0);
    }
    mean /= 9.0;
    let spread = sqrt(max(square / 9.0 - mean * mean, vec3<f32>(0.0)));
    let speed = length(motion * size);
    let slack = spread * mix(1.6, 1.0, clamp(speed, 0.0, 1.0)) + 0.002;
    let history = to_ycocg(compress(history_at(before, size)));
    // Pull history that no longer fits back toward what is here now.
    let away = history - mean;
    let overshoot = abs(away / slack);
    let worst = max(overshoot.x, max(overshoot.y, overshoot.z));
    let kept = select(history, mean + away / worst, worst > 1.0);
    let fresh = clamp(0.07 + speed * 0.01, 0.07, 0.2);
    return vec4<f32>(expand(from_ycocg(mix(kept, current, fresh))), 1.0);
}

fn tap(uv: vec2<f32>) -> vec3<f32> {
    return min(textureSampleLevel(color_map, linear_sampler, uv, 0.0).rgb, vec3<f32>(60.0));
}

fn calm(c: vec3<f32>) -> vec4<f32> {
    let weight = 1.0 / (1.0 + dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)));
    return vec4<f32>(c * weight, weight);
}

@fragment
fn fs_down(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(color_map));
    let uv = at.xy * 2.0 * texel;
    let inner = calm(tap(uv + texel * vec2<f32>(-1.0, -1.0))) + calm(tap(uv + texel * vec2<f32>(1.0, -1.0)))
        + calm(tap(uv + texel * vec2<f32>(-1.0, 1.0))) + calm(tap(uv + texel * vec2<f32>(1.0, 1.0)));
    let cross_taps = calm(tap(uv + texel * vec2<f32>(-2.0, 0.0))) + calm(tap(uv + texel * vec2<f32>(2.0, 0.0)))
        + calm(tap(uv + texel * vec2<f32>(0.0, -2.0))) + calm(tap(uv + texel * vec2<f32>(0.0, 2.0)));
    let corners = calm(tap(uv + texel * vec2<f32>(-2.0, -2.0))) + calm(tap(uv + texel * vec2<f32>(2.0, -2.0)))
        + calm(tap(uv + texel * vec2<f32>(-2.0, 2.0))) + calm(tap(uv + texel * vec2<f32>(2.0, 2.0)));
    let sum = calm(tap(uv)) * 0.125 + inner * 0.125 + cross_taps * 0.0625 + corners * 0.03125;
    return vec4<f32>(sum.rgb / max(sum.a, 1e-4), 1.0);
}

@fragment
fn fs_up(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(color_map));
    let uv = at.xy * 0.5 * texel;
    var sum = tap(uv) * 4.0;
    sum += (tap(uv + texel * vec2<f32>(-1.0, 0.0)) + tap(uv + texel * vec2<f32>(1.0, 0.0))
        + tap(uv + texel * vec2<f32>(0.0, -1.0)) + tap(uv + texel * vec2<f32>(0.0, 1.0))) * 2.0;
    sum += tap(uv + texel * vec2<f32>(-1.0, -1.0)) + tap(uv + texel * vec2<f32>(1.0, -1.0))
        + tap(uv + texel * vec2<f32>(-1.0, 1.0)) + tap(uv + texel * vec2<f32>(1.0, 1.0));
    // Blended over the sharper level below, so every scale contributes.
    return vec4<f32>(sum / 16.0, 0.62);
}
