//! Parses portable model assets and keeps one GPU upload per project asset.
use aurora_engine::gltf_rig::GltfRig;
use aurora_engine::physics3d::{cast_triangle, Aabb3, BoxCollider3D, CollisionIndex3D};
use aurora_engine::physics_query::QueryFilter;
use aurora_engine::{
    GltfScene, Material3D, MaterialMaps, Mesh3D, Mesh3DHandle, Renderer, Texture, TextureHandle,
    TexturedGltfPart,
};
use aurora_project::{Id, Project, MAX_MODEL_BYTES};
use glam::Vec3;
use std::{collections::BTreeMap, io::Cursor, sync::Arc};

type Parsed = (Vec<TexturedGltfPart>, Option<GltfRig>);

fn parse(data: &str, decode_images: bool) -> Result<Parsed, String> {
    if data.len() > MAX_MODEL_BYTES.div_ceil(3) * 4 {
        return Err("Model exceeds 16 MiB".into());
    }
    let bytes = base64::decode(data).map_err(|error| format!("Invalid model encoding: {error}"))?;
    if bytes.len() > MAX_MODEL_BYTES {
        return Err("Model exceeds 16 MiB".into());
    }
    let mut parts = GltfScene::textured_parts(&bytes).map_err(|error| error.to_string())?;
    let rig = GltfRig::from_bytes(&bytes)
        .map_err(|error| error.to_string())?
        .filter(|rig| rig.part_count() == parts.len());
    if let Some(rig) = &rig {
        // Skinned vertices only make sense in a pose, so the resting one is
        // what the editor shows, picks, and measures.
        let pose = rig.pose(None, None, 1.0);
        for (at, part) in parts.iter_mut().enumerate() {
            rig.vertices(at, &pose, &mut part.part.mesh.vertices);
        }
    }
    if parts.is_empty() {
        return Err("The glTF scene contains no triangle meshes".into());
    }
    let mut checked = std::collections::HashSet::new();
    for part in &parts {
        for bytes in images(part).into_iter().flatten() {
            if checked.insert(Arc::as_ptr(bytes)) {
                let mut reader = image::ImageReader::new(Cursor::new(bytes))
                    .with_guessed_format()
                    .map_err(|error| error.to_string())?;
                let mut limits = image::Limits::default();
                limits.max_image_width = Some(4096);
                limits.max_image_height = Some(4096);
                limits.max_alloc = Some(128 * 1024 * 1024);
                reader.limits(limits);
                let dimensions = if decode_images {
                    reader.decode().map(|image| (image.width(), image.height()))
                } else {
                    reader.into_dimensions()
                }
                .map_err(|error| format!("Invalid image: {error}"))?;
                if dimensions.0 > 4096 || dimensions.1 > 4096 {
                    return Err("Model textures support dimensions up to 4096×4096".into());
                }
            }
        }
    }
    Ok((parts, rig))
}

/// Base color, normal, metallic-roughness and emissive maps.
fn images(part: &TexturedGltfPart) -> [Option<&Arc<[u8]>>; 4] {
    [
        part.base_color_image.as_ref(),
        part.normal_image.as_ref(),
        part.metallic_roughness_image.as_ref(),
        part.emissive_image.as_ref(),
    ]
}

/// Checks a model and returns the names of its animations.
pub fn validate(data: &str) -> Result<Vec<String>, String> {
    let (_, rig) = parse(data, true)?;
    Ok(rig.map_or_else(Vec::new, |rig| {
        rig.clips.iter().map(|clip| clip.name.clone()).collect()
    }))
}

/// Checks the container only: decoding whole tracks here would stall the view.
pub fn validate_sound(data: &str) -> Result<(), String> {
    let bytes = base64::decode(data).map_err(|error| format!("Invalid sound encoding: {error}"))?;
    if bytes.len() > aurora_project::MAX_SOUND_BYTES {
        return Err("Sound files can be up to 8 MiB".into());
    }
    let known = bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE")
        || bytes.starts_with(b"OggS")
        || bytes.starts_with(b"fLaC")
        || bytes.starts_with(b"ID3")
        || matches!(bytes[..], [0xFF, second, ..] if second & 0xE0 == 0xE0);
    if known {
        Ok(())
    } else {
        Err("Use a WAV, MP3, OGG, or FLAC file".into())
    }
}

pub fn validate_project(project: &Project) -> Result<(), String> {
    for asset in &project.assets {
        validate(&asset.data).map_err(|error| format!("{}: {error}", asset.name))?;
    }
    for sound in &project.sounds {
        validate_sound(&sound.data).map_err(|error| format!("{}: {error}", sound.name))?;
    }
    Ok(())
}

pub struct Draw {
    pub mesh: Mesh3DHandle,
    pub material: Material3D,
    pub maps: MaterialMaps,
}

// Built once per shared authored asset, not per placed instance or frame.
// Small bounded triangle groups avoid allocating a BVH leaf for every face.
const PICK_GROUP: usize = 8;
#[derive(Default)]
pub struct Picker {
    triangles: Vec<[Vec3; 3]>,
    index: CollisionIndex3D,
}

impl Picker {
    fn append(&mut self, mesh: &aurora_engine::Mesh3D) {
        self.triangles
            .extend(mesh.indices.chunks_exact(3).map(|triangle| {
                [
                    mesh.vertices[triangle[0] as usize].position,
                    mesh.vertices[triangle[1] as usize].position,
                    mesh.vertices[triangle[2] as usize].position,
                ]
            }));
    }
    fn build(&mut self) -> Result<(), String> {
        let mut boxes = Vec::with_capacity(self.triangles.len().div_ceil(PICK_GROUP));
        for (id, group) in self.triangles.chunks(PICK_GROUP).enumerate() {
            let mut min = Vec3::splat(f32::INFINITY);
            let mut max = Vec3::splat(f32::NEG_INFINITY);
            for &vertex in group.iter().flatten() {
                min = min.min(vertex);
                max = max.max(vertex);
            }
            boxes.push(BoxCollider3D {
                id: id as u64,
                bounds: Aabb3::new(min, max),
                layers: 1,
                sensor: false,
            });
        }
        self.index = CollisionIndex3D::build(boxes).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn hit(&self, origin: Vec3, displacement: Vec3) -> Option<f64> {
        let mut closest = None;
        for candidate in self
            .index
            .segment_candidates(origin, displacement, QueryFilter::default())
            .result
        {
            if closest.is_some_and(|fraction| candidate.fraction > fraction) {
                break;
            }
            let offset = candidate.id as usize * PICK_GROUP;
            for &triangle in
                &self.triangles[offset..(offset + PICK_GROUP).min(self.triangles.len())]
            {
                if let Some(hit) = cast_triangle(origin, displacement, triangle) {
                    if closest.is_none_or(|fraction| hit.fraction < fraction) {
                        closest = Some(hit.fraction);
                    }
                }
            }
        }
        closest
    }
}

pub struct Model {
    pub source: Arc<str>,
    pub draws: Vec<Draw>,
    textures: Vec<TextureHandle>,
    pub bounds: (Vec3, Vec3),
    pub picker: Picker,
    pub rig: Option<GltfRig>,
    /// Resting geometry of each part, kept only for models that move.
    pub parts: Vec<Mesh3D>,
}

#[derive(Default)]
pub struct Models(BTreeMap<Id, Model>);

impl Models {
    pub fn get(&self, id: Id) -> Option<&Model> {
        self.0.get(&id)
    }

    pub fn triangles(&self, id: Id) -> Option<&[[Vec3; 3]]> {
        self.0
            .get(&id)
            .map(|model| model.picker.triangles.as_slice())
    }

    pub fn sync(
        &mut self,
        project: &Project,
        renderer: &mut Renderer,
        authoring: bool,
    ) -> Result<(), String> {
        self.0.retain(|id, model| {
            let retained = project
                .assets
                .iter()
                .any(|asset| asset.id == *id && Arc::ptr_eq(&asset.data, &model.source));
            if !retained {
                for draw in &model.draws {
                    renderer.release_mesh3d(draw.mesh);
                }
                for &texture in &model.textures {
                    renderer.release_texture(texture);
                }
            }
            retained
        });
        for asset in &project.assets {
            if self.0.contains_key(&asset.id) {
                continue;
            }
            let (parts, rig) =
                parse(&asset.data, false).map_err(|error| format!("{}: {error}", asset.name))?;
            let mut model = Model {
                source: asset.data.clone(),
                draws: Vec::new(),
                textures: Vec::new(),
                bounds: (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
                picker: Picker::default(),
                parts: Vec::new(),
                rig: rig.filter(|rig| !rig.clips.is_empty()),
            };
            for part in &parts {
                model.picker.append(&part.part.mesh);
            }
            if authoring {
                model.picker.build()?;
            }
            let mut textures = std::collections::HashMap::new();
            // Decode every unique image before publishing handles for this asset.
            for part in &parts {
                for (at, image) in images(part).into_iter().enumerate() {
                    let Some(image) = image else { continue };
                    // Normals and roughness are data, not color.
                    let data = at == 1 || at == 2;
                    let key = (Arc::as_ptr(image), data);
                    let std::collections::hash_map::Entry::Vacant(entry) = textures.entry(key)
                    else {
                        continue;
                    };
                    let texture = if data {
                        Texture::from_bytes_data(&renderer.gpu(), image, &asset.name)
                    } else {
                        Texture::from_bytes_mipmapped(&renderer.gpu(), image, &asset.name)
                    };
                    let texture = match texture {
                        Ok(texture) => texture,
                        Err(error) => {
                            for handle in model.textures {
                                renderer.release_texture(handle);
                            }
                            return Err(format!("{}: {error}", asset.name));
                        }
                    };
                    let handle = renderer.add_texture(texture);
                    model.textures.push(handle);
                    entry.insert(handle);
                }
            }
            for part in parts {
                let mesh = renderer.upload_mesh3d(&part.part.mesh);
                for vertex in &part.part.mesh.vertices {
                    model.bounds.0 = model.bounds.0.min(vertex.position);
                    model.bounds.1 = model.bounds.1.max(vertex.position);
                }
                let [base_color, normal, metallic_roughness, emissive] = images(&part);
                let find = |image: Option<&Arc<[u8]>>, data| {
                    image.map(|image| textures[&(Arc::as_ptr(image), data)])
                };
                let maps = MaterialMaps {
                    base_color: find(base_color, false),
                    normal: find(normal, true),
                    metallic_roughness: find(metallic_roughness, true),
                    emissive: find(emissive, false),
                };
                model.draws.push(Draw {
                    mesh,
                    material: part.part.material,
                    maps,
                });
                if model.rig.is_some() {
                    model.parts.push(part.part.mesh);
                }
            }
            self.0.insert(asset.id, model);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_uses_selected_rig_without_editing_or_carrying_into_play() {
        use aurora_engine::Game;
        use serde_json::json;
        let mut player = crate::Player::new(Project::blank(), true);
        player.command("playground", &json!(null)).unwrap();
        player.editor.select(Some(4)).unwrap();
        let asset = &player.editor.project().assets[0];
        // Exercise the real rig and command bridge without allocating GPU handles.
        let (parts, rig) = parse(&asset.data, false).unwrap();
        player.models.0.insert(
            asset.id,
            Model {
                source: asset.data.clone(),
                draws: vec![],
                textures: vec![],
                bounds: (Vec3::ZERO, Vec3::ZERO),
                picker: Picker::default(),
                parts: parts.into_iter().map(|p| p.part.mesh).collect(),
                rig,
            },
        );
        let revision = player.editor.revision();
        let clips = player.agent_state().unwrap()["clips"].clone();
        assert_eq!(clips[2][0], "Run");
        for bad in [json!([5, 2, 0]), json!([4, 99, 0]), json!([4, 2, -1])] {
            assert!(player.command("clip_preview", &bad).is_err());
            assert!(player.clip_preview.is_none());
        }
        player.command("clip_preview", &json!([4, 2, 9])).unwrap();
        assert_eq!(
            player.agent_state().unwrap()["clip_preview"][2],
            clips[2][1]
        );
        player.command("clip_preview", &json!(null)).unwrap();
        assert!(player.clip_preview.is_none());
        player.command("clip_preview", &json!([4, 1, 0.3])).unwrap();
        assert_eq!(player.editor.revision(), revision);
        player.command("play", &json!(true)).unwrap();
        assert!(player.clip_preview.is_none());
        assert!(player.command("clip_preview", &json!([4, 2, 0])).is_err());
    }

    #[test]
    fn imported_picker_rejects_empty_bounds_and_selects_nearest_actual_face() {
        let mut picker = Picker {
            triangles: vec![
                [Vec3::ZERO, Vec3::X, Vec3::Y],
                [Vec3::Z * 2., Vec3::X + Vec3::Z * 2., Vec3::Y + Vec3::Z * 2.],
            ],
            ..Picker::default()
        };
        picker.build().unwrap();
        assert_eq!(
            picker.hit(Vec3::new(0.9, 0.9, 3.0), Vec3::NEG_Z * 4.0),
            None
        );
        assert_eq!(
            picker.hit(Vec3::new(0.2, 0.2, 3.0), Vec3::NEG_Z * 4.0),
            Some(0.25)
        );
    }
}
