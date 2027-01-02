import React, { useEffect, useRef, useState } from "react";

const axisNames = ["X", "Y", "Z"];

export function ValueInput({ value, label, change, disabled, type = "text", min, max, maxLength, optional = false, step = "any" }) {
  const [draft, setDraft] = useState(String(value));
  const cancelled = useRef(false);
  const editVersion = useRef(0), pending = useRef(0), latest = useRef(value);
  latest.current = value;
  useEffect(() => setDraft(String(value)), [value]);
  return <input
    aria-label={label} type={type} min={min} max={max} maxLength={maxLength} step={step} value={draft} disabled={disabled}
    onChange={(event) => { editVersion.current++; setDraft(event.target.value); }}
    onKeyDown={(event) => {
      if (event.nativeEvent.isComposing) return;
      if (event.key === "Enter") event.currentTarget.blur();
      if (event.key === "Escape") { cancelled.current = true; event.currentTarget.blur(); }
    }}
    onBlur={(event) => {
      const next = type === "number" ? event.currentTarget.valueAsNumber : draft.trim();
      // `step` only sizes the arrow buttons; finer typed values are still valid.
      const { badInput, rangeUnderflow, rangeOverflow } = event.currentTarget.validity;
      const commit = !cancelled.current && !badInput && !rangeUnderflow && !rangeOverflow
        && (type === "number" ? Number.isFinite(next) : optional || Boolean(next));
      cancelled.current = false;
      if (commit && (next !== value || pending.current > 0)) {
        const result = change(next);
        if (result?.then) {
          const version = ++editVersion.current;
          pending.current++;
          const settled = ok => {
            pending.current--;
            if (ok === false && editVersion.current === version) setDraft(String(latest.current));
          };
          result.then(settled,()=>settled(false));
          return;
        }
        if (result !== false) return;
      }
      setDraft(String(value));
    }}
  />;
}

export function Toggle({ value, disabled, change, error }) {
  const [checked, setChecked] = useState(value);
  useEffect(() => setChecked(value), [value, error]);
  return <input type="checkbox" checked={checked} disabled={disabled} onChange={event => {
    setChecked(event.target.checked);
    change(event.target.checked);
  }} />;
}

export function Field({ name, ...props }) {
  return <label className="field"><span>{name}</span><ValueInput label={name} {...props} /></label>;
}
export function ColorField({ name, value, change, disabled }) {
  const hex = "#" + value.map((value) => Math.round(value * 255).toString(16).padStart(2, "0")).join("");
  const input = useRef(null);
  useEffect(() => {
    const element = input.current;
    function chosen() {
      const next = element.value;
      if (next !== hex) change(next.slice(1).match(/../g).map((channel) => parseInt(channel, 16) / 255));
    }
    element.addEventListener("change", chosen);
    return () => element.removeEventListener("change", chosen);
  }, [hex, change]);
  return <label className="field"><span>{name}</span><span className="color-field">
    <input ref={input} aria-label={name} type="color" defaultValue={hex} key={hex} disabled={disabled} />
    <span>{hex.toUpperCase()}</span></span></label>;
}

export function VectorField({ name, value, change, disabled, min, action }) {
  return <fieldset className="axes">
    <legend>{name}{action}</legend>
    {axisNames.map((axis, index) => <label key={axis}>
      <span className={`axis axis-${axis.toLowerCase()}`}>{axis}</span>
      <ValueInput label={`${name} ${axis}`} type="number" value={Number(value[index].toFixed(3))} min={min} disabled={disabled}
        change={(next) => change(value.map((old, i) => i === index ? next : old), index)} />
    </label>)}
  </fieldset>;
}


export function Select({ name, value, options, change, disabled }) {
  return <label className="field"><span>{name}</span><select aria-label={name} value={value} disabled={disabled}
    onChange={(event) => change(event.target.value)}>
    {Object.entries(options).map(([key, label]) => <option key={key} value={key}>{label}</option>)}</select></label>;
}
