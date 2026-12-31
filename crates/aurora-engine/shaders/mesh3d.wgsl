struct PointLight {
    // xyz = world position, w = range
    position_range: vec4<f32>,
    // rgb = color multiplied by intensity
    radiance: vec4<f32>,
}

struct Scene {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir: vec4<f32>,
    // rgb = color, a = intensity
    light_color: vec4<f32>,
    // rgb = zenith color, a = sun intensity
    sky_zenith: vec4<f32>,
    // rgb = horizon color
    sky_horizon: vec4<f32>,
    // x = shadows enabled, y = depth bias, z = shadow texel size
    shadow_params: vec4<f32>,
    // x = environment intensity, y = exposure, z = point light count
    environment: vec4<f32>,
    // rgb = linear fog color, a = density
    fog: vec4<f32>,
    point_lights: array<PointLight, 16>,
}

@group(0) @binding(0)
var<uniform> scene: Scene;

struct Object {
    model: mat4x4<f32>,
    normal_model: mat4x4<f32>,
    base_color: vec4<f32>,
    emissive: vec4<f32>,
    // x = metallic, y = roughness
    metallic_roughness: vec4<f32>,
}

@group(1) @binding(0)
var<uniform> object: Object;

@group(2) @binding(0)
var shadow_map: texture_depth_2d;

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
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let world = object.model * vec4<f32>(in.position, 1.0);
    out.clip_position = scene.view_proj * world;
    out.world_pos = world.xyz;
    out.world_normal = (object.normal_model * vec4<f32>(in.normal, 0.0)).xyz;
    out.uv = in.uv;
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

fn shadow_factor(world_pos: vec3<f32>, n_dot_l: f32) -> f32 {
    if (scene.shadow_params.x < 0.5) {
        return 1.0;
    }
    let clip = scene.light_view_proj * vec4<f32>(world_pos, 1.0);
    let proj = clip.xyz / clip.w;
    if (abs(proj.x) > 1.0 || abs(proj.y) > 1.0 || proj.z < 0.0 || proj.z > 1.0) {
        return 1.0;
    }
    let uv = proj.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
    let bias = max(scene.shadow_params.y * (1.0 - n_dot_l), scene.shadow_params.y * 0.25);
    let depth_ref = proj.z - bias;
    var light = 0.0;
    for (var dy = -1; dy <= 1; dy = dy + 1) {
        for (var dx = -1; dx <= 1; dx = dx + 1) {
            let offset = vec2<f32>(f32(dx), f32(dy)) * scene.shadow_params.z;
            light += textureSampleCompareLevel(
                shadow_map,
                shadow_sampler_cmp,
                uv + offset,
                depth_ref
            );
        }
    }
    return light / 9.0;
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

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let n = normalize(in.world_normal);
    let v = normalize(scene.camera_pos.xyz - in.world_pos);
    let l = normalize(-scene.light_dir.xyz);
    let h = normalize(v + l);

    let metallic = object.metallic_roughness.x;
    let roughness = clamp(object.metallic_roughness.y, 0.04, 1.0);
    let base = object.base_color * textureSample(base_color_map, base_color_sampler, in.uv);
    let base_color = base.rgb;

    let f0 = mix(vec3<f32>(0.04), base_color, metallic);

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
            shadow = shadow_factor(in.world_pos, n_dot_l);
        }
    }
    var color = (diffuse + specular) * radiance * n_dot_l * shadow;

    // Hemispheric ambient from the sky gradient so unlit faces read as dim,
    // not pure black.
    let up = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);
    if scene.environment.x > 0.0 {
        let fresnel = fresnel_schlick(n_dot_v, f0);
        let irradiance = environment_sample(n, 4.0);
        let reflection = environment_sample(reflect(-v, n), roughness * 4.0);
        let ambient = irradiance * base_color * (1.0 - metallic) * (1.0 - fresnel) * 1.5;
        color += (ambient + reflection * fresnel) * scene.environment.x;
    } else {
        color += mix(scene.sky_horizon.rgb, scene.sky_zenith.rgb, up) * base_color * 0.22;
    }
    for (var i = 0u; i < min(u32(scene.environment.z), 16u); i += 1u) {
        color += point_light(scene.point_lights[i], in.world_pos, n, v, base_color, f0, metallic, roughness);
    }
    color += object.emissive.rgb;
    if scene.fog.a > 0.0 {
        let visibility = exp(-scene.fog.a * distance(scene.camera_pos.xyz, in.world_pos));
        // Fog matches the clear color, which is not exposure-scaled.
        return vec4<f32>(mix(scene.fog.rgb, color * scene.environment.y, visibility), base.a);
    }

    return vec4<f32>(color * scene.environment.y, base.a);
}
