import { useCallback, useState } from "react";

import type { JobSnapshot } from "../../bindings/JobSnapshot";
import { ipc } from "../../lib/ipc";
import { useJobs } from "../../state/jobs";
import { isOver } from "./cutout/cutoutModel";
import { newestJob } from "./aiJobs";

/** one ai job a panel started, or one of the same kind still running from before */
export function useAiJob(doc: string, title: string, fail: (err: unknown) => void) {
  const [mine, setMine] = useState<number | null>(null);
  const [refused, setRefused] = useState<string | null>(null);
  const job: JobSnapshot | undefined = useJobs((s) =>
    mine === null ? newestJob(s.jobs, doc, [title]) : s.jobs[mine],
  );
  const working = job !== undefined && !isOver(job);
  const error = refused ?? (job?.state === "failed" ? (job.error ?? "That did not work.") : null);

  const start = useCallback((begin: () => Promise<number>) => {
    setRefused(null);
    begin()
      .then(setMine)
      .catch((err: unknown) => {
        setRefused(String(err));
      });
  }, []);
  const stop = useCallback(() => {
    if (job) ipc.cancelJob(job.id).catch(fail);
  }, [job, fail]);

  return { job, working, error, start, stop };
}
