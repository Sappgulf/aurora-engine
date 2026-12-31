//! Versioned scene authoring documents shared by Aurora's editor and player.

mod editor;

pub use editor::{Command, Editor};

use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub const VERSION: u32 = 2;
pub const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_MODEL_BYTES: usize = 16 * 1024 * 1024;
const MAX_ENTITIES: usize = 512;
const MAX_COLLECTIONS: usize = 32;
pub type Id = u32;

fn full_resolution() -> f32 {
    1.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub startup: Id,
    pub next_id: Id,
    pub scenes: Vec<Scene>,
    pub prefabs: Vec<Prefab>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assets: Vec<ModelAsset>,
    #[serde(default)]
    pub ray_traced_shadows: bool,
    /// Optional spatial edge smoothing. Existing version-2 files retain their
    /// original rendering when the field is absent.
    #[serde(default)]
    pub spatial_antialiasing: bool,
    #[serde(default = "full_resolution")]
    pub render_scale: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub id: Id,
    pub name: String,
    pub entities: Vec<Entity>,
}

pub type Prefab = Scene;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelAsset {
    pub id: Id,
    pub name: String,
    /// Base64 GLB or self-contained glTF. Arc keeps undo snapshots shallow.
    pub data: Arc<str>,
}

#[derive(Clone, Copy, Debug)]
pub struct Evaluated<'a> {
    /// Selecting a rendered prefab member selects its scene instance.
    pub owner: Id,
    pub item: &'a Entity,
    pub matrix: Mat4,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    pub id: Id,
    pub name: String,
    pub parent: Option<Id>,
    pub transform: Transform,
    pub components: Components,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefab: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transform {
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            rotation: [0.0; 3],
            scale: [1.0; 3],
        }
    }
}

impl Transform {
    pub fn matrix(self) -> Mat4 {
        let [x, y, z] = self.rotation.map(f32::to_radians);
        Mat4::from_scale_rotation_translation(
            self.scale.into(),
            Quat::from_euler(EulerRot::XYZ, x, y, z),
            self.position.into(),
        )
    }

    pub fn validate(self) -> Result<(), String> {
        if !self
            .position
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 10_000.0)
            || !self
                .rotation
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 36_000.0)
            || !self.scale.iter().all(|v| (0.01..=1000.0).contains(v))
        {
            return Err("Transform is out of range".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Components {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mesh: Option<Mesh>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<Light>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spin: Option<Spin>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Cube,
    Sphere,
    Plane,
    Cylinder,
    Pylon,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mesh {
    pub shape: Shape,
    /// sRGB channel values in 0..=1.
    pub color: [f32; 3],
    pub roughness: f32,
    pub metallic: f32,
    pub emission: f32,
}

impl Default for Mesh {
    fn default() -> Self {
        Self {
            shape: Shape::Cube,
            color: [0.49, 0.66, 0.77],
            roughness: 0.62,
            metallic: 0.1,
            emission: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    pub color: [f32; 3],
    pub intensity: f32,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            color: [1.0, 0.88, 0.74],
            intensity: 3.3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub fov: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { fov: 50.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spin {
    pub degrees_per_second: f32,
}

impl Default for Spin {
    fn default() -> Self {
        Self {
            degrees_per_second: 32.0,
        }
    }
}

impl Entity {
    pub fn new(id: Id, name: String) -> Self {
        Self {
            id,
            name,
            parent: None,
            transform: Transform::default(),
            components: Components::default(),
            prefab: None,
        }
    }
}

impl Project {
    pub fn parse(source: &str) -> Result<Self, String> {
        if source.len() > MAX_FILE_BYTES {
            return Err("Project exceeds 32 MiB".to_owned());
        }
        let mut project: Self = serde_json::from_str(source).map_err(|error| error.to_string())?;
        if project.version == 1 {
            // Older prefab instances were independent copies; their ownership
            // cannot be inferred, so preserve their authored data as-is.
            project.version = VERSION;
        }
        project.validate()?;
        Ok(project)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != VERSION {
            return Err(format!("Unsupported project version {}", self.version));
        }
        valid_name(&self.name)?;
        if !(0.5..=1.0).contains(&self.render_scale) {
            return Err("Render scale must be between 50% and 100%".into());
        }
        if self.scenes.is_empty()
            || self.scenes.len() > MAX_COLLECTIONS
            || self.prefabs.len() > MAX_COLLECTIONS
        {
            return Err("Project supports 1–32 scenes and up to 32 prefabs".to_owned());
        }
        if self.scene(self.startup).is_none() {
            return Err("Startup scene is missing".to_owned());
        }
        let mut ids = BTreeSet::new();
        let mut asset_bytes = 0;
        if self.assets.len() > MAX_COLLECTIONS {
            return Err("Project supports up to 32 model assets".to_owned());
        }
        for asset in &self.assets {
            claim_id(&mut ids, asset.id)?;
            valid_name(&asset.name)?;
            if asset.data.is_empty() || asset.data.len() > MAX_MODEL_BYTES.div_ceil(3) * 4 {
                return Err("Model asset must contain up to 16 MiB of glTF data".to_owned());
            }
            asset_bytes += asset.data.len();
        }
        if asset_bytes > 27 * 1024 * 1024 {
            return Err("Imported assets exceed the project payload budget".to_owned());
        }
        for scene in &self.scenes {
            claim_id(&mut ids, scene.id)?;
            valid_name(&scene.name)?;
            validate_entities(&scene.entities, &mut ids)?;
            let mut expanded = scene.entities.len();
            for entity in &scene.entities {
                self.validate_asset_reference(entity)?;
                if let Some(id) = entity.prefab {
                    let prefab = self
                        .prefab(id)
                        .ok_or_else(|| format!("Missing prefab {id}"))?;
                    expanded += prefab.entities.len();
                }
            }
            if expanded > 8 * MAX_ENTITIES {
                return Err("Expanded scene exceeds 4096 objects".into());
            }
        }
        for prefab in &self.prefabs {
            claim_id(&mut ids, prefab.id)?;
            valid_name(&prefab.name)?;
            validate_entities(&prefab.entities, &mut ids)?;
            for entity in &prefab.entities {
                self.validate_asset_reference(entity)?;
                if entity.prefab.is_some() {
                    return Err("Nested linked prefabs are not supported".into());
                }
            }
            if prefab
                .entities
                .iter()
                .filter(|entity| entity.parent.is_none())
                .count()
                != 1
            {
                return Err("A prefab must have exactly one root".to_owned());
            }
        }
        if ids.last().is_some_and(|id| self.next_id <= *id) {
            return Err("Project ID counter is behind an existing ID".to_owned());
        }
        Ok(())
    }

    pub fn scene(&self, id: Id) -> Option<&Scene> {
        self.scenes.iter().find(|scene| scene.id == id)
    }

    pub fn prefab(&self, id: Id) -> Option<&Prefab> {
        self.prefabs.iter().find(|prefab| prefab.id == id)
    }

    fn validate_asset_reference(&self, entity: &Entity) -> Result<(), String> {
        if let Some(id) = entity.components.model {
            if !self.assets.iter().any(|asset| asset.id == id) {
                return Err(format!("Missing model asset {id}"));
            }
        }
        Ok(())
    }

    /// Evaluate source transforms once per prefab, then compose each placement.
    pub fn evaluate<'a>(
        &'a self,
        scene: &'a Scene,
        world: &BTreeMap<Id, Mat4>,
        seconds: f32,
    ) -> Vec<Evaluated<'a>> {
        let mut templates = BTreeMap::new();
        let mut output = Vec::with_capacity(scene.entities.len());
        for item in &scene.entities {
            let matrix = world[&item.id];
            output.push(Evaluated {
                owner: item.id,
                item,
                matrix,
            });
            if let Some(prefab) = item.prefab.and_then(|id| self.prefab(id)) {
                let source = templates
                    .entry(prefab.id)
                    .or_insert_with(|| prefab.world_transforms(seconds, None));
                output.extend(prefab.entities.iter().map(|part| Evaluated {
                    owner: item.id,
                    item: part,
                    matrix: matrix * source[&part.id],
                }));
            }
        }
        output
    }

    pub fn blank() -> Self {
        Self {
            version: VERSION,
            name: "Untitled project".to_owned(),
            startup: 1,
            next_id: 2,
            scenes: vec![Scene {
                id: 1,
                name: "Main".to_owned(),
                entities: Vec::new(),
            }],
            prefabs: Vec::new(),
            assets: Vec::new(),
            ray_traced_shadows: false,
            spatial_antialiasing: false,
            render_scale: 1.0,
        }
    }

    fn allocate(&mut self) -> Result<Id, String> {
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or("No project IDs remain")?;
        Ok(id)
    }
}

impl Scene {
    pub fn entity(&self, id: Id) -> Option<&Entity> {
        self.entities.iter().find(|entity| entity.id == id)
    }

    /// Parent-first evaluated transforms using versioned authoring IDs.
    /// The optional override previews one local edit without mutating the document.
    pub fn world_transforms(
        &self,
        seconds: f32,
        preview: Option<(Id, Transform)>,
    ) -> BTreeMap<Id, Mat4> {
        let by_id: BTreeMap<_, _> = self.entities.iter().map(|item| (item.id, item)).collect();
        let mut world = BTreeMap::new();
        let mut chain = Vec::new();
        for entity in &self.entities {
            let mut cursor = Some(entity.id);
            while let Some(id) = cursor {
                if world.contains_key(&id) || chain.len() >= MAX_ENTITIES {
                    break;
                }
                let Some(parent) = by_id.get(&id) else { break };
                chain.push(id);
                cursor = parent.parent;
            }
            let mut matrix = cursor
                .and_then(|id| world.get(&id))
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            while let Some(id) = chain.pop() {
                let entity = by_id[&id];
                let mut transform = preview
                    .filter(|(selected, _)| *selected == id)
                    .map_or(entity.transform, |(_, local)| local);
                if let Some(spin) = entity.components.spin {
                    transform.rotation[1] += (spin.degrees_per_second * seconds).rem_euclid(360.0);
                }
                matrix *= transform.matrix();
                world.insert(id, matrix);
            }
        }
        world
    }

    pub fn subtree_ids(&self, root: Id) -> BTreeSet<Id> {
        let mut ids = BTreeSet::from([root]);
        loop {
            let before = ids.len();
            for entity in &self.entities {
                if entity.parent.is_some_and(|parent| ids.contains(&parent)) {
                    ids.insert(entity.id);
                }
            }
            if before == ids.len() {
                return ids;
            }
        }
    }
}

fn claim_id(ids: &mut BTreeSet<Id>, id: Id) -> Result<(), String> {
    if id == 0 || !ids.insert(id) {
        return Err(format!("Invalid or duplicate ID {id}"));
    }
    Ok(())
}

fn valid_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err("Names must contain 1–80 printable characters".to_owned());
    }
    Ok(())
}

fn validate_entities(entities: &[Entity], claimed: &mut BTreeSet<Id>) -> Result<(), String> {
    if entities.len() > MAX_ENTITIES {
        return Err(format!(
            "A scene or prefab supports up to {MAX_ENTITIES} objects"
        ));
    }
    let parents: BTreeMap<_, _> = entities.iter().map(|item| (item.id, item.parent)).collect();
    for entity in entities {
        claim_id(claimed, entity.id)?;
        valid_name(&entity.name)?;
        entity
            .transform
            .validate()
            .map_err(|error| format!("{}: {error}", entity.name))?;
        let mut cursor = entity.parent;
        let mut depth = 0;
        while let Some(parent) = cursor {
            depth += 1;
            if entity.id == parent || depth > 12 {
                return Err(format!(
                    "{}: hierarchy is cyclic or deeper than 12 parents",
                    entity.name
                ));
            }
            cursor = *parents
                .get(&parent)
                .ok_or_else(|| format!("Missing parent {parent}"))?;
        }
        validate_components(&entity.components)
            .map_err(|error| format!("{}: {error}", entity.name))?;
    }
    // Bound composed transforms too. Even individually finite transforms can
    // produce unusable world coordinates when nested.
    let world = Scene {
        id: 0,
        name: String::new(),
        entities: entities.to_vec(),
    }
    .world_transforms(0.0, None);
    for matrix in world.values() {
        if !matrix.is_finite()
            || matrix.x_axis.truncate().length() <= 1e-6
            || matrix.y_axis.truncate().length() <= 1e-6
            || matrix.z_axis.truncate().length() <= 1e-6
            || matrix.w_axis.truncate().abs().max_element() > 100_000.0
            || matrix.to_cols_array().iter().any(|v| v.abs() > 100_000.0)
        {
            return Err("Hierarchy produces an out-of-range world transform".to_owned());
        }
    }
    Ok(())
}

fn validate_components(components: &Components) -> Result<(), String> {
    let color =
        |rgb: [f32; 3]| Vec3::from(rgb).is_finite() && rgb.iter().all(|v| (0.0..=1.0).contains(v));
    let invalid_mesh = components.mesh.is_some_and(|mesh| {
        !color(mesh.color)
            || !(0.04..=1.0).contains(&mesh.roughness)
            || !(0.0..=1.0).contains(&mesh.metallic)
            || !(0.0..=8.0).contains(&mesh.emission)
    });
    if invalid_mesh {
        return Err("Mesh material is out of range".to_owned());
    }
    if components
        .light
        .is_some_and(|light| !color(light.color) || !(0.0..=12.0).contains(&light.intensity))
    {
        return Err("Light is out of range".to_owned());
    }
    if components
        .camera
        .is_some_and(|camera| !(15.0..=100.0).contains(&camera.fov))
    {
        return Err("Camera field of view must be 15–100 degrees".to_owned());
    }
    if components
        .spin
        .is_some_and(|spin| !(-720.0..=720.0).contains(&spin.degrees_per_second))
    {
        return Err("Spin speed must be -720 to 720 degrees per second".to_owned());
    }
    Ok(())
}
