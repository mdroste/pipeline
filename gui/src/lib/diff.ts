export type DiffType = "same" | "add" | "del";
export interface DiffOp {
  type: DiffType;
  text: string;
}

const MAX_MATRIX_CELLS = 2_000_000;
const MAX_DETAILED_CHARS = 1_000_000;
const MAX_PREVIEW_CHARS = 200_000;

function preview(text: string): string {
  if (text.length <= MAX_PREVIEW_CHARS) return text;
  return `${text.slice(0, MAX_PREVIEW_CHARS)}\n… output truncated for comparison`;
}

/** Line-level diff of two texts via a longest-common-subsequence walk.
 *  `del` lines come from `a`, `add` lines from `b`. O(n·m) after the shared
 *  leading lines — fine for the hundreds-of-lines step outputs it compares. */
export function lineDiff(a: string, b: string): DiffOp[] {
  if (a === b) return [{ type: "same", text: preview(a) }];

  const aLines = a.split("\n");
  const bLines = b.split("\n");
  const n = aLines.length;
  const m = bLines.length;

  // The LCS matrix is deliberately bounded. For oversized model outputs, a
  // concise replacement preview is safer and more useful than freezing the
  // webview while constructing a quadratic table.
  if (n * m > MAX_MATRIX_CELLS || a.length + b.length > MAX_DETAILED_CHARS) {
    return [
      { type: "del", text: preview(a) },
      {
        type: "same",
        text: "… detailed line diff omitted because the outputs are too large …",
      },
      { type: "add", text: preview(b) },
    ];
  }

  // The walk below takes equal lines greedily, so shared leading lines come
  // out the same without a table.
  const ops: DiffOp[] = [];
  let start = 0;
  while (start < n && start < m && aLines[start] === bLines[start])
    ops.push({ type: "same", text: aLines[start++] });

  // dp[(i - start) * width + (j - start)] = LCS length of aLines[i..] and
  // bLines[j..], in one flat table.
  const width = m - start + 1;
  const dp = new Uint32Array((n - start + 1) * width);
  const at = (i: number, j: number) => (i - start) * width + (j - start);
  for (let i = n - 1; i >= start; i--) {
    for (let j = m - 1; j >= start; j--) {
      dp[at(i, j)] =
        aLines[i] === bLines[j]
          ? dp[at(i + 1, j + 1)] + 1
          : Math.max(dp[at(i + 1, j)], dp[at(i, j + 1)]);
    }
  }

  let i = start;
  let j = start;
  while (i < n && j < m) {
    if (aLines[i] === bLines[j]) {
      ops.push({ type: "same", text: aLines[i] });
      i++;
      j++;
    } else if (dp[at(i + 1, j)] >= dp[at(i, j + 1)]) {
      ops.push({ type: "del", text: aLines[i] });
      i++;
    } else {
      ops.push({ type: "add", text: bLines[j] });
      j++;
    }
  }
  while (i < n) ops.push({ type: "del", text: aLines[i++] });
  while (j < m) ops.push({ type: "add", text: bLines[j++] });
  return ops;
}
