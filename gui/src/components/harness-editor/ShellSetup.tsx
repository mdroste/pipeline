// Native command availability is checked without downloading a runtime.
import { useCallback, useEffect, useState } from "react";
import {
  toolSetupClient,
  type ToolSetupStatus,
} from "../../lib/workbench/toolSetupClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import ReportIssueLink from "../ReportIssueLink";

export default function ShellSetup({ disabled }: { disabled: boolean }) {
  const [status, setStatus] = useState<ToolSetupStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const check = useCallback(async () => {
    setChecking(true);
    setError(null);
    try {
      setStatus(await toolSetupClient.status());
    } catch (reason) {
      setError(workbenchErrorMessage(reason));
    } finally {
      setChecking(false);
    }
  }, []);
  useEffect(() => {
    void check();
  }, [check]);
  return (
    <div className="rounded border border-line p-3 text-ui-meta">
      {checking ? (
        <Spinner inline label="Checking commands…" />
      ) : (
        <p role="status">
          {status?.available
            ? "Commands ready. Included with Pipeline."
            : (status?.reason ??
              (error ? "" : "Checking command availability…"))}
        </p>
      )}
      {error && !checking && (
        <Notice
          tone="error"
          role="alert"
          className="mt-2"
          title="Couldn't check the commands."
          action={
            <Button size="sm" disabled={disabled} onClick={() => void check()}>
              Retry
            </Button>
          }
        >
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      {!error && status?.available === false && (
        <Button
          size="sm"
          className="mt-2"
          disabled={disabled || checking}
          onClick={() => void check()}
        >
          Check again
        </Button>
      )}
    </div>
  );
}
