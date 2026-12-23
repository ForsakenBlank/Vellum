import type { CutoutBrush } from "../../../bindings/CutoutBrush";
import type { StrokePoint } from "../../../bindings/StrokePoint";
import type { ViewportTool } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { type Pt, circle, point } from "../toolKit";
import { brushFlipped } from "./cutoutModel";

// the keep and erase brushes. the engine paints the mask and redraws the picture; this
// sends where the brush went and draws its outline.

export interface CutoutToolDeps {
  doc: string;
  layer: number;
  /** read at every press, so changes take hold at once */
  brush: () => CutoutBrush;
  /** false while there is no mask to paint on */
  ready: () => boolean;
  /** a stroke is about to start */
  starting: () => void;
  fail: (err: unknown) => void;
}

const KEEP = "rgba(74, 222, 128, 0.95)";
const ERASE = "rgba(255, 92, 108, 0.95)";

export function cutoutTool(deps: CutoutToolDeps): ViewportTool {
  let hover: Pt | null = null;
  let alt = false;
  let down: CutoutBrush | null = null;
  let queue: StrokePoint[] = [];
  let started: Promise<unknown> | null = null;
  let sending: Promise<unknown> = Promise.resolve();

  const flush = () => {
    if (!started || queue.length === 0) return;
    const batch = queue;
    queue = [];
    sending = Promise.all([started, sending]).then(() => ipc.imageStroke(deps.doc, batch));
    // a refused start is reported once, where it happened
    sending.catch(() => undefined);
  };

  return {
    cursor: "none",
    down: (event, cx) => {
      if (event.button !== 0 || !deps.ready()) return false;
      deps.starting();
      down = brushFlipped(deps.brush(), event.altKey);
      // strokes run one after another, so a quick second one waits for the first to land
      started = sending
        .catch(() => undefined)
        .then(() => ipc.imageCutoutStrokeBegin(deps.doc, deps.layer, down ?? deps.brush()));
      started.catch((err: unknown) => {
        down = null;
        deps.fail(err);
      });
      queue = [point(event, cx)];
      flush();
      return true;
    },
    move: (event, cx) => {
      hover = cx.toDoc(event.clientX, event.clientY);
      alt = event.altKey;
      cx.redraw();
      if (!down) return;
      const events =
        typeof event.getCoalescedEvents === "function" ? event.getCoalescedEvents() : [];
      for (const e of events.length > 0 ? events : [event]) queue.push(point(e, cx));
      flush();
    },
    up: (event, cx) => {
      if (!down) return;
      down = null;
      queue.push(point(event, cx));
      flush();
      const begun = started;
      started = null;
      sending = Promise.all([begun, sending]).then(() =>
        ipc.imageStrokeEnd(deps.doc).catch(deps.fail),
      );
      sending.catch(() => undefined);
    },
    cancel: () => {
      if (!down) return;
      down = null;
      queue = [];
      started = null;
      sending = sending.catch(() => undefined).then(() => ipc.imageStrokeCancel(deps.doc));
    },
    draw: (g, cx) => {
      if (!hover || !deps.ready()) return false;
      const brush = down ?? brushFlipped(deps.brush(), alt);
      circle(g, cx, hover, brush.size / 2);
      // a plus or a minus in the middle says which brush it is without looking away
      const [x, y] = cx.toView(hover[0], hover[1]);
      const d = cx.dpr();
      const arm = 5 * d;
      const mark = () => {
        g.beginPath();
        g.moveTo(x - arm, y);
        g.lineTo(x + arm, y);
        if (brush.keep) {
          g.moveTo(x, y - arm);
          g.lineTo(x, y + arm);
        }
        g.stroke();
      };
      g.lineCap = "round";
      g.lineWidth = 4 * d;
      g.strokeStyle = "rgba(0, 0, 0, 0.55)";
      mark();
      g.lineWidth = 2 * d;
      g.strokeStyle = brush.keep ? KEEP : ERASE;
      mark();
      return false;
    },
  };
}
