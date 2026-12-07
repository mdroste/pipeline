// The theory card: the paper's results, what each one uses, and the proofs to
// reread because a statement they rely on changed since the last visit. It
// says what to reread, never whether a proof holds.

import {
  isResult,
  rereadPrompt,
  statementName,
  theorySummary,
  type StatementRow,
} from "../../../lib/project-map/theory";
import type { MapStatement } from "../../../lib/project-map/types";
import type { OverviewAction } from "../../../lib/project-overview/types";
import "./ProjectTools.css";

/** Results the card lists before pointing at the rest. */
const SHOWN = 8;

const names = (items: MapStatement[]) => items.map(statementName).join(", ");

export default function OverviewTheory({
  rows,
  onAction,
}: {
  rows: StatementRow[];
  onAction: (action: OverviewAction) => void;
}) {
  if (!rows.length) return null;
  const reread = rows.filter((row) => row.reread.length > 0);
  const results = rows.filter((row) => isResult(row.statement));
  // Proofs to reread first, then results in the paper's order.
  const shown = [
    ...reread,
    ...results.filter((row) => !reread.includes(row)),
  ].slice(0, SHOWN);
  const hidden = new Set([...reread, ...results]).size - shown.length;
  const open = (row: StatementRow) =>
    onAction({
      kind: "file",
      label: "Open",
      location: { path: row.statement.path, line: row.statement.line },
    });
  return (
    <section className="overview-card map-theory" aria-label="Theory">
      <div className="overview-card-heading">
        <h2>
          Theory
          <span className="map-heading-meta">{theorySummary(rows)}</span>
        </h2>
      </div>
      {reread.length > 0 && (
        <p className="map-theory-alert">
          {reread.length === 1
            ? "One proof relies on"
            : `${reread.length} proofs rely on`}{" "}
          a statement that changed since your last visit.
        </p>
      )}
      <ul className="map-list">
        {shown.map((row) => (
          <li
            key={row.statement.id}
            data-tone={row.reread.length ? "attention" : undefined}
          >
            <div>
              <button
                type="button"
                className="map-list-name"
                title={`${row.statement.path}:${row.statement.line}`}
                onClick={() => open(row)}
              >
                {row.name}
              </button>
              {row.statement.title && row.statement.number && (
                <span className="map-list-meta">{row.statement.title}</span>
              )}
              {row.edited && <span className="map-list-tag">Edited</span>}
            </div>
            <small>
              {row.reread.length
                ? `Reread its proof: ${names(row.reread)} changed.`
                : row.uses.length
                  ? `Uses ${names(row.uses)}`
                  : row.statement.proof
                    ? "Its proof cites no other statement."
                    : "No proof found in the source."}
              {row.usedBy.length > 0 && ` · used by ${names(row.usedBy)}`}
            </small>
            {row.reread.length > 0 && (
              <button
                type="button"
                className="project-home-link"
                onClick={() =>
                  onAction({
                    kind: "ask",
                    label: "Ask",
                    prompt: rereadPrompt(row),
                  })
                }
              >
                Ask which steps depend on it →
              </button>
            )}
          </li>
        ))}
      </ul>
      {hidden > 0 && (
        <p className="overview-meta">
          {hidden} more {hidden === 1 ? "result is" : "results are"} in the
          source.
        </p>
      )}
    </section>
  );
}
