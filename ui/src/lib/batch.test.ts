import { describe, expect, it } from "vitest";

import type { JobSnapshot } from "../bindings/JobSnapshot";
import { batchProgress, batchRunLabel, batchSummary } from "./batch";
import { latestPerFile, optionsFor, sessionJobs } from "./tools";

let nextId = 1;
function job(
  subject: string,
  state: JobSnapshot["state"],
  progress: number | null = null,
): JobSnapshot {
  return { id: nextId++, subject, state, progress, owner: "doc" } as JobSnapshot;
}

const latest = (jobs: JobSnapshot[]) =>
  latestPerFile(sessionJobs(Object.fromEntries(jobs.map((j) => [j.id, j])), "doc"));

const files = ["a.png", "b.png", "c.png", "d.png"];

describe("batch list", () => {
  it("counts each file once, by its newest job", () => {
    const jobs = [
      job("a.png", "failed"),
      job("a.png", "completed"),
      job("b.png", "failed"),
      job("c.png", "running", 0.5),
    ];
    const p = batchProgress(files, latest(jobs));
    expect(p).toMatchObject({ total: 4, done: 1, failed: 1, working: 1, waiting: 1 });
    expect(p.overall).toBeCloseTo((1 + 1 + 0.5) / 4);
    expect(batchSummary(p)).toBe("1 of 4 done, 1 failed");
  });

  it("treats a cancelled file as not run", () => {
    const p = batchProgress(files, latest([job("a.png", "completed"), job("b.png", "cancelled")]));
    expect(p.waiting).toBe(3);
    expect(batchSummary(p)).toBe("1 of 4 done, 3 not run");
  });

  it("says nothing before the first run", () => {
    expect(batchSummary(batchProgress(files, latest([])))).toBeNull();
    expect(batchSummary(batchProgress([], latest([])))).toBeNull();
  });

  it("ignores files that were removed from the list", () => {
    const p = batchProgress(["a.png"], latest([job("gone.png", "failed")]));
    expect(p).toMatchObject({ total: 1, failed: 0, waiting: 1 });
  });

  it("names the run button for how many there are", () => {
    expect(batchRunLabel(1)).toBe("Remove 1 background");
    expect(batchRunLabel(12)).toBe("Remove 12 backgrounds");
  });

  it("starts from the defaults rust has, keeping what was chosen", () => {
    expect(optionsFor("remove_background", undefined)).toMatchObject({
      model: "best",
      format: "png",
      background: { type: "transparent" },
    });
    const picked = optionsFor("remove_background", { format: "webp" });
    expect(picked.format).toBe("webp");
    expect(picked.quality).toBe(90);
  });
});
