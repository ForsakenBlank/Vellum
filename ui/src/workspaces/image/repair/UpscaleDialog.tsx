import { useState } from "react";

import type { ImageState } from "../../../bindings/ImageState";
import type { UpscaleModel } from "../../../bindings/UpscaleModel";
import { Button } from "../../../components/Button";
import { Dialog } from "../../../components/Dialog";
import { ipc } from "../../../lib/ipc";
import { Note, Segmented } from "../../tools/parts";
import { MODELS, SIZES, biggerBy, patience } from "./upscaleModel";
import { useOnProcessor } from "./useOnProcessor";

/** asks how much bigger, then starts the job */
export function UpscaleDialog({
  doc,
  state,
  open,
  onClose,
  fail,
}: {
  doc: string;
  state: ImageState;
  open: boolean;
  onClose: () => void;
  fail: (err: unknown) => void;
}) {
  const [by, setBy] = useState<"2" | "4">("2");
  const [model, setModel] = useState<UpscaleModel>("fast");
  const onProcessor = useOnProcessor();
  if (!open) return null;
  const size = biggerBy(state.width, state.height, Number(by));
  const wait = patience(model, onProcessor);
  const start = () => {
    onClose();
    ipc.imageUpscale(doc, Number(by), model).catch(fail);
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
      title="Upscale"
      description="Makes the whole picture bigger. AI draws the detail that a plain resize would blur."
      width="28rem"
      footer={
        <>
          <Button tooltip="Close without upscaling" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button
            tooltip="Start upscaling. You can stop it at any time"
            variant="primary"
            disabled={size.tooBig}
            onClick={start}
          >
            Upscale
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4 px-5 py-4">
        <Segmented label="How much bigger" value={by} choices={SIZES} onChange={setBy} />
        <p className="text-xs text-fg-subtle tabular">
          {`Now ${String(state.width)} × ${String(state.height)} px, after ${String(size.width)} × ${String(size.height)} px (${size.megapixels.toFixed(1)} megapixels)`}
        </p>
        <Segmented label="Model" value={model} choices={MODELS} onChange={setModel} />
        {size.tooBig ? (
          <Note tone="warning">
            {by === "4" && !biggerBy(state.width, state.height, 2).tooBig
              ? "That is more than Vellum can hold. Upscale two times instead."
              : "That is more than Vellum can hold. Make the picture smaller or crop it first."}
          </Note>
        ) : (
          wait && <Note tone="warning">{wait}</Note>
        )}
      </div>
    </Dialog>
  );
}
