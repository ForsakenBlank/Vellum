import { useCallback, useEffect, useRef, useState } from "react";

import type { FaceShape } from "../../../bindings/FaceShape";
import { ipc } from "../../../lib/ipc";
import { useJobs } from "../../../state/jobs";
import { type FaceSlider, type FacesPhase, facesPhase, withSlider } from "./faceModel";

export interface Faces {
  phase: FacesPhase;
  shapes: FaceShape[];
  /** the face the sliders are for */
  chosen: number;
  choose: (face: number) => void;
  find: () => void;
  stop: () => void;
  move: (key: FaceSlider, percent: number) => void;
  /** puts the sliders back to rest, after the engine's mesh started over */
  rest: () => void;
}

/** the faces of the layer liquify is open on and the sliders that reshape them. calls go
 * through `enqueue`, so ok never overtakes a slider. */
export function useFaces(
  doc: string,
  enqueue: <T>(work: () => Promise<T>) => Promise<T>,
  fail: (err: unknown) => void,
): Faces {
  const [jobId, setJobId] = useState<number | null>(null);
  const job = useJobs((s) => (jobId === null ? undefined : s.jobs[jobId]));
  const phase = facesPhase(job);
  const [shapes, setShapes] = useState<FaceShape[]>([]);
  const [chosen, choose] = useState(0);
  const latest = useRef<FaceShape[]>([]);
  const queued = useRef(false);
  const running = useRef<number | null>(null);

  useEffect(() => {
    running.current = phase.kind === "looking" ? jobId : null;
  });
  // closing the dialog stops a search nobody is waiting for
  useEffect(
    () => () => {
      if (running.current !== null) ipc.cancelJob(running.current).catch(() => undefined);
    },
    [],
  );

  const find = useCallback(() => {
    void enqueue(async () => {
      setJobId(await ipc.imageFindFaces(doc));
    }).catch(fail);
  }, [doc, enqueue, fail]);

  const stop = () => {
    if (jobId !== null) ipc.cancelJob(jobId).catch(fail);
  };

  const count = phase.kind === "found" ? phase.boxes.length : 0;
  const move = (key: FaceSlider, percent: number) => {
    latest.current = withSlider(latest.current, count, chosen, key, percent);
    setShapes(latest.current);
    if (queued.current) return;
    // one call waits at a time and takes the newest values when its turn comes
    queued.current = true;
    void enqueue(async () => {
      queued.current = false;
      await ipc.imageFaceShape(doc, latest.current);
    }).catch(fail);
  };

  const rest = useCallback(() => {
    latest.current = [];
    setShapes([]);
  }, []);

  return { phase, shapes, chosen, choose, find, stop, move, rest };
}
