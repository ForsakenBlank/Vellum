// the face aware part of liquify: which sliders there are, what they start at, and what
// the job that looks for faces found

import type { FaceShape } from "../../../bindings/FaceShape";
import type { JobSnapshot } from "../../../bindings/JobSnapshot";

export type FaceSlider = keyof FaceShape;

export const FACE_GROUPS: {
  title: string;
  sliders: { key: FaceSlider; label: string }[];
}[] = [
  {
    title: "Eyes",
    sliders: [
      { key: "eyeSize", label: "Size" },
      { key: "eyeDistance", label: "Distance" },
      { key: "eyeTilt", label: "Tilt" },
    ],
  },
  {
    title: "Nose",
    sliders: [
      { key: "noseWidth", label: "Width" },
      { key: "noseHeight", label: "Length" },
    ],
  },
  {
    title: "Mouth",
    sliders: [
      { key: "smile", label: "Smile" },
      { key: "mouthWidth", label: "Width" },
      { key: "mouthHeight", label: "Height" },
    ],
  },
  {
    title: "Face shape",
    sliders: [
      { key: "faceWidth", label: "Width" },
      { key: "jaw", label: "Jawline" },
      { key: "chin", label: "Chin" },
      { key: "forehead", label: "Forehead" },
    ],
  },
];

export function restShape(): FaceShape {
  return {
    eyeSize: 0,
    eyeDistance: 0,
    eyeTilt: 0,
    noseWidth: 0,
    noseHeight: 0,
    mouthWidth: 0,
    mouthHeight: 0,
    smile: 0,
    faceWidth: 0,
    jaw: 0,
    chin: 0,
    forehead: 0,
  };
}

/** where a face's slider stands, -100 to 100 */
export function percentOf(shapes: FaceShape[], face: number, key: FaceSlider): number {
  return Math.round((shapes[face]?.[key] ?? 0) * 100);
}

/** the shapes with one slider of one face moved. there is always one for each face. */
export function withSlider(
  shapes: FaceShape[],
  faces: number,
  face: number,
  key: FaceSlider,
  percent: number,
): FaceShape[] {
  const value = Math.min(100, Math.max(-100, percent)) / 100;
  return Array.from({ length: faces }, (_, i) => {
    const shape = shapes[i] ?? restShape();
    return i === face ? { ...shape, [key]: value } : shape;
  });
}

export function isAtRest(shape: FaceShape | undefined): boolean {
  return !shape || Object.values(shape).every((v) => v === 0);
}

/** x, y, width, height in document pixels */
export type FaceBox = [number, number, number, number];

export type FacesPhase =
  | { kind: "idle" }
  | { kind: "looking"; message: string; progress: number | null }
  | { kind: "failed"; error: string }
  | { kind: "found"; boxes: FaceBox[] };

function boxesIn(result: unknown): FaceBox[] {
  const faces = (result as { faces?: unknown } | null)?.faces;
  if (!Array.isArray(faces)) return [];
  return faces.filter(
    (f): f is FaceBox => Array.isArray(f) && f.length === 4 && f.every((v) => Number.isFinite(v)),
  );
}

export function facesPhase(job: JobSnapshot | undefined): FacesPhase {
  if (!job || job.state === "cancelled") return { kind: "idle" };
  if (job.state === "failed") {
    return { kind: "failed", error: job.error ?? "The faces could not be found." };
  }
  if (job.state === "completed") return { kind: "found", boxes: boxesIn(job.result) };
  const waiting = job.state === "queued" || job.state === "waitingToRetry";
  return {
    kind: "looking",
    message: job.message ?? (waiting ? "Waiting for other jobs" : "Starting"),
    progress: job.progress,
  };
}
