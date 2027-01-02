use super::*;
use std::collections::VecDeque;

const HISTORY_LIMIT: usize = 80;
/// One undo step may contain at most this many commands.
const BATCH_LIMIT: usize = 512;
// Snapshot transforms are cheap; large reimports must not pin 80 old model payloads.
const HISTORY_ASSET_BUDGET: usize = 96 * 1024 * 1024;

/// A new object with its descendants, for creating whole structures at once.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSpec {
    pub name: String,
    #[serde(default)]
    pub transform: Transform,
    #[serde(default)]
    pub components: Components,
    #[serde(default)]
    pub prefab: Option<Id>,
    #[serde(default)]
    pub children: Vec<NodeSpec>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    NameProject {
        name: String,
    },
    AddScene {
        name: String,
    },
    RenameScene {
        name: String,
    },
    RemoveScene,
    SetStartup,
    SetRenderScale {
        scale: f32,
    },
    SetRayTracedShadows {
        enabled: bool,
    },
    SetAdaptiveDetail {
        enabled: bool,
    },
    SetSpatialAntialiasing {
        enabled: bool,
    },
    RemoveModel {
        asset: Id,
    },
    RemoveSound {
        sound: Id,
    },
    /// Shape or paint a terrain. All strokes are one undo step.
    Sculpt {
        id: Id,
        strokes: Vec<Stroke>,
    },
    AddModel {
        asset: Id,
    },
    DetachPrefab {
        id: Id,
    },
    Add {
        name: String,
        parent: Option<Id>,
        shape: Option<Shape>,
    },
    /// Create object trees under one parent. The first root is selected.
    AddTree {
        parent: Option<Id>,
        nodes: Vec<NodeSpec>,
    },
    /// `None` restores the neutral studio look.
    SetEnvironment {
        environment: Option<Environment>,
    },
    /// A timed intro on an authored playable scene; None disables it.
    SetIntro {
        seconds: Option<f32>,
    },
    Rename {
        id: Id,
        name: String,
    },
    Reparent {
        id: Id,
        parent: Option<Id>,
    },
    SetTransform {
        id: Id,
        transform: Transform,
    },
    SetComponents {
        id: Id,
        components: Box<Components>,
    },
    Remove {
        id: Id,
    },
    /// Duplicate an authored subtree in place, with independent node IDs but
    /// shared model and linked-prefab references.
    Duplicate {
        id: Id,
    },
    /// Place copies at absolute positions in the source parent's coordinate system.
    Pattern {
        id: Id,
        positions: Vec<[f32; 3]>,
    },
    SavePrefab {
        id: Id,
        name: String,
    },
    SpawnPrefab {
        prefab: Id,
        parent: Option<Id>,
        #[serde(default)]
        offset: [f32; 3],
    },
    RemovePrefab {
        prefab: Id,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    project: Project,
    scene: Id,
    selected: Option<Id>,
}

/// Transactional authoring state. Rejected commands leave both document and
/// history untouched. A gizmo can preview transient poses and commit one edit.
pub struct Editor {
    current: Snapshot,
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    revision: u64,
}

impl Editor {
    pub fn new(project: Project) -> Result<Self, String> {
        project.validate()?;
        Ok(Self {
            current: Snapshot {
                scene: project.startup,
                project,
                selected: None,
            },
            undo: VecDeque::new(),
            redo: Vec::new(),
            revision: 0,
        })
    }

    pub fn project(&self) -> &Project {
        &self.current.project
    }
    pub fn scene(&self) -> &Scene {
        self.project()
            .scene(self.current.scene)
            .or_else(|| self.project().prefab(self.current.scene))
            .expect("valid scene or prefab")
    }
    pub fn selected(&self) -> Option<Id> {
        self.current.selected
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn open(&mut self, project: Project) -> Result<(), String> {
        let revision = self.revision.wrapping_add(1);
        *self = Self::new(project)?;
        self.revision = revision;
        Ok(())
    }

    pub fn switch_scene(&mut self, id: Id) -> Result<(), String> {
        self.project().scene(id).ok_or("Scene not found")?;
        self.current.scene = id;
        self.current.selected = None;
        Ok(())
    }

    pub fn edit_prefab(&mut self, id: Id) -> Result<(), String> {
        self.project().prefab(id).ok_or("Prefab not found")?;
        self.current.scene = id;
        self.current.selected = self
            .scene()
            .entities
            .iter()
            .find(|item| item.parent.is_none())
            .map(|item| item.id);
        Ok(())
    }

    /// Adds a model and places it. `components` join it on the new object.
    pub fn import_model(
        &mut self,
        name: String,
        data: Arc<str>,
        components: Components,
    ) -> Result<(), String> {
        self.import_model_at(name, data, components, Transform::default())
    }

    /// Imports and positions a model in one undoable transaction.
    pub fn import_model_at(
        &mut self,
        name: String,
        data: Arc<str>,
        components: Components,
        transform: Transform,
    ) -> Result<(), String> {
        transform.validate()?;
        let mut candidate = self.current.clone();
        let id = candidate.project.allocate()?;
        candidate.project.assets.push(ModelAsset { id, name, data });
        candidate.edit(Command::AddModel { asset: id })?;
        if let Some(placed) = candidate.selected {
            let entity = candidate.entity_mut(placed)?;
            entity.transform = transform;
            entity.components = Components {
                model: Some(id),
                ..components
            };
        }
        self.apply_snapshot(candidate)
    }

    /// Applies commands as part of the latest undo step.
    pub fn amend(&mut self, commands: Vec<Command>) -> Result<(), String> {
        let mut candidate = self.current.clone();
        for command in commands {
            candidate.edit(command)?;
        }
        candidate.project.validate()?;
        self.current = candidate;
        self.changed();
        Ok(())
    }

    /// Adds a sound file and lets the selected object play it, when there is one.
    pub fn import_sound(&mut self, name: String, data: Arc<str>) -> Result<(), String> {
        let mut candidate = self.current.clone();
        let id = candidate.project.allocate()?;
        candidate.project.sounds.push(ModelAsset { id, name, data });
        self.apply_snapshot(candidate)
    }

    /// Update model content without creating entities, altering references, or moving selection.
    /// The player validates the portable glTF before passing the bytes into this transaction.
    pub fn reimport_model(&mut self, id: Id, data: Arc<str>) -> Result<(), String> {
        let mut candidate = self.current.clone();
        let asset = candidate
            .project
            .assets
            .iter_mut()
            .find(|a| a.id == id)
            .ok_or("Model not found")?;
        asset.data = data;
        self.apply_snapshot(candidate)
    }

    /// Open an exact asset usage atomically, including a node inside a prefab source.
    pub fn reveal(&mut self, scene: Id, entity: Id) -> Result<(), String> {
        self.project()
            .scene(scene)
            .or_else(|| self.project().prefab(scene))
            .and_then(|s| s.entity(entity))
            .ok_or("Object no longer exists in this scene or prefab")?;
        self.current.scene = scene;
        self.current.selected = Some(entity);
        Ok(())
    }

    pub fn select(&mut self, id: Option<Id>) -> Result<(), String> {
        if id.is_some_and(|id| self.scene().entity(id).is_none()) {
            return Err("Object not found".to_owned());
        }
        self.current.selected = id;
        Ok(())
    }

    pub fn apply(&mut self, command: Command) -> Result<(), String> {
        let mut candidate = self.current.clone();
        candidate.edit(command)?;
        self.apply_snapshot(candidate)
    }

    /// Apply several commands as one undo step, or none of them.
    pub fn apply_batch(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if commands.is_empty() || commands.len() > BATCH_LIMIT {
            return Err(format!("A batch needs 1–{BATCH_LIMIT} commands"));
        }
        let mut candidate = self.current.clone();
        for (index, command) in commands.into_iter().enumerate() {
            candidate
                .edit(command)
                .map_err(|error| format!("Command {}: {error}", index + 1))?;
        }
        self.apply_snapshot(candidate)
    }

    fn apply_snapshot(&mut self, candidate: Snapshot) -> Result<(), String> {
        candidate.project.validate()?;
        if candidate != self.current {
            let previous = std::mem::replace(&mut self.current, candidate);
            self.push_undo(previous);
            self.redo.clear();
            self.changed();
        }
        Ok(())
    }

    pub fn undo(&mut self) {
        if let Some(previous) = self.undo.pop_back() {
            self.redo
                .push(std::mem::replace(&mut self.current, previous));
            self.changed();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let previous = std::mem::replace(&mut self.current, next);
            self.push_undo(previous);
            self.changed();
        }
    }

    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn push_undo(&mut self, snapshot: Snapshot) {
        if self.undo.len() == HISTORY_LIMIT {
            self.undo.pop_front();
        }
        self.undo.push_back(snapshot);
        self.trim_asset_history(HISTORY_ASSET_BUDGET);
    }

    fn trim_asset_history(&mut self, budget: usize) {
        // Count shared buffers once, newest first. A transform-only edit shares
        // its Arc with the live document and costs no extra asset memory.
        let mut seen = std::collections::HashSet::new();
        let mut bytes = 0;
        for asset in &self.current.project.assets {
            seen.insert(asset.data.as_ptr());
        }
        let mut keep = 0;
        for snapshot in self.undo.iter().rev() {
            for asset in &snapshot.project.assets {
                if seen.insert(asset.data.as_ptr()) {
                    bytes += asset.data.len();
                }
            }
            if bytes > budget {
                break;
            }
            keep += 1;
        }
        self.undo.drain(..self.undo.len() - keep);
    }
}

// Count the exact encoded bytes without allocating a second copy of every asset.
struct ProjectBudget(usize);

impl std::io::Write for ProjectBudget {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.checked_sub(bytes.len()).ok_or_else(|| {
            std::io::Error::other("Pattern exceeds the 32 MiB project size limit")
        })?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Snapshot {
    fn scene_mut(&mut self) -> &mut Scene {
        self.project
            .scenes
            .iter_mut()
            .chain(&mut self.project.prefabs)
            .find(|scene| scene.id == self.scene)
            .expect("valid scene or prefab")
    }

    fn entity_mut(&mut self, id: Id) -> Result<&mut Entity, String> {
        self.scene_mut()
            .entities
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| format!("Object {id} not found"))
    }

    fn copy_tree(
        &mut self,
        entities: &[Entity],
        parent: Option<Id>,
    ) -> Result<Vec<Entity>, String> {
        let mut ids = BTreeMap::new();
        for entity in entities {
            ids.insert(entity.id, self.project.allocate()?);
        }
        Ok(entities
            .iter()
            .map(|source| {
                let mut entity = source.clone();
                entity.id = ids[&source.id];
                entity.parent = source
                    .parent
                    .and_then(|id| ids.get(&id).copied())
                    .or(parent);
                entity
            })
            .collect())
    }

    fn add_nodes(
        &mut self,
        parent: Option<Id>,
        nodes: Vec<NodeSpec>,
        depth: usize,
    ) -> Result<Option<Id>, String> {
        if depth > 12 {
            return Err("Objects can be nested up to 12 parents deep".into());
        }
        let mut first = None;
        for node in nodes {
            if self.scene_mut().entities.len() >= MAX_ENTITIES {
                return Err(format!(
                    "A scene or prefab supports up to {MAX_ENTITIES} objects"
                ));
            }
            let id = self.project.allocate()?;
            first.get_or_insert(id);
            self.scene_mut().entities.push(Entity {
                id,
                name: node.name,
                parent,
                transform: node.transform,
                components: node.components,
                prefab: node.prefab,
            });
            self.add_nodes(Some(id), node.children, depth + 1)?;
        }
        Ok(first)
    }

    fn edit(&mut self, command: Command) -> Result<(), String> {
        match command {
            Command::NameProject { name } => self.project.name = name,
            Command::AddScene { name } => {
                let id = self.project.allocate()?;
                self.project.scenes.push(Scene {
                    id,
                    name,
                    entities: Vec::new(),
                    environment: None,
                    intro_seconds: None,
                });
                self.scene = id;
                self.selected = None;
            }
            Command::RenameScene { name } => self.scene_mut().name = name,
            Command::RemoveScene => {
                if self.project.scene(self.scene).is_none() {
                    return Err("Return to a scene before deleting it".into());
                }
                if self.project.scenes.len() == 1 {
                    return Err("Keep at least one scene".into());
                }
                self.project.scenes.retain(|scene| scene.id != self.scene);
                if self.project.startup == self.scene {
                    self.project.startup = self.project.scenes[0].id;
                }
                self.scene = self.project.startup;
                self.selected = None;
            }
            Command::SetStartup => self.project.startup = self.scene,
            Command::SetRenderScale { scale } => self.project.render_scale = scale,
            Command::SetRayTracedShadows { enabled } => self.project.ray_traced_shadows = enabled,
            Command::SetAdaptiveDetail { enabled } => self.project.adaptive_detail = enabled,
            Command::SetSpatialAntialiasing { enabled } => {
                self.project.spatial_antialiasing = enabled
            }
            Command::RemoveModel { asset } => {
                if self
                    .project
                    .scenes
                    .iter()
                    .chain(&self.project.prefabs)
                    .flat_map(|scene| &scene.entities)
                    .any(|item| item.components.model == Some(asset))
                {
                    return Err("Remove this model from scenes and prefab sources before deleting the asset".into());
                }
                let count = self.project.assets.len();
                self.project.assets.retain(|item| item.id != asset);
                if self.project.assets.len() == count {
                    return Err("Model not found".into());
                }
            }
            Command::RemoveSound { sound } => {
                let used = self
                    .project
                    .scenes
                    .iter()
                    .chain(&self.project.prefabs)
                    .flat_map(|scene| &scene.entities)
                    .any(|item| item.components.sound.is_some_and(|s| s.file == Some(sound)));
                if used {
                    return Err("Objects still play this sound".into());
                }
                let count = self.project.sounds.len();
                self.project.sounds.retain(|item| item.id != sound);
                if self.project.sounds.len() == count {
                    return Err("Sound not found".into());
                }
            }
            Command::Sculpt { id, strokes } => self
                .entity_mut(id)?
                .components
                .terrain
                .as_mut()
                .ok_or("This object has no terrain")?
                .sculpt(&strokes)?,
            Command::AddModel { asset } => {
                let name = self
                    .project
                    .assets
                    .iter()
                    .find(|item| item.id == asset)
                    .ok_or("Model not found")?
                    .name
                    .clone();
                let id = self.project.allocate()?;
                let mut item = Entity::new(id, name);
                if let Some(prefab) = self.project.prefab(self.scene) {
                    item.parent = prefab
                        .entities
                        .iter()
                        .find(|entity| entity.parent.is_none())
                        .map(|entity| entity.id);
                }
                item.components.model = Some(asset);
                self.scene_mut().entities.push(item);
                self.selected = Some(id);
            }
            Command::DetachPrefab { id } => {
                let prefab = self.entity_mut(id)?.prefab.ok_or("Object is not linked")?;
                let source = self
                    .project
                    .prefab(prefab)
                    .ok_or("Prefab not found")?
                    .entities
                    .clone();
                let content = self.copy_tree(&source, Some(id))?;
                self.entity_mut(id)?.prefab = None;
                self.scene_mut().entities.extend(content);
            }
            Command::Add {
                name,
                parent,
                shape,
            } => {
                let id = self.project.allocate()?;
                let mut entity = Entity::new(id, name);
                entity.parent = parent;
                entity.components.mesh = shape.map(|shape| Mesh {
                    shape,
                    ..Mesh::default()
                });
                self.scene_mut().entities.push(entity);
                self.selected = Some(id);
            }
            Command::AddTree { parent, nodes } => {
                if nodes.is_empty() {
                    return Err("Provide at least one object".into());
                }
                self.selected = self.add_nodes(parent, nodes, 0)?;
            }
            Command::SetEnvironment { environment } => {
                if self.project.scene(self.scene).is_none() {
                    return Err("Return to a scene before changing its environment".into());
                }
                self.scene_mut().environment = environment;
            }
            Command::SetIntro { seconds } => {
                if self.project.scene(self.scene).is_none() {
                    return Err("Return to a scene before changing its gameplay intro".into());
                }
                self.scene_mut().intro_seconds = seconds;
            }
            Command::Rename { id, name } => {
                let old = std::mem::replace(&mut self.entity_mut(id)?.name, name.clone());
                let entities = &mut self.scene_mut().entities;
                // Rules find objects by name, so they follow a rename.
                if !entities.iter().any(|item| item.name == old) {
                    entities
                        .iter_mut()
                        .flat_map(|item| &mut item.components.rules)
                        .flat_map(|rule| &mut rule.actions)
                        .filter_map(Action::target_mut)
                        .filter(|target| **target == old)
                        .for_each(|target| target.clone_from(&name));
                }
            }
            Command::Reparent { id, parent } => self.entity_mut(id)?.parent = parent,
            Command::SetTransform { id, transform } => self.entity_mut(id)?.transform = transform,
            Command::SetComponents { id, components } => {
                self.entity_mut(id)?.components = *components;
            }
            Command::Remove { id } => {
                self.entity_mut(id)?;
                let ids = self.scene_mut().subtree_ids(id);
                self.scene_mut()
                    .entities
                    .retain(|entity| !ids.contains(&entity.id));
                if self.selected.is_some_and(|id| ids.contains(&id)) {
                    self.selected = None;
                }
            }
            Command::Pattern { id, positions } => {
                if !(1..=100).contains(&positions.len()) {
                    return Err("A pattern needs 1–100 copies".into());
                }
                let scene = self.scene_mut();
                let size = scene.subtree_ids(id).len();
                if scene.entities.len() + size * positions.len() > MAX_ENTITIES {
                    return Err("Pattern exceeds 2048 authored objects".into());
                }
                for position in positions {
                    self.edit(Command::Duplicate { id })?;
                    let copy = self.selected.expect("duplicate selects its new root");
                    self.entity_mut(copy)?.transform.position = position;
                }
                // A terrain or a large hierarchy can fit the object count but
                // still produce a project that cannot be reopened.
                serde_json::to_writer(ProjectBudget(MAX_FILE_BYTES), &self.project)
                    .map_err(|error| error.to_string())?;
            }
            Command::Duplicate { id } => {
                let source = self.entity_mut(id)?.clone();
                if self.project.prefab(self.scene).is_some() && source.parent.is_none() {
                    return Err(
                        "A prefab has one root. Duplicate one of its children instead.".into(),
                    );
                }
                let scene = self.scene_mut();
                let ids = scene.subtree_ids(id);
                if scene.entities.len() + ids.len() > MAX_ENTITIES {
                    return Err("Duplicating this subtree exceeds 2048 authored objects".into());
                }
                let sources: Vec<_> = scene
                    .entities
                    .iter()
                    .filter(|entity| ids.contains(&entity.id))
                    .cloned()
                    .collect();
                let base: String = source.name.chars().take(74).collect();
                let mut name = format!("{base} Copy");
                let mut number = 2;
                while scene
                    .entities
                    .iter()
                    .any(|item| item.parent == source.parent && item.name == name)
                {
                    let suffix = format!(" Copy {number}");
                    name = format!(
                        "{}{}",
                        source
                            .name
                            .chars()
                            .take(80 - suffix.chars().count())
                            .collect::<String>(),
                        suffix
                    );
                    number += 1;
                }
                let root_index = sources
                    .iter()
                    .position(|item| item.id == id)
                    .expect("subtree includes root");
                let mut copies = self.copy_tree(&sources, source.parent)?;
                let copy = &mut copies[root_index];
                copy.name = name;
                self.selected = Some(copy.id);
                self.scene_mut().entities.extend(copies);
            }
            Command::SavePrefab { id, name } => {
                self.entity_mut(id)?;
                let scene = self.scene_mut();
                let ids = scene.subtree_ids(id);
                let sources: Vec<_> = scene
                    .entities
                    .iter()
                    .filter(|item| ids.contains(&item.id))
                    .cloned()
                    .collect();
                if sources.iter().any(|item| item.prefab.is_some()) {
                    return Err("Make linked objects unique before saving a nested prefab".into());
                }
                let entities = self.copy_tree(&sources, None)?;
                let id = self.project.allocate()?;
                self.project.prefabs.push(Prefab {
                    id,
                    name,
                    entities,
                    environment: None,
                    intro_seconds: None,
                });
            }
            Command::SpawnPrefab {
                prefab,
                parent,
                offset,
            } => {
                if self.project.scene(self.scene).is_none() {
                    return Err("Return to a scene before placing a linked prefab".into());
                }
                let name = self
                    .project
                    .prefab(prefab)
                    .ok_or("Prefab not found")?
                    .name
                    .clone();
                let id = self.project.allocate()?;
                let mut item = Entity::new(id, name);
                item.parent = parent;
                item.prefab = Some(prefab);
                item.transform.position = offset;
                self.scene_mut().entities.push(item);
                self.selected = Some(id);
            }
            Command::RemovePrefab { prefab } => {
                if self
                    .project
                    .scenes
                    .iter()
                    .flat_map(|scene| &scene.entities)
                    .any(|entity| entity.prefab == Some(prefab))
                {
                    return Err(
                        "Make all instances unique or delete them before removing this prefab"
                            .into(),
                    );
                }
                let previous = self.project.prefabs.len();
                self.project.prefabs.retain(|item| item.id != prefab);
                if self.project.prefabs.len() == previous {
                    return Err("Prefab not found".into());
                }
                if self.scene == prefab {
                    self.scene = self.project.startup;
                    self.selected = None;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(editor: &mut Editor, parent: Option<Id>) -> Id {
        editor
            .apply(Command::Add {
                name: "Object".into(),
                parent,
                shape: Some(Shape::Cube),
            })
            .unwrap();
        editor.selected().unwrap()
    }

    #[test]
    fn batches_and_trees_are_one_undo_step_or_nothing() {
        let mut e = Editor::new(Project::blank()).unwrap();
        let commands = |source: &str| serde_json::from_str::<Vec<Command>>(source).unwrap();
        e.apply_batch(commands(
            r#"[{"op":"add_tree","parent":null,"nodes":[{"name":"Lamp","children":[
                {"name":"Bulb","components":{"point_light":{"color":[1,1,1],"intensity":5,"range":4}}}]},
                {"name":"Post","components":{"mesh":{"shape":"torus","color":[1,1,1],"roughness":0.5,"metallic":0,"emission":0}}}]},
               {"op":"set_environment","environment":{"sky":true,"fog":0.02}}]"#,
        ))
        .unwrap();
        assert_eq!(e.scene().entities.len(), 3);
        assert_eq!(e.scene().entities[1].parent, Some(e.scene().entities[0].id));
        assert_eq!(e.scene().entities[2].parent, None);
        assert_eq!(e.selected(), Some(e.scene().entities[0].id));
        assert_eq!(e.scene().environment.unwrap().ambient, 2.0);
        let saved = serde_json::to_string(e.project()).unwrap();
        assert_eq!(&Project::parse(&saved).unwrap(), e.project());
        let before = e.current.clone();
        let revision = e.revision();
        let error = e
            .apply_batch(commands(
                r#"[{"op":"name_project","name":"Changed"},{"op":"remove","id":999}]"#,
            ))
            .unwrap_err();
        assert!(error.starts_with("Command 2:"), "{error}");
        assert_eq!((e.current.clone(), e.revision()), (before, revision));
        e.undo();
        assert_eq!(e.project(), &Project::blank());
    }

    #[test]
    fn particles_stay_within_budget_and_vary_between_generations() {
        let particles = Particles::default();
        let now: Vec<_> = particles.at(3.0).collect();
        assert_eq!(now.len(), 56);
        assert!(now
            .iter()
            .all(|p| p.offset.is_finite() && (0.0..=particles.size).contains(&p.size)));
        assert_eq!(now, particles.at(3.0).collect::<Vec<_>>());
        assert_ne!(
            now,
            particles.at(3.0 + particles.lifetime).collect::<Vec<_>>()
        );
        let mut components = Components {
            particles: Some(Particles {
                rate: 400.0,
                lifetime: 20.0,
                ..particles
            }),
            ..Components::default()
        };
        assert!(validate_components(&components).is_err());
        components.particles = Some(particles);
        assert!(validate_components(&components).is_ok());
    }

    #[test]
    fn gameplay_components_fill_in_omitted_fields() {
        let components: Components = serde_json::from_str(
            r#"{"body":{"kind":"none"},"player":{"view":"first"},"trigger":{"action":"goal","scene":4}}"#,
        )
        .unwrap();
        assert_eq!(components.body.unwrap().mass, 1.0);
        assert_eq!(components.player.unwrap().speed, 5.0);
        assert_eq!(components.trigger.unwrap().scene, Some(4));
    }

    #[test]
    fn motion_starts_at_the_authored_pose_and_loops() {
        let motion = Motion {
            offset: [0.0, 2.0, 0.0],
            period: 4.0,
            phase: 0.3,
        };
        assert_eq!(motion.displacement(0.0), Vec3::ZERO);
        assert!(motion.displacement(8.0).length() < 1e-4);
        let plain = Motion {
            phase: 0.0,
            ..motion
        };
        assert!((plain.displacement(1.0).y - 2.0).abs() < 1e-5);
    }

    #[test]
    fn cycles_are_rejected_without_history_or_partial_changes() {
        let mut editor = Editor::new(Project::blank()).unwrap();
        let parent = add(&mut editor, None);
        let child = add(&mut editor, Some(parent));
        assert!(editor
            .apply(Command::Reparent {
                id: parent,
                parent: Some(child)
            })
            .is_err());
        assert_eq!(editor.scene().entity(parent).unwrap().parent, None);
        editor.undo();
        assert_eq!(editor.scene().entities.len(), 1);
        editor.redo();
        assert_eq!(editor.scene().entity(child).unwrap().parent, Some(parent));
    }

    #[test]
    fn pattern_preserves_children_and_undo_restores_the_whole_scene() {
        let mut e = Editor::new(Project::blank()).unwrap();
        let parent = add(&mut e, None);
        let root = add(&mut e, Some(parent));
        let child = add(&mut e, Some(root));
        e.select(Some(root)).unwrap();
        let before = e.current.clone();
        e.apply(
            serde_json::from_value(serde_json::json!({
                "op":"pattern", "id":root, "positions":[[2,0,0],[4,0,0]]
            }))
            .unwrap(),
        )
        .unwrap();
        let after = e.current.clone();
        assert_eq!(e.scene().entities.len(), 7);
        for x in [2., 4.] {
            let copy = e
                .scene()
                .entities
                .iter()
                .find(|item| item.transform.position[0] == x)
                .unwrap();
            assert_eq!(copy.parent, Some(parent));
            assert_eq!(e.scene().subtree_ids(copy.id).len(), 2);
            assert!(!e.scene().subtree_ids(copy.id).contains(&child));
        }
        let saved = serde_json::to_string(e.project()).unwrap();
        assert_eq!(&Project::parse(&saved).unwrap(), e.project());
        e.undo();
        assert_eq!(e.current, before);
        e.redo();
        assert_eq!(e.current, after);
    }

    #[test]
    fn pattern_budget_counts_encoded_bytes_including_escaped_names() {
        let name = "Lamp \"A\"";
        let size = serde_json::to_vec(name).unwrap().len();
        assert!(serde_json::to_writer(ProjectBudget(size), name).is_ok());
        assert!(serde_json::to_writer(ProjectBudget(size - 1), name).is_err());
    }

    #[test]
    fn invalid_patterns_do_not_consume_ids_or_history() {
        let mut e = Editor::new(Project::blank()).unwrap();
        let id = add(&mut e, None);
        let before = e.current.clone();
        for positions in [vec![], vec![[1.; 3]; 101], vec![[1.; 3], [10001.; 3]]] {
            assert!(e.apply(Command::Pattern { id, positions }).is_err());
            assert_eq!(e.current, before);
        }
        e.undo();
        assert!(e.scene().entities.is_empty());
    }

    #[test]
    fn duplicate_clones_the_subtree_and_remaps_only_internal_parents() {
        let mut e = Editor::new(Project::blank()).unwrap();
        let outer = add(&mut e, None);
        let root = add(&mut e, Some(outer));
        let child = add(&mut e, Some(root));
        e.apply(Command::SavePrefab {
            id: child,
            name: "Part".into(),
        })
        .unwrap();
        let prefab = e.project().prefabs[0].id;
        e.apply(Command::SpawnPrefab {
            prefab,
            parent: Some(child),
            offset: [1., 2., 3.],
        })
        .unwrap();
        let linked = e.selected().unwrap();
        e.select(Some(root)).unwrap();
        let before = e.current.clone();
        e.apply(Command::Duplicate { id: root }).unwrap();
        let copy = e.selected().unwrap();
        let copy_data = e.scene().entity(copy).unwrap();
        assert_eq!(copy_data.parent, Some(outer));
        assert_eq!(copy_data.name, "Object Copy");
        assert_eq!(
            copy_data.transform,
            e.scene().entity(root).unwrap().transform
        );
        let clone_child = e
            .scene()
            .entities
            .iter()
            .find(|x| x.parent == Some(copy))
            .unwrap();
        let clone_linked = e
            .scene()
            .entities
            .iter()
            .find(|x| x.parent == Some(clone_child.id))
            .unwrap();
        assert_ne!(clone_child.id, child);
        assert_ne!(clone_linked.id, linked);
        assert_eq!(clone_linked.prefab, Some(prefab));
        assert_eq!(clone_linked.transform.position, [1., 2., 3.]);
        assert_eq!(e.project().prefabs, before.project.prefabs);
        assert_eq!(e.scene().entities.len(), 7);
        let after = e.current.clone();
        e.undo();
        assert_eq!(e.current, before);
        e.redo();
        assert_eq!(e.current, after);
        e.apply(Command::Duplicate { id: root }).unwrap();
        assert_eq!(
            e.scene().entity(e.selected().unwrap()).unwrap().name,
            "Object Copy 2"
        );
        e.edit_prefab(prefab).unwrap();
        let template = e.selected().unwrap();
        let before = e.current.clone();
        let revision = e.revision();
        assert!(e.apply(Command::Duplicate { id: template }).is_err());
        assert_eq!(e.current, before);
        assert_eq!(e.revision(), revision);
    }

    #[test]
    fn duplicate_over_capacity_does_not_consume_ids_or_history() {
        let mut project = Project::blank();
        let root = project.allocate().unwrap();
        project.scenes[0]
            .entities
            .push(Entity::new(root, "Group".into()));
        for _ in 0..1024 {
            let mut child = Entity::new(project.allocate().unwrap(), "Child".into());
            child.parent = Some(root);
            project.scenes[0].entities.push(child);
        }
        let mut e = Editor::new(project).unwrap();
        assert!(e.apply(Command::Duplicate { id: root }).is_err());
        assert_eq!(e.project().next_id, 1027);
        assert_eq!(e.scene().entities.len(), 1025);
        assert!(!e.can_undo());
    }

    #[test]
    fn adaptive_detail_round_trips_and_undo_preserves_legacy_format() {
        let old = serde_json::to_string(&Project::blank()).unwrap();
        assert!(!old.contains("adaptive_detail"));
        let mut e = Editor::new(Project::parse(&old).unwrap()).unwrap();
        e.apply(serde_json::from_str(r#"{"op":"set_adaptive_detail","enabled":true}"#).unwrap())
            .unwrap();
        let next = serde_json::to_string(e.project()).unwrap();
        assert!(Project::parse(&next).unwrap().adaptive_detail);
        e.undo();
        assert_eq!(serde_json::to_string(e.project()).unwrap(), old);
        e.redo();
        assert!(e.project().adaptive_detail);
    }

    #[test]
    fn spatial_aa_is_optional_for_old_projects_and_reversible() {
        let mut source = serde_json::to_value(Project::blank()).unwrap();
        source
            .as_object_mut()
            .unwrap()
            .remove("spatial_antialiasing");
        let project = Project::parse(&source.to_string()).unwrap();
        assert!(!project.spatial_antialiasing);
        let mut e = Editor::new(project).unwrap();
        e.apply(Command::SetSpatialAntialiasing { enabled: true })
            .unwrap();
        let packed = Project::parse(&serde_json::to_string(e.project()).unwrap()).unwrap();
        assert!(packed.spatial_antialiasing);
        e.undo();
        assert!(!e.project().spatial_antialiasing);
    }

    #[test]
    fn linked_prefab_instances_follow_source_and_detach_independently() {
        let mut editor = Editor::new(Project::blank()).unwrap();
        let root = add(&mut editor, None);
        let child = add(&mut editor, Some(root));
        editor
            .apply(Command::SavePrefab {
                id: root,
                name: "Relay".into(),
            })
            .unwrap();
        let prefab = editor.project().prefabs[0].id;
        editor
            .apply(Command::SpawnPrefab {
                prefab,
                parent: Some(child),
                offset: [0.0; 3],
            })
            .unwrap();
        let instance = editor.selected().unwrap();
        assert_ne!(root, instance);
        assert_eq!(editor.scene().entity(instance).unwrap().parent, Some(child));
        let saved = serde_json::to_string(editor.project()).unwrap();
        assert_eq!(Project::parse(&saved).unwrap(), *editor.project());
        assert_eq!(
            editor.scene().entity(instance).unwrap().prefab,
            Some(prefab)
        );
        editor.undo();
        assert_eq!(editor.scene().entities.len(), 2);
        editor.redo();
        let template_root = editor.project().prefab(prefab).unwrap().entities[0].id;
        editor.edit_prefab(prefab).unwrap();
        editor
            .apply(Command::Rename {
                id: template_root,
                name: "Updated".into(),
            })
            .unwrap();
        editor.switch_scene(1).unwrap();
        let world = editor.scene().world_transforms(0.0, None);
        let visible = editor.project().evaluate(editor.scene(), &world, 0.0);
        assert!(visible
            .iter()
            .any(|part| part.owner == instance && part.item.name == "Updated"));
        assert!(editor.apply(Command::RemovePrefab { prefab }).is_err());
        editor
            .apply(Command::DetachPrefab { id: instance })
            .unwrap();
        assert_eq!(editor.scene().entities.len(), 5);
        assert_eq!(editor.scene().entity(instance).unwrap().prefab, None);
        editor.apply(Command::RemovePrefab { prefab }).unwrap();
    }

    #[test]
    fn positioned_import_is_atomic_and_round_trips_through_history() {
        let mut editor = Editor::new(Project::blank()).unwrap();
        let invalid = Transform {
            position: [f32::NAN, 0., 0.],
            ..Transform::default()
        };
        let initial_revision = editor.revision();
        assert!(editor
            .import_model_at(
                "Broken".into(),
                "YQ==".into(),
                Components::default(),
                invalid
            )
            .is_err());
        assert_eq!(editor.revision(), initial_revision);
        assert!(editor.project().assets.is_empty());

        let transform = Transform {
            position: [3.5, 0., -8.],
            ..Transform::default()
        };
        editor
            .import_model_at(
                "Bench".into(),
                "YQ==".into(),
                Components::default(),
                transform,
            )
            .unwrap();
        let placed = editor.selected().unwrap();
        assert_eq!(editor.scene().entity(placed).unwrap().transform, transform);
        editor.undo();
        assert!(editor.project().assets.is_empty());
        assert!(editor.scene().entity(placed).is_none());
        editor.redo();
        assert_eq!(editor.scene().entity(placed).unwrap().transform, transform);
    }

    #[test]
    fn reimport_preserves_references_and_selection_and_is_reversible() {
        let mut e = Editor::new(Project::blank()).unwrap();
        e.import_model("Bench".into(), "YQ==".into(), Components::default())
            .unwrap();
        let first = e.selected().unwrap();
        let id = e.project().assets[0].id;
        e.apply(Command::SavePrefab {
            id: first,
            name: "Bench source".into(),
        })
        .unwrap();
        let prefab = e.project().prefabs[0].id;
        let root = e.project().prefabs[0].entities[0].id;
        e.apply(Command::AddScene {
            name: "Second".into(),
        })
        .unwrap();
        e.apply(Command::SpawnPrefab {
            prefab,
            parent: None,
            offset: [0.; 3],
        })
        .unwrap();
        let before = e.current.clone();
        let revision = e.revision();
        assert!(e.reimport_model(0, "Yg==".into()).is_err());
        assert!(e.reimport_model(id, "".into()).is_err());
        assert!(e.reveal(prefab, first).is_err());
        assert_eq!(e.current, before);
        assert_eq!(e.revision(), revision);
        e.reimport_model(id, "Yg==".into()).unwrap();
        assert_eq!(e.project().assets.len(), 1);
        assert_eq!(e.project().assets[0].id, id);
        assert_eq!(&*e.project().assets[0].data, "Yg==");
        assert_eq!(e.project().scenes, before.project.scenes);
        assert_eq!(e.project().prefabs, before.project.prefabs);
        assert_eq!(e.selected(), before.selected);
        assert_eq!(e.revision(), revision + 1);
        e.reimport_model(id, "Yg==".into()).unwrap();
        assert_eq!(e.revision(), revision + 1);
        e.undo();
        assert_eq!(e.current, before);
        e.redo();
        assert_eq!(&*e.project().assets[0].data, "Yg==");
        assert!(e.apply(Command::RemoveModel { asset: id }).is_err());
        e.reveal(prefab, root).unwrap();
        assert_eq!((e.scene().id, e.selected()), (prefab, Some(root)));
    }

    #[test]
    fn undo_asset_budget_counts_only_distinct_retired_buffers() {
        let mut e = Editor::new(Project::blank()).unwrap();
        e.import_model("Model".into(), "aaaa".into(), Components::default())
            .unwrap();
        let id = e.project().assets[0].id;
        e.reimport_model(id, "bbbb".into()).unwrap();
        e.reimport_model(id, "cccc".into()).unwrap();
        e.apply(Command::NameProject {
            name: "Keep".into(),
        })
        .unwrap();
        e.trim_asset_history(4);
        e.undo();
        assert_eq!(&*e.project().assets[0].data, "cccc");
        e.undo();
        assert_eq!(&*e.project().assets[0].data, "bbbb");
        assert!(!e.can_undo());
        e.redo();
        e.redo();
        assert_eq!(e.project().name, "Keep");
    }

    #[test]
    fn world_transforms_apply_parents_independent_of_storage_order() {
        let mut editor = Editor::new(Project::blank()).unwrap();
        let child = add(&mut editor, None);
        let parent = add(&mut editor, None);
        editor
            .apply(Command::Reparent {
                id: child,
                parent: Some(parent),
            })
            .unwrap();
        let transform = Transform {
            position: [2.0, 3.0, 5.0],
            ..Transform::default()
        };
        let world = editor
            .scene()
            .world_transforms(0.0, Some((parent, transform)));
        assert_eq!(
            world[&child].transform_point3(Vec3::ZERO),
            [2.0, 3.0, 5.0].into()
        );
        assert_eq!(
            editor.scene().entity(parent).unwrap().transform,
            Transform::default()
        );
    }

    #[test]
    fn deleting_startup_switches_to_a_valid_scene_and_undo_restores_it() {
        let mut editor = Editor::new(Project::blank()).unwrap();
        editor
            .apply(Command::AddScene {
                name: "Other".into(),
            })
            .unwrap();
        let other = editor.scene().id;
        editor.switch_scene(1).unwrap();
        editor.apply(Command::RemoveScene).unwrap();
        assert_eq!(editor.project().startup, other);
        editor.undo();
        assert_eq!(editor.project().startup, 1);
    }

    #[test]
    fn rules_follow_renamed_objects_and_sculpting_is_one_undo_step() {
        let mut e = Editor::new(Project::blank()).unwrap();
        let node = |name: &str, components: &str| {
            format!(r#"{{"name":"{name}","components":{components}}}"#)
        };
        let nodes = [
            node("Door", "{}"),
            node(
                "Plate",
                r#"{"rules":[{"when":{"event":"enter"},"do":[{"action":"hide","target":"Door"}]}]}"#,
            ),
        ]
        .join(",");
        let add = format!(r#"{{"op":"add_tree","parent":null,"nodes":[{nodes}]}}"#);
        e.apply(serde_json::from_str(&add).unwrap()).unwrap();
        let [door, plate] = [0, 1].map(|at| e.scene().entities[at].id);
        e.apply(Command::Rename {
            id: door,
            name: "Gate".into(),
        })
        .unwrap();
        let rule = &e.scene().entity(plate).unwrap().components.rules[0];
        assert_eq!(
            rule.actions[0],
            Action::Hide {
                target: Some("Gate".into())
            }
        );

        let components = Components {
            terrain: Some(Terrain::flat(20.0, 21)),
            ..Components::default()
        };
        e.apply(Command::SetComponents {
            id: door,
            components: components.into(),
        })
        .unwrap();
        let stroke = |x: f32| Stroke {
            at: [x, 0.0],
            radius: 4.0,
            brush: Brush::Raise { amount: 2.0 },
        };
        e.apply(Command::Sculpt {
            id: door,
            strokes: vec![stroke(-3.0), stroke(3.0)],
        })
        .unwrap();
        let peak = |e: &Editor| {
            let land = e
                .scene()
                .entity(door)
                .unwrap()
                .components
                .terrain
                .clone()
                .unwrap();
            land.surface(glam::Vec2::new(3.0, 0.0)).0
        };
        assert!(peak(&e) > 1.9);
        e.undo();
        assert_eq!(peak(&e), 0.0);
        assert!(e
            .apply(Command::Sculpt {
                id: plate,
                strokes: vec![stroke(0.0)]
            })
            .is_err());
    }
}
