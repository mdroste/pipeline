import { createContext } from "react";
import type { ScriptBlock } from "../../lib/scriptClient";

export interface Issue {
  line: number;
  message: string;
  severity: "error" | "warning";
}
export function diagnostics(
  path: string,
  root: string,
  output: string,
  source?: ScriptBlock,
): Issue[] {
  const normalize = (s: string) =>
    s
      .replaceAll("\\", "/")
      .replace(/^\/\/\?\//, "")
      .replace(/^\.\//, "");
  const file = normalize(path);
  const full = normalize(root).replace(/\/$/, "") + "/" + file;
  const issues = new Map<number, Issue>();
  const rows = output.split(/\r?\n/);
  let command = "";
  const last = rows
    .filter((s) => s.trim())
    .at(-1)
    ?.trim();
  for (const row of rows) {
    if (issues.size >= 50) break;
    const frame = row.match(/^\s*File "([^"]+)", line (\d+)/);
    const match = frame ?? row.match(/^\s*(.+?):(\d+)(?::|$)/);
    if (match && [file, full].includes(normalize(match[1]))) {
      const line = Number(match[2]);
      if (Number.isSafeInteger(line) && line > 0)
        issues.set(line, {
          line,
          severity: /warning/i.test(row) ? "warning" : "error",
          message: (frame ? last || row : row).slice(0, 500),
        });
    }
    if (row.startsWith(". ")) command = row.slice(2).trim();
    if (source && command && /^r\(\d+\);/.test(row)) {
      const candidates = source.code
        .split(/\r?\n/)
        .flatMap((s, i) => (s.trim() === command ? [i] : []));
      if (candidates.length === 1) {
        const line = source.line + candidates[0];
        issues.set(line, {
          line,
          message: row + " " + command.slice(0, 300),
          severity: "error",
        });
      }
    }
  }
  return [...issues.values()];
}
export const ScriptContext = createContext<null | {
  workspaceId: string;
  paths: string[];
  busy: boolean;
  /** Whether a saved run can start now. An idle session doesn't hold it back. */
  beforeProfile: () => boolean;
  request: (block: ScriptBlock, clean: boolean) => void;
  issues: { path: string; items: Issue[] } | null;
  report: (issues: { path: string; items: Issue[] } | null) => void;
}>(null);
