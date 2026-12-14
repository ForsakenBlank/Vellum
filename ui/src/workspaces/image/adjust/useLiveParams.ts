import { useEffect, useRef, useState } from "react";

import type { Params } from "./controls";
import { type PatchQueue, createPatchQueue } from "./patchQueue";

interface Edit {
  /** the settings the window held when this stretch of editing began or settled */
  base: Params;
  patch: Params;
  busy: boolean;
}

/** settings that follow the pointer. changes show at once and go to rust through a queue
 * that never has more than one request in flight; once rust's own copy catches up, the
 * window shows that again, so undo and redo still win. */
export function useLiveParams(params: Params, send: (patch: Params) => Promise<unknown>) {
  const [edit, setEdit] = useState<Edit | null>(null);
  const latest = useRef(params);
  const sender = useRef(send);
  useEffect(() => {
    latest.current = params;
    sender.current = send;
  });
  const queue = useRef<PatchQueue<Params> | null>(null);
  const change = (patch: Params) => {
    setEdit((e) => {
      // an edit that rust has caught up with is over, so this one starts afresh
      const live = e !== null && (e.busy || e.base === latest.current);
      return {
        base: live ? e.base : latest.current,
        patch: { ...(live ? e.patch : {}), ...patch },
        busy: true,
      };
    });
    // made here and not while rendering, since it reads the refs above
    queue.current ??= createPatchQueue<Params>(
      (next) => sender.current(next),
      () => {
        setEdit((e) => (e ? { ...e, busy: false, base: latest.current } : e));
      },
    );
    queue.current.push(patch);
  };
  const showing = edit !== null && (edit.busy || edit.base === params);
  return { values: showing ? { ...params, ...edit.patch } : params, change };
}
