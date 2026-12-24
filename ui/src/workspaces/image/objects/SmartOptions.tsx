import { useEffect } from "react";

import type { Combine } from "../../../bindings/Combine";
import type { ImageState } from "../../../bindings/ImageState";
import { Pick } from "../optionControls";
import { useImageTools } from "../store";
import { LookStatus } from "./LookStatus";
import { useSmartLook } from "./smartTool";
import { useLook } from "./useLook";

const MODES: [Combine, string][] = [
  ["replace", "New"],
  ["add", "Add"],
  ["subtract", "Subtract"],
  ["intersect", "Intersect"],
];

/** the options of the smart select tool. while they show, the active layer is kept ready. */
export function SmartOptions({ doc, state }: { doc: string; state: ImageState }) {
  const mode = useImageTools((t) => t.smartMode);
  const set = useImageTools((t) => t.set);
  const look = useLook(doc, state.active, state.active !== null, state);
  const ready = look.phase.kind === "ready";
  const { again } = look;
  useEffect(() => {
    useSmartLook.setState({ ready, again });
    return () => {
      useSmartLook.setState({ ready: false, again: () => undefined });
    };
  }, [ready, again]);
  if (state.active === null) {
    return <span className="text-xs text-fg-muted">Pick the layer to select in first.</span>;
  }
  return (
    <>
      <Pick
        label="Selection mode"
        value={mode}
        options={MODES}
        onChange={(v) => {
          set({ smartMode: v });
        }}
      />
      <LookStatus look={look}>
        <span className="text-2xs text-fg-subtle">
          Point at an object and click to select it. Shift click adds more, Alt click takes away
        </span>
      </LookStatus>
    </>
  );
}
