// Which LaTeX a review's report works with: a project, and the main file of the
// paper in it. The author picks it once for a report, on this computer.
import {
  readOptionalPreference,
  writeOptionalPreference,
} from "./optionalPreference";
import type { EditRefusal } from "./studioTypes";

export interface LatexPaper {
  projectId: string;
  /** The paper's main file, from the project's folder. */
  root: string;
}

const KEY = "pipeline.ui.latexPapers";
/** Reports whose choice is kept, the latest ones. */
const MOST = 100;

type Saved = [runId: string, projectId: string, root: string][];

function readAll(): Saved {
  try {
    const saved: unknown = JSON.parse(readOptionalPreference(KEY) ?? "[]");
    return Array.isArray(saved)
      ? saved.filter(
          (row): row is Saved[number] =>
            Array.isArray(row) &&
            row.length === 3 &&
            row.every((item) => typeof item === "string"),
        )
      : [];
  } catch {
    return [];
  }
}

export function savedPaper(runId: string): LatexPaper | null {
  const row = readAll().find(([id]) => id === runId);
  return row ? { projectId: row[1], root: row[2] } : null;
}

export function savePaper(runId: string, paper: LatexPaper | null) {
  const others = readAll().filter(([id]) => id !== runId);
  const rows: Saved = paper
    ? [...others, [runId, paper.projectId, paper.root]]
    : others;
  writeOptionalPreference(
    KEY,
    rows.length ? JSON.stringify(rows.slice(-MOST)) : null,
  );
}

/** Why a change isn't in the LaTeX. */
export const REFUSALS: Record<EditRefusal, string> = {
  notFound: "The LaTeX reads differently here",
  several: "The LaTeX has this passage more than once",
  reference: "Changes a citation or cross-reference",
  macro: "Changes text that a LaTeX command prints",
  note: "Changes text that a footnote hangs from",
  formula: "Changes a formula",
  formatting: "Formatting, a comment, or an index entry sits in the passage",
  overlap: "Another accepted edit changes the same text",
  changed: "The LaTeX has changed since you wrote this",
  braces: "Your wording has a brace or $ that LaTeX would misread",
};
