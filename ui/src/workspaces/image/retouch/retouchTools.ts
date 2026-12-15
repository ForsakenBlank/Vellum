import type { BrushSettings } from "../../../bindings/BrushSettings";
import type { StrokePoint } from "../../../bindings/StrokePoint";
import type { ViewportTool } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { useUi } from "../../../state/ui";
import { type Pt, type ToolEnv, antsLine, circle, point, run, strokePath } from "../toolKit";
import { drawSource } from "./cloneOverlay";
import { beginStroke, sourceAt, sourceOf, useCloneSource, withPoint } from "./cloneSource";
import {
  type RetouchKind,
  insideLoops,
  needsSource,
  redEyeBox,
  retouchKind,
  strokeSettings,
} from "./retouchModel";

// the retouching tools. the brush ones are the paint brush with different settings, so a
// stroke is still one history step; patch, content-aware move and red eye work on a
// selection or a box and are one command each.

function say(title: string, body: string) {
  useUi.getState().toast({ level: "info", title, body });
}

function brushRetouch(env: ToolEnv, kind: RetouchKind): ViewportTool {
  const t = env.tools;
  const base: BrushSettings = t.retouchBrush;
  const copies = needsSource(kind);
  let hover: Pt | null = null;
  let queue: StrokePoint[] = [];
  let started: Promise<unknown> | null = null;
  let sending: Promise<unknown> = Promise.resolve();
  let down = false;

  const flush = () => {
    if (!started || queue.length === 0) return;
    const batch = queue;
    queue = [];
    sending = Promise.all([started, sending])
      .then(() => ipc.imageStroke(env.doc, batch))
      .catch(env.fail);
  };

  return {
    cursor: "none",
    down: (event, cx) => {
      if (event.button !== 0) return false;
      const p = point(event, cx);
      if (copies && event.altKey) {
        // alt click picks where to copy from, and the next stroke works out its offset
        useCloneSource.getState().set(env.doc, withPoint([p.x, p.y]));
        cx.redraw();
        return true;
      }
      let offset: Pt = [0, 0];
      if (copies) {
        const begun = beginStroke(sourceOf(env.doc), [p.x, p.y], t.aligned);
        if (!begun) {
          say("Pick a source first", "Alt click where you want to copy from, then paint.");
          return true;
        }
        offset = begun.offset;
        useCloneSource.getState().set(env.doc, begun.next);
      }
      const settings = strokeSettings(kind, base, {
        offset,
        foreground: t.foreground,
        background: t.background,
        seed: Math.floor(Math.random() * 1e9),
      });
      if (!settings) return false;
      down = true;
      started = ipc.imageStrokeBegin(env.doc, settings).catch((err: unknown) => {
        down = false;
        env.fail(err);
        throw err;
      });
      queue = [p];
      flush();
      return true;
    },
    move: (event, cx) => {
      hover = cx.toDoc(event.clientX, event.clientY);
      if (!down) {
        if (copies) cx.redraw();
        return;
      }
      const events =
        typeof event.getCoalescedEvents === "function" ? event.getCoalescedEvents() : [];
      for (const e of events.length > 0 ? events : [event]) queue.push(point(e, cx));
      flush();
    },
    up: (event, cx) => {
      if (!down) return;
      down = false;
      queue.push(point(event, cx));
      flush();
      const begun = started;
      started = null;
      void Promise.all([begun, sending])
        .then(() => ipc.imageStrokeEnd(env.doc))
        .catch(env.fail);
    },
    cancel: () => {
      if (!down) return;
      down = false;
      started = null;
      queue = [];
      void sending.then(() => ipc.imageStrokeCancel(env.doc));
    },
    draw: (g, cx) => {
      if (hover) {
        circle(g, cx, hover, base.size / 2);
      }
      if (!copies) return false;
      const source = sourceOf(env.doc);
      const from = hover ? sourceAt(source, hover) : source.point;
      if (!from) return false;
      drawSource(g, cx, {
        brush: hover,
        source: from,
        radius: base.size / 2,
        overlay: t.cloneOverlay,
        waiting: source.offset === null,
      });
      return false;
    },
  };
}

/** patch and content-aware move: draw round something, then drag the selection to a new spot */
function selectionRetouch(
  env: ToolEnv,
  kind: "patch" | "move",
  ants: readonly (readonly Pt[])[],
): ViewportTool {
  const t = env.tools;
  let mode: "draw" | "drag" | null = null;
  let pts: Pt[] = [];
  let from: Pt = [0, 0];
  let delta: Pt = [0, 0];

  const finishDraw = () => {
    const all = pts;
    pts = [];
    mode = null;
    if (all.length < 3) return;
    run(env, "image.select.shape", {
      shape: { type: "polygon", points: all },
      mode: "replace",
      antiAlias: true,
      feather: 0,
    });
  };
  const finishDrag = () => {
    const [dx, dy] = delta;
    mode = null;
    delta = [0, 0];
    if (dx === 0 && dy === 0) return;
    if (kind === "patch") {
      run(env, "image.retouch.patch", { dx, dy, destination: t.patchMode === "destination" });
    } else {
      run(env, "image.retouch.move", { dx, dy, extend: t.moveMode === "extend" });
    }
  };

  return {
    cursor: "crosshair",
    down: (event, cx) => {
      if (event.button !== 0) return false;
      const p = cx.toDoc(event.clientX, event.clientY);
      if (env.state?.selection && insideLoops(ants, p[0], p[1])) {
        mode = "drag";
        from = p;
        delta = [0, 0];
      } else {
        mode = "draw";
        pts = [p];
      }
      return true;
    },
    move: (event, cx) => {
      if (!mode) return;
      const p = cx.toDoc(event.clientX, event.clientY);
      if (mode === "draw") {
        if (event.buttons & 1) pts.push(p);
      } else {
        delta = [Math.round(p[0] - from[0]), Math.round(p[1] - from[1])];
      }
      cx.redraw();
    },
    up: () => {
      if (mode === "draw") finishDraw();
      else if (mode === "drag") finishDrag();
    },
    cancel: () => {
      mode = null;
      pts = [];
      delta = [0, 0];
    },
    key: (event) => {
      if (event.key === "Escape" && mode) {
        mode = null;
        pts = [];
        delta = [0, 0];
        return true;
      }
      return false;
    },
    draw: (g, cx) => {
      if (mode === "draw") {
        strokePath(g, cx, pts, false);
        antsLine(g, cx, 0);
      } else if (mode === "drag") {
        // the selection follows the pointer, so you can see what lands where
        const moved = ants.map((loop) => loop.map((q): Pt => [q[0] + delta[0], q[1] + delta[1]]));
        for (const loop of moved) {
          strokePath(g, cx, loop, true);
          antsLine(g, cx, 0);
        }
      }
      return false;
    },
  };
}

function redEyeTool(env: ToolEnv): ViewportTool {
  const t = env.tools;
  let start: Pt | null = null;
  let end: Pt | null = null;
  const size = () => ({ width: env.state?.width ?? 0, height: env.state?.height ?? 0 });
  return {
    cursor: "crosshair",
    down: (event, cx) => {
      if (event.button !== 0) return false;
      start = cx.toDoc(event.clientX, event.clientY);
      end = start;
      return true;
    },
    move: (event, cx) => {
      if (!start) return;
      end = cx.toDoc(event.clientX, event.clientY);
      cx.redraw();
    },
    up: () => {
      if (!start || !end) return;
      const box = redEyeBox(start, end, size());
      start = null;
      end = null;
      if (!box) return;
      run(env, "image.retouch.red_eye", {
        rect: box,
        pupil: t.pupil,
        darken: t.darken,
      });
    },
    cancel: () => {
      start = null;
      end = null;
    },
    draw: (g, cx) => {
      if (!start || !end) return false;
      const box = redEyeBox(start, end, size());
      if (!box) return false;
      const corners: Pt[] = [
        [box.x, box.y],
        [box.x + box.w, box.y],
        [box.x + box.w, box.y + box.h],
        [box.x, box.y + box.h],
      ];
      strokePath(g, cx, corners, true);
      antsLine(g, cx, 0);
      return false;
    },
  };
}

/** the tool for whichever retouching tool is picked */
export function retouchTool(env: ToolEnv, ants: readonly (readonly Pt[])[]): ViewportTool | null {
  const kind = retouchKind(env.tools);
  if (!kind) return null;
  if (kind === "patch" || kind === "move") return selectionRetouch(env, kind, ants);
  if (kind === "redEye") return redEyeTool(env);
  return brushRetouch(env, kind);
}
