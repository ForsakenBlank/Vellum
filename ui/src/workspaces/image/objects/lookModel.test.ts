import { describe, expect, it } from "vitest";

import type { JobSnapshot } from "../../../bindings/JobSnapshot";
import { type Asked, asksAgain, lookPhase } from "./lookModel";
import { tintFor } from "./smartTool";

const job = (state: JobSnapshot["state"], more: Partial<JobSnapshot> = {}) =>
  ({ id: 7, state, progress: 0.4, message: "Looking", error: null, ...more }) as JobSnapshot;
const asked = (more: Partial<Asked> = {}): Asked => ({
  about: "a:1",
  job: 7,
  error: null,
  ...more,
});

describe("lookPhase", () => {
  it("is ready when the engine had nothing to do, or its job is done", () => {
    expect(lookPhase(asked({ job: null }), "a:1", undefined).kind).toBe("ready");
    expect(lookPhase(asked(), "a:1", job("completed")).kind).toBe("ready");
  });

  it("waits for the first answer, and for an answer about this layer", () => {
    expect(lookPhase(null, "a:1", undefined).kind).toBe("looking");
    expect(lookPhase(asked({ job: null }), "a:2", undefined).kind).toBe("looking");
    // the job can be known before the window heard of it
    expect(lookPhase(asked(), "a:1", undefined).kind).toBe("looking");
  });

  it("shows what the job is doing", () => {
    expect(lookPhase(asked(), "a:1", job("running"))).toEqual({
      kind: "looking",
      message: "Looking",
      progress: 0.4,
      canCancel: true,
    });
    expect(lookPhase(asked(), "a:1", job("queued", { message: null }))).toMatchObject({
      message: "Waiting for other jobs",
    });
    expect(lookPhase(asked(), "a:1", job("cancelling"))).toMatchObject({ canCancel: false });
  });

  it("tells a refusal, a failed job and a stopped one apart", () => {
    expect(lookPhase(asked({ job: null, error: "Empty." }), "a:1", undefined)).toEqual({
      kind: "failed",
      error: "Empty.",
    });
    expect(lookPhase(asked(), "a:1", job("failed", { error: "No memory." }))).toEqual({
      kind: "failed",
      error: "No memory.",
    });
    expect(lookPhase(asked(), "a:1", job("cancelled")).kind).toBe("stopped");
  });
});

describe("asksAgain", () => {
  const after = (a: Asked | null, about: string, j?: JobSnapshot) =>
    asksAgain(a, about, lookPhase(a, about, j));

  it("follows changes to the document and the layer", () => {
    expect(after(null, "a:1")).toBe(true);
    expect(after(asked(), "a:1", job("completed"))).toBe(true);
    expect(after(asked(), "a:2", job("cancelled"))).toBe(true);
    // painting on an empty layer can make it one with something to pick
    expect(after(asked({ job: null, error: "Empty." }), "a:1")).toBe(true);
  });

  it("leaves a stopped or failed job to the person", () => {
    expect(after(asked(), "a:1", job("cancelled"))).toBe(false);
    expect(after(asked(), "a:1", job("failed"))).toBe(false);
  });
});

it("a click that takes away looks different from the others", () => {
  expect(tintFor("subtract")).not.toBe(tintFor("add"));
  expect(tintFor("replace")).toBe(tintFor("add"));
});
