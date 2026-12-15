import { useState } from "react";

import type { ImageState } from "../../../bindings/ImageState";
import { Button } from "../../../components/Button";
import { Dialog } from "../../../components/Dialog";
import { ipc } from "../../../lib/ipc";
import { useUi } from "../../../state/ui";
import { artboards } from "../artboard/artboardMath";
import { ExportFields } from "./exportFields";
import { finalOptions, rememberExport, useExportDraft } from "./exportSettings";
import { layerCount, pickFolder } from "./outputActions";

function Tick({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className="flex items-center gap-2 text-sm">
      <input
        type="checkbox"
        checked={checked}
        onChange={(e) => {
          onChange(e.target.checked);
        }}
        className="accent-(--accent)"
      />
      {label}
    </label>
  );
}

const toast = (title: string, body: string) => {
  useUi.getState().toast({ level: "info", title, body });
};

export function ExportLayersDialog({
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
  const [draft, setDraft] = useExportDraft();
  const [trim, setTrim] = useState(true);
  const [hidden, setHidden] = useState(false);
  const [insideGroups, setInsideGroups] = useState(false);
  const [numbered, setNumbered] = useState(true);
  if (!open) return null;
  const count = layerCount(state.layers, { hidden, insideGroups });
  const go = async () => {
    const options = finalOptions(draft);
    rememberExport(options);
    const folder = await pickFolder("Pick a folder for the layer files");
    if (!folder) return;
    onClose();
    await ipc.imageExportLayers(doc, folder, { options, trim, hidden, insideGroups, numbered });
    toast(
      "Exporting layers",
      "Each layer is being saved as its own picture. The jobs panel shows when it is done.",
    );
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
      title="Export layers to files"
      width="30rem"
      footer={
        <>
          <Button tooltip="Close without exporting" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button
            tooltip="Pick the folder to save the pictures in"
            variant="primary"
            disabled={count === 0}
            onClick={() => {
              go().catch(fail);
            }}
          >
            {`Export ${String(count)} ${count === 1 ? "layer" : "layers"}`}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 px-5 py-4">
        <ExportFields
          draft={draft}
          onChange={setDraft}
          depth={state.depth}
          profile={state.profile}
        />
        <h4 className="pt-1 text-xs font-medium text-fg-muted">Layers</h4>
        <Tick label="Cut each picture to its layer's pixels" checked={trim} onChange={setTrim} />
        <Tick label="Include hidden layers" checked={hidden} onChange={setHidden} />
        <Tick
          label="Save the layers inside groups on their own"
          checked={insideGroups}
          onChange={setInsideGroups}
        />
        <Tick
          label="Put the layer's number before its name, so files sort in layer order"
          checked={numbered}
          onChange={setNumbered}
        />
      </div>
    </Dialog>
  );
}

export function ExportArtboardsDialog({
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
  const [draft, setDraft] = useExportDraft();
  if (!open) return null;
  const boards = artboards(state.layers);
  const go = async () => {
    const options = finalOptions(draft);
    rememberExport(options);
    const folder = await pickFolder("Pick a folder for the artboard files");
    if (!folder) return;
    onClose();
    await ipc.imageExportArtboards(doc, folder, options);
    toast(
      "Exporting artboards",
      "Each artboard is being saved as its own picture. The jobs panel shows when it is done.",
    );
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
      title="Export artboards"
      width="30rem"
      footer={
        <>
          <Button tooltip="Close without exporting" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button
            tooltip="Pick the folder to save the pictures in"
            variant="primary"
            disabled={boards.length === 0}
            onClick={() => {
              go().catch(fail);
            }}
          >
            {`Export ${String(boards.length)} ${boards.length === 1 ? "artboard" : "artboards"}`}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 px-5 py-4">
        {boards.length === 0 ? (
          <p className="text-sm text-fg-muted">
            This picture has no artboards. Pick the artboard tool (Shift V) and drag out a box, or
            make a group into an artboard, then export again.
          </p>
        ) : (
          <p className="text-xs text-fg-subtle">
            {boards.map((b) => b.name).join(", ")}. Each one is saved to its own file, named after
            the artboard.
          </p>
        )}
        <ExportFields
          draft={draft}
          onChange={setDraft}
          depth={state.depth}
          profile={state.profile}
        />
      </div>
    </Dialog>
  );
}
