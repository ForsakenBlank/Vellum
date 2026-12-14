import { Aperture, SlidersHorizontal, Wand2 } from "lucide-react";

import type { NodeCatalogue } from "../../../bindings/NodeCatalogue";
import { Button } from "../../../components/Button";
import { ipc } from "../../../lib/ipc";

const AUTO: { command: string; label: string; derive: unknown; tip: string }[] = [
  {
    command: "image.auto_tone",
    label: "Auto tone",
    derive: { auto: "tone" },
    tip: "Stretch each channel to use the full range, as a Curves layer",
  },
  {
    command: "image.auto_contrast",
    label: "Auto contrast",
    derive: { auto: "contrast" },
    tip: "Stretch the tones without changing the colours, as a Curves layer",
  },
  {
    command: "image.auto_color",
    label: "Auto colour",
    derive: { auto: "color" },
    tip: "Fix the tones and take out a colour cast, as a Curves layer",
  },
  {
    command: "image.equalize",
    label: "Equalize",
    derive: "equalize",
    tip: "Spread the tones out evenly, as a Curves layer",
  },
  {
    command: "image.enhance",
    label: "Enhance",
    derive: "enhance",
    tip: "One click to make a photo look better, as a Camera Raw layer you can tweak",
  },
];

/** every adjustment from the node catalogue, each adding a layer above the current one */
export function AdjustmentsPanel({
  doc,
  catalogue,
  fail,
  onCameraRaw,
}: {
  doc: string;
  catalogue: NodeCatalogue | null;
  fail: (err: unknown) => void;
  onCameraRaw: () => void;
}) {
  const add = (params: unknown) => {
    ipc.imageCommand(doc, "image.adjustment.add", params).catch(fail);
  };
  return (
    <section
      id="adjustments-panel"
      aria-label="Adjustments"
      className="flex flex-col gap-2 border-b border-line p-2.5"
      data-testid="adjustments"
    >
      <div className="flex items-center gap-1.5">
        <SlidersHorizontal className="size-3.5 text-fg-muted" />
        <h3 className="flex-1 text-xs font-medium text-fg-muted">Adjustments</h3>
      </div>
      <p className="text-2xs text-fg-subtle">
        Adds a layer above the current one. Change it any time in Properties.
      </p>
      {catalogue ? (
        <div className="grid grid-cols-2 gap-1">
          {catalogue.adjustments
            .filter(([id]) => id !== "effect.camera_raw")
            .map(([id, name]) => (
              <Button
                key={id}
                size="sm"
                variant="ghost"
                tooltip={`Add a ${name} layer`}
                className="justify-start"
                onClick={() => {
                  add({ kind: id });
                }}
              >
                {name}
              </Button>
            ))}
        </div>
      ) : (
        <p className="text-2xs text-fg-subtle">Loading the list…</p>
      )}
      <div className="grid grid-cols-2 gap-1 border-t border-line pt-2">
        <Button
          size="sm"
          variant="ghost"
          tooltip="Develop the photo: white balance, tone, colour, detail, optics and effects"
          command="image.camera_raw"
          icon={<Aperture className="size-3.5" />}
          className="col-span-2 justify-start"
          onClick={onCameraRaw}
        >
          Camera Raw…
        </Button>
        {AUTO.map((a) => (
          <Button
            key={a.command}
            size="sm"
            variant="ghost"
            tooltip={a.tip}
            command={a.command}
            icon={<Wand2 className="size-3.5" />}
            className="justify-start"
            onClick={() => {
              add({ derive: a.derive });
            }}
          >
            {a.label}
          </Button>
        ))}
      </div>
    </section>
  );
}
