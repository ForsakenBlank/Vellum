import type { LayerState } from "../../../bindings/LayerState";
import type { ViewportTool } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { type Box, findLayer, marqueeBox } from "../geometry";
import { ACCENT, type Pt, type ToolEnv, run } from "../toolKit";
import {
  HANDLES,
  type Handle,
  artboardAt,
  artboards,
  handleAt,
  handlePoint,
  moveBox,
  resizeBox,
  roundBox,
} from "./artboardMath";

// the artboard tool (shift V): drag on empty canvas to make an artboard, drag the picked
// artboard's handles to resize it, drag inside one to move it. each drag is one step.

/** what the pointer is doing: making a new box, resizing one with a handle, or moving it */
type Drag =
  | { kind: "new"; start: Pt; box: Box }
  | { kind: "resize"; id: number; handle: Handle; from: Box; box: Box }
  | { kind: "move"; id: number; from: Box; start: Pt; box: Box };

const MIN = 4;

export function artboardTool(env: ToolEnv): ViewportTool {
  let drag: Drag | null = null;

  const layers = () => env.state?.layers ?? [];
  const picked = (): LayerState | undefined => {
    const s = env.state;
    const l = s && s.active !== null ? findLayer(s.layers, s.active) : undefined;
    return l?.artboard ? l : undefined;
  };

  return {
    cursor: "crosshair",
    down: (event, cx) => {
      if (event.button !== 0 || !env.state) return false;
      const p = cx.toDoc(event.clientX, event.clientY);
      const reach = (10 * cx.dpr()) / cx.camera().zoom;
      const current = picked();
      const rect = current?.artboard?.rect;
      if (current && rect) {
        const handle = handleAt(rect, p, reach);
        if (handle) {
          drag = { kind: "resize", id: current.id, handle, from: rect, box: rect };
          return true;
        }
      }
      const hit = artboardAt(layers(), p);
      if (hit?.artboard) {
        if (hit.id !== env.state.active) {
          ipc
            .imageCommand(env.doc, "image.layer.select", { id: hit.id, target: "pixels" })
            .catch(env.fail);
        }
        drag = {
          kind: "move",
          id: hit.id,
          from: hit.artboard.rect,
          start: p,
          box: hit.artboard.rect,
        };
        return true;
      }
      const start = env.snap.point(p, cx, event);
      drag = { kind: "new", start, box: { x: start[0], y: start[1], w: 0, h: 0 } };
      return true;
    },
    move: (event, cx) => {
      if (!drag) return;
      const p = env.snap.point(cx.toDoc(event.clientX, event.clientY), cx, event);
      if (drag.kind === "new") {
        drag.box = roundBox(marqueeBox(drag.start, p, event.shiftKey, event.altKey));
      } else if (drag.kind === "resize") {
        drag.box = resizeBox(drag.from, drag.handle, p, event.altKey);
      } else {
        drag.box = moveBox(drag.from, p[0] - drag.start[0], p[1] - drag.start[1]);
      }
    },
    up: () => {
      const d = drag;
      drag = null;
      if (!d) return;
      if (d.kind === "new") {
        if (d.box.w < MIN || d.box.h < MIN) return;
        // the background colour is the tool option, white unless the person changed it
        run(env, "image.artboard.set", {
          id: null,
          artboard: { rect: d.box, background: env.tools.artboardBackground },
        });
        return;
      }
      if (d.box.w < MIN || d.box.h < MIN) return;
      const layer = findLayer(layers(), d.id);
      if (!layer?.artboard) return;
      if (JSON.stringify(d.box) === JSON.stringify(d.from)) return;
      run(env, "image.artboard.set", {
        id: d.id,
        artboard: { ...layer.artboard, rect: d.box },
      });
    },
    cancel: () => {
      drag = null;
    },
    key: (event) => {
      if (event.key === "Escape" && drag) {
        drag = null;
        return true;
      }
      return false;
    },
    draw: (g, cx) => {
      const d = cx.dpr();
      const current = picked();
      const trace = (b: Box) => {
        const [x0, y0] = cx.toView(b.x, b.y);
        const [x1, y1] = cx.toView(b.x + b.w, b.y + b.h);
        g.beginPath();
        g.rect(x0, y0, x1 - x0, y1 - y0);
        return [x0, y0] as const;
      };
      g.save();
      g.font = `${String(11 * d)}px sans-serif`;
      for (const l of artboards(layers())) {
        if (!l.artboard || (drag && drag.kind !== "new" && drag.id === l.id)) continue;
        const [x0, y0] = trace(l.artboard.rect);
        g.lineWidth = d;
        g.strokeStyle = l.id === current?.id ? ACCENT : "rgba(160,160,160,0.9)";
        g.stroke();
        g.fillStyle = "rgba(255,255,255,0.9)";
        g.fillText(l.name, x0, y0 - 4 * d);
      }
      if (drag && drag.box.w > 0 && drag.box.h > 0) {
        trace(drag.box);
        g.lineWidth = 1.5 * d;
        g.strokeStyle = ACCENT;
        g.setLineDash([5 * d, 4 * d]);
        g.stroke();
        g.setLineDash([]);
        g.fillStyle = "rgba(255,255,255,0.95)";
        const [x0, y0] = cx.toView(drag.box.x, drag.box.y);
        g.fillText(`${String(drag.box.w)} × ${String(drag.box.h)}`, x0, y0 - 4 * d);
      }
      const showing = drag && drag.kind !== "new" ? drag.box : current?.artboard?.rect;
      if (showing && !(drag?.kind === "new")) {
        for (const h of HANDLES) {
          const [hx, hy] = cx.toView(...handlePoint(showing, h));
          g.fillStyle = "#fff";
          g.strokeStyle = ACCENT;
          g.lineWidth = d;
          g.fillRect(hx - 4 * d, hy - 4 * d, 8 * d, 8 * d);
          g.strokeRect(hx - 4 * d, hy - 4 * d, 8 * d, 8 * d);
        }
      }
      g.restore();
      return false;
    },
  };
}
