import { Button } from "../../../components/Button";
import { ProgressBar } from "../../../components/ProgressBar";
import type { Look } from "./useLook";

/** what stands between the person and their first click, and `children` once nothing does */
export function LookStatus({ look, children }: { look: Look; children: React.ReactNode }) {
  const { phase, again, stop } = look;
  if (phase.kind === "ready") return children;
  if (phase.kind === "looking") {
    return (
      <div role="status" className="flex flex-wrap items-center gap-2 text-xs text-fg-muted">
        <span>{phase.message}</span>
        <span className="w-28">
          <ProgressBar value={phase.progress} label="Getting ready to pick objects" />
        </span>
        <Button
          size="sm"
          tooltip="Stop getting ready. Objects cannot be picked until it has finished once"
          disabled={!phase.canCancel}
          onClick={stop}
        >
          Stop
        </Button>
      </div>
    );
  }
  const failed = phase.kind === "failed";
  return (
    <div
      role={failed ? "alert" : "status"}
      className="flex flex-wrap items-center gap-2 text-xs text-fg-muted"
    >
      <span>{failed ? phase.error : "Vellum has to look at this layer once first."}</span>
      <Button size="sm" tooltip="Look at the layer, so its objects can be picked" onClick={again}>
        {failed ? "Try again" : "Look at the layer"}
      </Button>
    </div>
  );
}
