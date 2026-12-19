/**
 * Records shown to researchers in automation detail panes. RecordView reads a
 * stored record (evidence, a round, a challenge) as nested lists with plain
 * labels instead of JSON. TechnicalDetails is the one closed disclosure at
 * the bottom of a pane for identifiers and raw records, with Copy diagnostic;
 * the rest of a pane never shows IDs, operation names or JSON.
 */
import { useState, type ReactNode } from "react";
import Button from "../../ui/Button";
import type { Json } from "../../lib/taskTypes";

/** "testedDomain" and "tested_domain" read as "Tested domain". */
function label(key: string) {
  const words = key
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/[_-]+/g, " ")
    .trim()
    .toLowerCase();
  return words.charAt(0).toUpperCase() + words.slice(1);
}
const MAX_DEPTH = 5;

/** A stored record as readable nested lists. */
export function RecordView({
  value,
  depth = 0,
}: {
  value: Json | undefined;
  depth?: number;
}): ReactNode {
  if (value === null || value === undefined || value === "")
    return <span className="task-muted">None</span>;
  if (typeof value === "boolean") return value ? "Yes" : "No";
  if (typeof value !== "object") return String(value);
  if (depth >= MAX_DEPTH)
    return <span className="task-muted">More in Technical details</span>;
  if (Array.isArray(value))
    return value.length ? (
      <ol className="task-record-list">
        {value.map((item, i) => (
          <li key={i}>
            <RecordView value={item} depth={depth + 1} />
          </li>
        ))}
      </ol>
    ) : (
      <span className="task-muted">None</span>
    );
  const entries = Object.entries(value);
  return entries.length ? (
    <dl className="task-record">
      {entries.map(([key, item]) => (
        <div key={key}>
          <dt>{label(key)}</dt>
          <dd>
            <RecordView value={item} depth={depth + 1} />
          </dd>
        </div>
      ))}
    </dl>
  ) : (
    <span className="task-muted">None</span>
  );
}

/** Identifiers and raw records, closed by default, with Copy diagnostic. */
export function TechnicalDetails({
  rows,
  record,
  children,
}: {
  rows: [label: string, value: string | null | undefined][];
  /** Copied by Copy diagnostic, with the rows. */
  record: unknown;
  children?: ReactNode;
}) {
  const [status, setStatus] = useState("");
  const text = JSON.stringify(
    {
      ...Object.fromEntries(rows.map(([key, value]) => [key, value ?? null])),
      record,
    },
    null,
    2,
  );
  return (
    <details className="task-technical">
      <summary>Technical details</summary>
      <dl className="task-record">
        {rows.map(([key, value]) => (
          <div key={key}>
            <dt>{key}</dt>
            <dd>{value || "None"}</dd>
          </div>
        ))}
      </dl>
      {children}
      <div className="task-actions">
        <Button
          size="sm"
          onClick={() =>
            void navigator.clipboard
              ?.writeText(text)
              .then(() => setStatus("Diagnostic copied."))
              .catch(() =>
                setStatus(
                  "Couldn't copy the diagnostic. Select the text below to copy it.",
                ),
              )
          }
        >
          Copy diagnostic
        </Button>
        {status && (
          <span className="task-muted" role="status">
            {status}
          </span>
        )}
      </div>
      <pre className="task-result">{text}</pre>
    </details>
  );
}
