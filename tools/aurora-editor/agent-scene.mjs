// Pure conversions between the concise objects agents write and the complete
// records the editor stores.
const defaults = {
  mesh: { shape: "cube", color: [.49, .66, .77], roughness: .62, metallic: .1, emission: 0 },
  light: { color: [1, .88, .74], intensity: 3.3 },
  point_light: { color: [1, .78, .52], intensity: 12, range: 8 },
  camera: { fov: 50 },
  spin: { degrees_per_second: 32 },
  motion: { offset: [0, .5, 0], period: 3, phase: 0 },
  body: { kind: "dynamic", mass: 1, friction: .6, bounce: .1 },
  player: { view: "third", speed: 5, jump: 1.4, height: 1.8 },
  health: { max: 3 },
  enemy: { speed: 2.6, sight: 9, damage: 1, height: 1.4 },
  sound: { kind: "fire", volume: .6, range: 12 },
  animator: { speed: 1 },
  trigger: { action: "collect", points: 1, height: 4 },
  particles: { color: [1, .55, .2], glow: 3, rate: 40, lifetime: 1.4, speed: 1.6, spread: 18, size: .12, gravity: -.6 },
};

export function color(value) {
  if (Array.isArray(value)) return value;
  const hex = /^#?([0-9a-f]{6})$/i.exec(value)?.[1];
  if (!hex) throw new Error(`"${value}" is not a color. Use "#rrggbb" or [r,g,b].`);
  return hex.match(/../g).map((channel) => parseInt(channel, 16) / 255);
}

/** Flat ground of this size, or the current one when nothing about it changes. */
function terrain({ size, resolution, ...rest }, current) {
  const [unknown] = Object.keys(rest);
  if (unknown) throw new Error(`terrain: unknown field "${unknown}". Shape it with sculpt_terrain.`);
  const next = { size: size ?? current?.size ?? 100, resolution: resolution ?? current?.resolution ?? 129 };
  if (current?.resolution === next.resolution) return { ...current, size: next.size };
  const zeros = (bytes) => Buffer.alloc(bytes).toString("base64");
  const points = next.resolution ** 2;
  return { ...next, heights: zeros(points * 2), ground: zeros(points) };
}

export function applyComponents(current, changes = {}) {
  const next = { ...current };
  for (const [type, value] of Object.entries(changes)) {
    if (!["model", "rules", "scatter", "terrain"].includes(type) && !defaults[type]) {
      throw new Error(`Unknown component "${type}". Expected: model, rules, terrain, scatter, ${Object.keys(defaults).join(", ")}.`);
    }
    if (value === null) delete next[type];
    else if (type === "rules") next.rules = value;
    else if (type === "scatter") next.scatter = value.map((layer, index) => ({ plant: "grass", density: 45, scale: 1, seed: index + 1, ...layer }));
    else if (type === "terrain") next.terrain = terrain(value, next.terrain);
    else if (type === "model") next.model = value;
    else {
      next[type] = { ...defaults[type], ...next[type], ...value };
      if (value.color !== undefined) next[type].color = color(value.color);
    }
  }
  return next;
}

/** XYZ Euler degrees that aim -Z along `direction`. Matches the engine's convention. */
export function lookRotation(direction) {
  const length = Math.hypot(...direction);
  if (!(length > 1e-6)) throw new Error("look_at must differ from the object's position.");
  const back = direction.map((value) => -value / length);
  const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  let right = cross(Math.abs(back[1]) > .999 ? [0, 0, 1] : [0, 1, 0], back);
  right = right.map((value) => value / Math.hypot(...right));
  const up = cross(back, right);
  return [Math.atan2(-back[1], back[2]), Math.asin(Math.max(-1, Math.min(1, back[0]))), Math.atan2(-up[0], right[0])]
    .map((radians) => radians * 180 / Math.PI);
}

export function transformOf(source, base = { position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1] }) {
  const position = source.position ?? base.position;
  const rotation = source.look_at
    ? lookRotation(source.look_at.map((value, axis) => value - position[axis]))
    : source.rotation ?? base.rotation;
  return { position, rotation, scale: source.scale ?? base.scale };
}

const nodeFields = new Set(["name", "position", "rotation", "scale", "look_at", "components", "prefab", "children"]);

export function nodeSpec(source) {
  // Children are validated here because their schema is recursive.
  const unknown = Object.keys(source).find((key) => !nodeFields.has(key));
  if (unknown) throw new Error(`${source.name ?? "Object"}: unknown field "${unknown}". Expected: ${[...nodeFields].join(", ")}.`);
  if (!source.name) throw new Error("Every object needs a name.");
  return {
    name: source.name, transform: transformOf(source), components: applyComponents({}, source.components),
    prefab: source.prefab ?? null, children: (source.children ?? []).map(nodeSpec),
  };
}

export function subtree(scene, root) {
  const ids = new Set([root]);
  for (let before = 0; before !== ids.size;) {
    before = ids.size;
    for (const item of scene.entities) if (ids.has(item.parent)) ids.add(item.id);
  }
  return ids;
}

export function nodeFromEntity(scene, entity) {
  return {
    name: entity.name, transform: entity.transform, components: entity.components, prefab: entity.prefab ?? null,
    children: scene.entities.filter((item) => item.parent === entity.id).map((item) => nodeFromEntity(scene, item)),
  };
}

export function describeScene(scene) {
  return {
    id: scene.id, name: scene.name, ...(scene.environment && { environment: scene.environment }),
    objects: scene.entities.map(({ id, name, parent, transform, components, prefab }) => ({
      id, name, parent, ...transform, ...(prefab && { prefab }),
      // Packed heights mean nothing to a reader and would fill the reply.
      components: components.terrain ? { ...components, terrain: { size: components.terrain.size, resolution: components.terrain.resolution } } : components,
    })),
  };
}
