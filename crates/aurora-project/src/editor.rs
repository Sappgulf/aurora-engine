use super::*;
use std::collections::VecDeque;

const HISTORY_LIMIT: usize = 80;
// Snapshot transforms are cheap; large reimports must not pin 80 old model payloads.
const HISTORY_ASSET_BUDGET: usize = 96 * 1024 * 1024;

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
    SetSpatialAntialiasing {
        enabled: bool,
    },
    RemoveModel {
        asset: Id,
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
        components: Components,
    },
    Remove {
        id: Id,
    },
    /// Duplicate an authored subtree in place, with independent node IDs but
    /// shared model and linked-prefab references.
    Duplicate {
        id: Id,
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

    pub fn import_model(&mut self, name: String, data: Arc<str>) -> Result<(), String> {
        let mut candidate = self.current.clone();
        let id = candidate.project.allocate()?;
        candidate.project.assets.push(ModelAsset { id, name, data });
        candidate.edit(Command::AddModel { asset: id })?;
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

    fn edit(&mut self, command: Command) -> Result<(), String> {
        match command {
            Command::NameProject { name } => self.project.name = name,
            Command::AddScene { name } => {
                let id = self.project.allocate()?;
                self.project.scenes.push(Scene {
                    id,
                    name,
                    entities: Vec::new(),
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
            Command::Rename { id, name } => self.entity_mut(id)?.name = name,
            Command::Reparent { id, parent } => self.entity_mut(id)?.parent = parent,
            Command::SetTransform { id, transform } => self.entity_mut(id)?.transform = transform,
            Command::SetComponents { id, components } => {
                self.entity_mut(id)?.components = components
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
                    return Err("Duplicating this subtree exceeds 512 authored objects".into());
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
                self.project.prefabs.push(Prefab { id, name, entities });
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
        for _ in 0..256 {
            let mut child = Entity::new(project.allocate().unwrap(), "Child".into());
            child.parent = Some(root);
            project.scenes[0].entities.push(child);
        }
        let mut e = Editor::new(project).unwrap();
        assert!(e.apply(Command::Duplicate { id: root }).is_err());
        assert_eq!(e.project().next_id, 259);
        assert_eq!(e.scene().entities.len(), 257);
        assert!(!e.can_undo());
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
    fn reimport_preserves_references_and_selection_and_is_reversible() {
        let mut e = Editor::new(Project::blank()).unwrap();
        e.import_model("Bench".into(), "YQ==".into()).unwrap();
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
        e.import_model("Model".into(), "aaaa".into()).unwrap();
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
}
