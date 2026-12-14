import type { NodeInfo } from "../../../bindings/NodeInfo";
import type { ParamKind } from "../../../bindings/ParamKind";
import type { ParamValue } from "../../../bindings/ParamValue";

// builds the controls of an adjustment from the node catalogue, so a new adjustment in the
// engine needs no new window code. everything here is plain data in and out.

export type Params = Record<string, ParamValue>;

export interface Control {
  id: string;
  label: string;
  kind: ParamKind;
}

/** the controls a panel shows for a node: every parameter that is not worked out by vellum */
export function buildControls(info: NodeInfo): Control[] {
  return info.params
    .filter((p) => !p.hidden)
    .map((p) => ({ id: p.id, label: p.label, kind: p.kind }));
}

/** the value a parameter has when nothing was changed */
export function defaultValue(kind: ParamKind): ParamValue {
  switch (kind.type) {
    case "float":
      return { type: "float", value: kind.default };
    case "int":
      return { type: "int", value: kind.default };
    case "bool":
      return { type: "bool", value: kind.default };
    case "choice":
      return { type: "choice", value: kind.default };
    case "color":
      return { type: "color", value: kind.default };
    case "point":
      return { type: "point", value: kind.default };
    case "matrix":
      return { type: "matrix", value: kind.default };
    case "gradient":
      return { type: "gradient", value: kind.default };
    case "curve":
      return { type: "curve", value: kind.default };
  }
}

/** a control's value in `params`, or its default when the layer does not store one */
export function currentValue(control: Control, params: Params): ParamValue {
  const stored = params[control.id];
  return stored?.type === control.kind.type ? stored : defaultValue(control.kind);
}

export function isDefault(control: Control, params: Params): boolean {
  const stored = params[control.id];
  if (!stored) return true;
  return JSON.stringify(stored) === JSON.stringify(defaultValue(control.kind));
}

/** how many decimals a step needs: 1 gives 0, 0.1 gives 1, 0.05 gives 2 */
export function digitsFor(step: number): number {
  if (!(step > 0) || step >= 1) return 0;
  let digits = 0;
  let scaled = step;
  while (digits < 6 && Math.abs(scaled - Math.round(scaled)) > 1e-9) {
    scaled *= 10;
    digits += 1;
  }
  return digits;
}

/** keeps a number inside a float or int control and on its step */
export function fitNumber(kind: ParamKind, value: number): number {
  if (!Number.isFinite(value)) return kind.type === "float" || kind.type === "int" ? kind.default : 0;
  if (kind.type === "int") return Math.min(kind.max, Math.max(kind.min, Math.round(value)));
  if (kind.type !== "float") return value;
  const clamped = Math.min(kind.max, Math.max(kind.min, value));
  if (!(kind.step > 0)) return clamped;
  // snap on the step grid that starts at the minimum, then drop float noise
  const snapped = kind.min + Math.round((clamped - kind.min) / kind.step) * kind.step;
  const fixed = Number(snapped.toFixed(digitsFor(kind.step) + 2));
  return Math.min(kind.max, Math.max(kind.min, fixed));
}

const SUFFIX: Record<string, string> = { none: "", pixels: " px", percent: "%", degrees: "°" };

/** a number as the panel shows it, with its unit */
export function formatNumber(kind: ParamKind, value: number): string {
  if (kind.type === "int") return String(Math.round(value));
  if (kind.type !== "float") return String(value);
  const digits = digitsFor(kind.step);
  return `${value.toFixed(digits)}${SUFFIX[kind.unit] ?? ""}`;
}

export interface Section {
  title: string;
  controls: Control[];
}

/** puts controls in titled sections. anything the layout does not name lands in a last
 * section, so a parameter added to the engine later still shows up. */
export function sectionsFor(
  controls: readonly Control[],
  layout: readonly { title: string; ids: readonly string[] }[],
  leftover = "More",
): Section[] {
  const byId = new Map(controls.map((c) => [c.id, c]));
  const used = new Set<string>();
  const out: Section[] = [];
  for (const part of layout) {
    const list = part.ids
      .map((id) => byId.get(id))
      .filter((c): c is Control => c !== undefined);
    list.forEach((c) => used.add(c.id));
    if (list.length > 0) out.push({ title: part.title, controls: list });
  }
  const rest = controls.filter((c) => !used.has(c.id));
  if (rest.length > 0) out.push({ title: leftover, controls: rest });
  return out;
}

/** which special editor an adjustment has, if its sliders are not the right tool */
export type EditorKind = "curves" | "levels" | null;

export function editorFor(nodeId: string): EditorKind {
  if (nodeId === "effect.curves") return "curves";
  if (nodeId === "effect.levels") return "levels";
  return null;
}

/** a parameter patch for one number */
export function numberPatch(control: Control, value: number): Params {
  const fitted = fitNumber(control.kind, value);
  return {
    [control.id]:
      control.kind.type === "int"
        ? { type: "int", value: fitted }
        : { type: "float", value: fitted },
  };
}

/** a number out of a parameter value, or undefined for the other kinds */
export function numberOf(value: ParamValue | undefined): number | undefined {
  return value?.type === "float" || value?.type === "int" ? value.value : undefined;
}

/** the choice's id out of a parameter value */
export function choiceOf(value: ParamValue | undefined): string | undefined {
  return value?.type === "choice" ? value.value : undefined;
}
