// Soft particles: camera-facing puffs that fade where they meet geometry.

struct Screen {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var depth_map: texture_depth_2d;
@group(0) @binding(2) var surface_map: texture_2d<f32>;

struct Puff {
    @location(0) position_size: vec4<f32>,
    @location(1) color: vec4<f32>,
    // x = 0 glow, 1 fire, 2 smoke, 3 droplet; y = random seed; z = age 0..1; w = rotation
    @location(2) look: vec4<f32>,
}

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) @interpolate(flat) look: vec4<f32>,
    @location(4) @interpolate(flat) size: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, puff: Puff) -> Out {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    let toward = normalize(screen.camera_pos.xyz - puff.position_size.xyz);
    let across = normalize(cross(select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(toward.y) > 0.99), toward));
    let up = cross(toward, across);
    let world = puff.position_size.xyz + (across * corner.x + up * corner.y) * puff.position_size.w;
    var out: Out;
    out.clip = screen.view_proj * vec4<f32>(world, 1.0);
    out.uv = corner;
    out.world = world;
    out.color = puff.color;
    out.look = puff.look;
    out.size = puff.position_size.w;
    return out;
}

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let t = fract(p) * fract(p) * (3.0 - 2.0 * fract(p));
    return mix(mix(hash(cell), hash(cell + vec2<f32>(1.0, 0.0)), t.x),
        mix(hash(cell + vec2<f32>(0.0, 1.0)), hash(cell + vec2<f32>(1.0, 1.0)), t.x), t.y);
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let depth = textureLoad(depth_map, vec2<i32>(in.clip.xy), 0);
    if depth <= in.clip.z { discard; }
    var fade = 1.0;
    if depth < 1.0 {
        let uv = in.clip.xy / vec2<f32>(textureDimensions(depth_map));
        let behind = screen.inv_view_proj * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
        fade = clamp(distance(behind.xyz / behind.w, in.world) / max(in.size * 0.7, 0.02), 0.0, 1.0);
    }
    // Avoids a flash when the camera passes through one.
    fade *= clamp(distance(in.world, screen.camera_pos.xyz) / max(in.size, 0.05) - 0.4, 0.0, 1.0);
    let radius = length(in.uv);
    if radius >= 1.0 { discard; }
    if in.look.x < 0.5 {
        let glow = pow(1.0 - radius, 2.0) + smoothstep(0.35, 0.0, radius) * 1.5;
        return vec4<f32>(in.color.rgb * in.color.a * glow * fade, 0.0);
    }
    let s = sin(in.look.w);
    let c = cos(in.look.w);
    let turned = vec2<f32>(in.uv.x * c - in.uv.y * s, in.uv.x * s + in.uv.y * c);
    if in.look.x > 2.5 {
        let bead = length(turned * vec2<f32>(2.45, 1.0));
        let alpha = (1.0 - smoothstep(0.55, 0.98, bead)) * in.color.a * fade;
        return vec4<f32>(in.color.rgb * alpha * (0.74 + 0.26 * (1.0 - bead)), alpha);
    }
    let p = turned * 1.7 + in.look.y * 37.0;
    let cloud = noise(p) * 0.6 + noise(p * 2.3 + 9.0) * 0.4;
    let shape = smoothstep(0.0, 0.65, (1.0 - radius) * (0.45 + cloud));
    let alpha = in.color.a * shape * fade;
    if in.look.x < 1.5 {
        // Hot in the middle, and only slightly covering what is behind.
        let heat = mix(0.45, 1.6, shape * cloud);
        return vec4<f32>(in.color.rgb * heat * alpha, alpha * 0.25);
    }
    let shade = mix(0.62, 1.12, clamp(in.uv.y * 0.5 + 0.5, 0.0, 1.0)) * (0.8 + 0.4 * cloud);
    return vec4<f32>(in.color.rgb * shade * alpha, alpha);
}
