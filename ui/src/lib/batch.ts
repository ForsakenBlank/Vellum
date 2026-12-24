// what the batch list says about itself, worked out from its files and their latest jobs

import type { JobSnapshot } from "../bindings/JobSnapshot";

export interface BatchProgress {
  total: number;
  done: number;
  failed: number;
  /** queued or running */
  working: number;
  /** not run yet, or cancelled */
  waiting: number;
  /** 0 to 1 over the whole batch, counting how far each running file is */
  overall: number;
}

const over: JobSnapshot["state"][] = ["completed", "failed", "cancelled"];

export function batchProgress(
  files: string[],
  latest: ReadonlyMap<string, JobSnapshot>,
): BatchProgress {
  const out = { total: files.length, done: 0, failed: 0, working: 0, waiting: 0, overall: 0 };
  let sum = 0;
  for (const file of files) {
    const job = latest.get(file);
    if (!job || job.state === "cancelled") out.waiting++;
    else if (job.state === "completed") out.done++;
    else if (job.state === "failed") out.failed++;
    else out.working++;
    if (job) sum += over.includes(job.state) ? Number(job.state !== "cancelled") : partOf(job);
  }
  out.overall = files.length === 0 ? 0 : sum / files.length;
  return out;
}

function partOf(job: JobSnapshot): number {
  return Math.min(1, Math.max(0, job.progress ?? 0));
}

/** "2 of 5 done, 1 failed", or nothing before the first run */
export function batchSummary(p: BatchProgress): string | null {
  if (p.total === 0 || p.waiting === p.total) return null;
  const parts = [`${String(p.done)} of ${String(p.total)} done`];
  if (p.failed > 0) parts.push(`${String(p.failed)} failed`);
  if (p.waiting > 0 && p.working === 0) parts.push(`${String(p.waiting)} not run`);
  return parts.join(", ");
}

export function batchRunLabel(files: number): string {
  return files === 1 ? "Remove 1 background" : `Remove ${String(files)} backgrounds`;
}

export function upscaleRunLabel(files: number): string {
  return files === 1 ? "Upscale 1 photo" : `Upscale ${String(files)} photos`;
}
