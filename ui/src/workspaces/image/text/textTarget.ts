import type { ImageState } from "../../../bindings/ImageState";
import type { TextLayer } from "../../../bindings/TextLayer";
import { ipc } from "../../../lib/ipc";
import { findLayer } from "../geometry";
import { useImageTools } from "../store";
import { type TypeStyle, styleOf } from "./textModel";
import { setTextStyle, useTextSession } from "./textSession";

// what the character panel, the options bar and the font browser change: the text being
// typed, else the picked text layer, else what new text will start with

export type TextTarget =
  | { kind: "session"; style: TypeStyle; text: TextLayer }
  | { kind: "layer"; style: TypeStyle; text: TextLayer; layer: number }
  | { kind: "defaults"; style: TypeStyle; text: null };

/** what the panels change right now */
export function useTextTarget(doc: string, state: ImageState): TextTarget {
  const session = useTextSession((s) => (s.session?.doc === doc ? s.session : null));
  const defaults = useImageTools((s) => s.typeStyle);
  if (session) return { kind: "session", style: styleOf(session.text), text: session.text };
  const active = state.active === null ? undefined : findLayer(state.layers, state.active);
  if (active?.text) {
    return { kind: "layer", style: styleOf(active.text), text: active.text, layer: active.id };
  }
  return { kind: "defaults", style: defaults, text: null };
}

/** changes the target. a text layer's changes merge into one step while they keep coming. */
export function applyText(
  doc: string,
  target: TextTarget,
  patch: Partial<TextLayer>,
  fail: (err: unknown) => void,
) {
  if (target.kind === "session") {
    setTextStyle(patch);
  } else if (target.kind === "layer") {
    ipc
      .imageCommand(doc, "image.text.set", { id: target.layer, text: { ...target.text, ...patch } })
      .catch(fail);
  } else {
    const t = useImageTools.getState();
    const keys = Object.keys(patch).filter((k) => k in t.typeStyle) as (keyof TypeStyle)[];
    const style = { ...t.typeStyle };
    for (const k of keys) Object.assign(style, { [k]: patch[k] });
    t.set({ typeStyle: style });
  }
}
