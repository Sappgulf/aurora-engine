// Writes the built-in animated character: a small robot explorer made of
// smooth parts, with idle, walk, run, and jump clips. Run with:
//   node scripts/make-explorer.mjs
import { writeFileSync } from "node:fs";

const out = new URL("../tools/aurora-editor/player/explorer.glb", import.meta.url);
const chunks = [], bufferViews = [], accessors = [];
let size = 0;
function store(array, type, bounds) {
  const bytes = Buffer.from(array.buffer);
  bufferViews.push({ buffer: 0, byteOffset: size, byteLength: bytes.length });
  chunks.push(bytes);
  size += bytes.length;
  const width = { SCALAR: 1, VEC3: 3, VEC4: 4 }[type];
  const accessor = { bufferView: bufferViews.length - 1, type, count: array.length / width,
    componentType: array instanceof Uint32Array ? 5125 : 5126 };
  if (bounds) {
    accessor.min = Array(width).fill(Infinity);
    accessor.max = Array(width).fill(-Infinity);
    array.forEach((v, i) => { accessor.min[i % width] = Math.min(accessor.min[i % width], v); accessor.max[i % width] = Math.max(accessor.max[i % width], v); });
  }
  return accessors.push(accessor) - 1;
}

// A superellipsoid: `edge` 1 is an ellipsoid, small values approach a box.
function blob([w, h, d], [x, y, z], edge = 0.45, rings = 10, sides = 16) {
  const curve = (v, e) => Math.sign(v) * Math.abs(v) ** e;
  const positions = [], normals = [], indices = [];
  for (let ring = 0; ring <= rings; ring++) {
    const up = -Math.PI / 2 + Math.PI * ring / rings;
    for (let side = 0; side <= sides; side++) {
      const around = 2 * Math.PI * side / sides;
      const at = (e) => [curve(Math.cos(up), e) * curve(Math.cos(around), e), curve(Math.sin(up), e), curve(Math.cos(up), e) * curve(Math.sin(around), e)];
      const p = at(edge), n = at(2 - edge);
      positions.push(p[0] * w / 2 + x, p[1] * h / 2 + y, p[2] * d / 2 + z);
      const normal = [n[0] / w, n[1] / h, n[2] / d], length = Math.hypot(...normal) || 1;
      normals.push(...normal.map((v) => v / length));
      if (ring < rings && side < sides) {
        const a = ring * (sides + 1) + side, b = a + sides + 1;
        indices.push(a, b, a + 1, a + 1, b, b + 1);
      }
    }
  }
  return { positions, normals, indices };
}

const materials = [
  { name: "Shell", color: [0.86, 0.88, 0.9], metallic: 0.1, roughness: 0.35 },
  { name: "Accent", color: [0.95, 0.36, 0.1], metallic: 0.1, roughness: 0.4 },
  { name: "Joints", color: [0.06, 0.07, 0.09], metallic: 0.5, roughness: 0.5 },
  { name: "Visor", color: [0.02, 0.05, 0.07], metallic: 0.2, roughness: 0.08, glow: [0.05, 0.75, 0.95] },
].map(({ name, color, metallic, roughness, glow }) => ({ name, emissiveFactor: glow ?? [0, 0, 0],
  pbrMetallicRoughness: { baseColorFactor: [...color, 1], metallicFactor: metallic, roughnessFactor: roughness } }));

const meshes = [], nodes = [];
function node(name, translation, shapes, children = []) {
  const primitives = Object.entries(Object.groupBy(shapes, (shape) => shape[0])).map(([material, list]) => {
    const merged = { positions: [], normals: [], indices: [] };
    for (const [, dimensions, center, edge] of list) {
      const part = blob(dimensions, center, edge);
      const base = merged.positions.length / 3;
      merged.positions.push(...part.positions);
      merged.normals.push(...part.normals);
      merged.indices.push(...part.indices.map((i) => i + base));
    }
    return { material: Number(material), indices: store(new Uint32Array(merged.indices), "SCALAR"),
      attributes: { POSITION: store(new Float32Array(merged.positions), "VEC3", true), NORMAL: store(new Float32Array(merged.normals), "VEC3") } };
  });
  const entry = { name, translation, children: children.length ? children : undefined };
  if (primitives.length) entry.mesh = meshes.push({ name, primitives }) - 1;
  return nodes.push(entry) - 1;
}

// Faces -Z and stands 1.8 units tall around the origin, like a player.
const limb = {};
for (const [side, x] of [["Left", -1], ["Right", 1]]) {
  limb[`shin${side}`] = node(`Shin${side}`, [0, -0.36, 0], [[0, [0.17, 0.36, 0.19], [0, -0.2, 0]], [2, [0.14, 0.14, 0.14], [0, 0, 0], 1], [1, [0.19, 0.12, 0.31], [0, -0.4, -0.05]]]);
  limb[`thigh${side}`] = node(`Thigh${side}`, [x * 0.13, -0.08, 0], [[0, [0.19, 0.34, 0.2], [0, -0.19, 0]]], [limb[`shin${side}`]]);
  limb[`hand${side}`] = node(`Forearm${side}`, [0, -0.28, 0], [[0, [0.13, 0.26, 0.14], [0, -0.14, 0]], [2, [0.11, 0.11, 0.11], [0, 0, 0], 1], [1, [0.13, 0.12, 0.13], [0, -0.3, 0], 0.7]]);
  limb[`arm${side}`] = node(`Arm${side}`, [x * 0.29, 0.38, 0], [[2, [0.17, 0.17, 0.17], [0, 0, 0], 1], [0, [0.13, 0.24, 0.14], [0, -0.14, 0]]], [limb[`hand${side}`]]);
}
const head = node("Head", [0, 0.56, 0], [[0, [0.42, 0.36, 0.38], [0, 0.17, 0], 0.55], [3, [0.33, 0.17, 0.1], [0, 0.17, -0.165], 0.5], [2, [0.14, 0.1, 0.14], [0, -0.02, 0], 1], [1, [0.05, 0.13, 0.05], [0.17, 0.37, 0.03], 1]]);
const torso = node("Torso", [0, 0.06, 0], [[0, [0.42, 0.44, 0.27], [0, 0.27, 0]], [1, [0.3, 0.34, 0.16], [0, 0.29, 0.19]], [3, [0.12, 0.05, 0.05], [0, 0.34, -0.125], 0.6]], [head, limb.armLeft, limb.armRight]);
const hips = node("Hips", [0, 0.02, 0], [[2, [0.32, 0.17, 0.23], [0, 0, 0]]], [torso, limb.thighLeft, limb.thighRight]);
const root = node("Explorer", [0, 0, 0], [], [hips]);

const turn = (x, y = 0, z = 0) => {
  const [a, b, c] = [x, y, z].map((v) => v * Math.PI / 360);
  const [sx, cx, sy, cy, sz, cz] = [Math.sin(a), Math.cos(a), Math.sin(b), Math.cos(b), Math.sin(c), Math.cos(c)];
  return [sx * cy * cz + cx * sy * sz, cx * sy * cz - sx * cy * sz, cx * cy * sz + sx * sy * cz, cx * cy * cz - sx * sy * sz];
};
function clip(name, seconds, frames, pose) {
  const times = Float32Array.from({ length: frames + 1 }, (_, i) => i * seconds / frames);
  const input = store(times, "SCALAR", true);
  const tracks = new Map();
  for (let i = 0; i <= frames; i++) {
    const { height = 0, ...turns } = pose(i / frames);
    const at = nodes[hips].translation;
    for (const [target, path, value] of [[hips, "translation", [at[0], at[1] + height, at[2]]], ...Object.entries(turns).map(([key, angles]) => [{ torso, head, hips, ...limb }[key], "rotation", turn(...angles)])]) {
      const key = `${target} ${path}`;
      if (!tracks.has(key)) tracks.set(key, { target, path, values: [] });
      tracks.get(key).values.push(...value);
    }
  }
  const samplers = [], channels = [];
  for (const { target, path, values } of tracks.values()) {
    samplers.push({ input, output: store(new Float32Array(values), path === "rotation" ? "VEC4" : "VEC3") });
    channels.push({ sampler: samplers.length - 1, target: { node: target, path } });
  }
  return { name, samplers, channels };
}
const wave = (t, shift = 0) => Math.sin((t + shift) * 2 * Math.PI);
const stride = (reach, knee, arms, lean, bounce) => (t) => ({
  height: -Math.abs(wave(t)) * bounce,
  hips: [0, wave(t) * 6, 0], torso: [-lean, -wave(t) * 10, 0], head: [lean * 0.7, wave(t) * 4, 0],
  thighLeft: [wave(t) * reach + lean * 0.4, 0, 0], thighRight: [-wave(t) * reach + lean * 0.4, 0, 0],
  shinLeft: [-knee * Math.max(0.12, wave(t, 0.25)), 0, 0], shinRight: [-knee * Math.max(0.12, wave(t, 0.75)), 0, 0],
  armLeft: [-wave(t) * arms, 0, -6], armRight: [wave(t) * arms, 0, 6],
  handLeft: [lean * 3 + 14, 0, 0], handRight: [lean * 3 + 14, 0, 0],
});
const animations = [
  clip("Idle", 3, 24, (t) => ({ height: wave(t) * 0.008 - 0.008, torso: [wave(t) * 1.2, 0, 0], head: [-wave(t) * 1.5, wave(t, 0.1) * 7, 0],
    hips: [0, 0, 0], thighLeft: [0, 0, 0], thighRight: [0, 0, 0], shinLeft: [0, 0, 0], shinRight: [0, 0, 0],
    armLeft: [wave(t) * 2, 0, -7 - wave(t) * 1.5], armRight: [wave(t) * 2, 0, 7 + wave(t) * 1.5], handLeft: [9, 0, 0], handRight: [9, 0, 0] })),
  clip("Walk", 0.95, 20, stride(27, 38, 24, 3, 0.035)),
  clip("Run", 0.62, 20, stride(46, 82, 48, 11, 0.06)),
  clip("Jump", 0.5, 8, (t) => { const tuck = Math.min(1, t * 2.5); return {
    height: 0, hips: [0, 0, 0], torso: [-7 * tuck, 0, 0], head: [5 * tuck, 0, 0], thighLeft: [48 * tuck, 0, 0], thighRight: [8 * tuck, 0, 0],
    shinLeft: [-66 * tuck, 0, 0], shinRight: [-34 * tuck, 0, 0], armLeft: [-22 * tuck, 0, -38 * tuck - 6], armRight: [30 * tuck, 0, 38 * tuck + 6], handLeft: [24, 0, 0], handRight: [24, 0, 0] }; }),
];

const json = Buffer.from(JSON.stringify({ asset: { version: "2.0", generator: "Aurora make-explorer" }, scene: 0, scenes: [{ nodes: [root] }],
  nodes, meshes, materials, animations, buffers: [{ byteLength: size }], bufferViews, accessors }));
const padded = Buffer.concat([json, Buffer.alloc((4 - json.length % 4) % 4, 32)]);
const header = (length, kind) => { const b = Buffer.alloc(8); b.writeUInt32LE(length, 0); b.writeUInt32LE(kind, 4); return b; };
const top = Buffer.alloc(12);
top.writeUInt32LE(0x46546c67, 0); top.writeUInt32LE(2, 4); top.writeUInt32LE(12 + 8 + padded.length + 8 + size, 8);
writeFileSync(out, Buffer.concat([top, header(padded.length, 0x4e4f534a), padded, header(size, 0x004e4942), ...chunks]));
console.log(`Wrote ${out.pathname}`);
