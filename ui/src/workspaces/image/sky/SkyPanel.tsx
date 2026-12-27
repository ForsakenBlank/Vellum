import { CloudSun, ImagePlus, Paintbrush, Search } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { ImageState } from "../../../bindings/ImageState";
import { Button } from "../../../components/Button";
import { ipc } from "../../../lib/ipc";
import { fileName } from "../../../lib/routing";
import { useCutout } from "../cutout/cutoutStore";
import { pickPicture } from "../smart/smartObjects";
import { useImageTools } from "../store";
import { Section } from "../style/StyleControls";
import { AiProgress } from "../AiProgress";
import { useAiJob } from "../useAiJob";
import { WarpPanel } from "../warp/WarpPanel";

type Paint = "in" | "out" | null;

/**
 * sky replacement in three steps: find the sky, fix the selection by painting it as a
 * quick mask (or with any selection tool), then pick a picture. replacing is one step
 * that adds layers, so nothing in the photo changes.
 */
export function SkyPanel({
  doc,
  state,
  fail,
  onClose,
}: {
  doc: string;
  state: ImageState;
  fail: (err: unknown) => void;
  onClose: () => void;
}) {
  const quality = useCutout((s) => s.quality);
  const find = useAiJob(doc, "Select sky", fail);
  const [picture, setPicture] = useState<string | null>(null);
  const [painting, setPainting] = useState<Paint>(null);
  const [sent, setSent] = useState(false);
  const { start } = find;

  // the tool, colours and brush to give back on closing
  const before = useRef(useImageTools.getState());
  const quickMask = state.quickMask;
  const masked = useRef(quickMask);
  useEffect(() => {
    masked.current = quickMask;
  }, [quickMask]);
  useEffect(() => {
    const { tool, foreground, background, brush, set } = { ...before.current };
    return () => {
      set({ tool, foreground, background, brush });
      if (masked.current) ipc.imageCommand(doc, "image.quick_mask", { on: false }).catch(fail);
    };
  }, [doc, fail]);

  // one click: with nothing selected yet, the sky is looked for straight away
  const begun = useRef(false);
  const selected = state.selection !== null;
  useEffect(() => {
    if (begun.current) return;
    begun.current = true;
    if (!selected) start(() => ipc.imageSelectAi(doc, "sky", quality));
  }, [doc, quality, selected, start]);

  const paint = (mode: Paint) => {
    setPainting(mode);
    const tools = useImageTools.getState();
    if (mode !== null) {
      const colour: [number, number, number] = mode === "in" ? [1, 1, 1] : [0, 0, 0];
      tools.set({ tool: "brush", foreground: colour });
      // a small brush would take all day to paint a sky on a big photo
      const size = Math.round(state.width / 30);
      if (tools.brush.size < size / 2) {
        tools.set({ brush: { ...tools.brush, size } });
      }
    }
    if ((mode !== null) !== quickMask) {
      ipc.imageCommand(doc, "image.quick_mask", { on: mode !== null }).catch(fail);
    }
  };

  const replace = () => {
    if (!picture) return;
    setSent(true);
    const go = async () => {
      if (quickMask) await ipc.imageCommand(doc, "image.quick_mask", { on: false });
      masked.current = false;
      await ipc.imageReplaceSky(doc, picture);
      onClose();
    };
    go().catch((err: unknown) => {
      setSent(false);
      fail(err);
    });
  };

  const hasSky = selected || quickMask;
  return (
    <WarpPanel
      title="Replace sky"
      label="Replace sky"
      icon={CloudSun}
      subtitle="The new sky goes on layers of its own"
      testId="sky-panel"
      busy={!hasSky || !picture || find.working || sent}
      onOk={replace}
      onCancel={onClose}
      okLabel="Replace"
      okTooltip="Put the new sky in, as one step you can undo"
      cancelTooltip="Close. The selection stays. Esc"
    >
      <Section title="1. Find the sky">
        {find.job && find.working && (
          <AiProgress job={find.job} label="Finding the sky" onStop={find.stop} />
        )}
        {!find.working && (
          <>
            {find.error && (
              <p role="alert" className="text-2xs text-danger">
                {find.error} You can paint the sky in yourself below.
              </p>
            )}
            <Button
              size="sm"
              tooltip="Look for the sky again, in place of the selection"
              icon={<Search className="size-3.5" />}
              onClick={() => {
                paint(null);
                start(() => ipc.imageSelectAi(doc, "sky", quality));
              }}
            >
              Find the sky
            </Button>
          </>
        )}
      </Section>
      <Section title="2. Fix the mask">
        <p className="text-2xs text-fg-muted">
          Paint what was missed or taken by mistake. Red is not sky. The brush size is [ and ].
        </p>
        <div className="flex gap-1">
          <Button
            size="sm"
            className="flex-1"
            tooltip="Paint over parts of the sky that were left out"
            variant={painting === "in" && quickMask ? "primary" : "secondary"}
            icon={<Paintbrush className="size-3.5" />}
            disabled={find.working}
            onClick={() => {
              paint("in");
            }}
          >
            Add sky
          </Button>
          <Button
            size="sm"
            className="flex-1"
            tooltip="Paint over things that are not sky"
            variant={painting === "out" && quickMask ? "primary" : "secondary"}
            disabled={find.working}
            onClick={() => {
              paint("out");
            }}
          >
            Remove
          </Button>
          <Button
            size="sm"
            tooltip="Stop painting and see the edge of the selection"
            disabled={!quickMask}
            onClick={() => {
              paint(null);
            }}
          >
            Done painting
          </Button>
        </div>
      </Section>
      <Section title="3. Choose a sky">
        <Button
          size="sm"
          tooltip="Pick a picture of a sky"
          icon={<ImagePlus className="size-3.5" />}
          onClick={() => {
            pickPicture("Pick a sky")
              .then((path) => {
                if (path) setPicture(path);
              })
              .catch(fail);
          }}
        >
          Choose a sky picture
        </Button>
        {picture && <p className="truncate text-2xs text-fg-muted">{fileName(picture)}</p>}
        <p className="text-2xs text-fg-subtle">
          Afterwards the sky can be moved and scaled inside its group, and the colour match faded on
          its layer.
        </p>
      </Section>
    </WarpPanel>
  );
}
