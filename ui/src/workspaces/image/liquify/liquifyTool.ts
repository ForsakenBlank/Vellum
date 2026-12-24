import type { ViewportTool } from "../../../components/viewport/tool";
import { circle, strokePath } from "../toolKit";
import { type Pt } from "../toolKit";
import type { FaceBox } from "./faceModel";
import type { FreezeMask } from "./freezeMask";
import {
  type LiquifyOptions,
  brushFor,
  densify,
  holdInterval,
  holdsStill,
  paintsMask,
  toolForKey,
} from "./liquifyModel";
import type { LiquifyBrush } from "../../../bindings/LiquifyBrush";
import type { LiquifyTool } from "../../../bindings/LiquifyTool";

// the brush in the liquify dialog. it does not touch pixels: it sends where the brush went
// to the engine, which moves the mesh and redraws the picture on the gpu.

export interface LiquifyDeps {
  /** the dialog's current options, read at every step so changes take hold at once */
  options: () => LiquifyOptions;
  /** moves the mesh with the brush at each point; resolves when the engine is done */
  send: (brush: LiquifyBrush, points: Pt[]) => Promise<unknown>;
  mask: FreezeMask;
  showMask: () => boolean;
  /** the face being reshaped, to mark it */
  boxed: () => FaceBox | null;
  /** a key picked another tool */
  pick: (tool: LiquifyTool) => void;
}

export function liquifyTool(deps: LiquifyDeps): ViewportTool {
  let hover: Pt | null = null;
  let last: Pt | null = null;
  let carry: Pt | null = null;
  let pending: Pt[] = [];
  let pressure = 1;
  let inFlight = false;
  let down = false;
  let timer: number | null = null;

  const stopTimer = () => {
    if (timer !== null) window.clearInterval(timer);
    timer = null;
  };

  const pump = () => {
    if (inFlight || pending.length === 0) return;
    const o = deps.options();
    const points = carry ? [carry, ...pending] : pending;
    carry = pending[pending.length - 1] ?? carry;
    pending = [];
    inFlight = true;
    void deps.send(brushFor(o, pressure), points).finally(() => {
      inFlight = false;
      pump();
    });
  };

  const add = (points: Pt[]) => {
    const o = deps.options();
    if (paintsMask(o.tool)) {
      for (const p of points) deps.mask.dab(p, o.size, o.density, o.tool === "thaw");
    }
    pending.push(...points);
    pump();
  };

  return {
    cursor: "none",
    down: (event, cx) => {
      if (event.button !== 0) return false;
      const o = deps.options();
      const p = cx.toDoc(event.clientX, event.clientY);
      down = true;
      last = p;
      carry = null;
      pressure = event.pointerType === "pen" && event.pressure > 0 ? event.pressure : 1;
      add([p]);
      stopTimer();
      if (holdsStill(o.tool)) {
        timer = window.setInterval(() => {
          if (down && last) add([last]);
        }, holdInterval(o.rate));
      }
      return true;
    },
    move: (event, cx) => {
      hover = cx.toDoc(event.clientX, event.clientY);
      if (!down || !last) {
        cx.redraw();
        return;
      }
      const o = deps.options();
      const events =
        typeof event.getCoalescedEvents === "function" ? event.getCoalescedEvents() : [];
      for (const e of events.length > 0 ? events : [event]) {
        const p = cx.toDoc(e.clientX, e.clientY);
        if (e.pointerType === "pen" && e.pressure > 0) pressure = e.pressure;
        add(densify(last, p, o.size / 4));
        last = p;
      }
      cx.redraw();
    },
    up: () => {
      down = false;
      stopTimer();
      last = null;
    },
    cancel: () => {
      down = false;
      stopTimer();
      last = null;
    },
    key: (event) => {
      if (event.ctrlKey || event.metaKey || event.altKey) return false;
      const tool = toolForKey(event.key);
      if (!tool) return false;
      deps.pick(tool);
      return true;
    },
    draw: (g, cx) => {
      if (deps.showMask()) deps.mask.draw(g, cx);
      const face = deps.boxed();
      if (face) {
        const [x, y, w, h] = face;
        g.save();
        g.setLineDash([6 * cx.dpr(), 4 * cx.dpr()]);
        g.lineWidth = cx.dpr();
        g.strokeStyle = "white";
        strokePath(
          g,
          cx,
          [
            [x, y],
            [x + w, y],
            [x + w, y + h],
            [x, y + h],
          ],
          true,
        );
        g.stroke();
        g.restore();
      }
      if (hover) circle(g, cx, hover, deps.options().size / 2);
      return false;
    },
  };
}
