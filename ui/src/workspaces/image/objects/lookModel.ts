import type { JobSnapshot } from "../../../bindings/JobSnapshot";
import { isOver } from "../cutout/cutoutModel";

// where click to select stands with a layer. the model has to look at a layer once before
// it can answer clicks; after that it answers while the pointer moves.

export type LookPhase =
  | { kind: "looking"; message: string; progress: number | null; canCancel: boolean }
  | { kind: "ready" }
  | { kind: "failed"; error: string }
  /** the person stopped it, so it waits to be asked again */
  | { kind: "stopped" };

/** the engine's last answer to "is this layer ready" */
export interface Asked {
  /** the document and layer it was about */
  about: string;
  /** the job looking at the layer, or none when it was ready */
  job: number | null;
  /** why the layer cannot be looked at */
  error: string | null;
}

export function lookPhase(
  asked: Asked | null,
  about: string,
  job: JobSnapshot | undefined,
): LookPhase {
  const starting = { kind: "looking", message: "Starting", progress: null, canCancel: false };
  if (asked?.about !== about) return starting as LookPhase;
  if (asked.error !== null) return { kind: "failed", error: asked.error };
  if (asked.job === null || job?.state === "completed") return { kind: "ready" };
  if (!job) return starting as LookPhase;
  if (job.state === "cancelled") return { kind: "stopped" };
  if (isOver(job)) {
    return { kind: "failed", error: job.error ?? "The layer could not be looked at." };
  }
  const waiting = job.state === "queued" || job.state === "waitingToRetry";
  return {
    kind: "looking",
    message: job.message ?? (waiting ? "Waiting for other jobs" : "Starting"),
    progress: job.progress,
    canCancel: job.state !== "cancelling",
  };
}

/**
 * true if a change to the document should ask again by itself. after a stop or a failed
 * job only the person can, or every change would start the download they stopped.
 */
export function asksAgain(asked: Asked | null, about: string, phase: LookPhase): boolean {
  const held = phase.kind === "stopped" || phase.kind === "failed";
  return !(asked?.about === about && asked.job !== null && held);
}
