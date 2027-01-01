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

/** Serialize the inspector's scalar intent, not a stale React transform.
 * A transaction reads the actual viewport document, submits one correlated
 * edit, then waits for its own frame acknowledgement before another starts.
 * Only the revisions acknowledged by this same selection/generation chain
 * may be crossed by already-queued input. */
export function createTransformAxisQueue(read, transact) {
  let epoch = 0, accepted = null;
  function invalidate() { epoch++; accepted = null; }
  const changed = () => new Error("The viewport or selection changed. Pending transform edit cancelled; try again.");
  const sameContext = (a,b) => a && b && a.generation === b.generation && a.scene === b.scene && a.selection === b.selection;
  return {invalidate, submit(intent) {
    const origin = read(false), ticket = epoch;
    if (!origin || origin.generation == null || origin.scene !== intent.scene || origin.selection !== intent.id || !Number.isSafeInteger(origin.revision))
      return Promise.reject(changed());
    return transact(origin, async commit => {
      try {
        const current = read(true);
        const continuation = accepted && sameContext(origin,accepted) && accepted.revision === current?.revision
          && origin.revision >= accepted.from && origin.revision <= accepted.revision;
        if (ticket !== epoch || !sameContext(origin,current) || !current.transform
          || (current.revision !== origin.revision && !continuation)) throw changed();
        const {property,axis,value,linked} = intent;
        if (!["position","rotation","scale"].includes(property) || !Number.isInteger(axis) || axis < 0 || axis > 2 || !Number.isFinite(value))
          throw new Error("Invalid transform axis.");
        const transform = current.transform;
        const vector = linked && property === "scale" ? scaleTogether(transform.scale,axis,value)
          : transform[property].map((old,index)=>index === axis ? value : old);
        if (!vector || (property === "scale" && vector.some(v=>v < .01 || v > 1000)))
          throw new Error("Every scale axis must stay between 0.01 and 1,000.");
        const reply = await commit({op:"set_transform",id:intent.id,transform:{...transform,[property]:vector}});
        if (ticket === epoch) {
          const after = read(false);
          // Direct viewport controls can still run while an edit is in flight.
          // Do not let a later queued axis borrow a revision they changed.
          if (sameContext(current,after) && reply.state.revision === after.revision
            && (after.revision === current.revision || after.revision === current.revision + 1)) {
            accepted = {...after,from:continuation ? accepted.from : current.revision};
          } else invalidate();
        }
        return true;
      } catch (error) {
        if (ticket === epoch) invalidate();
        throw error;
      }
    }).catch(error => {
      // The dispatcher can fail before entering the transaction (e.g. the
      // viewport stops drawing). It must also close the captured chain.
      if (ticket === epoch) invalidate();
      throw error;
    });
  }};
}
