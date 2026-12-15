import { describe, expect, it } from "vitest";

import { beginStroke, noSource, sourceAt, withPoint } from "./cloneSource";

describe("clone source", () => {
  it("cannot paint before a source is set", () => {
    expect(beginStroke(noSource, [10, 10], true)).toBeNull();
    expect(sourceAt(noSource, [10, 10])).toBeNull();
  });

  it("works out the offset from where the first stroke starts", () => {
    const begun = beginStroke(withPoint([100, 50]), [20, 30], true);
    expect(begun?.offset).toEqual([80, 20]);
    expect(begun?.next).toEqual({ point: [100, 50], offset: [80, 20] });
  });

  it("keeps the offset for later strokes when aligned", () => {
    const first = beginStroke(withPoint([100, 50]), [20, 30], true);
    const second = beginStroke(first?.next ?? noSource, [200, 200], true);
    expect(second?.offset).toEqual([80, 20]);
  });

  it("starts from the source point again every stroke when not aligned", () => {
    const first = beginStroke(withPoint([100, 50]), [20, 30], false);
    expect(first?.next.offset).toBeNull();
    const second = beginStroke(first?.next ?? noSource, [200, 200], false);
    expect(second?.offset).toEqual([-100, -150]);
  });

  it("an alt click starts over", () => {
    const first = beginStroke(withPoint([100, 50]), [20, 30], true);
    const again = beginStroke(withPoint([5, 5]), [20, 30], true);
    expect(first?.offset).toEqual([80, 20]);
    expect(again?.offset).toEqual([-15, -25]);
  });

  it("follows the brush once the offset is known, and sits at the point before that", () => {
    expect(sourceAt(withPoint([100, 50]), [20, 30])).toEqual([100, 50]);
    expect(sourceAt({ point: [100, 50], offset: [80, 20] }, [30, 40])).toEqual([110, 60]);
  });
});
