// Prepended to mesh3d.wgsl and mesh3d_sky.wgsl: the light that arrives from
// each direction of the sky or studio.

struct PointLight {
    // xyz = world position, w = range
    position_range: vec4<f32>,
    // rgb = color multiplied by intensity, a = shadow map slot plus one
    radiance: vec4<f32>,
}

struct Scene {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: array<mat4x4<f32>, 3>,
    // w = seconds of wind
    camera_pos: vec4<f32>,
    light_dir: vec4<f32>,
    // rgb = color, a = intensity
    light_color: vec4<f32>,
    // rgb = zenith color, a = sun intensity
    sky_zenith: vec4<f32>,
    // rgb = horizon color, a = cloud cover
    sky_horizon: vec4<f32>,
    // x = shadows enabled, y = depth bias, z = shadow texel size
    shadow_params: vec4<f32>,
    // x = environment intensity, y = exposure, z = point light count,
    // w = 1 when the sky lights the scene, 2 for a studio backdrop
    environment: vec4<f32>,
    // rgb = linear fog color, a = density
    fog: vec4<f32>,
    // x = shadow cascades, y = half-extent of the first, z = noise frame
    cascades: vec4<f32>,
    point_lights: array<PointLight, 16>,
    // Position and width, then horizontal direction and strength.
    water_impacts: array<mat2x4<f32>, 8>,
}

@group(0) @binding(0)
var<uniform> scene: Scene;

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x * 7.0 + r.y * 3.0);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let t = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    return mix(mix(hash2(cell), hash2(cell + vec2<f32>(1.0, 0.0)), t.x),
        mix(hash2(cell + vec2<f32>(0.0, 1.0)), hash2(cell + vec2<f32>(1.0, 1.0)), t.x), t.y);
}

fn fractal(p: vec2<f32>, octaves: i32) -> f32 {
    var at = p;
    var total = 0.0;
    var share = 0.5;
    for (var i = 0; i < octaves; i += 1) {
        total += value_noise(at) * share;
        at = mat2x2<f32>(1.6, 1.2, -1.2, 1.6) * at + 17.3;
        share *= 0.5;
    }
    return total / (1.0 - share * 2.0);
}

fn to_sun() -> vec3<f32> {
    return normalize(-scene.light_dir.xyz);
}

// Clear sky without clouds or the sun's disk. `blur` widens the sun's glow.
fn sky_gradient(ray: vec3<f32>, blur: f32) -> vec3<f32> {
    let up = clamp(ray.y, 0.0, 1.0);
    let zenith = scene.sky_zenith.rgb;
    let horizon = scene.sky_horizon.rgb;
    var color = mix(horizon, zenith, 1.0 - pow(1.0 - up, mix(3.4, 1.8, blur)));
    // Below the horizon the ground sends back a little of the light.
    let ground = (horizon * 0.35 + zenith * 0.1) * vec3<f32>(0.62, 0.58, 0.5);
    color = mix(color, ground, smoothstep(mix(0.02, 0.35, blur), mix(-0.12, -0.6, blur), ray.y));
    let sun = scene.light_color.rgb * scene.light_color.a * scene.sky_zenith.a;
    let toward = max(dot(ray, to_sun()), 0.0);
    let haze = pow(toward, 6.0) * 0.035 * (1.0 - up) + pow(toward, 64.0) * 0.06;
    return color + sun * haze * (1.0 - 0.6 * blur);
}

// Light from a direction, blurred as a surface this rough would see it.
fn environment_light(ray: vec3<f32>, roughness: f32) -> vec3<f32> {
    if scene.environment.w < 1.5 {
        return sky_gradient(ray, roughness);
    }
    // A photo studio: pale room, one large soft box, a cooler one opposite.
    let soft = 0.06 + roughness * roughness * 0.7;
    let room = mix(vec3<f32>(0.10, 0.098, 0.095), vec3<f32>(0.40, 0.42, 0.46), smoothstep(-0.7, 0.9, ray.y));
    let key = smoothstep(0.80 - soft, 0.80 + soft, dot(ray, vec3<f32>(-0.55, 0.70, 0.455)));
    let rim = smoothstep(0.86 - soft, 0.86 + soft, dot(ray, vec3<f32>(0.76, 0.35, -0.547)));
    let gain = 1.0 / (1.0 + roughness * 2.2);
    return room + vec3<f32>(1.0, 0.95, 0.88) * key * 2.2 * gain + vec3<f32>(0.72, 0.85, 1.0) * rim * 1.4 * gain;
}

// The sky as distant haze: what fog fades toward.
fn haze_color(ray: vec3<f32>) -> vec3<f32> {
    return sky_gradient(normalize(vec3<f32>(ray.x, max(ray.y, 0.0) * 0.4 + 0.015, ray.z)), 0.3);
}
