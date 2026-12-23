import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { newestFirst, useSettings } from "./settingsQueue";

/** a send that finishes when the test says so */
function slow<T>() {
  const sent: T[] = [];
  const waiting: { ok: () => void; no: (err: unknown) => void }[] = [];
  const send = (value: T) =>
    new Promise<void>((ok, no) => {
      sent.push(value);
      waiting.push({ ok, no });
    });
  return { sent, send, next: () => waiting.shift() };
}

const tick = () => new Promise((r) => setTimeout(r, 0));

describe("sending the newest value", () => {
  it("skips the ones in between and says when it is done", async () => {
    const s = slow<number>();
    const settled = vi.fn();
    const push = newestFirst(s.send, settled);
    [1, 2, 3, 4].forEach(push);
    expect(s.sent).toEqual([1]);
    s.next()?.ok();
    await tick();
    expect(s.sent).toEqual([1, 4]);
    expect(settled).not.toHaveBeenCalled();
    s.next()?.ok();
    await tick();
    expect(settled).toHaveBeenCalledExactlyOnceWith(null);
  });

  it("drops what is waiting after a failure and works again", async () => {
    const s = slow<number>();
    const settled = vi.fn();
    const push = newestFirst(s.send, settled);
    push(1);
    push(2);
    s.next()?.no("no");
    await tick();
    expect(s.sent).toEqual([1]);
    expect(settled).toHaveBeenCalledWith("no");
    push(3);
    expect(s.sent).toEqual([1, 3]);
  });
});

describe("settings that follow the pointer", () => {
  interface S {
    edge: number;
    hair: number;
  }
  const saved: S = { edge: 0, hair: 0.4 };

  it("shows a change at once, then the document's copy", async () => {
    const s = slow<S>();
    const { result, rerender } = renderHook(({ doc }) => useSettings(doc, s.send, vi.fn()), {
      initialProps: { doc: saved },
    });
    act(() => {
      result.current.change({ edge: 0.5 });
      result.current.change({ hair: 1 });
    });
    expect(result.current.values).toEqual({ edge: 0.5, hair: 1 });
    await act(async () => {
      s.next()?.ok();
      await tick();
      s.next()?.ok();
      await tick();
    });
    // the second send holds both changes
    expect(s.sent.at(-1)).toEqual({ edge: 0.5, hair: 1 });
    // an undo brings the old settings back
    const undone = { ...saved };
    rerender({ doc: undone });
    expect(result.current.values).toBe(undone);
  });

  it("goes back to the document's copy when a change is refused", async () => {
    const s = slow<S>();
    const fail = vi.fn();
    const { result } = renderHook(() => useSettings(saved, s.send, fail));
    act(() => {
      result.current.change({ edge: 1 });
    });
    await act(async () => {
      s.next()?.no("bad file");
      await tick();
    });
    expect(result.current.values).toBe(saved);
    expect(fail).toHaveBeenCalledWith("bad file");
  });
});
