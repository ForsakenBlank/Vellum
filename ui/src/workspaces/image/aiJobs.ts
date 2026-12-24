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
];

/** the newest of these jobs for this document that has not finished yet */
export function runningAi(
  jobs: Partial<Record<number, JobSnapshot>>,
  doc: string,
): JobSnapshot | undefined {
  return Object.values(jobs)
    .filter(
      (j): j is JobSnapshot =>
        j !== undefined && j.owner === doc && TITLES.includes(j.title) && !isOver(j),
    )
    .sort((a, b) => b.id - a.id)[0];
}
