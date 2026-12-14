// slider drags make far more changes than rust needs to hear about. the queue keeps one
// request in flight and folds everything that arrives meanwhile into the next one, so the
// picture follows the pointer and nothing queues up behind a slow render.

export interface PatchQueue<T> {
  push: (patch: T) => void;
  /** true while a request is running or waiting */
  busy: () => boolean;
}

export function createPatchQueue<T extends Record<string, unknown>>(
  send: (patch: T) => Promise<unknown>,
  onIdle?: () => void,
): PatchQueue<T> {
  let running = false;
  let pending: T | null = null;
  const pump = () => {
    if (running || !pending) return;
    const patch = pending;
    pending = null;
    running = true;
    void send(patch)
      .catch(() => undefined)
      .finally(() => {
        running = false;
        if (pending) pump();
        else onIdle?.();
      });
  };
  return {
    push: (patch) => {
      pending = { ...pending, ...patch };
      pump();
    },
    busy: () => running || pending !== null,
  };
}
