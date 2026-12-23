import { useCallback, useEffect, useRef, useState } from "react";

/**
 * sends whole values one at a time, always the newest. a slider drag then never builds up
 * a line of old positions to work through.
 */
export function newestFirst<T>(
  send: (value: T) => Promise<unknown>,
  settled: (err: unknown) => void,
): (value: T) => void {
  let busy = false;
  let next: { value: T } | null = null;
  const pump = () => {
    if (busy || !next) return;
    const { value } = next;
    next = null;
    busy = true;
    send(value).then(
      () => {
        busy = false;
        if (next) pump();
        else settled(null);
      },
      (err: unknown) => {
        busy = false;
        next = null;
        settled(err);
      },
    );
  };
  return (value) => {
    next = { value };
    pump();
  };
}

interface Edit<T> {
  /** what the document held when this edit began or settled */
  base: T | null;
  next: T;
  busy: boolean;
}

/**
 * settings that follow the pointer. a change shows at once and goes to rust; once the
 * document catches up the window shows its copy again, so undo and redo still win.
 */
export function useSettings<T extends object>(
  saved: T | null,
  send: (value: T) => Promise<unknown>,
  fail: (err: unknown) => void,
): { values: T | null; change: (patch: Partial<T>) => void } {
  const [edit, setEdit] = useState<Edit<T> | null>(null);
  const values = edit && (edit.busy || edit.base === saved) ? edit.next : saved;
  const now = useRef({ saved, values, send, fail });
  useEffect(() => {
    now.current = { saved, values, send, fail };
  });
  const push = useRef<((value: T) => void) | null>(null);
  const change = useCallback((patch: Partial<T>) => {
    if (!now.current.values) return;
    const next = { ...now.current.values, ...patch };
    // two changes before the next render build on each other
    now.current = { ...now.current, values: next };
    setEdit({ base: now.current.saved, next, busy: true });
    push.current ??= newestFirst<T>(
      (value) => now.current.send(value),
      (err) => {
        if (err !== null) {
          setEdit(null);
          now.current.fail(err);
          return;
        }
        setEdit((e) => (e ? { ...e, busy: false, base: now.current.saved } : e));
      },
    );
    push.current(next);
  }, []);
  return { values, change };
}
