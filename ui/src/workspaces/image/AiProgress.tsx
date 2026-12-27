import type { JobSnapshot } from "../../bindings/JobSnapshot";
import { Button } from "../../components/Button";
import { ProgressBar } from "../../components/ProgressBar";

/** what a panel's job is doing, with a way to stop it */
export function AiProgress({
  job,
  label,
  onStop,
}: {
  job: JobSnapshot;
  label: string;
  onStop: () => void;
}) {
  return (
    <div role="status" className="flex flex-col gap-1.5 text-2xs text-fg-muted">
      <span>{job.message ?? "Waiting for other jobs"}</span>
      <ProgressBar value={job.progress} label={label} />
      <Button
        size="sm"
        tooltip="Stop, and leave the picture as it was"
        disabled={job.state === "cancelling"}
        onClick={onStop}
      >
        Stop
      </Button>
    </div>
  );
}
