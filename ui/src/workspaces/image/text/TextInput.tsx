import { useEffect, useLayoutEffect, useRef } from "react";

import { toScreen } from "../../../lib/viewport/camera";
import { isMac } from "../../../lib/keys";
import { useViewCamera } from "../viewCamera";
import {
  type Caret,
  type Pt,
  caretAt,
  lineEnd,
  lineStart,
  moveVertical,
  nextChar,
  nextWord,
  prevChar,
  prevWord,
} from "./caretMath";
import {
  cancelText,
  caretOf,
  commitText,
  setCaret,
  setTextContent,
  undoTyping,
  useTextSession,
} from "./textSession";

/**
 * the hidden text field the type tool types into. the browser does what it is good at:
 * typing, deleting, input methods for non latin scripts, copy, cut and paste. the field
 * always holds the session's text and selection, so those just work, and its value comes
 * back to the session on every change. moving the caret is done here instead, from the
 * engine's layout, so up, down, home and end follow the lines as they are drawn. the field
 * sits at the caret so an input method's candidate window opens next to it.
 */
export function TextInput({ doc, fail }: { doc: string; fail: (err: unknown) => void }) {
  const session = useTextSession((s) =>
    s.session?.doc === doc && s.session.typing ? s.session : null,
  );
  const setInput = useTextSession((s) => s.setInput);
  const view = useViewCamera((s) => s.views[doc]);
  const ref = useRef<HTMLTextAreaElement>(null);
  const composeStart = useRef<number | null>(null);
  const open = session !== null;

  useEffect(() => {
    const el = ref.current;
    setInput(el);
    if (open) el?.focus({ preventScroll: true });
    return () => {
      setInput(null);
    };
  }, [open, setInput]);

  // the field follows the session: its text, and its selection unless it is composing
  const text = session?.text.text ?? "";
  const anchor = session?.anchor ?? 0;
  const caret = session?.caret ?? 0;
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || !open) return;
    if (el.value !== text) el.value = text;
    if (composeStart.current !== null) return;
    const lo = Math.min(anchor, caret);
    const hi = Math.max(anchor, caret);
    const dir = caret < anchor ? "backward" : "forward";
    if (el.selectionStart !== lo || el.selectionEnd !== hi || el.selectionDirection !== dir) {
      el.setSelectionRange(lo, hi, dir);
    }
  }, [open, text, anchor, caret]);

  // the field sits at the top of the caret, in css pixels over the viewport
  const seg = session?.layout ? caretAt(session.layout, caretOf(session).index) : null;
  const segKey = seg ? seg.join(",") : "";
  useLayoutEffect(() => {
    const el = ref.current;
    const parent = el?.parentElement;
    const canvas = parent?.querySelector<HTMLCanvasElement>('[data-testid="gpu-viewport"]');
    if (!el || !parent || !canvas || !view || !segKey) return;
    const [, , tx, ty] = segKey.split(",").map(Number) as [number, number, number, number];
    const dpr = window.devicePixelRatio || 1;
    const [sx, sy] = toScreen(view.camera, view.size, tx, ty);
    const box = canvas.getBoundingClientRect();
    const outer = parent.getBoundingClientRect();
    el.style.left = `${String(sx / dpr + box.left - outer.left)}px`;
    el.style.top = `${String(sy / dpr + box.top - outer.top)}px`;
  }, [segKey, view]);

  if (!session) return null;

  const read = (el: HTMLTextAreaElement) => {
    const backward = el.selectionDirection === "backward";
    const a = backward ? el.selectionEnd : el.selectionStart;
    const c = backward ? el.selectionStart : el.selectionEnd;
    const start = composeStart.current;
    const composing: [number, number] | null =
      start === null ? null : [start, Math.max(start, el.selectionEnd)];
    setTextContent(el.value, a, c, composing);
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    // keys belong to an input method while it composes, enter included
    if (e.nativeEvent.isComposing || e.key === "Process") return;
    const s = useTextSession.getState().session;
    if (!s) return;
    const ctrl = isMac ? e.metaKey : e.ctrlKey;
    const word = isMac ? e.altKey : e.ctrlKey;
    const field = e.currentTarget;
    // the field's own selection follows at once: react reads it for onSelect straight after
    // this handler, before the next render would set it
    const move = (to: Caret, anchor?: number, goal: Pt | null = null) => {
      setCaret(to, anchor, goal);
      const n = useTextSession.getState().session;
      if (!n) return;
      const lo = Math.min(n.anchor, n.caret);
      const hi = Math.max(n.anchor, n.caret);
      field.setSelectionRange(lo, hi, n.caret < n.anchor ? "backward" : "forward");
    };
    const claim = () => {
      e.preventDefault();
      e.stopPropagation();
    };
    if (e.key === "Enter" && !e.shiftKey) {
      // shift enter starts a new line; enter alone (or ctrl enter) commits
      claim();
      commitText().catch(fail);
      return;
    }
    if (e.key === "Escape") {
      claim();
      cancelText();
      return;
    }
    if (ctrl && !e.altKey && (e.key === "z" || e.key === "Z" || e.key === "y")) {
      claim();
      undoTyping(e.key === "y" || e.shiftKey);
      return;
    }
    if (ctrl && (e.key === "a" || e.key === "A")) {
      claim();
      move({ index: s.text.text.length, atEnd: false }, 0);
      return;
    }
    if (e.key === "Tab") {
      claim();
      return;
    }
    const value = s.text.text;
    const here = caretOf(s);
    const lo = Math.min(s.anchor, here.index);
    const hi = Math.max(s.anchor, here.index);
    const keep = e.shiftKey ? s.anchor : undefined;
    const layout = s.layout;
    switch (e.key) {
      case "ArrowLeft":
      case "ArrowRight": {
        claim();
        const right = e.key === "ArrowRight";
        if (!e.shiftKey && lo !== hi && !word) {
          // an arrow on a selection goes to its edge
          move({ index: right ? hi : lo, atEnd: false });
          return;
        }
        const to = right
          ? (word ? nextWord : nextChar)(value, here.index)
          : (word ? prevWord : prevChar)(value, here.index);
        move({ index: to, atEnd: false }, keep);
        return;
      }
      case "ArrowUp":
      case "ArrowDown": {
        claim();
        if (!layout) return;
        const moved = moveVertical(layout, here, e.key === "ArrowUp" ? -1 : 1, s.goal);
        move(moved.caret, keep, moved.goal);
        return;
      }
      case "Home":
      case "End": {
        claim();
        const home = e.key === "Home";
        if (ctrl || !layout) {
          move({ index: home ? 0 : value.length, atEnd: false }, keep);
          return;
        }
        move(home ? lineStart(layout, here) : lineEnd(layout, here, value), keep);
        return;
      }
    }
  };

  return (
    <textarea
      ref={ref}
      aria-label="Text being typed. Enter commits, Shift Enter starts a new line, Esc cancels"
      data-testid="type-input"
      spellCheck={false}
      autoComplete="off"
      autoCapitalize="off"
      wrap="off"
      className="pointer-events-none absolute z-10 resize-none overflow-hidden border-0 bg-transparent p-0 text-transparent caret-transparent opacity-0 outline-none"
      style={{
        width: 2,
        height: Math.max(12, session.text.size * (view?.camera.zoom ?? 1)),
        fontSize: Math.max(12, Math.min(64, session.text.size * (view?.camera.zoom ?? 1))),
      }}
      onKeyDown={onKeyDown}
      onInput={(e) => {
        read(e.currentTarget);
      }}
      onSelect={(e) => {
        if (composeStart.current === null) read(e.currentTarget);
      }}
      onCompositionStart={(e) => {
        composeStart.current = Math.min(
          e.currentTarget.selectionStart,
          e.currentTarget.selectionEnd,
        );
      }}
      onCompositionUpdate={(e) => {
        read(e.currentTarget);
      }}
      onCompositionEnd={(e) => {
        composeStart.current = null;
        read(e.currentTarget);
      }}
    />
  );
}
