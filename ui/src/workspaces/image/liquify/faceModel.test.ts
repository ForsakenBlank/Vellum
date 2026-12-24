import { describe, expect, it } from "vitest";

import type { JobSnapshot } from "../../../bindings/JobSnapshot";
import { FACE_GROUPS, facesPhase, isAtRest, percentOf, restShape, withSlider } from "./faceModel";

const job = (patch: Partial<JobSnapshot>) =>
  ({ state: "running", message: null, progress: null, ...patch }) as JobSnapshot;

describe("face sliders", () => {
  it("has a slider for every part of a face's shape", () => {
    const keys = FACE_GROUPS.flatMap((g) => g.sliders.map((s) => s.key));
    expect([...keys].sort()).toEqual(Object.keys(restShape()).sort());
    expect(FACE_GROUPS.map((g) => g.title)).toEqual(["Eyes", "Nose", "Mouth", "Face shape"]);
  });

  it("moves one face and leaves the others", () => {
    const shapes = withSlider([], 2, 1, "smile", 40);
    expect(shapes).toHaveLength(2);
    expect(isAtRest(shapes[0])).toBe(true);
    expect(percentOf(shapes, 1, "smile")).toBe(40);
    const more = withSlider(shapes, 2, 0, "chin", -250);
    expect(percentOf(more, 0, "chin")).toBe(-100);
    expect(percentOf(more, 1, "smile")).toBe(40);
  });

  it("follows the job that looks for faces", () => {
    expect(facesPhase(undefined)).toEqual({ kind: "idle" });
    expect(facesPhase(job({ state: "cancelled" }))).toEqual({ kind: "idle" });
    expect(facesPhase(job({ state: "queued" }))).toMatchObject({
      kind: "looking",
      message: "Waiting for other jobs",
    });
    expect(facesPhase(job({ state: "failed", error: "No face" }))).toEqual({
      kind: "failed",
      error: "No face",
    });
    const found = job({ state: "completed", result: { faces: [[1, 2, 3, 4], "odd"] } });
    expect(facesPhase(found)).toEqual({ kind: "found", boxes: [[1, 2, 3, 4]] });
  });
});
