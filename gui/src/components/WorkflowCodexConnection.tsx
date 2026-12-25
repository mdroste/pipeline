import { useCallback, useEffect, useRef, useState } from "react";
import { listenNative } from "../lib/nativeEvents";
import {
  workflowCodexClient,
  type WorkflowCodexStatus,
} from "../lib/workflowCodexClient";
import ReportIssueLink from "./ReportIssueLink";
import { copyText } from "../lib/clipboard";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { SHOW_IN_FOLDER } from "../lib/platform";
import { Button, Notice } from "../ui";

/** How far an unconfirmed call got, from its attempt record's state. */
const ATTEMPT_STATES: Record<string, string> = {
  prepared: "not sent",
  not_submitted: "not sent",
  submitting: "stopped while it was being sent",
  accepted: "sent, but its result wasn’t confirmed",
  outcome_unknown: "result unknown",
};

/** What checking the saved result found, as a sentence. */
function resultSentence(status: string, resolved: boolean): string {
  if (!resolved)
    return "The call is still running. Check again later, or continue without it.";
  switch (status) {
    case "completed":
      return "The call finished. New review calls can run.";
    case "failed":
      return "The call failed. New review calls can run.";
    case "interrupted":
      return "The call was stopped. New review calls can run.";
    default:
      return "The call is settled. New review calls can run.";
  }
}

type Reconciliation = {
  /** The attempt checked, so its record can be shown in its folder. */
  id: string;
  status: string;
  resolved: boolean;
  preview: string;
  recordPath: string;
};

/**
 * Review-specific recovery stays separate from the shared account controls.
 * A call whose result was never confirmed blocks new review calls, so the
 * notice says so plainly; the attempt record's path waits behind a button,
 * beside one that shows the record in its folder.
 */
export default function WorkflowCodexConnection({
  onStatusChange,
}: {
  onStatusChange?: () => void;
}) {
  const [status, setStatus] = useState<WorkflowCodexStatus | null>(null);
  const [reconciliation, setReconciliation] = useState<Reconciliation | null>(
    null,
  );
  const [showRecord, setShowRecord] = useState(false);
  const [busy, setBusy] = useState(false);
  // Only a recovery action's failure is shown. Reading the status can fail
  // because Codex can't start, and the ChatGPT account card above already
  // reports that.
  const [actionError, setActionError] = useState<string | null>(null);
  const identity = useRef("");
  const mounted = useRef(true);
  // The mount read, the account event and actions all read the status. Only
  // the newest read may land, so a slow one can't put back an older list.
  const requests = useRef(0);
  const refresh = useCallback(async () => {
    const request = ++requests.current;
    const next = await workflowCodexClient.status();
    if (mounted.current && request === requests.current) setStatus(next);
  }, []);
  // Attempt records only change when the Review runtime starts, when the
  // account changes or after an action here, so the status isn't polled.
  useEffect(() => {
    mounted.current = true;
    const read = () => void refresh().catch(() => {});
    read();
    let live = true;
    let dispose: (() => void) | undefined;
    void listenNative("chatgpt:account-changed", read).then((stop) => {
      if (live) dispose = stop;
      else stop();
    });
    return () => {
      live = false;
      mounted.current = false;
      dispose?.();
    };
  }, [refresh]);
  useEffect(() => {
    if (!status) return;
    const next = JSON.stringify(
      (status.unresolvedAttempts ?? []).map((attempt) => attempt.id).sort(),
    );
    if (identity.current && identity.current !== next) {
      setActionError(null);
      onStatusChange?.();
    }
    identity.current = next;
  }, [status, onStatusChange]);
  async function act(action: () => Promise<void>) {
    setBusy(true);
    setActionError(null);
    try {
      await action();
      await refresh();
    } catch (e) {
      if (mounted.current) setActionError(workbenchErrorMessage(e));
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  if (!status?.unresolvedAttempts?.length && !actionError && !reconciliation)
    return null;
  return (
    <div role="group" aria-label="Review recovery" className="space-y-2">
      {!!status?.unresolvedAttempts?.length && (
        <Notice tone="warning" title="A review call needs your attention">
          <p>
            A review call stopped before Pipeline could confirm its result. New
            review calls wait until you check the saved result or continue
            without it. Usage from that call still counts.
          </p>
          <ul className="mt-2 space-y-2">
            {status.unresolvedAttempts.map((attempt) => (
              <li
                key={attempt.id}
                className="flex flex-wrap items-center justify-between gap-2"
              >
                <span>
                  <span className="font-medium">{attempt.label}</span> ·{" "}
                  {ATTEMPT_STATES[attempt.state] ?? "result not confirmed"}
                </span>
                <span className="flex flex-wrap gap-2">
                  <Button
                    size="sm"
                    disabled={busy}
                    onClick={() =>
                      void act(async () => {
                        const result = await workflowCodexClient.reconcile({
                          id: attempt.id,
                          epoch: status.epoch,
                        });
                        setShowRecord(false);
                        setReconciliation({ ...result, id: attempt.id });
                      })
                    }
                  >
                    Check saved result
                  </Button>
                  <Button
                    size="sm"
                    disabled={busy}
                    onClick={() =>
                      void act(async () => {
                        await workflowCodexClient.acknowledge({
                          id: attempt.id,
                          epoch: status.epoch,
                        });
                      })
                    }
                  >
                    Continue without it
                  </Button>
                </span>
              </li>
            ))}
          </ul>
        </Notice>
      )}
      {reconciliation && (
        <div role="status" className="space-y-2 text-ui-label">
          <p>
            {resultSentence(reconciliation.status, reconciliation.resolved)}
          </p>
          {reconciliation.preview && (
            <details>
              <summary className="cursor-pointer text-ink-muted">
                Show the reply
              </summary>
              <p className="mt-1 max-h-48 overflow-auto whitespace-pre-wrap text-ui-meta text-ink-muted">
                {reconciliation.preview}
              </p>
            </details>
          )}
          <Button
            size="sm"
            variant="link"
            aria-expanded={showRecord}
            onClick={() => setShowRecord((shown) => !shown)}
          >
            {showRecord ? "Hide saved record" : "Show saved record"}
          </Button>
          {showRecord && (
            <p className="flex flex-wrap items-center gap-2 text-ui-meta text-ink-muted">
              <span className="break-all font-mono">
                {reconciliation.recordPath}
              </span>
              <Button
                size="sm"
                onClick={() =>
                  void copyText(reconciliation.recordPath, "the record’s path")
                }
              >
                Copy path
              </Button>
              <Button
                size="sm"
                onClick={() =>
                  void workflowCodexClient
                    .reveal(reconciliation.id)
                    .catch((e) => setActionError(workbenchErrorMessage(e)))
                }
              >
                {SHOW_IN_FOLDER}
              </Button>
            </p>
          )}
        </div>
      )}
      {actionError && (
        <Notice tone="error" role="alert">
          Couldn’t finish that step. {actionError}
          <ReportIssueLink />
        </Notice>
      )}
    </div>
  );
}
