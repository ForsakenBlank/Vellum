import { describe, expect, it } from "vitest";

import type { CutoutState } from "../../../bindings/CutoutState";
import type { JobSnapshot } from "../../../bindings/JobSnapshot";
import type { LayerState } from "../../../bindings/LayerState";
import {
  JOB_TITLE,
  VIEWS,
  brushFlipped,
  brushFor,
  canCutOut,
  nextView,
  paintableView,
  phaseOf,
  runningJob,
  startShadow,
} from "./cutoutModel";

const job = (patch: Partial<JobSnapshot>): JobSnapshot =>
  ({
    id: 1,
    title: JOB_TITLE,
    state: "running",
    owner: "doc-1",
    progress: null,
    message: null,
    error: null,
    ...patch,
  }) as JobSnapshot;

const cutout = { painted: false } as CutoutState;

describe("the remove background views", () => {
  it("cycles through every view both ways", () => {
    let view = VIEWS[0]?.id ?? "overlay";
    const seen = VIEWS.map(() => (view = nextView(view)));
    expect(new Set(seen).size).toBe(VIEWS.length);
    expect(view).toBe("overlay");
    expect(nextView("overlay", true)).toBe("result");
    expect(nextView(nextView("color"), true)).toBe("color");
  });

  it("never paints where the stroke would not show", () => {
    expect(paintableView("original")).toBe("overlay");
    expect(paintableView("checkerboard")).toBe("checkerboard");
  });
});

describe("the brushes", () => {
  it("swaps keep and erase while alt is held", () => {
    const keep = { keep: true, size: 40, hardness: 0.8 };
    expect(brushFlipped(keep, false)).toBe(keep);
    expect(brushFlipped(keep, true)).toEqual({ ...keep, keep: false });
  });

  it("suits the size of the picture", () => {
    expect(brushFor({ x: 0, y: 0, w: 4000, h: 3000 })).toBe(180);
    expect(brushFor({ x: 0, y: 0, w: 20, h: 20 })).toBe(8);
  });
});

describe("what a layer needs", () => {
  it("is a picture of its own", () => {
    const layer = { group: false, adjustment: null, fillLayer: null } as LayerState;
    expect(canCutOut(layer)).toBe(true);
    expect(canCutOut({ ...layer, group: true })).toBe(false);
    expect(canCutOut(undefined)).toBe(false);
  });

  it("gets a drop shadow in proportion", () => {
    const big = startShadow("drop", { x: 0, y: 0, w: 4000, h: 4000 });
    const small = startShadow("drop", { x: 0, y: 0, w: 100, h: 100 });
    expect(big).toMatchObject({ distance: 60, size: 100 });
    expect(small).toMatchObject({ distance: 2, size: 3 });
  });
});

describe("what the panel says about the job", () => {
  it("follows it from start to result", () => {
    expect(phaseOf(null, undefined).kind).toBe("empty");
    expect(phaseOf(null, job({ state: "queued" }))).toMatchObject({
      kind: "working",
      message: "Waiting for other jobs",
    });
    expect(phaseOf(null, job({ message: "Finding the subject" }))).toMatchObject({
      message: "Finding the subject",
      canCancel: true,
    });
    // done, but the document with the mask has not reached the window yet
    expect(phaseOf(null, job({ state: "completed" }))).toMatchObject({
      kind: "working",
      canCancel: false,
    });
    expect(phaseOf(cutout, job({ state: "completed" })).kind).toBe("ready");
  });

  it("says why it failed, and is quiet about a cancel", () => {
    expect(phaseOf(null, job({ state: "failed", error: "No clear subject" }))).toEqual({
      kind: "failed",
      error: "No clear subject",
    });
    expect(phaseOf(null, job({ state: "cancelled" })).kind).toBe("empty");
    expect(phaseOf(cutout, job({ state: "cancelled" })).kind).toBe("ready");
  });

  it("finds a job started before the panel was opened again", () => {
    const jobs = {
      1: job({ id: 1, state: "completed" }),
      2: job({ id: 2, owner: "doc-2" }),
      3: job({ id: 3 }),
      4: job({ id: 4, title: "Export" }),
    };
    expect(runningJob(jobs, "doc-1")?.id).toBe(3);
    expect(runningJob(jobs, "doc-3")).toBeUndefined();
  });
});
