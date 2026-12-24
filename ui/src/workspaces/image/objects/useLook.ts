import { useCallback, useEffect, useRef, useState } from "react";

import { ipc } from "../../../lib/ipc";
import { useJobs } from "../../../state/jobs";
import { type Asked, type LookPhase, asksAgain, lookPhase } from "./lookModel";

export interface Look {
  phase: LookPhase;
  /** looks again, after a stop or when the engine forgot the layer */
  again: () => void;
  stop: () => void;
}

/**
 * keeps a layer ready for clicks on objects while `on`. `change` is anything new whenever
 * the document changed; asking about a layer that is ready costs next to nothing.
 */
export function useLook(doc: string, layer: number | null, on: boolean, change: unknown): Look {
  const about = `${doc}:${String(layer)}`;
  const [asked, setAsked] = useState<Asked | null>(null);
  const job = useJobs((s) =>
    asked?.about === about && asked.job !== null ? s.jobs[asked.job] : undefined,
  );
  const phase = lookPhase(asked, about, job);

  const ask = useCallback(() => {
    if (layer === null) return;
    ipc
      .imageObjectsLook(doc, layer)
      .then((started) => {
        setAsked({ about, job: started, error: null });
      })
      .catch((err: unknown) => {
        setAsked({ about, job: null, error: String(err) });
      });
  }, [doc, layer, about]);

  const wanted = useRef(true);
  useEffect(() => {
    wanted.current = asksAgain(asked, about, phase);
  });
  useEffect(() => {
    if (on && wanted.current) ask();
  }, [on, ask, change]);

  const stop = () => {
    if (asked?.job != null) ipc.cancelJob(asked.job).catch(() => undefined);
  };
  return { phase, again: ask, stop };
}
