// Fullscreen sky drawn at the start of the Mesh3D pass, before any geometry:
// gradient, sun, clouds, and stars; or a softly lit studio backdrop.

struct SkyOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> SkyOutput {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    let p = corners[vertex_index];
    var out: SkyOutput;
    out.clip = vec4<f32>(p, 1.0, 1.0);
    out.ndc = p;
    return out;
}

fn cloud_density(at: vec2<f32>, cover: f32) -> f32 {
    let shape = fractal(at, 5);
    let edge = mix(0.72, 0.36, cover);
    return smoothstep(edge, edge + 0.24, shape);
}

@fragment
fn fs_main(in: SkyOutput) -> @location(0) vec4<f32> {
    let far = scene.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let ray = normalize(far.xyz / far.w - scene.camera_pos.xyz);
    if scene.environment.w > 1.5 {
        let glow = 1.0 - length(in.ndc * vec2<f32>(0.62, 0.8) + vec2<f32>(0.0, 0.15));
        let base = scene.sky_zenith.rgb * mix(0.55, 1.75, smoothstep(-0.35, 0.95, glow));
        return vec4<f32>(base, 1.0);
    }
    var color = sky_gradient(ray, 0.0);
    // Beyond the edge of the world is haze, not a dark void.
    color = mix(haze_color(ray), color, smoothstep(-0.02, 0.10, ray.y));
    let sun_dir = to_sun();
    let sun_dot = dot(ray, sun_dir);
    let sun = scene.light_color.rgb * scene.light_color.a * scene.sky_zenith.a;
    let brightness = dot(scene.sky_zenith.rgb, vec3<f32>(0.3, 0.5, 0.2));

    if brightness < 0.06 && ray.y > 0.0 {
        let cube = ray / max(abs(ray.x), max(abs(ray.y), abs(ray.z)));
        let grid = vec2<f32>(cube.x + cube.y * 1.7, cube.z - cube.y * 1.3) * 90.0;
        let cell = floor(grid);
        let chance = hash2(cell);
        if chance > 0.93 {
            let spot = vec2<f32>(hash2(cell + 7.1), hash2(cell + 3.7)) * 0.6 + 0.2;
            let star = smoothstep(0.09, 0.0, distance(fract(grid), spot));
            color += vec3<f32>(0.8, 0.88, 1.0) * star * (chance - 0.93) * 14.0 * smoothstep(0.02, 0.3, ray.y);
        }
    }
    var clear = 1.0;
    let cover = scene.sky_horizon.a;
    if cover > 0.0 && ray.y > 0.015 {
        let at = ray.xz / (ray.y + 0.12) * 1.15 + scene.camera_pos.w * 0.004;
        let density = cloud_density(at, cover);
        if density > 0.0 {
            // Thicker toward the sun means darker on this side.
            let thick = cloud_density(at + sun_dir.xz * 0.16, cover);
            let shade = exp(-1.5 * thick * density);
            let silver = pow(max(sun_dot, 0.0), 12.0) * (1.0 - density) * 0.6;
            let lit = sun * (0.30 * shade + silver) + mix(scene.sky_zenith.rgb, scene.sky_horizon.rgb, 0.7) * 0.75;
            let amount = density * smoothstep(0.015, 0.2, ray.y) * 0.94;
            color = mix(color, lit, amount);
            clear = 1.0 - amount;
        }
    }
    let disk = smoothstep(0.99955, 0.99975, sun_dot);
    let glow = pow(max(sun_dot, 0.0), 900.0) * 0.6;
    color += sun * (disk * 9.0 + glow) * clear * clear;
    return vec4<f32>(color * scene.environment.y, 1.0);
}
