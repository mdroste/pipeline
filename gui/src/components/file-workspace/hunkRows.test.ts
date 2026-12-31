import { expect, it } from "vitest";
import { fileHunks } from "../../lib/fileDiff";
import { placeHunks, textLines } from "./hunkRows";

const text = (lines: string[]) => lines.map((line) => `${line}\n`).join("");
const numbered = (count: number) =>
  Array.from({ length: count }, (_, index) => `line ${index + 1}`);

it("ends a line at its line break instead of starting an empty one", () => {
  expect(textLines("")).toEqual([]);
  expect(textLines("a")).toEqual(["a"]);
  expect(textLines("a\n\n")).toEqual(["a", ""]);
  expect(textLines("\n")).toEqual([""]);
});

it("shares the lines between two close changes and skips those between far ones", () => {
  const old = numbered(30);
  const next = [...old];
  next[4] = "changed";
  next[8] = "changed too";
  next.splice(24, 1, "one", "two");
  const before = text(old);
  const hunks = fileHunks(before, text(next));
  expect(hunks).toHaveLength(3);
  const [first, second, third] = placeHunks(before, hunks, 0, 40);
  const shown = (rows: { kind: string; text: string }[]) =>
    rows.map((row) => (row.kind === "hunk" ? "…" : row.text));
  expect(shown(first.above)).toEqual(["…", "line 2", "line 3", "line 4"]);
  expect(first.below).toEqual([]);
  expect(shown(second.above)).toEqual(["line 6", "line 7", "line 8"]);
  expect(shown(second.below)).toEqual(["line 10", "line 11", "line 12"]);
  expect(shown(third.above)).toEqual(["…", "line 22", "line 23", "line 24"]);
  // One line became two, so the new file runs a line ahead after it.
  expect(third.newLine).toBe(25);
  expect(third.below[0]).toMatchObject({ oldLine: 26, newLine: 27 });
});

it("numbers a later page as if the earlier changes were on it", () => {
  const old = numbered(12);
  const next = ["new", ...old];
  next[8] = "changed";
  const before = text(old);
  const hunks = fileHunks(before, text(next));
  const [only, ...rest] = placeHunks(before, hunks, 1, 2);
  expect(rest).toEqual([]);
  expect(only.hunk.line).toBe(8);
  expect(only.newLine).toBe(9);
  expect(only.above.at(-1)).toMatchObject({ oldLine: 7, newLine: 8 });
});

it("cuts a very long unchanged line", () => {
  const before = `${"x".repeat(5_000)}\nold\n`;
  const hunks = fileHunks(before, `${"x".repeat(5_000)}\nnew\n`);
  expect(placeHunks(before, hunks, 0, 1)[0].above[0].text).toHaveLength(2_001);
});
