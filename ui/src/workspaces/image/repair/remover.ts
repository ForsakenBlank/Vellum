import { create } from "zustand";

import type { RemoveMark } from "../../../bindings/RemoveMark";
import { ipc } from "../../../lib/ipc";

// what the object remover's brush has marked. the marks stay on the picture until the
// model has filled them in, so it is clear what is being worked on.

interface Sent {
  /** none until rust has answered with one */
  job: number | null;
  marks: RemoveMark[];
}

interface Remover {
  /** painted, and waiting for the button, by document */
  marks: Partial<Record<string, RemoveMark[]>>;
  /** handed over to a job that may still be working */
  sent: Partial<Record<string, Sent[]>>;
  add: (doc: string, mark: RemoveMark) => void;
  clear: (doc: string) => void;
}

export const useRemover = create<Remover>()((set) => ({
  marks: {},
  sent: {},
  add: (doc, mark) => {
    set((s) => ({ marks: { ...s.marks, [doc]: [...(s.marks[doc] ?? []), mark] } }));
  },
  clear: (doc) => {
    set((s) => ({ marks: { ...s.marks, [doc]: [] } }));
  },
}));

/** starts removing what is marked, or what is selected when nothing is */
export async function removeObject(doc: string, fail: (err: unknown) => void) {
  const marks = useRemover.getState().marks[doc] ?? [];
  const mine = (s: Sent) => s.marks === marks;
  const update = (change: (sent: Sent[]) => Sent[], back: RemoveMark[] = []) => {
    useRemover.setState((s) => ({
      marks: { ...s.marks, [doc]: [...back, ...(s.marks[doc] ?? [])] },
      sent: { ...s.sent, [doc]: change(s.sent[doc] ?? []) },
    }));
  };
  // out of the waiting ones at once, so a quick second stroke does not send them again
  useRemover.getState().clear(doc);
  if (marks.length > 0) update((sent) => [...sent, { job: null, marks }]);
  try {
    const job = await ipc.imageRemoveObject(doc, marks);
    update((sent) => sent.map((s) => (mine(s) ? { job, marks } : s)));
  } catch (err) {
    // the marks come back, so nothing has to be painted again
    update((sent) => sent.filter((s) => !mine(s)), marks);
    fail(err);
  }
}

/** the marks to show: those waiting, and those a job in `working` has */
export function marksToShow(
  marks: readonly RemoveMark[],
  sent: readonly Sent[],
  working: (job: number) => boolean,
): RemoveMark[] {
  return [
    ...sent.filter((s) => s.job === null || working(s.job)).flatMap((s) => s.marks),
    ...marks,
  ];
}
