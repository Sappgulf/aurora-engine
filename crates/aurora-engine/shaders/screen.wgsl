// Ambient occlusion and screen-space reflections for the 3D scene, computed
// from its depth and a small surface buffer the mesh pass writes.

struct Screen {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    // x = occlusion strength, y = occlusion radius, z = reflections enabled
    params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var depth_map: texture_depth_2d;
// rg = octahedral normal, b = reflectivity, a = share of ambient light
@group(0) @binding(2) var surface_map: texture_2d<f32>;
@group(1) @binding(0) var occlusion_map: texture_2d<f32>;
@group(1) @binding(1) var color_map: texture_2d<f32>;
@group(1) @binding(2) var color_sampler: sampler;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn size() -> vec2<f32> {
    return vec2<f32>(textureDimensions(depth_map));
}

fn depth_at(uv: vec2<f32>) -> f32 {
    let limit = vec2<i32>(textureDimensions(depth_map)) - 1;
    return textureLoad(depth_map, clamp(vec2<i32>(uv * size()), vec2<i32>(0), limit), 0);
}

fn world_at(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let world = screen.inv_view_proj * clip;
    return world.xyz / world.w;
}

fn project(world: vec3<f32>) -> vec3<f32> {
    let clip = screen.view_proj * vec4<f32>(world, 1.0);
    let ndc = clip.xyz / max(clip.w, 1e-5);
    return vec3<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5, select(-1.0, ndc.z, clip.w > 0.0));
}

fn normal_of(encoded: vec2<f32>) -> vec3<f32> {
    let p = encoded * 2.0 - 1.0;
    var n = vec3<f32>(p.x, p.y, 1.0 - abs(p.x) - abs(p.y));
    let t = max(-n.z, 0.0);
    n = vec3<f32>(n.x + select(t, -t, n.x >= 0.0), n.y + select(t, -t, n.y >= 0.0), n.z);
    return normalize(n);
}

// Evenly spread per-pixel values that a 4x4 blur removes.
fn dither(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(floor(pixel), vec2<f32>(0.06711056, 0.00583715))));
}

const SAMPLES: i32 = 12;

@fragment
fn fs_occlusion(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = at.xy / size();
    let depth = depth_at(uv);
    if depth >= 1.0 { return vec4<f32>(1.0); }
    let origin = world_at(uv, depth);
    let normal = normal_of(textureLoad(surface_map, vec2<i32>(at.xy), 0).rg);
    let away = distance(origin, screen.camera_pos.xyz);
    // Reach further on distant surfaces, where a fixed radius is subpixel.
    let radius = screen.params.y * max(1.0, away * 0.06);
    let side = normalize(cross(normal, select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(normal.y) > 0.9)));
    let other = cross(normal, side);
    let start = dither(at.xy) * 6.2831853;
    var hidden = 0.0;
    for (var i = 0; i < SAMPLES; i += 1) {
        let share = (f32(i) + 0.5) / f32(SAMPLES);
        let angle = start + f32(i) * 2.3999632;
        let height = 0.12 + 0.88 * sqrt(1.0 - share);
        let ring = sqrt(max(0.0, 1.0 - height * height));
        let direction = side * cos(angle) * ring + other * sin(angle) * ring + normal * height;
        let reach = radius * (0.12 + 0.88 * fract(share * 5.0 + 0.35 + dither(at.yx)));
        let probe = origin + normal * 0.012 * max(1.0, away * 0.1) + direction * reach;
        let seen = project(probe);
        if any(seen.xy < vec2<f32>(0.0)) || any(seen.xy > vec2<f32>(1.0)) { continue; }
        let blocker_depth = depth_at(seen.xy);
        if blocker_depth >= seen.z { continue; }
        let blocker = world_at(seen.xy, blocker_depth);
        // Something far in front only looks close on screen.
        hidden += smoothstep(1.0, 0.4, distance(blocker, origin) / (radius * 1.8));
    }
    return vec4<f32>(1.0 - hidden / f32(SAMPLES));
}

fn occlusion(pixel: vec2<i32>, away: f32) -> f32 {
    let limit = vec2<i32>(textureDimensions(depth_map)) - 1;
    var total = 0.0;
    var weights = 0.0001;
    for (var y = -2; y < 2; y += 1) {
        for (var x = -2; x < 2; x += 1) {
            let at = clamp(pixel + vec2<i32>(x, y), vec2<i32>(0), limit);
            let depth = textureLoad(depth_map, at, 0);
            let uv = (vec2<f32>(at) + 0.5) / size();
            let other = distance(world_at(uv, depth), screen.camera_pos.xyz);
            let weight = max(0.0, 1.0 - abs(other - away) / (0.04 * away + 0.05));
            total += textureLoad(occlusion_map, at, 0).r * weight;
            weights += weight;
        }
    }
    return select(1.0, total / weights, weights > 0.01);
}

fn reflection(origin: vec3<f32>, normal: vec3<f32>, away: f32, pixel: vec2<f32>) -> vec4<f32> {
    let view = normalize(origin - screen.camera_pos.xyz);
    let ray = reflect(view, normal);
    // Rays toward the camera would need the unseen side of the scene.
    let facing = smoothstep(0.55, 0.1, dot(ray, -view));
    if facing <= 0.0 { return vec4<f32>(0.0); }
    var travelled = 0.03 * max(1.0, away * 0.2);
    var step = 0.09 + away * 0.012;
    travelled += step * dither(pixel);
    var before = 0.0;
    for (var i = 0; i < 40; i += 1) {
        let point = origin + normal * 0.01 + ray * travelled;
        let seen = project(point);
        if seen.z <= 0.0 || seen.z >= 1.0 || any(seen.xy < vec2<f32>(0.0)) || any(seen.xy > vec2<f32>(1.0)) { break; }
        let depth = depth_at(seen.xy);
        if depth < seen.z {
            let gap = distance(point, screen.camera_pos.xyz) - distance(world_at(seen.xy, depth), screen.camera_pos.xyz);
            if gap < step * 2.0 + 0.12 {
                var low = before;
                var high = travelled;
                for (var k = 0; k < 5; k += 1) {
                    let middle = (low + high) * 0.5;
                    let probe = project(origin + normal * 0.01 + ray * middle);
                    if depth_at(probe.xy) < probe.z { high = middle; } else { low = middle; }
                }
                let hit = project(origin + normal * 0.01 + ray * high);
                let edge = min(min(hit.x, 1.0 - hit.x), min(hit.y, 1.0 - hit.y));
                let fade = facing * smoothstep(0.0, 0.12, edge) * smoothstep(1.0, 0.6, f32(i) / 40.0);
                return vec4<f32>(textureSampleLevel(color_map, color_sampler, hit.xy, 0.0).rgb, fade);
            }
        }
        before = travelled;
        step *= 1.09;
        travelled += step;
    }
    return vec4<f32>(0.0);
}

@fragment
fn fs_compose(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(at.xy);
    let color = textureLoad(color_map, pixel, 0);
    let depth = textureLoad(depth_map, pixel, 0);
    if depth >= 1.0 { return color; }
    let surface = textureLoad(surface_map, pixel, 0);
    let origin = world_at(at.xy / size(), depth);
    let away = distance(origin, screen.camera_pos.xyz);
    var lit = color.rgb;
    if screen.params.x > 0.0 {
        let open = pow(occlusion(pixel, away), 1.0 + screen.params.x);
        // Direct light reaches into corners, so only part of it dims.
        lit *= mix(1.0, open, clamp(screen.params.x, 0.0, 1.0) * mix(0.35, 1.0, surface.a));
    }
    if screen.params.z > 0.5 && surface.b > 0.02 {
        let mirrored = reflection(origin, normal_of(surface.rg), away, at.xy);
        lit = mix(lit, min(mirrored.rgb, vec3<f32>(12.0)), mirrored.a * surface.b);
    }
    return vec4<f32>(lit, color.a);
}
