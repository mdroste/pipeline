// The rows of a line difference: both line numbers, a sign, and the text. A
// file's Changes view and version control's differences draw them alike; each
// keeps its own data, limits and actions.
import { memo, type ReactNode } from "react";
import type { DiffRow as Row } from "../../lib/unifiedDiff";
import "./diffRows.css";

const SIGN: Partial<Record<Row["kind"], { mark: string; name: string }>> = {
  add: { mark: "+", name: "Added" },
  del: { mark: "−", name: "Removed" },
};

export function DiffTable({
  margin = false,
  children,
}: {
  /** Leaves room at the left for what a row carries in its margin. */
  margin?: boolean;
  children: ReactNode;
}) {
  return (
    <div
      className="diff-rows"
      role="table"
      aria-label="Changed lines"
      data-margin={margin || undefined}
    >
      {children}
    </div>
  );
}

export const DiffRow = memo(function DiffRow({
  row,
  margin,
}: {
  row: Row;
  /** A control for the change that starts here, left of its first line. */
  margin?: ReactNode;
}) {
  const sign = SIGN[row.kind];
  return (
    <div role="row" className={`diff-row is-${row.kind}`}>
      {margin && (
        <span role="cell" className="diff-row-margin">
          {margin}
        </span>
      )}
      <span className="diff-row-number" aria-hidden="true">
        {row.oldLine ?? ""}
      </span>
      <span className="diff-row-number" aria-hidden="true">
        {row.newLine ?? ""}
      </span>
      {sign ? (
        <span role="cell" aria-label={sign.name} className="diff-row-mark">
          {sign.mark}
        </span>
      ) : (
        <span aria-hidden="true" className="diff-row-mark" />
      )}
      <span role="cell" className="diff-row-text">
        {row.text || " "}
      </span>
    </div>
  );
});

/** A row for something about the lines beside it, such as paging. */
export function DiffNote({ children }: { children: ReactNode }) {
  return (
    <div role="row" className="diff-row-note">
      <span role="cell">{children}</span>
    </div>
  );
}
