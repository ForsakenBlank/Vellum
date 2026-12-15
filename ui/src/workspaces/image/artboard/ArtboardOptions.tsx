import type { ImageState } from "../../../bindings/ImageState";
import { Button } from "../../../components/Button";
import { ipc } from "../../../lib/ipc";
import { findLayer, fromHex, toHex } from "../geometry";
import { useImageTools } from "../store";

const BACKGROUNDS = [
  ["white", "White"],
  ["clear", "See through"],
  ["colour", "Colour"],
] as const;

/** the artboard tool's options: the background new artboards start with, and making an
 * artboard out of the picked group or turning it back into one */
export function ArtboardOptions({
  doc,
  state,
  fail,
}: {
  doc: string;
  state: ImageState;
  fail: (err: unknown) => void;
}) {
  const t = useImageTools();
  const bg = t.artboardBackground;
  const kind =
    bg === null ? "clear" : bg[0] === 1 && bg[1] === 1 && bg[2] === 1 ? "white" : "colour";
  const active = state.active === null ? undefined : findLayer(state.layers, state.active);
  return (
    <div className="flex flex-wrap items-center gap-2">
      <label className="flex items-center gap-1.5 text-xs">
        Background
        <select
          aria-label="Artboard background"
          value={kind}
          onChange={(e) => {
            const v = e.target.value;
            t.set({
              artboardBackground:
                v === "clear" ? null : v === "white" ? [1, 1, 1, 1] : [0.85, 0.85, 0.85, 1],
            });
          }}
          className="h-6 rounded-md border border-line bg-raised px-1.5 text-xs"
        >
          {BACKGROUNDS.map(([id, name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
      </label>
      {bg !== null && kind === "colour" && (
        <input
          type="color"
          aria-label="Artboard colour"
          value={toHex(bg)}
          onChange={(e) => {
            const rgb = fromHex(e.target.value);
            if (rgb) t.set({ artboardBackground: [rgb[0], rgb[1], rgb[2], 1] });
          }}
          className="h-6 w-10 cursor-pointer rounded-md border border-line bg-raised p-0.5"
        />
      )}
      <Button
        size="sm"
        tooltip="Turn the picked group into an artboard the size of the canvas"
        disabled={!active?.group || active.artboard !== null}
        onClick={() => {
          if (!active) return;
          ipc
            .imageCommand(doc, "image.artboard.set", {
              id: active.id,
              artboard: { rect: { x: 0, y: 0, w: state.width, h: state.height }, background: bg },
            })
            .catch(fail);
        }}
      >
        Artboard from group
      </Button>
      <Button
        size="sm"
        tooltip="Turn the picked artboard back into a plain group"
        disabled={!active?.artboard}
        onClick={() => {
          if (active) {
            ipc
              .imageCommand(doc, "image.artboard.set", { id: active.id, artboard: null })
              .catch(fail);
          }
        }}
      >
        Remove artboard
      </Button>
      <p className="text-2xs text-fg-subtle">
        Drag to make one. Drag its handles to resize, drag inside to move.
      </p>
    </div>
  );
}
