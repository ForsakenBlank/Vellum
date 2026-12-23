import type { CutoutBackground } from "../../../bindings/CutoutBackground";
import type { CutoutBrush } from "../../../bindings/CutoutBrush";
import type { CutoutShadow } from "../../../bindings/CutoutShadow";
import type { CutoutState } from "../../../bindings/CutoutState";
import type { CutoutView } from "../../../bindings/CutoutView";
import type { IRect } from "../../../bindings/IRect";
import type { JobSnapshot } from "../../../bindings/JobSnapshot";
import type { LayerState } from "../../../bindings/LayerState";

// what the remove background mode decides without touching the page: which views and
// brushes there are, what a new background or shadow starts with, and what the job is up to

export const JOB_TITLE = "Remove background";

export const VIEWS: { id: CutoutView; label: string; tip: string }[] = [
  { id: "overlay", label: "Mask", tip: "The photo, with what goes tinted red" },
  { id: "checkerboard", label: "Checker", tip: "Only the subject, on a checkerboard" },
  { id: "color", label: "Colour", tip: "Only the subject, on a flat colour, to check its edge" },
  { id: "original", label: "Original", tip: "The photo as it was" },
  { id: "result", label: "Result", tip: "The finished picture, new background included" },
];

/** the view after this one, for the f key */
export function nextView(view: CutoutView, back = false): CutoutView {
  const at = VIEWS.findIndex((v) => v.id === view);
  const next = VIEWS[(at + (back ? VIEWS.length - 1 : 1)) % VIEWS.length];
  return next?.id ?? "overlay";
}

/** a view that shows what a stroke does. the original hides the mask, so painting there
 * would look like nothing happens. */
export function paintableView(view: CutoutView): CutoutView {
  return view === "original" ? "overlay" : view;
}

/** remove background needs one layer with a picture in it */
export function canCutOut(layer: LayerState | undefined): layer is LayerState {
  return layer !== undefined && !layer.group && !layer.adjustment && !layer.fillLayer;
}

export type BackgroundKind = CutoutBackground["type"];
export type ShadowKind = CutoutShadow["type"];

/** a background of this kind to start with. pictures need a file, so they have none. */
export function startBackground(kind: Exclude<BackgroundKind, "picture">): CutoutBackground {
  switch (kind) {
    case "color":
      return { type: "color", color: [1, 1, 1, 1] };
    case "blur":
      return { type: "blur", amount: 0.4 };
    case "transparent":
      return { type: "transparent" };
  }
}

/** a shadow of this kind to start with, sized to the subject's layer */
export function startShadow(kind: ShadowKind, bounds: IRect): CutoutShadow {
  const side = Math.max(1, Math.min(bounds.w, bounds.h));
  switch (kind) {
    case "keep":
      return { type: "keep", strength: 1 };
    case "drop":
      return {
        type: "drop",
        opacity: 0.45,
        angle: 120,
        distance: Math.max(2, Math.round(side * 0.015)),
        size: Math.max(3, Math.round(side * 0.025)),
      };
    case "remove":
      return { type: "remove" };
  }
}

/** a brush size that suits the layer, for the first time it is cut out */
export function brushFor(bounds: IRect): number {
  return Math.max(8, Math.min(1000, Math.round(Math.min(bounds.w, bounds.h) * 0.06)));
}

/** the brush a press paints with: alt swaps keep and erase for one stroke */
export function brushFlipped(brush: CutoutBrush, alt: boolean): CutoutBrush {
  return alt ? { ...brush, keep: !brush.keep } : brush;
}

const OVER: JobSnapshot["state"][] = ["completed", "failed", "cancelled"];

export function isOver(job: JobSnapshot): boolean {
  return OVER.includes(job.state);
}

/** a remove background job for this document that has not finished yet, eg one started
 * before the panel was closed and opened again */
export function runningJob(
  jobs: Partial<Record<number, JobSnapshot>>,
  doc: string,
): JobSnapshot | undefined {
  return Object.values(jobs).find(
    (j): j is JobSnapshot =>
      j !== undefined && j.owner === doc && j.title === JOB_TITLE && !isOver(j),
  );
}

export type Phase =
  | { kind: "ready" }
  /** the model is at work, or its result is on the way to the window */
  | { kind: "working"; message: string; progress: number | null; canCancel: boolean }
  | { kind: "failed"; error: string }
  /** no mask yet and nothing running */
  | { kind: "empty" };

export function phaseOf(cutout: CutoutState | null, job: JobSnapshot | undefined): Phase {
  if (job && !isOver(job)) {
    const waiting = job.state === "queued" || job.state === "waitingToRetry";
    return {
      kind: "working",
      message: job.message ?? (waiting ? "Waiting for other jobs" : "Starting"),
      progress: job.progress,
      canCancel: job.state !== "cancelling",
    };
  }
  if (job?.state === "failed") {
    return { kind: "failed", error: job.error ?? "The background could not be removed." };
  }
  if (cutout) return { kind: "ready" };
  if (job?.state === "completed") {
    return { kind: "working", message: "Almost there", progress: 1, canCancel: false };
  }
  return { kind: "empty" };
}
