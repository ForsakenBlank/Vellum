import { Button } from "../../components/Button";
import { ProgressBar } from "../../components/ProgressBar";
import { ipc } from "../../lib/ipc";
import { useJobs } from "../../state/jobs";
import { runningSelect } from "./aiSelect";

/** what select subject or select sky is up to, floating over the canvas while it works */
export function AiSelectStatus({ doc, fail }: { doc: string; fail: (err: unknown) => void }) {
  const job = useJobs((s) => runningSelect(s.jobs, doc));
  if (!job) return null;
  const waiting = job.state === "queued" || job.state === "waitingToRetry";
  return (
    <div
      role="status"
      className="absolute top-4 left-1/2 z-20 flex -translate-x-1/2 items-center gap-3 rounded-lg border border-line bg-elevated px-3 py-2 text-xs text-fg-muted shadow-lg"
    >
      <span className="font-medium text-fg">{job.title}</span>
      <span>{job.message ?? (waiting ? "Waiting for other jobs" : "Starting")}</span>
      <span className="w-28">
        <ProgressBar value={job.progress} label={`Progress of ${job.title}`} />
      </span>
      <Button
        size="sm"
        tooltip="Stop, and leave the selection as it was"
        disabled={job.state === "cancelling"}
        onClick={() => {
          ipc.cancelJob(job.id).catch(fail);
        }}
      >
        Stop
      </Button>
    </div>
  );
}
