import { useState } from "react";
import type { TaskRun } from "../../lib/taskTypes";
import { connections } from "../../lib/connections";
import { displayPath } from "../../lib/displayPath";
import { replyCorrections } from "../../lib/taskRuns";
import { flattenSteps } from "./language";
import { OpenCommands } from "./shared";

export default function Recovery({
  run,
  busy,
  onControl,
  correctedPapers,
  onCorrectedPapers,
}: {
  run: TaskRun;
  busy: boolean;
  correctedPapers: Record<string, string>;
  onCorrectedPapers: (value: Record<string, string>) => void;
  onControl: (action: string) => Promise<void>;
}) {
  const [preview, setPreview] = useState<"retry" | "context" | null>(null);
  const unfinished = Object.values(run.progress.receipts).filter((r) =>
    ["unknown", "failed"].includes(r.state),
  );
  const steps = flattenSteps(run.chain.steps);
  // The one way past a check that changed is to approve it on its own page.
  const needsApproval = unfinished.some(
    (r) => steps.find((step) => step.id === r.stepId)?.kind === "check",
  );
  const corrections = replyCorrections(run);
  const expired = run.deadlineAt <= Date.now() / 1000;
  const { maxActions } = run.chain.limits;
  const spent =
    run.progress.actions >= maxActions + (run.progress.extraActions ?? 0);
  return (
    <section className="task-attention" aria-label="Recover automation">
      <h3>Check the saved results first</h3>
      <p>Check saved results to see whether this automation can continue.</p>
      <button
        type="button"
        className="ui-button ui-button--primary"
        disabled={busy}
        onClick={() => void onControl("reconcile")}
      >
        Check saved results and update status
      </button>
      {!!unfinished.length && (
        <>
          <h4>Actions to resolve</h4>
          <ul>
            {unfinished.map((r) => (
              <li key={r.operation}>
                <strong>{r.label}</strong>:{" "}
                {r.state === "unknown"
                  ? "The result was not recorded. This action may have changed files or sent a request."
                  : r.error || "This action failed."}
              </li>
            ))}
          </ul>
          {needsApproval && run.scope.workspaceId && (
            <OpenCommands projectId={run.scope.workspaceId} />
          )}
        </>
      )}
      <details className="task-disclosure">
        <summary>More recovery options</summary>
        <div className="task-actions">
          <button
            className="ui-button ui-button--sm"
            type="button"
            disabled={busy || (!unfinished.length && !expired && !spent)}
            onClick={() => setPreview("retry")}
          >
            Review retry
          </button>
          {run.scope.sessionId && (
            <button
              className="ui-button ui-button--sm"
              type="button"
              disabled={busy}
              onClick={() => setPreview("context")}
            >
              Review conversation update
            </button>
          )}
        </div>
        {preview === "retry" && (
          <div aria-label="Retry preview">
            <h4>Retry unfinished actions</h4>
            {unfinished.length ? (
              <>
                <p>These actions will run again:</p>
                <ul>
                  {unfinished.map((r) => (
                    <li key={r.operation}>{r.label}</li>
                  ))}
                </ul>
                <p>
                  Retrying may repeat a file change or request. Check the output
                  and conversation first.
                </p>
              </>
            ) : (
              <p>The automation will continue from where it stopped.</p>
            )}
            <p>
              Completed results are kept. Remaining steps run after these
              actions finish.
            </p>
            {expired && (
              <p>
                This starts a new {run.chain.limits.deadlineHours}-hour
                deadline.
              </p>
            )}
            {spent && <p>This allows another {maxActions} assistant steps.</p>}
            {corrections.map((r) => (
              <label className="task-field" key={r.address}>
                Corrected paper for {r.label}
                <textarea
                  className="ui-input"
                  value={correctedPapers[r.address] ?? ""}
                  onChange={(event) =>
                    onCorrectedPapers({
                      ...correctedPapers,
                      [r.address]: event.target.value,
                    })
                  }
                />
              </label>
            ))}
            <button
              className="ui-button ui-button--sm"
              type="button"
              disabled={
                busy ||
                corrections.some((r) => !correctedPapers[r.address]?.trim())
              }
              onClick={() => void onControl("retry")}
            >
              Retry unfinished actions
            </button>
            <button
              className="ui-button ui-button--sm"
              type="button"
              onClick={() => setPreview(null)}
            >
              Cancel
            </button>
          </div>
        )}
        {preview === "context" && (
          <div aria-label="Conversation update preview">
            <h4>Use the conversation as it is now</h4>
            <p>
              Use the conversation’s current messages, connection, folder,
              tools, permissions, and checks. Keep saved workflows and completed
              results.
            </p>
            <dl>
              <dt>Saved conversation</dt>
              <dd>
                {run.scope.conversationTitle ||
                  "This automation’s conversation"}
              </dd>
              <dt>Saved folder</dt>
              <dd>{displayPath(run.scope.runtimeRoot) || "No folder"}</dd>
              <dt>Saved connection</dt>
              <dd>
                {connections.find((c) => c.id === run.scope.connectionId)
                  ?.label || "Not recorded"}
              </dd>
            </dl>
            <p>
              The automation stays stopped. Check saved results or retry after
              updating.
            </p>
            <button
              className="ui-button ui-button--sm"
              type="button"
              disabled={busy}
              onClick={() => void onControl("refreshContext")}
            >
              Use current conversation context
            </button>
            <button
              className="ui-button ui-button--sm"
              type="button"
              onClick={() => setPreview(null)}
            >
              Cancel
            </button>
          </div>
        )}
      </details>
    </section>
  );
}
