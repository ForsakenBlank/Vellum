import { describe, expect, it } from "vitest";

import type { JobSnapshot } from "../../../bindings/JobSnapshot";
import { runningAi } from "../aiJobs";
import { marksToShow } from "./remover";
import { biggerBy, patience } from "./upscaleModel";

const mark = (x: number) => ({ points: [[x, 0]] as [number, number][], size: 10 });

describe("object remover marks", () => {
  it("shows what waits and what a job is still working on", () => {
    const sent = [
      { job: 1, marks: [mark(1)] },
      { job: 2, marks: [mark(2)] },
    ];
    const shown = marksToShow([mark(3)], sent, (job) => job === 2);
    expect(shown.map((m) => m.points[0]?.[0])).toEqual([2, 3]);
  });
});

describe("upscale", () => {
  it("works out the new size and when it is too much", () => {
    expect(biggerBy(4000, 3000, 4)).toEqual({
      width: 16000,
      height: 12000,
      megapixels: 192,
      tooBig: false,
    });
    expect(biggerBy(8000, 6000, 4).tooBig).toBe(true);
    expect(biggerBy(8000, 6000, 2).tooBig).toBe(false);
  });

  it("warns only about the slow model on a processor", () => {
    expect(patience("best", true)).toContain("processor");
    expect(patience("best", false)).toBeNull();
    expect(patience("fast", true)).toBeNull();
  });
});

describe("the ai job over the canvas", () => {
  const job = (id: number, title: string, state: JobSnapshot["state"], owner = "doc") =>
    ({ id, title, state, owner }) as JobSnapshot;

  it("is the newest one of this picture that still runs", () => {
    const jobs = {
      1: job(1, "Upscale", "running"),
      2: job(2, "Remove object", "running"),
      3: job(3, "Remove object", "completed"),
      4: job(4, "Reduce noise", "running", "other"),
      5: job(5, "Export", "running"),
    };
    expect(runningAi(jobs, "doc")?.id).toBe(2);
    expect(runningAi(jobs, "none")).toBeUndefined();
  });
});
