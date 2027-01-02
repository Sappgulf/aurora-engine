import React from "react";
import { AnimationFields } from "./AnimationFields.jsx";
import { componentNames, defaults, groundNames, plantNames, shapeNames, soundNames, surfaceNames } from "./catalog.js";
import { ColorField, Field, Select, Toggle, VectorField } from "./fields.jsx";
import { Icon } from "./icons.jsx";

const eventNames = {
  enter: "Player enters", exit: "Player leaves", use: "Player presses Use (F)", start: "Game starts", timer: "Every few seconds",
  signal: "Signal is received", defeated: "This is defeated",
};
const comparisons = { equal: "is", not_equal: "is not", at_least: "is at least", at_most: "is at most" };
const actions = {
  message: ["Show a message", { text: "Hello!" }],
  move: ["Slide an object", { offset: [0, 3, 0], seconds: 1 }],
  show: ["Show an object", {}],
  hide: ["Hide an object", {}],
  set: ["Set a variable", { variable: "keys", value: 1 }],
  add: ["Add to a variable", { variable: "keys", value: 1 }],
  signal: ["Send a signal", { name: "switch" }],
  play_sound: ["Play a sound", { sound: "coin" }],
  teleport: ["Move player to an object", { target: "" }],
  damage: ["Hurt or heal the player", { amount: 1 }],
  checkpoint: ["Save a checkpoint", {}],
  win: ["Win the game", { text: "You made it!" }],
  lose: ["Lose the game", { text: "Game over" }],
};
const actionNames = Object.fromEntries(Object.entries(actions).map(([key, [name]]) => [key, name]));

/** Replaces, or with `undefined` removes, one entry of a list. */
const swap = (list, at, next) => next === undefined ? list.filter((_, i) => i !== at) : list.map((old, i) => i === at ? next : old);
const without = (value, field) => { const { [field]: _, ...rest } = value; return rest; };

function RemoveButton({ label, onClick, disabled }) {
  return <button type="button" className="icon-button" title={label} aria-label={label} onClick={onClick} disabled={disabled}><Icon name="close" size={12}/></button>;
}

function ObjectSelect({ name, value, objects, change, disabled, own }) {
  const names = [...new Set(objects.map((item) => item.name))];
  return <label className="field"><span>{name}</span><select aria-label={name} value={value ?? ""} disabled={disabled} onChange={(event) => change(event.target.value || undefined)}>
    {own ? <option value="">This object</option> : <option value="" disabled>Choose…</option>}
    {value && !names.includes(value) && <option value={value}>{value} (missing)</option>}
    {names.map((item) => <option key={item} value={item}>{item}</option>)}
  </select></label>;
}

function ActionFields({ value, change, disabled, objects, scenes }) {
  const number = (field, name, step = 1) => <Field type="number" name={name} step={step} value={value[field]} disabled={disabled} change={(next) => change({ ...value, [field]: next })} />;
  const text = (field, name, optional) => <Field name={name} value={value[field] ?? ""} maxLength={80} optional={optional} disabled={disabled} change={(next) => change({ ...value, [field]: next })} />;
  const target = (own = true) => <ObjectSelect name="Object" own={own} value={value.target} objects={objects} disabled={disabled}
    change={(next) => change(next ? { ...value, target: next } : without(value, "target"))} />;
  switch (value.action) {
    case "message": return <>
      {text("text", "Text")}
      <p className="hint">{Array.from(value.text ?? "").length}/80 characters</p>
    </>;
    case "set": case "add": return <>{text("variable", "Variable")}{number("value", value.action === "set" ? "Value" : "Amount")}</>;
    case "signal": return text("name", "Signal");
    case "show": case "hide": return target();
    case "teleport": return target(false);
    case "move": return <>{target()}<VectorField name="By" value={value.offset} disabled={disabled} change={(offset) => change({ ...value, offset })} />{number("seconds", "Seconds", .1)}</>;
    case "damage": return number("amount", "Damage (− heals)", .5);
    case "play_sound": return <Select name="Sound" value={value.sound} options={soundNames} disabled={disabled} change={(sound) => change({ ...value, sound })} />;
    case "win": return <>{text("text", "Text", true)}<SceneSelect value={value} change={change} scenes={scenes} disabled={disabled} /></>;
    case "lose": return text("text", "Text", true);
    default: return null;
  }
}

function SceneSelect({ value, change, scenes, disabled }) {
  return <label className="field"><span>Continue in</span><select aria-label="Continue in" value={value.scene ?? ""} disabled={disabled}
    onChange={(event) => change(event.target.value ? { ...value, scene: Number(event.target.value) } : without(value, "scene"))}>
    <option value="">Nothing: finish here</option>
    {scenes.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}</select></label>;
}

function Rule({ rule, index, change, disabled, objects, scenes }) {
  const conditions = rule.if ?? [];
  const setWhen = (when) => change({ ...rule, when });
  const setConditions = (next) => change(next.length ? { ...rule, if: next } : without(rule, "if"));
  return <div className="rule">
    <div className="rule-head"><strong>Rule {index + 1}</strong><RemoveButton label={`Remove rule ${index + 1}`} disabled={disabled} onClick={() => change(undefined)} /></div>
    <Select name="When" value={rule.when.event} options={eventNames} disabled={disabled}
      change={(event) => setWhen({ event, ...(event === "timer" && { seconds: 5 }), ...(event === "signal" && { name: "switch" }) })} />
    {rule.when.event === "timer" && <Field type="number" name="Seconds" min={.1} max={3600} step={.5} value={rule.when.seconds} disabled={disabled} change={(seconds) => setWhen({ event: "timer", seconds })} />}
    {rule.when.event === "signal" && <Field name="Signal" value={rule.when.name} maxLength={80} disabled={disabled} change={(name) => setWhen({ event: "signal", name })} />}
    {conditions.map((condition, at) => <div className="condition" key={at}><span>If</span>
      <Bare label="Variable" value={condition.variable} disabled={disabled} change={(variable) => setConditions(swap(conditions, at, { ...condition, variable }))} />
      <select aria-label="Comparison" value={condition.is} disabled={disabled} onChange={(event) => setConditions(swap(conditions, at, { ...condition, is: event.target.value }))}>
        {Object.entries(comparisons).map(([key, name]) => <option key={key} value={key}>{name}</option>)}</select>
      <Bare label="Value" type="number" value={condition.value} disabled={disabled} change={(value) => setConditions(swap(conditions, at, { ...condition, value }))} />
      <RemoveButton label="Remove condition" disabled={disabled} onClick={() => setConditions(swap(conditions, at))} />
    </div>)}
    {rule.do.map((action, at) => <div className="rule-action" key={at}>
      <div className="rule-head"><select aria-label="Action" value={action.action} disabled={disabled}
        onChange={(event) => change({ ...rule, do: swap(rule.do, at, { action: event.target.value, ...actions[event.target.value][1],
          ...(event.target.value === "teleport" && { target: objects[0]?.name ?? "" }) }) })}>
        {Object.entries(actionNames).map(([key, name]) => <option key={key} value={key}>{name}</option>)}</select>
        <RemoveButton label="Remove action" disabled={disabled || rule.do.length < 2} onClick={() => change({ ...rule, do: swap(rule.do, at) })} /></div>
      <ActionFields value={action} objects={objects} scenes={scenes} disabled={disabled} change={(next) => change({ ...rule, do: swap(rule.do, at, next) })} />
    </div>)}
    <div className="rule-buttons">
      <button type="button" className="text-button" disabled={disabled} onClick={() => change({ ...rule, do: [...rule.do, { action: "message", text: "Hello!" }] })}>+ Action</button>
      <button type="button" className="text-button" disabled={disabled} onClick={() => setConditions([...conditions, { variable: "score", is: "at_least", value: 1 }])}>+ Condition</button>
      <label className="once"><Toggle value={Boolean(rule.once)} disabled={disabled} change={(once) => change(once ? { ...rule, once } : without(rule, "once"))} /> Only once</label>
    </div>
  </div>;
}

function Bare({ label, ...props }) {
  return <Field name={label} {...props} />;
}

function Layer({ layer, change, disabled }) {
  const number = (field, name, min, max, step) => <Field type="number" name={name} min={min} max={max} step={step} value={layer[field]} disabled={disabled} change={(next) => change({ ...layer, [field]: next })} />;
  return <div className="rule">
    <div className="rule-head"><strong>{plantNames[layer.plant]}</strong><RemoveButton label={`Remove ${plantNames[layer.plant].toLowerCase()}`} disabled={disabled} onClick={() => change(undefined)} /></div>
    <Select name="Plant" value={layer.plant} options={plantNames} disabled={disabled} change={(plant) => change({ ...layer, plant })} />
    {number("density", "Per 10 × 10 m", 0, 400, 1)}{number("scale", "Size", .05, 20, .1)}{number("seed", "Variation", 0, 9999, 1)}
    <Select name="Grows on" value={layer.ground ?? ""} options={{ "": "Where it fits", ...groundNames }} disabled={disabled}
      change={(ground) => change(ground ? { ...layer, ground } : without(layer, "ground"))} />
  </div>;
}

export function ComponentFields({ animation, type, value, change, disabled, scenes = [], objects = [], sounds = [], brush, send }) {
  const number = (field, name, min, max, step) => <Field key={field} type="number" name={name} min={min} max={max} step={step}
    value={value[field]} change={(next) => change({ ...value, [field]: next })} disabled={disabled} />;
  const color = (name) => <ColorField name={name} value={value.color} change={(next) => change({ ...value, color: next })} disabled={disabled} />;
  const choice = (field, name, options, fallback) => <Select name={name} value={value[field] ?? fallback} options={options} disabled={disabled} change={(next) => change({ ...value, [field]: next })} />;
  switch (type) {
    case "mesh": return <>
      {choice("shape", "Shape", shapeNames)}{choice("surface", "Surface", surfaceNames, "plain")}{color("Base color")}
      {number("roughness", "Roughness", .04, 1, .01)}
      {!["water","river","waterfall"].includes(value.surface) && number("metallic", "Metallic", 0, 1, .01)}
      {number("emission", "Emission", 0, 8, .1)}
      {value.surface==="water" && <p className="hint">A level plane supports swimming and floats dynamic props. Tilted planes and other shapes use the look only.</p>}
      {value.surface==="river" && <p className="hint">A level plane carries swimmers and props toward local −Z. Rotate around Y to turn the current.</p>}
      {value.surface==="waterfall" && value.shape==="plane" && <>
        <Field type="number" name="Waterfall strength (%)" min={0} max={300} step={5}
          value={Math.round((value.waterfall_strength ?? 1) * 100)} disabled={disabled}
          change={percent=>change({...value,waterfall_strength:percent / 100})} />
        <p className="hint">100% is standard flow. 0% turns off the push and impact effects. Tilt local −Z downhill and add level water at the foot for a plunge pool.</p>
      </>}
    </>;
    case "rules": return <>
      {value.map((rule, at) => <Rule key={at} rule={rule} index={at} objects={objects} scenes={scenes} disabled={disabled}
        change={(next) => { const rules = swap(value, at, next); change(rules.length ? rules : null); }} />)}
      <button type="button" className="object-action" disabled={disabled} onClick={() => change([...value, ...defaults.rules])}>+ Add rule</button>
    </>;
    case "scatter": return <>
      {value.map((layer, at) => <Layer key={at} layer={layer} disabled={disabled}
        change={(next) => { const layers = swap(value, at, next); change(layers.length ? layers : null); }} />)}
      <button type="button" className="object-action" disabled={disabled} onClick={() => change([...value,
        { ...defaults.scatter[0], plant: "tree", density: 1, seed: value.length + 1 }])}>+ Add plants</button>
    </>;
    case "terrain": return <>
      <p className="hint">{value.size} × {value.size} m. {brush ? "Drag in the viewport. Shift reverses." : "Pick a brush, then drag on the ground."}</p>
      <BrushTools brush={brush} send={send} disabled={disabled} />
    </>;
    case "body": return <>
      {choice("kind", "Behavior", { dynamic: "Dynamic: falls and gets pushed", solid: "Solid: never pushed", none: "None: passes through" })}
      {value.kind === "dynamic" && number("mass", "Mass (kg)", .01, 10000, .5)}
      {value.kind !== "none" && <>{number("friction", "Friction", 0, 2, .05)}{number("bounce", "Bounce", 0, 1, .05)}</>}
    </>;
    case "player": return <>
      {choice("view", "Camera", { third: "Third person", first: "First person" })}
      {number("speed", "Speed (m/s)", .1, 50, .5)}{number("jump", "Jump height (m)", 0, 50, .1)}{number("height", "Body height (m)", .4, 20, .1)}
    </>;
    case "health": return number("max", "Full health", .1, 10000, 1);
    case "enemy": return <>
      {number("speed", "Speed (m/s)", 0, 50, .1)}{number("sight", "Notices within (m)", 0, 500, 1)}
      {number("damage", "Damage", 0, 10000, .5)}{number("height", "Body height (m)", .4, 20, .1)}
      <p className="hint">Chases the player. Jumping on it defeats it.</p>
    </>;
    case "trigger": return <>
      {choice("action", "When entered", { collect: "Collect for points", launch: "Launch upward", respawn: "Return to start", goal: "Reach goal" })}
      {value.action === "collect" && number("points", "Points", 0, 1000000, 1)}
      {value.action === "launch" && number("height", "Launch height (m)", .1, 100, .5)}
      {value.action === "goal" && <SceneSelect value={value} change={change} scenes={scenes} disabled={disabled} />}
      <Field name="Message" value={value.message ?? ""} maxLength={80} optional change={(message) => change({ ...value, message })} disabled={disabled} />
      <p className="hint">{value.action === "goal" && !value.scene
        ? "Shown on the finish screen. Leave empty for the default."
        : "Shown during play when the trigger fires."} {Array.from(value.message ?? "").length}/80 characters.</p>
    </>;
    case "particles": return <>
      {choice("look", "Look", { glow: "Glowing points", fire: "Flames", smoke: "Smoke" }, "glow")}
      {color("Particle color")}{number("glow", "Glow", 0, 8, .1)}{number("rate", "Per second", .1, 400, 5)}{number("lifetime", "Lifetime (s)", .1, 20, .1)}
      {number("speed", "Speed (m/s)", 0, 50, .1)}{number("spread", "Spread (degrees)", 0, 180, 1)}{number("size", "Size (m)", .01, 10, .01)}{number("gravity", "Gravity", -50, 50, .1)}
    </>;
    case "sound": return <>
      <label className="field"><span>Sound</span><select aria-label="Sound" value={value.file ? `file:${value.file}` : value.kind} disabled={disabled} onChange={(event) => {
        const [kind, file] = event.target.value.split(":");
        change(file ? { ...value, file: Number(file) } : { ...without(value, "file"), kind });
      }}>
        {Object.entries(soundNames).map(([key, name]) => <option key={key} value={key}>{name}</option>)}
        {sounds.length > 0 && <optgroup label="Imported">{sounds.map((item) => <option key={item.id} value={`file:${item.id}`}>{item.name}</option>)}</optgroup>}
      </select></label>
      {number("volume", "Volume", 0, 1, .05)}{number("range", "Heard within (m)", 0, 1000, 1)}
      <p className="hint">0 m plays everywhere, for music.</p>
    </>;
    case "animator": return <AnimationFields {...animation} {...{ value, change, disabled, send }}/>;
    case "light": return <>{color("Light color")}{number("intensity", "Intensity", 0, 12, .1)}</>;
    case "point_light": return <>{color("Light color")}{number("intensity", "Intensity", 0, 500, 1)}{number("range", "Range", .1, 200, .5)}
      <label className="field"><span>Shadows</span><Toggle value={Boolean(value.shadows)} disabled={disabled} change={(shadows) => change({ ...value, shadows })} /></label></>;
    case "motion": return <>
      <VectorField name="Travel" value={value.offset} change={(offset) => change({ ...value, offset })} disabled={disabled} />
      {number("period", "Seconds per cycle", .1, 600, .1)}{number("phase", "Start point", 0, 1, .05)}
    </>;
    case "camera": return number("fov", "Field of view", 15, 100, 1);
    case "spin": return number("degrees_per_second", "Degrees per second", -720, 720, 1);
    default: return <p className="hint">{componentNames[type] ?? type}</p>;
  }
}

const brushNames = { raise: "Raise", lower: "Lower", smooth: "Smooth", flatten: "Flatten", paint: "Paint" };
const firstBrush = { mode: "raise", radius: 4, strength: .5, ground: "dirt" };

function BrushTools({ brush, send, disabled }) {
  const current = { ...firstBrush, ...brush };
  const set = (change) => send("brush", { ...current, ...change });
  return <>
    <div className="brushes" role="group" aria-label="Terrain brush">{Object.entries(brushNames).map(([mode, name]) =>
      <button key={mode} type="button" aria-pressed={brush?.mode === mode} disabled={disabled} onClick={() => brush?.mode === mode ? send("brush", null) : set({ mode })}>{name}</button>)}</div>
    {brush && <>
      {brush.mode === "paint" && <Select name="Ground" value={current.ground} options={groundNames} disabled={disabled} change={(ground) => set({ ground })} />}
      <label className="field"><span>Brush size</span><input aria-label="Brush size" type="range" min={.5} max={30} step={.5} value={current.radius} disabled={disabled} onChange={(event) => set({ radius: Number(event.target.value) })} /></label>
      <label className="field"><span>Strength</span><input aria-label="Brush strength" type="range" min={.05} max={1} step={.05} value={current.strength} disabled={disabled} onChange={(event) => set({ strength: Number(event.target.value) })} /></label>
    </>}
  </>;
}

/** Reminder over the viewport while dragging sculpts instead of selecting. */
export function BrushBar({ brush, send }) {
  return <div className="brush-bar"><strong>{brushNames[brush.mode]}</strong> <span>{brush.radius} m brush</span>
    <button type="button" onClick={() => send("brush", null)}>Done</button></div>;
}

/** Nodes for a landscape; `hills` is how high it rolls. */
export function newLandscape(size = 120, resolution = 129) {
  const zeros = (bytes) => btoa("\0".repeat(bytes));
  return { name: "Landscape", transform: { position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1] }, components: {
    terrain: { size, resolution, heights: zeros(resolution * resolution * 2), ground: zeros(resolution * resolution) },
    scatter: [
      { plant: "grass", density: 45, scale: 1, seed: 1 }, { plant: "flowers", density: 5, scale: 1, seed: 2 }, { plant: "tree", density: .8, scale: 1.3, seed: 3 },
      { plant: "pine", density: .5, scale: 1.5, seed: 4 }, { plant: "bush", density: .8, scale: 1, seed: 5 }, { plant: "rock", density: .5, scale: 1.2, seed: 6 },
    ],
  } };
}
