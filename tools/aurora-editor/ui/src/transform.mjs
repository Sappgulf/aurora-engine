export function scaleTogether(scale, axis, next) {
  const ratio = next / scale[axis];
  const result = scale.map((value, index) => index === axis ? next : value * ratio);
  // Reject the whole edit at the engine limits. Clamping one axis distorts the model.
  return result.every(value => value >= 0.01 && value <= 1000) ? result : null;
}

export function applyTransform(current, source, part) {
  const keys = part === "all" ? ["position", "rotation", "scale"] : [part];
  if (keys.every(key => current[key].every((value, index) => value === source[key][index]))) return null;
  return Object.fromEntries(Object.entries(current).map(([key, vector]) =>
    [key, keys.includes(key) ? source[key] : vector]));
}
