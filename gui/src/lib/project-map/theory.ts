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
  proofEdited: boolean;
  /** Direct or indirect dependencies that changed, even if the proof changed too. */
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
  const dependents = new Map<string, MapStatement[]>();
  for (const item of statements) {
    for (const id of new Set(item.uses)) {
      if (!dependents.has(id)) dependents.set(id, []);
      dependents.get(id)!.push(item);
    }
  }
  const rows = statements.map((statement): StatementRow => {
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
      usedBy: dependents.get(statement.id) ?? [],
      edited: edited.has(statement.id),
      proofEdited,
      reread: [],
    };
  });
  const byStatement = new Map(rows.map((row) => [row.statement, row]));
  for (const row of rows) {
    if (!row.edited) continue;
    walkDependents(row.statement, byStatement, (dependent) => {
      if (isResult(dependent.statement) && dependent.statement.proof)
        dependent.reread.push(row.statement);
    });
  }
  return rows;
}

// Breadth first gives one shortest citation path to each dependent result.
// Keep parent pointers instead of expanding every path through a dense graph.
function walkDependents(
  start: MapStatement,
  rows: Map<MapStatement, StatementRow>,
  visit: (row: StatementRow, parent: MapStatement) => void,
) {
  const queue = [start];
  const seen = new Set(queue);
  for (const parent of queue) {
    for (const next of rows.get(parent)?.usedBy ?? []) {
      if (seen.has(next)) continue;
      seen.add(next);
      queue.push(next);
      visit(rows.get(next)!, parent);
    }
  }
}

export function dependencyChains(rows: StatementRow[], start: MapStatement) {
  const byStatement = new Map(rows.map((row) => [row.statement, row]));
  const parents = new Map<MapStatement, MapStatement>();
  const results: { row: StatementRow; chain: string }[] = [];
  walkDependents(start, byStatement, (row, parent) => {
    parents.set(row.statement, parent);
    if (!isResult(row.statement)) return;
    const path = [row.statement];
    while (parents.has(path[0])) path.unshift(parents.get(path[0])!);
    results.push({ row, chain: path.map(statementName).join(" → ") });
  });
  return results;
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
  return `${row.reread.map(statementName).join(" and ")} changed since I last looked, and the proof of ${row.name}${proof ? ` (${proof.path}, lines ${proof.line}–${proof.to})` : ""} depends directly or indirectly on ${row.reread.length === 1 ? "it" : "them"}.${row.proofEdited ? " The proof was edited too." : ""} Read the edited statement${row.reread.length === 1 ? "" : "s"} and the proof, and tell me which steps of the proof depend on what changed. Quote the lines you rely on, and do not say whether the proof is correct.`;
}
