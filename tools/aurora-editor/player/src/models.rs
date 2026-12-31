//! Parses portable model assets and keeps one GPU upload per project asset.
use aurora_engine::{
    GltfScene, Material3D, Mesh3DHandle, Renderer, Texture, TextureHandle, TexturedGltfPart,
};
use aurora_project::{Id, Project, MAX_MODEL_BYTES};
use glam::Vec3;
use std::{collections::BTreeMap, io::Cursor, sync::Arc};

fn parse(data: &str, decode_images: bool) -> Result<Vec<TexturedGltfPart>, String> {
    if data.len() > MAX_MODEL_BYTES.div_ceil(3) * 4 {
        return Err("Model exceeds 16 MiB".into());
    }
    let bytes = base64::decode(data).map_err(|error| format!("Invalid model encoding: {error}"))?;
    if bytes.len() > MAX_MODEL_BYTES {
        return Err("Model exceeds 16 MiB".into());
    }
    let parts = GltfScene::textured_parts(&bytes).map_err(|error| error.to_string())?;
    if parts.is_empty() {
        return Err("The glTF scene contains no triangle meshes".into());
    }
    let mut checked = std::collections::HashSet::new();
    for part in &parts {
        if let Some(bytes) = &part.base_color_image {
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
                .map_err(|error| format!("Invalid base-color image: {error}"))?;
                if dimensions.0 > 4096 || dimensions.1 > 4096 {
                    return Err("Model textures support dimensions up to 4096×4096".into());
                }
            }
        }
    }
    Ok(parts)
}

pub fn validate(data: &str) -> Result<(), String> {
    parse(data, true).map(|_| ())
}

pub fn validate_project(project: &Project) -> Result<(), String> {
    for asset in &project.assets {
        validate(&asset.data).map_err(|error| format!("{}: {error}", asset.name))?;
    }
    Ok(())
}

pub struct Draw {
    pub mesh: Mesh3DHandle,
    pub material: Material3D,
    pub texture: Option<TextureHandle>,
}

pub struct Model {
    source: Arc<str>,
    pub draws: Vec<Draw>,
    textures: Vec<TextureHandle>,
    pub bounds: (Vec3, Vec3),
}

#[derive(Default)]
pub struct Models(BTreeMap<Id, Model>);

impl Models {
    pub fn get(&self, id: Id) -> Option<&Model> {
        self.0.get(&id)
    }

    pub fn sync(&mut self, project: &Project, renderer: &mut Renderer) -> Result<(), String> {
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
            let parts =
                parse(&asset.data, false).map_err(|error| format!("{}: {error}", asset.name))?;
            let mut model = Model {
                source: asset.data.clone(),
                draws: Vec::new(),
                textures: Vec::new(),
                bounds: (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            };
            let mut textures = std::collections::HashMap::new();
            // Decode every unique image before publishing handles for this asset.
            for part in &parts {
                let Some(image) = part.base_color_image.as_ref() else {
                    continue;
                };
                let key = Arc::as_ptr(image);
                if let std::collections::hash_map::Entry::Vacant(entry) = textures.entry(key) {
                    let texture = match Texture::from_bytes(&renderer.gpu(), image, &asset.name) {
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
                let texture = part
                    .base_color_image
                    .as_ref()
                    .map(|image| textures[&Arc::as_ptr(image)]);
                model.draws.push(Draw {
                    mesh,
                    material: part.part.material,
                    texture,
                });
            }
            self.0.insert(asset.id, model);
        }
        Ok(())
    }
}
