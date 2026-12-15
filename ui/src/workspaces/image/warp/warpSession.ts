import { useCallback, useEffect, useRef, useState } from "react";

import { ipc } from "../../../lib/ipc";

/**
 * liquify and puppet warp share one live mesh in the engine. this opens it when the
 * dialog does and closes it when the dialog goes, and runs every call in order, so a
 * brush move can never overtake the begin before it. the engine keeps the picture's
 * preview on the gpu, so nothing here touches pixels.
 */
export function useWarpSession(doc: string, layer: number, fail: (err: unknown) => void) {
  const chain = useRef<Promise<unknown>>(Promise.resolve());
  const open = useRef(false);
  const [ready, setReady] = useState(false);

  const enqueue = useCallback(<T>(work: () => Promise<T>): Promise<T> => {
    const next = chain.current.then(work);
    chain.current = next.catch(() => undefined);
    return next;
  }, []);

  const begin = useCallback(
    (density: number | null = null) =>
      enqueue(async () => {
        await ipc.imageWarpBegin(doc, layer, density);
        open.current = true;
        setReady(true);
      }).catch(fail),
    [doc, layer, enqueue, fail],
  );

  const end = useCallback(
    (keep: boolean, title: string) =>
      enqueue(async () => {
        if (!open.current) return;
        open.current = false;
        setReady(false);
        await ipc.imageWarpEnd(doc, keep, title);
      }),
    [doc, enqueue],
  );

  useEffect(() => {
    void begin();
    return () => {
      void end(false, "").catch(() => undefined);
    };
    // the session is for one layer of one document; begin and end only change with them
  }, [begin, end]);

  return { ready, enqueue, begin, end };
}
