import { describe, expect, it } from "vitest";

import type { CaretLine } from "../../../bindings/CaretLine";
import type { TextLayout } from "../../../bindings/TextLayout";
import {
  caretAt,
  hitTest,
  layoutBounds,
  lineEnd,
  lineOf,
  lineStart,
  moveVertical,
  nextChar,
  nextWord,
  paragraphAt,
  prevChar,
  prevWord,
  replaceRange,
  selectionShapes,
  wordAt,
} from "./caretMath";

// a layout like the engine's for a monospace font: every character 10 pixels wide, lines
// 20 pixels apart, carets from 4 below the baseline to 12 above it
function mono(lines: [start: number, end: number, x?: number][]): TextLayout {
  return {
    missingFont: false,
    lines: lines.map(([start, end, x = 0], n): CaretLine => {
      const base = 20 + n * 20;
      return {
        start,
        end,
        carets: Array.from({ length: end - start + 1 }, (_, k) => [
          x + k * 10,
          base + 4,
          x + k * 10,
          base - 12,
        ]),
      };
    }),
  };
}

// "hello world\nok": the first line ends at 11, the break is 11, the second runs 12 to 14
const twoLines = mono([
  [0, 11],
  [12, 14],
]);
// "one two three" wrapped after "two ": the lines meet at 8
const wrapped = mono([
  [0, 8],
  [8, 13],
]);

describe("caret positions", () => {
  it("finds the line a position is on, and where its caret stands", () => {
    expect(lineOf(twoLines, 0)).toBe(0);
    expect(lineOf(twoLines, 11)).toBe(0);
    expect(lineOf(twoLines, 12)).toBe(1);
    expect(caretAt(twoLines, 3)).toEqual([30, 24, 30, 8]);
    expect(caretAt(twoLines, 13)).toEqual([10, 44, 10, 28]);
  });

  it("puts a position where wrapped lines meet on the next line unless told otherwise", () => {
    expect(lineOf(wrapped, 8)).toBe(1);
    expect(lineOf(wrapped, 8, true)).toBe(0);
    expect(caretAt(wrapped, 8)?.[0]).toBe(0);
    expect(caretAt(wrapped, 8, true)?.[0]).toBe(80);
  });

  it("clamps positions past the end while a new layout is on its way", () => {
    expect(caretAt(twoLines, 99)).toEqual([20, 44, 20, 28]);
    expect(caretAt({ lines: [], missingFont: false }, 0)).toBeNull();
  });
});

describe("clicks", () => {
  it("lands on the nearest caret on the nearest line", () => {
    expect(hitTest(twoLines, [34, 15]).index).toBe(3);
    expect(hitTest(twoLines, [36, 15]).index).toBe(4);
    expect(hitTest(twoLines, [11, 38]).index).toBe(13);
    // far right of a line is its end, above the text is the first line
    expect(hitTest(twoLines, [500, 15]).index).toBe(11);
    expect(hitTest(twoLines, [20, -100]).index).toBe(2);
  });

  it("keeps a click past the end of a wrapped line on that line", () => {
    const hit = hitTest(wrapped, [200, 15]);
    expect(hit).toEqual({ index: 8, atEnd: true });
    expect(hitTest(wrapped, [-5, 38])).toEqual({ index: 8, atEnd: false });
  });

  it("follows carets that are not level, like text on a path", () => {
    // a line rising to the right: each caret is 10 right and 10 up from the last
    const slope: TextLayout = {
      missingFont: false,
      lines: [
        {
          start: 0,
          end: 3,
          carets: [0, 1, 2, 3].map((k) => [k * 10, 100 - k * 10, k * 10, 84 - k * 10]),
        },
      ],
    };
    expect(hitTest(slope, [21, 72]).index).toBe(2);
  });
});

describe("arrow keys", () => {
  it("goes up and down a line keeping the column", () => {
    const three = mono([
      [0, 10],
      [11, 13],
      [14, 24],
    ]);
    const down = moveVertical(three, { index: 8, atEnd: false }, 1, null);
    // the short middle line ends before column 8, so the caret goes to its end
    expect(down.caret.index).toBe(13);
    const again = moveVertical(three, down.caret, 1, down.goal);
    // the goal remembers column 8 for the next line
    expect(again.caret.index).toBe(22);
    expect(moveVertical(three, again.caret, -1, again.goal).caret.index).toBe(13);
  });

  it("goes to the very start or end past the first or last line", () => {
    expect(moveVertical(twoLines, { index: 4, atEnd: false }, -1, null).caret.index).toBe(0);
    expect(moveVertical(twoLines, { index: 13, atEnd: false }, 1, null).caret.index).toBe(14);
  });

  it("finds the start and end of a line, leaving out a wrapped line's last space", () => {
    const text = "one two three";
    expect(lineStart(wrapped, { index: 5, atEnd: false }).index).toBe(0);
    expect(lineEnd(wrapped, { index: 5, atEnd: false }, text)).toEqual({ index: 7, atEnd: false });
    expect(lineEnd(wrapped, { index: 10, atEnd: false }, text)).toEqual({
      index: 13,
      atEnd: false,
    });
    expect(lineStart(wrapped, { index: 8, atEnd: true }).index).toBe(0);
  });

  it("steps over whole characters, emoji and accents included", () => {
    const text = "a👍🏽é!";
    expect(nextChar(text, 0)).toBe(1);
    // a thumbs up with a skin tone is one character of four code units
    expect(nextChar(text, 1)).toBe(5);
    expect(prevChar(text, 5)).toBe(1);
    expect(nextChar(text, 5)).toBe(6);
    expect(prevChar(text, 0)).toBe(0);
    expect(nextChar(text, text.length)).toBe(text.length);
  });

  it("jumps by words with ctrl", () => {
    const text = "hello, big world";
    expect(nextWord(text, 0)).toBe(5);
    expect(nextWord(text, 5)).toBe(7);
    expect(nextWord(text, 7)).toBe(11);
    expect(nextWord(text, 11)).toBe(text.length);
    expect(prevWord(text, text.length)).toBe(11);
    expect(prevWord(text, 11)).toBe(7);
    expect(prevWord(text, 8)).toBe(7);
    expect(prevWord(text, 0)).toBe(0);
  });
});

describe("selections", () => {
  it("double click picks a word and triple click a paragraph", () => {
    const text = "hello big world\nnext line";
    expect(wordAt(text, 7)).toEqual([6, 9]);
    expect(wordAt(text, 9)).toEqual([6, 9]);
    expect(wordAt(text, 0)).toEqual([0, 5]);
    expect(wordAt("", 0)).toEqual([0, 0]);
    expect(paragraphAt(text, 3)).toEqual([0, 15]);
    expect(paragraphAt(text, 18)).toEqual([16, 25]);
  });

  it("outlines one shape per line, following the tops then the bottoms", () => {
    const shapes = selectionShapes(twoLines, 9, 13);
    expect(shapes).toHaveLength(2);
    expect(shapes[0]).toEqual([
      [90, 8],
      [100, 8],
      [110, 8],
      [110, 24],
      [100, 24],
      [90, 24],
    ]);
    expect(shapes[1]).toEqual([
      [0, 28],
      [10, 28],
      [10, 44],
      [0, 44],
    ]);
    // backwards is the same selection, and an empty one draws nothing
    expect(selectionShapes(twoLines, 13, 9)).toEqual(shapes);
    expect(selectionShapes(twoLines, 4, 4)).toEqual([]);
  });

  it("measures the text and replaces what is selected", () => {
    expect(layoutBounds(twoLines)).toEqual([0, 8, 110, 44]);
    expect(layoutBounds({ lines: [], missingFont: false })).toBeNull();
    expect(replaceRange("hello world", 6, 11, "there")).toEqual({ text: "hello there", caret: 11 });
    expect(replaceRange("abc", 3, 1, "")).toEqual({ text: "a", caret: 1 });
  });
});
