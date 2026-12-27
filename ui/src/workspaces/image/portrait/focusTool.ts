import type { ViewportTool } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { circle } from "../toolKit";

/** click the picture to focus the portrait blur on what is there */
export function focusTool(env: {
  doc: string;
  layer: number;
  /** the blur's filter id, once there is one */
  filter: () => number | null;
  /** where the focus was last put */
  point: () => [number, number] | null;
  fail: (err: unknown) => void;
}): ViewportTool {
  return {
    cursor: "crosshair",
    down: (event, cx) => {
      const filter = env.filter();
      if (event.button !== 0 || filter === null) return false;
      const [x, y] = cx.toDoc(event.clientX, event.clientY);
      ipc
        .imageCommand(env.doc, "image.smart.depth_focus", { id: env.layer, filter, x, y })
        .catch(env.fail);
      return true;
    },
    draw: (g, cx) => {
      const at = env.point();
      // a ring about as big on screen at any zoom
      if (at) circle(g, cx, at, (10 * cx.dpr()) / cx.camera().zoom);
      return false;
    },
  };
}
