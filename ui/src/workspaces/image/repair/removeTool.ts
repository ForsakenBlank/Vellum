import type { RemoveMark } from "../../../bindings/RemoveMark";
import type { ViewportContext, ViewportTool } from "../../../components/viewport/tool";
import { useJobs } from "../../../state/jobs";
import { isOver } from "../cutout/cutoutModel";
import { type Pt, type ToolEnv, circle, point } from "../toolKit";
import { marksToShow, removeObject, useRemover } from "./remover";

/** the red that means "this goes", like the overlay in remove background */
const MARK = "rgba(255, 60, 60, 0.45)";

function drawMark(g: CanvasRenderingContext2D, cx: ViewportContext, mark: RemoveMark) {
  const [first] = mark.points;
  if (!first) return;
  g.beginPath();
  g.moveTo(...cx.toView(first[0], first[1]));
  // a click is a line to where it already is, which the round ends turn into a dot
  for (const p of mark.points) g.lineTo(...cx.toView(p[0], p[1]));
  g.lineWidth = mark.size * cx.camera().zoom;
  g.lineCap = "round";
  g.lineJoin = "round";
  g.strokeStyle = MARK;
  g.stroke();
}

/** true while a job is at work */
function working(job: number): boolean {
  const found = useJobs.getState().jobs[job];
  return found !== undefined && !isOver(found);
}

/** the object remover: paint over something, and it goes when the button comes up, or when
 * the button in the options bar says so */
export function removeTool(env: ToolEnv): ViewportTool {
  const t = env.tools;
  const size = t.retouchBrush.size;
  let hover: Pt | null = null;
  let stroke: RemoveMark | null = null;
  const waiting = () => useRemover.getState().marks[env.doc] ?? [];

  return {
    cursor: "none",
    down: (event, cx) => {
      if (event.button !== 0) return false;
      const p = point(event, cx);
      stroke = { points: [[p.x, p.y]], size };
      cx.redraw();
      return true;
    },
    move: (event, cx) => {
      hover = cx.toDoc(event.clientX, event.clientY);
      if (stroke) {
        const events =
          typeof event.getCoalescedEvents === "function" ? event.getCoalescedEvents() : [];
        for (const e of events.length > 0 ? events : [event]) {
          stroke.points.push(cx.toDoc(e.clientX, e.clientY));
        }
      }
      cx.redraw();
    },
    up: (_event, cx) => {
      if (!stroke) return;
      useRemover.getState().add(env.doc, stroke);
      stroke = null;
      if (t.removeAtOnce) void removeObject(env.doc, env.fail);
      cx.redraw();
    },
    cancel: () => {
      stroke = null;
    },
    key: (event) => {
      if (event.key === "Enter" && waiting().length > 0) {
        void removeObject(env.doc, env.fail);
        return true;
      }
      if (event.key === "Escape" && (stroke !== null || waiting().length > 0)) {
        stroke = null;
        useRemover.getState().clear(env.doc);
        return true;
      }
      return false;
    },
    draw: (g, cx) => {
      const { sent } = useRemover.getState();
      for (const m of marksToShow(waiting(), sent[env.doc] ?? [], working)) drawMark(g, cx, m);
      if (stroke) drawMark(g, cx, stroke);
      if (hover) circle(g, cx, hover, size / 2);
      return false;
    },
  };
}
