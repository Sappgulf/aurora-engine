import { componentNames, shapeNames } from "./catalog.js";

const normalize = text => text.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase().trim();

// Index authored objects once, keeping prefab sources separate from instances.
export function indexObjects(project) {
  const entries = [];
  const prefabs = new Map(project.prefabs.map(source => [source.id, source.name]));
  for (const [kind, scenes] of [["Scene", project.scenes], ["Prefab", project.prefabs]]) {
    for (const scene of scenes) {
      const names = new Map(scene.entities.map(item => [item.id, item.name]));
      for (const item of scene.entities) {
        const components = Object.keys(item.components).map(key => componentNames[key] ?? key);
        const tags = [shapeNames[item.components.mesh?.shape], item.components.trigger?.action,
          prefabs.get(item.prefab), ...components].filter(Boolean).join(" · ");
        const path = [scene.name, names.get(item.parent)].filter(Boolean).join(" / ");
        entries.push({ scene: scene.id, id: item.id, name: item.name, path, tags, kind,
          label: normalize(item.name), terms: normalize([kind, path, tags, item.name, "#" + item.id].join(" ")) });
      }
    }
  }
  return entries;
}

export function findObjects(entries, query, current) {
  const text = normalize(query);
  const words = text.split(/\s+/);
  const rank = item => (item.label === text ? 0 : item.label.startsWith(text) ? 2 : 4)
    + Number(item.scene !== current);
  return entries.filter(item => words.every(word => /^#\d+$/.test(word)
    ? item.id === Number(word.slice(1)) : item.terms.includes(word)))
    .sort((a, b) => rank(a) - rank(b));
}
