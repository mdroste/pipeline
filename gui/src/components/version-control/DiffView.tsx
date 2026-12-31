import { memo, useEffect, useMemo, useState } from "react";
import { EmptyState, Notice, Spinner } from "../../ui";
import {
  conflictRows,
  newFileRows,
  parseUnifiedDiff,
  type DiffRow,
} from "../../lib/unifiedDiff";
import {
  versionControlClient,
  type DiffRequest,
  type FileDiff,
} from "../../lib/versionControlClient";
import { plural } from "../../lib/format";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import {
  DiffNote,
  DiffRow as Line,
  DiffTable,
} from "../file-workspace/DiffRows";

/** A long regenerated file stays readable and the page stays responsive. */
const MAX_ROWS = 4000;

const MESSAGES: Partial<Record<FileDiff["kind"], string>> = {
  binary: "This is not a text file, so there are no lines to compare.",
  tooLarge: "This change is too large to show here.",
  folder: "This is a new folder. Everything inside it is included.",
  empty: "No changes to show.",
};

function rowsFor(diff: FileDiff): DiffRow[] {
  if (diff.kind === "diff") return parseUnifiedDiff(diff.text);
  if (diff.kind === "new") return newFileRows(diff.text);
  if (diff.kind === "conflict") return conflictRows(diff.text);
  return [];
}

const Rows = memo(function Rows({ rows }: { rows: DiffRow[] }) {
  const visible = rows.slice(0, MAX_ROWS);
  return (
    <DiffTable>
      {visible.map((row, index) => (
        <Line key={index} row={row} />
      ))}
      {rows.length > MAX_ROWS && (
        <DiffNote>
          Showing the first {MAX_ROWS.toLocaleString()} of{" "}
          {plural(rows.length, "line")}.
        </DiffNote>
      )}
    </DiffTable>
  );
});

/** Memoized: typing a commit summary redraws the Changes pane, and a long diff
 * must not redraw with it. */
export default memo(function DiffView({
  workspaceId,
  request,
  stamp,
}: {
  workspaceId: string;
  request: DiffRequest;
  /** Changes when the file may have changed, so the diff reloads. */
  stamp: unknown;
}) {
  const [loaded, setLoaded] = useState<{ key: string; diff: FileDiff } | null>(
    null,
  );
  const [error, setError] = useState("");
  const key = JSON.stringify(request);
  // A refresh of this file keeps its diff up; another file never shows it.
  const diff = loaded?.key === key ? loaded.diff : null;
  useEffect(() => {
    let stale = false;
    setError("");
    versionControlClient
      .diff(workspaceId, JSON.parse(key) as DiffRequest)
      .then((next) => {
        // An unchanged diff keeps its state, so its rows don't re-render.
        if (!stale)
          setLoaded((previous) =>
            previous?.key === key &&
            previous.diff.kind === next.kind &&
            previous.diff.text === next.text
              ? previous
              : { key, diff: next },
          );
      })
      .catch((cause) => {
        if (!stale) {
          setLoaded(null);
          setError(workbenchErrorMessage(cause));
        }
      });
    return () => {
      stale = true;
    };
  }, [workspaceId, key, stamp]);
  const rows = useMemo(() => (diff ? rowsFor(diff) : []), [diff]);
  if (error)
    return (
      <Notice tone="error" role="alert" className="vc-notice">
        Couldn&rsquo;t show this change. {error}
      </Notice>
    );
  if (!diff)
    return (
      <div className="vc-diff-message">
        <Spinner label="Loading changes…" />
      </div>
    );
  const message = MESSAGES[diff.kind];
  if (message) return <EmptyState title={message} />;
  if (!rows.length) return <EmptyState title="No changes to show." />;
  return <Rows rows={rows} />;
});
