// A theory paper's statements: what each one uses, what uses it, and which
// proofs to reread because a statement they rely on was edited. This says
// what to reread, never whether a proof is right.

import type { HistorySince, MapStatement, ProjectMap } from "./types";

export interface StatementRow {
  statement: MapStatement;
  name: string;
  uses: MapStatement[];
  usedBy: MapStatement[];
  /** Its text changed since the last visit. */
  edited: boolean;
  /** Statements it relies on whose text changed, while its proof did not. */
  reread: MapStatement[];
}

/** `Lemma 2`, or `Lemma “lem:single”` before a LaTeX run numbered it. */
export function statementName(statement: MapStatement): string {
  if (statement.number) return `${statement.kind} ${statement.number}`;
  if (statement.title) return `${statement.kind} (${statement.title})`;
  if (statement.label) return `${statement.kind} “${statement.label}”`;
  return statement.kind;
}

const touches = (
  history: HistorySince | null | undefined,
  path: string,
  from: number,
  to: number,
) =>
  Boolean(
    history?.changes.some(
      (change) =>
        change.path === path &&
        change.hunks.some(
          (hunk) =>
            hunk.line <= to && hunk.line + Math.max(hunk.added, 1) - 1 >= from,
        ),
    ),
  );

/** Statements that carry the argument: assumptions and definitions are inputs. */
export const isResult = (statement: MapStatement) =>
  !["Assumption", "Definition", "Hypothesis", "Axiom", "Condition"].includes(
    statement.kind,
  );

export function theoryRows(
  map: ProjectMap,
  history?: HistorySince | null,
): StatementRow[] {
  const statements = map.statements ?? [];
  const byId = new Map(statements.map((item) => [item.id, item]));
  const edited = new Set(
    statements
      .filter((item) => touches(history, item.path, item.line, item.to))
      .map((item) => item.id),
  );
  return statements.map((statement) => {
    const proofEdited = statement.proof
      ? touches(
          history,
          statement.proof.path,
          statement.proof.line,
          statement.proof.to,
        )
      : false;
    const uses = statement.uses
      .map((id) => byId.get(id))
      .filter((item): item is MapStatement => Boolean(item));
    return {
      statement,
      name: statementName(statement),
      uses,
      usedBy: statements.filter((other) => other.uses.includes(statement.id)),
      edited: edited.has(statement.id),
      reread: proofEdited ? [] : uses.filter((item) => edited.has(item.id)),
    };
  });
}

/** The statements that need the reader's eye first. */
export function theorySummary(rows: StatementRow[]): string {
  const counts = new Map<string, number>();
  for (const row of rows)
    counts.set(row.statement.kind, (counts.get(row.statement.kind) ?? 0) + 1);
  const parts = [...counts].map(
    ([kind, count]) =>
      `${count} ${count === 1 ? kind.toLowerCase() : plural(kind)}`,
  );
  return parts.join(", ");
}

const plural = (kind: string) =>
  kind.toLowerCase() === "hypothesis" ? "hypotheses" : `${kind.toLowerCase()}s`;

/** A draft question for the assistant about what to reread. */
export function rereadPrompt(row: StatementRow): string {
  const proof = row.statement.proof;
  return `${row.reread.map(statementName).join(" and ")} changed since I last looked, and the proof of ${row.name}${proof ? ` (${proof.path}, lines ${proof.line}–${proof.to})` : ""} relies on ${row.reread.length === 1 ? "it" : "them"}. Read the edited statement${row.reread.length === 1 ? "" : "s"} and the proof, and tell me which steps of the proof depend on what changed. Quote the lines you rely on, and do not say whether the proof is correct.`;
}
