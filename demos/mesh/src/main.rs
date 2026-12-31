//! Studio scene for comparing textured glTF, shadows, and environment lighting.

use aurora_engine::gltf::GltfScene;
use aurora_engine::{
    run, Camera3D, Color, FrameCtx, Game, Material3D, Mesh3D, Mesh3DHandle, Renderer, Texture,
    TextureHandle,
};
use glam::{Mat4, Vec3};
use winit::keyboard::KeyCode;

#[cfg(test)]
const ASSET_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/test-cube.glb");

const STUDIO_CRATE: &[u8] = include_bytes!("../assets/studio-crate.glb");

struct MeshDemo {
    camera: Camera3D,
    ground: Option<Mesh3DHandle>,
    cube: Option<Mesh3DHandle>,
    sphere: Option<Mesh3DHandle>,
    gltf_parts: Vec<(Mesh3DHandle, Material3D, Option<TextureHandle>)>,
    environment: bool,
    exposure_stops: i32,
    orbit: bool,
    angle: f32,
    shadows: bool,
    sky: bool,
}

impl Default for MeshDemo {
    fn default() -> Self {
        Self {
            camera: Camera3D::new(1280.0, 720.0),
            ground: None,
            cube: None,
            sphere: None,
            gltf_parts: Vec::new(),
            environment: true,
            exposure_stops: 0,
            orbit: true,
            angle: 0.4,
            shadows: true,
            sky: true,
        }
    }
}

impl Game for MeshDemo {
    fn name(&self) -> &str {
        "Aurora Engine — Mesh Demo"
    }

    fn on_start(&mut self, renderer: &mut Renderer) {
        self.ground = Some(renderer.upload_mesh3d(&Mesh3D::unit_plane()));
        self.cube = Some(renderer.upload_mesh3d(&Mesh3D::cube()));
        self.sphere = Some(renderer.upload_mesh3d(&Mesh3D::uv_sphere(32, 16)));
        match GltfScene::textured_parts(STUDIO_CRATE) {
            Ok(parts) => {
                for item in parts {
                    let texture =
                        item.base_color_png
                            .as_deref()
                            .and_then(|bytes| {
                                match Texture::from_bytes(&renderer.gpu(), bytes, "Studio crate") {
                                    Ok(texture) => Some(renderer.add_texture(texture)),
                                    Err(error) => {
                                        log::warn!(
                                            "studio crate texture could not be loaded: {error}"
                                        );
                                        None
                                    }
                                }
                            });
                    let mesh = renderer.upload_mesh3d(&item.part.mesh);
                    self.gltf_parts.push((mesh, item.part.material, texture));
                }
            }
            Err(error) => log::warn!("failed to load studio-crate.glb: {error}"),
        }
        renderer.set_directional_light(
            Vec3::new(-0.5, -0.75, -0.4),
            Color::rgb(1.0, 0.84, 0.68),
            2.5,
        );
        let mut shadows = renderer.shadow_settings();
        // Keep texels fixed in scene space and use the finite stage footprint.
        shadows.extent = 6.0;
        shadows.depth_bias = 0.0010;
        renderer.set_shadow_settings(shadows);
        let mut sky = renderer.sky_settings();
        sky.zenith = [0.09, 0.17, 0.33];
        sky.horizon = [0.39, 0.47, 0.58];
        sky.sun_intensity = 0.16;
        renderer.set_sky_settings(sky);
        renderer.set_clear_color(Color::AURORA_NIGHT);
        log::info!("S shadows, K sky, I environment, brackets exposure, Space pause orbit, H shader reload");
    }

    fn on_update(&mut self, ctx: &mut FrameCtx<'_>) {
        let size = ctx.renderer.size();
        self.camera
            .set_viewport(size.width as f32, size.height as f32);

        if ctx.input.key_pressed(KeyCode::Space) {
            self.orbit = !self.orbit;
        }
        if self.orbit {
            self.angle = (self.angle + ctx.time.delta * 0.24).rem_euclid(std::f32::consts::TAU);
        }
        let radius = if size.width < size.height { 8.3 } else { 5.9 };
        self.camera.position =
            Vec3::new(self.angle.sin() * radius, 2.55, self.angle.cos() * radius);
        self.camera.target = Vec3::new(0.0, -0.15, 0.0);
        ctx.renderer.set_camera3d(&self.camera);

        if ctx.input.key_pressed(KeyCode::KeyS) {
            let mut shadows = ctx.renderer.shadow_settings();
            self.shadows = !self.shadows;
            shadows.enabled = self.shadows;
            ctx.renderer.set_shadow_settings(shadows);
        }
        if ctx.input.key_pressed(KeyCode::KeyK) {
            let mut sky = ctx.renderer.sky_settings();
            self.sky = !self.sky;
            sky.enabled = self.sky;
            ctx.renderer.set_sky_settings(sky);
        }
        if ctx.input.key_pressed(KeyCode::KeyI) {
            self.environment = !self.environment;
        }
        if ctx.input.key_pressed(KeyCode::BracketLeft) {
            self.exposure_stops = (self.exposure_stops - 1).max(-6);
        }
        if ctx.input.key_pressed(KeyCode::BracketRight) {
            self.exposure_stops = (self.exposure_stops + 1).min(6);
        }
        ctx.renderer.set_studio_lighting(
            if self.environment { 2.0 } else { 0.0 },
            (self.exposure_stops as f32 * 0.25).exp2(),
        );
        #[cfg(not(target_arch = "wasm32"))]
        if ctx.input.key_pressed(KeyCode::KeyH) {
            if ctx.renderer.shader_dir().is_none() {
                ctx.renderer.set_shader_dir(Some(std::path::PathBuf::from(
                    "crates/aurora-engine/shaders",
                )));
                log::info!("shader overrides: crates/aurora-engine/shaders — edit a .wgsl then press H again");
            }
            match ctx.renderer.reload_shaders() {
                Ok(()) => log::info!("shaders reloaded from disk"),
                Err(errors) => log::warn!("shader reload kept previous pipelines: {errors:?}"),
            }
        }

        if let Some(ground) = self.ground {
            let ground_transform = Mat4::from_translation(Vec3::new(0.0, -0.75, 0.0))
                * Mat4::from_scale(Vec3::new(12.0, 1.0, 12.0));
            ctx.renderer.queue_mesh3d(
                ground,
                ground_transform,
                Material3D {
                    base_color: Color::rgb(0.19, 0.26, 0.29),
                    metallic: 0.0,
                    roughness: 0.9,
                    emissive: Color::BLACK,
                },
            );
        }

        if let Some(cube) = self.cube {
            let transform = Mat4::from_translation(Vec3::new(-1.48, -0.17, 0.08))
                * Mat4::from_scale(Vec3::new(1.3, 1.16, 1.3));
            ctx.renderer.queue_mesh3d(
                cube,
                transform,
                Material3D {
                    base_color: Color::rgb(0.69, 0.24, 0.10),
                    metallic: 0.1,
                    roughness: 0.45,
                    emissive: Color::BLACK,
                },
            );
        }

        if let Some(sphere) = self.sphere {
            let transform = Mat4::from_translation(Vec3::new(1.43, -0.23, 0.12));
            ctx.renderer.queue_mesh3d(
                sphere,
                transform,
                Material3D {
                    base_color: Color::rgb(0.8, 0.87, 0.94),
                    metallic: 0.9,
                    roughness: 0.15,
                    emissive: Color::BLACK,
                },
            );
        }

        let gltf_transform = Mat4::from_translation(Vec3::new(0.0, 0.07, -0.72))
            * Mat4::from_rotation_y(0.42)
            * Mat4::from_scale(Vec3::splat(1.6));
        for &(handle, material, texture) in &self.gltf_parts {
            ctx.renderer
                .queue_textured_mesh3d(handle, gltf_transform, material, texture);
        }
    }

    fn agent_state(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({
            "scene": "studio",
            "environment": self.environment,
            "shadows": self.shadows,
            "sky": self.sky,
            "orbit": self.orbit,
            "exposure_quarter_stops": self.exposure_stops,
            "textured_parts": self.gltf_parts.iter().filter(|(_, _, texture)| texture.is_some()).count(),
        }))
    }
}

fn main() {
    run(MeshDemo::default());
}

/// Serializes Aurora's test cube into a minimal binary glTF 2.0 container
/// (positions, normals, UVs, indices, one PBR material).
#[cfg(test)]
fn test_cube_glb() -> Vec<u8> {
    let cube = Mesh3D::cube();
    let mut positions = Vec::with_capacity(cube.vertices.len() * 3);
    let mut normals = Vec::with_capacity(cube.vertices.len() * 3);
    let mut uvs = Vec::with_capacity(cube.vertices.len() * 2);
    for vertex in &cube.vertices {
        positions.extend_from_slice(&vertex.position.to_array());
        normals.extend_from_slice(&vertex.normal.to_array());
        uvs.extend_from_slice(&vertex.uv.to_array());
    }

    let position_bytes = f32_bytes(&positions);
    let normal_bytes = f32_bytes(&normals);
    let uv_bytes = f32_bytes(&uvs);
    let index_bytes = u32_bytes(&cube.indices);
    let position_len = position_bytes.len();
    let normal_offset = position_len;
    let normal_len = normal_bytes.len();
    let uv_offset = normal_offset + normal_len;
    let uv_len = uv_bytes.len();
    let index_offset = uv_offset + uv_len;
    let index_len = index_bytes.len();
    let mut bin = position_bytes;
    bin.extend(normal_bytes);
    bin.extend(uv_bytes);
    bin.extend(index_bytes);
    let bin_len = bin.len();

    let vertex_count = cube.vertices.len() as u32;
    let index_count = cube.indices.len() as u32;
    let json = format!(
        r#"{{
  "asset": {{"version": "2.0"}},
  "scene": 0,
  "scenes": [{{"nodes": [0]}}],
  "nodes": [{{"mesh": 0}}],
  "buffers": [{{"byteLength": {bin_len}}}],
  "bufferViews": [
    {{"buffer": 0, "byteOffset": 0, "byteLength": {position_len}}},
    {{"buffer": 0, "byteOffset": {normal_offset}, "byteLength": {normal_len}}},
    {{"buffer": 0, "byteOffset": {uv_offset}, "byteLength": {uv_len}}},
    {{"buffer": 0, "byteOffset": {index_offset}, "byteLength": {index_len}}}
  ],
  "accessors": [
    {{"bufferView": 0, "componentType": 5126, "count": {vertex_count}, "type": "VEC3",
      "min": [-0.5, -0.5, -0.5], "max": [0.5, 0.5, 0.5]}},
    {{"bufferView": 1, "componentType": 5126, "count": {vertex_count}, "type": "VEC3"}},
    {{"bufferView": 2, "componentType": 5126, "count": {vertex_count}, "type": "VEC2"}},
    {{"bufferView": 3, "componentType": 5125, "count": {index_count}, "type": "SCALAR"}}
  ],
  "meshes": [{{"primitives": [{{"attributes": {{"POSITION": 0, "NORMAL": 1,
    "TEXCOORD_0": 2}}, "indices": 3, "material": 0}}]}}],
  "materials": [{{"pbrMetallicRoughness": {{
    "baseColorFactor": [0.95, 0.76, 0.28, 1.0], "metallicFactor": 0.25,
    "roughnessFactor": 0.45}}, "emissiveFactor": [0.0, 0.0, 0.0]}}]
}}"#
    );
    pack_glb(&json, &bin)
}

#[cfg(test)]
fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

#[cfg(test)]
fn u32_bytes(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

#[cfg(test)]
fn pack_glb(json: &str, bin: &[u8]) -> Vec<u8> {
    let mut json_bytes = json.as_bytes().to_vec();
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let mut bin_bytes = bin.to_vec();
    while !bin_bytes.len().is_multiple_of(4) {
        bin_bytes.push(0);
    }
    let total = (12 + 8 + json_bytes.len() + 8 + bin_bytes.len()) as u32;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total.to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    out.extend_from_slice(&bin_bytes);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regenerates `assets/test-cube.glb` from code. Run explicitly with:
    /// `cargo test -p mesh_demo --features 3d -- --ignored export_test_cube_asset`
    #[test]
    fn studio_fixture_has_a_valid_embedded_base_color_map() {
        let parts = GltfScene::textured_parts(STUDIO_CRATE).unwrap();
        assert_eq!(parts.len(), 1);
        let image = parts[0].base_color_png.as_deref().unwrap();
        assert!(image.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(parts[0].part.mesh.indices.len(), 36);
    }

    #[test]
    #[ignore]
    fn export_test_cube_asset() {
        std::fs::write(ASSET_PATH, test_cube_glb()).expect("write test-cube.glb");
    }

    #[test]
    fn committed_test_cube_asset_is_current() {
        let committed = std::fs::read(ASSET_PATH).unwrap_or_else(|error| {
            panic!(
                "missing {ASSET_PATH} ({error}); run: cargo test -p mesh_demo --features 3d -- \
                 --ignored export_test_cube_asset"
            )
        });
        assert_eq!(committed, test_cube_glb());
    }

    #[test]
    fn committed_test_cube_asset_parses() {
        let scene = GltfScene::from_bytes(&test_cube_glb()).expect("committed test cube parses");
        assert_eq!(scene.meshes.len(), 1);
        assert_eq!(scene.meshes[0].mesh.vertices.len(), 24);
        assert_eq!(scene.meshes[0].mesh.indices.len(), 36);
        assert_eq!(scene.meshes[0].material.metallic, 0.25);
    }
}
