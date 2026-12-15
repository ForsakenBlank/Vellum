import type { ViewportContext, ViewportTool } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { useImageTools } from "../store";
import { ACCENT, type ToolEnv, antsLine, strokePath } from "../toolKit";
import {
  type Pt,
  caretAt,
  hitTest,
  layoutBounds,
  paragraphAt,
  selectionShapes,
  wordAt,
} from "./caretMath";
import {
  dragBox,
  flatten,
  frameCorners,
  newText,
  pathAt,
  textLayerAt,
  textOnPath,
} from "./textModel";
import {
  type TextSession,
  beginText,
  caretOf,
  commitText,
  setCaret,
  useTextSession,
} from "./textSession";

// the type tool: click for a line of text, drag for a paragraph box, click a text layer to
// edit it or a path to type along it. while text is open a click inside it moves the
// caret (double click a word, triple click a paragraph, drag or shift click to select) and
// a click outside commits it. the keyboard goes to a hidden text field (TextInput.tsx).

/** how long the caret stays on, then off */
const BLINK_MS = 530;

/** gives the hidden text field the keyboard back after the canvas took it */
export function focusTextInput() {
  const focus = () => {
    useTextSession.getState().input?.focus({ preventScroll: true });
  };
  focus();
  // the press that started this also focuses the canvas once it finishes
  window.setTimeout(focus, 0);
}

function sessionFor(doc: string): TextSession | null {
  const s = useTextSession.getState().session;
  return s?.doc === doc ? s : null;
}

/** true when a point is on or near the text being edited, so a click there moves the caret */
function insideText(s: TextSession, p: Pt): boolean {
  const corners = frameCorners(s.text);
  if (corners) {
    const xs = corners.map((c) => c[0]);
    const ys = corners.map((c) => c[1]);
    if (
      p[0] >= Math.min(...xs) &&
      p[0] <= Math.max(...xs) &&
      p[1] >= Math.min(...ys) &&
      p[1] <= Math.max(...ys)
    ) {
      return true;
    }
  }
  const b = s.layout ? layoutBounds(s.layout) : null;
  if (!b) return false;
  const pad = Math.max(4, s.text.size * 0.3);
  return p[0] >= b[0] - pad && p[0] <= b[2] + pad && p[1] >= b[1] - pad && p[1] <= b[3] + pad;
}

function drawSession(
  g: CanvasRenderingContext2D,
  cx: ViewportContext,
  s: TextSession,
  time: number,
) {
  const d = cx.dpr();
  const corners = frameCorners(s.text);
  if (corners) {
    strokePath(g, cx, corners, true);
    antsLine(g, cx, 0);
  }
  if (s.text.frame.type === "path") {
    const sub = s.text.frame.path.subpaths[0];
    if (sub) {
      strokePath(g, cx, flatten(sub), sub.closed);
      g.lineWidth = d;
      g.setLineDash([]);
      g.strokeStyle = ACCENT;
      g.stroke();
    }
  }
  const layout = s.layout;
  if (!layout) return;
  const caret = caretOf(s);
  const shapes = selectionShapes(layout, s.anchor, caret.index);
  g.fillStyle = "rgba(77, 144, 254, 0.38)";
  for (const shape of shapes) {
    strokePath(g, cx, shape, true);
    g.fill();
  }
  if (s.composing) {
    // what an input method is still composing is underlined
    const [a, b] = s.composing;
    for (const shape of selectionShapes(layout, a, b)) {
      const bottoms = shape.slice(shape.length / 2);
      strokePath(g, cx, bottoms, false);
      g.lineWidth = 1.5 * d;
      g.strokeStyle = ACCENT;
      g.stroke();
    }
  }
  if (shapes.length === 0 && s.typing && Math.floor(time / BLINK_MS) % 2 === 0) {
    const seg = caretAt(layout, caret.index, caret.atEnd);
    if (seg) {
      strokePath(
        g,
        cx,
        [
          [seg[0], seg[1]],
          [seg[2], seg[3]],
        ],
        false,
      );
      g.lineWidth = 3 * d;
      g.strokeStyle = "rgba(255,255,255,0.85)";
      g.stroke();
      g.lineWidth = 1.25 * d;
      g.strokeStyle = "rgba(0,0,0,0.95)";
      g.stroke();
    }
  }
}

export function typeTool(env: ToolEnv): ViewportTool {
  const style = env.tools.typeStyle;
  let press: { start: Pt; end: Pt; selecting: boolean } | null = null;
  let hoverPath: Pt[] | null = null;

  const startNew = (start: Pt, end: Pt, cx: ViewportContext) => {
    const box = dragBox(start, end);
    // a drag of a few screen pixels is still a click
    const min = 6 / cx.camera().zoom;
    const paragraph = box[2] > min && box[3] > min;
    beginText(env.doc, null, newText(style, start, paragraph ? box : null));
    focusTextInput();
  };

  return {
    cursor: "text",
    down: (event, cx) => {
      if (event.button !== 0) return false;
      const p = cx.toDoc(event.clientX, event.clientY);
      const s = sessionFor(env.doc);
      if (s) {
        if (!insideText(s, p) || !s.layout) {
          // a click outside the text finishes it
          void commitText().catch(env.fail);
          press = null;
          return true;
        }
        const hit = hitTest(s.layout, p);
        if (event.detail === 2 || event.detail >= 3) {
          const [a, b] = (event.detail === 2 ? wordAt : paragraphAt)(s.text.text, hit.index);
          setCaret({ index: b, atEnd: false }, a);
        } else {
          setCaret(hit, event.shiftKey ? s.anchor : undefined);
        }
        press = { start: p, end: p, selecting: event.detail < 2 };
        focusTextInput();
        return true;
      }
      const state = env.state;
      const layer = state ? textLayerAt(state, p) : null;
      if (layer?.text) {
        beginText(env.doc, layer.id, layer.text, { click: p });
        if (state?.active !== layer.id) {
          ipc
            .imageCommand(env.doc, "image.layer.select", { id: layer.id, target: "pixels" })
            .catch(env.fail);
        }
        focusTextInput();
        return true;
      }
      const path = state ? pathAt(state, p, 6 / cx.camera().zoom) : null;
      if (path) {
        beginText(env.doc, null, textOnPath(style, path.path, path.offset));
        focusTextInput();
        return true;
      }
      press = { start: p, end: p, selecting: false };
      return true;
    },
    move: (event, cx) => {
      const p = cx.toDoc(event.clientX, event.clientY);
      if (!press) {
        const state = env.state;
        hoverPath =
          state && !sessionFor(env.doc)
            ? (pathAt(state, p, 6 / cx.camera().zoom)?.points ?? null)
            : null;
        return;
      }
      press.end = p;
      const s = sessionFor(env.doc);
      if (press.selecting && s?.layout) {
        setCaret(hitTest(s.layout, p), s.anchor);
      }
    },
    up: (_event, cx) => {
      const done = press;
      press = null;
      if (!done) return;
      if (!sessionFor(env.doc)) startNew(done.start, done.end, cx);
      else focusTextInput();
    },
    cancel: () => {
      press = null;
    },
    doubleClick: () => true,
    draw: (g, cx, time) => {
      const s = sessionFor(env.doc);
      if (press && !s) {
        const [x, y, w, h] = dragBox(press.start, press.end);
        if (w > 0 && h > 0) {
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
          antsLine(g, cx, 0);
        }
      }
      if (s) {
        drawSession(g, cx, s, time);
        // keep drawing so the caret blinks
        return true;
      }
      if (hoverPath) {
        strokePath(g, cx, hoverPath, false);
        g.lineWidth = 2 * cx.dpr();
        g.strokeStyle = ACCENT;
        g.stroke();
      }
      return false;
    },
  };
}

/** a double click on a text layer with any other tool starts editing it, like photoshop */
export function editTextAt(env: ToolEnv, p: Pt): boolean {
  const layer = env.state ? textLayerAt(env.state, p) : null;
  if (!layer?.text) return false;
  useImageTools.getState().set({ tool: "text" });
  beginText(env.doc, layer.id, layer.text, { click: p });
  if (env.state?.active !== layer.id) {
    ipc
      .imageCommand(env.doc, "image.layer.select", { id: layer.id, target: "pixels" })
      .catch(env.fail);
  }
  focusTextInput();
  return true;
}
