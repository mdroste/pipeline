import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  workflowCodexClient,
  type WorkflowCodexStatus,
} from "../lib/workflowCodexClient";
import ReportIssueLink from "./ReportIssueLink";

/** Review-specific recovery stays separate from the shared account controls. */
export default function WorkflowCodexConnection({
  onStatusChange,
}: {
  onStatusChange?: () => void;
}) {
  const [status, setStatus] = useState<WorkflowCodexStatus | null>(null);
  const [reconciliation, setReconciliation] = useState<string | null>(null);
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
    void listen("chatgpt:account-changed", read).then((stop) => {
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
      if (mounted.current) setActionError(String(e));
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  const button = "settings-button";
  if (!status?.unresolvedAttempts?.length && !actionError) return null;
  return (
    <div role="group" aria-label="Review recovery" className="space-y-2">
      {!!status?.unresolvedAttempts?.length && (
        <div className="space-y-2 text-xs">
          <p>
            A review call stopped before Pipeline could confirm its result.
            Check the saved result before new review calls can run. Usage from
            that call still counts.
          </p>
          {status.unresolvedAttempts.map((attempt) => (
            <div key={attempt.id} className="space-y-1">
              <p>
                {attempt.label} — {attempt.state} ({attempt.id.slice(0, 8)})
              </p>
              <div className="flex gap-2">
                <button
                  type="button"
                  className={button}
                  disabled={busy}
                  onClick={() =>
                    void act(async () => {
                      const result = await workflowCodexClient.reconcile({
                        id: attempt.id,
                        epoch: status.epoch,
                      });
                      const note = result.resolved
                        ? ""
                        : "\nThe call is still running. Check again later, or continue without it.";
                      setReconciliation(
                        `${result.status}${note}\n${result.preview}\nSaved record: ${result.recordPath}`,
                      );
                    })
                  }
                >
                  Check saved result
                </button>
                <button
                  type="button"
                  className={button}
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
                </button>
              </div>
            </div>
          ))}
        </div>
      )}
      {reconciliation && (
        <pre className="max-h-48 overflow-auto whitespace-pre-wrap text-xs">
          {reconciliation}
        </pre>
      )}
      {actionError && (
        <p role="alert" className="text-xs text-danger">
          {actionError}
          <ReportIssueLink />
        </p>
      )}
    </div>
  );
}
