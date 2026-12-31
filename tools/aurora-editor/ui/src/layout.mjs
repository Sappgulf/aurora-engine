// All coordinates are local to one parent. Use the player's f32 precision
// before previewing so tiny increments can't silently stack identical copies.
export const axes = ["X", "Y", "Z"];
export const modes = ["Row", "Grid", "Ring", "Align", "Distribute"];
export const initialLayout = { mode:"Row", plane:"XZ", axis:"X", columns:4, rows:3, spacing:2, depth:2, radius:4 };

export function subtreeSize(scene, source) {
  const ids = new Set([source.id]);
  let previous = 0;
  while (previous !== ids.size) {
    previous = ids.size;
    for (const item of scene.entities) if (ids.has(item.parent)) ids.add(item.id);
  }
  return ids.size;
}

export function pattern(source, options, available, size) {
  const { mode, plane, axis } = options;
  const grid = mode === "Grid", ring = mode === "Ring";
  const cols = Number(options.columns), rows = grid ? Number(options.rows) : 1;
  const count = cols * rows;
  if (!Number.isInteger(cols) || cols < (ring ? 3 : 2) || (grid && (!Number.isInteger(rows) || rows < 2)) || count > 101) {
    return {error: "Use whole counts, at least two per direction or three around a ring. Maximum 100 copies."};
  }
  const added = (count - 1) * size;
  if (added > available) return {error: `This adds ${added} objects including children. Only ${available} slots remain.`};
  const step = Number(ring ? options.radius : options.spacing), depth = Number(options.depth);
  if (!Number.isFinite(step) || !step || (ring && step < 0) || (grid && (!Number.isFinite(depth) || !depth))) {
    return {error: ring ? "Enter a positive radius." : "Spacing must be nonzero. Negative values reverse direction."};
  }
  const i = axes.indexOf(mode === "Row" ? axis : plane[0]), j = axes.indexOf(plane[1]);
  const start = source.transform.position;
  const positions = [];
  const used = new Set([start.map(Math.fround).join()]);
  for (let n = 1; n < count; n++) {
    const position = [...start];
    if (ring) {
      // The selected root sits on the rim. The center is one radius behind it.
      const angle = n * 2 * Math.PI / count;
      position[i] += step * (Math.cos(angle) - 1);
      position[j] += step * (Math.abs(Math.sin(angle)) < 1e-12 ? 0 : Math.sin(angle));
    } else {
      position[i] += (n % cols) * step;
      if (grid) position[j] += Math.floor(n / cols) * depth;
    }
    const point = position.map(Math.fround);
    if (!point.every(value => Math.abs(value) <= 10000)) return {error:"Keep every coordinate between −10,000 and 10,000."};
    if (used.has(point.join())) return {error:"Copies overlap at this precision. Increase the spacing or radius."};
    used.add(point.join());
    positions.push(point);
  }
  return { added, positions, command:{op:"pattern", id:source.id, positions} };
}

export function arrange(source, others, mode, axis) {
  const spread = mode === "Distribute";
  if (!others.length || (spread && others.length < 2)) return {error: spread ? "Choose at least two more objects." : "Choose another object."};
  if (others.length > 511) return {error:"Choose up to 511 other objects at once."};
  const items = [source, ...others];
  if (others.some(item => item.parent !== source.parent)) return {error:"Choose objects with the same parent."};
  const i = axes.indexOf(axis);
  const at = item => item.transform.position[i];
  if (spread) items.sort((a,b) => at(a) - at(b) || a.id - b.id);
  const first = at(items[0]), span = at(items.at(-1)) - first;
  if (spread && !span) return {error:"The endpoints coincide. Choose another axis."};
  const commands = [], points = [];
  for (const [index, item] of items.entries()) {
    const position = [...item.transform.position];
    if (!spread) position[i] = first;
    else if (index > 0 && index < items.length - 1) position[i] = Math.fround(first + span * index / (items.length - 1));
    if (spread && index && Math.fround(position[i]) <= Math.fround(points[index - 1].position[i])) {
      return {error:"These endpoints are too close for distinct positions. Increase their separation."};
    }
    const changed = Math.fround(at(item)) !== Math.fround(position[i]);
    points.push({item, position, changed});
    if (changed) commands.push({op:"set_transform", id:item.id, transform:{...item.transform, position}});
  }
  return {commands, points};
}
