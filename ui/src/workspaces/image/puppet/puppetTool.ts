import type { IRect } from "../../../bindings/IRect";
import type { Pin } from "../../../bindings/Pin";
import type { ViewportTool } from "../../../components/viewport/tool";
import { ACCENT, type Pt } from "../toolKit";
import { addPin, meshLines, movePin, pinAt, removePin } from "../warp/meshMath";

// the pins in the puppet warp dialog: click to add one, drag one to bend the layer, alt
// click one to take it off. the pins and the mesh are the dialog's; this only turns
// pointer events into new pin lists.

export interface PuppetDeps {
  pins: () => Pin[];
  /** the list after an edit, and which pin is picked now */
  edit: (pins: Pin[], picked: number | null) => void;
  picked: () => number | null;
  rigidity: () => number;
  density: () => number;
  showMesh: () => boolean;
  area: IRect;
}

/** how close a click must be to grab a pin, in css pixels */
const GRAB = 9;

export function puppetTool(deps: PuppetDeps): ViewportTool {
  let drag: number | null = null;

  return {
    cursor: "crosshair",
    down: (event, cx) => {
      if (event.button !== 0) return false;
      const at = cx.toDoc(event.clientX, event.clientY);
      const pins = deps.pins();
      const reach = (GRAB * cx.dpr()) / cx.camera().zoom;
      const hit = pinAt(pins, at, reach);
      if (hit >= 0) {
        if (event.altKey) {
          deps.edit(removePin(pins, hit), null);
        } else {
          drag = hit;
          deps.edit(pins, hit);
        }
        cx.redraw();
        return true;
      }
      if (event.altKey) return true;
      const next = addPin(pins, at, deps.rigidity());
      deps.edit(next, next.length - 1);
      cx.redraw();
      return true;
    },
    move: (event, cx) => {
      if (drag === null) return;
      const at = cx.toDoc(event.clientX, event.clientY);
      deps.edit(movePin(deps.pins(), drag, at), drag);
      cx.redraw();
    },
    up: () => {
      drag = null;
    },
    cancel: () => {
      drag = null;
    },
    key: (event) => {
      const picked = deps.picked();
      if ((event.key === "Delete" || event.key === "Backspace") && picked !== null) {
        deps.edit(removePin(deps.pins(), picked), null);
        return true;
      }
      return false;
    },
    draw: (g, cx) => {
      const d = cx.dpr();
      const pins = deps.pins();
      if (deps.showMesh()) {
        const lines = meshLines(deps.area, deps.density(), pins, deps.rigidity());
        g.beginPath();
        for (const line of lines) {
          line.forEach((p: Pt, i) => {
            const [x, y] = cx.toView(p[0], p[1]);
            if (i === 0) g.moveTo(x, y);
            else g.lineTo(x, y);
          });
        }
        g.lineWidth = 2.5 * d;
        g.strokeStyle = "rgba(0,0,0,0.35)";
        g.stroke();
        g.lineWidth = d;
        g.strokeStyle = "rgba(255,255,255,0.75)";
        g.stroke();
      }
      const picked = deps.picked();
      pins.forEach((pin, i) => {
        const [x, y] = cx.toView(pin.to[0], pin.to[1]);
        if (pin.from[0] !== pin.to[0] || pin.from[1] !== pin.to[1]) {
          const [fx, fy] = cx.toView(pin.from[0], pin.from[1]);
          g.beginPath();
          g.moveTo(fx, fy);
          g.lineTo(x, y);
          g.lineWidth = d;
          g.setLineDash([3 * d, 3 * d]);
          g.strokeStyle = "rgba(255,255,255,0.8)";
          g.stroke();
          g.setLineDash([]);
        }
        g.beginPath();
        g.arc(x, y, 5.5 * d, 0, Math.PI * 2);
        g.fillStyle = i === picked ? ACCENT : "rgba(255,255,255,0.95)";
        g.fill();
        g.lineWidth = 1.5 * d;
        g.strokeStyle = "rgba(0,0,0,0.85)";
        g.stroke();
      });
      return false;
    },
  };
}
