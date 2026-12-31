/**
 * Records shown to researchers in automation detail panes. RecordView reads a
 * stored record (evidence, a round, a challenge) as nested lists with plain
 * labels instead of JSON. TechnicalDetails is the one closed fold at
 * the bottom of a pane for identifiers and raw records, with Copy diagnostic;
 * the rest of a pane never shows IDs, operation names or JSON.
 */
import { useState, type ReactNode } from "react";
import { copyToClipboard } from "../../lib/clipboard";
import type { Json } from "../../lib/taskTypes";
import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import Fold from "../../ui/Fold";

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
    return <span className="ui-muted">None</span>;
  if (typeof value === "boolean") return value ? "Yes" : "No";
  if (typeof value !== "object") return String(value);
  if (depth >= MAX_DEPTH)
    return <span className="ui-muted">More in Technical details</span>;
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
      <span className="ui-muted">None</span>
    );
  const entries = Object.entries(value);
  return entries.length ? (
    <Facts className="whitespace-pre-wrap">
      {entries.map(([key, item]) => (
        <Fact key={key} label={label(key)}>
          <RecordView value={item} depth={depth + 1} />
        </Fact>
      ))}
    </Facts>
  ) : (
    <span className="ui-muted">None</span>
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
    <Fold title="Technical details">
      <Facts>
        {rows.map(([key, value]) => (
          <Fact key={key} label={key}>
            {value || "None"}
          </Fact>
        ))}
      </Facts>
      {children}
      <div className="ui-actions">
        <Button
          size="sm"
          onClick={() =>
            void copyToClipboard(text).then((copied) =>
              setStatus(
                copied
                  ? "Diagnostic copied."
                  : "Couldn’t copy the diagnostic. Select the text below to copy it.",
              ),
            )
          }
        >
          Copy diagnostic
        </Button>
        {status && (
          <span className="ui-muted" role="status">
            {status}
          </span>
        )}
      </div>
      <pre className="task-result">{text}</pre>
    </Fold>
  );
}
