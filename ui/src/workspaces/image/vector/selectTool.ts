import type { VectorPath } from "../../../bindings/VectorPath";
import type { ViewportContext, ViewportTool } from "../../../components/viewport/tool";
import type { Pt, ToolEnv } from "../toolKit";
import {
  clonePath,
  deleteAnchor,
  hitNode,
  hitSegment,
  hitSub,
  moveAnchor,
  moveHandle,
  prunePath,
  toggleSmooth,
  translatePath,
} from "./bezier";
import { anchors, outline } from "./overlay";
import {
  type PathTarget,
  currentPath,
  pickableTargets,
  resolveTarget,
  sameTarget,
  sendPath,
  targetKey,
  useVector,
} from "./pathTarget";

// path selection (a) moves whole subpaths; direct selection (shift a) moves anchors and
// handles. both pick up the paths on show: the one the paths panel picked, the active
// layer's shape and vector mask, and the work path. shift adds to what is picked, alt
// click on an anchor turns it between corner and smooth, arrow keys nudge and delete
// removes what is picked.

type Drag =
  | { kind: "subs"; doc: string; start: Pt; base: VectorPath; subs: Set<number> }
  | { kind: "anchors"; doc: string; start: Pt; base: VectorPath; anchors: [number, number][] }
  | {
      kind: "handle";
      doc: string;
      base: VectorPath;
      sub: number;
      node: number;
      part: "in" | "out";
    };

let drag: Drag | null = null;

const anchorKey = (sub: number, node: number) => `${String(sub)}:${String(node)}`;
const parseKey = (k: string): [number, number] => {
  const [a = "0", b = "0"] = k.split(":");
  return [Number(a), Number(b)];
};

export function selectTool(env: ToolEnv): ViewportTool {
  const direct = env.tools.pathSelect === "direct";
  const session = () => useVector.getState();
  const tolerance = (cx: ViewportContext) => 6 / cx.camera().zoom;

  /** the targets the pointer may land on, the picked one first */
  const candidates = (): PathTarget[] => {
    const s = session();
    const out: PathTarget[] = [];
    if (s.doc === env.doc && s.target) out.push(s.target);
    if (env.state) {
      for (const t of pickableTargets(env.state))
        if (!out.some((o) => sameTarget(o, t))) out.push(t);
    }
    return out;
  };
  const pathOf = (t: PathTarget) => {
    const s = session();
    if (s.doc === env.doc && sameTarget(s.target, t)) return currentPath(env.doc, env.state)?.path;
    return env.state ? resolveTarget(env.state, t)?.path : undefined;
  };
  const show = (path: VectorPath, cx: ViewportContext) => {
    session().set({ pending: { key: targetKey(session().target), path } });
    cx.redraw();
  };
  const commit = () => {
    const cur = currentPath(env.doc, env.state);
    if (cur && env.state) void sendPath(env.doc, env.state, cur.path, env.fail);
  };
  /** handles show on picked anchors and their neighbours, like photoshop */
  const handlesOn = (path: VectorPath) => {
    const picked = new Set(session().anchors);
    return (si: number, ni: number) => {
      const sub = path.subpaths[si];
      if (!sub) return false;
      const n = sub.nodes.length;
      const near = [ni, ni - 1, ni + 1].map((k) => (sub.closed ? (k + n) % n : k));
      return near.some((k) => picked.has(anchorKey(si, k)));
    };
  };

  const downPath = (event: PointerEvent, p: Pt, tol: number) => {
    for (const t of candidates()) {
      const path = pathOf(t);
      if (!path) continue;
      const sub = hitSub(path, p, tol);
      if (sub === null) continue;
      const s = session();
      s.pick(env.doc, t);
      const now = new Set(session().subs);
      if (event.shiftKey) {
        if (now.has(sub)) now.delete(sub);
        else now.add(sub);
      } else if (!now.has(sub)) {
        now.clear();
        now.add(sub);
      }
      session().set({ subs: [...now] });
      drag = { kind: "subs", doc: env.doc, start: p, base: clonePath(path), subs: now };
      return true;
    }
    session().set({ subs: [] });
    return true;
  };

  const downDirect = (event: PointerEvent, p: Pt, tol: number, cx: ViewportContext) => {
    const s = session();
    // handles and anchors of the picked path first
    const cur = s.doc === env.doc && s.target ? currentPath(env.doc, env.state) : null;
    if (cur) {
      const hit = hitNode(cur.path, p, tol, handlesOn(cur.path));
      if (hit && hit.part !== "anchor") {
        drag = { kind: "handle", doc: env.doc, base: clonePath(cur.path), ...hit, part: hit.part };
        return true;
      }
      if (hit) {
        const key = anchorKey(hit.sub, hit.node);
        if (event.altKey) {
          const sub = cur.path.subpaths[hit.sub];
          const node = sub && toggleSmooth(sub, hit.node);
          if (node) {
            const path = clonePath(cur.path);
            const target = path.subpaths[hit.sub];
            if (target) target.nodes[hit.node] = node;
            show(path, cx);
            commit();
          }
          session().set({ anchors: [key] });
          return true;
        }
        const picked = new Set(s.anchors);
        if (event.shiftKey) {
          if (picked.has(key)) picked.delete(key);
          else picked.add(key);
        } else if (!picked.has(key)) {
          picked.clear();
          picked.add(key);
        }
        session().set({ anchors: [...picked] });
        drag = {
          kind: "anchors",
          doc: env.doc,
          start: p,
          base: clonePath(cur.path),
          anchors: [...picked].map(parseKey),
        };
        return true;
      }
    }
    // a segment of any path on show picks its two ends
    for (const t of candidates()) {
      const path = pathOf(t);
      if (!path) continue;
      const seg = hitSegment(path, p, tol);
      if (!seg) continue;
      session().pick(env.doc, t);
      const sub = path.subpaths[seg.sub];
      const n = sub?.nodes.length ?? 0;
      const ends: [number, number][] = [
        [seg.sub, seg.seg],
        [seg.sub, (seg.seg + 1) % Math.max(1, n)],
      ];
      const keys = new Set(event.shiftKey ? session().anchors : []);
      for (const [a, b] of ends) keys.add(anchorKey(a, b));
      session().set({ anchors: [...keys] });
      drag = {
        kind: "anchors",
        doc: env.doc,
        start: p,
        base: clonePath(path),
        anchors: [...keys].map(parseKey),
      };
      return true;
    }
    if (!event.shiftKey) session().set({ anchors: [] });
    return true;
  };

  const nudge = (dx: number, dy: number, cx: ViewportContext) => {
    const cur = currentPath(env.doc, env.state);
    const s = session();
    if (!cur) return false;
    if (direct) {
      if (s.anchors.length === 0) return false;
      const path = clonePath(cur.path);
      for (const [a, b] of s.anchors.map(parseKey)) {
        const sub = path.subpaths[a];
        const node = sub?.nodes[b];
        if (sub && node) sub.nodes[b] = moveAnchor(node, dx, dy);
      }
      show(path, cx);
    } else {
      if (s.subs.length === 0) return false;
      show(translatePath(cur.path, dx, dy, new Set(s.subs)), cx);
    }
    commit();
    return true;
  };

  return {
    cursor: "default",
    down: (event, cx) => {
      if (event.button !== 0 || !env.state) return false;
      const p = cx.toDoc(event.clientX, event.clientY);
      const tol = tolerance(cx);
      const took = direct ? downDirect(event, p, tol, cx) : downPath(event, p, tol);
      cx.redraw();
      return took;
    },
    move: (event, cx) => {
      const d = drag;
      if (!d || d.doc !== env.doc) return;
      const p = cx.toDoc(event.clientX, event.clientY);
      if (d.kind === "handle") {
        const path = clonePath(d.base);
        const sub = path.subpaths[d.sub];
        const node = sub?.nodes[d.node];
        if (!sub || !node) return;
        sub.nodes[d.node] = moveHandle(node, d.part, p, event.altKey);
        show(path, cx);
        return;
      }
      let dx = p[0] - d.start[0];
      let dy = p[1] - d.start[1];
      // shift keeps the move straight across or up and down
      if (event.shiftKey) {
        if (Math.abs(dx) > Math.abs(dy)) dy = 0;
        else dx = 0;
      }
      if (d.kind === "subs") {
        show(translatePath(d.base, dx, dy, d.subs), cx);
        return;
      }
      const path = clonePath(d.base);
      for (const [a, b] of d.anchors) {
        const sub = path.subpaths[a];
        const node = sub?.nodes[b];
        if (sub && node) sub.nodes[b] = moveAnchor(node, dx, dy);
      }
      show(path, cx);
    },
    up: () => {
      const d = drag;
      drag = null;
      if (d?.doc === env.doc) commit();
    },
    cancel: () => {
      if (drag?.doc === env.doc) commit();
      drag = null;
    },
    key: (event, cx) => {
      const step = event.shiftKey ? 10 : 1;
      const arrows: Record<string, Pt> = {
        ArrowLeft: [-step, 0],
        ArrowRight: [step, 0],
        ArrowUp: [0, -step],
        ArrowDown: [0, step],
      };
      const a = arrows[event.key];
      if (a) return nudge(a[0], a[1], cx);
      if (event.key !== "Delete" && event.key !== "Backspace") return false;
      const cur = currentPath(env.doc, env.state);
      const s = session();
      if (!cur) return false;
      let path = clonePath(cur.path);
      if (direct) {
        if (s.anchors.length === 0) return false;
        // delete from the end, so the anchors still to go keep their numbers
        const picked = s.anchors.map(parseKey).sort((x, y) => y[0] - x[0] || y[1] - x[1]);
        for (const [a, b] of picked) path = deleteAnchor(path, a, b);
        s.set({ anchors: [] });
      } else {
        if (s.subs.length === 0) return false;
        path = {
          subpaths: path.subpaths.map((sub, i) =>
            s.subs.includes(i) ? { ...sub, nodes: [] } : sub,
          ),
        };
        s.set({ subs: [] });
      }
      // a shape layer needs the empty subpaths to tell its items apart; other paths drop them
      if (s.target?.kind !== "shape") path = prunePath(path);
      show(path, cx);
      commit();
      return true;
    },
    draw: (g, cx) => {
      const s = session();
      for (const t of candidates()) {
        if (s.doc === env.doc && sameTarget(s.target, t)) continue;
        const path = pathOf(t);
        if (path) outline(g, cx, path, { faint: true });
      }
      const cur = s.doc === env.doc && s.target ? currentPath(env.doc, env.state) : null;
      if (!cur) return false;
      outline(g, cx, cur.path);
      if (direct) {
        const picked = new Set(s.anchors);
        anchors(g, cx, cur.path, (si, ni) => picked.has(anchorKey(si, ni)), handlesOn(cur.path));
      } else {
        const subs = new Set(s.subs);
        const only = {
          subpaths: cur.path.subpaths.map((sub, i) => (subs.has(i) ? sub : { ...sub, nodes: [] })),
        };
        anchors(
          g,
          cx,
          only,
          () => true,
          () => false,
        );
      }
      return false;
    },
  };
}
