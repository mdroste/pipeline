import { useEffect, useState } from "react";
import { executionClient } from "../../lib/workbench/executionClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { ResearchExecution } from "../../lib/workbench/executionTypes";
import ReportIssueLink from "../ReportIssueLink";
import { EmptyState, Notice, Spinner } from "../../ui";

const streams = [
  ["stdout", "Standard output"],
  ["stderr", "Errors and warnings"],
] as const;

/**
 * Both captured streams of a run, each labelled and scrollable. Run lists carry
 * no output, so this loads it for the one run that is open.
 */
export default function RunOutput({
  workspaceId,
  run,
}: {
  workspaceId: string;
  run: Pick<ResearchExecution, "id" | "outcome" | "validation">;
}) {
  const [output, setOutput] = useState<Pick<
    ResearchExecution,
    "stdout" | "stderr"
  > | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    executionClient.executionOutput(workspaceId, run.id).then(
      (value) => {
        if (live) setOutput(value);
      },
      (cause) => {
        if (live) setError(workbenchErrorMessage(cause));
      },
    );
    return () => {
      live = false;
    };
  }, [workspaceId, run.id, run.outcome]);
  if (error)
    return (
      <Notice tone="error" role="alert">
        Couldn&rsquo;t load the output. {error}
        <ReportIssueLink />
      </Notice>
    );
  if (!output) return <Spinner inline label="Loading output…" />;
  const shown = streams.filter(([stream]) => output[stream]);
  const imported = run.validation.importedFrom != null && (
    <Notice tone="warning">
      Imported from a package. This run didn&rsquo;t happen on this computer.
    </Notice>
  );
  if (shown.length === 0) {
    return (
      <>
        {imported}
        <EmptyState compact title="No output was captured." />
      </>
    );
  }
  return (
    <>
      {imported}
      {shown.map(([stream, label]) => (
        <div key={stream} className="space-y-1">
          <p className="font-medium text-ink-muted">{label}</p>
          <pre
            aria-label={label}
            className="max-h-40 overflow-auto whitespace-pre-wrap rounded bg-sunken p-2"
          >
            {output[stream]}
          </pre>
          {run.validation[`${stream}Truncated`] === true && (
            <p className="text-ink-muted">
              Only the first 4 MiB of this output was saved.
            </p>
          )}
        </div>
      ))}
    </>
  );
}
