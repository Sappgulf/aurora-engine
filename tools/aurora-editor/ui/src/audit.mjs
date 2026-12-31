// The document uses one ID namespace for scenes, prefabs, models and sounds.
export function assetReferences(project) {
  const uses = new Map();
  for (const [kind, scenes] of [["Scene", project.scenes], ["Prefab", project.prefabs]]) {
    for (const scene of scenes) for (const item of scene.entities) {
      for (const id of [item.components.model, item.components.sound?.file]) {
        if (id == null) continue;
        if (!uses.has(id)) uses.set(id, []);
        uses.get(id).push({ scene: scene.id, object: item.id, label: `${kind} · ${scene.name} / ${item.name}` });
      }
    }
  }
  return uses;
}

// Match Project::evaluate. Linked parts belong to the instance in the scene.
// Aurora rejects nested prefabs, so each instance expands exactly once.
export function inspectScene(scene, prefabs) {
  const players = [], goals = [];
  let objects = 0;
  function count(item, owner) {
    objects++;
    const { player, trigger, rules } = item.components;
    if (player) players.push(owner.id);
    if (trigger?.action === "goal" || rules?.some(rule => rule.do.some(action => action.action === "win"))) {
      goals.push(owner.id);
    }
  }
  for (const item of scene.entities) {
    count(item, item);
    if (item.prefab == null) continue;
    const prefab = prefabs.find(source => source.id === item.prefab);
    for (const part of prefab.entities) count(part, item);
  }
  return { objects, players, goals };
}

export function checkImport(live, before, kind) {
  if (!live || live.revision !== before || live.playing) {
    throw new Error(`Project changed. Choose the ${kind} file again.`);
  }
}
