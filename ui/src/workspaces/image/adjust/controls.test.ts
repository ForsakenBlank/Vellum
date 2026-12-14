import { describe, expect, it } from "vitest";

import catalogueJson from "../../../../e2e/fixtures/catalogue.json";
import type { NodeCatalogue } from "../../../bindings/NodeCatalogue";
import type { NodeInfo } from "../../../bindings/NodeInfo";
import { CAMERA_RAW_SECTIONS, claimedIds } from "./cameraRawLayout";
import {
  buildControls,
  currentValue,
  defaultValue,
  digitsFor,
  editorFor,
  fitNumber,
  formatNumber,
  isDefault,
  numberPatch,
  sectionsFor,
} from "./controls";

const catalogue = catalogueJson as unknown as NodeCatalogue;
const node = (id: string): NodeInfo => {
  const found = catalogue.nodes.find((n) => n.id === id);
  if (!found) throw new Error(`the catalogue has no ${id}`);
  return found;
};

describe("controls built from the catalogue", () => {
  it("builds a control for every visible parameter of every adjustment", () => {
    for (const [id] of catalogue.adjustments) {
      const info = node(id);
      const controls = buildControls(info);
      const visible = info.params.filter((p) => !p.hidden);
      expect(
        controls.map((c) => c.id),
        id,
      ).toEqual(visible.map((p) => p.id));
      for (const c of controls) {
        // a default value always exists and is the kind the control says
        expect(defaultValue(c.kind).type, `${id} ${c.id}`).toBe(c.kind.type);
      }
    }
  });

  it("leaves out parameters the engine works out itself", () => {
    const ids = buildControls(node("effect.camera_raw")).map((c) => c.id);
    expect(ids).not.toContain("center");
    expect(ids).not.toContain("extent");
    expect(ids).toContain("temperature");
  });

  it("reads a stored value, or the default when the layer has none", () => {
    const [exposure] = buildControls(node("effect.exposure"));
    if (!exposure) throw new Error("no controls");
    expect(currentValue(exposure, {})).toEqual(defaultValue(exposure.kind));
    expect(currentValue(exposure, { [exposure.id]: { type: "float", value: 1.5 } })).toEqual({
      type: "float",
      value: 1.5,
    });
    // a value of the wrong kind is ignored rather than trusted
    expect(currentValue(exposure, { [exposure.id]: { type: "bool", value: true } })).toEqual(
      defaultValue(exposure.kind),
    );
    expect(isDefault(exposure, {})).toBe(true);
    expect(isDefault(exposure, { [exposure.id]: { type: "float", value: 1.5 } })).toBe(false);
  });

  it("knows which adjustments have their own editor", () => {
    expect(editorFor("effect.curves")).toBe("curves");
    expect(editorFor("effect.levels")).toBe("levels");
    expect(editorFor("effect.exposure")).toBeNull();
  });
});

describe("numbers", () => {
  const float = { type: "float", min: -5, max: 5, default: 0, step: 0.05, unit: "none" } as const;
  it("counts the decimals a step needs", () => {
    expect(digitsFor(1)).toBe(0);
    expect(digitsFor(0.1)).toBe(1);
    expect(digitsFor(0.05)).toBe(2);
    expect(digitsFor(0.001)).toBe(3);
  });
  it("keeps a number inside the range and on the step", () => {
    expect(fitNumber(float, 9)).toBe(5);
    expect(fitNumber(float, -9)).toBe(-5);
    expect(fitNumber(float, 0.12)).toBe(0.1);
    expect(fitNumber(float, Number.NaN)).toBe(0);
    expect(fitNumber({ type: "int", min: 1, max: 8, default: 4 }, 3.6)).toBe(4);
  });
  it("shows a value with its unit", () => {
    expect(formatNumber(float, 0.5)).toBe("0.50");
    expect(formatNumber({ ...float, unit: "percent", step: 1 }, 40)).toBe("40%");
    expect(formatNumber({ ...float, unit: "degrees", step: 1 }, 220)).toBe("220°");
  });
  it("makes a patch of the right kind", () => {
    const [control] = buildControls(node("effect.posterize"));
    if (!control) throw new Error("no controls");
    const patch = numberPatch(control, 6.4);
    expect(patch[control.id]?.type).toBe(control.kind.type);
  });
});

describe("sections", () => {
  it("puts controls in sections and keeps the ones nobody named", () => {
    const controls = buildControls(node("effect.brightness_contrast"));
    const sections = sectionsFor(controls, [{ title: "Tone", ids: ["brightness", "nope"] }]);
    expect(sections.map((s) => s.title)).toEqual(["Tone", "More"]);
    expect(sections[0]?.controls.map((c) => c.id)).toEqual(["brightness"]);
    expect(sections[1]?.controls.map((c) => c.id)).toEqual(["contrast", "legacy"]);
  });

  it("names only real camera raw parameters, and every one is drawn somewhere", () => {
    const ids = new Set(node("effect.camera_raw").params.map((p) => p.id));
    for (const s of CAMERA_RAW_SECTIONS) {
      for (const id of s.ids) expect(ids.has(id), `${s.title}: ${id}`).toBe(true);
    }
    for (const id of claimedIds()) expect(ids.has(id), id).toBe(true);
    // the mixer and grading wheels plus the sliders cover every visible parameter
    const visible = node("effect.camera_raw")
      .params.filter((p) => !p.hidden)
      .map((p) => p.id);
    expect(visible.filter((id) => !claimedIds().has(id))).toEqual([]);
  });
});
