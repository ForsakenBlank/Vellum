import { create } from "zustand";

import type { Combine } from "../../../bindings/Combine";
import type { ViewportTool } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { combineFor } from "../geometry";
import type { ToolEnv } from "../toolKit";
import { objectPointer } from "./objectPointer";

/** what the options bar knows about the layer, for the tool to read as it works */
export const useSmartLook = create<{ ready: boolean; again: () => void }>()(() => ({
  ready: false,
  again: () => undefined,
}));

const ADD = "255, 181, 71";
const TAKE = "255, 92, 108";

/** the colour that says what a click would do */
export function tintFor(mode: Combine): string {
  return mode === "subtract" ? TAKE : ADD;
}

/** smart select: point at an object to see it, click to select it */
export function smartSelectTool(env: ToolEnv): ViewportTool {
  const layer = env.state?.active ?? null;
  let mode: Combine = env.tools.smartMode;
  const objects = objectPointer({
    doc: env.doc,
    layer,
    ready: () => useSmartLook.getState().ready,
    forgotten: () => {
      useSmartLook.getState().again();
    },
  });
  const modeOf = (e: PointerEvent) => combineFor(env.tools.smartMode, e.shiftKey, e.altKey);
  return {
    cursor: "crosshair",
    down: (event, cx) => {
      if (event.button !== 0) return false;
      if (layer !== null && useSmartLook.getState().ready) {
        const at = cx.toDoc(event.clientX, event.clientY);
        ipc.imageObjectSelect(env.doc, layer, at, modeOf(event)).catch(env.fail);
        // the marching ants take over from here
        objects.clear(cx);
      }
      return true;
    },
    move: (event, cx) => {
      mode = modeOf(event);
      objects.move(cx.toDoc(event.clientX, event.clientY), cx);
    },
    leave: objects.clear,
    draw: (g, cx) => {
      objects.draw(g, cx, tintFor(mode));
      return false;
    },
  };
}
