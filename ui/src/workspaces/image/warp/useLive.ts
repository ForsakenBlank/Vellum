import { useMemo, useRef } from "react";

/**
 * a value a tool reads on every pointer move. the tool lives as long as the dialog, so it
 * cannot take the value as a prop; it calls `get` instead, and the dialog calls `set`
 * from event handlers and effects.
 */
export function useLive<T>(initial: T): { get: () => T; set: (value: T) => void } {
  const holder = useRef(initial);
  return useMemo(
    () => ({
      get: () => holder.current,
      set: (value: T) => {
        holder.current = value;
      },
    }),
    [],
  );
}
