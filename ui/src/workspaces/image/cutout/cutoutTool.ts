import type { CutoutBrush } from "../../../bindings/CutoutBrush";
import type { StrokePoint } from "../../../bindings/StrokePoint";
import type { ViewportTool } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { type Pt, circle, point } from "../toolKit";
import { objectPointer } from "../objects/objectPointer";
import { brushFlipped } from "./cutoutModel";

// the keep and erase brushes, and clicking whole objects. the engine changes the mask and
// redraws the picture; this sends where the pointer went and draws what it would change.

export interface CutoutToolDeps {
  doc: string;
  layer: number;
  /** read at every press, so changes take hold at once */
  brush: () => CutoutBrush;
  /** false while there is no mask to paint on */
  ready: () => boolean;
  /** true when a press picks an object instead of painting */
  clicking: () => boolean;
  /** false while the layer cannot answer clicks on objects */
  looked: () => boolean;
  /** the engine has to look at the layer again */
  forgotten: () => void;
  /** the mask is about to change */
  starting: () => void;
  fail: (err: unknown) => void;
}

const KEEP = "74, 222, 128";
const ERASE = "255, 92, 108";

export function cutoutTool(deps: CutoutToolDeps): ViewportTool {
  let hover: Pt | null = null;
  let alt = false;
  let down: CutoutBrush | null = null;
  let queue: StrokePoint[] = [];
  let started: Promise<unknown> | null = null;
  let sending: Promise<unknown> = Promise.resolve();

  const objects = objectPointer({
    doc: deps.doc,
    layer: deps.layer,
    ready: () => deps.ready() && deps.looked(),
    forgotten: deps.forgotten,
  });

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
      if (deps.clicking()) {
        if (!deps.looked()) return true;
        deps.starting();
        const at = cx.toDoc(event.clientX, event.clientY);
        const { keep } = brushFlipped(deps.brush(), event.altKey);
        // clicks wait their turn like strokes, so they land in the order they were made
        sending = sending
          .catch(() => undefined)
          .then(() => ipc.imageCutoutObject(deps.doc, deps.layer, at, keep).catch(deps.fail));
        objects.clear(cx);
        return true;
      }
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
      if (deps.clicking()) {
        objects.move(hover, cx);
        return;
      }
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
    leave: objects.clear,
    draw: (g, cx) => {
      if (!hover || !deps.ready()) return false;
      const brush = down ?? brushFlipped(deps.brush(), alt);
      const color = brush.keep ? KEEP : ERASE;
      if (deps.clicking()) objects.draw(g, cx, color);
      else circle(g, cx, hover, brush.size / 2);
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
      g.strokeStyle = `rgba(${color}, 0.95)`;
      mark();
      return false;
    },
  };
}
