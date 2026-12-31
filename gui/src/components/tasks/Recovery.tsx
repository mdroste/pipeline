/** What a step automation that stopped offers: check its saved results first,
 * then retry or take up the conversation as it is now. Both of those say what
 * they will do before they do it. */
import { useState } from "react";
import type { TaskRun } from "../../lib/taskTypes";
import { connections } from "../../lib/connections";
import { displayPath } from "../../lib/displayPath";
import { plural } from "../../lib/format";
import { actionBudget, replyCorrections } from "../../lib/taskRuns";
import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import { MenuItem } from "../../ui/Menu";
import TextField from "../../ui/TextField";
import Well from "../../ui/Well";
import { flattenSteps } from "./language";
import { RecoveryNotice } from "./RunParts";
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
  const interrupted = unfinished.filter((r) => r.state === "unknown").length;
  const failed = unfinished.length - interrupted;
  const steps = flattenSteps(run.chain.steps);
  // The one way past a command that changed is to approve it on its own page.
  const needsApproval = unfinished.some(
    (r) => steps.find((step) => step.id === r.stepId)?.kind === "check",
  );
  const corrections = replyCorrections(run);
  const expired = run.deadlineAt <= Date.now() / 1000;
  const { maxActions } = run.chain.limits;
  const budget = actionBudget(run);
  const spent = budget.used >= budget.limit;
  return (
    <section aria-label="Recover automation">
      <RecoveryNotice
        action="Check saved results"
        busy={busy}
        onAction={() => void onControl("reconcile")}
        more={
          <>
            <MenuItem
              disabled={busy || (!unfinished.length && !expired && !spent)}
              onSelect={() => setPreview("retry")}
            >
              Retry unfinished steps…
            </MenuItem>
            {run.scope.sessionId && (
              <MenuItem disabled={busy} onSelect={() => setPreview("context")}>
                Use the conversation as it is now…
              </MenuItem>
            )}
          </>
        }
      >
        {interrupted === 1
          ? "A step was interrupted. Its result was not recorded, and it may have changed files or sent a request."
          : interrupted
            ? `${plural(interrupted, "step")} were interrupted. Their results were not recorded, and they may have changed files or sent requests.`
            : failed === 1
              ? "A step failed."
              : failed
                ? `${plural(failed, "step")} failed.`
                : "Check saved results to see whether this automation can continue."}
        {interrupted > 0 &&
          failed > 0 &&
          (failed === 1
            ? " Another step failed."
            : ` ${plural(failed, "other step")} failed.`)}
        {!!unfinished.length && (
          <ul aria-label="Steps to resolve">
            {unfinished.map((r) => (
              <li key={r.operation}>{r.label}</li>
            ))}
          </ul>
        )}
        {needsApproval && run.scope.workspaceId && (
          <OpenCommands projectId={run.scope.workspaceId} />
        )}
      </RecoveryNotice>
      {preview === "retry" && (
        <Well className="mt-3" role="group" aria-label="Retry preview">
          <h3>Retry unfinished steps</h3>
          {unfinished.length ? (
            <>
              <p>These steps will run again:</p>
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
            Completed results are kept. Remaining steps run after these finish.
          </p>
          {expired && (
            <p>
              This starts a new {run.chain.limits.deadlineHours}-hour deadline.
            </p>
          )}
          {spent && <p>This allows another {plural(maxActions, "action")}.</p>}
          {corrections.map((r) => (
            <TextField
              key={r.address}
              multiline
              label={`Corrected paper for ${r.label}`}
              value={correctedPapers[r.address] ?? ""}
              onChange={(event) =>
                onCorrectedPapers({
                  ...correctedPapers,
                  [r.address]: event.target.value,
                })
              }
            />
          ))}
          <div className="ui-actions">
            <Button
              size="sm"
              disabled={
                busy ||
                corrections.some((r) => !correctedPapers[r.address]?.trim())
              }
              onClick={() => void onControl("retry")}
            >
              Retry unfinished steps
            </Button>
            <Button size="sm" onClick={() => setPreview(null)}>
              Cancel
            </Button>
          </div>
        </Well>
      )}
      {preview === "context" && (
        <Well
          className="mt-3"
          role="group"
          aria-label="Conversation update preview"
        >
          <h3>Use the conversation as it is now</h3>
          <p>
            Use the conversation’s current messages, connection, folder, tools,
            permissions, and commands. Keep saved workflows and completed
            results.
          </p>
          <Facts>
            <Fact label="Saved conversation">
              {run.scope.conversationTitle || "This automation’s conversation"}
            </Fact>
            <Fact label="Saved folder">
              {displayPath(run.scope.runtimeRoot) || "No folder"}
            </Fact>
            <Fact label="Saved connection">
              {connections.find((c) => c.id === run.scope.connectionId)
                ?.label || "Not recorded"}
            </Fact>
          </Facts>
          <p>
            The automation stays stopped. Check saved results or retry after
            updating.
          </p>
          <div className="ui-actions">
            <Button
              size="sm"
              disabled={busy}
              onClick={() => void onControl("refreshContext")}
            >
              Use the conversation as it is now
            </Button>
            <Button size="sm" onClick={() => setPreview(null)}>
              Cancel
            </Button>
          </div>
        </Well>
      )}
    </section>
  );
}
