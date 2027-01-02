struct Object {
    model: mat4x4<f32>,
    normal_model: mat4x4<f32>,
    base_color: vec4<f32>,
    emissive: vec4<f32>,
    // x = metallic, y = roughness, z = built-in surface, w = has a normal map
    metallic_roughness: vec4<f32>,
}

@group(1) @binding(0)
var<uniform> object: Object;

@group(2) @binding(0)
var shadow_map: texture_depth_2d_array;

@group(2) @binding(1)
var shadow_sampler_cmp: sampler_comparison;

@group(0) @binding(1)
var environment_map: texture_2d<f32>;
@group(0) @binding(2)
var environment_sampler: sampler;
@group(0) @binding(3)
var ray_data: texture_2d<f32>;
@group(3) @binding(0)
var base_color_map: texture_2d<f32>;
@group(3) @binding(1)
var base_color_sampler: sampler;
@group(3) @binding(2)
var normal_map: texture_2d<f32>;
// g = roughness, b = metallic, as in glTF
@group(3) @binding(3)
var metallic_roughness_map: texture_2d<f32>;
@group(3) @binding(4)
var emissive_map: texture_2d<f32>;
@group(2) @binding(2)
var point_shadow_maps: texture_depth_cube_array;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // Object space in world units, so built-in surfaces never stretch.
    @location(3) local_pos: vec3<f32>,
    @location(4) local_normal: vec3<f32>,
}

// Plants bend more the higher `reach` says they are above their root.
fn wind(at: vec3<f32>, reach: f32) -> vec3<f32> {
    let time = scene.camera_pos.w;
    let bend = fract(reach * 8.0);
    let gust = sin(time * 0.9 + at.x * 0.18 + at.z * 0.11) * 0.5 + 0.6;
    let flutter = sin(time * 3.7 + at.x * 1.9 + at.z * 2.3);
    return vec3<f32>(0.10 * gust + 0.03 * flutter, 0.0, 0.05 * gust - 0.03 * flutter) * bend * bend;
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    var world = object.model * vec4<f32>(in.position, 1.0);
    if object.metallic_roughness.z > 8.5 && object.metallic_roughness.z < 9.5 {
        world = vec4<f32>(world.xyz + wind(world.xyz, in.uv.x), 1.0);
    }
    out.clip_position = scene.view_proj * world;
    out.world_pos = world.xyz;
    out.world_normal = (object.normal_model * vec4<f32>(in.normal, 0.0)).xyz;
    out.uv = in.uv;
    let scale = vec3<f32>(length(object.model[0].xyz), length(object.model[1].xyz), length(object.model[2].xyz));
    out.local_pos = in.position * scale;
    out.local_normal = in.normal / scale;
    return out;
}

const PI: f32 = 3.14159265359;

fn environment_sample(direction: vec3<f32>, level: f32) -> vec3<f32> {
    let uv = vec2<f32>(
        atan2(direction.z, direction.x) / (2.0 * PI) + 0.5,
        asin(clamp(direction.y, -1.0, 1.0)) / PI + 0.5
    );
    return textureSampleLevel(environment_map, environment_sampler, uv, level).rgb;
}

fn distribution_ggx(n_dot_h: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let denom = (n_dot_h * n_dot_h) * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-6);
}

fn geometry_smith(n_dot_v: f32, n_dot_l: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    let ggx_v = n_dot_v / (n_dot_v * (1.0 - k) + k);
    let ggx_l = n_dot_l / (n_dot_l * (1.0 - k) + k);
    return ggx_v * ggx_l;
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

// Changes every frame while temporal anti-aliasing averages it away.
fn dither(pixel: vec2<f32>) -> f32 {
    let p = floor(pixel) + 5.588238 * scene.cascades.z;
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

fn cascade_light(cascade: i32, world_pos: vec3<f32>, n: vec3<f32>, n_dot_l: f32, spin: f32) -> f32 {
    let extent = scene.cascades.y * pow(3.4, f32(cascade));
    let texel = 2.0 * extent * scene.shadow_params.z;
    // Moving along the normal avoids acne without detaching shadows.
    let origin = world_pos + n * texel * (0.6 + 1.6 * (1.0 - n_dot_l));
    let proj = (scene.light_view_proj[cascade] * vec4<f32>(origin, 1.0)).xyz;
    let uv = proj.xy * vec2<f32>(0.5, -0.5) + 0.5;
    let depth = proj.z - scene.shadow_params.y * 0.25;
    let size = 1.0 / scene.shadow_params.z;
    // How far away the blockers are decides how soft their edge is.
    let search = 0.45 / (2.0 * extent);
    var blockers = 0.0;
    var found = 0.0;
    for (var i = 0; i < 6; i += 1) {
        let r = sqrt((f32(i) + 0.5) / 6.0);
        let angle = spin * 6.2831853 + f32(i) * 2.3999632;
        let at = vec2<i32>((uv + vec2<f32>(cos(angle), sin(angle)) * r * search) * size);
        let blocker = textureLoad(shadow_map, clamp(at, vec2<i32>(0), vec2<i32>(i32(size) - 1)), cascade, 0);
        if blocker < depth { blockers += blocker; found += 1.0; }
    }
    if found < 0.5 { return 1.0; }
    let gap = (depth - blockers / found) * extent * 4.0;
    let spread = max(clamp(gap * 0.035, 0.012, 0.4) / (2.0 * extent), scene.shadow_params.z * 1.1);
    var light = 0.0;
    for (var i = 0; i < 9; i += 1) {
        let r = sqrt((f32(i) + 0.5) / 9.0);
        let angle = spin * 6.2831853 + f32(i) * 2.3999632;
        light += textureSampleCompareLevel(shadow_map, shadow_sampler_cmp,
            uv + vec2<f32>(cos(angle), sin(angle)) * r * spread, cascade, depth);
    }
    return light / 9.0;
}

fn shadow_factor(world_pos: vec3<f32>, n: vec3<f32>, n_dot_l: f32, pixel: vec2<f32>) -> f32 {
    if scene.shadow_params.x < 0.5 { return 1.0; }
    let spin = dither(pixel);
    let count = i32(scene.cascades.x);
    for (var cascade = 0; cascade < count; cascade += 1) {
        let proj = (scene.light_view_proj[cascade] * vec4<f32>(world_pos, 1.0)).xyz;
        let edge = max(abs(proj.x), abs(proj.y));
        if edge > 0.98 || proj.z < 0.0 || proj.z > 1.0 { continue; }
        // Dissolve into the next region instead of showing a seam.
        let last = cascade == count - 1;
        let fade = smoothstep(0.86, 0.97, edge);
        if !last && fade > spin { continue; }
        let light = cascade_light(cascade, world_pos, n, n_dot_l, spin);
        return select(light, mix(light, 1.0, fade), last);
    }
    return 1.0;
}

fn ray_texel(index: u32) -> vec4<f32> {
    return textureLoad(ray_data, vec2<i32>(i32(index % 1024u), i32(index / 1024u)), 0);
}

fn ray_hits_triangle(origin: vec3<f32>, direction: vec3<f32>, first: u32) -> bool {
    let a = ray_texel(first).xyz;
    let edge_a = ray_texel(first + 1u).xyz - a;
    let edge_b = ray_texel(first + 2u).xyz - a;
    let cross_direction = cross(direction, edge_b);
    let det = dot(edge_a, cross_direction);
    if abs(det) < 0.0000001 { return false; }
    let offset = origin - a;
    let u = dot(offset, cross_direction) / det;
    if u < 0.0 || u > 1.0 { return false; }
    let cross_offset = cross(offset, edge_a);
    let v = dot(direction, cross_offset) / det;
    return v >= 0.0 && u + v <= 1.0 && dot(edge_b, cross_offset) / det > 0.0005;
}

fn ray_visibility(origin: vec3<f32>, direction: vec3<f32>, count: u32) -> f32 {
    // A parallel ray on a slab face is inside. Perturbing zero tilts the ray
    // and can incorrectly skip entire subtrees, notably for vertical sun.
    let parallel = direction == vec3<f32>(0.);
    let divisor = select(direction, vec3<f32>(1.), parallel);
    var index = 0u;
    while index < count {
        let min_bounds = ray_texel(index * 3u);
        let max_bounds = ray_texel(index * 3u + 1u);
        let a = (min_bounds.xyz - origin) / divisor;
        let b = (max_bounds.xyz - origin) / divisor;
        let entry = select(min(a,b),vec3<f32>(-3.402823e38),parallel);
        let exit = select(max(a,b),vec3<f32>(3.402823e38),parallel);
        let parallel_miss = any(select(vec3<bool>(false), origin < min_bounds.xyz, parallel))
                         || any(select(vec3<bool>(false), origin > max_bounds.xyz, parallel));
        let miss = parallel_miss || min(exit.x,min(exit.y,exit.z)) < max(0.0,max(entry.x,max(entry.y,entry.z)));
        if miss {
            index = u32(min_bounds.w);
        } else if max_bounds.w == 0.0 {
            index += 1u;
        } else {
            let start = u32(ray_texel(index * 3u + 2u).x);
            for (var i = 0u; i < u32(max_bounds.w); i += 1u) {
                if ray_hits_triangle(origin, direction, start + i * 3u) { return 0.0; }
            }
            index = u32(min_bounds.w);
        }
    }
    return 1.0;
}

fn point_light(
    light: PointLight, world_pos: vec3<f32>, n: vec3<f32>, v: vec3<f32>,
    base_color: vec3<f32>, f0: vec3<f32>, metallic: f32, roughness: f32
) -> vec3<f32> {
    let offset = light.position_range.xyz - world_pos;
    let distance_squared = dot(offset, offset);
    let range = light.position_range.w;
    if distance_squared >= range * range { return vec3<f32>(0.0); }
    let l = offset / sqrt(max(distance_squared, 1e-8));
    let n_dot_l = dot(n, l);
    if n_dot_l <= 0.0 { return vec3<f32>(0.0); }
    let h = normalize(v + l);
    let n_dot_v = max(dot(n, v), 1e-4);
    let f = fresnel_schlick(max(dot(h, v), 0.0), f0);
    let specular = distribution_ggx(max(dot(n, h), 0.0), roughness)
        * geometry_smith(n_dot_v, n_dot_l, roughness) * f / max(4.0 * n_dot_v * n_dot_l, 1e-4);
    let diffuse = (vec3<f32>(1.0) - f) * (1.0 - metallic) * base_color / PI;
    // Inverse-square falloff windowed so it reaches exactly zero at range.
    let ratio = distance_squared / (range * range);
    let window = (1.0 - ratio * ratio) * (1.0 - ratio * ratio);
    let falloff = window / max(distance_squared, 0.01);
    return (diffuse + specular) * light.radiance.rgb * n_dot_l * falloff;
}

// Visibility of a point light through its cube shadow map.
fn point_visibility(light: PointLight, world_pos: vec3<f32>, n: vec3<f32>) -> f32 {
    if light.radiance.a < 0.5 { return 1.0; }
    let range = light.position_range.w;
    let offset = world_pos + n * 0.035 - light.position_range.xyz;
    let axis = max(abs(offset.x), max(abs(offset.y), abs(offset.z)));
    let near = 0.05;
    let depth = range / (range - near) - near * range / ((range - near) * max(axis - 0.02, near));
    let side = normalize(cross(offset, select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(offset.y) > axis * 0.9)));
    let up = normalize(cross(side, offset));
    let spread = axis * 0.005;
    let slot = i32(light.radiance.a) - 1;
    var lit = 0.0;
    for (var y = -1; y <= 1; y += 2) {
        for (var x = -1; x <= 1; x += 2) {
            let direction = offset + (side * f32(x) + up * f32(y)) * spread;
            lit += textureSampleCompareLevel(point_shadow_maps, shadow_sampler_cmp, direction, slot, depth);
        }
    }
    return lit * 0.25;
}

// Distance to the edge of the tile containing p, and a random value for it.
fn tile(p: vec2<f32>, size: vec2<f32>) -> vec3<f32> {
    let at = p / size;
    let inside = fract(at) * size;
    let edge = min(min(inside.x, size.x - inside.x), min(inside.y, size.y - inside.y));
    return vec3<f32>(edge, hash2(floor(at)), 0.0);
}

// x = height in units, y = brightness, z = change in roughness
fn surface_detail(kind: i32, p: vec2<f32>) -> vec3<f32> {
    switch kind {
        case 1: { // Bricks
            let row = floor(p.y / 0.25);
            let brick = tile(vec2<f32>(p.x + 0.3 * (row % 2.0), p.y), vec2<f32>(0.6, 0.25));
            let face = smoothstep(0.004, 0.028, brick.x);
            let grit = value_noise(p * 22.0);
            return vec3<f32>(face * 0.02 + grit * 0.003, mix(0.62, 0.82 + 0.3 * brick.y, face) * (0.92 + 0.12 * grit), 0.1);
        }
        case 2: { // Planks
            let row = floor(p.y / 0.32);
            let plank = tile(vec2<f32>(p.x + hash2(vec2<f32>(row, 3.0)) * 2.0, p.y), vec2<f32>(2.0, 0.32));
            let face = smoothstep(0.002, 0.014, plank.x);
            let grain = value_noise(vec2<f32>(p.x * 2.5, p.y * 38.0) + plank.y * 50.0);
            return vec3<f32>(face * 0.01 + grain * 0.0025, mix(0.4, 0.78 + 0.28 * plank.y, face) * (0.82 + 0.3 * grain), 0.0);
        }
        case 3: { // Tiles
            let one = tile(p, vec2<f32>(0.5, 0.5));
            let face = smoothstep(0.004, 0.018, one.x);
            return vec3<f32>(face * 0.008, mix(0.55, 0.94 + 0.1 * one.y, face), mix(0.35, -0.25, face));
        }
        case 4: { // Stone
            let rough = value_noise(p * 1.7) * 0.5 + value_noise(p * 4.1 + 5.0) * 0.3 + value_noise(p * 13.0) * 0.2;
            let crack = smoothstep(0.0, 0.05, abs(value_noise(p * 1.3 + 31.0) - 0.5));
            return vec3<f32>(rough * 0.05 * crack, (0.66 + 0.55 * rough) * mix(0.75, 1.0, crack), 0.12);
        }
        case 5: { // Metal
            let panel = tile(p, vec2<f32>(1.0, 1.0));
            let face = smoothstep(0.004, 0.012, panel.x);
            let corner = abs(fract(p) - 0.5);
            let bolt = smoothstep(0.022, 0.014, distance(corner, vec2<f32>(0.44)));
            let brushed = value_noise(vec2<f32>(p.x * 4.0, p.y * 90.0));
            return vec3<f32>(face * 0.008 + bolt * 0.008, mix(0.5, 0.93 + 0.08 * panel.y, face) * (0.95 + 0.08 * brushed), (brushed - 0.5) * 0.16);
        }
        case 6: { // Grass
            let blades = value_noise(p * vec2<f32>(34.0, 27.0)) * 0.6 + value_noise(p * 9.0) * 0.4;
            return vec3<f32>(blades * 0.018, (0.7 + 0.5 * blades) * (0.85 + 0.3 * value_noise(p * 0.6)), 0.15);
        }
        case 7: { // Checker
            let odd = (floor(p.x) + floor(p.y)) % 2.0;
            return vec3<f32>(0.0, select(0.62, 1.0, abs(odd) < 0.5), 0.0);
        }
        case 8: { // Ground, on top of a terrain's own colors
            let clumps = fractal(p * 1.3, 3);
            let grit = fractal(p * 9.0, 3);
            return vec3<f32>(grit * 0.035 + clumps * 0.05, (0.62 + 0.5 * grit) * (0.75 + 0.5 * clumps), 0.0);
        }
        default: { return vec3<f32>(0.0, 1.0, 0.0); }
    }
}

struct Detail {
    normal: vec3<f32>,
    brightness: f32,
    roughness: f32,
}

// Projects a built-in surface along the axis its face looks at.
fn built_in_surface(kind: i32, in: VertexOutput, n: vec3<f32>, footprint: f32) -> Detail {
    let facing = abs(in.local_normal / max(length(in.local_normal), 1e-6));
    var p: vec2<f32>;
    var along: vec3<f32>;
    var up: vec3<f32>;
    if facing.y >= facing.x && facing.y >= facing.z {
        p = in.local_pos.xz; along = object.model[0].xyz; up = object.model[2].xyz;
    } else if facing.x >= facing.z {
        p = in.local_pos.zy; along = object.model[2].xyz; up = object.model[1].xyz;
    } else {
        p = in.local_pos.xy; along = object.model[0].xyz; up = object.model[1].xyz;
    }
    let step = 0.004;
    let here = surface_detail(kind, p);
    // Detail finer than a pixel would shimmer.
    let clarity = 1.0 - smoothstep(0.03, 0.16, footprint);
    var slope = vec2<f32>(0.0);
    if clarity > 0.0 {
        slope = vec2<f32>(surface_detail(kind, p + vec2<f32>(step, 0.0)).x - here.x,
            surface_detail(kind, p + vec2<f32>(0.0, step)).x - here.x) / step;
    }
    let bump = clamp(slope, vec2<f32>(-1.2), vec2<f32>(1.2)) * clarity;
    var out: Detail;
    out.normal = normalize(n - normalize(along) * bump.x - normalize(up) * bump.y);
    out.brightness = mix(1.0, here.y, max(clarity, 0.25));
    out.roughness = here.z;
    return out;
}

// Tangent space from screen derivatives, so meshes need no tangents.
fn mapped_normal(n: vec3<f32>, dp1: vec3<f32>, dp2: vec3<f32>, duv1: vec2<f32>, duv2: vec2<f32>, texel: vec3<f32>) -> vec3<f32> {
    let across = cross(dp2, n);
    let along = cross(n, dp1);
    let tangent = across * duv1.x + along * duv2.x;
    let bitangent = across * duv1.y + along * duv2.y;
    let scale = inverseSqrt(max(max(dot(tangent, tangent), dot(bitangent, bitangent)), 1e-20));
    let local = texel * 2.0 - 1.0;
    return normalize(tangent * scale * local.x + bitangent * scale * local.y + n * local.z);
}

fn encode_normal(n: vec3<f32>) -> vec2<f32> {
    let p = n.xy / (abs(n.x) + abs(n.y) + abs(n.z));
    let folded = (1.0 - abs(p.yx)) * select(vec2<f32>(-1.0), vec2<f32>(1.0), p >= vec2<f32>(0.0));
    return select(folded, p, n.z >= 0.0) * 0.5 + 0.5;
}

struct FragmentOutput {
    @location(0) color: vec4<f32>,
    // For ambient occlusion and reflections; see screen.wgsl.
    @location(1) surface: vec4<f32>,
}

// Share of light from all around that a surface reflects (Karis 2014).
fn specular_share(f0: vec3<f32>, roughness: f32, n_dot_v: f32) -> vec3<f32> {
    let c0 = vec4<f32>(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let r = roughness * c0 + c1;
    let a = min(r.x * r.x, exp2(-9.28 * n_dot_v)) * r.x + r.y;
    let scale = vec2<f32>(-1.04, 1.04) * a + r.zw;
    return f0 * scale.x + scale.y;
}

struct WaterDetail {
    slope: vec2<f32>,
    foam: f32,
    shade: f32,
}

fn water_wave(p: vec2<f32>, k: vec2<f32>, phase: f32, amplitude: f32) -> vec2<f32> {
    let crest = dot(p, k) + phase;
    return k * amplitude * cos(crest + 0.24 * sin(crest));
}

fn water_surface(p: vec2<f32>, world: vec3<f32>, t: f32, footprint: f32, river: bool) -> WaterDetail {
    let coarse = 1.0 - smoothstep(0.23, 0.85, footprint);
    let fine = 1.0 - smoothstep(0.038, 0.19, footprint);
    let crosswind = sin(p.y * 0.51 + p.x * 0.31 + t * 0.56);
    let warp = p + vec2<f32>(crosswind, cos(p.x * 0.59 - t * 0.38)) * 0.43;
    var slope = water_wave(warp, vec2<f32>(1.8, 0.89), t * 1.5, 0.023) * coarse
              + water_wave(p, vec2<f32>(-1.01, 2.45), -t * 1.73, 0.016) * coarse
              + water_wave(warp, vec2<f32>(4.3, 6.6), t * 2.38, 0.0074) * fine
              + water_wave(warp, vec2<f32>(-8.7, 3.8), -t * 3.31, 0.0041) * fine;
    let shade = 0.94 + 0.09 * crosswind;
    var foam = 0.0;
    if river {
        let stream = warp * vec2<f32>(1.8, 0.58);
        let patches = value_noise(stream);
        let threads = value_noise(stream * 2.9 + vec2<f32>(1.7, t * 0.26));
        foam = smoothstep(0.58, 0.84, patches * 0.65 + threads * 0.35) * 0.47 * coarse;
    }

    for (var i = 0u; i < 8u; i += 1u) {
        let impact = scene.water_impacts[i];
        let width = impact[0].w;
        if width <= 0.0 { break; }
        let delta = world - impact[0].xyz;
        let reach = clamp(width * 0.96, 0.9, 8.0);
        if abs(delta.y) > 0.8 || dot(delta.xz, delta.xz) > reach * reach * 4.0 { continue; }
        let stream = impact[1].xy;
        let strength = impact[1].z;
        let down = dot(delta.xz, stream);
        let cross = dot(delta.xz, vec2<f32>(-stream.y, stream.x));
        // A line of falling water creates an elongated impact rather than a point.
        let radial = vec2<f32>(cross * 0.64, down - min(width * 0.15, 0.7));
        let radius = length(radial);
        let near = 1.0 - smoothstep(reach * 0.13, reach, radius);
        let level = 1.0 - smoothstep(0.25, 0.8, abs(delta.y));
        if near <= 0.0 { continue; }
        let washed = vec2<f32>(cross * 1.15, down - t * (0.55 + 0.7 * sqrt(strength)));
        let broken = value_noise(washed * 1.65 + 2.0);
        let lace = value_noise(washed * 5.1 + broken * 2.0);
        let edge = smoothstep(0.40, 0.78, broken * 0.58 + lace * 0.42);
        let phase = radius * 6.6 - t * (3.4 + sqrt(strength) * 2.6) + broken * 1.1;
        let ring = pow(0.5 + 0.5 * sin(phase), 5.0);
        let impact_weight = near * level * min(strength, 1.4);
        foam = max(foam, clamp(impact_weight * (0.25 + 0.66 * edge + 0.20 * ring) * coarse, 0.0, 0.95));
        let direction = (delta.xz - stream * min(width * 0.15, 0.7)) / max(length(delta.xz), 0.35);
        slope += direction * clamp(cos(phase) * impact_weight * coarse * 0.10, -0.13, 0.13);
    }
    return WaterDetail(slope, foam, shade);
}

@fragment
fn fs_main(in: VertexOutput) -> FragmentOutput {
    let texel_normal = textureSample(normal_map, base_color_sampler, in.uv).xyz;
    let texel_surface = textureSample(metallic_roughness_map, base_color_sampler, in.uv);
    let glow = textureSample(emissive_map, base_color_sampler, in.uv).rgb;
    let dp1 = dpdx(in.world_pos);
    let dp2 = dpdy(in.world_pos);
    let duv1 = dpdx(in.uv);
    let duv2 = dpdy(in.uv);
    var n = normalize(in.world_normal);
    let v = normalize(scene.camera_pos.xyz - in.world_pos);
    let l = normalize(-scene.light_dir.xyz);
    let h = normalize(v + l);

    if object.metallic_roughness.w > 0.5 {
        n = mapped_normal(n, dp1, dp2, duv1, duv2, texel_normal);
    }
    let kind = i32(object.metallic_roughness.z);
    var detail = Detail(n, 1.0, 0.0);
    if kind > 0 && kind < 9 {
        detail = built_in_surface(kind, in, n, max(length(dp1), length(dp2)));
        n = detail.normal;
    }
    var foam = 0.0;
    let footprint = max(length(dp1), length(dp2));
    let seconds = scene.camera_pos.w;
    if kind == 10 || kind == 11 {
        let river = kind == 11;
        let p = select(in.world_pos.xz, in.local_pos.xz, river);
        let flow = select(p, p + vec2<f32>(0.0, seconds * 1.8), river);
        let water = water_surface(flow, in.world_pos, seconds, footprint, river);
        let across = select(vec3<f32>(1.0, 0.0, 0.0), normalize(object.model[0].xyz), river);
        let along = select(vec3<f32>(0.0, 0.0, 1.0), normalize(object.model[2].xyz), river);
        n = normalize(n - across * water.slope.x - along * water.slope.y);
        foam = water.foam;
        detail.brightness = water.shade;
        detail.roughness = 0.02 + 0.32 * foam + 0.09 * smoothstep(0.06, 0.45, footprint);
    }
    if kind == 12 {
        // Vertical ribbons stretch as the water accelerates down local -Z.
        let fall = 1.0 - in.uv.y;
        let flow = vec2<f32>(in.local_pos.x, in.local_pos.z * (1.0 + 0.36 * fall) + seconds * 5.4);
        let churn = value_noise(flow * vec2<f32>(4.9, 0.58));
        let strands = flow * vec2<f32>(13.7, 1.12) + vec2<f32>(churn * 1.25, 0.0);
        let threads = value_noise(strands);
        let near = 1.0 - smoothstep(0.09, 0.6, footprint);
        let rim = 1.0 - smoothstep(0.01, 0.106, min(in.uv.x, 1.0 - in.uv.x));
        let flecks = smoothstep(0.46, 0.81, churn * 0.58 + threads * 0.42);
        foam = clamp(0.14 + 0.13 * churn + 0.56 * rim + 0.59 * flecks * near + 0.12 * fall, 0.0, 0.92);
        let swing = sin(strands.x * 1.05 + threads * 1.65);
        n = normalize(n - normalize(object.model[0].xyz) * swing * near * 0.22
                        - normalize(object.model[2].xyz) * (churn - 0.5) * 0.21 * near);
        detail.brightness = 0.80 + 0.32 * churn;
        detail.roughness = 0.10 + 0.34 * foam;
    }
    let water_kind = kind >= 10 && kind <= 12;
    let metallic = select(object.metallic_roughness.x * texel_surface.b, 0.0, water_kind);
    // Normals that vary within a pixel would sparkle, so they read as rougher.
    let turn_x = dpdx(n);
    let turn_y = dpdy(n);
    let variance = min(0.5 * (dot(turn_x, turn_x) + dot(turn_y, turn_y)), 0.35);
    let authored = clamp(object.metallic_roughness.y * texel_surface.g + detail.roughness, 0.04, 1.0);
    let roughness = min(sqrt(authored * authored + variance), 1.0);
    let base = object.base_color * textureSample(base_color_map, base_color_sampler, in.uv);
    var base_color = mix(base.rgb * detail.brightness, vec3<f32>(0.78, 0.91, 0.98), foam);
    let leafy = kind == 9;
    if kind == 8 {
        // Drier and lusher patches, tens of meters across.
        let patches = fractal(in.world_pos.xz * 0.045, 3);
        base_color *= mix(vec3<f32>(1.22, 1.04, 0.74), vec3<f32>(0.80, 0.98, 0.92), smoothstep(0.3, 0.7, patches));
    }

    let f0 = mix(vec3<f32>(select(0.04, mix(0.0204, 0.04, foam), water_kind)), base_color, metallic);

    let n_dot_v = max(dot(n, v), 1e-4);
    let n_dot_l = max(dot(n, l), 0.0);
    let n_dot_h = max(dot(n, h), 0.0);
    let h_dot_v = max(dot(h, v), 0.0);

    let d = distribution_ggx(n_dot_h, roughness);
    let g = geometry_smith(n_dot_v, n_dot_l, roughness);
    let f = fresnel_schlick(h_dot_v, f0);

    let specular = (d * g * f) / max(4.0 * n_dot_v * n_dot_l, 1e-4);

    let k_s = f;
    let k_d = (vec3<f32>(1.0) - k_s) * (1.0 - metallic);
    let diffuse = k_d * base_color / PI;

    let radiance = scene.light_color.rgb * scene.light_color.a;
    var shadow = 1.0;
    if n_dot_l > 0.0 {
        if scene.shadow_params.w > 0.0 {
            shadow = ray_visibility(in.world_pos + n * 0.0025, l, u32(scene.shadow_params.w));
        } else {
            shadow = shadow_factor(in.world_pos, normalize(in.world_normal), n_dot_l, in.clip_position.xy);
        }
    }
    var color = (diffuse + specular) * radiance * n_dot_l * shadow;
    if leafy {
        // Leaves glow when the sun is behind them.
        let through = pow(max(dot(-v, l), 0.0), 3.0) * 0.9 + 0.22 * max(dot(-n, l), 0.0);
        let behind = shadow_factor(in.world_pos, l, 1.0, in.clip_position.xy);
        color += base_color * vec3<f32>(1.05, 1.1, 0.5) / PI * radiance * through * behind;
    }

    for (var i = 0u; i < min(u32(scene.environment.z), 16u); i += 1u) {
        let light = scene.point_lights[i];
        let arriving = point_light(light, in.world_pos, n, v, base_color, f0, metallic, roughness);
        if any(arriving > vec3<f32>(0.0005)) {
            color += arriving * point_visibility(light, in.world_pos, normalize(in.world_normal));
        }
    }
    let direct = color;

    // Everything that is not a light: sky, studio, and bounced light.
    let up = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);
    let reflected = specular_share(f0, roughness, n_dot_v);
    if scene.environment.w > 0.5 {
        let irradiance = environment_light(n, 1.0);
        let mirrored = reflect(-v, n);
        // Rays into the surface's own horizon see the surface, not the sky.
        let horizon = clamp(1.0 + 1.4 * dot(mirrored, normalize(in.world_normal)), 0.0, 1.0);
        let reflection = environment_light(mirrored, roughness) * horizon * horizon;
        let ambient = irradiance * base_color * (1.0 - metallic) * (1.0 - reflected);
        color += (ambient + reflection * reflected) * scene.environment.x * 0.6;
    } else if scene.environment.x > 0.0 {
        let fresnel = fresnel_schlick(n_dot_v, f0);
        let irradiance = environment_sample(n, 4.0);
        let reflection = environment_sample(reflect(-v, n), roughness * 4.0);
        let ambient = irradiance * base_color * (1.0 - metallic) * (1.0 - fresnel) * 1.5;
        color += (ambient + reflection * fresnel) * scene.environment.x;
    } else {
        color += mix(scene.sky_horizon.rgb, scene.sky_zenith.rgb, up) * base_color * 0.22;
    }
    let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
    let ambient_share = dot(color - direct, luma) / max(dot(color, luma), 1e-4);
    let emitted = object.emissive.rgb * glow;
    let shine = dot(fresnel_schlick(n_dot_v, f0), luma) * pow(1.0 - roughness, 1.5);
    var out: FragmentOutput;
    out.surface = vec4<f32>(encode_normal(n), clamp(shine, 0.0, 1.0),
        ambient_share * dot(color, luma) / max(dot(color + emitted, luma), 1e-4));
    color += emitted;
    if scene.fog.a > 0.0 {
        let visibility = exp(-scene.fog.a * distance(scene.camera_pos.xyz, in.world_pos));
        // Fog matches the clear color, which is not exposure-scaled.
        var haze = scene.fog.rgb;
        if scene.environment.w > 0.5 && scene.environment.w < 1.5 {
            haze = haze_color(-v) * scene.environment.y;
        }
        out.color = vec4<f32>(mix(haze, color * scene.environment.y, visibility), base.a);
        out.surface = vec4<f32>(out.surface.xy, out.surface.zw * visibility);
        return out;
    }

    out.color = vec4<f32>(color * scene.environment.y, base.a);
    return out;
}
