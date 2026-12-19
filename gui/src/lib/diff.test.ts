import { describe, it, expect } from "vitest";
import { lineDiff, type DiffOp } from "./diff";

/** The full-table walk lineDiff used before it skipped shared leading lines. */
function fullTableDiff(a: string, b: string): DiffOp[] {
  const aLines = a.split("\n");
  const bLines = b.split("\n");
  const n = aLines.length;
  const m = bLines.length;
  const dp: number[][] = Array.from({ length: n + 1 }, () =>
    new Array(m + 1).fill(0),
  );
  for (let i = n - 1; i >= 0; i--)
    for (let j = m - 1; j >= 0; j--)
      dp[i][j] =
        aLines[i] === bLines[j]
          ? dp[i + 1][j + 1] + 1
          : Math.max(dp[i + 1][j], dp[i][j + 1]);
  const ops: DiffOp[] = [];
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (aLines[i] === bLines[j]) {
      ops.push({ type: "same", text: aLines[i] });
      i++;
      j++;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) {
      ops.push({ type: "del", text: aLines[i++] });
    } else {
      ops.push({ type: "add", text: bLines[j++] });
    }
  }
  while (i < n) ops.push({ type: "del", text: aLines[i++] });
  while (j < m) ops.push({ type: "add", text: bLines[j++] });
  return ops;
}

/** A small seeded generator, so a failure reproduces. */
function random(seed: number) {
  return () => {
    seed = (Math.imul(seed, 1_103_515_245) + 12_345) >>> 0;
    return seed / 2 ** 32;
  };
}

describe("lineDiff", () => {
  it("marks identical text as all same", () => {
    const ops = lineDiff("a\nb\nc", "a\nb\nc");
    expect(ops.every((o) => o.type === "same")).toBe(true);
  });

  it("detects an inserted line", () => {
    const ops = lineDiff("a\nc", "a\nb\nc");
    expect(ops).toEqual([
      { type: "same", text: "a" },
      { type: "add", text: "b" },
      { type: "same", text: "c" },
    ]);
  });

  it("detects a deleted line", () => {
    const ops = lineDiff("a\nb\nc", "a\nc");
    expect(ops.filter((o) => o.type === "del")).toEqual([
      { type: "del", text: "b" },
    ]);
  });

  it("detects a changed line as del + add", () => {
    const ops = lineDiff("x", "y");
    expect(ops).toEqual([
      { type: "del", text: "x" },
      { type: "add", text: "y" },
    ]);
  });

  it("handles one side empty", () => {
    expect(
      lineDiff("", "a\nb").every((o) => o.type === "add" || o.text === ""),
    ).toBe(true);
    expect(lineDiff("a\nb", "").filter((o) => o.type === "del")).toHaveLength(
      2,
    );
  });

  it("uses a bounded fallback for oversized comparisons", () => {
    const before = Array.from({ length: 5000 }, (_, i) => `old ${i}`).join(
      "\n",
    );
    const after = Array.from({ length: 5000 }, (_, i) => `new ${i}`).join("\n");
    const ops = lineDiff(before, after);
    expect(ops).toHaveLength(3);
    expect(ops[1].text).toContain("omitted");
  });

  it("does not allocate per-line state for a huge identical output", () => {
    const text = "same line\n".repeat(100_000);
    const ops = lineDiff(text, text);
    expect(ops).toHaveLength(1);
    expect(ops[0].type).toBe("same");
  });

  it("matches the full-table walk on random edits", () => {
    const next = random(7);
    const pick = (count: number) => Math.floor(next() * count);
    // Few distinct lines, so duplicates and ties are common.
    const lines = (count: number) =>
      Array.from({ length: count }, () => "abcde"[pick(5)]);
    const edit = (source: string[]) => {
      const out = [...source];
      for (let k = pick(4); k > 0; k--) {
        const at = pick(out.length + 1);
        const kind = pick(3);
        if (kind === 0) out.splice(at, 0, "abcdef"[pick(6)]);
        else if (kind === 1) out.splice(at, 1);
        else out[at] = "xyz"[pick(3)];
      }
      return out;
    };
    const cases: [string, string][] = [
      ["", ""],
      ["", "a"],
      ["a", ""],
      ["a\nb", "a\nb"],
      ["a\nb", "a\nb\nc"],
      ["a\nb\nc", "a\nb"],
      ["b\nc", "a\nb\nc"],
      ["a\nb\nc", "b\nc"],
      ["a\nb\n", "a\nb"],
      ["a\na\na", "a\na"],
    ];
    for (let k = 0; k < 400; k++) {
      const before = lines(pick(30));
      const after = edit(before);
      const trail = pick(2) ? "\n" : "";
      cases.push([before.join("\n") + trail, after.join("\n")]);
      cases.push([lines(pick(12)).join("\n"), lines(pick(12)).join("\n")]);
    }
    for (const [a, b] of cases)
      if (a !== b) expect(lineDiff(a, b)).toEqual(fullTableDiff(a, b));
  });

  it("keeps the size limit on the whole texts, shared lines included", () => {
    const shared = Array.from({ length: 1_500 }, (_, i) => `line ${i}`);
    const ops = lineDiff(
      [...shared, "old"].join("\n"),
      [...shared, "new"].join("\n"),
    );
    expect(ops).toHaveLength(3);
    expect(ops[1].text).toContain("omitted");
  });
});
