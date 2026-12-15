import { create } from "zustand";

import type { TextLayer } from "../../../bindings/TextLayer";
import type { TextLayout } from "../../../bindings/TextLayout";
import { ipc } from "../../../lib/ipc";
import { latest } from "../toolKit";
import { type Caret, type Pt, hitTest, layoutEnd } from "./caretMath";

// text being typed or edited with the type tool. nothing reaches the document while it is
// open: the engine draws it as a preview (PreviewRequest.text) and enter commits it as one
// step, `image.text.add` for new text or `image.text.set` for a layer that was edited, so
// escape can leave the document exactly as it was.

interface Snapshot {
  text: string;
  anchor: number;
  caret: number;
}

export interface TextSession {
  doc: string;
  /** the text layer being edited, or null for new text */
  layer: number | null;
  text: TextLayer;
  /** the layer as it was, to tell whether anything changed */
  original: TextLayer | null;
  /** the selection runs from anchor to caret; they are equal when nothing is selected */
  anchor: number;
  caret: number;
  /** the caret stays at the end of a wrapped line rather than the start of the next */
  atEnd: boolean;
  /** where up and down arrows aim across the line, kept while they repeat */
  goal: Pt | null;
  layout: TextLayout | null;
  /** an input method is composing this range, shown underlined */
  composing: [number, number] | null;
  /** the keyboard goes to the text: false while only a dialog (warp text) is open on it */
  typing: boolean;
  /** a click to turn into a caret once the layout arrives */
  pendingClick: Pt | null;
  undo: Snapshot[];
  redo: Snapshot[];
}

interface Store {
  session: TextSession | null;
  /** the hidden text field the keyboard types into, so a click on the canvas can give it
   * the focus back */
  input: HTMLTextAreaElement | null;
  set: (patch: Partial<TextSession>) => void;
  setSession: (session: TextSession | null) => void;
  setInput: (input: HTMLTextAreaElement | null) => void;
}

export const useTextSession = create<Store>()((set) => ({
  session: null,
  input: null,
  set: (patch) => {
    set((s) => (s.session ? { session: { ...s.session, ...patch } } : {}));
  },
  setSession: (session) => {
    set({ session });
  },
  setInput: (input) => {
    set({ input });
  },
}));

const get = () => useTextSession.getState();

/** asks the engine where the carets go, newest text only */
const relayout = latest(async (t: TextLayer) => {
  const layout = await ipc.imageTextLayout(t).catch(() => null);
  const s = get().session;
  if (!layout || s?.text !== t) return;
  const patch: Partial<TextSession> = { layout };
  if (s.pendingClick) {
    const hit = hitTest(layout, s.pendingClick);
    Object.assign(patch, {
      caret: hit.index,
      anchor: hit.index,
      atEnd: hit.atEnd,
      pendingClick: null,
    });
  }
  get().set(patch);
});

/** starts typing new text, or editing a text layer with the caret at a click */
export function beginText(
  doc: string,
  layer: number | null,
  text: TextLayer,
  options: { click?: Pt | null; typing?: boolean } = {},
) {
  const end = text.text.length;
  get().setSession({
    doc,
    layer,
    text,
    original: layer === null ? null : text,
    anchor: options.click ? 0 : end,
    caret: end,
    atEnd: false,
    goal: null,
    layout: null,
    composing: null,
    typing: options.typing ?? true,
    pendingClick: options.click ?? null,
    undo: [],
    redo: [],
  });
  relayout(text);
}

/** changes how the text looks (font, size, warp...) while it is open */
export function setTextStyle(patch: Partial<TextLayer>) {
  const s = get().session;
  if (!s) return;
  const text = { ...s.text, ...patch };
  get().set({ text });
  relayout(text);
}

/** typing, pasting or deleting: the field's whole value and selection */
export function setTextContent(
  value: string,
  anchor: number,
  caret: number,
  composing: [number, number] | null = null,
) {
  const s = get().session;
  if (!s) return;
  if (value === s.text.text) {
    setCaret({ index: caret, atEnd: false }, anchor);
    get().set({ composing });
    return;
  }
  const text = { ...s.text, text: value };
  // runs of typing undo together; a jump of the caret starts a new run
  const last = s.undo.at(-1);
  const continuing =
    last !== undefined &&
    composing === null &&
    s.composing === null &&
    Math.abs(value.length - s.text.text.length) === 1 &&
    s.caret === s.anchor &&
    last.caret !== s.caret;
  const undo = continuing
    ? s.undo
    : [...s.undo, { text: s.text.text, anchor: s.anchor, caret: s.caret }];
  get().set({
    text,
    anchor,
    caret,
    atEnd: false,
    goal: null,
    composing,
    pendingClick: null,
    undo: undo.slice(-200),
    redo: [],
  });
  relayout(text);
}

/** moves the caret; `anchor` keeps a selection, otherwise it collapses */
export function setCaret(to: Caret, anchor?: number, goal: Pt | null = null) {
  // a key or click that moves the caret wins over a click still waiting for the layout
  get().set({
    caret: to.index,
    atEnd: to.atEnd,
    anchor: anchor ?? to.index,
    goal,
    pendingClick: null,
  });
}

/** steps back or forward through this session's typing */
export function undoTyping(redo = false) {
  const s = get().session;
  if (!s) return;
  const from = redo ? s.redo : s.undo;
  const snap = from.at(-1);
  if (!snap) return;
  const here = { text: s.text.text, anchor: s.anchor, caret: s.caret };
  const text = { ...s.text, text: snap.text };
  get().set({
    text,
    anchor: snap.anchor,
    caret: snap.caret,
    undo: redo ? [...s.undo, here] : s.undo.slice(0, -1),
    redo: redo ? s.redo.slice(0, -1) : [...s.redo, here],
  });
  relayout(text);
}

/** the caret clamped to what the layout knows, while a new layout is on its way */
export function caretOf(s: TextSession): Caret {
  const end = s.layout ? Math.min(layoutEnd(s.layout), s.text.text.length) : s.text.text.length;
  return { index: Math.min(s.caret, end), atEnd: s.atEnd };
}

function same(a: TextLayer, b: TextLayer) {
  return JSON.stringify(a) === JSON.stringify(b);
}

/**
 * finishes typing as one undoable step. new text that is still empty makes nothing, and an
 * edited layer whose text was all deleted is removed, like photoshop.
 */
export async function commitText(): Promise<void> {
  const s = get().session;
  if (!s) return;
  get().setSession(null);
  const empty = s.text.text.trim() === "";
  if (s.layer === null) {
    if (empty) return;
    await ipc.imageCommand(s.doc, "image.text.add", { text: s.text });
    return;
  }
  if (empty) {
    await ipc.imageCommand(s.doc, "image.layer.remove", { ids: [s.layer] });
    return;
  }
  if (s.original && same(s.original, s.text)) return;
  await ipc.imageCommand(s.doc, "image.text.set", { id: s.layer, text: s.text });
}

/** drops what was typed; the document never saw it */
export function cancelText() {
  get().setSession(null);
}
