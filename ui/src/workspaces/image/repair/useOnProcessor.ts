import { useEffect, useState } from "react";

import { ipc } from "../../../lib/ipc";

/** true once it is known that ai models run on the processor rather than a graphics card */
export function useOnProcessor(): boolean {
  const [cpu, setCpu] = useState(false);
  useEffect(() => {
    let stale = false;
    ipc
      .aiStatus()
      .then((s) => {
        if (!stale) setCpu(s.active === "cpu");
      })
      .catch(() => undefined);
    return () => {
      stale = true;
    };
  }, []);
  return cpu;
}
