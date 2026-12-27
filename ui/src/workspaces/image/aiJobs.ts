import type { JobSnapshot } from "../../bindings/JobSnapshot";
import { isOver } from "./cutout/cutoutModel";

// the ai jobs that show how they are doing over the canvas while they work
const TITLES = [
  "Select subject",
  "Select sky",
  "Remove object",
  "Restore faces",
  "Reduce noise",
  "Upscale",
  "Colourise",
  "Portrait blur",
  "Replace sky",
  "Read text",
];

/** the newest job with one of these titles for this document that has not finished yet */
export function newestJob(
  jobs: Partial<Record<number, JobSnapshot>>,
  doc: string,
  titles: readonly string[],
): JobSnapshot | undefined {
  return Object.values(jobs)
    .filter(
      (j): j is JobSnapshot =>
        j !== undefined && j.owner === doc && titles.includes(j.title) && !isOver(j),
    )
    .sort((a, b) => b.id - a.id)[0];
}

/** the newest of the ai jobs for this document that has not finished yet */
export function runningAi(
  jobs: Partial<Record<number, JobSnapshot>>,
  doc: string,
): JobSnapshot | undefined {
  return newestJob(jobs, doc, TITLES);
}
