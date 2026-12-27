import type { JobSnapshot } from "../../../bindings/JobSnapshot";

export interface Read {
  text: string;
  lines: number;
}

/** what a finished read text job found */
export function readOf(job: JobSnapshot | undefined): Read | null {
  const result = job?.state === "completed" ? job.result : null;
  if (typeof result !== "object" || result === null) return null;
  if (!("text" in result) || typeof result.text !== "string") return null;
  const lines = "lines" in result && typeof result.lines === "number" ? result.lines : 0;
  return { text: result.text, lines };
}
