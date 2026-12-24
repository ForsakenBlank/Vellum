import type { JobSnapshot } from "../../bindings/JobSnapshot";
import { isOver } from "./cutout/cutoutModel";

const TITLES = ["Select subject", "Select sky"];

/** a select subject or select sky job of this document that has not finished yet */
export function runningSelect(
  jobs: Partial<Record<number, JobSnapshot>>,
  doc: string,
): JobSnapshot | undefined {
  return Object.values(jobs).find(
    (j): j is JobSnapshot =>
      j !== undefined && j.owner === doc && TITLES.includes(j.title) && !isOver(j),
  );
}
