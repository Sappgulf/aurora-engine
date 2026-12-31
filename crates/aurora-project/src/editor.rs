use super::*;
use std::collections::VecDeque;

const HISTORY_LIMIT: usize = 80;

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
            .expect("valid scene")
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
    }
}

impl Snapshot {
    fn scene_mut(&mut self) -> &mut Scene {
        self.project
            .scenes
            .iter_mut()
            .find(|scene| scene.id == self.scene)
            .expect("valid scene")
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
                let entities = self.copy_tree(&sources, None)?;
                let id = self.project.allocate()?;
                self.project.prefabs.push(Prefab { id, name, entities });
            }
            Command::SpawnPrefab {
                prefab,
                parent,
                offset,
            } => {
                let prefab = self
                    .project
                    .prefabs
                    .iter()
                    .find(|item| item.id == prefab)
                    .ok_or("Prefab not found")?
                    .clone();
                let root = prefab
                    .entities
                    .iter()
                    .position(|item| item.parent.is_none())
                    .expect("validated prefab");
                let mut entities = self.copy_tree(&prefab.entities, parent)?;
                let transform = &mut entities[root].transform;
                transform.position =
                    (Vec3::from(transform.position) + Vec3::from(offset)).to_array();
                self.selected = Some(entities[root].id);
                self.scene_mut().entities.extend(entities);
            }
            Command::RemovePrefab { prefab } => {
                let previous = self.project.prefabs.len();
                self.project.prefabs.retain(|item| item.id != prefab);
                if self.project.prefabs.len() == previous {
                    return Err("Prefab not found".into());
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
    fn prefab_instances_remap_subtrees_and_survive_roundtrip_and_history() {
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
        editor.undo();
        assert_eq!(editor.scene().entities.len(), 2);
        editor.redo();
        assert_eq!(editor.scene().entities.len(), 4);
        assert!(editor
            .scene()
            .entities
            .iter()
            .any(|item| item.parent == Some(instance)));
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
